//! Texterkennung: unter Windows mit der eingebauten Windows-OCR (Windows.Media.Ocr),
//! auf dem Mac mit Apple Vision. Deutsch und Englisch.
//!
//! Damit die Erkennung auch bei Bildschirm-Text gut klappt:
//! - Bild in Graustufen, Kontrast gestreckt; heller Text auf dunklem Grund wird umgedreht
//!   (die OCR liest dunkle Schrift auf hellem Grund am besten).
//! - Kleine Schrift wird scharf vergrößert, ein Rand verhindert abgeschnittene Buchstaben.
//! - Zwei Durchgänge (aufbereitet und Original), der bessere wird genommen.
//! - Zeilen werden nach ihrer Lage sortiert: Spalten nebeneinander bleiben in einer Zeile
//!   (mit Tab getrennt), Absätze bekommen eine Leerzeile.

use crate::capture::Shot;

pub use backend::languages;

/// Ein Bild für die OCR (BGRA).
struct Img {
    w: u32,
    h: u32,
    bgra: Vec<u8>,
}

/// Vergrößerung: kleine Schrift (Bildschirmtext ist oft nur 11–13 px hoch) wird deutlich größer.
/// Apple Vision liest am besten das Original (Retina ist schon doppelt so groß),
/// dort wird nur bei sehr kleinen Ausschnitten vergrößert.
fn scale_for(w: u32, h: u32, max: f64) -> f64 {
    let want: f64 = if cfg!(target_os = "macos") {
        if h <= 60 {
            2.0
        } else {
            1.0
        }
    } else if h <= 140 {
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

/// Eine erkannte Zeile mit ihrer Lage im Bild.
struct Line {
    x: f32,
    y: f32,
    r: f32,
    b: f32,
    text: String,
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
    let engine = backend::Engine::new(lang)?;
    let max = engine.max_dim();

    let mut best: Option<(usize, Vec<Line>)> = None;
    let mut last_err = None;
    for img in [prepare_clean(shot, max), prepare_plain(shot, max)] {
        match engine.run(&img) {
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
        None => Err(format!("OCR fehlgeschlagen: {}", last_err.unwrap_or_default())),
    }
}

// ---------------------------------------------------------------- Windows-OCR

#[cfg(windows)]
mod backend {
    use super::{Img, Line};
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::{OcrEngine, OcrResult};
    use windows::Storage::Streams::DataWriter;

    pub struct Engine(OcrEngine);

    impl Engine {
        pub fn new(lang: &str) -> Result<Self, String> {
            match lang {
                "de" | "en" => engine_for(lang),
                _ => engine_for("de").or_else(|| engine_for("en")),
            }
            .or_else(|| OcrEngine::TryCreateFromUserProfileLanguages().ok())
            .map(Engine)
            .ok_or_else(|| "Keine Windows-OCR-Sprache installiert (Einstellungen → Zeit und Sprache → Sprache)".to_string())
        }

        pub fn max_dim(&self) -> f64 {
            OcrEngine::MaxImageDimension().unwrap_or(4096) as f64
        }

        pub fn run(&self, img: &Img) -> Result<Vec<Line>, String> {
            run_ocr(&self.0, img).and_then(|r| lines_of(&r)).map_err(|e| e.message().to_string())
        }
    }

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

    fn run_ocr(engine: &OcrEngine, img: &Img) -> windows::core::Result<OcrResult> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(&img.bgra)?;
        let buffer = writer.DetachBuffer()?;
        let bitmap = SoftwareBitmap::CreateWithAlpha(BitmapPixelFormat::Bgra8, img.w as i32, img.h as i32, BitmapAlphaMode::Premultiplied)?;
        bitmap.CopyFromBuffer(&buffer)?;
        engine.RecognizeAsync(&bitmap)?.get()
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
}

// ---------------------------------------------------------------- Apple Vision (macOS)

#[cfg(target_os = "macos")]
mod backend {
    use super::{Img, Line};
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::AnyThread;
    use objc2_foundation::{NSArray, NSData, NSDictionary, NSString};
    use objc2_vision::{VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel};

    pub struct Engine {
        langs: Vec<&'static str>,
    }

    impl Engine {
        pub fn new(lang: &str) -> Result<Self, String> {
            let langs = match lang {
                "de" => vec!["de-DE"],
                "en" => vec!["en-US"],
                _ => vec!["de-DE", "en-US"],
            };
            Ok(Engine { langs })
        }

        pub fn max_dim(&self) -> f64 {
            4096.0
        }

        pub fn run(&self, img: &Img) -> Result<Vec<Line>, String> {
            let png = png_of(img)?;
            autoreleasepool(|_| {
                let data = NSData::with_bytes(&png);
                let handler = VNImageRequestHandler::initWithData_options(VNImageRequestHandler::alloc(), &data, &NSDictionary::new());
                let req = VNRecognizeTextRequest::new();
                req.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
                req.setUsesLanguageCorrection(true);
                // Standard ist 1/32 der Bildhöhe: kleine Schrift in großen Bereichen würde übersehen.
                req.setMinimumTextHeight(0.0);
                let langs: Vec<Retained<NSString>> = self.langs.iter().map(|l| NSString::from_str(l)).collect();
                req.setRecognitionLanguages(&NSArray::from_retained_slice(&langs));
                let r: &VNRequest = &req;
                handler
                    .performRequests_error(&NSArray::from_slice(&[r]))
                    .map_err(|e| e.localizedDescription().to_string())?;
                let (w, h) = (img.w as f32, img.h as f32);
                let mut out = Vec::new();
                for obs in req.results().map(|r| r.to_vec()).unwrap_or_default() {
                    let Some(best) = obs.topCandidates(1).firstObject() else { continue };
                    let text = best.string().to_string();
                    // Vision: 0..1, Ursprung unten links
                    let bb = unsafe { obs.boundingBox() };
                    let x = bb.origin.x as f32 * w;
                    let r = (bb.origin.x + bb.size.width) as f32 * w;
                    let y = (1.0 - (bb.origin.y + bb.size.height) as f32) * h;
                    let b = (1.0 - bb.origin.y as f32) * h;
                    if !text.trim().is_empty() {
                        out.push(Line { x, y, r, b, text });
                    }
                }
                Ok(out)
            })
        }
    }

    fn png_of(img: &Img) -> Result<Vec<u8>, String> {
        use image::ImageEncoder;
        let mut rgba = img.bgra.clone();
        for p in rgba.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        let mut out = Vec::new();
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(&rgba, img.w, img.h, image::ExtendedColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }

    /// Liefert die Sprachen, die Vision lesen kann (Deutsch/Englisch zuerst).
    pub fn languages() -> String {
        let req = VNRecognizeTextRequest::new();
        req.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
        match unsafe { req.supportedRecognitionLanguagesAndReturnError() } {
            Ok(list) => {
                let all: Vec<String> = list.to_vec().iter().map(|s| s.to_string()).collect();
                let de_en: Vec<String> = all.iter().filter(|s| s.starts_with("de") || s.starts_with("en")).cloned().collect();
                if de_en.is_empty() { all.join(", ") } else { de_en.join(", ") }
            }
            Err(_) => "de-DE, en-US".into(),
        }
    }
}
