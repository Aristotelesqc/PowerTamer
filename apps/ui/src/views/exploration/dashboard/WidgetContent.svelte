<script lang="ts">
  import LoadMeter from '../../../components/LoadMeter.svelte';
  import { formatNumber, t } from '../../../i18n.svelte';
  import type { ModulePreference } from '../../../exploration/module-preferences';
  import type { Reading, Scenario } from '../../../exploration/scenarios';
  import { widgetModule, type WidgetId, type WidgetSize } from './catalogue';

  let { id, size, scenario, preferences, keepAwake }: {
    id: WidgetId; size: WidgetSize; scenario: Scenario; preferences: Readonly<Record<string, ModulePreference>>; keepAwake: string;
  } = $props();
  const module = $derived(widgetModule(id));
  const disabled = $derived(scenario.disabled.some((value) => value === module));
  const cpuGroups = $derived(scenario.processor.groups);
  const cpuCores = $derived(cpuGroups.reduce((sum, group) => sum + group.cores.length, 0));
  const cpuThreads = $derived(cpuGroups.reduce((sum, group) => sum + group.cores.flat().length, 0));
  const memoryPercentage = $derived(Math.round(100 * scenario.memory.usedGiB / scenario.memory.capacityGiB));

  function reading(measurement: Reading<number>, unit: (value: number) => string): string {
    if ('value' in measurement) {
      const value = unit(measurement.value);
      return measurement.state === 'stale' ? t('dashboard-stale', { value }) : value;
    }
    return t('dashboard-reading-' + measurement.state);
  }
  const percent = (value: number) => formatNumber(value, 'percent');
  const unit = (key: string) => (value: number) => t(key, { value: formatNumber(value) });
</script>

{#if module && preferences[module] === 'off'}
  <p>{t('dashboard-module-disabled-in-settings')}</p>
{:else if module && preferences[module] !== 'on'}
  <p>{t(preferences[module] === 'unavailable' ? 'dashboard-reading-unavailable' : 'dashboard-reading-loading')}</p>
{:else if disabled}
  <p>{t('dashboard-module-disabled')}</p>
{:else if id === 'processor'}
  {#if scenario.processor.state.state === 'fresh'}
    <LoadMeter label={t('dashboard-cpu-load')} value={scenario.processor.state.value}
      valueText={percent(scenario.processor.state.value)} />
  {:else}
    <p>{reading(scenario.processor.state, percent)}</p>
  {/if}
  <p>{t('dashboard-cpu-topology', { cores: cpuCores, threads: cpuThreads })}</p>
  {#if size !== 'compact' && cpuGroups.length > 1}
    <dl class="detail">
      {#each cpuGroups as group (group.kind)}
        <div><dt>{t('dashboard-cores-' + group.kind)}</dt><dd>{formatNumber(group.cores.length)}</dd></div>
      {/each}
    </dl>
  {/if}
{:else if id === 'graphics'}
  {#each scenario.graphics as gpu (gpu.id)}
    {#if gpu.load.state === 'fresh'}
      <LoadMeter label={t('dashboard-gpu-' + gpu.id)} value={gpu.load.value} valueText={percent(gpu.load.value)} />
    {:else}
      <p>{t('dashboard-gpu-' + gpu.id)} · {reading(gpu.load, percent)}</p>
    {/if}
  {/each}
{:else if id === 'memory'}
  <LoadMeter label={t('dashboard-memory-load')} value={memoryPercentage} valueText={percent(memoryPercentage)} />
  <p>{t('dashboard-memory-values', {
    used: formatNumber(scenario.memory.usedGiB), capacity: formatNumber(scenario.memory.capacityGiB),
  })}</p>
{:else if id === 'cooling'}
  <dl class="detail">
    <div><dt>{t('dashboard-temperature')}</dt><dd>{reading(scenario.cooling.temperature, unit('dashboard-celsius'))}</dd></div>
    <div><dt>{t('dashboard-speed')}</dt><dd>{reading(scenario.cooling.fanSpeed, unit('dashboard-rpm'))}</dd></div>
  </dl>
{:else if id === 'power'}
  <dl class="detail">
    {#each scenario.graphics as gpu (gpu.id)}
      <div><dt>{t('dashboard-gpu-' + gpu.id)}</dt><dd>{reading(gpu.power, unit('dashboard-watts'))}</dd></div>
    {/each}
  </dl>
  <p>{t('dashboard-device-power-scope')}</p>
{:else if id === 'timeline'}
  <ol class="timeline">
    <li><span>{t('dashboard-example-away')}</span><small>{t('dashboard-example-five-minutes')}</small></li>
    <li><span>{t('dashboard-example-active')}</span><small>{t('dashboard-example-one-hour')}</small></li>
  </ol>
{:else if id === 'monitors'}
  <dl class="detail">
    {#each scenario.monitors as monitor (monitor.id)}
      <div><dt>{t('dashboard-monitor-' + monitor.id)}</dt><dd>{t('dashboard-monitor-' + monitor.state)}</dd></div>
    {/each}
  </dl>
{:else if id === 'profiles'}
  <p class="key-value">{t('dashboard-profile-' + scenario.profile)}</p>
{:else}
  <p class="key-value">{keepAwake}</p>
{/if}

<style>
  p,
  dl,
  ol,
  dd {
    margin: 0;
  }

  p,
  small,
  dt {
    color: var(--text-secondary);
  }

  .detail {
    display: grid;
    gap: var(--space-2);
  }

  .detail > div,
  .timeline li {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: var(--space-1) var(--space-3);
  }

  .timeline {
    display: grid;
    gap: var(--space-2);
    padding: 0;
    list-style: none;
  }

  .key-value {
    font-size: var(--text-size-subtitle);
    color: var(--text-primary);
  }

  @container widget (inline-size >= 22rem) {
    .detail {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }

    .detail > div {
      display: grid;
      gap: var(--space-1);
    }

    dd {
      font-size: var(--text-size-subtitle);
    }
  }
</style>
