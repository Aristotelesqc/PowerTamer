<script lang="ts">
  import Button from '../../components/Button.svelte';
  import InfoBar from '../../components/InfoBar.svelte';
  import Select from '../../components/Select.svelte';
  import SettingsCard from '../../components/SettingsCard.svelte';
  import SettingsExpander from '../../components/SettingsExpander.svelte';
  import type { Scenario, ScenarioId } from '../../exploration/scenarios';
  import { t } from '../../i18n.svelte';

  let { scenario, scenarioId }: { scenario: Scenario; scenarioId: ScenarioId } = $props();
  type MonitorId = Scenario['monitors'][number]['id'];
  type Result = { scenario: ScenarioId; monitor: MonitorId; reply: 'readable' | 'unknown' };
  let selected = $state<MonitorId>();
  let checked = $state<Result>();
  let expanded = $state(false);
  const monitor = $derived(scenario.monitors.find(({ id }) => id === selected) ?? scenario.monitors[0]);
  const options = $derived(scenario.monitors.map(({ id }) => ({ value: id, label: t('exploration-monitor-' + id) })));
  const result = $derived(checked?.scenario === scenarioId && checked.monitor === monitor?.id ? checked.reply : undefined);

  function check(): void {
    if (!monitor || monitor.state !== 'connected') return;
    checked = { scenario: scenarioId, monitor: monitor.id, reply: monitor.sampleReply ?? 'unknown' };
  }
</script>

{#if monitor}
  <SettingsCard title={t('monitor-inspect-select')} description={t('monitor-inspect-select-description')}>
    {#snippet icon()}<span class="pt-card-glyph">&#xE7F4;</span>{/snippet}
    {#snippet children(_titleId, descriptionId)}
      <Select label={t('monitor-inspect-select')} hideLabel describedBy={descriptionId}
        value={monitor.id} {options} onRequestChange={(id) => {
          checked = undefined;
          selected = scenario.monitors.find((candidate) => candidate.id === id)?.id;
        }} />
    {/snippet}
  </SettingsCard>

  <SettingsCard title={t('exploration-monitor-' + monitor.id)} variant="stacked">
    <dl class="facts">
      <div><dt>{t('monitor-inspect-connection')}</dt><dd>{t('exploration-monitor-' + monitor.state)}</dd></div>
      <div>
        <dt>{t(monitor.state === 'connected' ? 'monitor-inspect-resolution' : 'monitor-inspect-last-resolution')}</dt>
        <dd>{t('monitor-inspect-dimensions', { width: monitor.resolution[0], height: monitor.resolution[1] })}</dd>
      </div>
      <div><dt>{t('monitor-inspect-management')}</dt><dd>{t('monitor-inspect-windows')}</dd></div>
    </dl>
  </SettingsCard>

  {#if monitor.state === 'missing'}
    <InfoBar tone="caution" title={t('monitor-inspect-missing')}
      message={t('monitor-inspect-missing-description')} />
  {/if}

  <SettingsCard variant="stacked" title={t('monitor-inspect-diagnostic')} description={t('monitor-inspect-diagnostic-description')}>
    {#snippet children(_titleId, descriptionId)}
      <Button aria-describedby={descriptionId} disabled={monitor.state === 'missing'} onclick={check}>
        {t('monitor-inspect-check')}
      </Button>
      <p class="result" role="status">
        {t(result ? 'monitor-inspect-result-' + result : monitor.state === 'missing'
          ? 'monitor-inspect-result-missing' : 'monitor-inspect-result-empty')}
      </p>
    {/snippet}
  </SettingsCard>

  <SettingsExpander title={t('monitor-inspect-evidence')} {expanded}
    onRequestExpanded={(value) => { expanded = value; }}>
    <ul class="evidence">
      <li>{t('monitor-inspect-evidence-wake')}</li>
      <li>{t('monitor-inspect-evidence-hub')}</li>
      <li>{t('monitor-inspect-evidence-owner')}</li>
    </ul>
  </SettingsExpander>
{:else}
  <SettingsCard title={t('monitor-inspect-none')} />
{/if}

<style>
  .facts {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--settings-card-content-min-inline-size)), 1fr));
    gap: var(--space-2) var(--space-3);
    margin: 0;
  }

  dt,
  .result {
    color: var(--text-secondary);
  }

  dd {
    margin: 0;
  }

  .result {
    margin: 0;
    padding-block-start: var(--space-2);
  }

  .evidence {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: var(--space-4) var(--space-4) var(--space-4) var(--space-6);
  }
</style>
