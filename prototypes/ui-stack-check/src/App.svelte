<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { getLocale, setLocale, t, type Locale } from './lib/i18n.svelte';
  import {
    checkMount,
    checkPage,
    recordTelemetrySample,
    showCheckedWindow,
    startTelemetryCheck,
  } from './lib/self-check';
  import {
    applyAccentRamp,
    applyBackdrop,
    exitOnShowFailure,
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

  const BOOTSTRAP_TIMEOUT_MS = 5000;
  const SHOW_WINDOW_TIMEOUT_MS = 3000;

  let bootstrap: BootstrapState | null = $state(null);
  let bootstrapError: string | null = $state(null);
  let telemetryError: string | null = $state(null);
  let retrying = $state(false);
  let retryingTelemetry = $state(false);
  let rustStatus = $state('');
  let samples: TelemetrySample[] = $state([]);
  let paused = $state(false);

  let stopTelemetry: (() => void) | undefined;
  let stopAccent: (() => void) | undefined;
  let destroyed = false;
  let attemptId = 0;

  function withTimeout<T>(
    promise: Promise<T>,
    timeoutMs: number,
    timeoutCode = 'BOOTSTRAP_TIMEOUT',
  ): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      const timer = window.setTimeout(() => {
        reject(new Error(timeoutCode));
      }, timeoutMs);
      promise.then(
        (value) => {
          window.clearTimeout(timer);
          resolve(value);
        },
        (err: unknown) => {
          window.clearTimeout(timer);
          reject(err);
        },
      );
    });
  }

  function cleanupSubscriptions(): void {
    stopTelemetry?.();
    stopTelemetry = undefined;
    stopAccent?.();
    stopAccent = undefined;
  }

  async function revealWindowSafely(): Promise<boolean> {
    try {
      await withTimeout(
        (async () => {
          if (!(await showCheckedWindow())) await showMainWindow();
        })(),
        SHOW_WINDOW_TIMEOUT_MS,
        'SHOW_WINDOW_TIMEOUT',
      );
      return true;
    } catch (err) {
      console.error('Failed to show main window:', err);
      try {
        await exitOnShowFailure();
      } catch (exitErr) {
        console.error('Failed to exit after window reveal failure:', exitErr);
      }
      return false;
    }
  }

  async function refreshRustStatus(locale: Locale, count: number): Promise<void> {
    try {
      rustStatus = await getRustStatus(locale, count);
    } catch (err) {
      console.error('Failed to refresh Rust status:', err);
    }
  }

  async function handleTogglePause(): Promise<void> {
    const nextPaused = !paused;
    try {
      await setTelemetryPaused(nextPaused);
      paused = nextPaused;
    } catch (err) {
      console.error('Failed to toggle telemetry pause:', err);
    }
  }

  async function handleLocaleChange(next: Locale): Promise<void> {
    await refreshRustStatus(next, samples.length);
  }

  async function startLiveSubscriptions(myAttempt: number): Promise<void> {
    cleanupSubscriptions();
    telemetryError = null;

    try {
      const unlistenAccent = await listenAccentChanges((ramp) => {
        applyAccentRamp(ramp);
        if (bootstrap) {
          bootstrap = { ...bootstrap, accent: ramp };
        }
      });
      if (destroyed || myAttempt !== attemptId) {
        unlistenAccent();
        return;
      }
      stopAccent = unlistenAccent;

      const unsubTelemetry = await subscribeTelemetry((sample) => {
        recordTelemetrySample();
        telemetryError = null;
        const next = [...samples, sample].slice(-60);
        samples = next;
        void refreshRustStatus(getLocale(), next.length);
      });
      if (destroyed || myAttempt !== attemptId) {
        unsubTelemetry();
        return;
      }
      stopTelemetry = unsubTelemetry;
      telemetryError = null;
    } catch (subErr) {
      if (destroyed || myAttempt !== attemptId) return;
      console.error('Failed to subscribe to live updates:', subErr);
      const detail = subErr instanceof Error ? subErr.message : String(subErr);
      telemetryError = t('telemetry-error-subscribe', { detail });
    }
  }

  async function runBootstrap(): Promise<void> {
    const myAttempt = ++attemptId;
    cleanupSubscriptions();
    bootstrapError = null;
    telemetryError = null;

    const initialLocale = getLocale();
    setLocale(initialLocale);

    try {
      const state = await withTimeout(
        getBootstrapState(initialLocale),
        BOOTSTRAP_TIMEOUT_MS,
      );
      if (destroyed || myAttempt !== attemptId) return;

      applyAccentRamp(state.accent);
      applyBackdrop(state.backdrop);
      bootstrap = state;
      rustStatus = state.rustFormattedStatus;

      await tick();
      if (destroyed || myAttempt !== attemptId) return;
      await checkMount();
      const shown = await revealWindowSafely();
      if (!shown || destroyed || myAttempt !== attemptId) return;

      startTelemetryCheck();
      await startLiveSubscriptions(myAttempt);
    } catch (err) {
      if (destroyed || myAttempt !== attemptId) return;
      bootstrap = null;

      if (err instanceof Error && err.message === 'BOOTSTRAP_TIMEOUT') {
        bootstrapError = t('bootstrap-error-timeout', {
          seconds: Math.round(BOOTSTRAP_TIMEOUT_MS / 1000),
        });
      } else {
        const detail = err instanceof Error ? err.message : String(err);
        bootstrapError = t('bootstrap-error-failed', { detail });
      }

      await tick();
      if (destroyed || myAttempt !== attemptId) return;
      await revealWindowSafely();
    } finally {
      if (!destroyed && myAttempt === attemptId) {
        retrying = false;
      }
    }
  }

  function handleRetryBootstrap(): void {
    if (retrying) return;
    retrying = true;
    paused = false;
    void runBootstrap();
  }

  async function retryLiveSubscriptions(): Promise<void> {
    if (retryingTelemetry || !bootstrap) return;
    const myAttempt = ++attemptId;
    retryingTelemetry = true;
    try {
      await startLiveSubscriptions(myAttempt);
    } finally {
      if (!destroyed && myAttempt === attemptId) {
        retryingTelemetry = false;
      }
    }
  }

  function handleRetryTelemetry(): void {
    void retryLiveSubscriptions();
  }

  onMount(() => {
    destroyed = false;
    void checkPage().catch(console.error);
    void runBootstrap();

    return () => {
      destroyed = true;
      attemptId += 1;
      cleanupSubscriptions();
    };
  });
