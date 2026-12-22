// Verbindung zum Rust-Teil (Befehle) und gemeinsame Typen.
import { invoke } from "@tauri-apps/api/core";

export interface Hotkeys {
  region: string;
  window: string;
  fullscreen: string;
  monitor: string;
  freeform: string;
  scroll: string;
  record: string;
  ocr: string;
  color: string;
}

export interface Settings {
  hotkeys: Hotkeys;
  overrideWinShiftS: boolean;
  delay: number;
  saveFolder: string;
  filePattern: string;
  format: "png" | "jpg" | "webp";
  jpgQuality: number;
  autoCopy: boolean;
  autoSave: boolean;
  openEditor: boolean;
  historyLimit: number;
  background: string;
  customBackground: string;
  visibility: number;
  dim: number;
  magnifier: boolean;
  autostart: boolean;
  settingsRev: number;
  askSaveLocation: boolean;
  closeToTray: boolean;
  recordFormat: "mp4" | "gif";
  recordFps: number;
  gifFps: number;
  recordCursor: boolean;
  ocrLanguage: "auto" | "de" | "en";
  animations: boolean;
  glassBlur: boolean;
  counter: number;
}

export interface PendingInfo {
  version: number;
  w: number;
  h: number;
  mode: string;
  file: string;
}

export interface HistoryItem {
  file: string;
  thumb: string;
  time: string;
  w: number;
  h: number;
  bytes: number;
}

export type Mode =
  | "region"
  | "window"
  | "fullscreen"
  | "monitor"
  | "freeform"
  | "scroll"
  | "record"
  | "ocr"
  | "color";

/** Läuft Moon Snip auf einem Mac? */
export const IS_MAC = /Macintosh|Mac OS X/.test(navigator.userAgent);

/** Tastenkürzel im Mac-Stil: "Ctrl+Alt+W" → "⌃⌥W". */
export function macKey(k: string): string {
  const map: Record<string, string> = { Ctrl: "⌃", Control: "⌃", Alt: "⌥", Option: "⌥", Shift: "⇧", Super: "⌘", Meta: "⌘", Cmd: "⌘", Command: "⌘", CommandOrControl: "⌘" };
  return k
    .split("+")
    .map((p) => map[p.trim()] ?? p.trim())
    .join("");
}

/** Adresse für Bilder, die der Rust-Teil ausliefert (Screenshots, Verlauf, Pins).
 *  Windows (WebView2): http://moon.localhost/… – macOS (WebKit): moon://localhost/… */
export function moonUrl(path: string): string {
  return IS_MAC ? `moon://localhost/${path}` : `http://moon.localhost/${path}`;
}

/**
 * Lädt ein Bild von Moon Snip als eigene (blob:) Adresse. So darf die Seite seine Pixel
 * lesen und exportieren (Lupe, Pipette, Unschärfe, Kopieren, Speichern). Klappt das nicht,
 * wird die normale Adresse benutzt, damit das Bild wenigstens sichtbar ist.
 */
export async function imageUrl(url: string): Promise<string> {
  try {
    const r = await fetch(url, { cache: "no-store" });
    if (!r.ok) throw new Error(`HTTP ${r.status}`);
    return URL.createObjectURL(await r.blob());
  } catch {
    return url;
  }
}

export const api = {
  settings: () => invoke<Settings>("get_settings"),
  saveSettings: (s: Settings) => invoke<string[]>("save_settings", { new: s }),
  capture: (mode: Mode) => invoke<void>("start_capture", { mode }),
  pending: () => invoke<PendingInfo | null>("pending_info"),
  copyImage: (png: Uint8Array) => invoke<void>("copy_image", png),
  saveImage: (bytes: Uint8Array, ext: string, path?: string, mode?: string) =>
    invoke<string>("save_image", bytes, {
      headers: {
        "x-ext": ext,
        "x-path": encodeURIComponent(path ?? ""),
        "x-mode": encodeURIComponent(mode ?? "bild"),
      },
    }),
  ocr: (png: Uint8Array) => invoke<string>("ocr_image", png),
  ocrLanguages: () => invoke<string>("ocr_languages"),
  copyText: (text: string) => invoke<void>("copy_text", { text }),
  pin: (png: Uint8Array) => invoke<number>("pin_image", png),
  history: () => invoke<HistoryItem[]>("history_list"),
  historyOpen: (file: string) => invoke<PendingInfo>("history_open", { file }),
  historyDelete: (file: string) => invoke<void>("history_delete", { file }),
  historyClear: () => invoke<void>("history_clear"),
  historyFolder: () => invoke<void>("history_folder"),
  openFolder: (path: string) => invoke<void>("open_folder", { path }),
  reveal: (path: string) => invoke<void>("reveal_file", { path }),
  previewName: (pattern: string) => invoke<string>("preview_filename", { pattern }),
  ready: () => invoke<void>("app_ready"),
  quit: () => invoke<void>("quit_app"),
  hideMain: () => invoke<void>("hide_main"),
};

/** Kleiner Hinweis unten rechts. */
export function toast(text: string, opts: { error?: boolean; action?: { label: string; run: () => void }; ms?: number } = {}) {
  let host = document.querySelector<HTMLDivElement>(".toasts");
  if (!host) {
    host = document.createElement("div");
    host.className = "toasts";
    document.body.appendChild(host);
  }
  const el = document.createElement("div");
  el.className = "toast" + (opts.error ? " err" : "");
  el.innerHTML = `<span class="dot"></span><span></span>`;
  (el.children[1] as HTMLElement).textContent = text;
  if (opts.action) {
    const a = document.createElement("a");
    a.textContent = opts.action.label;
    a.onclick = opts.action.run;
    el.appendChild(a);
  }
  host.appendChild(el);
  setTimeout(() => el.remove(), opts.ms ?? 3200);
}

export async function blobBytes(blob: Blob): Promise<Uint8Array> {
  return new Uint8Array(await blob.arrayBuffer());
}

export function canvasBlob(c: HTMLCanvasElement, type = "image/png", quality?: number): Promise<Blob> {
  return new Promise((res, rej) => c.toBlob((b) => (b ? res(b) : rej(new Error("Bild leer"))), type, quality));
}
