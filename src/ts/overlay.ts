// Auswahl-Overlay: ein Fenster pro Monitor mit dem eingefrorenen Bildschirmbild.
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { imageUrl, moonUrl } from "./api";
import { icon } from "./icons";

interface WinInfo { title: string; x: number; y: number; w: number; h: number }
interface Info {
  mode: string; index: number; x: number; y: number; w: number; h: number; scale: number;
  windows: WinInfo[]; magnifier: boolean; dim: number; recordFormat: string; animations: boolean;
}
type R = { x: number; y: number; w: number; h: number };

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const index = +(new URLSearchParams(location.search).get("m") ?? 0);
const layer = $<HTMLCanvasElement>("layer");
const ctx = layer.getContext("2d")!;
const img = $<HTMLImageElement>("shot");
const full = document.createElement("canvas");
const fctx = full.getContext("2d", { willReadFrequently: true })!;
const magCanvas = $<HTMLCanvasElement>("magCanvas");
const mctx = magCanvas.getContext("2d")!;
const ACCENT = getComputedStyle(document.documentElement).getPropertyValue("--moon-accent").trim() || "#8e7cff";

let info: Info;
let mode = "region";
let kx = 1, ky = 1; // CSS-Pixel → Bildpixel
let mouse = { x: -1, y: -1 };
let sel: R | null = null;
let phase: "idle" | "draw" | "adjust" | "handle" | "move" = "idle";
let handle = "";
let anchor = { x: 0, y: 0 };
let moveFrom = { x: 0, y: 0, r: { x: 0, y: 0, w: 0, h: 0 } };
let lasso: number[] = [];
let hoverWin: R | null = null;
let finished = false;

const RECT_MODES = ["region", "scroll", "record", "ocr"];
const ADJUST_MODES = ["scroll", "record"]; // hier wird erst bestätigt

// ------------------------------------------------------------------ Start
async function init() {
  info = await invoke<Info>("overlay_info", { index });
  mode = info.mode;
  document.documentElement.classList.toggle("no-anim", !info.animations);
  // Als blob: laden, sonst sperrt der Browser das Auslesen der Pixel (Lupe, Farbwert).
  img.src = await imageUrl(moonUrl(`shot/${index}?t=${Date.now()}`));
  await img.decode();
  full.width = img.naturalWidth;
  full.height = img.naturalHeight;
  fctx.drawImage(img, 0, 0);
  resize();
  buildToolbar();
  draw(); // sofort zeichnen: im versteckten Fenster läuft auf dem Mac kein requestAnimationFrame
  const w = getCurrentWindow();
  await w.show();
  await w.setFocus();
}

function resize() {
  layer.width = Math.round(innerWidth * devicePixelRatio);
  layer.height = Math.round(innerHeight * devicePixelRatio);
  ctx.setTransform(devicePixelRatio, 0, 0, devicePixelRatio, 0, 0);
  kx = img.naturalWidth / innerWidth;
  ky = img.naturalHeight / innerHeight;
}
addEventListener("resize", () => {
  resize();
  render();
});

// ------------------------------------------------------------------ Werkzeugleiste
const TB: { id: string; name: string; ic: string }[] = [
  { id: "region", name: "Bereich", ic: "region" },
  { id: "freeform", name: "Freiform", ic: "freeform" },
  { id: "window", name: "Fenster", ic: "window" },
  { id: "monitor", name: "Monitor", ic: "monitor" },
  { id: "fullscreen", name: "Vollbild", ic: "fullscreen" },
];
const LABELS: Record<string, string> = {
  scroll: "Bereich zum Scrollen wählen",
  record: `Aufnahmebereich wählen (${"{f}"}) – Klick = ganzer Monitor`,
  ocr: "Bereich mit Text wählen",
  color: "Klicken, um den Farbwert zu kopieren",
};

