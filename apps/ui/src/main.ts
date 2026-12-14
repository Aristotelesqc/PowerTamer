import './styles/index.css';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { mount, tick } from 'svelte';
import { createShellReader, type AccentRamp, type ShellState } from './accent-refresh';
import { setBuildInfo } from './build-info';
import { setLocale, t } from './i18n.svelte';
import { applyTheme, cachedTheme } from './theme';
import SettingsView from './views/SettingsView.svelte';

function applyAccent(ramp: AccentRamp): void {
  const style = document.documentElement.style;
  style.setProperty('--win-accent', ramp.accent);
  style.setProperty('--win-accent-light-1', ramp.light1);
  style.setProperty('--win-accent-light-2', ramp.light2);
  style.setProperty('--win-accent-light-3', ramp.light3);
  style.setProperty('--win-accent-dark-1', ramp.dark1);
  style.setProperty('--win-accent-dark-2', ramp.dark2);
}

async function start(): Promise<void> {
  const target = document.getElementById('app');
  if (!target) throw new Error('Missing #app mount target');

  const native = isTauri();
  let language = navigator.language;
  let mockLaunch = false;
  let exploration: import('./routes').ExplorationModule | undefined;
  if (native) {
    const readShell = createShellReader(() => invoke<ShellState>('get_shell_state'), applyAccent);

    try {
      // Subscribe before reading so a change during startup also refreshes the ramp.
      await listen(
        'accent-changed',
        () => {
          void readShell().catch((error: unknown) => console.error('UI_ACCENT_REFRESH_FAILED', error));
        },
        { target: { kind: 'WebviewWindow', label: 'main' } },
      );
    } catch (error) {
      console.error('UI_ACCENT_LISTEN_FAILED', error);
    }

    // Resolve the native launch identity before showing the settings window.
    const state = await readShell();
    language = state.language;
    setBuildInfo(state.build);
    mockLaunch = state.mock_launch === true;
    // The module exists only in mock-capable builds; the bundler removes this branch from stable.
    if (__PT_EXPLORATION__ && state.mock_profile === 'exploratory') {
      exploration = (await import('./exploration')).default;
    }
    document.documentElement.dataset.backdrop = state.mica ? 'mica' : 'solid';
  }

  await applyTheme(cachedTheme());
  setLocale(language);
  document.title = t(__PT_EXPLORATION__ && mockLaunch ? 'ui-window-title-simulated' : 'ui-window-title');
  if (import.meta.env.DEV && (
    import.meta.env.VITE_PRIMITIVE_PREVIEW === '1' ||
    new URLSearchParams(location.search).get('preview') === 'primitives'
  )) {
    const { default: PrimitivePreview } = await import('./views/PrimitivePreview.svelte');
    const locale = new URLSearchParams(location.search).get('lang') === 'en' ? 'en' : 'fr';
    mount(PrimitivePreview, { target, props: { locale } });
  } else {
    mount(SettingsView, { target, props: { systemLanguage: language, mockLaunch, exploration } });
  }
  await tick();

  if (native) await invoke('finish_startup', { mounted: true });
}

void start().catch(async (error: unknown) => {
  console.error('UI_STARTUP_FAILED', error);
  if (isTauri()) {
    try {
      await invoke('finish_startup', { mounted: false });
    } catch (reportError) {
      console.error('UI_STARTUP_REPORT_FAILED', reportError);
    }
  }
});
