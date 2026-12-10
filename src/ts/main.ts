// Hauptfenster: Ladescreen, Navigation, Startseite, Editor, Verlauf, Einstellungen.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getVersion } from "@tauri-apps/api/app";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { api, blobBytes, imageUrl, IS_MAC, macKey, moonUrl, toast, type HistoryItem, type Mode, type PendingInfo, type Settings } from "./api";
import { BACKGROUNDS, backgroundCss } from "./backgrounds";
import { COLORS, Editor, TOOLS, type Tool } from "./editor";
import { fillIcons, icon } from "./icons";
import { applyTheme, paintRange } from "./theme";

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const win = getCurrentWindow();
const shotMode = new URLSearchParams(location.search).has("shot");
let settings: Settings;

// ------------------------------------------------------------------ Grundgerüst
fillIcons();
$("winMin").onclick = () => win.minimize();
$("winMax").onclick = () => win.toggleMaximize();
$("winClose").onclick = () => api.hideMain();

function showView(name: string) {
  if (name === "hotkeys") {
    showView("settings");
    requestAnimationFrame(() => document.getElementById("hotkeyGroup")?.scrollIntoView({ behavior: "smooth", block: "start" }));
    return;
  }
  document.querySelectorAll(".nav").forEach((n) => n.classList.toggle("on", (n as HTMLElement).dataset.view === name));
  document.querySelectorAll(".view").forEach((v) => v.classList.toggle("on", v.id === `view-${name}`));
  if (name === "history") renderHistory();
  if (name === "editor") requestAnimationFrame(() => editor.zoomFit());
}
document.querySelectorAll<HTMLElement>(".nav").forEach((n) => (n.onclick = () => showView(n.dataset.view!)));

const MODES: { id: Mode; name: string; desc: string; icon: string }[] = [
  { id: "region", name: "Bereich", desc: "Rechteck aufziehen", icon: "region" },
  { id: "window", name: "Fenster", desc: "Ein Fenster anklicken", icon: "window" },
  { id: "fullscreen", name: "Vollbild", desc: "Alle Bildschirme", icon: "fullscreen" },
  { id: "monitor", name: "Monitor", desc: "Einen Bildschirm wählen", icon: "monitor" },
  { id: "freeform", name: "Freiform", desc: "Mit dem Lasso umranden", icon: "freeform" },
  { id: "scroll", name: "Scrollen", desc: "Lange Seiten am Stück", icon: "scroll" },
  { id: "record", name: "Video", desc: "Aufnahme als MP4 / GIF", icon: "record" },
  { id: "ocr", name: "Text erkennen", desc: "Text aus Bereich kopieren", icon: "ocr" },
  { id: "color", name: "Farbwähler", desc: "Hex-Wert per Klick", icon: "color" },
];

function prettyKey(k: string) {
  if (IS_MAC) return macKey(k);
  return k.replace(/Ctrl/gi, "Strg").replace(/Super/gi, "Win");
}

// Mac: Tastenkürzel in Tooltips mit ⌘ statt Strg anzeigen.
if (IS_MAC) {
  document.documentElement.classList.add("mac");
  document.querySelectorAll<HTMLElement>("[title*='Strg']").forEach((el) => {
    el.title = el.title.replace(/Strg\+Shift\+/g, "⇧⌘").replace(/Strg\+/g, "⌘");
  });
}

function renderModes() {
  $("modes").innerHTML = MODES.map(
    (m) => `<button class="mode" data-mode="${m.id}">
      <span class="mi">${icon(m.icon)}</span><b>${m.name}</b><small>${m.desc}</small>
      ${settings.hotkeys[m.id] ? `<kbd>${prettyKey(settings.hotkeys[m.id])}</kbd>` : ""}
    </button>`,
  ).join("");
  document.querySelectorAll<HTMLElement>(".mode").forEach((b) => (b.onclick = () => api.capture(b.dataset.mode as Mode)));
  $("heroKey").textContent = settings.overrideWinShiftS && !IS_MAC ? "Win+Shift+S" : prettyKey(settings.hotkeys.region);
  $("recKey").textContent = prettyKey(settings.hotkeys.record);
}

