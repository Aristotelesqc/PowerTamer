<script lang="ts">
  import InfoBar from '../../../components/InfoBar.svelte';
  import SettingsCard from '../../../components/SettingsCard.svelte';
  import SettingsExpander from '../../../components/SettingsExpander.svelte';
  import type { Scenario, ScenarioId } from '../../../exploration/scenarios';
  import { t } from '../../../i18n.svelte';
  import FanCurveEditor from './FanCurveEditor.svelte';
  import { celsius, readingText, rpm } from './measurements';

  let { cooling, profile, epoch, scenarioId }: {
    cooling: Scenario['cooling']; profile: string; epoch: string; scenarioId: ScenarioId;
  } = $props();
  const canEdit = $derived(cooling.control === 'available' && cooling.temperature.state === 'fresh');
  const heading = $props.id();
  let expanded = $state(false);
</script>

{#if cooling.control === 'other-tool'}
  <InfoBar tone="caution" title={t('hardware-fan-other-tool')} message={t('hardware-fan-other-tool-description')} />
{/if}
<section aria-labelledby={heading}>
  <h2 id={heading}>{t('hardware-cooling-observations')}</h2>
  <dl>
    <div><dt>{t('hardware-temperature')}</dt><dd>{readingText(cooling.temperature, celsius)}</dd></div>
    <div><dt>{t('hardware-fan-speed')}</dt><dd>{readingText(cooling.fanSpeed, rpm)}</dd></div>
    <div><dt>{t('exploration-profile')}</dt><dd>{profile}</dd></div>
  </dl>
</section>

{#if canEdit}
  <SettingsExpander title={t('hardware-fan-curve-title')} description={t('hardware-fan-curve-description')}
    {expanded} onRequestExpanded={(value) => { expanded = value; }}>
    {#if expanded}<FanCurveEditor {epoch} {scenarioId} />{/if}
  </SettingsExpander>
{:else}
  <SettingsCard title={t('hardware-fan-curve-title')} description={t(cooling.control === 'available'
    ? 'hardware-fan-no-temperature' : 'hardware-fan-' + cooling.control)} />
{/if}

<style>
  section {
    padding: var(--space-4);
    border: var(--stroke-width) solid var(--stroke-card);
    border-radius: var(--radius-control);
    background-color: var(--surface-card);
  }

  h2 {
    margin-block: 0 var(--space-3);
    font-size: var(--text-size-body);
    font-weight: var(--weight-semibold);
  }

  dl {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--settings-card-content-min-inline-size)), 1fr));
    gap: var(--space-3);
    margin: 0;
  }

  dt {
    color: var(--text-secondary);
  }

  dd {
    margin: 0;
    font-size: var(--text-size-subtitle);
  }
</style>
