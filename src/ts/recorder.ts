// Aufnahmeleiste: Zeit, Pause, Stopp, Verwerfen.
import { invoke } from "@tauri-apps/api/core";
import { fillIcons, icon } from "./icons";

fillIcons();
const fmt = new URLSearchParams(location.search).get("f") ?? "MP4";
document.getElementById("fmt")!.textContent = fmt;
const timeEl = document.getElementById("time")!;
const bar = document.getElementById("bar")!;
const pauseBtn = document.getElementById("pause")!;

let elapsed = 0;
let last = performance.now();
let paused = false;
// Eine Aktualisierung pro Sekunde reicht – das spart Leistung.
setInterval(() => {
  const now = performance.now();
  if (!paused) elapsed += now - last;
  last = now;
  const s = Math.floor(elapsed / 1000);
  timeEl.textContent = `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
}, 500);

pauseBtn.onclick = async () => {
  paused = await invoke<boolean>("record_pause");
  bar.classList.toggle("paused", paused);
  pauseBtn.innerHTML = icon(paused ? "record" : "pause");
  pauseBtn.title = paused ? "Weiter" : "Pause";
};
document.getElementById("stop")!.onclick = () => invoke("record_stop");
document.getElementById("cancel")!.onclick = () => invoke("record_cancel");
