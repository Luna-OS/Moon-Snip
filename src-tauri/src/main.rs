// Moon Snip – Screenshot- und Aufnahme-Werkzeug im Moon-Theme.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod capture;
mod ocr;
mod record;
mod scroll;
mod settings;
mod winkey;

use capture::{Shot, WinInfo};
use serde::{Deserialize, Serialize};
use settings::Settings;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{
    http::Response, image::Image, ipc::InvokeBody, AppHandle, Emitter, Manager, PhysicalPosition,
    PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// Gleiche Browser-Argumente für alle Fenster (WebView2 verlangt das).
/// Hält verdeckte Fenster am Zeichnen, damit --screenshot und Overlays zuverlässig sind.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion --disable-backgrounding-occluded-windows";

struct MonShot {
    shot: Shot,
    scale: f64,
}

struct Session {
    mode: String,
    monitors: Vec<MonShot>,
    windows: Vec<WinInfo>,
}

struct Pending {
    png: Vec<u8>,
    w: u32,
    h: u32,
    version: u64,
    mode: String,
    file: String,
}

struct AppState {
    settings_path: PathBuf,
    history_dir: PathBuf,
    settings: Mutex<Settings>,
    session: Mutex<Option<Session>>,
    pending: Mutex<Option<Pending>>,
    pins: Mutex<HashMap<u32, Vec<u8>>>,
    pin_counter: AtomicU32,
    pending_counter: AtomicU64,
    recording: Mutex<Option<record::Recording>>,
    record_region: Mutex<(i32, i32, u32, u32)>,
    shortcuts: Mutex<Vec<(Shortcut, String)>>,
    busy: AtomicBool,
    ready: AtomicBool,
    screenshot_mode: bool,
}

fn st(app: &AppHandle) -> tauri::State<'_, AppState> {
    app.state::<AppState>()
}

fn settings_of(app: &AppHandle) -> Settings {
    st(app).settings.lock().unwrap().clone()
}

fn window_builder<'a>(app: &'a AppHandle, label: &str, url: &str) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .additional_browser_args(BROWSER_ARGS)
        .background_color(tauri::window::Color(19, 15, 40, 255))
}

fn hwnd_of(w: &WebviewWindow) -> Option<windows::Win32::Foundation::HWND> {
    w.hwnd().ok().map(|h| windows::Win32::Foundation::HWND(h.0 as _))
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() + 0 && i + 2 <= b.len() - 1 {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn header(req: &tauri::ipc::Request<'_>, name: &str) -> Option<String> {
    req.headers().get(name).and_then(|v| v.to_str().ok()).map(percent_decode)
}

fn raw_body(req: &tauri::ipc::Request<'_>) -> Result<Vec<u8>, String> {
    match req.body() {
        InvokeBody::Raw(b) => Ok(b.clone()),
        _ => Err("Keine Bilddaten erhalten".into()),
    }
}

fn png_size(png: &[u8]) -> (u32, u32) {
    if png.len() > 24 && &png[1..4] == b"PNG" {
        let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
        let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
        (w, h)
    } else {
        (0, 0)
    }
}

// ---------------------------------------------------------------- Ausgabe

fn copy_rgba(w: u32, h: u32, rgba: Vec<u8>) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    cb.set_image(arboard::ImageData { width: w as usize, height: h as usize, bytes: rgba.into() })
        .map_err(|e| e.to_string())
}

fn encode(shot: &Shot, format: &str, quality: u8) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let rgba = shot.to_rgba();
    let mut out = Vec::new();
    match format {
        "jpg" | "jpeg" => {
            let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(10, 100))
                .write_image(&rgb, shot.w, shot.h, image::ExtendedColorType::Rgb8)
                .map_err(|e| e.to_string())?;
        }
        "webp" => {
            image::codecs::webp::WebPEncoder::new_lossless(&mut out)
                .write_image(&rgba, shot.w, shot.h, image::ExtendedColorType::Rgba8)
                .map_err(|e| e.to_string())?;
        }
        _ => return Ok(shot.to_png()),
    }
    Ok(out)
}

fn next_file_path(app: &AppHandle, mode: &str, ext: &str) -> Result<PathBuf, String> {
    let state = st(app);
    let mut s = state.settings.lock().unwrap();
    s.counter += 1;
    let dir = PathBuf::from(&s.save_folder);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Ordner nicht verfügbar: {}", e))?;
    let name = settings::file_name(&s.file_pattern, mode, s.counter, ext);
    let _ = settings::save(&state.settings_path, &s);
    Ok(settings::unique_path(&dir, &name))
}

fn history_add(app: &AppHandle, png: &[u8], shot: &Shot) -> String {
    let state = st(app);
    let dir = state.history_dir.clone();
    let _ = std::fs::create_dir_all(&dir);
    let stem = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f").to_string();
    let file = format!("{}.png", stem);
    let _ = std::fs::write(dir.join(&file), png);
    // kleines Vorschaubild für den Verlauf
    let scale = (320.0 / shot.w.max(shot.h) as f64).min(1.0);
    let (tw, th) = (((shot.w as f64) * scale).max(1.0) as u32, ((shot.h as f64) * scale).max(1.0) as u32);
    if let Some(img) = image::RgbaImage::from_raw(shot.w, shot.h, shot.to_rgba()) {
        let t = image::imageops::resize(&img, tw, th, image::imageops::FilterType::Triangle);
        let _ = t.save(dir.join(format!("{}.thumb.png", stem)));
    }
    // ältere Einträge löschen
    let limit = state.settings.lock().unwrap().history_limit.max(1) as usize;
    let mut items = history_files(&dir);
    if items.len() > limit {
        for old in items.drain(limit..) {
            let _ = std::fs::remove_file(dir.join(&old));
            let _ = std::fs::remove_file(dir.join(old.replace(".png", ".thumb.png")));
        }
    }
    file
}

