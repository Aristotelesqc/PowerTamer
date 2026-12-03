import './styles/index.css';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { mount, tick } from 'svelte';
import { setLocale, t } from './i18n.svelte';
import SettingsView from './views/SettingsView.svelte';

interface ShellState {
  language: string;
  mica: boolean;
}

async function start(): Promise<void> {
  const target = document.getElementById('app');
  if (!target) throw new Error('Missing #app mount target');

  const native = isTauri();
  let language = navigator.language;
  if (native) {
    try {
      const state = await invoke<ShellState>('get_shell_state');
      language = state.language;
      document.documentElement.dataset.backdrop = state.mica ? 'mica' : 'solid';
    } catch (error) {
      console.error('UI_SHELL_STATE_UNAVAILABLE', error);
    }
  }

  setLocale(language);
  document.title = t('ui-window-title');
  mount(SettingsView, { target });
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
