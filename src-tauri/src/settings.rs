//! Einstellungen: werden als JSON-Datei im App-Konfigurationsordner gespeichert
//! (%APPDATA%\de.moonsnip.app\settings.json bzw. ~/Library/Application Support/de.moonsnip.app).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Hotkeys {
    pub region: String,
    pub window: String,
    pub fullscreen: String,
    pub monitor: String,
    pub freeform: String,
    pub scroll: String,
    pub record: String,
    pub ocr: String,
    pub color: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            region: "Ctrl+Shift+S".into(),
            window: "Ctrl+Alt+W".into(),
            fullscreen: "Ctrl+Alt+F".into(),
            monitor: "Ctrl+Alt+M".into(),
            freeform: "Ctrl+Alt+L".into(),
            scroll: "Ctrl+Alt+S".into(),
            record: "Ctrl+Alt+R".into(),
            ocr: "Ctrl+Alt+T".into(),
            color: "Ctrl+Alt+C".into(),
        }
    }
}

impl Hotkeys {
    pub fn pairs(&self) -> Vec<(&'static str, String)> {
        vec![
            ("region", self.region.clone()),
            ("window", self.window.clone()),
            ("fullscreen", self.fullscreen.clone()),
            ("monitor", self.monitor.clone()),
            ("freeform", self.freeform.clone()),
            ("scroll", self.scroll.clone()),
            ("record", self.record.clone()),
            ("ocr", self.ocr.clone()),
            ("color", self.color.clone()),
        ]
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub hotkeys: Hotkeys,
    /// Win+Shift+S abfangen und selbst einen Bereichs-Screenshot machen.
    pub override_win_shift_s: bool,
    /// Timer in Sekunden (0, 3, 5, 10).
    pub delay: u32,
    pub save_folder: String,
    /// Platzhalter: {datum} {zeit} {jahr} {monat} {tag} {stunde} {minute} {sekunde} {nr} {modus}
    pub file_pattern: String,
    /// png | jpg | webp
    pub format: String,
    pub jpg_quality: u8,
    pub auto_copy: bool,
    pub auto_save: bool,
    pub open_editor: bool,
    pub history_limit: u32,
    /// mondnacht | mondsichel | horizont | sternenhimmel | verlauf | eigen
    pub background: String,
    pub custom_background: String,
    /// Sichtbarkeit der Panels in Prozent (20..100).
    pub visibility: u32,
    /// Abdunklung beim Auswählen in Prozent.
    pub dim: u32,
    pub magnifier: bool,
    /// Mit Windows starten (Standard: an).
    pub autostart: bool,
    /// Stand der Einstellungsdatei (für einmalige Umstellungen).
    #[serde(default)] // fehlt in alten Dateien → 0
    pub settings_rev: u32,
    /// Bei jedem Screenshot fragen, wo er gespeichert wird.
    pub ask_save_location: bool,
    pub close_to_tray: bool,
    /// mp4 | gif
    pub record_format: String,
    pub record_fps: u32,
    pub gif_fps: u32,
    pub record_cursor: bool,
    /// auto | de | en
    pub ocr_language: String,
    /// Weiche Animationen (aus = spart Leistung).
    pub animations: bool,
    /// Glas-Unschärfe hinter den Panels (aus = spart Leistung).
    pub glass_blur: bool,
    pub counter: u64,
}

pub const SETTINGS_REV: u32 = 2;

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkeys: Hotkeys::default(),
            override_win_shift_s: cfg!(windows), // gibt es nur unter Windows
            delay: 0,
            save_folder: default_save_folder(),
            file_pattern: "MoonSnip_{datum}_{zeit}".into(),
            format: "png".into(),
            jpg_quality: 92,
            auto_copy: true,
            auto_save: true,
            open_editor: true,
            history_limit: 30,
            background: "mondnacht".into(),
            custom_background: String::new(),
            visibility: 78,
            dim: 45,
            magnifier: true,
            autostart: true,
            settings_rev: SETTINGS_REV,
            ask_save_location: false,
            close_to_tray: true,
            record_format: "mp4".into(),
            record_fps: 30,
            gif_fps: 12,
            record_cursor: true,
            ocr_language: "auto".into(),
            animations: true,
            glass_blur: true,
            counter: 0,
        }
    }
}

pub fn default_save_folder() -> String {
    let base = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_else(|_| ".".into());
    PathBuf::from(base)
        .join("Pictures")
        .join("Moon-Snip")
        .to_string_lossy()
        .into_owned()
}

pub fn load(path: &PathBuf) -> Settings {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let mut s: Settings = serde_json::from_str(&text).unwrap_or_default();
            // Ältere Einstellungen einmalig umstellen.
            if s.settings_rev < SETTINGS_REV {
                if s.settings_rev < 1 {
                    s.autostart = true;
                }
                if s.settings_rev < 2 {
                    s.auto_save = true;
                }
                s.settings_rev = SETTINGS_REV;
                let _ = save(path, &s);
            }
            s
        }
        Err(_) => Settings::default(),
    }
}

pub fn save(path: &PathBuf, s: &Settings) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

/// Baut einen Dateinamen aus dem Muster.
pub fn file_name(pattern: &str, mode: &str, counter: u64, ext: &str) -> String {
    let now = chrono::Local::now();
    let mut name = pattern.to_string();
    let reps = [
        ("{datum}", now.format("%Y-%m-%d").to_string()),
        ("{zeit}", now.format("%H-%M-%S").to_string()),
        ("{jahr}", now.format("%Y").to_string()),
        ("{monat}", now.format("%m").to_string()),
        ("{tag}", now.format("%d").to_string()),
        ("{stunde}", now.format("%H").to_string()),
        ("{minute}", now.format("%M").to_string()),
        ("{sekunde}", now.format("%S").to_string()),
        ("{nr}", format!("{:04}", counter)),
        ("{modus}", mode.to_string()),
    ];
    for (k, v) in reps {
        name = name.replace(k, &v);
    }
    let name: String = name
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    let name = if name.trim().is_empty() { "MoonSnip".to_string() } else { name };
    format!("{}.{}", name, ext)
}

/// Hängt _2, _3 … an, falls die Datei schon existiert.
pub fn unique_path(dir: &PathBuf, file: &str) -> PathBuf {
    let p = dir.join(file);
    if !p.exists() {
        return p;
    }
    let (stem, ext) = match file.rsplit_once('.') {
        Some((s, e)) => (s.to_string(), format!(".{}", e)),
        None => (file.to_string(), String::new()),
    };
    for i in 2..10000 {
        let c = dir.join(format!("{}_{}{}", stem, i, ext));
        if !c.exists() {
            return c;
        }
    }
    p
}
