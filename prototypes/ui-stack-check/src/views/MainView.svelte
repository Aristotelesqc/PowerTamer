<script lang="ts">
  import TelemetryChart from '../components/TelemetryChart.svelte';
  import { getLocale, setLocale, t, type Locale } from '../lib/i18n.svelte';
  import type { BootstrapState, TelemetrySample } from '../lib/tauri';

  interface Props {
    bootstrap: BootstrapState;
    rustStatus: string;
    samples: TelemetrySample[];
    paused: boolean;
    onTogglePause: () => void;
    onLocaleChange: (locale: Locale) => void;
  }

  let {
    bootstrap,
    rustStatus,
    samples,
    paused,
    onTogglePause,
    onLocaleChange,
  }: Props = $props();

  const locale = $derived(getLocale());

  const trustedTypesProbe = $derived.by(() => {
    const win = window as Window & {
      trustedTypes?: { createPolicy?: (name: string, rules: unknown) => unknown };
    };
    if (!win.trustedTypes) {
      return false;
    }
    try {
      win.trustedTypes.createPolicy?.('proto-probe', {});
      return false;
    } catch {
      return true;
    }
  });

  const globalTauriHidden = $derived(!('__TAURI__' in window));
  const prototypeFrozen = $derived(Object.isFrozen(Object.prototype));

  const accentSwatches = $derived([
    { id: 'accent', label: t('accent-swatch-base'), hex: bootstrap.accent.accent },
    { id: 'light1', label: t('accent-swatch-light1'), hex: bootstrap.accent.light1 },
    { id: 'light2', label: t('accent-swatch-light2'), hex: bootstrap.accent.light2 },
    { id: 'light3', label: t('accent-swatch-light3'), hex: bootstrap.accent.light3 },
    { id: 'dark1', label: t('accent-swatch-dark1'), hex: bootstrap.accent.dark1 },
    { id: 'dark2', label: t('accent-swatch-dark2'), hex: bootstrap.accent.dark2 },
    { id: 'dark3', label: t('accent-swatch-dark3'), hex: bootstrap.accent.dark3 },
  ]);

  function handleSelectLocale(next: Locale): void {
    setLocale(next);
    onLocaleChange(next);
  }
</script>

