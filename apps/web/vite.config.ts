import { fileURLToPath, URL } from "node:url";
import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { tanstackRouter } from "@tanstack/router-plugin/vite";

const here = (path: string) => fileURLToPath(new URL(path, import.meta.url));

const port = (key: string) => {
  const value = Number(process.env[key]);
  if (!value) throw new Error(`${key} is not set — run through ctl dev`);
  return value;
};

// The build is served by the anyrig program itself, from the same origin as /api. In development this
// server stands in for it and sends /api to the running service, so browser code never needs a full URL.
// vitest also loads this file as "serve", and it needs no port.
export default defineConfig(({ command, mode }) => ({
  envDir: false,
  plugins: [tanstackRouter({ target: "react", autoCodeSplitting: true }), react(), tailwindcss()],
  resolve: { alias: { "@": here("./src"), "@assets": here("../../assets") } },
  // Or vitest reads every stylesheet as an empty one, and a test looks into tokens.css.
  test: { css: true },
  server: command === "serve" && mode !== "test" ? {
    host: "127.0.0.1",
    port: port("WEB_APP_PORT"),
    strictPort: true,
    fs: { allow: [here("."), here("../../assets")] },
    proxy: { "^/api(?:/|$)": { target: `http://127.0.0.1:${port("API_PORT")}`, changeOrigin: true, ws: true } },
  } : undefined,
}));
