// Bild-Editor: Pfeil, Rechteck, Kreis, Linie, Stift, Textmarker, Text,
// nummerierte Marker, Unschärfe, Pixelieren, Zuschneiden, Pipette, Rückgängig/Wiederholen.
import { icon } from "./icons";
import { imageUrl } from "./api";

export type Tool =
  | "select"
  | "arrow"
  | "rect"
  | "ellipse"
  | "line"
  | "pen"
  | "highlighter"
  | "text"
  | "marker"
  | "blur"
  | "pixel"
  | "crop"
  | "pipette";

type Box = { x1: number; y1: number; x2: number; y2: number };
type Shape =
  | ({ t: "arrow" | "line" | "rect" | "ellipse"; color: string; size: number } & Box)
  | { t: "pen" | "highlighter"; pts: number[]; color: string; size: number }
  | { t: "text"; x: number; y: number; text: string; color: string; size: number }
  | { t: "marker"; x: number; y: number; n: number; color: string; size: number }
  | ({ t: "blur" | "pixel"; size: number } & Box);

interface Snapshot {
  base: HTMLCanvasElement;
  shapes: Shape[];
}

export const TOOLS: { id: Tool; name: string; key: string; icon: string }[] = [
  { id: "select", name: "Auswählen / Verschieben", key: "V", icon: "select" },
  { id: "arrow", name: "Pfeil", key: "A", icon: "arrow" },
  { id: "rect", name: "Rechteck", key: "R", icon: "rect" },
  { id: "ellipse", name: "Kreis / Ellipse", key: "E", icon: "ellipse" },
  { id: "line", name: "Linie", key: "L", icon: "line" },
  { id: "pen", name: "Stift", key: "P", icon: "pen" },
  { id: "highlighter", name: "Textmarker", key: "H", icon: "highlighter" },
  { id: "text", name: "Text", key: "T", icon: "text" },
  { id: "marker", name: "Nummerierter Marker", key: "N", icon: "marker" },
  { id: "blur", name: "Unschärfe", key: "B", icon: "blur" },
  { id: "pixel", name: "Pixelieren", key: "X", icon: "pixel" },
  { id: "crop", name: "Zuschneiden", key: "C", icon: "crop" },
  { id: "pipette", name: "Farbe aufnehmen (Hex kopieren)", key: "I", icon: "pipette" },
];

export const COLORS = ["#8E7CFF", "#FF5C7A", "#FFB547", "#5BE3A1", "#4FB3FF", "#EEEAFF", "#130F28"];

const norm = (b: Box) => ({
  x: Math.min(b.x1, b.x2),
  y: Math.min(b.y1, b.y2),
  w: Math.abs(b.x2 - b.x1),
  h: Math.abs(b.y2 - b.y1),
});

export class Editor {
  canvas: HTMLCanvasElement;
  ctx: CanvasRenderingContext2D;
  base: HTMLCanvasElement = document.createElement("canvas");
  shapes: Shape[] = [];
  undoStack: Snapshot[] = [];
  redoStack: Snapshot[] = [];
  tool: Tool = "arrow";
  color = COLORS[0];
  size = 4;
  zoom = 1;
  loaded = false;
  private draft: Shape | null = null;
  private selected = -1;
  private dragStart: { x: number; y: number; orig: Shape } | null = null;
  private shift = false;
  private rafPending = false;
  private tmp = document.createElement("canvas");
  private crop: Box | null = null;
  onChange: () => void = () => {};
  onPick: (hex: string) => void = () => {};
  onToolChange: (t: Tool) => void = () => {};