fn history_files(dir: &PathBuf) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".png") && !n.ends_with(".thumb.png"))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v.reverse();
    v
}

fn set_pending(app: &AppHandle, png: Vec<u8>, w: u32, h: u32, mode: &str, file: String) -> u64 {
    let state = st(app);
    let v = state.pending_counter.fetch_add(1, Ordering::SeqCst) + 1;
    *state.pending.lock().unwrap() = Some(Pending { png, w, h, version: v, mode: mode.into(), file });
    v
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct CaptureEvent {
    version: u64,
    w: u32,
    h: u32,
    mode: String,
    saved: Option<String>,
    copied: bool,
    file: String,
}

/// Fragt in einem eigenen Thread, wohin der Screenshot gespeichert werden soll.
fn ask_and_save(app: &AppHandle, shot: &Shot, mode: &str, s: &Settings) {
    use tauri_plugin_dialog::DialogExt;
    let app = app.clone();
    let shot = shot.clone();
    let fmt = s.format.clone();
    let quality = s.jpg_quality;
    let suggested = next_file_path(&app, mode, &fmt).ok();
    std::thread::spawn(move || {
        let mut dlg = app
            .dialog()
            .file()
            .set_title("Screenshot speichern unter")
            .add_filter("PNG", &["png"])
            .add_filter("JPG", &["jpg", "jpeg"])
            .add_filter("WebP", &["webp"]);
        if let Some(p) = &suggested {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
                dlg = dlg.set_directory(d);
            }
            if let Some(n) = p.file_name() {
                dlg = dlg.set_file_name(n.to_string_lossy());
            }
        }
        let Some(target) = dlg.blocking_save_file().and_then(|f| f.into_path().ok()) else { return };
        let ext = target
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase().replace("jpeg", "jpg"))
            .unwrap_or_else(|| fmt.clone());
        let ext = if ["png", "jpg", "webp"].contains(&ext.as_str()) { ext } else { fmt };
        let msg = match encode(&shot, &ext, quality).and_then(|b| std::fs::write(&target, b).map_err(|e| e.to_string())) {
            Ok(_) => format!("Gespeichert: {}", target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
            Err(e) => format!("Speichern fehlgeschlagen: {e}"),
        };
        let _ = app.emit("toast", msg);
    });
}

/// Ein fertiger Screenshot: kopieren, im Verlauf ablegen, ggf. speichern, Editor öffnen.
fn finish_shot(app: &AppHandle, shot: Shot, mode: &str) {
    let s = settings_of(app);
    let png = shot.to_png();
    let copied = s.auto_copy && copy_rgba(shot.w, shot.h, shot.to_rgba()).is_ok();
    let file = history_add(app, &png, &shot);
    let mut saved = None;
    if s.auto_save {
        if let Ok(path) = next_file_path(app, mode, &s.format) {
            if let Ok(bytes) = encode(&shot, &s.format, s.jpg_quality) {
                if std::fs::write(&path, bytes).is_ok() {
                    saved = Some(path.to_string_lossy().into_owned());
                }
            }
        }
    }
    if s.ask_save_location {
        ask_and_save(app, &shot, mode, &s);
    }
    let version = set_pending(app, png, shot.w, shot.h, mode, file.clone());
    let ev = CaptureEvent { version, w: shot.w, h: shot.h, mode: mode.into(), saved, copied, file };
    let _ = app.emit("capture-ready", ev);
    if s.open_editor {
        show_main(app);
    }
}

// ---------------------------------------------------------------- Aufnahme-Ablauf

fn close_windows(app: &AppHandle, prefix: &str) {
    for (label, w) in app.webview_windows() {
        if label.starts_with(prefix) {
            let _ = w.destroy();
        }
    }
}

fn grab_monitors(app: &AppHandle) -> Vec<MonShot> {
    let mut out = Vec::new();
    if let Ok(mons) = app.available_monitors() {
        for m in mons {
            let p = m.position();
            let sz = m.size();
            if let Ok(shot) = capture::grab(p.x, p.y, sz.width, sz.height, false) {
                out.push(MonShot { shot, scale: m.scale_factor() });
            }
        }
    }
    out
}