function buildToolbar() {
  const otb = $("otb");
  if (LABELS[mode]) {
    const start = mode === "record" ? `${icon("record")}Aufnahme starten` : `${icon("scroll")}Scrollen starten`;
    otb.innerHTML = `<span class="label">${LABELS[mode].replace("{f}", info.recordFormat.toUpperCase())}</span>
      ${ADJUST_MODES.includes(mode) ? `<button class="start" id="tbStart" title="Starten (Enter)" hidden>${start}</button>` : ""}
      <button class="tool" id="tbClose" title="Abbrechen (Esc)">${icon("close")}</button>`;
    const sb = document.getElementById("tbStart");
    if (sb) sb.onclick = () => sel && finish(sel, mode);
  } else {
    otb.innerHTML =
      TB.map((t) => `<button class="tool${t.id === mode ? " on" : ""}" data-m="${t.id}" title="${t.name}">${icon(t.ic)}</button>`).join("") +
      `<span class="sep"></span><button class="tool" id="tbClose" title="Abbrechen (Esc)">${icon("close")}</button>`;
    otb.querySelectorAll<HTMLElement>("[data-m]").forEach(
      (b) =>
        (b.onclick = () => {
          if (b.dataset.m === "fullscreen") return finish({ x: 0, y: 0, w: 0, h: 0 }, "fullscreen");
          mode = b.dataset.m!;
          sel = null;
          phase = "idle";
          lasso = [];
          buildToolbar();
          render();
        }),
    );
  }
  $("tbClose").onclick = cancel;
  otb.addEventListener("pointerdown", (e) => e.stopPropagation());
}

// ------------------------------------------------------------------ Hilfen
const norm = (a: { x: number; y: number }, b: { x: number; y: number }): R => ({
  x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y),
});
const clampPt = (x: number, y: number) => ({ x: Math.max(0, Math.min(innerWidth, x)), y: Math.max(0, Math.min(innerHeight, y)) });

function windowAt(x: number, y: number): R | null {
  const gx = info.x + x * kx;
  const gy = info.y + y * ky;
  for (const w of info.windows) {
    if (gx >= w.x && gx < w.x + w.w && gy >= w.y && gy < w.y + w.h) {
      const l = Math.max(0, (w.x - info.x) / kx);
      const t = Math.max(0, (w.y - info.y) / ky);
      const r = Math.min(innerWidth, (w.x + w.w - info.x) / kx);
      const b = Math.min(innerHeight, (w.y + w.h - info.y) / ky);
      return { x: l, y: t, w: r - l, h: b - t };
    }
  }
  return null;
}

function hexAt(x: number, y: number) {
  const px = Math.min(full.width - 1, Math.max(0, Math.floor(x * kx)));
  const py = Math.min(full.height - 1, Math.max(0, Math.floor(y * ky)));
  let d: ArrayLike<number> = [0, 0, 0];
  try {
    d = fctx.getImageData(px, py, 1, 1).data;
  } catch {
    /* Pixel nicht lesbar */
  }
  return { hex: "#" + [d[0], d[1], d[2]].map((v) => v.toString(16).padStart(2, "0")).join("").toUpperCase(), px, py };
}

// ------------------------------------------------------------------ Zeichnen
let raf = 0;
function render() {
  if (raf) return;
  raf = requestAnimationFrame(() => {
    raf = 0;
    draw();
  });
}