  constructor(
    canvas: HTMLCanvasElement,
    private wrap: HTMLElement,
    private stage: HTMLElement,
    private cropBox: HTMLElement,
  ) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d")!;
    canvas.addEventListener("pointerdown", (e) => this.down(e));
    window.addEventListener("pointermove", (e) => this.move(e));
    window.addEventListener("pointerup", (e) => this.up(e));
    window.addEventListener("keydown", (e) => (this.shift = e.shiftKey));
    window.addEventListener("keyup", (e) => (this.shift = e.shiftKey));
    stage.addEventListener(
      "wheel",
      (e) => {
        if (!(e.ctrlKey || e.metaKey) || !this.loaded) return;
        e.preventDefault();
        this.setZoom(this.zoom * (e.deltaY < 0 ? 1.12 : 1 / 1.12));
      },
      { passive: false },
    );
    this.setupCropBox();
    new ResizeObserver(() => this.loaded && this.zoomFitIfAuto()).observe(stage);
  }

  private autoFit = true;

  /** Lädt ein Bild als neue Grundlage. */
  async load(url: string) {
    const img = new Image();
    img.src = await imageUrl(url); // blob: – sonst sind Pipette, Unschärfe und Export gesperrt
    await img.decode();
    if (img.src.startsWith("blob:")) URL.revokeObjectURL(img.src);
    this.base = document.createElement("canvas");
    this.base.width = img.naturalWidth;
    this.base.height = img.naturalHeight;
    this.base.getContext("2d")!.drawImage(img, 0, 0);
    this.shapes = [];
    this.undoStack = [];
    this.redoStack = [];
    this.selected = -1;
    this.loaded = true;
    this.resizeCanvas();
    this.autoFit = true;
    this.zoomFit();
    this.render();
    this.onChange();
  }

  get width() {
    return this.base.width;
  }
  get height() {
    return this.base.height;
  }

  private resizeCanvas() {
    this.canvas.width = this.base.width;
    this.canvas.height = this.base.height;
  }

  /** Strichstärke in Bildpixeln (große Screenshots bekommen dickere Striche). */
  private px(size = this.size) {
    return size * Math.max(1, Math.max(this.width, this.height) / 1800);
  }

  setTool(t: Tool) {
    this.commitCrop(false);
    this.tool = t;
    this.selected = -1;
    this.canvas.className = t === "select" ? "move" : t === "pipette" ? "pick" : t === "text" ? "text" : "";
    this.render();
    this.onToolChange(t);
  }

  setColor(c: string) {
    this.color = c;
    if (this.selected >= 0) {
      const s = this.shapes[this.selected];
      if ("color" in s) {
        this.snapshot();
        s.color = c;
        this.render();
      }
    }
  }

  setSize(n: number) {
    this.size = n;
  }

  // ---------------- Zoom
  zoomFit() {
    if (!this.loaded) return;
    const sw = this.stage.clientWidth - 48;
    const sh = this.stage.clientHeight - 48;
    this.autoFit = true;
    this.applyZoom(Math.min(1, sw / this.width, sh / this.height));
  }
  private zoomFitIfAuto() {
    if (this.autoFit) this.zoomFit();
  }
  setZoom(z: number) {
    this.autoFit = false;
    this.applyZoom(Math.min(8, Math.max(0.05, z)));
  }
  private applyZoom(z: number) {
    this.zoom = z;
    this.canvas.style.width = `${this.width * z}px`;
    this.canvas.style.height = `${this.height * z}px`;
    this.positionCropBox();
    this.onChange();
  }

  // ---------------- Verlauf
  private snapshot() {
    this.undoStack.push({ base: this.base, shapes: structuredClone(this.shapes) });
    if (this.undoStack.length > 80) this.undoStack.shift();
    this.redoStack = [];
  }
  undo() {
    const s = this.undoStack.pop();
    if (!s) return;
    this.redoStack.push({ base: this.base, shapes: structuredClone(this.shapes) });
    this.restore(s);
  }
  redo() {
    const s = this.redoStack.pop();
    if (!s) return;
    this.undoStack.push({ base: this.base, shapes: structuredClone(this.shapes) });
    this.restore(s);
  }
  private restore(s: Snapshot) {
    const sizeChanged = s.base.width !== this.base.width || s.base.height !== this.base.height;
    this.base = s.base;
    this.shapes = s.shapes;
    this.selected = -1;
    if (sizeChanged) {
      this.resizeCanvas();
      this.zoomFit();
    }
    this.render();
    this.onChange();
  }
  deleteSelected() {
    if (this.selected < 0) return;
    this.snapshot();
    this.shapes.splice(this.selected, 1);
    this.selected = -1;
    this.render();
    this.onChange();
  }

  // ---------------- Maus
  private pos(e: PointerEvent) {
    const r = this.canvas.getBoundingClientRect();
    return {
      x: ((e.clientX - r.left) / r.width) * this.width,
      y: ((e.clientY - r.top) / r.height) * this.height,
    };
  }

  private down(e: PointerEvent) {
    if (!this.loaded || e.button !== 0) return;
    const p = this.pos(e);
    const color = this.color;
    const size = this.px();
    switch (this.tool) {
      case "select": {
        this.selected = this.hit(p.x, p.y);
        if (this.selected >= 0) {
          this.snapshot();
          this.dragStart = { x: p.x, y: p.y, orig: structuredClone(this.shapes[this.selected]) };
        }
        this.render();
        return;
      }
      case "pipette": {
        const d = this.ctx.getImageData(Math.floor(p.x), Math.floor(p.y), 1, 1).data;
        const hex = "#" + [d[0], d[1], d[2]].map((v) => v.toString(16).padStart(2, "0")).join("").toUpperCase();
        this.onPick(hex);
        return;
      }
      case "text":
        this.startText(p.x, p.y);
        return;
      case "marker": {
        this.snapshot();
        const n = this.shapes.filter((s) => s.t === "marker").length + 1;
        this.shapes.push({ t: "marker", x: p.x, y: p.y, n, color, size: this.size });
        this.render();
        this.onChange();
        return;
      }
      case "pen":
      case "highlighter":
        this.draft = { t: this.tool, pts: [p.x, p.y], color, size };
        break;
      case "blur":
      case "pixel":
        this.draft = { t: this.tool, x1: p.x, y1: p.y, x2: p.x, y2: p.y, size: this.size };
        break;
      case "crop":
        this.crop = { x1: p.x, y1: p.y, x2: p.x, y2: p.y };
        this.cropBox.hidden = false;
        this.positionCropBox();
        this.cropDrag = "new";
        return;
      default:
        this.draft = { t: this.tool as "arrow", x1: p.x, y1: p.y, x2: p.x, y2: p.y, color, size };
    }
    this.canvas.setPointerCapture(e.pointerId);
  }

  private cropDrag: "" | "new" | "move" | "nw" | "ne" | "sw" | "se" = "";
  private cropFrom = { x: 0, y: 0, box: { x1: 0, y1: 0, x2: 0, y2: 0 } };

  private move(e: PointerEvent) {
    if (!this.loaded) return;
    if (this.cropDrag) {
      this.dragCrop(e);
      return;
    }
    const p = this.pos(e);
    if (this.dragStart && this.selected >= 0) {
      this.shapes[this.selected] = this.translate(this.dragStart.orig, p.x - this.dragStart.x, p.y - this.dragStart.y);
      this.schedule();
      return;
    }
    const d = this.draft;
    if (!d) return;
    if (d.t === "pen" || d.t === "highlighter") {
      d.pts.push(p.x, p.y);
    } else if ("x2" in d) {
      let { x, y } = p;
      if (this.shift) {
        const dx = x - d.x1;
        const dy = y - d.y1;
        if (d.t === "line" || d.t === "arrow") {
          const ang = Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) * (Math.PI / 4);
          const len = Math.hypot(dx, dy);
          x = d.x1 + Math.cos(ang) * len;
          y = d.y1 + Math.sin(ang) * len;
        } else {
          const m = Math.max(Math.abs(dx), Math.abs(dy));
          x = d.x1 + Math.sign(dx || 1) * m;
          y = d.y1 + Math.sign(dy || 1) * m;
        }
      }
      d.x2 = x;
      d.y2 = y;
    }
    this.schedule();
  }

  private up(_e: PointerEvent) {
    if (this.cropDrag) {
      this.cropDrag = "";
      if (this.crop) {
        const n = norm(this.crop);
        if (n.w < 4 || n.h < 4) this.commitCrop(false);
      }
      return;
    }
    if (this.dragStart) {
      this.dragStart = null;
      this.onChange();
      return;
    }
    const d = this.draft;
    if (!d) return;
    this.draft = null;
    const tiny =
      ("x2" in d && Math.hypot(d.x2 - d.x1, d.y2 - d.y1) < 3) || ((d.t === "pen" || d.t === "highlighter") && d.pts.length < 4);
    if (!tiny) {
      this.snapshot();
      this.shapes.push(d);
    }
    this.render();
    this.onChange();
  }

  private schedule() {
    if (this.rafPending) return;
    this.rafPending = true;
    requestAnimationFrame(() => {
      this.rafPending = false;
      this.render();
    });
  }

  // ---------------- Auswahl
  private bounds(s: Shape) {
    switch (s.t) {
      case "pen":
      case "highlighter": {
        let x1 = Infinity, y1 = Infinity, x2 = -Infinity, y2 = -Infinity;
        for (let i = 0; i < s.pts.length; i += 2) {
          x1 = Math.min(x1, s.pts[i]);
          x2 = Math.max(x2, s.pts[i]);
          y1 = Math.min(y1, s.pts[i + 1]);
          y2 = Math.max(y2, s.pts[i + 1]);
        }
        return { x: x1, y: y1, w: x2 - x1, h: y2 - y1 };
      }
      case "text": {
        const fs = this.fontPx(s.size);
        this.ctx.font = `600 ${fs}px ${getComputedStyle(document.body).fontFamily}`;
        const lines = s.text.split("\n");
        const w = Math.max(...lines.map((l) => this.ctx.measureText(l).width));
        return { x: s.x, y: s.y, w, h: lines.length * fs * 1.2 };
      }
      case "marker": {
        const r = this.markerR(s.size);
        return { x: s.x - r, y: s.y - r, w: r * 2, h: r * 2 };
      }
      default:
        return norm(s);
    }
  }
  private hit(x: number, y: number) {
    const tol = this.px(6);
    for (let i = this.shapes.length - 1; i >= 0; i--) {
      const b = this.bounds(this.shapes[i]);
      if (x >= b.x - tol && x <= b.x + b.w + tol && y >= b.y - tol && y <= b.y + b.h + tol) return i;
    }
    return -1;
  }
  private translate(s: Shape, dx: number, dy: number): Shape {
    const c = structuredClone(s);
    if ("x1" in c) {
      c.x1 += dx; c.x2 += dx; c.y1 += dy; c.y2 += dy;
    } else if ("pts" in c) {
      c.pts = c.pts.map((v, i) => v + (i % 2 ? dy : dx));
    } else {
      c.x += dx; c.y += dy;
    }
    return c;
  }

  // ---------------- Zeichnen
  private fontPx(size: number) {
    return Math.round(this.px(size) * 4 + 12 * Math.max(1, Math.max(this.width, this.height) / 1800));
  }
  private markerR(size: number) {
    return this.px(size) * 1.6 + 13 * Math.max(1, Math.max(this.width, this.height) / 1800);
  }

  render(forExport = false) {
    const c = this.ctx;
    c.save();
    c.globalCompositeOperation = "source-over";
    c.clearRect(0, 0, this.width, this.height);
    c.drawImage(this.base, 0, 0);
    for (const s of this.shapes) this.draw(s);
    if (this.draft) this.draw(this.draft);
    if (!forExport && this.selected >= 0 && this.shapes[this.selected]) {
      const b = this.bounds(this.shapes[this.selected]);
      const pad = this.px(4);
      c.setLineDash([this.px(5), this.px(4)]);
      c.strokeStyle = "#8E7CFF";
      c.lineWidth = Math.max(1, this.px(1.2));
      c.strokeRect(b.x - pad, b.y - pad, b.w + pad * 2, b.h + pad * 2);
    }
    c.restore();
  }

  private draw(s: Shape) {
    const c = this.ctx;
    c.save();
    c.lineCap = "round";
    c.lineJoin = "round";
    switch (s.t) {
      case "rect": {
        const n = norm(s);
        c.strokeStyle = s.color;
        c.lineWidth = s.size;
        c.beginPath();
        c.roundRect(n.x, n.y, n.w, n.h, Math.min(s.size * 1.2, n.w / 2, n.h / 2));
        c.stroke();
        break;
      }
      case "ellipse": {
        const n = norm(s);
        c.strokeStyle = s.color;
        c.lineWidth = s.size;
        c.beginPath();
        c.ellipse(n.x + n.w / 2, n.y + n.h / 2, n.w / 2, n.h / 2, 0, 0, Math.PI * 2);
        c.stroke();
        break;
      }
      case "line":
        c.strokeStyle = s.color;
        c.lineWidth = s.size;
        c.beginPath();
        c.moveTo(s.x1, s.y1);
        c.lineTo(s.x2, s.y2);
        c.stroke();
        break;
      case "arrow": {
        const ang = Math.atan2(s.y2 - s.y1, s.x2 - s.x1);
        const head = Math.max(12, s.size * 4);
        const bx = s.x2 - Math.cos(ang) * head * 0.8;
        const by = s.y2 - Math.sin(ang) * head * 0.8;
        c.strokeStyle = s.color;
        c.fillStyle = s.color;
        c.lineWidth = s.size;
        c.beginPath();
        c.moveTo(s.x1, s.y1);
        c.lineTo(bx, by);
        c.stroke();
        c.beginPath();
        c.moveTo(s.x2, s.y2);
        c.lineTo(s.x2 - Math.cos(ang - 0.45) * head, s.y2 - Math.sin(ang - 0.45) * head);
        c.lineTo(s.x2 - Math.cos(ang + 0.45) * head, s.y2 - Math.sin(ang + 0.45) * head);
        c.closePath();
        c.fill();
        break;
      }
      case "pen":
      case "highlighter": {
        if (s.t === "highlighter") {
          c.globalAlpha = 0.4;
          c.globalCompositeOperation = "multiply";
          c.lineWidth = s.size * 4;
          c.lineCap = "square";
        } else {
          c.lineWidth = s.size;
        }
        c.strokeStyle = s.color;
        c.beginPath();
        c.moveTo(s.pts[0], s.pts[1]);
        for (let i = 2; i < s.pts.length - 2; i += 2) {
          const mx = (s.pts[i] + s.pts[i + 2]) / 2;
          const my = (s.pts[i + 1] + s.pts[i + 3]) / 2;
          c.quadraticCurveTo(s.pts[i], s.pts[i + 1], mx, my);
        }
        c.lineTo(s.pts[s.pts.length - 2], s.pts[s.pts.length - 1]);
        c.stroke();
        break;
      }
      case "text": {
        const fs = this.fontPx(s.size);
        c.font = `600 ${fs}px ${getComputedStyle(document.body).fontFamily}`;
        c.textBaseline = "top";
        c.fillStyle = s.color;
        c.shadowColor = "rgba(0,0,0,0.35)";
        c.shadowBlur = fs * 0.12;
        s.text.split("\n").forEach((line, i) => c.fillText(line, s.x, s.y + i * fs * 1.2));
        break;
      }
      case "marker": {
        const r = this.markerR(s.size);
        c.fillStyle = s.color;
        c.shadowColor = "rgba(0,0,0,0.35)";
        c.shadowBlur = r * 0.4;
        c.beginPath();
        c.arc(s.x, s.y, r, 0, Math.PI * 2);
        c.fill();
        c.shadowBlur = 0;
        c.lineWidth = Math.max(2, r * 0.12);
        c.strokeStyle = "#FFFFFF";
        c.stroke();
        c.fillStyle = isDark(s.color) ? "#FFFFFF" : "#130F28";
        c.font = `700 ${Math.round(r * 1.15)}px ${getComputedStyle(document.body).fontFamily}`;
        c.textAlign = "center";
        c.textBaseline = "middle";
        c.fillText(String(s.n), s.x, s.y + r * 0.04);
        break;
      }
      case "blur":
      case "pixel": {
        const n = norm(s);
        if (n.w < 2 || n.h < 2) break;
        const x = Math.max(0, Math.floor(n.x));
        const y = Math.max(0, Math.floor(n.y));
        const w = Math.min(this.width - x, Math.ceil(n.w));
        const h = Math.min(this.height - y, Math.ceil(n.h));
        if (w < 1 || h < 1) break;
        if (s.t === "pixel") {
          const block = Math.max(5, Math.round(this.px(s.size) * 2.2));
          const sw = Math.max(1, Math.ceil(w / block));
          const sh = Math.max(1, Math.ceil(h / block));
          this.tmp.width = sw;
          this.tmp.height = sh;
          const t = this.tmp.getContext("2d")!;
          t.imageSmoothingEnabled = true;
          t.drawImage(this.canvas, x, y, w, h, 0, 0, sw, sh);
          c.imageSmoothingEnabled = false;
          c.drawImage(this.tmp, 0, 0, sw, sh, x, y, w, h);
        } else {
          const rad = Math.max(4, this.px(s.size) * 2);
          const pad = Math.ceil(rad * 2);
          const px0 = Math.max(0, x - pad);
          const py0 = Math.max(0, y - pad);
          const pw = Math.min(this.width - px0, w + pad * 2);
          const ph = Math.min(this.height - py0, h + pad * 2);
          this.tmp.width = pw;
          this.tmp.height = ph;
          this.tmp.getContext("2d")!.drawImage(this.canvas, px0, py0, pw, ph, 0, 0, pw, ph);
          c.beginPath();
          c.rect(x, y, w, h);
          c.clip();
          c.filter = `blur(${rad}px)`;
          c.drawImage(this.tmp, px0, py0);
          c.filter = "none";
        }
        break;
      }
    }
    c.restore();
  }

  // ---------------- Text
  private textEl: HTMLTextAreaElement | null = null;
  private startText(x: number, y: number) {
    this.finishText();
    const fs = this.fontPx(this.size);
    const ta = document.createElement("textarea");
    ta.className = "text-edit";
    ta.style.left = `${x * this.zoom}px`;
    ta.style.top = `${y * this.zoom}px`;
    ta.style.fontSize = `${fs * this.zoom}px`;
    ta.style.color = this.color;
    ta.rows = 1;
    ta.placeholder = "Text";
    const grow = () => {
      ta.style.width = "0";
      ta.style.height = "0";
      ta.style.width = `${Math.max(60, ta.scrollWidth + 8)}px`;
      ta.style.height = `${ta.scrollHeight}px`;
    };
    ta.addEventListener("input", grow);
    ta.addEventListener("keydown", (e) => {
      e.stopPropagation();
      if (e.key === "Escape") {
        ta.value = "";
        this.finishText();
      } else if (e.key === "Enter" && !e.shiftKey) {
        e.preventDefault();
        this.finishText();
      }
    });
    ta.addEventListener("blur", () => this.finishText());
    this.wrap.appendChild(ta);
    this.textEl = ta;
    (ta as any)._pos = { x, y, color: this.color, size: this.size };
    setTimeout(() => {
      ta.focus();
      grow();
    }, 0);
  }
  finishText() {
    const ta = this.textEl;
    if (!ta) return;
    this.textEl = null;
    const { x, y, color, size } = (ta as any)._pos;
    const text = ta.value.replace(/\s+$/, "");
    ta.remove();
    if (text) {
      this.snapshot();
      this.shapes.push({ t: "text", x, y, text, color, size });
      this.render();
      this.onChange();
    }
  }

  // ---------------- Zuschneiden
  private setupCropBox() {
    this.cropBox.addEventListener("pointerdown", (e) => {
      const t = e.target as HTMLElement;
      if (t.closest(".crop-actions")) return;
      e.stopPropagation();
      if (!this.crop) return;
      const dir = t.classList.contains("h") ? (t.classList[1] as "nw") : "move";
      this.cropDrag = dir;
      const p = this.pos(e);
      this.cropFrom = { x: p.x, y: p.y, box: { ...this.crop } };
    });
  }
  private dragCrop(e: PointerEvent) {
    if (!this.crop) return;
    const p = this.pos(e);
    const clampX = (v: number) => Math.min(this.width, Math.max(0, v));
    const clampY = (v: number) => Math.min(this.height, Math.max(0, v));
    const f = this.cropFrom;
    const b = this.crop;
    if (this.cropDrag === "new") {
      b.x2 = clampX(p.x);
      b.y2 = clampY(p.y);
    } else if (this.cropDrag === "move") {
      const n = norm(f.box);
      const dx = Math.min(this.width - n.x - n.w, Math.max(-n.x, p.x - f.x));
      const dy = Math.min(this.height - n.y - n.h, Math.max(-n.y, p.y - f.y));
      b.x1 = n.x + dx; b.y1 = n.y + dy; b.x2 = n.x + n.w + dx; b.y2 = n.y + n.h + dy;
    } else {
      const n = norm(f.box);
      let { x: x1, y: y1 } = n;
      let x2 = n.x + n.w, y2 = n.y + n.h;
      if (this.cropDrag.includes("w")) x1 = clampX(p.x);
      if (this.cropDrag.includes("e")) x2 = clampX(p.x);
      if (this.cropDrag.includes("n")) y1 = clampY(p.y);
      if (this.cropDrag.includes("s")) y2 = clampY(p.y);
      Object.assign(b, { x1, y1, x2, y2 });
    }
    this.positionCropBox();
  }
  private positionCropBox() {
    if (!this.crop) return;
    const n = norm(this.crop);
    Object.assign(this.cropBox.style, {
      left: `${n.x * this.zoom}px`,
      top: `${n.y * this.zoom}px`,
      width: `${n.w * this.zoom}px`,
      height: `${n.h * this.zoom}px`,
    });
  }
  /** apply=true schneidet zu, false bricht ab. */
  commitCrop(apply: boolean) {
    const box = this.crop;
    this.crop = null;
    this.cropDrag = "";
    this.cropBox.hidden = true;
    if (!apply || !box) return;
    const n = norm(box);
    const x = Math.round(n.x), y = Math.round(n.y);
    const w = Math.round(n.w), h = Math.round(n.h);
    if (w < 2 || h < 2) return;
    this.snapshot();
    this.selected = -1;
    this.render(true);
    const nb = document.createElement("canvas");
    nb.width = w;
    nb.height = h;
    nb.getContext("2d")!.drawImage(this.canvas, x, y, w, h, 0, 0, w, h);
    this.base = nb;
    this.shapes = [];
    this.resizeCanvas();
    this.zoomFit();
    this.render();
    this.onChange();
  }

  // ---------------- Export
  async exportBlob(type = "image/png", quality?: number): Promise<Blob> {
    this.finishText();
    this.render(true);
    let src = this.canvas;
    if (type === "image/jpeg") {
      src = document.createElement("canvas");
      src.width = this.width;
      src.height = this.height;
      const c = src.getContext("2d")!;
      c.fillStyle = "#FFFFFF";
      c.fillRect(0, 0, src.width, src.height);
      c.drawImage(this.canvas, 0, 0);
    }
    const blob = await new Promise<Blob>((res, rej) =>
      src.toBlob((b) => (b ? res(b) : rej(new Error("Export fehlgeschlagen"))), type, quality),
    );
    this.render();
    return blob;
  }

  toolbarHtml() {
    const groups: Tool[][] = [
      ["select"],
      ["arrow", "rect", "ellipse", "line", "pen", "highlighter", "text", "marker"],
      ["blur", "pixel"],
      ["crop", "pipette"],
    ];
    return groups
      .map((g) =>
        g
          .map((id) => {
            const t = TOOLS.find((x) => x.id === id)!;
            return `<button class="tool${id === this.tool ? " on" : ""}" data-tool="${id}" title="${t.name} (${t.key})">${icon(t.icon)}</button>`;
          })
          .join(""),
      )
      .join(`<span class="sep"></span>`);
  }
}

function isDark(hex: string) {
  const n = parseInt(hex.slice(1), 16);
  const r = (n >> 16) & 255, g = (n >> 8) & 255, b = n & 255;
  return r * 0.299 + g * 0.587 + b * 0.114 < 150;
}
