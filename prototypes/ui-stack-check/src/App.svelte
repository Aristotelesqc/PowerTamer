<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { getLocale, setLocale, t, type Locale } from './lib/i18n.svelte';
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

  const BOOTSTRAP_TIMEOUT_MS = 5000;

  let bootstrap: BootstrapState | null = $state(null);
  let bootstrapError: string | null = $state(null);
  let retrying = $state(false);
  let rustStatus = $state('');
  let samples: TelemetrySample[] = $state([]);
  let paused = $state(false);

  let stopTelemetry: (() => void) | undefined;
  let stopAccent: (() => void) | undefined;
  let destroyed = false;
  let attemptId = 0;

  function withTimeout<T>(promise: Promise<T>, timeoutMs: number): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      const timer = window.setTimeout(() => {
        reject(new Error('BOOTSTRAP_TIMEOUT'));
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

  async function revealWindowSafely(): Promise<void> {
    try {
      await showMainWindow();
    } catch (err) {
      console.error('Failed to show main window:', err);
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

  async function runBootstrap(): Promise<void> {
    const myAttempt = ++attemptId;
    cleanupSubscriptions();
    bootstrapError = null;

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
      await revealWindowSafely();
      if (destroyed || myAttempt !== attemptId) return;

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
          const next = [...samples, sample].slice(-60);
          samples = next;
          void refreshRustStatus(getLocale(), next.length);
        });
        if (destroyed || myAttempt !== attemptId) {
          unsubTelemetry();
          return;
        }
        stopTelemetry = unsubTelemetry;
      } catch (subErr) {
        console.error('Failed to subscribe to live updates:', subErr);
      }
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

  onMount(() => {
    destroyed = false;
    void runBootstrap();

    return () => {
      destroyed = true;
      attemptId += 1;
      cleanupSubscriptions();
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
{:else if bootstrapError}
  <main class="bootstrap-shell u-stack">
    <article class="pt-card" role="alert">
      <div class="u-cluster">
        <span class="pt-badge" data-tone="error">{t('bootstrap-error-badge')}</span>
      </div>
      <h1 class="pt-card-title">{t('bootstrap-error-heading')}</h1>
      <p class="bootstrap-message">{bootstrapError}</p>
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

  .bootstrap-message {
    color: var(--text-secondary);
    font-size: var(--text-size-body);
    line-height: var(--leading-body);
  }
</style>
