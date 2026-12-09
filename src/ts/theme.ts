// Wendet Darstellungs-Einstellungen auf die Seite an.
import type { Settings } from "./api";
import { moonUrl } from "./api";
import { backgroundCss } from "./backgrounds";

export function applyTheme(s: Settings, bgEl?: HTMLElement | null) {
  const root = document.documentElement;
  const alpha = Math.min(100, Math.max(20, s.visibility)) / 100;
  root.style.setProperty("--panel-alpha", alpha.toFixed(2));
  root.classList.toggle("no-anim", !s.animations);
  root.classList.toggle("no-blur", !s.glassBlur);
  if (bgEl) {
    bgEl.style.background = backgroundCss(s.background, s.customBackground ? moonUrl("bg/" + Date.now()) : undefined);
  }
}

/** Füllt die farbige Spur eines Reglers. */
export function paintRange(r: HTMLInputElement) {
  const min = +r.min || 0;
  const max = +r.max || 100;
  r.style.setProperty("--fill", `${((+r.value - min) / (max - min)) * 100}%`);
}
