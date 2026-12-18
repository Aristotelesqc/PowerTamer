<script lang="ts">
  import { onMount } from 'svelte';
  import Button from '../components/Button.svelte';
  import InfoBar from '../components/InfoBar.svelte';
  import Select from '../components/Select.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import ToggleSwitch from '../components/ToggleSwitch.svelte';
  import { t } from '../i18n.svelte';
  import type { PatchSetting, RunAction, SectionSnapshot } from '../section-client';
  import { lightingLoadKey, lightingReasonKey } from './lighting-presentation';
  import { readOnlyReason } from './section-presentation';

  let { snapshot, busy, patch, action }: {
    snapshot: SectionSnapshot; busy: boolean; patch: PatchSetting; action: RunAction;
  } = $props();

  const none = '';
  const context = $derived(snapshot.observed_context);
  const text = (name: string): string => {
    const value = snapshot.desired_settings.values[name]?.value;
    return typeof value === 'string' ? value : none;
  };
  const enabled = $derived(snapshot.desired_settings.values.enabled?.value === true);
  const base = $derived(text('base_profile'));
  const displayOff = $derived(text('display_off_profile'));
  const server = $derived(typeof context.server === 'string' ? context.server : 'unknown');
  const reachable = $derived(server === 'reachable');
  const profiles = $derived(Array.isArray(context.profiles)
    ? context.profiles.filter((name): name is string => typeof name === 'string') : []);
  const lastLoad = $derived(typeof context.last_load === 'string' ? context.last_load : undefined);
  const owed = $derived(context.restore_owed === true);
  const capture = $derived(context.last_capture && typeof context.last_capture === 'object'
    ? context.last_capture as { seq?: number; name?: string; error?: string | null } : undefined);
  const captureSeq = $derived(typeof capture?.seq === 'number' ? capture.seq : 0);
  const first = $derived(snapshot.desired_settings.values.enabled);
  const locked = $derived(first ? readOnlyReason(snapshot, first) : 'ui-section-missing');
  const disabled = $derived(busy || locked !== undefined);

  // A chosen name that OpenRGB no longer lists stays selectable so that nothing changes silently.
  const known = (name: string) => name === none || profiles.includes(name);
  const withCurrent = (name: string) => (known(name) ? profiles : [...profiles, name]);
  const choose = $derived([{ value: none, label: t('lighting-choose') },
    ...withCurrent(base).map((name) => ({ value: name, label: name }))]);
  const rule = $derived([{ value: none, label: t('lighting-do-nothing') },
    ...withCurrent(displayOff).map((name) => ({ value: name, label: name }))]);

  // Connection problems show even before the integration is switched on, because the profile
  // list and Capture depend on them.
  const connectionProblem = $derived(!reachable && server !== 'unknown');
  const statusKey = $derived(owed ? 'lighting-status-restore-owed' : !reachable ? `lighting-status-${server}` :
    !enabled ? (base === none ? 'lighting-status-off-needs-base' : 'lighting-status-off') :
    base === none ? 'lighting-status-needs-base' : 'lighting-status-ready');
  const tone = $derived(owed || connectionProblem ? 'caution' : 'info');
  // Every code the core can send has a plain sentence (ADR 0003): no raw code reaches the user.
  const reasonText = (code: string): string => t(lightingReasonKey(code));
  const loadKey = $derived(lightingLoadKey(lastLoad));

  function set(field: string, value: string): void {
    void patch(snapshot, field, { op: 'override', value });
  }

  function captureName(): string {
    for (let number = 1; ; number += 1) {
      const name = t('lighting-capture-name', { number });
      if (!profiles.includes(name)) return name;
    }
  }

  // Ask OpenRGB once when the page opens.
  onMount(() => { void action(snapshot, 'lighting.refresh'); });

  // Only a capture started from this page visit may fill in the base profile. A result kept from
  // an earlier visit is never reused, so reopening the page writes nothing. The core numbers each
  // capture, so only a result numbered after the click answers it, even when an earlier attempt
  // had the same name and the same error.
  let requested = $state<{ name: string; after: number }>();
  function startCapture(): void {
    const name = captureName();
    requested = { name, after: captureSeq };
    void action(snapshot, 'lighting.capture', { name }).then((result) => {
      if (result !== 'applied') requested = undefined;
    });
  }
  $effect(() => {
    if (requested === undefined || captureSeq <= requested.after || capture?.name !== requested.name) return;
    if (capture.error) { requested = undefined; return; }
    if (profiles.includes(requested.name) && !busy) {
      const name = requested.name;
      requested = undefined;
      if (base === none) set('base_profile', name);
    }
  });
  const captureReason = $derived(capture?.error ? reasonText(capture.error) : '');
</script>

{#snippet retryButton()}
  <Button disabled={disabled} onclick={() => { void action(snapshot, 'lighting.retry'); }}>
    {t('lighting-retry')}
  </Button>
{/snippet}

<InfoBar {tone} title={t(statusKey)} message={t(owed ? 'lighting-status-restore-owed-detail' : `${statusKey}-detail`)}
  action={owed ? retryButton : undefined} />

<SettingsCard title={t('lighting-enable')} description={t('lighting-enable-description')}>
  {#snippet icon()}<span class="pt-card-glyph">&#xE82F;</span>{/snippet}
  <ToggleSwitch checked={enabled} label={t('lighting-enable')} onLabel={t('ui-on')} offLabel={t('ui-off')}
    disabled={disabled || (!enabled && base === none)}
    onRequestChange={(value) => { void patch(snapshot, 'enabled', { op: 'override', value }); }} />
</SettingsCard>

<SettingsCard title={t('lighting-base')} description={t('lighting-base-description')}>
  <Select hideLabel label={t('lighting-base')} value={base} options={choose} disabled={disabled || enabled}
    reserveLabels={[t('lighting-capture-name', { number: 99 })]}
    onRequestChange={(value) => set('base_profile', value)} />
</SettingsCard>

<SettingsCard title={t('lighting-capture')}
  description={capture?.name ? (capture.error ? t('lighting-capture-failed', { reason: captureReason })
    : t('lighting-capture-done', { name: capture.name })) : t('lighting-capture-description')}>
  <Button disabled={disabled || !reachable || requested !== undefined}
    onclick={startCapture}>
    {t('lighting-capture-action')}
  </Button>
</SettingsCard>

<SettingsCard title={t('lighting-display-off')} description={t('lighting-display-off-description')}>
  <Select hideLabel label={t('lighting-display-off')} value={displayOff} options={rule} disabled={disabled}
    reserveLabels={[t('lighting-capture-name', { number: 99 })]}
    onRequestChange={(value) => set('display_off_profile', value)} />
</SettingsCard>

<SettingsCard title={t('lighting-state')}
  description={t(loadKey, { reason: reasonText(lastLoad ?? '') })} />

<SettingsCard title={t('lighting-refresh')} description={t('lighting-refresh-description')}>
  <Button disabled={disabled} onclick={() => { void action(snapshot, 'lighting.refresh'); }}>
    {t('lighting-refresh-action')}
  </Button>
</SettingsCard>

<p class="note">{t('lighting-sdk-note')}</p>

<style>
  .note {
    margin-block: var(--space-4) 0;
    color: var(--text-secondary);
  }
</style>