fn begin_capture(app: AppHandle, mode: String) {
    let state = st(&app);
    // Läuft eine Aufnahme? Dann beendet derselbe Befehl sie.
    if mode == "record" && state.recording.lock().unwrap().is_some() {
        stop_recording(app.clone(), false);
        return;
    }
    if state.busy.swap(true, Ordering::SeqCst) {
        return;
    }
    let s = settings_of(&app);
    let mut hid = false;
    if let Some(w) = app.get_webview_window("main") {
        if w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false) {
            let _ = w.hide();
            hid = true;
        }
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(if hid { 230 } else { 40 }));
        if s.delay > 0 && mode != "color" {
            let cd = window_builder(&app, "countdown", &format!("countdown.html?s={}", s.delay))
                .decorations(false)
                .transparent(true)
                .background_color(tauri::window::Color(0, 0, 0, 0))
                .always_on_top(true)
                .skip_taskbar(true)
                .resizable(false)
                .shadow(false)
                .focused(false)
                .inner_size(220.0, 220.0)
                .center()
                .build();
            if let Ok(cd) = &cd {
                if let Some(h) = hwnd_of(cd) {
                    capture::exclude_from_capture(h);
                }
                let _ = cd.set_ignore_cursor_events(true);
            }
            std::thread::sleep(Duration::from_millis(s.delay as u64 * 1000));
            close_windows(&app, "countdown");
            std::thread::sleep(Duration::from_millis(150));
        }
        let monitors = grab_monitors(&app);
        if monitors.is_empty() {
            st(&app).busy.store(false, Ordering::SeqCst);
            return;
        }
        if mode == "fullscreen" {
            let all: Vec<Shot> = monitors.iter().map(|m| m.shot.clone()).collect();
            st(&app).busy.store(false, Ordering::SeqCst);
            finish_shot(&app, capture::compose(&all), "vollbild");
            return;
        }
        let rects: Vec<(i32, i32, u32, u32)> = monitors.iter().map(|m| (m.shot.x, m.shot.y, m.shot.w, m.shot.h)).collect();
        *st(&app).session.lock().unwrap() = Some(Session { mode: mode.clone(), monitors, windows: capture::list_windows() });
        for (i, (x, y, w, h)) in rects.into_iter().enumerate() {
            let built = window_builder(&app, &format!("overlay-{}", i), &format!("overlay.html?m={}", i))
                .title("Moon Snip – Auswahl")
                .decorations(false)
                .resizable(false)
                .skip_taskbar(true)
                .always_on_top(true)
                .shadow(false)
                .visible(false)
                .build();
            if let Ok(win) = built {
                let _ = win.set_position(PhysicalPosition::new(x, y));
                let _ = win.set_size(PhysicalSize::new(w, h));
            }
        }
    });
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OverlayInfo {
    mode: String,
    index: usize,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    scale: f64,
    windows: Vec<WinInfo>,
    magnifier: bool,
    dim: u32,
    record_format: String,
    animations: bool,
}

#[tauri::command]
fn overlay_info(app: AppHandle, index: usize) -> Result<OverlayInfo, String> {
    let s = settings_of(&app);
    let state = st(&app);
    let guard = state.session.lock().unwrap();
    let sess = guard.as_ref().ok_or("Keine Aufnahme aktiv")?;
    let m = sess.monitors.get(index).ok_or("Monitor fehlt")?;
    Ok(OverlayInfo {
        mode: sess.mode.clone(),
        index,
        x: m.shot.x,
        y: m.shot.y,
        w: m.shot.w,
        h: m.shot.h,
        scale: m.scale,
        windows: sess.windows.clone(),
        magnifier: s.magnifier,
        dim: s.dim,
        record_format: s.record_format.clone(),
        animations: s.animations,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FinishArgs {
    index: usize,
    mode: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    #[serde(default)]
    points: Vec<[f64; 2]>,
}

#[tauri::command]
fn overlay_finish(app: AppHandle, args: FinishArgs) -> Result<(), String> {
    let sess = st(&app).session.lock().unwrap().take();
    close_windows(&app, "overlay-");
    st(&app).busy.store(false, Ordering::SeqCst);
    let sess = sess.ok_or("Keine Aufnahme aktiv")?;
    let mode = args.mode.clone();
    if mode == "fullscreen" {
        let all: Vec<Shot> = sess.monitors.iter().map(|m| m.shot.clone()).collect();
        std::thread::spawn(move || finish_shot(&app, capture::compose(&all), "vollbild"));
        return Ok(());
    }
    let mon = sess.monitors.get(args.index).ok_or("Monitor fehlt")?;
    let (mut x, mut y, mut w, mut h) = (args.x, args.y, args.w, args.h);
    if !args.points.is_empty() {
        let xs = args.points.iter().map(|p| p[0]);
        let ys = args.points.iter().map(|p| p[1]);
        x = xs.clone().fold(f64::MAX, f64::min).floor();
        y = ys.clone().fold(f64::MAX, f64::min).floor();
        w = xs.fold(f64::MIN, f64::max).ceil() - x;
        h = ys.fold(f64::MIN, f64::max).ceil() - y;
    }
    let mut shot = mon.shot.crop(x.round() as i32, y.round() as i32, w.round().max(1.0) as i32, h.round().max(1.0) as i32);
    if !args.points.is_empty() {
        let ox = (shot.x - mon.shot.x) as f64;
        let oy = (shot.y - mon.shot.y) as f64;
        let pts: Vec<(f64, f64)> = args.points.iter().map(|p| (p[0] - ox, p[1] - oy)).collect();
        shot.mask_polygon(&pts);
    }
    let mon_rect = (mon.shot.x, mon.shot.y, mon.shot.w, mon.shot.h);
    match mode.as_str() {
        "record" => start_recording(&app, shot.x, shot.y, shot.w, shot.h, mon_rect),
        "scroll" => {
            let (sx, sy, sw, sh) = (shot.x, shot.y, shot.w, shot.h);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(250));
                match scroll::run(sx, sy, sw, sh) {
                    Ok(s) => finish_shot(&app, s, "scroll"),
                    Err(e) => {
                        let _ = app.emit("toast", format!("Scroll-Screenshot fehlgeschlagen: {}", e));
                    }
                }
            });
        }
        "ocr" => {
            std::thread::spawn(move || {
                let lang = settings_of(&app).ocr_language;
                let res = ocr::recognize(&shot, &lang);
                if let Ok(text) = &res {
                    if let Ok(mut cb) = arboard::Clipboard::new() {
                        let _ = cb.set_text(text.clone());
                    }
                }
                let png = shot.to_png();
                set_pending(&app, png, shot.w, shot.h, "ocr", String::new());
                let _ = app.emit("ocr-result", res.unwrap_or_else(|e| format!("⚠ {}", e)));
                show_main(&app);
            });
        }
        _ => {
            let label = match mode.as_str() {
                "window" => "fenster",
                "monitor" => "monitor",
                "freeform" => "freiform",
                _ => "bereich",
            }
            .to_string();
            std::thread::spawn(move || finish_shot(&app, shot, &label));
        }
    }
    Ok(())
}

