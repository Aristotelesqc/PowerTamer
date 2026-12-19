import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';
import { explorationAllowed } from './channel';
import { exploratoryScenarios } from './src/scenario-catalogue';
import { componentManifest, exploratoryStyles } from './components.manifest.ts';
import { devRevision } from './harness/dev-revision.ts';

const uiPath = (path: string) => fileURLToPath(new URL(path, import.meta.url));
const componentStyle = (name: string, version: string) =>
  uiPath(`./src/styles/components/${name}${version === 'v1' ? '' : `-${version}`}.css`);

const exploration = explorationAllowed(process.env);
const selectedAliases = Object.fromEntries(
  Object.entries(componentManifest).flatMap(([name, version]) => [
    [`pt-selected-${name}`, uiPath(`./src/components/${name}/${version}.svelte`)],
    [`pt-selected-${name}-style`, exploration || !exploratoryStyles.has(name)
      ? componentStyle(name, version) : uiPath('./src/styles/components/exploratory-disabled.css')],
  ]),
);

// The lab compares these two SettingsCard versions and imports the unselected stylesheet.
const labCardVersion = componentManifest['settings-card'] === 'v1' ? 'v2' : 'v1';

export default defineConfig({
  define: {
    __PT_EXPLORATION__: JSON.stringify(exploration),
    // Project only the machine selector metadata into mock-capable app builds.
    __PT_EXPLORATORY_SCENARIOS__: JSON.stringify(exploration ? exploratoryScenarios : null),
  },
  plugins: [svelte(), devRevision()],
  resolve: {
    alias: {
      ...selectedAliases,
      'pt-unselected-settings-card-style': componentStyle('settings-card', labCardVersion),
      'pt-exploratory-load-meter-style': fileURLToPath(new URL(
        exploration ? './src/styles/components/load-meter.css' : './src/styles/components/exploratory-disabled.css',
        import.meta.url,
      )),
    },
  },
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
    // The Monitors page's Identify command opens identify.html on each monitor.
    rolldownOptions: { input: { main: uiPath('./index.html'), identify: uiPath('./identify.html') } },
  },
});