function renderSegs() {
  document.querySelectorAll<HTMLElement>("#delaySeg button").forEach((b) => b.classList.toggle("on", +b.dataset.delay! === settings.delay));
  document.querySelectorAll<HTMLElement>("#recFmtSeg button").forEach((b) => b.classList.toggle("on", b.dataset.fmt === settings.recordFormat));
}
document.querySelectorAll<HTMLElement>("#delaySeg button").forEach(
  (b) => (b.onclick = () => update({ delay: +b.dataset.delay! })),
);
document.querySelectorAll<HTMLElement>("#recFmtSeg button").forEach(
  (b) => (b.onclick = () => update({ recordFormat: b.dataset.fmt as "mp4" })),
);
$("newSnip").onclick = () => api.capture("region");
$("emptySnip").onclick = () => api.capture("region");
$("recentAll").onclick = () => showView("history");

// ------------------------------------------------------------------ Editor
const editor = new Editor($("canvas") as HTMLCanvasElement, $("canvasWrap"), $("stage"), $("cropBox"));
let currentPending: PendingInfo | null = null;

function renderTools() {
  $("tools").innerHTML = editor.toolbarHtml();
  $("tools").querySelectorAll<HTMLElement>(".tool").forEach((b) => (b.onclick = () => editor.setTool(b.dataset.tool as Tool)));
}
editor.onToolChange = () => renderTools();
editor.onChange = () => {
  ($("undoBtn") as HTMLButtonElement).disabled = editor.undoStack.length === 0;
  ($("redoBtn") as HTMLButtonElement).disabled = editor.redoStack.length === 0;
  $("zoomLabel").textContent = `${Math.round(editor.zoom * 100)}%`;
  $("titleInfo").textContent = editor.loaded ? `${editor.width} × ${editor.height} px` : "";
};
editor.onPick = async (hex) => {
  await api.copyText(hex);
  setColor(hex);
  toast(`Farbe ${hex} kopiert`);
};

function setColor(c: string) {
  editor.setColor(c);
  document.querySelectorAll<HTMLElement>(".sw").forEach((s) => s.classList.toggle("on", s.dataset.c === c));
}
$("swatches").innerHTML =
  COLORS.map((c) => `<span class="sw" data-c="${c}" style="background:${c}" title="${c}"></span>`).join("") +
  `<label class="sw custom" title="Eigene Farbe"><input type="color" id="customColor" value="#8E7CFF"/></label>`;
document.querySelectorAll<HTMLElement>(".sw[data-c]").forEach((s) => (s.onclick = () => setColor(s.dataset.c!)));
$<HTMLInputElement>("customColor").oninput = (e) => setColor((e.target as HTMLInputElement).value.toUpperCase());
setColor(COLORS[0]);
const sizeRange = $<HTMLInputElement>("sizeRange");
sizeRange.oninput = () => {
  editor.setSize(+sizeRange.value);
  paintRange(sizeRange);
};
paintRange(sizeRange);
$("undoBtn").onclick = () => editor.undo();
$("redoBtn").onclick = () => editor.redo();
$("fitBtn").onclick = () => editor.zoomFit();
$("cropApply").onclick = () => editor.commitCrop(true);
$("cropCancel").onclick = () => editor.commitCrop(false);
renderTools();

async function loadPending(info: PendingInfo | null) {
  if (!info) return;
  currentPending = info;
  await editor.load(moonUrl(`pending/${info.version}`));
  $("editorEmpty").style.display = "none";
  $("editor").classList.add("on");
  $("ocrPanel").hidden = true;
  showView("editor");
}

async function pngBytes() {
  return blobBytes(await editor.exportBlob("image/png"));
}

async function doCopy() {
  if (!editor.loaded) return;
  try {
    await api.copyImage(await pngBytes());
    toast("In die Zwischenablage kopiert");
  } catch (e) {
    toast(String(e), { error: true });
  }
}

function mimeFor(fmt: string) {
  return fmt === "jpg" ? "image/jpeg" : fmt === "webp" ? "image/webp" : "image/png";
}

