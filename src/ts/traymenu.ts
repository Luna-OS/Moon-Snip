// Moon-Menü am Tray-Symbol (Rechtsklick): Aufnahme-Arten mit Hotkeys, Speicherort, Verlauf, Einstellungen.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, IS_MAC, macKey, type Settings } from "./api";
import { icon } from "./icons";

const tm = document.getElementById("tm")!;

const MODES: { id: keyof Settings["hotkeys"]; name: string; ic: string }[] = [
  { id: "window", name: "Fenster", ic: "window" },
  { id: "fullscreen", name: "Vollbild", ic: "fullscreen" },
  { id: "monitor", name: "Monitor", ic: "monitor" },
  { id: "freeform", name: "Freiform", ic: "freeform" },
  { id: "scroll", name: "Scrollen", ic: "scroll" },
  { id: "record", name: "Video", ic: "record" },
  { id: "ocr", name: "Text erkennen", ic: "ocr" },
  { id: "color", name: "Farbwähler", ic: "color" },
];

function prettyKey(k: string) {
  if (IS_MAC) return macKey(k);
  return k
    .split("+")
    .map((p) => ({ Ctrl: "Strg", Control: "Strg", Shift: "Shift", Super: "Win", Meta: "Win", PrintScreen: "Druck" })[p.trim()] ?? p.trim())
    .join("+");
}
const kbd = (k: string) => (k.trim() ? `<kbd>${prettyKey(k)}</kbd>` : `<kbd class="none">–</kbd>`);
const esc = (t: string) => t.replace(/&/g, "&amp;").replace(/</g, "&lt;");

function render(s: Settings) {
  document.documentElement.classList.toggle("no-anim", !s.animations);
  const regionKey = s.overrideWinShiftS && !IS_MAC ? "Win+Shift+S" : s.hotkeys.region;
  const folder = s.saveFolder;
  const short = folder.length > 34 ? "…" + folder.slice(-32) : folder;
  const saveNote = s.askSaveLocation ? "Fragt jedes Mal" : s.autoSave ? "Speichert automatisch" : "Nur Zwischenablage";
  tm.innerHTML = `
    <header class="tm-head">
      <div class="tm-logo">${icon("moon")}</div>
      <div class="tm-title"><b>Moon Snip</b><span>Bereit · ${prettyKey(regionKey)}</span></div>
      <button class="tm-ic" data-act="open" title="Moon Snip öffnen">${icon("max")}</button>
    </header>

    <button class="tm-main" data-act="region">
      <span class="tm-main-ic">${icon("region")}</span>
      <span class="tm-main-txt"><b>Bereich</b><span>Rechteck ausschneiden</span></span>
      ${kbd(regionKey)}
    </button>

    <div class="tm-grid">
      ${MODES.map(
        (m) => `<button class="tm-mode" data-act="${m.id}">
          <span class="tm-mode-ic">${icon(m.ic)}</span>
          <span class="tm-mode-txt"><b>${m.name}</b>${kbd(s.hotkeys[m.id])}</span>
        </button>`,
      ).join("")}
    </div>

    <div class="tm-save">
      <div class="tm-label">Speicherort <span>${saveNote}</span></div>
      <div class="tm-save-row">
        <button class="tm-path" data-act="pick-folder" title="${esc(folder)}&#10;Klicken, um einen anderen Ordner zu wählen">${icon("folder")}<span>${esc(short)}</span></button>
        <button class="tm-ic" data-act="open-folder" title="Ordner öffnen">${icon("image")}</button>
      </div>
    </div>

    <footer class="tm-foot">
      <button data-act="history">${icon("history")}<span>Verlauf</span></button>
      <button data-act="hotkeys">${icon("timer")}<span>Hotkeys</span></button>
      <button data-act="settings">${icon("settings")}<span>Einstellungen</span></button>
      <button data-act="quit" class="danger">${icon("close")}<span>Beenden</span></button>
    </footer>`;
  tm.querySelectorAll<HTMLElement>("[data-act]").forEach(
    (b) => (b.onclick = () => invoke("traymenu_action", { id: b.dataset.act })),
  );
}

async function show() {
  try {
    render(await api.settings());
  } catch {
    /* mit dem alten Inhalt weiter */
  }
  // Kurz auf das Layout warten. Ein verstecktes Fenster bekommt auf dem Mac kein
  // requestAnimationFrame, deshalb zusätzlich ein Timer als Rückfall.
  await new Promise<void>((r) => {
    const t = setTimeout(r, 40);
    requestAnimationFrame(() => {
      clearTimeout(t);
      r();
    });
  });
  const r = tm.getBoundingClientRect();
  tm.classList.remove("in");
  void tm.offsetWidth; // Animation neu starten
  tm.classList.add("in");
  await invoke("traymenu_place", { w: Math.ceil(r.width) + 20, h: Math.ceil(r.height) + 20 });
}

const hide = () => invoke("traymenu_hide");

listen("traymenu-show", show);
getCurrentWindow().onFocusChanged(({ payload }) => {
  if (!payload) hide();
});
addEventListener("keydown", (e) => {
  if (e.key === "Escape") hide();
});
addEventListener("contextmenu", (e) => e.preventDefault());
show();
