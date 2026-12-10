# 🌙 Moon Snip

Ein leichtes Screenshot- und Aufnahme-Werkzeug für **Windows und macOS** im eigenen **Moon-Theme** –
gebaut mit **Tauri 2** (Rust + HTML/CSS/TypeScript).

<p align="center">
  <img src="docs/ocr-top.png" alt="Moon Snip – Startseite" width="720"><br>
  <img src="docs/traymenu.png" alt="Moon Snip – Tray-Menü" width="240">
</p>

## Funktionen

- **Aufnahme-Modi:** Bereich, Fenster, Vollbild (alle Monitore), einzelner Monitor, Freiform (Lasso),
  Scroll-Screenshot, Bildschirmaufnahme als **MP4** oder **GIF**
- **Timer:** 3 / 5 / 10 Sekunden
- **Overlay:** abgedunkelter Bildschirm, Lupe mit Pixel-Koordinaten und Farbwert, Größenanzeige in px,
  violetter Auswahlrahmen mit Leuchten und Eck-Griffen
- **Editor:** Pfeil, Rechteck, Kreis, Linie, Stift, Textmarker, Text, nummerierte Marker,
  Unschärfe, Pixelieren, Zuschneiden, Pipette, Verschieben, Rückgängig/Wiederholen, Zoom
- **Farbwähler:** Klick kopiert den Hex-Wert
- **Texterkennung (OCR):** über die eingebaute Windows-OCR bzw. Apple Vision auf dem Mac (Deutsch + Englisch)
- **Anheften:** Screenshot als schwebendes Fenster, immer im Vordergrund (Mausrad = Größe)
- **Ausgabe:** Zwischenablage, Speichern als PNG/JPG/WebP, Ordner + Dateinamen-Muster, Verlauf
- **Tray-Icon** (Mond) mit Schnellmenü, optional Autostart
- Eigene Titelleiste, Mond-Ladescreen, Hintergründe „Mondnacht“, „Mondsichel“, „Horizont“,
  „Sternenhimmel“, „nur Verlauf“ oder eigenes Bild, Regler „Sichtbarkeit“

## Installieren (fertiger Installer)

### Windows

Unter **[Releases](../../releases/latest)** die Datei **`Moon.Snip_…_x64-setup.exe`** herunterladen und doppelklicken – keine Admin-Rechte nötig.
Der Installer richtet ein, dass Moon Snip **mit Windows startet** (still im Tray); abschaltbar in
Einstellungen → System. Beim Deinstallieren wird der Autostart wieder entfernt.

**Tray-Symbol (Mond) unten rechts:** Klick öffnet Moon Snip, Rechtsklick zeigt alle Aufnahme-Arten
mit ihren Hotkeys, „Speicherort wählen …“ und „Hotkeys ändern …“. Windows 11 versteckt neue Symbole
im ^-Menü – damit der Mond immer sichtbar ist: Symbol aus dem ^-Menü in die Taskleiste ziehen
(oder Einstellungen → Personalisierung → Taskleiste → Andere Taskleistensymbole → Moon Snip an).

### Mac

Unter **[Releases](../../releases/latest)** die Datei **`Moon.Snip_…_universal.dmg`** herunterladen (läuft auf
Apple Silicon und Intel, ab macOS 10.15), öffnen und **Moon Snip** in „Programme“ ziehen.

1. **Erster Start:** Die App ist nicht bei Apple notarisiert (das kostet 99 €/Jahr). macOS meldet deshalb,
   dass sie nicht überprüft werden kann → **Systemeinstellungen → Datenschutz & Sicherheit → ganz unten
   „Trotzdem öffnen“**. Das ist nur einmal nötig. Meldet macOS stattdessen, die App sei „beschädigt“,
   hilft im Terminal: `xattr -cr "/Applications/Moon Snip.app"`
2. **Bildschirmaufnahme erlauben:** Beim ersten Screenshot fragt macOS nach der Erlaubnis
   „Bildschirmaufnahme“ → einschalten und **Moon Snip neu starten**.
3. **Scroll-Screenshot** braucht zusätzlich die Erlaubnis „Bedienungshilfen“ (fragt die App beim ersten Mal).

Nach einem Update auf eine neue Version müssen die Erlaubnisse eventuell neu gegeben werden.
Der Mond sitzt in der **Menüleiste** oben rechts, ein Klick darauf zeigt das Moon-Menü. Win+Shift+S gibt es auf dem Mac nicht – dort gelten
die normalen Hotkeys (z. B. **⌃⇧S** für Bereich), Editor-Kürzel mit **⌘** statt Strg.

