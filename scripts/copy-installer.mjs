// Kopiert den fertigen Installer in den gut auffindbaren Ordner "Installer".
import { copyFileSync, mkdirSync, readdirSync, statSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const src = join(root, "target", "release", "bundle", "nsis");
const dest = join(root, "Installer");

const setups = readdirSync(src)
  .filter((f) => f.toLowerCase().endsWith("-setup.exe"))
  .map((f) => ({ f, t: statSync(join(src, f)).mtimeMs }))
  .sort((a, b) => b.t - a.t);
if (!setups.length) {
  console.error("Kein Installer gefunden – zuerst 'npm run bundle' ausführen.");
  process.exit(1);
}
mkdirSync(dest, { recursive: true });
const target = join(dest, "MoonSnip-Setup.exe");
copyFileSync(join(src, setups[0].f), target);
console.log(`Installer: ${target}`);