async function doSave(path?: string) {
  if (!editor.loaded) return;
  const fmt = path ? (path.split(".").pop() || "png").toLowerCase().replace("jpeg", "jpg") : settings.format;
  try {
    const blob = await editor.exportBlob(mimeFor(fmt), settings.jpgQuality / 100);
    const saved = await api.saveImage(await blobBytes(blob), fmt, path, currentPending?.mode);
    toast(`Gespeichert: ${saved.split(/[\\/]/).pop()}`, { action: { label: "Zeigen", run: () => api.reveal(saved) }, ms: 5000 });
  } catch (e) {
    toast(String(e), { error: true });
  }
}

async function doSaveAs() {
  if (!editor.loaded) return;
  const path = await saveDialog({
    defaultPath: `${settings.saveFolder}\\${await api.previewName(settings.filePattern)}`.replace(/\.png$/, `.${settings.format}`),
    filters: [
      { name: "PNG", extensions: ["png"] },
      { name: "JPG", extensions: ["jpg", "jpeg"] },
      { name: "WebP", extensions: ["webp"] },
    ],
  });
  if (path) await doSave(path);
}

async function doPin() {
  if (!editor.loaded) return;
  await api.pin(await pngBytes());
}

async function doOcr() {
  if (!editor.loaded) return;
  $("ocrPanel").hidden = false;
  $<HTMLTextAreaElement>("ocrText").value = "";
  $("ocrInfo").textContent = "Erkenne Text …";
  try {
    showOcr(await api.ocr(await pngBytes()));
  } catch (e) {
    showOcr(`⚠ ${e}`);
  }
}

function showOcr(text: string) {
  $("ocrPanel").hidden = false;
  $<HTMLTextAreaElement>("ocrText").value = text;
  const words = text.trim() ? text.trim().split(/\s+/).length : 0;
  $("ocrInfo").textContent = text.startsWith("⚠") ? "" : `${words} Wörter`;
}

$("actCopy").onclick = doCopy;
$("actSave").onclick = () => doSave();
$("actSaveAs").onclick = doSaveAs;
$("actPin").onclick = doPin;
$("actOcr").onclick = doOcr;
$("ocrClose").onclick = () => ($("ocrPanel").hidden = true);
$("ocrCopy").onclick = async () => {
  await api.copyText($<HTMLTextAreaElement>("ocrText").value);
  toast("Text kopiert");
};

window.addEventListener("keydown", (e) => {
  const inField = (e.target as HTMLElement).matches("input, textarea, select");
  if (inField) return;
  const editorOn = $("view-editor").classList.contains("on") && editor.loaded;
  const k = e.key.toLowerCase();
  if ((e.ctrlKey || e.metaKey) && editorOn) {
    if (k === "z" && !e.shiftKey) editor.undo();
    else if (k === "y" || (k === "z" && e.shiftKey)) editor.redo();
    else if (k === "c") doCopy();
    else if (k === "s" && e.shiftKey) doSaveAs();
    else if (k === "s") doSave();
    else if (k === "0") editor.zoomFit();
    else if (k === "1") editor.setZoom(1);
    else return;
    e.preventDefault();
    return;
  }
  if (!editorOn) return;
  if (e.key === "Delete" || e.key === "Backspace") editor.deleteSelected();
  else if (e.key === "Enter" && editor.tool === "crop") editor.commitCrop(true);
  else if (e.key === "Escape") editor.commitCrop(false);
  else {
    const t = TOOLS.find((x) => x.key.toLowerCase() === k);
    if (t && !e.altKey) editor.setTool(t.id);
  }
});

