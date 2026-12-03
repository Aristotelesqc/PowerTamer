import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

/**
 * Wraps every non-empty view `<style>` block in `@layer views { ... }` so
 * Svelte's scoped styles participate in the cascade layer order defined in
 * `src/styles/index.css` (`views > components`, `utilities > views`).
 */
const layerViewsPreprocessor = {
  name: 'powertamer-layer-views',
  style({ content }) {
    if (!content.trim()) return;
    return {
      code: `@layer views {\n${content}\n}`,
    };
  },
};

/** @type {import('@sveltejs/vite-plugin-svelte').SvelteConfig} */
export default {
  preprocess: [vitePreprocess(), layerViewsPreprocessor],
  compilerOptions: {
    runes: true,
    fragments: 'tree',
  },
};
