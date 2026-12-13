<script lang="ts">
  import { formatNumber, t } from '../../i18n.svelte';
  import type { RouteView } from '../../routes';
  import type { Scenario } from '../../exploration/scenarios';

  let { route, scenario }: { route: RouteView; scenario: Scenario } = $props();
  const heading = $props.id();
  const profile = $derived(t('exploration-profile-' + scenario.profile));
</script>

<section aria-labelledby={heading}>
  <h2 id={heading}>{t('exploration-scenario-facts')}</h2>
  <dl>
    <div><dt>{t('exploration-profile')}</dt><dd>{profile}</dd></div>
    {#if route.id === 'monitors'}
      {#each scenario.monitors as monitor (monitor.id)}
        <div><dt>{t('exploration-monitor-' + monitor.id)}</dt>
          <dd>{t('exploration-monitor-detail', {
            width: monitor.resolution[0], height: monitor.resolution[1],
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
