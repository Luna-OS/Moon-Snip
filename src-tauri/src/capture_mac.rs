//! macOS: Bildschirm abgreifen (CoreGraphics), Fenster finden, Scrollen senden.
//!
//! Koordinaten: Tauri rechnet auf dem Mac „physische Pixel = Punkte × Retina-Faktor“
//! (je Bildschirm). Hier wird genauso zurückgerechnet: Punkte = Pixel ÷ Faktor.

use super::{Shot, WinInfo};
use objc2::msg_send;
use objc2::runtime::AnyObject;
use objc2_core_foundation::{CFArray, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    kCGColorSpaceSRGB, kCGNullWindowID, CGBitmapContextCreate, CGColorSpace, CGContext,
    CGDisplayBounds, CGDisplayCopyDisplayMode, CGDisplayMode, CGEvent, CGEventTapLocation, CGImage,
    CGImageAlphaInfo, CGImageByteOrderInfo, CGInterpolationQuality, CGMainDisplayID, CGPreflightScreenCaptureAccess,
    CGRequestScreenCaptureAccess, CGScrollEventUnit, CGWarpMouseCursorPosition, CGWindowImageOption,
    CGWindowListCopyWindowInfo, CGWindowListOption,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};
use tauri::WebviewWindow;

/// Ein Bildschirm in physischen Pixeln (wie Tauri ihn meldet) mit seinem Retina-Faktor.
#[derive(Clone, Copy)]
struct Mon {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    scale: f64,
}

static MONS: Mutex<Vec<Mon>> = Mutex::new(Vec::new());

/// Merkt sich die Bildschirme der aktuellen Aufnahme (x, y, w, h in Pixeln, Faktor).
pub fn set_monitors(list: &[(i32, i32, u32, u32, f64)]) {
    let v = list.iter().map(|&(x, y, w, h, scale)| Mon { x, y, w, h, scale: scale.max(1.0) }).collect();
    *MONS.lock().unwrap() = v;
}

/// Ersatz, falls noch keine Bildschirme bekannt sind: Faktor des Hauptbildschirms.
fn main_scale() -> f64 {
    let id = CGMainDisplayID();
    let b = CGDisplayBounds(id);
    let pw = CGDisplayCopyDisplayMode(id).map(|m| CGDisplayMode::pixel_width(Some(&m))).unwrap_or(0);
    if b.size.width > 0.0 && pw > 0 {
        (pw as f64 / b.size.width).max(1.0)
    } else {
        2.0
    }
}

/// Retina-Faktor an einem Punkt in physischen Pixeln.
fn scale_at_px(x: i32, y: i32) -> f64 {
    let mons = MONS.lock().unwrap();
    mons.iter()
        .find(|m| x >= m.x && y >= m.y && x < m.x + m.w as i32 && y < m.y + m.h as i32)
        .or(mons.first())
        .map(|m| m.scale)
        .unwrap_or_else(main_scale)
}

/// Retina-Faktor an einem Punkt in Punkten (macOS-Koordinaten).
fn scale_at_pt(x: f64, y: f64) -> f64 {
    let mons = MONS.lock().unwrap();
    mons.iter()
        .find(|m| {
            let (l, t) = (m.x as f64 / m.scale, m.y as f64 / m.scale);
            let (r, b) = (l + m.w as f64 / m.scale, t + m.h as f64 / m.scale);
            x >= l && y >= t && x < r && y < b
        })
        .or(mons.first())
        .map(|m| m.scale)
        .unwrap_or_else(main_scale)
}

/// Zeichnet ein CGImage in einen BGRA-Puffer der Größe w × h (sRGB).
fn to_bgra(img: &CGImage, w: u32, h: u32, opaque: bool) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
    let info = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0; // = BGRA
    let ctx = unsafe {
        CGBitmapContextCreate(buf.as_mut_ptr() as *mut c_void, w as usize, h as usize, 8, w as usize * 4, space.as_deref(), info)
    }
    .ok_or("Bildpuffer konnte nicht angelegt werden")?;
    CGContext::set_interpolation_quality(Some(&ctx), CGInterpolationQuality::High);
    CGContext::draw_image(Some(&ctx), CGRect::new(CGPoint::ZERO, CGSize::new(w as f64, h as f64)), Some(img));
    drop(ctx);
    if opaque {
        for px in buf.chunks_exact_mut(4) {
            px[3] = 255;
        }
    }
    Ok(buf)
}

