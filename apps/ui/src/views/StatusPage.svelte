<script lang="ts">
  import SettingsCard from '../components/SettingsCard.svelte';
  import { t } from '../i18n.svelte';
  import type { SectionSnapshot } from '../section-client';

  let { snapshot }: { snapshot: SectionSnapshot } = $props();
  const context = $derived(snapshot.observed_context);
  const control = $derived(snapshot.effective_tier_and_control);

  function coded(value: unknown, keys: Record<string, string>): string {
    const key = typeof value === 'string' && Object.hasOwn(keys, value) ? keys[value] : undefined;
    return t(key ?? 'ui-unknown');
  }

  function onOff(value: unknown): string {
    return t(value === true ? 'ui-on' : value === false ? 'ui-off' : 'ui-unknown');
  }

  function detections(value: unknown): string {
    return t(Array.isArray(value) ? (value.length ? 'status-detected' : 'status-none-detected') : 'ui-unknown');
  }
</script>

<SettingsCard title={t('status-tier')}>
  {coded(control.effective_tier, { active: 'status-tier-active', away: 'status-tier-away', drowsy: 'status-tier-drowsy' })}
</SettingsCard>
<SettingsCard title={t('status-control')}>
  {coded(control.control_mode, {
    automatic: 'status-mode-automatic', disabled: 'status-mode-disabled', paused: 'status-mode-paused',
    manual_override: 'status-mode-manual', remote_stream_lease: 'status-mode-stream', shutdown: 'status-mode-shutdown',
  })}
</SettingsCard>
<SettingsCard title={t('status-tiers-enabled')}>{onOff(control.tiers_enabled)}</SettingsCard>
<SettingsCard title={t('status-yielded')}>
  {t(control.passive_yielded ? 'ui-yes' : 'ui-no')}
</SettingsCard>
<SettingsCard title={t('status-presence')}>
  {coded(context.presence, { present: 'status-present', absent: 'status-absent', inactive: 'status-inactive' })}
</SettingsCard>
<SettingsCard title={t('status-input')}>
  {coded(context.input_origin, { probable_local: 'status-probable-local', identified_remote_or_injected: 'status-remote-injected' })}
</SettingsCard>
<SettingsCard title={t('status-display')}>
  {coded(context.display_state, { on: 'ui-on', off: 'ui-off', dimmed: 'status-display-dimmed' })}
</SettingsCard>
<SettingsCard title={t('status-power')}>
  {coded(context.power_source, { ac: 'status-power-ac', dc: 'status-power-dc' })}
</SettingsCard>
<SettingsCard title={t('status-energy-saver')}>{onOff(context.energy_saver)}</SettingsCard>
<SettingsCard title={t('status-plan')}>
  {typeof context.active_scheme === 'string' && context.active_scheme ? context.active_scheme : t('ui-unknown')}
</SettingsCard>
<SettingsCard title={t('status-away-inhibitors')}>{detections(context.away_inhibitors)}</SettingsCard>
<SettingsCard title={t('status-external-owners')}>{detections(context.external_owners)}</SettingsCard>
<SettingsCard title={t('status-cpu-sampling')}>
  {coded(context.pdh_sampler_state, {
    suspended: 'status-sampling-suspended', healthy: 'status-sampling-healthy',
    starting: 'status-sampling-starting', failed: 'status-sampling-unavailable', unavailable: 'status-sampling-unavailable',
  })}
</SettingsCard>
<SettingsCard title={t('status-verified-settings')}>
  {t(snapshot.verified_applied_settings.length ? 'status-verified-reported' : 'status-verified-none')}
</SettingsCard>
