<script lang="ts">
  import LoadMeter from '../../../components/LoadMeter.svelte';
  import { amount, formatNumber, t } from '../../../i18n.svelte';
  import type { ModulePreference } from '../../../exploration/module-preferences';
  import { readingText as reading, percent, celsius, rpm, watts } from '../measurements';
  import type { Scenario } from '../../../exploration/scenarios';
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

</script>

{#if module && preferences[module] === 'off'}
  <p>{t('exploration-module-preference-off')}</p>
{:else if module && preferences[module] !== 'on'}
  <p>{t(preferences[module] === 'unavailable' ? 'exploration-reading-unavailable' : 'exploration-reading-loading')}</p>
{:else if disabled}
  <p>{t('exploration-scenario-module-disabled')}</p>
{:else if id === 'processor'}
  {#if scenario.processor.state.state === 'fresh'}
    <LoadMeter label={t('exploration-cpu-load')} value={scenario.processor.state.value}
      valueText={percent(scenario.processor.state.value)} />
  {:else}
    <p>{reading(scenario.processor.state, percent)}</p>
  {/if}
  <p>{t('exploration-cpu-topology', { cores: amount(cpuCores), threads: amount(cpuThreads) })}</p>
  {#if size !== 'compact' && cpuGroups.length > 1}
    <dl class="detail">
      {#each cpuGroups as group (group.kind)}
        <div><dt>{t('exploration-cpu-' + group.kind)}</dt><dd>{formatNumber(group.cores.length)}</dd></div>
      {/each}
    </dl>
  {/if}
{:else if id === 'graphics'}
  {#each scenario.graphics as gpu (gpu.id)}
    {#if gpu.load.state === 'fresh'}
      <LoadMeter label={t('exploration-gpu-' + gpu.id)} value={gpu.load.value} valueText={percent(gpu.load.value)} />
    {:else}
      <p>{t('exploration-gpu-' + gpu.id)} · {reading(gpu.load, percent)}</p>
    {/if}
  {/each}
{:else if id === 'memory'}
  <LoadMeter label={t('dashboard-memory-load')} value={memoryPercentage} valueText={percent(memoryPercentage)} />
  <p>{t('exploration-memory-use', {
    used: formatNumber(scenario.memory.usedGiB), capacity: formatNumber(scenario.memory.capacityGiB),
  })}</p>
{:else if id === 'cooling'}
  <dl class="detail">
    <div><dt>{t('exploration-temperature')}</dt><dd>{reading(scenario.cooling.temperature, celsius)}</dd></div>
    <div><dt>{t('exploration-fan-speed')}</dt><dd>{reading(scenario.cooling.fanSpeed, rpm)}</dd></div>
  </dl>
{:else if id === 'power'}
  <dl class="detail">
    {#each scenario.graphics as gpu (gpu.id)}
      <div><dt>{t('exploration-gpu-' + gpu.id)}</dt><dd>{reading(gpu.power, watts)}</dd></div>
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
      <div><dt>{t('exploration-monitor-' + monitor.id)}</dt><dd>{t('exploration-monitor-' + monitor.state)}</dd></div>
    {/each}
  </dl>
{:else if id === 'profiles'}
  <p class="key-value">{t('exploration-profile-' + scenario.profile)}</p>
{:else}
  <p>{t('keep-awake-windows-request', { state: keepAwake })}</p>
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
