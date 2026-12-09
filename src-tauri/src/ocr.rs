//! Texterkennung mit der eingebauten Windows-OCR (Windows.Media.Ocr).
//! Deutsch und Englisch, je nachdem welche Sprachpakete installiert sind.
//!
//! Damit die Erkennung auch bei Bildschirm-Text gut klappt:
//! - Bild in Graustufen, Kontrast gestreckt; heller Text auf dunklem Grund wird umgedreht
//!   (die Windows-OCR liest dunkle Schrift auf hellem Grund am besten).
//! - Kleine Schrift wird scharf vergrößert, ein Rand verhindert abgeschnittene Buchstaben.
//! - Zwei Durchgänge (aufbereitet und Original), der bessere wird genommen.
//! - Zeilen werden nach ihrer Lage sortiert: Spalten nebeneinander bleiben in einer Zeile
//!   (mit Tab getrennt), Absätze bekommen eine Leerzeile.

use crate::capture::Shot;
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::{OcrEngine, OcrResult};
use windows::Storage::Streams::DataWriter;

fn engine_for(lang: &str) -> Option<OcrEngine> {
    let tags: Vec<&str> = match lang {
        "de" => vec!["de-DE", "de-AT", "de-CH", "de"],
        "en" => vec!["en-US", "en-GB", "en"],
        _ => vec![],
    };
    for t in tags {
        if let Ok(l) = Language::CreateLanguage(&HSTRING::from(t)) {
            if OcrEngine::IsLanguageSupported(&l).unwrap_or(false) {
                if let Ok(e) = OcrEngine::TryCreateFromLanguage(&l) {
                    return Some(e);
                }
            }
        }
    }
    None
}

/// Liefert die verfügbaren OCR-Sprachen (z. B. "de-DE, en-US").
pub fn languages() -> String {
    let mut out = Vec::new();
    if let Ok(list) = OcrEngine::AvailableRecognizerLanguages() {
        if let Ok(size) = list.Size() {
            for i in 0..size {
                if let Ok(l) = list.GetAt(i) {
                    if let Ok(tag) = l.LanguageTag() {
                        out.push(tag.to_string());
                    }
                }
            }
        }
    }
    out.join(", ")
}

/// Ein Bild für die OCR (BGRA).
struct Img {
    w: u32,
    h: u32,
    bgra: Vec<u8>,
}

/// Vergrößerung: kleine Schrift (Bildschirmtext ist oft nur 11–13 px hoch) wird deutlich größer.
fn scale_for(w: u32, h: u32, max: f64) -> f64 {
    let want: f64 = if h <= 140 {
        4.0
    } else if h <= 420 {
        3.0
    } else if h <= 1200 {
        2.0
    } else {
        1.5
    };
    let longest = (w.max(h) as f64).max(1.0);
    want.min((max - 64.0) / longest).max(0.1)
}

/// Aufbereitet: Graustufen, ggf. umgedreht, Kontrast gestreckt, vergrößert, mit Rand.
fn prepare_clean(shot: &Shot, max: f64) -> Img {
    let n = (shot.w * shot.h) as usize;
    let mut gray = Vec::with_capacity(n);
    let mut hist = [0u32; 256];
    for p in shot.bgra.chunks_exact(4) {
        let l = ((p[2] as u32 * 299 + p[1] as u32 * 587 + p[0] as u32 * 114) / 1000) as u8;
        hist[l as usize] += 1;
        gray.push(l);
    }
    let pct = |q: f64| -> u8 {
        let target = (n as f64 * q) as u32;
        let mut acc = 0;
        for (v, c) in hist.iter().enumerate() {
            acc += c;
            if acc > target {
                return v as u8;
            }
        }
        255
    };
    // Hintergrund = häufigster Bereich → Median. Dunkler Grund: umdrehen.
    let invert = pct(0.5) < 128;
    let (lo, hi) = (pct(0.01) as f32, pct(0.99) as f32);
    let span = (hi - lo).max(24.0);
    for g in gray.iter_mut() {
        let mut v = ((*g as f32 - lo) / span * 255.0).clamp(0.0, 255.0);
        if invert {
            v = 255.0 - v;
        }
        *g = v as u8;
    }
    let img = image::GrayImage::from_raw(shot.w, shot.h, gray).unwrap();
    let f = scale_for(shot.w, shot.h, max);
    let nw = ((shot.w as f64 * f).round() as u32).max(1);
    let nh = ((shot.h as f64 * f).round() as u32).max(1);
    let big = if nw == shot.w && nh == shot.h { img } else { image::imageops::resize(&img, nw, nh, image::imageops::FilterType::CatmullRom) };
    // Heller Rand, damit Buchstaben am Bildrand erkannt werden.
    let pad = 24u32;
    let (w, h) = (nw + pad * 2, nh + pad * 2);
    let mut bgra = vec![255u8; (w * h * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            let v = big.get_pixel(x, y).0[0];
            let i = (((y + pad) * w + x + pad) * 4) as usize;
            bgra[i] = v;
            bgra[i + 1] = v;
            bgra[i + 2] = v;
        }
    }
    Img { w, h, bgra }
}

/// Original in Farbe, nur vergrößert (manchmal besser bei bunten Hintergründen).
fn prepare_plain(shot: &Shot, max: f64) -> Img {
    let f = scale_for(shot.w, shot.h, max).min(3.0);
    let nw = ((shot.w as f64 * f).round() as u32).max(1);
    let nh = ((shot.h as f64 * f).round() as u32).max(1);
    let mut src = shot.bgra.clone();
    for p in src.chunks_exact_mut(4) {
        p[3] = 255;
    }
    if nw == shot.w && nh == shot.h {
        return Img { w: nw, h: nh, bgra: src };
    }
    let img = image::RgbaImage::from_raw(shot.w, shot.h, src).unwrap();
    let big = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::CatmullRom);
    Img { w: nw, h: nh, bgra: big.into_raw() }
}

