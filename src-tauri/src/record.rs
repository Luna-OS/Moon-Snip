//! Bildschirmaufnahme als MP4 (H.264 über Windows Media Foundation bzw. AVFoundation auf dem Mac) oder GIF.
//! Es wird nur der gewählte Bereich abgegriffen – das hält die Last niedrig.

use crate::capture;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Recording {
    pub stop: Arc<AtomicBool>,
    pub cancel: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
    pub handle: Option<std::thread::JoinHandle<Result<PathBuf, String>>>,
    pub path: PathBuf,
}

pub struct Params {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub fps: u32,
    pub cursor: bool,
    pub gif: bool,
    pub path: PathBuf,
}

pub fn start(p: Params) -> Recording {
    let stop = Arc::new(AtomicBool::new(false));
    let cancel = Arc::new(AtomicBool::new(false));
    let paused = Arc::new(AtomicBool::new(false));
    let (s, c, pa) = (stop.clone(), cancel.clone(), paused.clone());
    let path = p.path.clone();
    let handle = std::thread::spawn(move || {
        let res = if p.gif { run_gif(&p, &s, &pa) } else { run_mp4(&p, &s, &pa) };
        if c.load(Ordering::SeqCst) {
            let _ = std::fs::remove_file(&p.path);
            return Err("abgebrochen".into());
        }
        res.map(|_| p.path.clone())
    });
    Recording { stop, cancel, paused, handle: Some(handle), path }
}

/// Wartet bis zum nächsten Bild; gibt false zurück, wenn gestoppt wurde.
fn pace(next: &mut Instant, interval: Duration, stop: &AtomicBool) -> bool {
    loop {
        if stop.load(Ordering::SeqCst) {
            return false;
        }
        let now = Instant::now();
        if now >= *next {
            *next += interval;
            if *next < now {
                *next = now + interval; // nicht hinterherhetzen, Bilder auslassen
            }
            return true;
        }
        std::thread::sleep((*next - now).min(Duration::from_millis(15)));
    }
}

fn run_gif(p: &Params, stop: &AtomicBool, paused: &AtomicBool) -> Result<(), String> {
    let fps = p.fps.clamp(2, 30);
    let interval = Duration::from_millis(1000 / fps as u64);
    let (tx, rx) = mpsc::sync_channel::<(Vec<u8>, u16)>(90);
    let (w, h, path) = (p.w, p.h, p.path.clone());
    let encoder = std::thread::spawn(move || -> Result<(), String> {
        let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
        let mut enc = gif::Encoder::new(std::io::BufWriter::new(file), w as u16, h as u16, &[])
            .map_err(|e| e.to_string())?;
        enc.set_repeat(gif::Repeat::Infinite).map_err(|e| e.to_string())?;
        for (mut rgba, delay) in rx {
            let mut frame = gif::Frame::from_rgba_speed(w as u16, h as u16, &mut rgba, 20);
            frame.delay = delay;
            enc.write_frame(&frame).map_err(|e| e.to_string())?;
        }
        Ok(())
    });
    let mut next = Instant::now();
    let mut last = Instant::now();
    let mut pending: Option<Vec<u8>> = None;
    while pace(&mut next, interval, stop) {
        if paused.load(Ordering::SeqCst) {
            last = Instant::now();
            continue;
        }
        let shot = capture::grab(p.x, p.y, w, h, p.cursor)?;
        let now = Instant::now();
        if let Some(prev) = pending.take() {
            let delay = ((now - last).as_millis() / 10).max(2) as u16;
            if tx.send((prev, delay)).is_err() {
                break;
            }
        }
        last = now;
        pending = Some(shot.to_rgba());
    }
    if let Some(prev) = pending.take() {
        let _ = tx.send((prev, (1000 / fps / 10).max(2) as u16));
    }
    drop(tx);
    encoder.join().map_err(|_| "GIF-Kodierer abgestürzt".to_string())?
}