<main class="shell u-stack">
  <header class="shell-header">
    <div class="u-stack">
      <h1>{t('common-app-heading')}</h1>
      <p class="shell-subtitle">{t('common-app-subtitle')}</p>
    </div>

    <div class="u-cluster" role="group" aria-label={t('common-language-label')}>
      <button
        type="button"
        class="pt-button"
        aria-pressed={locale === 'en'}
        onclick={() => handleSelectLocale('en')}
      >
        {t('common-language-en')}
      </button>
      <button
        type="button"
        class="pt-button"
        aria-pressed={locale === 'fr'}
        onclick={() => handleSelectLocale('fr')}
      >
        {t('common-language-fr')}
      </button>
    </div>
  </header>

  <section class="pt-card">
    <div class="u-cluster">
      <span class="live-dot" aria-hidden="true"></span>
      <span class="pt-badge" data-tone="ok">{rustStatus}</span>
      <span class="pt-badge">
        {bootstrap.backdrop === 'mica' ? t('status-backdrop-mica') : t('status-backdrop-solid')}
      </span>
    </div>
  </section>

  <section class="view-grid">
    <article class="pt-card">
      <h2 class="pt-card-title">{t('diagnostics-heading')}</h2>
      <ul class="diag-list u-stack">
        <li>
          <span class="pt-badge" data-tone={bootstrap.webview.supported ? 'ok' : 'error'}>
            {bootstrap.webview.supported
              ? t('diagnostics-webview-ok', {
                  current: bootstrap.webview.current,
                  minimum: bootstrap.webview.minimum,
                })
              : (bootstrap.webview.errorMessage ??
                  t('diagnostics-webview-unsupported', {
                    current: bootstrap.webview.current,
                    minimum: bootstrap.webview.minimum,
                  }))}
          </span>
        </li>
        <li>
          <span class="pt-badge" data-tone={trustedTypesProbe ? 'ok' : 'warn'}>
            {trustedTypesProbe
              ? t('diagnostics-trusted-types-active')
              : t('diagnostics-trusted-types-inactive')}
          </span>
        </li>
        <li>
          <span class="pt-badge" data-tone={globalTauriHidden ? 'ok' : 'error'}>
            {globalTauriHidden
              ? t('diagnostics-global-tauri-hidden')
              : t('diagnostics-global-tauri-exposed')}
          </span>
        </li>
        <li>
          <span class="pt-badge" data-tone={prototypeFrozen ? 'ok' : 'error'}>
            {prototypeFrozen
              ? t('diagnostics-prototype-frozen')
              : t('diagnostics-prototype-mutable')}
          </span>
        </li>
      </ul>
    </article>

    <article class="pt-card">
      <h2 class="pt-card-title">{t('accent-heading')}</h2>
      <div class="swatch-grid">
        {#each accentSwatches as swatch (swatch.id)}
          <div class="swatch-item">
            <span class="swatch-chip" data-swatch={swatch.id} aria-hidden="true"></span>
            <span class="swatch-label">{swatch.label}</span>
            <code class="swatch-code u-tabular">{swatch.hex}</code>
          </div>
        {/each}
      </div>
    </article>
  </section>

  <section class="pt-card">
    <h2 class="pt-card-title">{t('telemetry-heading')}</h2>
    <TelemetryChart {samples} {paused} accent={bootstrap.accent} {onTogglePause} />
  </section>
</main>

<style>
  .shell {
    container: view-shell / inline-size;
    inline-size: 100%;
    max-inline-size: 62.5rem;
    margin-inline: auto;
    gap: var(--space-4);
  }

  .shell-header {
    display: flex;
    flex-wrap: wrap;
    align-items: safe center;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .shell-subtitle {
    color: var(--text-secondary);
    font-size: var(--text-size-body);
    line-height: var(--leading-body);
  }

  .view-grid {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-4);
  }

  @container view-shell (inline-size >= 44rem) {
    .view-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  .diag-list {
    list-style: none;
    gap: var(--space-2);
  }

  .swatch-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(6.5rem, 1fr));
    gap: var(--space-2);
  }

  .swatch-item {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding-block: var(--space-2);
    padding-inline: var(--space-2);
    border: var(--border-width) solid var(--stroke-divider);
    border-radius: var(--radius-control);
    background-color: var(--surface-card-secondary);
  }

  .swatch-chip {
    display: block;
    inline-size: 100%;
    block-size: 1.5rem;
    border-radius: var(--radius-control);
    border: var(--border-width) solid var(--stroke-control);

    &[data-swatch="accent"] {
      background-color: var(--win-accent);
    }

    &[data-swatch="light1"] {
      background-color: var(--win-accent-light-1);
    }

    &[data-swatch="light2"] {
      background-color: var(--win-accent-light-2);
    }

    &[data-swatch="light3"] {
      background-color: var(--win-accent-light-3);
    }

    &[data-swatch="dark1"] {
      background-color: var(--win-accent-dark-1);
    }

    &[data-swatch="dark2"] {
      background-color: var(--win-accent-dark-2);
    }

    &[data-swatch="dark3"] {
      background-color: var(--win-accent-dark-3);
    }
  }

  .swatch-label {
    font-size: var(--text-size-caption);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-caption);
  }

  .swatch-code {
    color: var(--text-secondary);
    font-family: var(--font-mono);
    font-size: var(--text-size-caption);
    line-height: var(--leading-caption);
  }

  .live-dot {
    inline-size: 0.625rem;
    block-size: 0.625rem;
    border-radius: var(--radius-pill);
    background-color: var(--accent-fill-default);
    opacity: var(--pt-pulse-alpha);

    @media (forced-colors: active) {
      background-color: Highlight;
    }
  }

  @keyframes pulse-opacity {
    0%,
    100% {
      opacity: 1;
    }

    50% {
      opacity: 0.35;
    }
  }

  @media (prefers-reduced-motion: no-preference) {
    .live-dot {
      animation: pulse-opacity var(--duration-pulse) var(--ease-standard) infinite;
    }
  }
</style>
