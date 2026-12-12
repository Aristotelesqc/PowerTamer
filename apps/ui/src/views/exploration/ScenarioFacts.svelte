<script lang="ts">
  import { formatNumber, t } from '../../i18n.svelte';
  import type { RouteView } from '../../routes';
  import type { Reading, Scenario } from '../../exploration/scenarios';

  let { route, scenario }: { route: RouteView; scenario: Scenario } = $props();
  const heading = $props.id();
  const profile = $derived(t('exploration-profile-' + scenario.profile));
  const disabled = $derived(scenario.disabled.some((id) => id === route.id));

  function reading(measurement: Reading<number>, format: (value: number) => string): string {
    if ('value' in measurement) {
      const value = format(measurement.value);
      return measurement.state === 'stale' ? t('exploration-reading-stale', { value }) : value;
    }
    return t('exploration-reading-' + measurement.state);
  }

  const percent = (value: number) => formatNumber(value, 'percent');
  const units = (key: string) => (value: number) => t(key, { value: formatNumber(value) });
</script>

<section aria-labelledby={heading}>
  <h2 id={heading}>{t('exploration-scenario-facts')}</h2>
  <dl>
    <div><dt>{t('exploration-profile')}</dt><dd>{profile}</dd></div>
    {#if disabled}
      <div><dt>{t('exploration-scenario-module')}</dt><dd>{t('exploration-scenario-module-disabled')}</dd></div>
    {:else if route.id === 'processor'}
      {#each scenario.processor.groups as group (group.kind)}
        <div><dt>{t('exploration-cpu-' + group.kind)}</dt>
          <dd>{t('exploration-cpu-topology', { cores: group.cores.length, threads: group.cores.flat().length })}</dd></div>
      {/each}
      <div><dt>{t('exploration-cpu-load')}</dt><dd>{reading(scenario.processor.state, percent)}</dd></div>
      <div><dt>{t('exploration-processor-owner')}</dt><dd>{t('exploration-owner-' + scenario.processor.owner)}</dd></div>
    {:else if route.id === 'graphics'}
      {#each scenario.graphics as gpu (gpu.id)}
        <div><dt>{t('exploration-gpu-' + gpu.id)}</dt><dd>{t('exploration-gpu-detail', {
          load: reading(gpu.load, percent), power: reading(gpu.power, units('exploration-unit-watts')),
        })}</dd></div>
      {/each}
    {:else if route.id === 'cooling'}
      <div><dt>{t('exploration-temperature')}</dt><dd>{reading(scenario.cooling.temperature, units('exploration-unit-celsius'))}</dd></div>
      <div><dt>{t('exploration-fan-speed')}</dt><dd>{reading(scenario.cooling.fanSpeed, units('exploration-unit-rpm'))}</dd></div>
      <div><dt>{t('exploration-fan-control')}</dt><dd>{t('exploration-fan-' + scenario.cooling.control)}</dd></div>
    {:else if route.id === 'monitors'}
      {#each scenario.monitors as monitor (monitor.id)}
        <div><dt>{t('exploration-monitor-' + monitor.id)}</dt>
          <dd>{t('exploration-monitor-detail', {
            width: formatNumber(monitor.resolution[0]), height: formatNumber(monitor.resolution[1]),
            state: t('exploration-monitor-' + monitor.state),
          })}</dd></div>
      {/each}
    {:else if route.id === 'control'}
      <div><dt>{t('exploration-processor-owner')}</dt><dd>{t('exploration-owner-' + scenario.processor.owner)}</dd></div>
      <div><dt>{t('exploration-fan-control')}</dt><dd>{t('exploration-fan-' + scenario.cooling.control)}</dd></div>
    {:else}
      <div><dt>{t('exploration-memory')}</dt><dd>{t('exploration-memory-use', {
        used: formatNumber(scenario.memory.usedGiB), capacity: formatNumber(scenario.memory.capacityGiB),
      })}</dd></div>
      {#each scenario.disabled as module (module)}
        <div><dt>{t('exploration-nav-' + module)}</dt><dd>{t('exploration-scenario-module-disabled')}</dd></div>
      {/each}
    {/if}
  </dl>
</section>

<style>
  h2 {
    margin: 0;
    font-size: var(--text-size-body);
    font-weight: var(--weight-semibold);
  }

  dl {
    display: grid;
    gap: var(--space-2);
    margin-block: var(--space-2) 0;
  }

  dl > div {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: var(--space-1) var(--space-4);
    padding-block: var(--space-2);
    border-block-end: var(--stroke-width) solid var(--stroke-card);
  }

  dd {
    margin: 0;
    color: var(--text-secondary);
  }
</style>