#[cfg(windows)]
fn run_mp4(p: &Params, stop: &AtomicBool, paused: &AtomicBool) -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    let fps = p.fps.clamp(5, 60);
    let (w, h) = (p.w & !1, p.h & !1); // H.264 braucht gerade Maße
    if w < 16 || h < 16 {
        return Err("Bereich zu klein für MP4".into());
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(0x0002_0070, MFSTARTUP_FULL).map_err(|e| e.to_string())?;
        let result = (|| -> windows::core::Result<()> {
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 2)?;
            let attrs = attrs.unwrap();
            attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(p.path.to_string_lossy().as_ref()), None, &attrs)?;

            let size = ((w as u64) << 32) | h as u64;
            let rate = ((fps as u64) << 32) | 1;
            let par = (1u64 << 32) | 1;
            let bitrate = ((w as f64 * h as f64 * fps as f64) * 0.12).clamp(1.5e6, 40e6) as u32;

            let out = MFCreateMediaType()?;
            out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
            out.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            out.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
            out.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
            out.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, par)?;
            let stream = writer.AddStream(&out)?;

            let inp = MFCreateMediaType()?;
            inp.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            inp.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            inp.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            inp.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4)?;
            inp.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
            inp.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
            inp.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, par)?;
            writer.SetInputMediaType(stream, &inp, None)?;
            writer.BeginWriting()?;

            let interval = Duration::from_nanos(1_000_000_000 / fps as u64);
            let dur100 = 10_000_000i64 / fps as i64;
            let mut next = Instant::now();
            let mut clock = 0i64; // Videozeit in 100-ns-Schritten (Pausen zählen nicht)
            let mut last = Instant::now();
            let mut first = true;
            while pace(&mut next, interval, stop) {
                if paused.load(Ordering::SeqCst) {
                    last = Instant::now();
                    continue;
                }
                let shot = match capture::grab(p.x, p.y, w, h, p.cursor) {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                let now = Instant::now();
                if !first {
                    clock += ((now - last).as_nanos() / 100) as i64;
                }
                first = false;
                last = now;
                let len = shot.bgra.len() as u32;
                let buf = MFCreateMemoryBuffer(len)?;
                let mut ptr: *mut u8 = std::ptr::null_mut();
                buf.Lock(&mut ptr, None, None)?;
                std::ptr::copy_nonoverlapping(shot.bgra.as_ptr(), ptr, len as usize);
                buf.Unlock()?;
                buf.SetCurrentLength(len)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buf)?;
                sample.SetSampleTime(clock)?;
                sample.SetSampleDuration(dur100)?;
                writer.WriteSample(stream, &sample)?;
            }
            writer.Finalize()?;
            Ok(())
        })();
        let _ = MFShutdown();
        CoUninitialize();
        result.map_err(|e| format!("MP4-Aufnahme fehlgeschlagen: {}", e.message()))
    }
}

