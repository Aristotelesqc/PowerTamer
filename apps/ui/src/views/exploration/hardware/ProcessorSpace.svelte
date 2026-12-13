<script lang="ts">
  import InfoBar from '../../../components/InfoBar.svelte';
  import LoadMeter from '../../../components/LoadMeter.svelte';
  import SettingsExpander from '../../../components/SettingsExpander.svelte';
  import { t } from '../../../i18n.svelte';
  import type { Scenario } from '../../../exploration/scenarios';
  import { percent, readingText } from './measurements';

  let { processor, profile }: { processor: Scenario['processor']; profile: string } = $props();
  const heading = $props.id();
  const topology = $derived(processor.groups.flatMap(({ cores }) => cores));
  let expanded = $state(false);
  let profileOpen = $state(false);
</script>

{#if processor.owner === 'process-tool'}
  <InfoBar tone="caution" title={t('hardware-processor-other-owner')}
    message={t('hardware-processor-other-owner-description')} />
{/if}
<section class="utilization" aria-labelledby={heading}>
  <h2 id={heading}>{t('exploration-cpu-load')}</h2>
  <div class="summary">
    <strong>{readingText(processor.state, percent)}</strong>
    <span>{t('exploration-cpu-topology', { cores: topology.length, threads: topology.flat().length })}</span>
  </div>
  {#each processor.groups as { kind, cores } (kind)}
    <div class="group">
      <h3>{t('exploration-cpu-' + kind)}</h3>
      <p>{t('exploration-cpu-topology', { cores: cores.length, threads: cores.flat().length })}</p>
      {#if processor.state.state === 'fresh'}
        <ol class="cores" aria-label={t('exploration-cpu-' + kind)}>
          {#each cores as threads, index (index)}
            {@const load = Math.round(threads.reduce((total, reading) => total + reading, 0) / threads.length)}
            <li><LoadMeter label={t('hardware-core-label', { core: index + 1 })} value={load} valueText={percent(load)} /></li>
          {/each}
        </ol>
      {/if}
    </div>
  {/each}
</section>

<SettingsExpander title={t('hardware-threads-title')} description={t('hardware-threads-description')}
  {expanded} onRequestExpanded={(value) => { expanded = value; }}>
  <div class="thread-details">
    {#if processor.state.state === 'fresh'}
      {#each processor.groups as { kind, cores } (kind)}
        <h3>{t('exploration-cpu-' + kind)}</h3>
        <ul class="threads">
          {#each cores as threads, core (core)}
            <li>
              <div role="group" aria-label={t('hardware-core-label', { core: core + 1 })}>
                <strong>{t('hardware-core-label', { core: core + 1 })}</strong>
                {#each threads as load, thread (thread)}
                  <LoadMeter label={t('hardware-thread-label', { thread: thread + 1 })}
                    value={load} valueText={percent(load)} />
                {/each}
              </div>
            </li>
          {/each}
        </ul>
      {/each}
    {:else}
      <p>{t('hardware-thread-samples-unavailable')}</p>
    {/if}
  </div>
</SettingsExpander>

<SettingsExpander title={t('hardware-processor-profile')} description={profile}
  expanded={profileOpen} onRequestExpanded={(value) => { profileOpen = value; }}>
  <div class="thread-details">
    <p>{t('hardware-processor-preset-description')}</p>
  </div>
</SettingsExpander>

<style>
  .utilization {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-4);
    border: var(--stroke-width) solid var(--stroke-card);
    border-radius: var(--radius-control);
    background-color: var(--surface-card);
  }

  .summary {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-3);
  }

  .summary strong {
    font-size: var(--text-size-subtitle);
  }

  .group h3,
  h2,
  .thread-details h3 {
    margin: 0;
    font-size: var(--text-size-body);
    font-weight: var(--weight-semibold);
  }

  .group p,
  .thread-details p {
    margin: 0;
    color: var(--text-secondary);
  }

  .cores,
  .threads {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--settings-card-content-min-inline-size)), 1fr));
    gap: var(--space-2) var(--space-4);
    padding: 0;
    margin-block: var(--space-2) 0;
    list-style: none;
  }

  .thread-details {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-4);
  }
</style>