#[tauri::command]
fn overlay_cancel(app: AppHandle) {
    st(&app).session.lock().unwrap().take();
    close_windows(&app, "overlay-");
    st(&app).busy.store(false, Ordering::SeqCst);
}

#[tauri::command]
fn overlay_color(app: AppHandle, hex: String) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    cb.set_text(hex.clone()).map_err(|e| e.to_string())?;
    let _ = app.emit("toast", format!("Farbe {} kopiert", hex));
    Ok(())
}

#[tauri::command]
fn start_capture(app: AppHandle, mode: String) {
    begin_capture(app, mode);
}

// ---------------------------------------------------------------- Bildschirmaufnahme

fn start_recording(app: &AppHandle, x: i32, y: i32, w: u32, h: u32, mon: (i32, i32, u32, u32)) {
    let s = settings_of(app);
    let gif = s.record_format == "gif";
    let path = match next_file_path(app, "aufnahme", if gif { "gif" } else { "mp4" }) {
        Ok(p) => p,
        Err(e) => {
            let _ = app.emit("toast", e);
            return;
        }
    };
    let rec = record::start(record::Params {
        x,
        y,
        w,
        h,
        fps: if gif { s.gif_fps } else { s.record_fps },
        cursor: s.record_cursor,
        gif,
        path,
    });
    *st(app).recording.lock().unwrap() = Some(rec);
    *st(app).record_region.lock().unwrap() = (x, y, w, h);

    // violetter Rahmen außerhalb des Bereichs (wird nicht mit aufgenommen)
    let m = 4;
    if let Ok(fw) = window_builder(app, "frame", "frame.html")
        .decorations(false)
        .transparent(true)
        .background_color(tauri::window::Color(0, 0, 0, 0))
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .focused(false)
        .visible(false)
        .build()
    {
        let _ = fw.set_position(PhysicalPosition::new(x - m, y - m));
        let _ = fw.set_size(PhysicalSize::new(w + 2 * m as u32, h + 2 * m as u32));
        let _ = fw.set_ignore_cursor_events(true);
        if let Some(hw) = hwnd_of(&fw) {
            capture::exclude_from_capture(hw);
        }
        let _ = fw.show();
    }
    // Aufnahmeleiste unter (oder über) dem Bereich
    let scale = app
        .monitor_from_point(x as f64, y as f64)
        .ok()
        .flatten()
        .map(|mm| mm.scale_factor())
        .unwrap_or(1.0);
    let (bw, bh) = ((340.0 * scale) as i32, (60.0 * scale) as i32);
    let bx = (x + w as i32 / 2 - bw / 2).clamp(mon.0, mon.0 + mon.2 as i32 - bw);
    let below = y + h as i32 + 14;
    let by = if below + bh < mon.1 + mon.3 as i32 {
        below
    } else if y - bh - 14 > mon.1 {
        y - bh - 14
    } else {
        y + 14
    };
    if let Ok(rw) = window_builder(app, "recorder", &format!("recorder.html?f={}", if gif { "GIF" } else { "MP4" }))
        .title("Moon Snip – Aufnahme")
        .decorations(false)
        .transparent(true)
        .background_color(tauri::window::Color(0, 0, 0, 0))
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .focused(false)
        .visible(false)
        .build()
    {
        let _ = rw.set_position(PhysicalPosition::new(bx, by));
        let _ = rw.set_size(PhysicalSize::new(bw as u32, bh as u32));
        if let Some(hw) = hwnd_of(&rw) {
            capture::exclude_from_capture(hw);
        }
        let _ = rw.show();
    }
}

#[derive(Serialize, Clone)]
struct RecordDone {
    ok: bool,
    path: String,
    message: String,
}

fn stop_recording(app: AppHandle, cancel: bool) {
    let rec = st(&app).recording.lock().unwrap().take();
    close_windows(&app, "frame");
    close_windows(&app, "recorder");
    if let Some(mut rec) = rec {
        if cancel {
            rec.cancel.store(true, Ordering::SeqCst);
        }
        rec.stop.store(true, Ordering::SeqCst);
        std::thread::spawn(move || {
            let res = rec.handle.take().map(|h| h.join().unwrap_or(Err("Absturz".into())));
            let done = match res {
                Some(Ok(p)) => RecordDone { ok: true, path: p.to_string_lossy().into_owned(), message: "Aufnahme gespeichert".into() },
                Some(Err(e)) => RecordDone { ok: false, path: rec.path.to_string_lossy().into_owned(), message: e },
                None => RecordDone { ok: false, path: String::new(), message: "Keine Aufnahme".into() },
            };
            if !cancel {
                let _ = app.emit("record-done", done);
                show_main(&app);
            }
        });
    }
}

