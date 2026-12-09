<script lang="ts">
  import InfoBar from '../components/InfoBar.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import SettingsExpander from '../components/SettingsExpander.svelte';
  import { t } from '../i18n.svelte';
  import type { PatchSetting, SectionSnapshot } from '../section-client';
  import { codedKey, controlKeys, keepAwakeActiveKey, powerSourceKeys, tierKeys } from './section-presentation';
  import SettingRow from './SettingRow.svelte';

  let { snapshot, keepAwake, busy, patch }: {
    snapshot: SectionSnapshot;
    keepAwake?: SectionSnapshot;
    busy: boolean;
    patch: PatchSetting;
  } = $props();
  const context = $derived(snapshot.observed_context);
  const control = $derived(snapshot.effective_tier_and_control);
  const signals = $derived([
    { key: 'status-presence', value: coded(context.presence, {
      present: 'status-present', absent: 'status-absent', inactive: 'status-inactive',
    }) },
    { key: 'status-input', value: coded(context.input_origin, {
      probable_local: 'status-probable-local', identified_remote_or_injected: 'status-remote-injected',
    }) },
    { key: 'status-display', value: coded(context.display_state, {
      on: 'ui-on', off: 'ui-off', dimmed: 'status-display-dimmed',
    }) },
    { key: 'status-power', value: coded(context.power_source, powerSourceKeys) },
    { key: 'status-energy-saver', value: onOff(context.energy_saver) },
    { key: 'status-plan', value: typeof context.active_scheme === 'string' && context.active_scheme ?
      context.active_scheme : t('ui-unknown') },
    { key: 'status-away-inhibitors', value: detections(context.away_inhibitors) },
    { key: 'status-external-owners', value: detections(context.external_owners) },
    { key: 'status-cpu-sampling', value: coded(context.pdh_sampler_state, {
      suspended: 'status-sampling-suspended', healthy: 'status-sampling-healthy',
      starting: 'status-sampling-starting', failed: 'status-sampling-unavailable', unavailable: 'status-sampling-unavailable',
    }) },
  ]);
  const causes = {
    tier_engine_unimplemented: 'status-cause-unavailable',
    tiers_disabled: 'status-cause-disabled', policy_disabled: 'status-cause-disabled',
    policy_paused: 'status-cause-paused', policy_enabled: 'status-cause-enabled',
    probable_local: 'status-cause-local', user_present: 'status-cause-local', local_input: 'status-cause-local',
    session_unlocked: 'status-cause-unlocked', session_locked: 'status-cause-locked',
    idle_timeout: 'status-cause-idle', low_load_dwell: 'status-cause-low-load', sustained_load: 'status-cause-load',
    remote_session_connected: 'status-cause-remote', remote_stream_lease_acquired: 'status-cause-stream',
    manual_override_away: 'status-cause-manual', manual_override_drowsy: 'status-cause-manual',
    other_session_active: 'status-cause-yielded',
    stale_evidence: 'status-cause-stale', pdh_unavailable: 'status-cause-stale', apply_failed: 'status-cause-apply-failed',
  };
  const cause = $derived(t(Object.hasOwn(causes, control.cause_code)
    ? codedKey(control.cause_code, causes) : 'status-cause-unknown'));
  const policyIssue = $derived(snapshot.verified_applied_settings.some((item) =>
    item !== null && typeof item === 'object' && 'resource_state' in item &&
    (item.resource_state === 'failed' || item.resource_state === 'degraded' || item.resource_state === 'restore_unverified'),
  ));
  let expanded = $state(false);

  function coded(value: unknown, keys: Readonly<Record<string, string>>): string {
    return t(codedKey(value, keys));
  }

  function onOff(value: unknown): string {
    return t(value === true ? 'ui-on' : value === false ? 'ui-off' : 'ui-unknown');
  }

  function detections(value: unknown): string {
    return t(Array.isArray(value) ? (value.length ? 'status-detected' : 'status-none-detected') : 'ui-unknown');
  }
</script>

<SettingsCard title={t('status-tier')} description={cause} variant="stacked">
  {#snippet icon()}<span class="pt-card-glyph">&#xE7E8;</span>{/snippet}
  <div class="summary" aria-live="polite" aria-atomic="true">
    <strong>{coded(control.effective_tier, tierKeys)}</strong>
    <dl>
      <div><dt>{t('status-control')}</dt><dd>{coded(control.control_mode, controlKeys)}</dd></div>
      <div><dt>{t('status-tiers-enabled')}</dt><dd>{onOff(control.tiers_enabled)}</dd></div>
    </dl>
  </div>
</SettingsCard>

{#if control.passive_yielded}
  <InfoBar tone="caution" title={t('status-yielded')} message={t('status-yielded-description')} />
{/if}
{#if policyIssue || control.cause_code === 'apply_failed'}
  <InfoBar tone="caution" title={t('status-policy-review')} message={t('status-policy-review-description')} />
{/if}

{#if keepAwake?.desired_settings.values.enabled}
  <SettingRow snapshot={keepAwake} {busy} {patch} name="enabled" title={t('keep-awake-enabled')}
    description={t('keep-awake-windows-request', { state: t(keepAwakeActiveKey(keepAwake.observed_context.active)) })}
    field={{ kind: 'switch', action: 'keepAwake.set_enabled' }}>
    {#snippet icon()}<span class="pt-card-glyph">&#xE708;</span>{/snippet}
  </SettingRow>
{:else}
  <SettingsCard title={t('keep-awake-title')} description={t('status-keep-awake-unavailable')}>
    {#snippet icon()}<span class="pt-card-glyph">&#xE708;</span>{/snippet}
  </SettingsCard>
{/if}

<SettingsExpander title={t('status-system-signals')} description={t('status-system-signals-description')}
  {expanded} onRequestExpanded={(value) => { expanded = value; }}>
  {#snippet icon()}<span class="pt-card-glyph">&#xE946;</span>{/snippet}
  <dl class="signals">
    {#each signals as { key, value } (key)}
      <div><dt>{t(key)}</dt><dd>{value}</dd></div>
    {/each}
    <div>
      <dt>{t('status-verified-settings')}</dt>
      <dd>{t(snapshot.verified_applied_settings.length ? 'status-verified-reported' : 'status-verified-none')}</dd>
    </div>
  </dl>
</SettingsExpander>

<style>
  .summary {
    display: grid;
    gap: var(--space-2);
  }

  strong {
    font-size: var(--text-size-subtitle);
    line-height: var(--leading-subtitle);
  }

  dl {
    display: grid;
    gap: var(--space-1);
    margin: 0;
  }

  dl > div {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: var(--space-1) var(--space-3);
  }

  dd {
    margin-inline-start: 0;
  }

  .signals {
    padding: var(--space-4);
    overflow-wrap: anywhere;
  }
</style>
