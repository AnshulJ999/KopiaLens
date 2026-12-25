import path from "node:path";
import babel from "@rolldown/plugin-babel";
import tailwindcss from "@tailwindcss/vite";
import react, { reactCompilerPreset } from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import { backend } from "./vite/backend.ts";
import { textTypes } from "./scripts/text-types.mjs";

// The KopiaLens that answers the page's requests, and the repositories the page may change there.
const target = process.env.KOPIALENS_URL || "http://127.0.0.1:7123";
const writable = (process.env.KOPIALENS_UI_WRITES ?? "").split(",").map((s) => s.trim()).filter(Boolean);

// Routes that KopiaLens doesn't have yet, and what answers them meanwhile: "<address> <path> <path>".
const [newTarget = "", ...newPaths] = (process.env.KOPIALENS_NEW_ROUTES ?? "").split(" ").filter(Boolean);

const proxy = Object.fromEntries(
  ["/api", "/login", "/static", "/shell", "/devnotes"].map((p) => [p, { target, changeOrigin: true }]),
);

export default defineConfig({
  // Relative asset addresses, so one build works under any URL prefix (app/webui.py).
  base: "./",
  plugins: [
    textTypes(),
    react(),
    babel({ presets: [reactCompilerPreset()] }),
    tailwindcss(),
    backend({ target, writable, newRoutes: { target: newTarget, paths: newPaths } }),
  ],
  resolve: { alias: { "@": path.resolve(import.meta.dirname, "src") } },
  // The licences of what is in the build, for packaging/notices.py.
  build: { chunkSizeWarningLimit: 1200, license: { fileName: "licences.json" } },
  server: { host: "127.0.0.1", port: 7131, strictPort: true, proxy, fs: { allow: [".."] } },
  preview: { host: "127.0.0.1", port: 7130, strictPort: true, proxy },
});
