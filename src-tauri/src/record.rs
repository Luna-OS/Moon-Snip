//! Bildschirmaufnahme als MP4 (H.264 über Windows Media Foundation) oder GIF.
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
