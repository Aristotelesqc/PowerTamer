import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

const layerViewsPreprocessor = {
  name: 'powertamer-layer-views',
  style({ content, filename }) {
    if (!content.trim()) return;

    const path = filename?.replaceAll('\\', '/') ?? '';
    if (!/(?:^|\/)src\/views\//.test(path)) {
      throw new Error('Svelte style blocks belong in src/views/');
    }

    return { code: `@layer views {\n${content}\n}` };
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
