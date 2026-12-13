<script lang="ts">
  import LoadMeter from '../../../components/LoadMeter.svelte';
  import Select from '../../../components/Select.svelte';
  import SettingsCard from '../../../components/SettingsCard.svelte';
  import type { Scenario } from '../../../exploration/scenarios';
  import { t } from '../../../i18n.svelte';
  import { percent, readingText, watts } from './measurements';

  let { devices, profile }: { devices: Scenario['graphics']; profile: string } = $props();
  let selected = $state<string>();
  const device = $derived(devices.find(({ id }) => id === selected) ?? devices[0]);
  const options = $derived(devices.map(({ id }) => ({ value: id, label: t('exploration-gpu-' + id) })));
  const heading = $props.id();
</script>

{#if device}
  {#if devices.length > 1}
    <Select label={t('hardware-gpu-device')} value={device.id} {options} onRequestChange={(id) => { selected = id; }} />
  {/if}
  <section class="telemetry" aria-labelledby={heading}>
    <h2 id={heading}>{t('exploration-gpu-' + device.id)}</h2>
    {#if device.load.state === 'fresh'}
      <LoadMeter label={t('hardware-gpu-load')} value={device.load.value} valueText={percent(device.load.value)} />
    {:else}
      <p>{t('hardware-gpu-load-detail', { value: readingText(device.load, percent) })}</p>
    {/if}
    <dl>
      <div><dt>{t('hardware-gpu-power')}</dt><dd>{readingText(device.power, watts)}</dd></div>
      <div><dt>{t('exploration-profile')}</dt><dd>{profile}</dd></div>
    </dl>
  </section>
  <SettingsCard title={t('hardware-gpu-limits')}
    description={t(device.limitAllowed ? 'hardware-gpu-limits-planned' : 'hardware-gpu-limits-unsupported')} />
{:else}
  <SettingsCard title={t('hardware-gpu-absent')} />
{/if}

<style>
  .telemetry {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-4);
    border: var(--stroke-width) solid var(--stroke-card);
    border-radius: var(--radius-control);
    background-color: var(--surface-card);
  }

  h2 {
    margin: 0;
    font-size: var(--text-size-subtitle);
  }

  p,
  dl,
  dd {
    margin: 0;
  }

  dl {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--settings-card-content-min-inline-size)), 1fr));
    gap: var(--space-3);
  }

  dt {
    color: var(--text-secondary);
  }

  dd {
    font-weight: var(--weight-semibold);
  }
</style>