#[tauri::command]
fn record_stop(app: AppHandle) {
    stop_recording(app, false);
}

#[tauri::command]
fn record_cancel(app: AppHandle) {
    stop_recording(app, true);
}

#[tauri::command]
fn record_pause(app: AppHandle) -> bool {
    if let Some(r) = st(&app).recording.lock().unwrap().as_ref() {
        let now = !r.paused.load(Ordering::SeqCst);
        r.paused.store(now, Ordering::SeqCst);
        return now;
    }
    false
}

// ---------------------------------------------------------------- Editor-Befehle

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PendingInfo {
    version: u64,
    w: u32,
    h: u32,
    mode: String,
    file: String,
}

#[tauri::command]
fn pending_info(app: AppHandle) -> Option<PendingInfo> {
    st(&app)
        .pending
        .lock()
        .unwrap()
        .as_ref()
        .map(|p| PendingInfo { version: p.version, w: p.w, h: p.h, mode: p.mode.clone(), file: p.file.clone() })
}

#[tauri::command]
fn copy_image(request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let shot = capture::decode(&raw_body(&request)?)?;
    copy_rgba(shot.w, shot.h, shot.to_rgba())
}

/// Speichert fertige Bytes (vom Editor kodiert). Ohne x-path wird das Dateinamen-Muster benutzt.
#[tauri::command]
fn save_image(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let bytes = raw_body(&request)?;
    let ext = header(&request, "x-ext").unwrap_or_else(|| "png".into());
    let path = match header(&request, "x-path") {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => next_file_path(&app, &header(&request, "x-mode").unwrap_or_else(|| "bild".into()), &ext)?,
    };
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
async fn ocr_image(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let shot = capture::decode(&raw_body(&request)?)?;
    let lang = settings_of(&app).ocr_language;
    ocr::recognize(&shot, &lang)
}

#[tauri::command]
fn ocr_languages() -> String {
    ocr::languages()
}

#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).map_err(|e| e.to_string())
}