</script>

{#if bootstrap}
  {#if telemetryError}
    <aside class="telemetry-alert-shell" aria-label={t('telemetry-error-heading')}>
      <article class="pt-card telemetry-alert" role="alert">
        <div class="u-cluster">
          <span class="pt-badge" data-tone="error">{t('telemetry-error-badge')}</span>
        </div>
        <h2 class="pt-card-title">{t('telemetry-error-heading')}</h2>
        <p class="alert-message">{telemetryError}</p>
        <div class="u-cluster">
          <button
            type="button"
            class="pt-button"
            data-variant="accent"
            disabled={retryingTelemetry}
            onclick={handleRetryTelemetry}
          >
            {retryingTelemetry ? t('bootstrap-retrying') : t('bootstrap-retry')}
          </button>
        </div>
      </article>
    </aside>
  {/if}
  <MainView
    {bootstrap}
    {rustStatus}
    {samples}
    {paused}
    onTogglePause={handleTogglePause}
    onLocaleChange={handleLocaleChange}
  />
{:else if bootstrapError}
  <main class="bootstrap-shell u-stack">
    <article class="pt-card" role="alert">
      <div class="u-cluster">
        <span class="pt-badge" data-tone="error">{t('bootstrap-error-badge')}</span>
      </div>
      <h1 class="pt-card-title">{t('bootstrap-error-heading')}</h1>
      <p class="alert-message">{bootstrapError}</p>
      <div class="u-cluster">
        <button
          type="button"
          class="pt-button"
          data-variant="accent"
          disabled={retrying}
          onclick={handleRetryBootstrap}
        >
          {retrying ? t('bootstrap-retrying') : t('bootstrap-retry')}
        </button>
      </div>
    </article>
  </main>
{/if}

<style>
  .bootstrap-shell {
    inline-size: 100%;
    max-inline-size: 36rem;
    margin-inline: auto;
    gap: var(--space-4);
  }

  .telemetry-alert-shell {
    inline-size: 100%;
    max-inline-size: 62.5rem;
    margin-inline: auto;
    margin-block-end: var(--space-4);
  }

  .telemetry-alert {
    border-color: var(--status-error-fg);
    background-color: var(--status-error-bg);
  }

  .alert-message {
    color: var(--text-primary);
    font-size: var(--text-size-body);
    line-height: var(--leading-body);
  }
</style>
