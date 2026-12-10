//! Bilder zuschneiden und kodieren – das Abgreifen selbst steckt in
//! `capture_win.rs` (Windows) bzw. `capture_mac.rs` (macOS).
//! Alle Koordinaten sind physische Pixel im virtuellen Desktop.

use serde::Serialize;

#[cfg(windows)]
#[path = "capture_win.rs"]
mod sys;
#[cfg(target_os = "macos")]
#[path = "capture_mac.rs"]
mod sys;
pub use sys::*;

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

    /// Unkomprimiertes BMP – lädt im Overlay am schnellsten (WebView2).
    #[cfg_attr(target_os = "macos", allow(dead_code))]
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
