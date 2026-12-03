<script lang="ts">
  import uPlot from 'uplot';
  import { onMount, tick, untrack } from 'svelte';
  import { getLocale, t } from '../lib/i18n.svelte';
  import type { AccentRamp, TelemetrySample, TelemetryTier } from '../lib/tauri';

  interface Props {
    samples: TelemetrySample[];
    paused: boolean;
    accent: AccentRamp;
    onTogglePause: () => void;
  }

  let { samples, paused, accent, onTogglePause }: Props = $props();

  let hostEl: HTMLDivElement | undefined = $state();
  let themeVersion = $state(0);
  let chartReady = $state(0);
  let chart: uPlot | undefined;
  let currentWidth = 0;

  const latest = $derived(samples.at(-1));
  const recentRows = $derived(samples.slice(-10).reverse());

  function tierLabel(tier: TelemetryTier): string {
    return t(`telemetry-tier-${tier}`);
  }

  function formatTime(timestampMs: number): string {
    return new Intl.DateTimeFormat(getLocale(), {
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    }).format(new Date(timestampMs));
  }

  function readTokenColor(token: string, fallback: string): string {
    const raw = getComputedStyle(document.documentElement).getPropertyValue(token).trim();
    if (!hostEl) {
      return raw || fallback;
    }

    const probe = document.createElement('span');
    probe.hidden = true;
    probe.style.forcedColorAdjust = 'none';
    probe.style.color = `var(${token})`;
    hostEl.append(probe);
    try {
      const resolved = getComputedStyle(probe).color.trim();
      if (resolved && resolved !== `var(${token})`) {
        return resolved;
      }
    } finally {
      probe.remove();
    }
    return raw || fallback;
  }

  function buildData(list: TelemetrySample[]): uPlot.AlignedData {
    const xs: number[] = [];
    const cpu: number[] = [];
    const gpu: number[] = [];
    for (const item of list) {
      xs.push(item.timestampMs / 1000);
      cpu.push(item.cpuWatts);
      gpu.push(item.gpuWatts);
    }
    return [xs, cpu, gpu];
  }

  function createChart(): void {
    if (!hostEl) return;

    chart?.destroy();
    chart = undefined;

    const width = currentWidth > 0 ? currentWidth : Math.max(hostEl.clientWidth - 16, 320);
    currentWidth = width;

    const cpuStroke = readTokenColor('--chart-series-cpu', '#0067c0');
    const gpuStroke = readTokenColor('--chart-series-gpu', '#0f7b0f');
    const gridStroke = readTokenColor('--chart-grid', 'rgba(128,128,128,0.15)');
    const axisStroke = readTokenColor('--chart-axis', '#666666');

    const opts: uPlot.Options = {
      width,
      height: 180,
      scales: {
        x: { time: true },
        y: { range: [0, 80] },
      },
      axes: [
        { stroke: axisStroke, grid: { stroke: gridStroke } },
        { stroke: axisStroke, grid: { stroke: gridStroke } },
      ],
      series: [
        {},
        {
          label: t('telemetry-series-cpu'),
          stroke: cpuStroke,
          width: 2,
        },
        {
          label: t('telemetry-series-gpu'),
          stroke: gpuStroke,
          width: 2,
          dash: [6, 3],
        },
      ],
    };

    chart = new uPlot(opts, buildData(untrack(() => samples)), hostEl);
    chartReady += 1;
  }

  onMount(() => {
    if (!hostEl) return;

    const observer = new ResizeObserver((entries) => {
      const entry = entries[0];
      if (!entry) return;
      const nextWidth = Math.max(Math.floor(entry.contentRect.width) - 16, 280);
      currentWidth = nextWidth;
      chart?.setSize({ width: nextWidth, height: 180 });
    });
    observer.observe(hostEl);

    const darkQuery = window.matchMedia('(prefers-color-scheme: dark)');
    const forcedQuery = window.matchMedia('(forced-colors: active)');
    const handleMediaChange = () => {
      themeVersion += 1;
    };
    darkQuery.addEventListener('change', handleMediaChange);
    forcedQuery.addEventListener('change', handleMediaChange);

    return () => {
      observer.disconnect();
      darkQuery.removeEventListener('change', handleMediaChange);
      forcedQuery.removeEventListener('change', handleMediaChange);
      chart?.destroy();
      chart = undefined;
    };
  });

  $effect(() => {
    if (!hostEl) return;
    void accent.accent;
    void accent.light2;
    void accent.dark1;
    void getLocale();
    void themeVersion;

    let cancelled = false;
    void tick().then(() => {
      if (cancelled || !hostEl) return;
      createChart();
    });

    return () => {
      cancelled = true;
      chart?.destroy();
      chart = undefined;
    };
  });

  $effect(() => {
    const data = buildData(samples);
    void chartReady;
    if (!chart) return;
    chart.setData(data);
  });
</script>

<figure class="pt-chart-figure">
  <figcaption class="pt-chart-caption">
    {t('telemetry-figure-caption')}
  </figcaption>
  <div class="pt-chart-header">
    <p class="pt-chart-reading u-tabular" aria-live="off">
      {t('telemetry-samples-count', { count: samples.length })}
      {#if latest}
        — {t('telemetry-latest-reading', {
          cpu: latest.cpuWatts.toFixed(1),
          gpu: latest.gpuWatts.toFixed(1),
          tier: tierLabel(latest.tier),
        })}
      {/if}
    </p>
    <div class="u-cluster">
      <span class="pt-badge" data-tone={paused ? 'warn' : 'ok'}>
        {paused ? t('telemetry-status-paused') : t('telemetry-status-streaming')}
      </span>
      <button
        type="button"
        class="pt-button"
        aria-pressed={paused}
        onclick={onTogglePause}
      >
        {paused ? t('telemetry-resume') : t('telemetry-pause')}
      </button>
    </div>
  </div>

  <div class="pt-chart-canvas" bind:this={hostEl}></div>

  <details class="pt-chart-details">
    <summary class="pt-chart-summary">{t('telemetry-table-summary')}</summary>
    <div class="pt-chart-table-wrap u-scroll-region">
      <table class="pt-chart-table u-tabular">
        <thead>
          <tr>
            <th scope="col">{t('telemetry-col-time')}</th>
            <th scope="col">{t('telemetry-col-cpu')}</th>
            <th scope="col">{t('telemetry-col-gpu')}</th>
            <th scope="col">{t('telemetry-col-tier')}</th>
          </tr>
        </thead>
        <tbody>
          {#each recentRows as row (row.seq)}
            <tr>
              <td>{formatTime(row.timestampMs)}</td>
              <td>{row.cpuWatts.toFixed(1)}</td>
              <td>{row.gpuWatts.toFixed(1)}</td>
              <td>{tierLabel(row.tier)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </details>
</figure>