#[cfg(target_os = "macos")]
fn run_mp4(p: &Params, stop: &AtomicBool, paused: &AtomicBool) -> Result<(), String> {
    use objc2::rc::autoreleasepool;
    use objc2::runtime::AnyObject;
    use objc2_av_foundation::{
        AVAssetWriter, AVAssetWriterInput, AVAssetWriterInputPixelBufferAdaptor, AVAssetWriterStatus, AVFileTypeMPEG4,
        AVMediaTypeVideo, AVVideoAverageBitRateKey, AVVideoCodecKey, AVVideoCodecTypeH264, AVVideoCompressionPropertiesKey,
        AVVideoExpectedSourceFrameRateKey, AVVideoHeightKey, AVVideoWidthKey,
    };
    use objc2_core_foundation::{CFRetained, CFString};
    use objc2_core_media::CMTime;
    use objc2_core_video::{
        kCVPixelBufferHeightKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey, kCVPixelFormatType_32BGRA,
        CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferLockBaseAddress,
        CVPixelBufferLockFlags, CVPixelBufferPool, CVPixelBufferUnlockBaseAddress,
    };
    use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};
    use std::ptr::NonNull;

    let fps = p.fps.clamp(5, 60);
    let (w, h) = (p.w & !1, p.h & !1); // H.264 braucht gerade Maße
    if w < 16 || h < 16 {
        return Err("Bereich zu klein für MP4".into());
    }
    let _ = std::fs::remove_file(&p.path); // AVAssetWriter überschreibt nicht
    let missing = || "AVFoundation nicht verfügbar".to_string();
    let cf = |s: &'static CFString| -> &'static NSString { unsafe { &*(s as *const CFString as *const NSString) } };

    unsafe {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&p.path.to_string_lossy()));
        let writer = AVAssetWriter::assetWriterWithURL_fileType_error(&url, AVFileTypeMPEG4.ok_or_else(missing)?)
            .map_err(|e| format!("MP4-Aufnahme fehlgeschlagen: {}", e.localizedDescription()))?;

        let bitrate = ((w as f64 * h as f64 * fps as f64) * 0.12).clamp(1.5e6, 40e6) as i64;
        let (br, rate) = (NSNumber::new_i64(bitrate), NSNumber::new_u32(fps));
        let comp = NSDictionary::<NSString, AnyObject>::from_slices(
            &[AVVideoAverageBitRateKey.ok_or_else(missing)?, AVVideoExpectedSourceFrameRateKey.ok_or_else(missing)?],
            &[&*br as &AnyObject, &*rate as &AnyObject],
        );
        let (nw, nh) = (NSNumber::new_u32(w), NSNumber::new_u32(h));
        let codec: &AnyObject = AVVideoCodecTypeH264.ok_or_else(missing)?;
        let settings = NSDictionary::<NSString, AnyObject>::from_slices(
            &[
                AVVideoCodecKey.ok_or_else(missing)?,
                AVVideoWidthKey.ok_or_else(missing)?,
                AVVideoHeightKey.ok_or_else(missing)?,
                AVVideoCompressionPropertiesKey.ok_or_else(missing)?,
            ],
            &[codec, &*nw as &AnyObject, &*nh as &AnyObject, &*comp as &AnyObject],
        );
        let input = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(AVMediaTypeVideo.ok_or_else(missing)?, Some(&settings));
        input.setExpectsMediaDataInRealTime(true);

        let pf = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
        let attrs = NSDictionary::<NSString, AnyObject>::from_slices(
            &[cf(kCVPixelBufferPixelFormatTypeKey), cf(kCVPixelBufferWidthKey), cf(kCVPixelBufferHeightKey)],
            &[&*pf as &AnyObject, &*nw as &AnyObject, &*nh as &AnyObject],
        );
        let adaptor =
            AVAssetWriterInputPixelBufferAdaptor::assetWriterInputPixelBufferAdaptorWithAssetWriterInput_sourcePixelBufferAttributes(&input, Some(&attrs));
        if !writer.canAddInput(&input) {
            return Err("MP4-Aufnahme fehlgeschlagen: Videospur wird nicht angenommen".into());
        }
        writer.addInput(&input);
        if !writer.startWriting() {
            let msg = writer.error().map(|e| e.localizedDescription().to_string()).unwrap_or_default();
            return Err(format!("MP4-Aufnahme fehlgeschlagen: {msg}"));
        }
        writer.startSessionAtSourceTime(CMTime::new(0, 1_000_000));
        let pool = adaptor.pixelBufferPool().ok_or("MP4-Aufnahme fehlgeschlagen: kein Bildpuffer")?;

        let interval = Duration::from_nanos(1_000_000_000 / fps as u64);
        let mut next = Instant::now();
        let mut clock: i64 = 0; // Videozeit in µs (Pausen zählen nicht)
        let mut last = Instant::now();
        let mut first = true;
        while pace(&mut next, interval, stop) {
            if paused.load(Ordering::SeqCst) {
                last = Instant::now();
                continue;
            }
            autoreleasepool(|_| {
                let Ok(shot) = capture::grab(p.x, p.y, w, h, p.cursor) else { return };
                let now = Instant::now();
                if !first {
                    clock += (now - last).as_micros() as i64;
                }
                first = false;
                last = now;
                let mut raw: *mut CVPixelBuffer = std::ptr::null_mut();
                if CVPixelBufferPool::create_pixel_buffer(None, &pool, NonNull::from(&mut raw)) != 0 {
                    return;
                }
                let Some(raw) = NonNull::new(raw) else { return };
                let pb: CFRetained<CVPixelBuffer> = CFRetained::from_raw(raw);
                CVPixelBufferLockBaseAddress(&pb, CVPixelBufferLockFlags(0));
                let base = CVPixelBufferGetBaseAddress(&pb) as *mut u8;
                let bpr = CVPixelBufferGetBytesPerRow(&pb);
                let row = (w * 4) as usize;
                if !base.is_null() && bpr >= row {
                    for y in 0..h as usize {
                        std::ptr::copy_nonoverlapping(shot.bgra.as_ptr().add(y * row), base.add(y * bpr), row);
                    }
                }
                CVPixelBufferUnlockBaseAddress(&pb, CVPixelBufferLockFlags(0));
                if input.isReadyForMoreMediaData() {
                    adaptor.appendPixelBuffer_withPresentationTime(&pb, CMTime::new(clock, 1_000_000));
                }
            });
        }
        input.markAsFinished();
        let (tx, rx) = mpsc::channel::<()>();
        let done = block2::RcBlock::new(move || {
            let _ = tx.send(());
        });
        writer.finishWritingWithCompletionHandler(&done);
        let _ = rx.recv_timeout(Duration::from_secs(30));
        if writer.status() != AVAssetWriterStatus::Completed {
            let msg = writer.error().map(|e| e.localizedDescription().to_string()).unwrap_or_else(|| "nicht fertig geworden".into());
            return Err(format!("MP4-Aufnahme fehlgeschlagen: {msg}"));
        }
    }
    Ok(())
}