fn run_ocr(engine: &OcrEngine, img: &Img) -> windows::core::Result<OcrResult> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(&img.bgra)?;
    let buffer = writer.DetachBuffer()?;
    let bitmap = SoftwareBitmap::CreateWithAlpha(BitmapPixelFormat::Bgra8, img.w as i32, img.h as i32, BitmapAlphaMode::Premultiplied)?;
    bitmap.CopyFromBuffer(&buffer)?;
    engine.RecognizeAsync(&bitmap)?.get()
}

/// Eine erkannte Zeile mit ihrer Lage im Bild.
struct Line {
    x: f32,
    y: f32,
    r: f32,
    b: f32,
    text: String,
}

fn lines_of(result: &OcrResult) -> windows::core::Result<Vec<Line>> {
    let mut out = Vec::new();
    let lines = result.Lines()?;
    for i in 0..lines.Size()? {
        let line = lines.GetAt(i)?;
        let words = line.Words()?;
        let (mut x, mut y, mut r, mut b) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for j in 0..words.Size()? {
            let rect = words.GetAt(j)?.BoundingRect()?;
            x = x.min(rect.X);
            y = y.min(rect.Y);
            r = r.max(rect.X + rect.Width);
            b = b.max(rect.Y + rect.Height);
        }
        let text = line.Text()?.to_string();
        if !text.trim().is_empty() && x < f32::MAX {
            out.push(Line { x, y, r, b, text });
        }
    }
    Ok(out)
}

/// Wie gut ein Ergebnis aussieht: echte Wörter zählen, Zeichensalat nicht.
fn score(lines: &[Line]) -> usize {
    lines
        .iter()
        .flat_map(|l| l.text.split_whitespace())
        .map(|w| {
            let total = w.chars().count();
            let good = w.chars().filter(|c| c.is_alphanumeric()).count();
            if total >= 2 && good * 4 >= total * 3 {
                good
            } else {
                0
            }
        })
        .sum()
}

/// Zeilen nach Lage anordnen: gleiche Höhe → eine Zeile (Spalten mit Tab), große Abstände → Leerzeile.
fn layout(mut lines: Vec<Line>) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut heights: Vec<f32> = lines.iter().map(|l| l.b - l.y).collect();
    heights.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let lh = heights[heights.len() / 2].max(1.0);

    lines.sort_by(|a, b| ((a.y + a.b) / 2.0).partial_cmp(&((b.y + b.b) / 2.0)).unwrap());
    // Reihen bilden
    let mut rows: Vec<Vec<Line>> = Vec::new();
    for l in lines {
        let c = (l.y + l.b) / 2.0;
        let h = l.b - l.y;
        let fits = rows.last().map_or(false, |row: &Vec<Line>| {
            let rc = row.iter().map(|r| (r.y + r.b) / 2.0).sum::<f32>() / row.len() as f32;
            let overlaps = row.iter().any(|r| l.x < r.r && r.x < l.r);
            (c - rc).abs() < h.min(lh) * 0.5 && !overlaps
        });
        if fits {
            rows.last_mut().unwrap().push(l);
        } else {
            rows.push(vec![l]);
        }
    }
    let mut out = String::new();
    let mut prev_bottom: Option<f32> = None;
    for mut row in rows {
        row.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap());
        let top = row.iter().map(|l| l.y).fold(f32::MAX, f32::min);
        let bottom = row.iter().map(|l| l.b).fold(f32::MIN, f32::max);
        if let Some(pb) = prev_bottom {
            out.push('\n');
            if top - pb > lh * 1.1 {
                out.push('\n'); // Absatz
            }
        }
        let mut last_r: Option<f32> = None;
        for l in &row {
            if let Some(r) = last_r {
                out.push(if l.x - r > lh * 1.5 { '\t' } else { ' ' });
            }
            out.push_str(l.text.trim());
            last_r = Some(l.r);
        }
        prev_bottom = Some(bottom);
    }
    out
}

/// Kleine Aufräumarbeiten an typischen OCR-Fehlern.
fn tidy(text: &str) -> String {
    text.lines()
        .map(|l| {
            let mut s = l.replace(" ,", ",").replace(" .", ".").replace(" :", ":").replace(" ;", ";").replace("( ", "(").replace(" )", ")");
            while s.contains("  ") {
                s = s.replace("  ", " ");
            }
            s.trim_end().to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn recognize(shot: &Shot, lang: &str) -> Result<String, String> {
    let engine = match lang {
        "de" | "en" => engine_for(lang),
        _ => engine_for("de").or_else(|| engine_for("en")),
    }
    .or_else(|| OcrEngine::TryCreateFromUserProfileLanguages().ok())
    .ok_or_else(|| "Keine Windows-OCR-Sprache installiert (Einstellungen → Zeit und Sprache → Sprache)".to_string())?;
    let max = OcrEngine::MaxImageDimension().unwrap_or(4096) as f64;

    let mut best: Option<(usize, Vec<Line>)> = None;
    let mut last_err = None;
    for img in [prepare_clean(shot, max), prepare_plain(shot, max)] {
        match run_ocr(&engine, &img).and_then(|r| lines_of(&r)) {
            Ok(lines) => {
                let s = score(&lines);
                if best.as_ref().map_or(true, |(bs, _)| s > *bs) {
                    best = Some((s, lines));
                }
            }
            Err(e) => last_err = Some(e),
        }
    }
    match best {
        Some((_, lines)) => Ok(tidy(&layout(lines))),
        None => Err(format!("OCR fehlgeschlagen: {}", last_err.map(|e| e.message().to_string()).unwrap_or_default())),
    }
}