function draw() {
  const W = innerWidth, H = innerHeight;
  ctx.clearRect(0, 0, W, H);
  const dim = `rgba(10, 7, 25, ${(info?.dim ?? 45) / 100})`;
  ctx.fillStyle = dim;

  let focus: R | null = null;
  if (mode === "window") focus = hoverWin;
  else if (mode === "monitor") focus = mouse.x >= 0 ? { x: 0, y: 0, w: W, h: H } : null;
  else if (RECT_MODES.includes(mode)) focus = sel;

  if (mode === "freeform" && lasso.length > 4) {
    ctx.fillRect(0, 0, W, H);
    ctx.save();
    ctx.beginPath();
    ctx.moveTo(lasso[0], lasso[1]);
    for (let i = 2; i < lasso.length; i += 2) ctx.lineTo(lasso[i], lasso[i + 1]);
    ctx.closePath();
    ctx.globalCompositeOperation = "destination-out";
    ctx.fillStyle = "#000";
    ctx.fill();
    ctx.restore();
    glowStroke(() => {
      ctx.beginPath();
      ctx.moveTo(lasso[0], lasso[1]);
      for (let i = 2; i < lasso.length; i += 2) ctx.lineTo(lasso[i], lasso[i + 1]);
      if (phase !== "draw") ctx.closePath();
    });
  } else if (focus && focus.w > 0 && focus.h > 0) {
    ctx.fillRect(0, 0, W, focus.y);
    ctx.fillRect(0, focus.y + focus.h, W, H - focus.y - focus.h);
    ctx.fillRect(0, focus.y, focus.x, focus.h);
    ctx.fillRect(focus.x + focus.w, focus.y, W - focus.x - focus.w, focus.h);
    const f = focus;
    glowStroke(() => {
      ctx.beginPath();
      ctx.rect(f.x + 1, f.y + 1, Math.max(0, f.w - 2), Math.max(0, f.h - 2));
    });
    if (RECT_MODES.includes(mode)) drawHandles(f);
  } else {
    ctx.fillRect(0, 0, W, H);
  }

  // Größenanzeige
  const tag = $("sizeTag");
  const showRect = focus && focus.w > 0 ? focus : null;
  if (showRect || (mode === "freeform" && lasso.length > 4)) {
    let r = showRect;
    if (!r) {
      const xs = lasso.filter((_, i) => i % 2 === 0), ys = lasso.filter((_, i) => i % 2 === 1);
      r = { x: Math.min(...xs), y: Math.min(...ys), w: Math.max(...xs) - Math.min(...xs), h: Math.max(...ys) - Math.min(...ys) };
    }
    tag.hidden = false;
    tag.textContent = `${Math.round(r.w * kx)} × ${Math.round(r.h * ky)} px`;
    const ty = r.y > 34 ? r.y - 30 : r.y + 8;
    tag.style.left = `${Math.min(W - 130, Math.max(4, r.x))}px`;
    tag.style.top = `${ty}px`;
  } else tag.hidden = true;

  drawMagnifier();
  positionConfirm();
}

function glowStroke(path: () => void) {
  ctx.save();
  ctx.strokeStyle = ACCENT;
  ctx.lineWidth = 2;
  ctx.shadowColor = ACCENT;
  ctx.shadowBlur = 12;
  path();
  ctx.stroke();
  ctx.shadowBlur = 0;
  ctx.stroke();
  ctx.restore();
}

function handlePoints(r: R): [string, number, number][] {
  const pts: [string, number, number][] = [
    ["nw", r.x, r.y], ["ne", r.x + r.w, r.y], ["sw", r.x, r.y + r.h], ["se", r.x + r.w, r.y + r.h],
  ];
  if (phase === "adjust" || phase === "handle" || phase === "move") {
    pts.push(["n", r.x + r.w / 2, r.y], ["s", r.x + r.w / 2, r.y + r.h], ["w", r.x, r.y + r.h / 2], ["e", r.x + r.w, r.y + r.h / 2]);
  }
  return pts;
}

function drawHandles(r: R) {
  ctx.save();
  for (const [, x, y] of handlePoints(r)) {
    ctx.fillStyle = "#EEEAFF";
    ctx.strokeStyle = ACCENT;
    ctx.lineWidth = 2;
    ctx.shadowColor = ACCENT;
    ctx.shadowBlur = 6;
    ctx.beginPath();
    ctx.roundRect(x - 5, y - 5, 10, 10, 3);
    ctx.fill();
    ctx.stroke();
  }
  ctx.restore();
}

