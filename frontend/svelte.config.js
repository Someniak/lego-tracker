import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";

// `svelte-check` reads its preprocessor configuration from here; without this
// file it fails to bind the compiler to the project and reports a misleading
// "No Svelte configuration found in vite config" for every component.
export default {
  preprocess: vitePreprocess(),
};