#[tauri::command]
fn pin_image(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<u32, String> {
    let png = raw_body(&request)?;
    let (w, h) = png_size(&png);
    let state = st(&app);
    let id = state.pin_counter.fetch_add(1, Ordering::SeqCst) + 1;
    state.pins.lock().unwrap().insert(id, png);
    let (scale, mw, mh) = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| (m.scale_factor(), m.size().width as f64, m.size().height as f64))
        .unwrap_or((1.0, 1920.0, 1080.0));
    let mut lw = w.max(60) as f64 / scale;
    let mut lh = h.max(40) as f64 / scale;
    let fit = (mw * 0.8 / scale / lw).min(mh * 0.8 / scale / lh).min(1.0);
    lw *= fit;
    lh *= fit;
    let app2 = app.clone();
    std::thread::spawn(move || {
        let _ = window_builder(&app2, &format!("pin-{}", id), &format!("pin.html?id={}", id))
            .title("Moon Snip – Angeheftet")
            .decorations(false)
            .always_on_top(true)
            .resizable(true)
            .shadow(true)
            .inner_size(lw, lh)
            .min_inner_size(40.0, 30.0)
            .center()
            .build();
    });
    Ok(id)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryItem {
    file: String,
    thumb: String,
    time: String,
    w: u32,
    h: u32,
    bytes: u64,
}

#[tauri::command]
fn history_list(app: AppHandle) -> Vec<HistoryItem> {
    let dir = st(&app).history_dir.clone();
    history_files(&dir)
        .into_iter()
        .map(|f| {
            let path = dir.join(&f);
            let mut head = [0u8; 32];
            let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if let Ok(mut file) = std::fs::File::open(&path) {
                use std::io::Read;
                let _ = file.read(&mut head);
            }
            let (w, h) = png_size(&head);
            let time = chrono::NaiveDateTime::parse_from_str(&f[..15.min(f.len())], "%Y%m%d-%H%M%S")
                .map(|t| t.format("%d.%m.%Y %H:%M").to_string())
                .unwrap_or_default();
            HistoryItem { thumb: f.replace(".png", ".thumb.png"), file: f, time, w, h, bytes }
        })
        .collect()
}

#[tauri::command]
fn history_open(app: AppHandle, file: String) -> Result<PendingInfo, String> {
    let dir = st(&app).history_dir.clone();
    let png = std::fs::read(dir.join(&file)).map_err(|e| e.to_string())?;
    let (w, h) = png_size(&png);
    let version = set_pending(&app, png, w, h, "verlauf", file.clone());
    Ok(PendingInfo { version, w, h, mode: "verlauf".into(), file })
}

#[tauri::command]
fn history_delete(app: AppHandle, file: String) {
    let dir = st(&app).history_dir.clone();
    let _ = std::fs::remove_file(dir.join(&file));
    let _ = std::fs::remove_file(dir.join(file.replace(".png", ".thumb.png")));
}

#[tauri::command]
fn history_clear(app: AppHandle) {
    let dir = st(&app).history_dir.clone();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
}

#[tauri::command]
fn history_folder(app: AppHandle) {
    let dir = st(&app).history_dir.clone();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
}

#[tauri::command]
fn open_folder(path: String) {
    let _ = std::fs::create_dir_all(&path);
    let _ = std::process::Command::new("explorer").arg(path).spawn();
}

#[tauri::command]
fn reveal_file(path: String) {
    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", path)).spawn();
}

// ---------------------------------------------------------------- Einstellungen

#[tauri::command]
fn get_settings(app: AppHandle) -> Settings {
    settings_of(&app)
}

#[tauri::command]
fn preview_filename(pattern: String) -> String {
    settings::file_name(&pattern, "bereich", 1, "png")
}

#[tauri::command]
fn save_settings(app: AppHandle, new: Settings) -> Result<Vec<String>, String> {
    let state = st(&app);
    let old = state.settings.lock().unwrap().clone();
    let mut new = new;
    new.counter = old.counter;
    settings::save(&state.settings_path, &new)?;
    *state.settings.lock().unwrap() = new.clone();
    if old.autostart != new.autostart {
        use tauri_plugin_autostart::ManagerExt;
        let al = app.autolaunch();
        let _ = if new.autostart { al.enable() } else { al.disable() };
    }
    Ok(apply_hotkeys(&app))
}

/// Registriert alle globalen Hotkeys neu. Gibt die zurück, die nicht frei waren.
fn apply_hotkeys(app: &AppHandle) -> Vec<String> {
    let s = settings_of(app);
    winkey::set_enabled(s.override_win_shift_s);
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let mut list = Vec::new();
    let mut failed = Vec::new();
    for (action, key) in s.hotkeys.pairs() {
        if key.trim().is_empty() {
            continue;
        }
        match key.parse::<Shortcut>() {
            Ok(sc) => {
                if gs.register(sc).is_ok() {
                    list.push((sc, action.to_string()));
                } else {
                    failed.push(key);
                }
            }
            Err(_) => failed.push(key),
        }
    }
    *st(app).shortcuts.lock().unwrap() = list;
    failed
}

#[tauri::command]
fn diag(msg: String) {
    eprintln!("{msg}");
}

#[tauri::command]
fn app_ready(app: AppHandle) {
    st(&app).ready.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn is_screenshot_mode(app: AppHandle) -> bool {
    st(&app).screenshot_mode
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
fn hide_main(app: AppHandle) {
    let s = settings_of(&app);
    if let Some(w) = app.get_webview_window("main") {
        if s.close_to_tray {
            let _ = w.hide();
        } else {
            app.exit(0);
        }
    }
}

// ---------------------------------------------------------------- Bilder für die Seiten

fn serve(app: &AppHandle, path: &str) -> (Vec<u8>, &'static str) {
    let state = st(app);
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match parts.as_slice() {
        ["shot", i] => {
            let i: usize = i.parse().unwrap_or(0);
            if let Some(sess) = state.session.lock().unwrap().as_ref() {
                if let Some(m) = sess.monitors.get(i) {
                    return (m.shot.to_bmp(), "image/bmp");
                }
            }
        }
        ["pending", ..] => {
            if let Some(p) = state.pending.lock().unwrap().as_ref() {
                return (p.png.clone(), "image/png");
            }
        }
        ["pin", id] => {
            let id: u32 = id.parse().unwrap_or(0);
            if let Some(p) = state.pins.lock().unwrap().get(&id) {
                return (p.clone(), "image/png");
            }
        }
        ["history", f] => {
            let f = percent_decode(f);
            if !f.contains("..") {
                if let Ok(b) = std::fs::read(state.history_dir.join(f)) {
                    return (b, "image/png");
                }
            }
        }
        ["selftest"] => return (include_bytes!("../icons/32x32.png").to_vec(), "image/png"),
        ["bg", ..] => {
            let p = state.settings.lock().unwrap().custom_background.clone();
            if let Ok(b) = std::fs::read(&p) {
                let mime = if p.to_lowercase().ends_with(".png") { "image/png" } else { "image/jpeg" };
                return (b, mime);
            }
        }
        _ => {}
    }
    (Vec::new(), "text/plain")
}

// ---------------------------------------------------------------- Start

/// Tasten wie "Ctrl+Shift+S" lesbar machen ("Strg+Umschalt+S").
fn pretty_key(k: &str) -> String {
    k.split('+')
        .map(|p| match p.trim() {
            "Ctrl" | "Control" | "CommandOrControl" => "Strg",
            "Shift" => "Shift",
            "Super" | "Meta" | "Win" => "Win",
            "PrintScreen" => "Druck",
            o => o,
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Wo zuletzt aufs Tray-Symbol geklickt wurde (physische Pixel).
static TRAY_POS: Mutex<(f64, f64)> = Mutex::new((0.0, 0.0));

/// Das Moon-Menü am Tray-Symbol öffnen (eigenes Fenster statt Windows-Menü).
fn open_tray_menu(app: &AppHandle, x: f64, y: f64) {
    *TRAY_POS.lock().unwrap() = (x, y);
    if let Some(w) = app.get_webview_window("traymenu") {
        let _ = w.emit("traymenu-show", ());
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = window_builder(&app, "traymenu", "traymenu.html")
            .title("Moon Snip")
            .decorations(false)
            .transparent(true)
            .background_color(tauri::window::Color(0, 0, 0, 0))
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .shadow(false)
            .visible(false)
            .inner_size(316.0, 520.0)
            .build();
    });
}

/// Die Seite meldet ihre Größe: Fenster neben dem Tray-Symbol zeigen.
#[tauri::command]
fn traymenu_place(app: AppHandle, w: f64, h: f64) {
    let Some(win) = app.get_webview_window("traymenu") else { return };
    let (x, y) = *TRAY_POS.lock().unwrap();
    let mon = app.monitor_from_point(x, y).ok().flatten().or_else(|| app.primary_monitor().ok().flatten());
    let scale = mon.as_ref().map(|m| m.scale_factor()).unwrap_or(1.0);
    let pw = (w * scale).round();
    let ph = (h * scale).round();
    let mut px = x - pw + 10.0 * scale;
    let mut py = y - ph + 10.0 * scale;
    if let Some(m) = &mon {
        let wa = m.work_area();
        let (ax, ay) = (wa.position.x as f64, wa.position.y as f64);
        let (aw, ah) = (wa.size.width as f64, wa.size.height as f64);
        if y < ay {
            py = ay; // Taskleiste oben
        }
        px = px.max(ax).min(ax + aw - pw);
        py = py.max(ay).min(ay + ah - ph);
    }
    let _ = win.set_position(PhysicalPosition::new(px as i32, py as i32));
    let _ = win.set_size(PhysicalSize::new(pw as u32, ph as u32));
    let _ = win.set_position(PhysicalPosition::new(px as i32, py as i32));
    let _ = win.show();
    let _ = win.set_focus();
}

#[tauri::command]
fn traymenu_hide(app: AppHandle) {
    if let Some(w) = app.get_webview_window("traymenu") {
        let _ = w.hide();
    }
}

#[tauri::command]
fn traymenu_action(app: AppHandle, id: String) {
    traymenu_hide(app.clone());
    tray_action(&app, &id);
}

fn tray_action(app: &AppHandle, id: &str) {
    match id {
        "quit" => app.exit(0),
        "open" => show_main(app),
        "pick-folder" => pick_save_folder(app),
        "open-folder" => {
            let dir = settings_of(app).save_folder;
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::process::Command::new("explorer").arg(dir).spawn();
        }
        "hotkeys" | "history" | "settings" => {
            let _ = app.emit("navigate", id);
            show_main(app);
        }
        _ => begin_capture(app.clone(), id.to_string()),
    }
}

/// Speicherort per Ordner-Dialog wählen (aus dem Tray).
fn pick_save_folder(app: &AppHandle) {
    use tauri_plugin_dialog::DialogExt;
    let app = app.clone();
    std::thread::spawn(move || {
        let current = settings_of(&app).save_folder;
        let mut dlg = app.dialog().file().set_title("Speicherort für Screenshots wählen");
        if std::path::Path::new(&current).is_dir() {
            dlg = dlg.set_directory(&current);
        }
        let Some(dir) = dlg.blocking_pick_folder().and_then(|f| f.into_path().ok()) else { return };
        let state = st(&app);
        let updated = {
            let mut s = state.settings.lock().unwrap();
            s.save_folder = dir.to_string_lossy().into_owned();
            s.auto_save = true;
            s.ask_save_location = false;
            s.clone()
        };
        let _ = settings::save(&state.settings_path, &updated);
        let _ = app.emit("settings-changed", ());
        let _ = app.emit("toast", format!("Screenshots werden gespeichert in: {}", updated.save_folder));
    });
}

/// Hauptfenster ein-/ausblenden (Klick aufs Tray-Symbol).
fn toggle_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let visible = w.is_visible().unwrap_or(false);
        let minimized = w.is_minimized().unwrap_or(false);
        let focused = w.is_focused().unwrap_or(false);
        if visible && !minimized && focused {
            let _ = w.hide();
        } else {
            show_main(app);
        }
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    TrayIconBuilder::with_id("moon")
        .icon(Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        .tooltip("Moon Snip – Klick: öffnen · Rechtsklick: Menü")
        .on_tray_icon_event(|tray, e| match e {
            TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => toggle_main(tray.app_handle()),
            TrayIconEvent::Click { button: MouseButton::Right, button_state: MouseButtonState::Up, position, .. } => {
                open_tray_menu(tray.app_handle(), position.x, position.y)
            }
            _ => {}
        })
        .build(app)?;
    Ok(())
}

/// Autostart-Eintrag an die Einstellung angleichen (auch nach Update/Verschieben der EXE).
fn sync_autostart(app: &AppHandle) {
    use tauri_plugin_autostart::ManagerExt;
    let want = st(app).settings.lock().unwrap().autostart;
    let al = app.autolaunch();
    let _ = if want { al.enable() } else if al.is_enabled().unwrap_or(false) { al.disable() } else { Ok(()) };
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let shot_path = args.iter().position(|a| a == "--screenshot").and_then(|i| args.get(i + 1)).cloned();
    // Nur zum Prüfen: Text in einem Bild erkennen, ausgeben und beenden.
    if let Some(file) = args.iter().position(|a| a == "--ocr").and_then(|i| args.get(i + 1)) {
        let res = std::fs::read(file).map_err(|e| e.to_string()).and_then(|b| capture::decode(&b)).and_then(|shot| ocr::recognize(&shot, "auto"));
        match res {
            Ok(t) => {
                println!("{t}");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
    let start_hidden = args.iter().any(|a| a == "--hidden");
    // Nur zum Prüfen: statt des Hauptfensters ein anderes Fenster fotografieren (z. B. traymenu).
    let shot_window = args.iter().position(|a| a == "--shot-window").and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| "main".into());
    let screenshot_mode = shot_path.is_some();

    let mut builder = tauri::Builder::default();
    if !screenshot_mode {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)));
    }
    builder
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        let action = st(app)
                            .shortcuts
                            .lock()
                            .unwrap()
                            .iter()
                            .find(|(s, _)| s.id() == shortcut.id())
                            .map(|(_, a)| a.clone());
                        if let Some(a) = action {
                            begin_capture(app.clone(), a);
                        }
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .register_asynchronous_uri_scheme_protocol("moon", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_string();
            std::thread::spawn(move || {
                let (body, mime) = serve(&app, &path);
                let status = if body.is_empty() { 404 } else { 200 };
                let resp = Response::builder()
                    .status(status)
                    .header("Content-Type", mime)
                    .header("Access-Control-Allow-Origin", "*")
                    .header("Cache-Control", "no-store")
                    .body(body)
                    .unwrap();
                responder.respond(resp);
            });
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let config_dir = app.path().app_config_dir().unwrap_or_else(|_| PathBuf::from("."));
            let data_dir = app.path().app_data_dir().unwrap_or_else(|_| PathBuf::from("."));
            let settings_path = config_dir.join("settings.json");
            let loaded = settings::load(&settings_path);
            if !settings_path.exists() && !screenshot_mode {
                let _ = settings::save(&settings_path, &loaded);
            }
            app.manage(AppState {
                settings_path,
                history_dir: data_dir.join("history"),
                settings: Mutex::new(loaded),
                session: Mutex::new(None),
                pending: Mutex::new(None),
                pins: Mutex::new(HashMap::new()),
                pin_counter: AtomicU32::new(0),
                pending_counter: AtomicU64::new(0),
                recording: Mutex::new(None),
                record_region: Mutex::new((0, 0, 0, 0)),
                shortcuts: Mutex::new(Vec::new()),
                busy: AtomicBool::new(false),
                ready: AtomicBool::new(false),
                screenshot_mode,
            });

            let url = if screenshot_mode { "index.html?shot=1" } else { "index.html" };
            let main = window_builder(&handle, "main", url)
                .title("Moon Snip")
                .inner_size(1120.0, 740.0)
                .min_inner_size(820.0, 560.0)
                .decorations(false)
                .shadow(true)
                .center()
                .visible(!start_hidden)
                .focused(!screenshot_mode)
                .always_on_bottom(screenshot_mode)
                .build()?;
            let _ = main.set_icon(Image::from_bytes(include_bytes!("../icons/128x128.png"))?);

            if let Some(path) = shot_path.clone() {
                // Prüf-Modus: Fenster fotografieren und beenden.
                let shot_window = shot_window.clone();
                if shot_window == "traymenu" {
                    open_tray_menu(&handle, 400.0, 900.0);
                }
                std::thread::spawn(move || {
                    let started = std::time::Instant::now();
                    while !st(&handle).ready.load(Ordering::SeqCst) && started.elapsed() < Duration::from_secs(20) {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    std::thread::sleep(Duration::from_millis(1200));
                    let mut code = 1;
                    if let Some(w) = handle.get_webview_window(&shot_window) {
                        if let Some(hwnd) = hwnd_of(&w) {
                            if let Ok(shot) = capture::print_window(hwnd) {
                                if let Some(dir) = PathBuf::from(&path).parent() {
                                    let _ = std::fs::create_dir_all(dir);
                                }
                                if std::fs::write(&path, shot.to_png()).is_ok() {
                                    code = 0;
                                }
                            }
                        }
                    }
                    std::process::exit(code);
                });
                return Ok(());
            }

            build_tray(&handle)?;
            sync_autostart(&handle);
            let failed = apply_hotkeys(&handle);
            if !failed.is_empty() {
                // Hinweis in der App, sobald sie bereit ist.
                let h = handle.clone();
                let list = failed.iter().map(|k| pretty_key(k)).collect::<Vec<_>>().join(", ");
                std::thread::spawn(move || {
                    for _ in 0..200 {
                        if st(&h).ready.load(Ordering::SeqCst) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    let _ = h.emit("toast", format!("Hotkey schon von einem anderen Programm belegt: {list} – in den Einstellungen ändern"));
                });
            }
            let h2 = handle.clone();
            winkey::install(move || begin_capture(h2.clone(), "region".into()));
            Ok(())
        })
        .on_window_event(|window, event| {
            let label = window.label().to_string();
            match event {
                WindowEvent::CloseRequested { api, .. } if label == "main" => {
                    let app = window.app_handle();
                    if !st(app).screenshot_mode && settings_of(app).close_to_tray {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
                WindowEvent::Destroyed if label.starts_with("pin-") => {
                    if let Ok(id) = label[4..].parse::<u32>() {
                        st(window.app_handle()).pins.lock().unwrap().remove(&id);
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            start_capture,
            overlay_info,
            overlay_finish,
            overlay_cancel,
            overlay_color,
            record_stop,
            record_cancel,
            record_pause,
            pending_info,
            copy_image,
            save_image,
            ocr_image,
            ocr_languages,
            copy_text,
            pin_image,
            history_list,
            history_open,
            history_delete,
            history_clear,
            history_folder,
            open_folder,
            reveal_file,
            get_settings,
            save_settings,
            preview_filename,
            app_ready,
            diag,
            traymenu_place,
            traymenu_hide,
            traymenu_action,
            is_screenshot_mode,
            quit_app,
            hide_main,
        ])
        .build(tauri::generate_context!())
        .expect("Moon Snip konnte nicht starten")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                // Fenster schließen beendet nicht (Tray); nur "Beenden" mit Code tut es.
                if code.is_none() && !st(app).screenshot_mode {
                    api.prevent_exit();
                }
            }
        });
}