function drawMagnifier() {
  const mag = $("mag");
  const want = (info?.magnifier || mode === "color") && mouse.x >= 0 && phase !== "move";
  if (!want) {
    mag.hidden = true;
    return;
  }
  const N = 21, Z = 7;
  const { hex, px, py } = hexAt(mouse.x, mouse.y);
  mctx.imageSmoothingEnabled = false;
  mctx.fillStyle = "#000";
  mctx.fillRect(0, 0, N * Z, N * Z);
  mctx.drawImage(full, px - (N >> 1), py - (N >> 1), N, N, 0, 0, N * Z, N * Z);
  mctx.strokeStyle = "rgba(238,234,255,0.12)";
  mctx.lineWidth = 1;
  for (let i = 1; i < N; i++) {
    mctx.beginPath(); mctx.moveTo(i * Z + 0.5, 0); mctx.lineTo(i * Z + 0.5, N * Z); mctx.stroke();
    mctx.beginPath(); mctx.moveTo(0, i * Z + 0.5); mctx.lineTo(N * Z, i * Z + 0.5); mctx.stroke();
  }
  const c = (N >> 1) * Z;
  mctx.strokeStyle = ACCENT;
  mctx.lineWidth = 2;
  mctx.strokeRect(c, c, Z, Z);
  $("magPos").textContent = `X ${info.x + px}  ·  Y ${info.y + py}`;
  $("magHex").textContent = hex;
  $("magSwatch").style.background = hex;
  const mw = 149, mh = 200;
  let lx = mouse.x + 22, ly = mouse.y + 22;
  if (lx + mw > innerWidth) lx = mouse.x - mw - 22;
  if (ly + mh > innerHeight) ly = mouse.y - mh - 22;
  mag.style.left = `${lx}px`;
  mag.style.top = `${ly}px`;
  mag.hidden = false; // erst zeigen, wenn alles gezeichnet ist
}

/** Start-Knopf in der Leiste oben nur zeigen, wenn ein Bereich zum Bestätigen da ist. */
function positionConfirm() {
  const sb = document.getElementById("tbStart");
  if (sb) sb.hidden = !(phase === "adjust" && sel);
}

// ------------------------------------------------------------------ Maus
layer.addEventListener("pointerdown", (e) => {
  if (e.button === 2) return cancel();
  if (e.button !== 0) return;
  const p = clampPt(e.clientX, e.clientY);
  layer.setPointerCapture(e.pointerId);
  if (mode === "color") return pickColor();
  if (mode === "window") {
    const w = hoverWin ?? windowAt(p.x, p.y);
    if (w) finish(w, "window");
    return;
  }
  if (mode === "monitor") return finish({ x: 0, y: 0, w: innerWidth, h: innerHeight }, "monitor");
  if (mode === "freeform") {
    lasso = [p.x, p.y];
    phase = "draw";
    return;
  }
  // Rechteck-Modi
  if (phase === "adjust" && sel) {
    for (const [name, hx, hy] of handlePoints(sel)) {
      if (Math.abs(p.x - hx) <= 9 && Math.abs(p.y - hy) <= 9) {
        phase = "handle";
        handle = name;
        return;
      }
    }
    if (p.x > sel.x && p.x < sel.x + sel.w && p.y > sel.y && p.y < sel.y + sel.h) {
      phase = "move";
      moveFrom = { x: p.x, y: p.y, r: { ...sel } };
      return;
    }
  }
  anchor = p;
  sel = { x: p.x, y: p.y, w: 0, h: 0 };
  phase = "draw";
  render();
});

addEventListener("pointermove", (e) => {
  const p = clampPt(e.clientX, e.clientY);
  mouse = p;
  if (mode === "window") hoverWin = windowAt(p.x, p.y);
  if (phase === "draw") {
    if (mode === "freeform") {
      const lx = lasso[lasso.length - 2], ly = lasso[lasso.length - 1];
      if (Math.hypot(p.x - lx, p.y - ly) > 2) lasso.push(p.x, p.y);
    } else {
      let b = p;
      if (e.shiftKey) {
        const m = Math.max(Math.abs(p.x - anchor.x), Math.abs(p.y - anchor.y));
        b = { x: anchor.x + Math.sign(p.x - anchor.x || 1) * m, y: anchor.y + Math.sign(p.y - anchor.y || 1) * m };
      }
      sel = norm(anchor, b);
    }
  } else if (phase === "handle" && sel) {
    let { x, y, w, h } = sel;
    let x2 = x + w, y2 = y + h;
    if (handle.includes("w")) x = p.x;
    if (handle.includes("e")) x2 = p.x;
    if (handle.includes("n")) y = p.y;
    if (handle.includes("s")) y2 = p.y;
    sel = norm({ x, y }, { x: x2, y: y2 });
  } else if (phase === "move" && sel) {
    const r = moveFrom.r;
    sel = {
      ...r,
      x: Math.max(0, Math.min(innerWidth - r.w, r.x + p.x - moveFrom.x)),
      y: Math.max(0, Math.min(innerHeight - r.h, r.y + p.y - moveFrom.y)),
    };
  }
  render();
});

