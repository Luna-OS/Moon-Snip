// Angeheftetes Bild: schwebt immer im Vordergrund.
// Ziehen = verschieben, Mausrad = Größe, Doppelklick/Esc = schließen.
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { api, moonUrl, toast } from "./api";
import { fillIcons } from "./icons";

const id = new URLSearchParams(location.search).get("id") ?? "0";
const win = getCurrentWindow();
const img = document.getElementById("img") as HTMLImageElement;
const zoomEl = document.getElementById("zoom")!;
fillIcons();

let natW = 0, natH = 0, scale = 1, dpr = devicePixelRatio || 1;
img.src = moonUrl(`pin/${id}`);
img.decode().then(async () => {
  natW = img.naturalWidth;
  natH = img.naturalHeight;
  const size = await win.innerSize();
  scale = size.width / natW;
});

let zoomTimer = 0;
addEventListener(
  "wheel",
  async (e) => {
    if (!natW) return;
    e.preventDefault();
    scale = Math.min(4, Math.max(0.1, scale * (e.deltaY < 0 ? 1.1 : 1 / 1.1)));
    await win.setSize(new LogicalSize((natW * scale) / dpr, (natH * scale) / dpr));
    zoomEl.textContent = `${Math.round(scale * 100)}%`;
    zoomEl.classList.add("show");
    clearTimeout(zoomTimer);
    zoomTimer = window.setTimeout(() => zoomEl.classList.remove("show"), 900);
  },
  { passive: false },
);

addEventListener("dblclick", () => win.close());
addEventListener("keydown", (e) => {
  if (e.key === "Escape") win.close();
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "c") copy();
});

async function copy() {
  const bytes = new Uint8Array(await (await fetch(moonUrl(`pin/${id}`))).arrayBuffer());
  await api.copyImage(bytes);
  toast("Kopiert", { ms: 1200 });
}
let faded = false;
document.getElementById("pCopy")!.onclick = copy;
document.getElementById("pOpacity")!.onclick = () => {
  faded = !faded;
  img.style.opacity = faded ? "0.55" : "1";
};
document.getElementById("pClose")!.onclick = () => win.close();
document.querySelector(".pin-bar")!.addEventListener("mousedown", (e) => e.stopPropagation());
