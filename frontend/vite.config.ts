import { defineConfig, loadEnv } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// Same-origin in prod (the Rust binary serves `dist/`). In dev, Vite is the HTTP
// edge and proxies the API to the Rust server so cookies stay first-party —
// exactly the arrangement the backend is built for.
//
// The `test` key lives in vitest.config.ts, not here: `defineConfig` from "vite"
// has no `test` field, and putting it here makes `svelte-check` fail on the
// config before it ever reaches a component — which then reports a bogus
// "No Svelte configuration found" for every file.
export default defineConfig(({ mode }) => {
  const env = loadEnv(mode, ".", "VITE_");
  const target = env.VITE_PROXY_TARGET ?? "http://localhost:8080";

  return {
    plugins: [svelte()],
    server: {
      port: 8000,
      host: true,
      // The dev server is reachable on the LAN (phone/tablet) — accept whatever
      // Host the browser sends rather than Vite's DNS-rebinding allowlist.
      allowedHosts: true,
      proxy: {
        "/api": target,
      },
    },
    build: {
      outDir: "dist",
      emptyOutDir: true,
    },
  };
});
