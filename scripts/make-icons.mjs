// Erzeugt das Mond-Icon (App-, Tray- und Fenster-Icons) ohne fremde Bilder.
// Aufruf: node scripts/make-icons.mjs
import { writeFileSync, mkdirSync } from "node:fs";
import { deflateSync, crc32 } from "node:zlib";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const iconDir = join(root, "src-tauri", "icons");
mkdirSync(iconDir, { recursive: true });

const hex = (h) => [parseInt(h.slice(1, 3), 16), parseInt(h.slice(3, 5), 16), parseInt(h.slice(5, 7), 16)];
const BG = hex("#130F28");
const SURFACE = hex("#1A1535");
const ACCENT = hex("#8E7CFF");
const LIGHT = hex("#B8ABFF");
const TEXT = hex("#EEEAFF");

const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);

function inRoundRect(x, y, r) {
  const cx = Math.min(Math.max(x, r), 1 - r);
  const cy = Math.min(Math.max(y, r), 1 - r);
  return (x - cx) ** 2 + (y - cy) ** 2 <= r * r;
}

// Liefert [r,g,b,a] (0..255, a 0..1) für einen Punkt (0..1).
function samplePixel(x, y, withBackground) {
  let col = [0, 0, 0];
  let a = 0;
  if (withBackground && inRoundRect(x, y, 0.22)) {
    col = mix(SURFACE, BG, Math.min(1, (x + y) / 1.6));
    a = 1;
    // kleiner Stern
    const sx = 0.28, sy = 0.27;
    const d = Math.abs(x - sx) + Math.abs(y - sy);
    if (d < 0.05) col = mix(col, TEXT, 1 - d / 0.05);
  }
  const cxA = 0.5, cyA = 0.52, rA = withBackground ? 0.33 : 0.44;
  const cxB = cxA + rA * 0.45, cyB = cyA - rA * 0.32, rB = rA * 0.82;
  const inA = (x - cxA) ** 2 + (y - cyA) ** 2 <= rA * rA;
  const inB = (x - cxB) ** 2 + (y - cyB) ** 2 <= rB * rB;
  if (inA && !inB) {
    const t = Math.min(1, Math.max(0, ((x - (cxA - rA)) + (y - (cyA - rA))) / (rA * 3)));
    const moon = mix(LIGHT, ACCENT, t);
    col = moon;
    a = 1;
  }
  return [...col, a];
}

function render(size, withBackground) {
  const ss = 4;
  const buf = Buffer.alloc(size * size * 4);
  for (let py = 0; py < size; py++) {
    for (let px = 0; px < size; px++) {
      let r = 0, g = 0, b = 0, a = 0;
      for (let sy = 0; sy < ss; sy++) {
        for (let sx = 0; sx < ss; sx++) {
          const [cr, cg, cb, ca] = samplePixel((px + (sx + 0.5) / ss) / size, (py + (sy + 0.5) / ss) / size, withBackground);
          r += cr * ca; g += cg * ca; b += cb * ca; a += ca;
        }
      }
      const i = (py * size + px) * 4;
      const n = ss * ss;
      buf[i] = a ? Math.round(r / a) : 0;
      buf[i + 1] = a ? Math.round(g / a) : 0;
      buf[i + 2] = a ? Math.round(b / a) : 0;
      buf[i + 3] = Math.round((a / n) * 255);
    }
  }
  return buf;
}

function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const td = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(td) >>> 0);
  return Buffer.concat([len, td, crc]);
}

function png(size, rgba) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8; ihdr[9] = 6; ihdr[10] = 0; ihdr[11] = 0; ihdr[12] = 0;
  const raw = Buffer.alloc((size * 4 + 1) * size);
  for (let y = 0; y < size; y++) {
    raw[y * (size * 4 + 1)] = 0;
    rgba.copy(raw, y * (size * 4 + 1) + 1, y * size * 4, (y + 1) * size * 4);
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(raw, { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

function ico(images) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(images.length, 4);
  const entries = [];
  let offset = 6 + images.length * 16;
  for (const { size, data } of images) {
    const e = Buffer.alloc(16);
    e[0] = size >= 256 ? 0 : size;
    e[1] = size >= 256 ? 0 : size;
    e[2] = 0; e[3] = 0;
    e.writeUInt16LE(1, 4);
    e.writeUInt16LE(32, 6);
    e.writeUInt32LE(data.length, 8);
    e.writeUInt32LE(offset, 12);
    offset += data.length;
    entries.push(e);
  }
  return Buffer.concat([header, ...entries, ...images.map((i) => i.data)]);
}

const appPng = (s) => png(s, render(s, true));
writeFileSync(join(iconDir, "32x32.png"), appPng(32));
writeFileSync(join(iconDir, "128x128.png"), appPng(128));
writeFileSync(join(iconDir, "128x128@2x.png"), appPng(256));
writeFileSync(join(iconDir, "icon.png"), appPng(512));
writeFileSync(join(iconDir, "tray.png"), png(64, render(64, false)));
writeFileSync(
  join(iconDir, "icon.ico"),
  ico([16, 24, 32, 48, 64, 256].map((s) => ({ size: s, data: appPng(s) }))),
);
console.log("Mond-Icons geschrieben nach", iconDir);