addEventListener("pointerup", () => {
  if (finished) return;
  if (mode === "freeform" && phase === "draw") {
    phase = "idle";
    if (lasso.length >= 8) return finishLasso();
    lasso = [];
    render();
    return;
  }
  if (phase === "draw") {
    const tiny = !sel || sel.w < 4 || sel.h < 4;
    if (tiny) {
      if (mode === "record") {
        sel = { x: 0, y: 0, w: innerWidth, h: innerHeight };
        phase = "adjust";
      } else {
        sel = null;
        phase = "idle";
      }
      render();
      return;
    }
    if (ADJUST_MODES.includes(mode)) phase = "adjust";
    else return finish(sel!, mode);
  } else if (phase === "handle" || phase === "move") {
    phase = "adjust";
  }
  render();
});

layer.addEventListener("dblclick", () => {
  if (phase === "adjust" && sel) finish(sel, mode);
});
addEventListener("contextmenu", (e) => e.preventDefault());
addEventListener("pointerleave", () => {
  mouse = { x: -1, y: -1 };
  hoverWin = null;
  render();
});

addEventListener("keydown", (e) => {
  if (e.key === "Escape") return cancel();
  if (e.key === "Enter" && sel && phase === "adjust") return finish(sel, mode);
  if (e.key.toLowerCase() === "c" && mouse.x >= 0 && !e.ctrlKey && !e.metaKey) return pickColor();
  if (e.key.startsWith("Arrow") && mouse.x >= 0) {
    // Feinjustierung der Lupe um 1 Bildpixel
    const step = e.shiftKey ? 10 : 1;
    if (e.key === "ArrowLeft") mouse.x -= step / kx;
    if (e.key === "ArrowRight") mouse.x += step / kx;
    if (e.key === "ArrowUp") mouse.y -= step / ky;
    if (e.key === "ArrowDown") mouse.y += step / ky;
    render();
  }
});


// ------------------------------------------------------------------ Abschluss
async function finish(r: R, m: string) {
  if (finished) return;
  finished = true;
  await invoke("overlay_finish", {
    args: { index, mode: m, x: r.x * kx, y: r.y * ky, w: r.w * kx, h: r.h * ky, points: [] },
  });
}

async function finishLasso() {
  if (finished) return;
  finished = true;
  const points: [number, number][] = [];
  for (let i = 0; i < lasso.length; i += 2) points.push([lasso[i] * kx, lasso[i + 1] * ky]);
  await invoke("overlay_finish", { args: { index, mode: "freeform", x: 0, y: 0, w: 0, h: 0, points } });
}

async function pickColor() {
  if (finished || mouse.x < 0) return;
  const { hex } = hexAt(mouse.x, mouse.y);
  await invoke("overlay_color", { hex });
  if (mode === "color") {
    finished = true;
    const f = $("flash");
    f.hidden = false;
    f.innerHTML = `<span style="display:inline-block;width:14px;height:14px;border-radius:4px;background:${hex};margin-right:8px;vertical-align:-2px"></span>${hex} kopiert`;
    setTimeout(() => invoke("overlay_cancel"), 550);
  } else {
    const f = $("flash");
    f.hidden = false;
    f.textContent = `${hex} kopiert`;
    setTimeout(() => (f.hidden = true), 700);
  }
}

function cancel() {
  if (finished) return;
  finished = true;
  invoke("overlay_cancel");
}

init().catch(() => invoke("overlay_cancel"));
