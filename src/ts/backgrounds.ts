// Selbst erzeugte Hintergrund-Motive (SVG). Keine fremden Bilder.
// Alle Motive sind statisch – sie kosten nach dem ersten Zeichnen keine Leistung.

export const BACKGROUNDS: { id: string; name: string }[] = [
  { id: "mondnacht", name: "Mondnacht" },
  { id: "mondsichel", name: "Mondsichel" },
  { id: "horizont", name: "Horizont" },
  { id: "sternenhimmel", name: "Sternenhimmel" },
  { id: "verlauf", name: "nur Verlauf" },
  { id: "eigen", name: "Eigenes Bild" },
];

function rng(seed: number) {
  let s = seed >>> 0;
  return () => {
    s = (s * 1664525 + 1013904223) >>> 0;
    return s / 4294967296;
  };
}

function stars(count: number, seed: number, maxY = 1000, big = 0.08): string {
  const r = rng(seed);
  let out = "";
  for (let i = 0; i < count; i++) {
    const x = (r() * 1600).toFixed(1);
    const y = (r() * maxY).toFixed(1);
    const isBig = r() < big;
    const rad = isBig ? 1.4 + r() * 1.2 : 0.4 + r() * 0.9;
    const o = (0.35 + r() * 0.65).toFixed(2);
    out += `<circle cx="${x}" cy="${y}" r="${rad.toFixed(2)}" fill="#EEEAFF" opacity="${o}"/>`;
    if (isBig && r() < 0.5) {
      out += `<path d="M${x} ${+y - 7}v14M${+x - 7} ${y}h14" stroke="#B8ABFF" stroke-width="0.6" opacity="${(+o * 0.6).toFixed(2)}"/>`;
    }
  }
  return out;
}

const SKY = `<linearGradient id="sky" x1="0" y1="0" x2="0" y2="1">
  <stop offset="0" stop-color="#0d0a20"/><stop offset="0.55" stop-color="#191339"/><stop offset="1" stop-color="#2a1f5c"/></linearGradient>`;

function wrap(defs: string, body: string): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 1000" preserveAspectRatio="xMidYMid slice"><defs>${defs}</defs>${body}</svg>`;
}

function mondnacht(): string {
  const defs = `${SKY}
  <radialGradient id="glow" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#B8ABFF" stop-opacity="0.55"/><stop offset="0.45" stop-color="#8E7CFF" stop-opacity="0.18"/><stop offset="1" stop-color="#8E7CFF" stop-opacity="0"/></radialGradient>
  <radialGradient id="moon" cx="0.38" cy="0.35" r="0.75"><stop offset="0" stop-color="#F4F1FF"/><stop offset="0.7" stop-color="#D2C9FF"/><stop offset="1" stop-color="#A99BFF"/></radialGradient>
  <filter id="soft"><feGaussianBlur stdDeviation="18"/></filter>`;
  const body = `<rect width="1600" height="1000" fill="url(#sky)"/>${stars(260, 7)}
  <circle cx="1180" cy="270" r="330" fill="url(#glow)"/>
  <circle cx="1180" cy="270" r="118" fill="url(#moon)"/>
  <circle cx="1140" cy="240" r="20" fill="#B8ABFF" opacity="0.28"/><circle cx="1215" cy="300" r="14" fill="#B8ABFF" opacity="0.25"/><circle cx="1190" cy="215" r="9" fill="#B8ABFF" opacity="0.3"/><circle cx="1150" cy="320" r="11" fill="#B8ABFF" opacity="0.2"/>
  <g filter="url(#soft)" opacity="0.5"><ellipse cx="380" cy="760" rx="520" ry="70" fill="#3a2d7a"/><ellipse cx="1200" cy="860" rx="600" ry="90" fill="#2a1f5c"/><ellipse cx="900" cy="420" rx="360" ry="34" fill="#4a3b96" opacity="0.6"/></g>
  <path d="M0 880 C 260 820 420 860 640 830 S 1060 780 1300 820 1600 800 1600 800 V1000 H0z" fill="#0f0c22"/>`;
  return wrap(defs, body);
}

