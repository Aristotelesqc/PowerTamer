import { invoke } from '@tauri-apps/api/core';
import { checkCatalogs } from './i18n.svelte';

declare global {
  interface Window {
    __ptSelfCheck?: { pendingViolations: Promise<void>[] };
  }
}

const OBSERVATION_MS = 5000;
let startedAt: number | undefined;
let samplesReceived = 0;
let policyBlocked: boolean | undefined;

export function trustedTypesPolicyBlocked(): boolean {
  if (policyBlocked !== undefined) return policyBlocked;
  const { trustedTypes } = window as Window & {
    trustedTypes?: { createPolicy: (name: string, rules: object) => unknown };
  };
  try {
    trustedTypes?.createPolicy('proto-probe', {});
    policyBlocked = false;
  } catch (error) {
    policyBlocked = error instanceof TypeError;
  }
  return policyBlocked;
}

function report(kind: string, data?: unknown): Promise<void> {
  return invoke('record_self_check', { observation: { kind, data } });
}

export async function checkPage(): Promise<void> {
  if (!window.__ptSelfCheck) return;
  let forbiddenSinkThrew = false;
  try {
    document.createElement('div').innerHTML = 'pt-self-check-sink';
  } catch (error) {
    forbiddenSinkThrew = error instanceof TypeError;
  }
  // Only enforcement events count. A failed import or fetch can also be a
  // network error, and neither probe needs a reachable host.
  const scriptProbeUrl = 'https://pt-self-check-script.invalid/';
  void import(/* @vite-ignore */ scriptProbeUrl).catch(() => {});
  void fetch('https://pt-self-check-connect.invalid/', {
    credentials: 'omit',
    referrerPolicy: 'no-referrer',
  }).catch(() => {});
  await report('page', {
    observerInstalled: true,
    forbiddenSinkThrew,
    policyCreationBlocked: trustedTypesPolicyBlocked(),
    globalTauriHidden: !('__TAURI__' in window),
    prototypeFrozen: Object.isFrozen(Object.prototype),
    textScaleMeta: document.querySelector('meta[name="text-scale"]')?.getAttribute('content') ?? null,
    rootFontSize: getComputedStyle(document.documentElement).fontSize,
    forcedColors: matchMedia('(forced-colors: active)').matches,
    fluent: checkCatalogs(),
  });
}

export async function checkMount(): Promise<void> {
  if (!window.__ptSelfCheck) return;
  const nodes = [
    '#app > main h1',
    '#app > main .diag-list',
    '#app > main .swatch-grid',
    '#app > main figure > figcaption',
    '#app > main figure button[aria-pressed]',
    '#app > main figure details table',
  ];
  const foundNodes: string[] = [];
  const missingNodes: string[] = [];
  for (const selector of nodes) {
    (document.querySelector(selector) ? foundNodes : missingNodes).push(selector);
  }
  const root = document.documentElement;
  await report('mount', {
    foundNodes,
    missingNodes,
    computedAccent: getComputedStyle(root).getPropertyValue('--win-accent').trim(),
    appliedAccent: root.style.getPropertyValue('--win-accent').trim(),
  });
}

export async function showCheckedWindow(): Promise<boolean> {
  if (!window.__ptSelfCheck) return false;
  await invoke('show_self_check_window');
  return true;
}

function reportTelemetry(): Promise<void> {
  if (startedAt === undefined) return Promise.resolve();
  const canvas = document.querySelector<HTMLCanvasElement>('.pt-chart-canvas canvas');
  return report('telemetry', {
    samplesReceived,
    canvasWidth: canvas?.width ?? 0,
    canvasHeight: canvas?.height ?? 0,
    observationMs: Math.round(performance.now() - startedAt),
  });
}

export function startTelemetryCheck(): void {
  const observer = window.__ptSelfCheck;
  if (!observer || startedAt !== undefined) return;
  startedAt = performance.now();
  void reportTelemetry().catch(console.error);
  window.setTimeout(() => {
    void (async () => {
      await reportTelemetry();
      await Promise.all(observer.pendingViolations);
      await report('complete');
    })().catch(console.error);
  }, OBSERVATION_MS);
}

export function recordTelemetrySample(): void {
  if (startedAt === undefined) return;
  samplesReceived += 1;
  void reportTelemetry().catch(console.error);
}
