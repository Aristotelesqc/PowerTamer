import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';
import { explorationAllowed } from './channel';
import { exploratoryScenarios } from './src/scenario-catalogue';

const exploration = explorationAllowed(process.env);

export default defineConfig({
  define: {
    __PT_EXPLORATION__: JSON.stringify(exploration),
    // Project only the machine selector metadata into mock-capable app builds.
    __PT_EXPLORATORY_SCENARIOS__: JSON.stringify(exploration ? exploratoryScenarios : null),
  },
  plugins: [svelte()],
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