// ------------------------------------------------------------------ Verlauf
let historyCache: HistoryItem[] = [];
async function renderHistory() {
  historyCache = await api.history();
  const grid = $("historyGrid");
  if (!historyCache.length) {
    grid.innerHTML = `<div class="history-empty">Noch keine Screenshots. Sie erscheinen hier automatisch.</div>`;
  } else {
    grid.innerHTML = historyCache
      .map(
        (h) => `<div class="hcard" data-file="${h.file}">
          <div class="img" style="background-image:url('${moonUrl("history/" + encodeURIComponent(h.thumb))}')"></div>
          <div class="meta"><span>${h.time}</span>${h.w}×${h.h}</div>
          <div class="hact">
            <button class="btn icon small" data-act="copy" title="Kopieren">${icon("copy")}</button>
            <button class="btn icon small" data-act="pin" title="Anheften">${icon("pin")}</button>
            <button class="btn icon small danger" data-act="del" title="Löschen">${icon("trash")}</button>
          </div>
        </div>`,
      )
      .join("");
    grid.querySelectorAll<HTMLElement>(".hcard").forEach((card) => {
      const file = card.dataset.file!;
      card.querySelector<HTMLElement>(".img")!.onclick = async () => loadPending(await api.historyOpen(file));
      card.querySelectorAll<HTMLElement>("[data-act]").forEach((b) => {
        b.onclick = async (e) => {
          e.stopPropagation();
          const bytes = new Uint8Array(await (await fetch(moonUrl("history/" + encodeURIComponent(file)))).arrayBuffer());
          if (b.dataset.act === "copy") {
            await api.copyImage(bytes);
            toast("Kopiert");
          } else if (b.dataset.act === "pin") {
            await api.pin(bytes);
          } else {
            await api.historyDelete(file);
            renderHistory();
            renderRecent();
          }
        };
      });
    });
  }
}

async function renderRecent() {
  const items = (await api.history()).slice(0, 8);
  const strip = $("recentStrip");
  strip.innerHTML = items.length
    ? items
        .map((h) => `<div class="thumb" data-file="${h.file}" title="${h.time}" style="background-image:url('${moonUrl("history/" + encodeURIComponent(h.thumb))}')"></div>`)
        .join("")
    : `<span class="recent-empty">Deine letzten Screenshots erscheinen hier.</span>`;
  strip.querySelectorAll<HTMLElement>(".thumb").forEach((t) => (t.onclick = async () => loadPending(await api.historyOpen(t.dataset.file!))));
}
$("histFolder").onclick = () => api.historyFolder();
$("histClear").onclick = async () => {
  await api.historyClear();
  renderHistory();
  renderRecent();
};

// ------------------------------------------------------------------ Einstellungen
let saveTimer = 0;
async function update(patch: Partial<Settings>, rerender = false) {
  settings = { ...settings, ...patch };
  applyTheme(settings, $("appBg"));
  renderSegs();
  renderModes();
  renderSavePanel();
  if (rerender) renderSettings();
  clearTimeout(saveTimer);
  saveTimer = window.setTimeout(async () => {
    try {
      const failed = await api.saveSettings(settings);
      if (failed.length) toast(`Hotkey nicht verfügbar: ${failed.map(prettyKey).join(", ")}`, { error: true, ms: 5000 });
      const hint = $("savedHint");
      hint.classList.add("show");
      setTimeout(() => hint.classList.remove("show"), 1200);
    } catch (e) {
      toast(String(e), { error: true });
    }
  }, 350);
}

const HOTKEY_NAMES: [keyof Settings["hotkeys"], string][] = [
  ["region", "Bereich"],
  ["window", "Fenster"],
  ["fullscreen", "Vollbild"],
  ["monitor", "Monitor"],
  ["freeform", "Freiform"],
  ["scroll", "Scroll-Screenshot"],
  ["record", "Video starten/stoppen"],
  ["ocr", "Text erkennen"],
  ["color", "Farbwähler"],
];

const sw = (id: string, on: boolean) => `<label class="switch"><input type="checkbox" id="${id}" ${on ? "checked" : ""}/><span></span></label>`;

