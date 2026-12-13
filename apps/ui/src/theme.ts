import { isTauri } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { themeOf, type Theme } from './views/section-presentation';

const cacheKey = 'powertamer.theme';

// The saved choice comes from the core after the first paint. The last applied value is kept
// here so a forced theme does not flash the Windows theme first.
export function cachedTheme(): Theme {
  try {
    return themeOf(localStorage.getItem(cacheKey));
  } catch {
    return 'system';
  }
}

// Forces the page colour scheme and, in the app, the native window theme: title bar, Mica and the
// WebView colour scheme. 'system' returns control to Windows.
let generation = 0;
let native: Promise<void> = Promise.resolve();

export async function applyTheme(theme: Theme): Promise<void> {
  const current = ++generation;
  const root = document.documentElement;
  if (theme === 'system') delete root.dataset.theme;
  else root.dataset.theme = theme;
  try {
    localStorage.setItem(cacheKey, theme);
  } catch {
    // The cache is only an optimisation against a first-paint flash.
  }
  if (!isTauri()) return;
  // Native calls run in order and a superseded one is skipped, so the title bar and Mica
  // always end on the latest choice.
  native = native.then(async () => {
    if (current !== generation) return;
    try {
      await getCurrentWindow().setTheme(theme === 'system' ? null : theme);
    } catch (error) {
      console.error('UI_THEME_APPLY_FAILED', error);
    }
  });
  await native;
}
