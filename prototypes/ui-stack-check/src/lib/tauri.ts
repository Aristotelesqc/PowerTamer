import { Channel, invoke, isTauri } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';

export interface AccentRamp {
  accent: string;
  light1: string;
  light2: string;
  light3: string;
  dark1: string;
  dark2: string;
  dark3: string;
}

export interface WebViewStatus {
  current: string;
  minimum: string;
  supported: boolean;
  errorMessage: string | null;
}

export interface BootstrapState {
  accent: AccentRamp;
  backdrop: 'mica' | 'solid';
  webview: WebViewStatus;
  rustFormattedStatus: string;
}

export type TelemetryTier = 'active' | 'away' | 'drowsy';

export interface TelemetrySample {
  seq: number;
  timestampMs: number;
  cpuWatts: number;
  gpuWatts: number;
  tier: TelemetryTier;
}

const DEFAULT_ACCENT: AccentRamp = {
  accent: '#0078d4',
  light1: '#0091f8',
  light2: '#4cc2ff',
  light3: '#99ebff',
  dark1: '#0067c0',
  dark2: '#003e92',
  dark3: '#001a68',
};

export function applyAccentRamp(ramp: AccentRamp): void {
  const rootStyle = document.documentElement.style;
  rootStyle.setProperty('--win-accent', ramp.accent);
  rootStyle.setProperty('--win-accent-light-1', ramp.light1);
  rootStyle.setProperty('--win-accent-light-2', ramp.light2);
  rootStyle.setProperty('--win-accent-light-3', ramp.light3);
  rootStyle.setProperty('--win-accent-dark-1', ramp.dark1);
  rootStyle.setProperty('--win-accent-dark-2', ramp.dark2);
  rootStyle.setProperty('--win-accent-dark-3', ramp.dark3);
}

export function applyBackdrop(backdrop: 'mica' | 'solid'): void {
  document.documentElement.dataset.backdrop = backdrop;
}

export function runtimeIsTauri(): boolean {
  return isTauri();
}

export async function getBootstrapState(locale: string): Promise<BootstrapState> {
  if (!isTauri()) {
    return {
      accent: DEFAULT_ACCENT,
      backdrop: 'solid',
      webview: {
        current: 'browser-preview',
        minimum: '135.0.0.0',
        supported: true,
        errorMessage: null,
      },
      rustFormattedStatus: `Preview mode (${locale})`,
    };
  }
  return invoke<BootstrapState>('get_bootstrap_state', { locale });
}

export async function getRustStatus(locale: string, sampleCount: number): Promise<string> {
  if (!isTauri()) {
    return `Preview mode (${locale}): ${sampleCount}`;
  }
  return invoke<string>('get_rust_status', { locale, sampleCount });
}

let previewPaused = false;

export async function setTelemetryPaused(paused: boolean): Promise<void> {
  if (!isTauri()) {
    previewPaused = paused;
    return;
  }
  await invoke('set_telemetry_paused', { paused });
}

export async function subscribeTelemetry(
  onSample: (sample: TelemetrySample) => void,
): Promise<() => void> {
  if (!isTauri()) {
    let seq = 0;
    const timer = window.setInterval(() => {
      if (previewPaused) return;
      seq += 1;
      const tiers: TelemetryTier[] = ['active', 'away', 'drowsy'];
      const tier = tiers[Math.floor(seq / 8) % tiers.length] ?? 'active';
      onSample({
        seq,
        timestampMs: Date.now(),
        cpuWatts: Number((18 + Math.sin(seq * 0.4) * 6).toFixed(1)),
        gpuWatts: Number((12 + Math.cos(seq * 0.3) * 4).toFixed(1)),
        tier,
      });
    }, 1000);
    return () => window.clearInterval(timer);
  }

  const channel = new Channel<TelemetrySample>();
  channel.onmessage = onSample;
  const subscriptionId = await invoke<number>('subscribe_telemetry', { onEvent: channel });
  return () => {
    channel.onmessage = () => {};
    void invoke('stop_telemetry', { subscriptionId }).catch((err) => {
      console.error('Failed to stop telemetry stream:', err);
    });
  };
}

export async function listenAccentChanges(
  onChange: (ramp: AccentRamp) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return () => {};
  }
  return listen<AccentRamp>('accent-changed', (event) => {
    onChange(event.payload);
  });
}

export async function showMainWindow(): Promise<void> {
  if (!isTauri()) return;
  await getCurrentWindow().show();
}

export async function exitOnShowFailure(): Promise<void> {
  if (!isTauri()) return;
  await invoke('exit_on_show_failure');
}