/// Kopiert einen Bildschirmbereich (physische Pixel). Den Mauszeiger zeichnet macOS hier nicht mit.
pub fn grab(x: i32, y: i32, w: u32, h: u32, _with_cursor: bool) -> Result<Shot, String> {
    if w == 0 || h == 0 {
        return Err("Leerer Bereich".into());
    }
    let s = scale_at_px(x + w as i32 / 2, y + h as i32 / 2);
    let rect = CGRect::new(CGPoint::new(x as f64 / s, y as f64 / s), CGSize::new(w as f64 / s, h as f64 / s));
    #[allow(deprecated)]
    let img = objc2_core_graphics::CGWindowListCreateImage(
        rect,
        CGWindowListOption::OptionOnScreenOnly,
        kCGNullWindowID,
        CGWindowImageOption::BestResolution,
    )
    .ok_or("Bildschirm konnte nicht gelesen werden (Erlaubnis „Bildschirmaufnahme“ fehlt?)")?;
    Ok(Shot { x, y, w, h, bgra: to_bgra(&img, w, h, true)? })
}

/// NSWindow-Zeiger eines Tauri-Fensters (als Zahl, damit er zwischen Threads wandern darf).
fn ns_window(w: &WebviewWindow) -> Option<usize> {
    w.ns_window().ok().filter(|p| !p.is_null()).map(|p| p as usize)
}

/// Fotografiert ein eigenes Fenster – für --screenshot.
pub fn shoot_window(w: &WebviewWindow) -> Result<Shot, String> {
    let ns = ns_window(w).ok_or("Kein Fenster")?;
    let (tx, rx) = mpsc::channel();
    w.run_on_main_thread(move || {
        let num: isize = unsafe { msg_send![ns as *mut AnyObject, windowNumber] };
        let _ = tx.send(num);
    })
    .map_err(|e| e.to_string())?;
    let num = rx.recv().map_err(|e| e.to_string())?;
    let null_rect = CGRect::new(CGPoint::new(f64::INFINITY, f64::INFINITY), CGSize::ZERO);
    #[allow(deprecated)]
    let img = objc2_core_graphics::CGWindowListCreateImage(
        null_rect,
        CGWindowListOption::OptionIncludingWindow,
        num as u32,
        CGWindowImageOption::BoundsIgnoreFraming | CGWindowImageOption::BestResolution,
    )
    .ok_or("Fenster konnte nicht fotografiert werden")?;
    let (iw, ih) = (CGImage::width(Some(&img)) as u32, CGImage::height(Some(&img)) as u32);
    if iw == 0 || ih == 0 {
        return Err("Fensterbild ist leer".into());
    }
    Ok(Shot { x: 0, y: 0, w: iw, h: ih, bgra: to_bgra(&img, iw, ih, false)? })
}

/// Alle sichtbaren Fenster, oberstes zuerst (ohne eigene Fenster), in physischen Pixeln.
pub fn list_windows() -> Vec<WinInfo> {
    let mut out = Vec::new();
    let opts = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(arr) = CGWindowListCopyWindowInfo(opts, kCGNullWindowID) else { return out };
    // CFArray und NSArray sind dasselbe Objekt („toll-free bridged“).
    let arr: &NSArray<NSDictionary<NSString, AnyObject>> =
        unsafe { &*(&*arr as *const CFArray as *const NSArray<NSDictionary<NSString, AnyObject>>) };
    let me = std::process::id() as i64;
    let num = |d: &NSDictionary<NSString, AnyObject>, k: &str| -> Option<f64> {
        d.objectForKey(&NSString::from_str(k)).and_then(|o| o.downcast::<NSNumber>().ok()).map(|n| n.as_f64())
    };
    let text = |d: &NSDictionary<NSString, AnyObject>, k: &str| -> String {
        d.objectForKey(&NSString::from_str(k))
            .and_then(|o| o.downcast::<NSString>().ok())
            .map(|s| s.to_string())
            .unwrap_or_default()
    };
    for d in arr.iter() {
        if num(&d, "kCGWindowLayer").unwrap_or(1.0) != 0.0 {
            continue; // Menüleiste, Dock, schwebende Helfer
        }
        if num(&d, "kCGWindowOwnerPID").map(|p| p as i64) == Some(me) {
            continue;
        }
        if num(&d, "kCGWindowAlpha").unwrap_or(1.0) <= 0.01 {
            continue;
        }
        let Some(b) = d
            .objectForKey(&NSString::from_str("kCGWindowBounds"))
            .and_then(|o| o.downcast::<NSDictionary>().ok())
        else {
            continue;
        };
        let b: &NSDictionary<NSString, AnyObject> = unsafe { &*(&*b as *const NSDictionary as *const NSDictionary<NSString, AnyObject>) };
        let (Some(bx), Some(by), Some(bw), Some(bh)) = (num(b, "X"), num(b, "Y"), num(b, "Width"), num(b, "Height")) else {
            continue;
        };
        let mut title = text(&d, "kCGWindowName");
        if title.is_empty() {
            title = text(&d, "kCGWindowOwnerName");
        }
        let s = scale_at_pt(bx + bw / 2.0, by + bh / 2.0);
        let (x, y, w, h) = ((bx * s).round() as i32, (by * s).round() as i32, (bw * s).round() as i32, (bh * s).round() as i32);
        if w < 20 || h < 20 || title.is_empty() && w * h < 10000 {
            continue;
        }
        out.push(WinInfo { title, x, y, w, h });
    }
    out
}

