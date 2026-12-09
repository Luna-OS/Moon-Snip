//! Bildschirm abgreifen (GDI), Fenster finden, Bilder zuschneiden und kodieren.
//! Alle Koordinaten sind physische Pixel im virtuellen Desktop.

use serde::Serialize;
use std::ffi::c_void;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Ein Bild als BGRA (von oben nach unten, 4 Byte pro Pixel).
#[derive(Clone)]
pub struct Shot {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WinInfo {
    pub title: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

fn bitmap_info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // von oben nach unten
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Kopiert einen Bildschirmbereich (optional mit Mauszeiger).
pub fn grab(x: i32, y: i32, w: u32, h: u32, with_cursor: bool) -> Result<Shot, String> {
    if w == 0 || h == 0 {
        return Err("Leerer Bereich".into());
    }
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let info = bitmap_info(w as i32, h as i32);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(mem), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            .map_err(|e| e.to_string())?;
        let old = SelectObject(mem, bmp.into());
        let ok = BitBlt(mem, 0, 0, w as i32, h as i32, Some(screen), x, y, SRCCOPY | CAPTUREBLT);
        if with_cursor {
            draw_cursor(mem, x, y);
        }
        let _ = GdiFlush();
        let len = (w * h * 4) as usize;
        let mut out = vec![0u8; len];
        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(bits as *const u8, out.as_mut_ptr(), len);
        }
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        ok.map_err(|e| e.to_string())?;
        for px in out.chunks_exact_mut(4) {
            px[3] = 255;
        }
        Ok(Shot { x, y, w, h, bgra: out })
    }
}

unsafe fn draw_cursor(mem: HDC, ox: i32, oy: i32) {
    let mut ci = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
    if GetCursorInfo(&mut ci).is_err() || ci.flags.0 & CURSOR_SHOWING.0 == 0 {
        return;
    }
    let icon = HICON(ci.hCursor.0);
    let mut ii = ICONINFO::default();
    let (hx, hy) = if GetIconInfo(icon, &mut ii).is_ok() {
        if !ii.hbmMask.is_invalid() {
            let _ = DeleteObject(ii.hbmMask.into());
        }
        if !ii.hbmColor.is_invalid() {
            let _ = DeleteObject(ii.hbmColor.into());
        }
        (ii.xHotspot as i32, ii.yHotspot as i32)
    } else {
        (0, 0)
    };
    let _ = DrawIconEx(mem, ci.ptScreenPos.x - ox - hx, ci.ptScreenPos.y - oy - hy, icon, 0, 0, 0, None, DI_NORMAL);
}

/// Fotografiert ein Fenster selbst (auch wenn es verdeckt ist) – für --screenshot.
pub fn print_window(hwnd: HWND) -> Result<Shot, String> {
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).map_err(|e| e.to_string())?;
        let w = (r.right - r.left).max(1);
        let h = (r.bottom - r.top).max(1);
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let info = bitmap_info(w, h);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(mem), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            .map_err(|e| e.to_string())?;
        let old = SelectObject(mem, bmp.into());
        let ok = PrintWindow(hwnd, mem, PRINT_WINDOW_FLAGS(2)); // PW_RENDERFULLCONTENT
        let _ = GdiFlush();
        let len = (w * h * 4) as usize;
        let mut out = vec![0u8; len];
        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(bits as *const u8, out.as_mut_ptr(), len);
        }
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if !ok.as_bool() {
            return Err("PrintWindow fehlgeschlagen".into());
        }
        for px in out.chunks_exact_mut(4) {
            px[3] = 255;
        }
        Ok(Shot { x: r.left, y: r.top, w: w as u32, h: h as u32, bgra: out })
    }
}

/// Alle sichtbaren Fenster, oberstes zuerst (ohne eigene Fenster).
pub fn list_windows() -> Vec<WinInfo> {
    let mut list: Vec<WinInfo> = Vec::new();
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        let list = &mut *(lp.0 as *mut Vec<WinInfo>);
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return TRUE;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TOOLWINDOW.0 != 0 {
            return TRUE;
        }
        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut c_void, 4);
        if cloaked != 0 {
            return TRUE;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            return TRUE;
        }
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(hwnd, &mut buf);
        let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        let mut r = RECT::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut RECT as *mut c_void,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_err()
        {
            let _ = GetWindowRect(hwnd, &mut r);
        }
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w < 20 || h < 20 || title.is_empty() && w * h < 10000 {
            return TRUE;
        }
        list.push(WinInfo { title, x: r.left, y: r.top, w, h });
        TRUE
    }
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut list as *mut Vec<WinInfo> as isize));
    }
    list
}

impl Shot {
    /// Ausschnitt (Koordinaten relativ zum Bild), wird auf das Bild begrenzt.
    pub fn crop(&self, x: i32, y: i32, w: i32, h: i32) -> Shot {
        let x0 = x.clamp(0, self.w as i32);
        let y0 = y.clamp(0, self.h as i32);
        let x1 = (x + w).clamp(0, self.w as i32);
        let y1 = (y + h).clamp(0, self.h as i32);
        let (cw, ch) = ((x1 - x0).max(1) as u32, (y1 - y0).max(1) as u32);
        let mut out = vec![0u8; (cw * ch * 4) as usize];
        for row in 0..ch {
            let sy = (y0 as u32 + row).min(self.h - 1);
            let src = ((sy * self.w + x0 as u32) * 4) as usize;
            let dst = (row * cw * 4) as usize;
            let n = (cw * 4) as usize;
            if src + n <= self.bgra.len() {
                out[dst..dst + n].copy_from_slice(&self.bgra[src..src + n]);
            }
        }
        Shot { x: self.x + x0, y: self.y + y0, w: cw, h: ch, bgra: out }
    }

