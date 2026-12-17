<script lang="ts">
  import Button from '../../components/Button.svelte';
  import InfoBar from '../../components/InfoBar.svelte';
  import Select from '../../components/Select.svelte';
  import SettingsCard from '../../components/SettingsCard.svelte';
  import ToggleSwitch from '../../components/ToggleSwitch.svelte';
  import { t } from '../../i18n.svelte';

  // Exploratory mock only (ADR 0022). Everything here is simulated until the `lighting` section
  // of ADR 0032 is promoted. No profile name is built in: the list below stands for what the
  // OpenRGB server would return, and the user's own choices come from it.
  type Server = 'running' | 'unreachable' | 'too-old';
  const none = '';

  let server = $state<Server>('running');
  let enabled = $state(false);
  let profiles = $state<string[]>(['Rainbow', 'Static white', 'All off', 'Gaming']);
  let base = $state<string>(none);
  let displayOff = $state<string>(none);
  let captures = $state(0);
  let loaded = $state<'none' | 'requested' | 'verified'>('none');

  const reachable = $derived(server === 'running');
  const ready = $derived(reachable && base !== none);
  const options = $derived(profiles.map((name) => ({ value: name, label: name })));
  const baseOptions = $derived([{ value: none, label: t('lighting-choose') }, ...options]);
  const offOptions = $derived([{ value: none, label: t('lighting-do-nothing') }, ...options]);
  const serverOptions = $derived((['running', 'unreachable', 'too-old'] as const).map((value) => ({
    value, label: t('lighting-sim-' + value),
  })));
  const statusKey = $derived(!enabled ? 'lighting-status-off' : !reachable ? 'lighting-status-' + server :
    base === none ? 'lighting-status-needs-base' : 'lighting-status-ready');

  function capture(): void {
    captures += 1;
    const name = t('lighting-capture-name', { number: captures });
    profiles = [...profiles, name];
    if (base === none) base = name;
  }

  function simulateDisplay(off: boolean): void {
    if (!enabled || !ready) return;
    const target = off && displayOff !== none ? displayOff : base;
    loaded = loaded === 'none' && target === base ? 'none' : 'verified';
  }
</script>

<InfoBar tone={enabled && !reachable ? 'caution' : 'info'} title={t(statusKey)} message={t(statusKey + '-detail')} />

<SettingsCard title={t('lighting-enable')} description={t('lighting-enable-description')}>
  {#snippet icon()}<span class="pt-card-glyph">&#xE82F;</span>{/snippet}
  <ToggleSwitch checked={enabled} label={t('lighting-enable')} onLabel={t('ui-on')} offLabel={t('ui-off')}
    disabled={!reachable && !enabled} onRequestChange={(value) => { enabled = value; }} />
</SettingsCard>

<SettingsCard title={t('lighting-base')} description={t('lighting-base-description')}>
  <Select hideLabel label={t('lighting-base')} value={base} options={baseOptions}
    reserveLabels={[t('lighting-capture-name', { number: 99 })]} disabled={!reachable}
    onRequestChange={(value) => { base = value; }} />
</SettingsCard>

<SettingsCard title={t('lighting-capture')} description={t('lighting-capture-description')}>
  <Button disabled={!reachable} onclick={capture}>{t('lighting-capture-action')}</Button>
</SettingsCard>

<SettingsCard title={t('lighting-display-off')} description={t('lighting-display-off-description')}>
  <Select hideLabel label={t('lighting-display-off')} value={displayOff} options={offOptions}
    reserveLabels={[t('lighting-capture-name', { number: 99 })]} disabled={!enabled || !reachable}
    onRequestChange={(value) => { displayOff = value; }} />
</SettingsCard>

<SettingsCard title={t('lighting-more-rules')} description={t('lighting-more-rules-description')} />

<SettingsCard title={t('lighting-state')} description={t('lighting-state-' + loaded)}>
  <Button disabled={!enabled || !ready} onclick={() => simulateDisplay(true)}>{t('lighting-sim-display-off')}</Button>
  <Button disabled={!enabled || !ready} onclick={() => simulateDisplay(false)}>{t('lighting-sim-display-on')}</Button>
</SettingsCard>

<SettingsCard title={t('lighting-sim')} description={t('lighting-sim-description')}>
  <Select hideLabel label={t('lighting-sim')} value={server} options={serverOptions}
    onRequestChange={(value) => { server = value as Server; }} />
</SettingsCard>