function renderSettings() {
  const s = settings;
  $("settings").innerHTML = `
  <div class="panel sgroup">
    <h3>${icon("moon")} Darstellung</h3>
    <div class="bg-pick">${BACKGROUNDS.map(
      (b) => `<div class="bg-opt${s.background === b.id ? " on" : ""}" data-bg="${b.id}" style="background:${
        b.id === "eigen" ? (s.customBackground ? backgroundCss("eigen", moonUrl("bg/" + Date.now())) : "rgba(var(--moon-bg-rgb),.7)") : backgroundCss(b.id)
      }"><span>${b.name}</span></div>`,
    ).join("")}</div>
    <div class="srow"><label>Eigenes Bild<span class="hint">${s.customBackground ? s.customBackground.split(/[\\/]/).pop() : "keins gewählt"}</span></label><button class="btn small" id="pickBg">${icon("image")}Bild wählen</button></div>
    <div class="srow"><label>Sichtbarkeit<span class="hint">Wie deckend die Panels über dem Hintergrund sind</span></label><input type="range" id="visRange" min="20" max="100" value="${s.visibility}"/><span class="val" id="visVal">${s.visibility}%</span></div>
    <div class="srow"><label>Weiche Animationen<span class="hint">Aus spart Leistung</span></label>${sw("anim", s.animations)}</div>
    <div class="srow"><label>Glas-Unschärfe<span class="hint">Aus spart Leistung auf schwachen Geräten</span></label>${sw("blurOn", s.glassBlur)}</div>
  </div>

  <div class="panel sgroup">
    <h3>${icon("region")} Aufnahme</h3>
    <div class="srow"><label>Timer</label><div class="seg" id="setDelay">${[0, 3, 5, 10]
      .map((d) => `<button data-d="${d}" class="${s.delay === d ? "on" : ""}">${d ? d + " s" : "Aus"}</button>`)
      .join("")}</div></div>
    <div class="srow"><label>Lupe beim Auswählen<span class="hint">Mit Pixel-Koordinaten und Farbwert</span></label>${sw("mag", s.magnifier)}</div>
    <div class="srow"><label>Abdunklung</label><input type="range" id="dimRange" min="0" max="85" value="${s.dim}"/><span class="val" id="dimVal">${s.dim}%</span></div>
    <div class="srow"><label>Nach Aufnahme Editor öffnen</label>${sw("openEd", s.openEditor)}</div>
    <div class="srow"><label>Video-Format</label><div class="seg" id="setFmt"><button data-f="mp4" class="${s.recordFormat === "mp4" ? "on" : ""}">MP4</button><button data-f="gif" class="${s.recordFormat === "gif" ? "on" : ""}">GIF</button></div></div>
    <div class="srow"><label>Bilder pro Sekunde (MP4)<span class="hint">Weniger = weniger Last</span></label><select id="fps">${[15, 24, 30, 60]
      .map((f) => `<option ${s.recordFps === f ? "selected" : ""}>${f}</option>`)
      .join("")}</select></div>
    <div class="srow"><label>Bilder pro Sekunde (GIF)</label><select id="gifFps">${[8, 10, 12, 15, 20]
      .map((f) => `<option ${s.gifFps === f ? "selected" : ""}>${f}</option>`)
      .join("")}</select></div>
    ${IS_MAC ? "" : `<div class="srow"><label>Mauszeiger im Video</label>${sw("cursor", s.recordCursor)}</div>`}
    <div class="srow"><label>Texterkennung (OCR)<span class="hint" id="ocrLangs">${IS_MAC ? "Sprachen werden geprüft …" : "Windows-Sprachen werden geprüft …"}</span></label><select id="ocrLang">
      <option value="auto" ${s.ocrLanguage === "auto" ? "selected" : ""}>Automatisch</option>
      <option value="de" ${s.ocrLanguage === "de" ? "selected" : ""}>Deutsch</option>
      <option value="en" ${s.ocrLanguage === "en" ? "selected" : ""}>Englisch</option></select></div>
  </div>

  <div class="panel sgroup" id="hotkeyGroup">
    <h3>${icon("timer")} Hotkeys</h3>
    ${IS_MAC ? "" : `<div class="srow"><label>Win+Shift+S übernehmen<span class="hint">Statt des Windows-Tools öffnet sich Moon Snip</span></label>${sw("winS", s.overrideWinShiftS)}</div>`}
    ${HOTKEY_NAMES.map(
      ([k, n]) => `<div class="srow"><label>${n}</label><input type="text" class="hotkey-input" data-hk="${k}" value="${prettyKey(s.hotkeys[k])}" placeholder="—" readonly/></div>`,
    ).join("")}
    <span class="hint dim" style="font-size:12px">Feld anklicken und Tasten drücken. Entf leert, Esc bricht ab.</span>
  </div>

  <div class="panel sgroup">
    <h3>${icon("save")} Speichern</h3>
    <div class="srow"><label>Automatisch kopieren</label>${sw("autoCopy", s.autoCopy)}</div>
    <div class="srow"><label>Automatisch speichern<span class="hint">Jeder Screenshot landet sofort im Ordner</span></label>${sw("autoSave", s.autoSave)}</div>
    <div class="srow"><label>Jedes Mal fragen<span class="hint">Nach jedem Screenshot Speicherort und Namen wählen</span></label>${sw("askSave", s.askSaveLocation)}</div>
    <div class="srow"><label>Ordner</label><input type="text" id="folder" value="${s.saveFolder}"/><button class="btn icon small" id="pickFolder" title="Ordner wählen">${icon("folder")}</button></div>
    <div class="srow"><label>Dateiname<span class="hint">{datum} {zeit} {nr} {modus} {jahr} {monat} {tag}</span></label><input type="text" id="pattern" value="${s.filePattern}"/></div>
    <div class="srow"><span class="lbl"></span><span class="name-preview" id="namePreview"></span></div>
    <div class="srow"><label>Format</label><div class="seg" id="setImgFmt">${["png", "jpg", "webp"]
      .map((f) => `<button data-f="${f}" class="${s.format === f ? "on" : ""}">${f.toUpperCase()}</button>`)
      .join("")}</div></div>
    <div class="srow"><label>Qualität (JPG/WebP)</label><input type="range" id="qRange" min="40" max="100" value="${s.jpgQuality}"/><span class="val" id="qVal">${s.jpgQuality}</span></div>
    <div class="srow"><label>Verlauf: Anzahl</label><select id="histLimit">${[10, 20, 30, 50, 100]
      .map((n) => `<option ${s.historyLimit === n ? "selected" : ""}>${n}</option>`)
      .join("")}</select></div>
  </div>

  <div class="panel sgroup">
    <h3>${icon("settings")} System</h3>
    <div class="srow"><label>${IS_MAC ? "Beim Anmelden starten" : "Mit Windows starten"}<span class="hint">${IS_MAC ? "Startet still in der Menüleiste" : "Startet still im Tray"}</span></label>${sw("autostart", s.autostart)}</div>
    <div class="srow"><label>Schließen = in den Tray<span class="hint">Hotkeys bleiben aktiv</span></label>${sw("tray", s.closeToTray)}</div>
    <div class="srow"><label>Version<span class="hint">${IS_MAC ? "Neuere Version? Neue .dmg installieren" : "Neuere Version? Installer erneut ausführen"}</span></label><span class="val" id="appVersion" style="width:auto">…</span></div>
    <div class="srow"><label>Moon Snip beenden</label><button class="btn small danger" id="quitBtn">Beenden</button></div>
  </div>`;

  const chk = (id: string, key: keyof Settings) => ($<HTMLInputElement>(id).onchange = (e) => update({ [key]: (e.target as HTMLInputElement).checked } as Partial<Settings>));
  chk("anim", "animations");
  chk("blurOn", "glassBlur");
  chk("mag", "magnifier");
  chk("openEd", "openEditor");
  if (!IS_MAC) chk("cursor", "recordCursor"); // macOS nimmt den Zeiger hier nicht mit auf
  if (!IS_MAC) chk("winS", "overrideWinShiftS"); // gibt es nur unter Windows
  chk("autoCopy", "autoCopy");
  chk("autoSave", "autoSave");
  chk("askSave", "askSaveLocation");
  chk("autostart", "autostart");
  chk("tray", "closeToTray");

  const range = (id: string, val: string, key: keyof Settings, suffix: string) => {
    const r = $<HTMLInputElement>(id);
    paintRange(r);
    r.oninput = () => {
      paintRange(r);
      $(val).textContent = r.value + suffix;
      update({ [key]: +r.value } as Partial<Settings>);
    };
  };
  range("visRange", "visVal", "visibility", "%");
  range("dimRange", "dimVal", "dim", "%");
  range("qRange", "qVal", "jpgQuality", "");

  document.querySelectorAll<HTMLElement>(".bg-opt").forEach(
    (b) =>
      (b.onclick = () => {
        if (b.dataset.bg === "eigen" && !settings.customBackground) return pickBackground();
        update({ background: b.dataset.bg! }, true);
      }),
  );
  $("pickBg").onclick = pickBackground;
  document.querySelectorAll<HTMLElement>("#setDelay button").forEach((b) => (b.onclick = () => update({ delay: +b.dataset.d! }, true)));
  document.querySelectorAll<HTMLElement>("#setFmt button").forEach((b) => (b.onclick = () => update({ recordFormat: b.dataset.f as "mp4" }, true)));
  document.querySelectorAll<HTMLElement>("#setImgFmt button").forEach((b) => (b.onclick = () => update({ format: b.dataset.f as "png" }, true)));
  $<HTMLSelectElement>("fps").onchange = (e) => update({ recordFps: +(e.target as HTMLSelectElement).value });
  $<HTMLSelectElement>("gifFps").onchange = (e) => update({ gifFps: +(e.target as HTMLSelectElement).value });
  $<HTMLSelectElement>("histLimit").onchange = (e) => update({ historyLimit: +(e.target as HTMLSelectElement).value });
  $<HTMLSelectElement>("ocrLang").onchange = (e) => update({ ocrLanguage: (e.target as HTMLSelectElement).value as "auto" });
  $<HTMLInputElement>("folder").onchange = (e) => update({ saveFolder: (e.target as HTMLInputElement).value });
  $("pickFolder").onclick = pickSaveFolder;
  const pattern = $<HTMLInputElement>("pattern");
  const preview = async () => ($("namePreview").textContent = (await api.previewName(pattern.value)).replace(/png$/, settings.format));
  pattern.oninput = () => {
    preview();
    update({ filePattern: pattern.value });
  };
  preview();
  $("quitBtn").onclick = () => api.quit();
  getVersion().then((v) => ($("appVersion").textContent = `Moon Snip ${v}`));
  api.ocrLanguages().then((l) => ($("ocrLangs").textContent = l ? `Installiert: ${l}` : "Keine OCR-Sprache installiert"));
  setupHotkeyInputs();
}

async function pickSaveFolder() {
  const dir = await openDialog({ directory: true, defaultPath: settings.saveFolder, title: "Speicherort für Screenshots wählen" });
  if (typeof dir === "string") {
    update({ saveFolder: dir, autoSave: true, askSaveLocation: false }, true);
    toast(`Screenshots werden gespeichert in: ${dir}`);
  }
}

// ------------------------------------------------------------------ Speicherort (Startseite)
function renderSavePanel() {
  const s = settings;
  const p = s.saveFolder;
  $("savePathText").textContent = p.length > 42 ? "…" + p.slice(-40) : p;
  $("savePath").title = `${p}
