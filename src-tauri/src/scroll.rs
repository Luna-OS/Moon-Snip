//! Scroll-Screenshot: scrollt den Bereich Schritt für Schritt mit dem Mausrad
//! und setzt die Bilder an den überlappenden Zeilen zusammen.
//! Stoppt, wenn sich nichts mehr bewegt, die Maus bewegt wird oder das Limit erreicht ist.

use crate::capture::{self, Shot};
use std::time::Duration;

pub const MAX_STEPS: usize = 40;
pub const MAX_HEIGHT: u32 = 20000;
#[allow(dead_code)]
pub const WHEEL_DELTA: i32 = -360; // drei Rasten nach unten (Windows)
pub const SETTLE_MS: u64 = 380;

fn row_hashes(s: &Shot) -> Vec<u64> {
    let stride = (s.w * 4) as usize;
    (0..s.h as usize)
        .map(|r| {
            let mut h: u64 = 0xcbf29ce484222325;
            for b in &s.bgra[r * stride..(r + 1) * stride] {
                h ^= *b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
            h
        })
        .collect()
}

/// Wie viele Zeilen ist der Inhalt weitergerückt? None = keine sichere Überlappung.
fn find_shift(prev: &[u64], cur: &[u64]) -> Option<usize> {
    let h = prev.len();
    // nur "interessante" Zeilen zählen (nicht einfarbige Flächen)
    let distinct: Vec<bool> = (0..h).map(|i| i == 0 || cur[i] != cur[i - 1]).collect();
    let mut best = (0usize, 0.0f64);
    for s in 1..h.saturating_sub(h / 10).max(2) {
        let mut hits = 0usize;
        let mut total = 0usize;
        for i in 0..h - s {
            if !distinct[i] {
                continue;
            }
            total += 1;
            if cur[i] == prev[i + s] {
                hits += 1;
            }
        }
        if total < 8 {
            continue;
        }
        let ratio = hits as f64 / total as f64;
        if ratio > best.1 + 0.001 {
            best = (s, ratio);
        }
    }
    if best.1 >= 0.55 {
        Some(best.0)
    } else {
        None
    }
}

pub fn run(x: i32, y: i32, w: u32, h: u32) -> Result<Shot, String> {
    let cx = x + w as i32 / 2;
    let cy = y + h as i32 / 2;
    capture::set_cursor(cx, cy);
    std::thread::sleep(Duration::from_millis(150));
    let first = capture::grab(x, y, w, h, false)?;
    let mut out = first.bgra.clone();
    let mut total_h = h;
    let mut prev = first;
    let mut prev_hash = row_hashes(&prev);
    for _ in 0..MAX_STEPS {
        let (mx, my) = capture::cursor_pos();
        if (mx - cx).abs() > 40 || (my - cy).abs() > 40 {
            break; // Maus bewegt → fertig
        }
        capture::scroll_down(h);
        std::thread::sleep(Duration::from_millis(SETTLE_MS));
        let cur = capture::grab(x, y, w, h, false)?;
        if cur.bgra == prev.bgra {
            break; // Ende erreicht
        }
        let cur_hash = row_hashes(&cur);
        let shift = match find_shift(&prev_hash, &cur_hash) {
            Some(s) => s,
            None => break,
        };
        let stride = (w * 4) as usize;
        let start = (h as usize - shift) * stride;
        out.extend_from_slice(&cur.bgra[start..]);
        total_h += shift as u32;
        if total_h >= MAX_HEIGHT {
            break;
        }
        prev = cur;
        prev_hash = cur_hash;
    }
    Ok(Shot { x, y, w, h: total_h, bgra: out })
}
