// Tauri doesn't have a Node.js server to do proper SSR
// so we use adapter-static with a fallback to index.html to put the site in SPA mode
// See: https://svelte.dev/docs/kit/single-page-apps
// See: https://v2.tauri.app/start/frontend/sveltekit/ for more info
import adapter from "@sveltejs/adapter-static";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";

/** @type {import('@sveltejs/kit').Config} */
const config = {
  preprocess: vitePreprocess(),
  compilerOptions: {
    // SvelteKit 2 writes its own root.svelte with `{@const}`, which Svelte
    // flags in runes mode. Only that file is quiet; ours still warn.
    warningFilter: (warning) =>
      !(warning.code === "const_tag_deprecated" && warning.filename?.includes(".svelte-kit/generated/")),
  },
  kit: {
    adapter: adapter({
      fallback: "index.html",
    }),
  },
};

export default config;
