import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';
import { explorationAllowed } from './channel';
import { componentManifest } from './components.manifest.ts';

const cardVersions = {
  v1: ['./src/components/settings-card/v1.svelte', './src/styles/components/settings-card.css'],
  v2: ['./src/components/settings-card/v2.svelte', './src/styles/components/settings-card-v2.css'],
} as const;
const cardVersion = componentManifest['settings-card'];
const [cardComponent, cardStyle] = cardVersions[cardVersion];
const [, labCardStyle] = cardVersions[cardVersion === 'v1' ? 'v2' : 'v1'];

const exploration = explorationAllowed(process.env);

export default defineConfig({
  define: { __PT_EXPLORATION__: JSON.stringify(exploration) },
  plugins: [svelte()],
  resolve: { alias: {
    'pt-selected-settings-card': fileURLToPath(new URL(cardComponent, import.meta.url)),
    'pt-selected-settings-card-style': fileURLToPath(new URL(cardStyle, import.meta.url)),
    'pt-unselected-settings-card-style': fileURLToPath(new URL(labCardStyle, import.meta.url)),
  } },
  clearScreen: false,
  // Dev only: lets the inspector map a rule in the injected stylesheet back to its source file and line.
  css: { devSourcemap: true },
  server: {
    port: 1420,
    strictPort: true,
    // Vite's error overlay writes HTML, which the window's Trusted Types policy blocks.
    hmr: { overlay: false },
    fs: {
      allow: [
        fileURLToPath(new URL('.', import.meta.url)),
        fileURLToPath(new URL('../../locales/', import.meta.url)),
        fileURLToPath(new URL('../../assets/icons/generated/app/', import.meta.url)),
      ],
    },
  },
  build: {
    target: 'chrome135',
    cssTarget: 'chrome135',
    cssCodeSplit: false,
    minify: !process.env.TAURI_ENV_DEBUG,
    // Source maps can retain mock identifiers from branches erased in the bundle.
    // For local debugging, set POWERTAMER_BUILD_CHANNEL=local and TAURI_ENV_DEBUG=true.
    sourcemap: exploration && !!process.env.TAURI_ENV_DEBUG,
  },
});
