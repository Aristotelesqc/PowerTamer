<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { getLocale, setLocale, type Locale } from './lib/i18n.svelte';
  import {
    applyAccentRamp,
    applyBackdrop,
    getBootstrapState,
    getRustStatus,
    listenAccentChanges,
    setTelemetryPaused,
    showMainWindow,
    subscribeTelemetry,
    type BootstrapState,
    type TelemetrySample,
  } from './lib/tauri';
  import MainView from './views/MainView.svelte';

  let bootstrap: BootstrapState | null = $state(null);
  let rustStatus = $state('');
  let samples: TelemetrySample[] = $state([]);
  let paused = $state(false);

  async function refreshRustStatus(locale: Locale, count: number): Promise<void> {
    rustStatus = await getRustStatus(locale, count);
  }

  async function handleTogglePause(): Promise<void> {
    paused = !paused;
    await setTelemetryPaused(paused);
  }

  async function handleLocaleChange(next: Locale): Promise<void> {
    await refreshRustStatus(next, samples.length);
  }

  onMount(() => {
    let stopTelemetry: (() => void) | undefined;
    let stopAccent: (() => void) | undefined;

    void (async () => {
      const initialLocale = getLocale();
      setLocale(initialLocale);

      const state = await getBootstrapState(initialLocale);
      applyAccentRamp(state.accent);
      applyBackdrop(state.backdrop);
      bootstrap = state;
      rustStatus = state.rustFormattedStatus;

      await tick();
      await showMainWindow();

      stopAccent = await listenAccentChanges((ramp) => {
        applyAccentRamp(ramp);
        if (bootstrap) {
          bootstrap = { ...bootstrap, accent: ramp };
        }
      });

      stopTelemetry = await subscribeTelemetry((sample) => {
        const next = [...samples, sample].slice(-60);
        samples = next;
        void refreshRustStatus(getLocale(), next.length);
      });
    })();

    return () => {
      stopTelemetry?.();
      stopAccent?.();
    };
  });
</script>

{#if bootstrap}
  <MainView
    {bootstrap}
    {rustStatus}
    {samples}
    {paused}
    onTogglePause={handleTogglePause}
    onLocaleChange={handleLocaleChange}
  />
{/if}