/// Ein Scroll-Schritt nach unten: gut die Hälfte des Bereichs, damit genug Überlappung bleibt.
pub fn scroll_down(region_h: u32) {
    let (cx, cy) = cursor_pos();
    let s = scale_at_px(cx, cy);
    let step = ((region_h as f64 / s) * 0.55).clamp(40.0, 1200.0) as i32;
    if let Some(ev) = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 1, -step, 0, 0) {
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&ev));
    }
}

pub fn set_cursor(x: i32, y: i32) {
    let s = scale_at_px(x, y);
    let _ = CGWarpMouseCursorPosition(CGPoint::new(x as f64 / s, y as f64 / s));
}

pub fn cursor_pos() -> (i32, i32) {
    let p = CGEvent::new(None).map(|e| CGEvent::location(Some(&e))).unwrap_or(CGPoint::ZERO);
    let s = scale_at_pt(p.x, p.y);
    ((p.x * s).round() as i32, (p.y * s).round() as i32)
}

/// Fenster bei Aufnahmen unsichtbar machen (Countdown, Rahmen, Aufnahmeleiste).
pub fn exclude_window(w: &WebviewWindow) {
    if let Some(ns) = ns_window(w) {
        let _ = w.run_on_main_thread(move || unsafe {
            let _: () = msg_send![ns as *mut AnyObject, setSharingType: 0usize]; // NSWindowSharingNone
        });
    }
}

/// Overlay über Menüleiste und Dock legen und auf allen Schreibtischen zeigen.
pub fn raise_overlay(w: &WebviewWindow) {
    if let Some(ns) = ns_window(w) {
        let _ = w.run_on_main_thread(move || unsafe {
            let win = ns as *mut AnyObject;
            let _: () = msg_send![win, setLevel: 1000isize]; // NSScreenSaverWindowLevel
            // CanJoinAllSpaces | FullScreenAuxiliary
            let _: () = msg_send![win, setCollectionBehavior: (1usize << 0) | (1usize << 8)];
        });
    }
}

fn open_settings(pane: &str) {
    let url = format!("x-apple.systempreferences:com.apple.preference.security?{pane}");
    let _ = std::process::Command::new("open").arg(url).spawn();
}

static ASKED_CAPTURE: AtomicBool = AtomicBool::new(false);

/// macOS verlangt die Erlaubnis „Bildschirmaufnahme“. Beim ersten Mal fragt das System selbst.
pub fn ensure_capture_permission() -> Result<(), String> {
    if CGPreflightScreenCaptureAccess() {
        return Ok(());
    }
    if !ASKED_CAPTURE.swap(true, Ordering::SeqCst) {
        let _ = CGRequestScreenCaptureAccess();
    } else {
        open_settings("Privacy_ScreenCapture");
    }
    Err("Moon Snip braucht die Erlaubnis „Bildschirmaufnahme“: Systemeinstellungen → Datenschutz & Sicherheit → \
         Bildschirm- & Systemaudioaufnahme → Moon Snip einschalten, danach Moon Snip neu starten."
        .into())
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
    static kAXTrustedCheckOptionPrompt: *const c_void;
}

/// Für den Scroll-Screenshot (Mausrad senden) braucht es die Erlaubnis „Bedienungshilfen“.
pub fn ensure_input_permission() -> Result<(), String> {
    if unsafe { AXIsProcessTrusted() } {
        return Ok(());
    }
    unsafe {
        let key: &NSString = &*(kAXTrustedCheckOptionPrompt as *const NSString);
        let yes = NSNumber::new_bool(true);
        let dict = NSDictionary::<NSString, NSNumber>::from_slices(&[key], &[&*yes]);
        let _ = AXIsProcessTrustedWithOptions(&*dict as *const NSDictionary<NSString, NSNumber> as *const c_void);
    }
    Err("Für den Scroll-Screenshot braucht Moon Snip die Erlaubnis „Bedienungshilfen“: Systemeinstellungen → \
         Datenschutz & Sicherheit → Bedienungshilfen → Moon Snip einschalten."
        .into())
}
