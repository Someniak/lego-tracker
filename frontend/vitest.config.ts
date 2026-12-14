import { defineConfig, mergeConfig } from "vitest/config";
import viteConfig from "./vite.config";

// Unit tests share the app's Vite setup (Svelte plugin, aliases) so a component
// import resolves exactly as it does in the build.
export default mergeConfig(
  viteConfig({ mode: "test", command: "serve" }),
  defineConfig({
    // Component tests mount a real component, so `svelte` must resolve to its
    // browser build rather than the server one (which has no `mount`).
    resolve: { conditions: ["browser"] },
    test: {
      environment: "jsdom",
      include: ["src/**/*.test.ts"],
    },
  }),
);
