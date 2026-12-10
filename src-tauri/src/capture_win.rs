//! Windows: Bildschirm abgreifen (GDI), Fenster finden, Mausrad senden.

use super::{Shot, WinInfo};
use std::ffi::c_void;
use tauri::WebviewWindow;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::*;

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
pub fn shoot_window(w: &WebviewWindow) -> Result<Shot, String> {
    let h = w.hwnd().map_err(|e| e.to_string())?;
    print_window(HWND(h.0 as _))
}

fn print_window(hwnd: HWND) -> Result<Shot, String> {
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

/// Mausrad-Schritt an der aktuellen Position senden (für den Scroll-Screenshot).
fn wheel(delta: i32) {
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

/// Ein Scroll-Schritt nach unten (drei Rasten).
pub fn scroll_down(_region_h: u32) {
    wheel(crate::scroll::WHEEL_DELTA);
}

/// Fenster bei Bildschirmaufnahmen unsichtbar machen (Aufnahmeleiste, Rahmen).
pub fn exclude_window(w: &WebviewWindow) {
    if let Ok(h) = w.hwnd() {
        exclude_from_capture(HWND(h.0 as _));
    }
}

fn exclude_from_capture(hwnd: HWND) {
    unsafe {
        let _ = SetWindowDisplayAffinity(hwnd, WINDOW_DISPLAY_AFFINITY(0x11));
    }
}

/// Overlay über alles legen – unter Windows reicht "always on top".
pub fn raise_overlay(_w: &WebviewWindow) {}

/// Unter Windows braucht es keine extra Erlaubnis.
pub fn ensure_capture_permission() -> Result<(), String> {
    Ok(())
}

pub fn ensure_input_permission() -> Result<(), String> {
    Ok(())
}

/// Nur für macOS nötig (Retina-Umrechnung).
pub fn set_monitors(_list: &[(i32, i32, u32, u32, f64)]) {}