    /// Alles außerhalb des Lasso-Pfads (Koordinaten relativ zum Bild) wird durchsichtig.
    pub fn mask_polygon(&mut self, pts: &[(f64, f64)]) {
        if pts.len() < 3 {
            return;
        }
        let w = self.w as usize;
        let mut xs: Vec<f64> = Vec::with_capacity(32);
        for row in 0..self.h as usize {
            let y = row as f64 + 0.5;
            xs.clear();
            for i in 0..pts.len() {
                let (ax, ay) = pts[i];
                let (bx, by) = pts[(i + 1) % pts.len()];
                if (ay <= y && by > y) || (by <= y && ay > y) {
                    xs.push(ax + (y - ay) / (by - ay) * (bx - ax));
                }
            }
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let mut inside = vec![false; w];
            for pair in xs.chunks(2) {
                if pair.len() == 2 {
                    let a = pair[0].max(0.0).round() as usize;
                    let b = (pair[1].round() as usize).min(w);
                    for v in inside.iter_mut().take(b).skip(a) {
                        *v = true;
                    }
                }
            }
            for (col, ins) in inside.iter().enumerate() {
                if !ins {
                    let i = (row * w + col) * 4;
                    self.bgra[i..i + 4].copy_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
    }

    pub fn to_rgba(&self) -> Vec<u8> {
        let mut v = self.bgra.clone();
        for px in v.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        v
    }

    /// PNG mit schneller Kompression (spart Zeit und Strom).
    pub fn to_png(&self) -> Vec<u8> {
        use image::codecs::png::{CompressionType, FilterType, PngEncoder};
        use image::ImageEncoder;
        let rgba = self.to_rgba();
        let mut out = Vec::new();
        let enc = PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Sub);
        let _ = enc.write_image(&rgba, self.w, self.h, image::ExtendedColorType::Rgba8);
        out
    }

    /// Unkomprimiertes BMP – lädt im Overlay am schnellsten.
    pub fn to_bmp(&self) -> Vec<u8> {
        let data_len = self.bgra.len() as u32;
        let mut out = Vec::with_capacity(54 + data_len as usize);
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&(54 + data_len).to_le_bytes());
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&(self.w as i32).to_le_bytes());
        out.extend_from_slice(&(-(self.h as i32)).to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&2835u32.to_le_bytes());
        out.extend_from_slice(&2835u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&self.bgra);
        out
    }
}

/// Setzt mehrere Monitorbilder zu einem Bild des ganzen Desktops zusammen.
pub fn compose(shots: &[Shot]) -> Shot {
    let x0 = shots.iter().map(|s| s.x).min().unwrap_or(0);
    let y0 = shots.iter().map(|s| s.y).min().unwrap_or(0);
    let x1 = shots.iter().map(|s| s.x + s.w as i32).max().unwrap_or(1);
    let y1 = shots.iter().map(|s| s.y + s.h as i32).max().unwrap_or(1);
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let mut out = vec![0u8; (w * h * 4) as usize];
    for s in shots {
        let ox = (s.x - x0) as u32;
        let oy = (s.y - y0) as u32;
        for row in 0..s.h {
            let src = (row * s.w * 4) as usize;
            let dst = (((oy + row) * w + ox) * 4) as usize;
            let n = (s.w * 4) as usize;
            out[dst..dst + n].copy_from_slice(&s.bgra[src..src + n]);
        }
    }
    Shot { x: x0, y: y0, w, h, bgra: out }
}

pub fn from_rgba(w: u32, h: u32, mut rgba: Vec<u8>) -> Shot {
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Shot { x: 0, y: 0, w, h, bgra: rgba }
}

/// Dekodiert PNG/JPG aus dem Editor.
pub fn decode(bytes: &[u8]) -> Result<Shot, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?.to_rgba8();
    let (w, h) = img.dimensions();
    Ok(from_rgba(w, h, img.into_raw()))
}

/// Mausrad-Schritt an der aktuellen Position senden (für den Scroll-Screenshot).
pub fn wheel(delta: i32) {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { mouseData: delta as u32, dwFlags: MOUSEEVENTF_WHEEL, ..Default::default() },
        },
    };
    unsafe {
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn set_cursor(x: i32, y: i32) {
    unsafe {
        let _ = SetCursorPos(x, y);
    }
}

pub fn cursor_pos() -> (i32, i32) {
    let mut p = windows::Win32::Foundation::POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// Fenster bei Bildschirmaufnahmen unsichtbar machen (Aufnahmeleiste, Rahmen).
pub fn exclude_from_capture(hwnd: HWND) {
    unsafe {
        let _ = SetWindowDisplayAffinity(hwnd, WINDOW_DISPLAY_AFFINITY(0x11));
    }
}
