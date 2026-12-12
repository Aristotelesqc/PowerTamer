import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';

// Same channel resolution as the Rust build (build_info/identity.rs): exploratory content is
// compiled out of `stable` (ADR 0022 §3), so a frontend bundle needs the channel the host uses.
function explorationAllowed(env: Record<string, string | undefined>): boolean {
  const channel = env.POWERTAMER_BUILD_CHANNEL ?? (env.POWERTAMER_RELEASE_TAG ? 'stable' : 'local');
  if (!['local', 'pr', 'dev', 'stable'].includes(channel)) {
    throw new Error(`Unknown POWERTAMER_BUILD_CHANNEL: ${channel}`);
  }
  return channel !== 'stable';
}

export default defineConfig({
  define: { __PT_EXPLORATION__: JSON.stringify(explorationAllowed(process.env)) },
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
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
  },
});
