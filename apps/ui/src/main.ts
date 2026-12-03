import './styles/index.css';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { mount, tick } from 'svelte';
import { setLocale, t } from './i18n.svelte';
import SettingsView from './views/SettingsView.svelte';

interface ShellState {
  language: string;
  mica: boolean;
  accent: AccentRamp | null;
}

interface AccentRamp {
  accent: string;
  light1: string;
  light2: string;
  light3: string;
  dark1: string;
  dark2: string;
  dark3: string;
}

function applyAccent(ramp: AccentRamp): void {
  const style = document.documentElement.style;
  style.setProperty('--win-accent', ramp.accent);
  style.setProperty('--win-accent-light-1', ramp.light1);
  style.setProperty('--win-accent-light-2', ramp.light2);
  style.setProperty('--win-accent-light-3', ramp.light3);
  style.setProperty('--win-accent-dark-1', ramp.dark1);
  style.setProperty('--win-accent-dark-2', ramp.dark2);
  style.setProperty('--win-accent-dark-3', ramp.dark3);
}

async function start(): Promise<void> {
  const target = document.getElementById('app');
  if (!target) throw new Error('Missing #app mount target');

  const native = isTauri();
  let language = navigator.language;
  if (native) {
    let accentRequest = 0;
    async function readShell(): Promise<ShellState> {
      const request = ++accentRequest;
      const state = await invoke<ShellState>('get_shell_state');
      if (request === accentRequest && state.accent) applyAccent(state.accent);
      return state;
    }

    try {
      // Subscribe before reading so a change during startup also refreshes the ramp.
      await getCurrentWebviewWindow().listen('accent-changed', () => {
        void readShell().catch((error: unknown) => console.error('UI_ACCENT_REFRESH_FAILED', error));
      });
    } catch (error) {
      console.error('UI_ACCENT_LISTEN_FAILED', error);
    }

    try {
      const state = await readShell();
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

  if (native) await getCurrentWindow().show();
}

void start().catch((error: unknown) => console.error('UI_STARTUP_FAILED', error));