function mondsichel(): string {
  const defs = `${SKY}
  <radialGradient id="glow" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#8E7CFF" stop-opacity="0.45"/><stop offset="1" stop-color="#8E7CFF" stop-opacity="0"/></radialGradient>
  <linearGradient id="cres" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#F1EDFF"/><stop offset="1" stop-color="#9F8FFF"/></linearGradient>
  <mask id="cut"><rect width="1600" height="1000" fill="white"/><circle cx="905" cy="390" r="190" fill="black"/></mask>`;
  const body = `<rect width="1600" height="1000" fill="url(#sky)"/>${stars(320, 21, 1000, 0.1)}
  <circle cx="820" cy="470" r="420" fill="url(#glow)"/>
  <circle cx="820" cy="470" r="220" fill="url(#cres)" mask="url(#cut)"/>
  <circle cx="1040" cy="300" r="3" fill="#EEEAFF"/><circle cx="1080" cy="360" r="2" fill="#EEEAFF" opacity="0.8"/>`;
  return wrap(defs, body);
}

function horizont(): string {
  const defs = `<linearGradient id="sky" x1="0" y1="0" x2="0" y2="1">
    <stop offset="0" stop-color="#0c0a1c"/><stop offset="0.45" stop-color="#1d1742"/><stop offset="0.72" stop-color="#4a3796"/><stop offset="0.82" stop-color="#8E7CFF"/></linearGradient>
  <radialGradient id="sun" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#EEEAFF"/><stop offset="0.6" stop-color="#B8ABFF"/><stop offset="1" stop-color="#B8ABFF" stop-opacity="0"/></radialGradient>
  <linearGradient id="water" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2a1f5c"/><stop offset="1" stop-color="#0c0a1c"/></linearGradient>`;
  const body = `<rect width="1600" height="1000" fill="url(#sky)"/>${stars(180, 33, 520)}
  <circle cx="800" cy="700" r="210" fill="url(#sun)" opacity="0.55"/>
  <circle cx="800" cy="705" r="95" fill="#E6E0FF"/>
  <path d="M0 690 L180 600 330 660 520 560 700 650 860 590 1040 660 1220 570 1400 640 1600 590 V760 H0z" fill="#241b52"/>
  <path d="M0 730 L220 660 420 720 640 650 820 715 1000 670 1200 730 1420 670 1600 720 V780 H0z" fill="#181238"/>
  <rect y="760" width="1600" height="240" fill="url(#water)"/>
  <g fill="#B8ABFF" opacity="0.5"><rect x="740" y="790" width="120" height="3" rx="1.5"/><rect x="700" y="830" width="200" height="3" rx="1.5" opacity="0.7"/><rect x="760" y="870" width="80" height="2" rx="1" opacity="0.6"/><rect x="680" y="910" width="240" height="2" rx="1" opacity="0.4"/></g>`;
  return wrap(defs, body);
}

function sternenhimmel(): string {
  const defs = `<linearGradient id="sky" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#0b0918"/><stop offset="0.5" stop-color="#151033"/><stop offset="1" stop-color="#0b0918"/></linearGradient>
  <linearGradient id="band" x1="0" y1="1" x2="1" y2="0"><stop offset="0" stop-color="#8E7CFF" stop-opacity="0"/><stop offset="0.5" stop-color="#8E7CFF" stop-opacity="0.32"/><stop offset="1" stop-color="#8E7CFF" stop-opacity="0"/></linearGradient>
  <filter id="soft"><feGaussianBlur stdDeviation="40"/></filter>`;
  const r = rng(99);
  let dust = "";
  for (let i = 0; i < 420; i++) {
    const t = r();
    const x = t * 1600;
    const y = 1000 - t * 1000 + (r() - 0.5) * 260;
    dust += `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${(0.3 + r() * 0.8).toFixed(2)}" fill="#EEEAFF" opacity="${(0.25 + r() * 0.6).toFixed(2)}"/>`;
  }
  const body = `<rect width="1600" height="1000" fill="url(#sky)"/>
  <path d="M-100 1050 L1700 -50" stroke="url(#band)" stroke-width="320" filter="url(#soft)"/>
  ${stars(380, 5, 1000, 0.07)}${dust}
  <circle cx="1350" cy="140" r="34" fill="#E6E0FF" opacity="0.9"/><circle cx="1362" cy="132" r="30" fill="#0f0c22"/>`;
  return wrap(defs, body);
}

const cache = new Map<string, string>();

/** CSS-Wert für das Hintergrundbild. */
export function backgroundCss(id: string, customUrl?: string): string {
  if (id === "verlauf") return "var(--moon-gradient)";
  if (id === "eigen") {
    return customUrl ? `url("${customUrl}") center/cover no-repeat, var(--moon-gradient)` : "var(--moon-gradient)";
  }
  if (!cache.has(id)) {
    const svg = id === "mondsichel" ? mondsichel() : id === "horizont" ? horizont() : id === "sternenhimmel" ? sternenhimmel() : mondnacht();
    cache.set(id, `url("data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}") center/cover no-repeat`);
  }
  return cache.get(id)!;
}
