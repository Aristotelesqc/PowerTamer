<script lang="ts">
  import InfoBar from '../../../components/InfoBar.svelte';
  import SettingsCard from '../../../components/SettingsCard.svelte';
  import SettingsExpander from '../../../components/SettingsExpander.svelte';
  import type { Scenario, ScenarioId } from '../../../exploration/scenarios';
  import { t } from '../../../i18n.svelte';
  import FanCurveEditor from './FanCurveEditor.svelte';
  import { celsius, readingText, rpm } from '../measurements';

  let { cooling, profile, epoch, scenarioId }: {
    cooling: Scenario['cooling']; profile: string; epoch: string; scenarioId: ScenarioId;
  } = $props();
  const canEdit = $derived(cooling.control === 'available' && cooling.temperature.state === 'fresh');
  let expanded = $state(false);
</script>

{#if cooling.control === 'other-tool'}
  <InfoBar tone="caution" title={t('hardware-fan-other-tool')} message={t('hardware-fan-other-tool-description')} />
{/if}
<SettingsCard title={t('hardware-cooling-observations')} variant="stacked">
  <dl>
    <div><dt>{t('hardware-temperature')}</dt><dd>{readingText(cooling.temperature, celsius)}</dd></div>
    <div><dt>{t('hardware-fan-speed')}</dt><dd>{readingText(cooling.fanSpeed, rpm)}</dd></div>
    <div><dt>{t('exploration-profile')}</dt><dd>{profile}</dd></div>
  </dl>
</SettingsCard>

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
