import { resolve } from "node:path";
import { defineConfig } from "vite";

// Mehrere Seiten: Hauptfenster, Overlay, Pin, Aufnahmeleiste, Rahmen, Countdown.
export default defineConfig({
  clearScreen: false,
  build: {
    outDir: "dist",
    emptyOutDir: true,
    target: "es2022",
    rollupOptions: {
      input: {
        main: resolve(__dirname, "index.html"),
        overlay: resolve(__dirname, "overlay.html"),
        pin: resolve(__dirname, "pin.html"),
        recorder: resolve(__dirname, "recorder.html"),
        frame: resolve(__dirname, "frame.html"),
        countdown: resolve(__dirname, "countdown.html"),
        traymenu: resolve(__dirname, "traymenu.html"),
      },
    },
  },
});