Klicken, um einen anderen Ordner zu wählen`;
  $<HTMLInputElement>("homeAutoSave").checked = s.autoSave;
  $<HTMLInputElement>("homeAsk").checked = s.askSaveLocation;
  document.querySelector(".save-panel")?.classList.toggle("off", !s.autoSave && !s.askSaveLocation);
}
$("savePath").onclick = pickSaveFolder;
$("homePickFolder").onclick = pickSaveFolder;
$("homeOpenFolder").onclick = () => api.openFolder(settings.saveFolder);
$<HTMLInputElement>("homeAutoSave").onchange = (e) => update({ autoSave: (e.target as HTMLInputElement).checked }, true);
$<HTMLInputElement>("homeAsk").onchange = (e) => update({ askSaveLocation: (e.target as HTMLInputElement).checked }, true);

async function pickBackground() {
  const file = await openDialog({ filters: [{ name: "Bilder", extensions: ["png", "jpg", "jpeg"] }] });
  if (typeof file === "string") update({ customBackground: file, background: "eigen" }, true);
}

function comboFromEvent(e: KeyboardEvent): string | null {
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Super");
  const code = e.code;
  let key = "";
  if (/^Key[A-Z]$/.test(code)) key = code.slice(3);
  else if (/^Digit\d$/.test(code)) key = code.slice(5);
  else if (/^F\d{1,2}$/.test(code)) key = code;
  else if (code === "PrintScreen") key = "PrintScreen";
  else if (["Insert", "Home", "End", "PageUp", "PageDown", "Space"].includes(code)) key = code;
  if (!key) return null;
  if (!mods.length && !/^F\d|PrintScreen/.test(key)) return null;
  return [...mods, key].join("+");
}

function setupHotkeyInputs() {
  document.querySelectorAll<HTMLInputElement>(".hotkey-input").forEach((inp) => {
    const k = inp.dataset.hk as keyof Settings["hotkeys"];
    inp.onfocus = () => {
      inp.classList.add("rec");
      inp.value = "Tasten drücken …";
    };
    inp.onblur = () => {
      inp.classList.remove("rec");
      inp.value = prettyKey(settings.hotkeys[k]);
    };
    inp.onkeydown = (e) => {
      e.preventDefault();
      if (e.key === "Escape") return inp.blur();
      if (e.key === "Delete" || e.key === "Backspace") {
        update({ hotkeys: { ...settings.hotkeys, [k]: "" } });
        return inp.blur();
      }
      const combo = comboFromEvent(e);
      if (!combo) return;
      update({ hotkeys: { ...settings.hotkeys, [k]: combo } });
      inp.blur();
    };
  });
}

// ------------------------------------------------------------------ Ereignisse aus Rust
listen<PendingInfo & { saved?: string; copied: boolean }>("capture-ready", async (e) => {
  await loadPending(e.payload);
  renderRecent();
  const parts = [];
  if (e.payload.copied) parts.push("kopiert");
  if (e.payload.saved) parts.push("gespeichert");
  toast(`Screenshot ${e.payload.w}×${e.payload.h}${parts.length ? " " + parts.join(" und ") : ""}`);
});
listen<string>("ocr-result", async (e) => {
  await loadPending(await api.pending());
  showOcr(e.payload);
  if (!e.payload.startsWith("⚠")) toast("Text erkannt und kopiert");
});
listen<{ ok: boolean; path: string; message: string }>("record-done", (e) => {
  if (e.payload.ok) {
    toast(`${e.payload.message}: ${e.payload.path.split(/[\\/]/).pop()}`, {
      action: { label: "Zeigen", run: () => api.reveal(e.payload.path) },
      ms: 7000,
    });
  } else {
    toast(e.payload.message, { error: true, ms: 6000 });
  }
});
listen<string>("toast", (e) => toast(e.payload));
listen<string>("navigate", (e) => showView(e.payload));
listen("settings-changed", async () => {
  settings = await api.settings();
  renderSavePanel();
  renderSettings();
});

// ------------------------------------------------------------------ Start
async function start() {
  settings = await api.settings();
  applyTheme(settings, $("appBg"));
  renderModes();
  renderSegs();
  renderSettings();
  renderSavePanel();
  renderRecent();
  const pending = await api.pending();
  if (pending) loadPending(pending).then(() => showView("home"));
  // kurzer Mond-Ladescreen
  const splashMs = settings.animations && !shotMode ? 1100 : 700;
  setTimeout(() => {
    $("splash").classList.add("gone");
    setTimeout(() => {
      $("splash").remove();
      if (shotMode) selfTest();
      api.ready();
    }, 450);
  }, splashMs);
}
// Prüf-Modus: kann die Seite Bilder von Moon Snip lesen und exportieren?
async function selfTest() {
  try {
    const url = await imageUrl(moonUrl("selftest"));
    const img = new Image();
    img.src = url;
    await img.decode();
    const c = document.createElement("canvas");
    c.width = img.naturalWidth;
    c.height = img.naturalHeight;
    const g = c.getContext("2d")!;
    g.drawImage(img, 0, 0);
    const px = g.getImageData(c.width >> 1, c.height >> 1, 1, 1).data;
    const blob = await new Promise<Blob | null>((r) => c.toBlob(r, "image/png"));
    await invoke("diag", { msg: `selftest ok blob=${url.startsWith("blob:")} size=${c.width}x${c.height} px=${px.join(",")} export=${blob?.size ?? 0}` });
  } catch (e) {
    await invoke("diag", { msg: `selftest FAILED: ${e}` });
  }
}

start();