**Speicherort:** Auf der Startseite im Feld „Speicherort“ (oder im Tray-Menü) einen Ordner wählen.
„Automatisch speichern“ legt jeden Screenshot sofort dort ab, „Jedes Mal fragen“ öffnet nach jedem
Screenshot den Speichern-Dialog.

## Installation (zum Entwickeln)

Voraussetzungen:

1. **Node.js** 20 oder neuer – <https://nodejs.org>
2. **Rust** (stable) – <https://rustup.rs>
3. **Windows:** Visual Studio Build Tools mit „Desktopentwicklung mit C++“, WebView2 (bei Windows 10/11 schon dabei)
4. **Mac:** Xcode Command Line Tools (`xcode-select --install`)

```bash
npm install
```

## Bauen

```bash
npm run build        # Web-Teil (Vite) + Rust-Programm (cargo build --release)
```

Das fertige Programm liegt danach unter `target/release/moon-snip.exe`.

Einzelne Schritte:

```bash
npm run build:web    # nur HTML/CSS/TS nach dist/
cargo build --release
npm run bundle       # Installer bauen → Installer/MoonSnip-Setup.exe
npm run icons        # Mond-Icons neu erzeugen
```

Prüf-Modus: `moon-snip.exe --screenshot bild.png` öffnet das Fenster unauffällig im Hintergrund,
speichert ein Bild davon und beendet sich.

## Hotkeys (Standard, in den Einstellungen frei belegbar)

| Aktion | Taste |
|---|---|
| Bereich | **Win+Shift+S** (übernommen, abschaltbar) und **Strg+Shift+S** |
| Fenster | Strg+Alt+W |
| Vollbild | Strg+Alt+F |
| Monitor | Strg+Alt+M |
| Freiform | Strg+Alt+L |
| Scroll-Screenshot | Strg+Alt+S |
| Video starten / stoppen | Strg+Alt+R |
| Text erkennen | Strg+Alt+T |
| Farbwähler | Strg+Alt+C |

**Im Overlay:** Esc = abbrechen · Enter/Doppelklick = bestätigen · C = Farbe kopieren ·
Pfeiltasten = Lupe pixelgenau · Shift = Quadrat · Rechtsklick = abbrechen

**Im Editor:** V Auswählen · A Pfeil · R Rechteck · E Kreis · L Linie · P Stift · H Textmarker ·
T Text · N Marker · B Unschärfe · X Pixelieren · C Zuschneiden · I Pipette ·
Strg+Z / Strg+Y · Strg+C kopieren · Strg+S speichern · Strg+Shift+S speichern unter · Entf löschen

**Scroll-Screenshot:** Bereich wählen, „Scrollen starten“ – Moon Snip scrollt selbst.
Maus bewegen beendet sofort.

## Farben ändern

Alle Farben stehen als CSS-Variablen in **`src/styles/palette.css`**:

```css
--moon-bg: #130F28;
--moon-surface: #1A1535;
--moon-accent: #8E7CFF;
--moon-accent-light: #B8ABFF;
--moon-text: #EEEAFF;
```

## Einstellungen

Werden als JSON gespeichert unter `%APPDATA%\de.moonsnip.app\settings.json`
(Mac: `~/Library/Application Support/de.moonsnip.app/`). Der Verlauf liegt im Unterordner `history`.

## Projektstruktur

```
Moon-Snip/
├─ index.html, overlay.html, pin.html, recorder.html, frame.html, countdown.html
├─ src/styles/   palette.css (Farben), base.css, app.css, editor.css, overlay.css, small.css
├─ src/ts/       main.ts, editor.ts, overlay.ts, pin.ts, recorder.ts, api.ts, backgrounds.ts, icons.ts, theme.ts
├─ src-tauri/    Rust: main.rs, capture.rs (+ capture_win.rs / capture_mac.rs), ocr.rs, record.rs,
│                scroll.rs, winkey.rs (nur Windows), settings.rs
├─ scripts/make-icons.mjs   erzeugt das Mond-Icon
└─ .github/workflows/release.yml   baut Windows-Installer und Mac-App bei jedem Tag (v*)
```

## Neues Release

Version in `package.json`, `src-tauri/Cargo.toml` und `src-tauri/tauri.conf.json` hochsetzen,
dann einen Tag pushen (oder unter Actions → Release → „Run workflow“) – GitHub Actions baut
Windows-Installer und Mac-App und legt das Release an:

```bash
git tag v1.2.0
git push origin v1.2.0
```

## Leistung

Moon Snip schläft im Tray, solange nichts aufgenommen wird. Hintergründe sind statisch,
Overlay-Fenster entstehen nur beim Aufnehmen. Wer noch mehr sparen will, schaltet in den
Einstellungen „Weiche Animationen“ und „Glas-Unschärfe“ aus.
