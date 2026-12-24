<script lang="ts">
  import { onMount } from 'svelte';
  import Button from '../components/Button.svelte';
  import Icon from '../components/Icon.svelte';
  import InfoBar from '../components/InfoBar.svelte';
  import Select from '../components/Select.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import ToggleSwitch from '../components/ToggleSwitch.svelte';
  import { t } from '../i18n.svelte';
  import type { PatchSetting, RunAction, SectionSnapshot } from '../section-client';
  import { lightingLoadKey, lightingReasonKey, plainText } from './lighting-presentation';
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
  const listed = $derived(Array.isArray(context.profiles));
  const profiles = $derived(Array.isArray(context.profiles)
    ? context.profiles.filter((name): name is string => typeof name === 'string') : []);
  const lastLoad = $derived(typeof context.last_load === 'string' ? context.last_load : undefined);
  const active = $derived(typeof context.active_profile === 'string' ? context.active_profile : undefined);
  const owed = $derived(context.restore_owed === true);
  // Only the session shown on this PC's screen sends, and only once the displays are known to be
  // on (ADR 0032 §4, §6). An unknown session cannot send requests.
  const onConsole = $derived(context.console === true);
  const displays = $derived(typeof context.displays === 'string' ? context.displays : 'on');
  const canRetry = $derived(onConsole && displays === 'on');
  const capture = $derived(context.last_capture && typeof context.last_capture === 'object'
    ? context.last_capture as { seq?: number; name?: string; error?: string | null } : undefined);
  const captureSeq = $derived(typeof capture?.seq === 'number' ? capture.seq : 0);
  const first = $derived(snapshot.desired_settings.values.enabled);
  const statusId = $props.id();
  const locked = $derived(first ? readOnlyReason(snapshot, first) : 'ui-section-missing');
  // Native `disabled` only for real unavailability: a control that becomes disabled while it has
  // focus drops keyboard focus to the page, so a pending change only blocks the next request.
  const unavailable = $derived(locked !== undefined);
  const blocked = $derived(busy || unavailable);

  // A chosen name that OpenRGB no longer lists stays selectable so that nothing changes silently,
  // and is marked as missing once the list is known (ADR 0032 §2).
  const known = (name: string) => name === none || profiles.includes(name);
  const withCurrent = (name: string) => (known(name) ? profiles : [...profiles, name]);
  const option = (name: string) => ({
    value: name,
    label: listed && !profiles.includes(name) ? t('lighting-profile-missing', { name }) : name,
  });
  const choose = $derived([{ value: none, label: t('lighting-choose') }, ...withCurrent(base).map(option)]);
  const rule = $derived([{ value: none, label: t('lighting-do-nothing') }, ...withCurrent(displayOff).map(option)]);
  const reserve = $derived([t('lighting-capture-name', { number: 99 }),
    t('lighting-profile-missing', { name: t('lighting-capture-name', { number: 99 }) })]);

  // Quiet when normal (DESIGN.md Page Organization 2): the notice shows only an exception. A
  // connection problem shows even before the integration is switched on, because the profile
  // list and Capture depend on it.
  const connectionProblem = $derived(!reachable && server !== 'unknown');
  const statusKey = $derived(owed ? 'lighting-status-restore-owed'
    : !onConsole ? 'lighting-status-background'
    : connectionProblem ? `lighting-status-${server}`
    : base === none ? (enabled ? 'lighting-status-needs-base' : 'lighting-status-off-needs-base')
    : enabled && displayOff === none ? 'lighting-status-no-rule' : undefined);
  const statusDetail = $derived(statusKey !== 'lighting-status-restore-owed' ? `${statusKey}-detail`
    : !onConsole ? 'lighting-status-restore-owed-background-detail'
    : displays !== 'on' ? 'lighting-status-restore-owed-waiting-detail' : 'lighting-status-restore-owed-detail');
  const tone = $derived(owed || connectionProblem ? 'caution' : 'info');
  // Every code the core can send has a plain sentence (ADR 0003): no raw code reaches the user.
  const reasonText = (code: string): string => t(lightingReasonKey(code));
  const loadKey = $derived(lightingLoadKey(lastLoad, active !== undefined));

  function set(field: string, value: string): void {
    if (blocked) return;
    void patch(snapshot, field, { op: 'override', value });
  }

  function run(id: string): void {
    if (onConsole && !blocked) void action(snapshot, id);
  }

  function captureName(): string {
    for (let number = 1; ; number += 1) {
      const name = plainText(t('lighting-capture-name', { number }));
      if (!profiles.includes(name)) return name;
    }
  }

  // Ask OpenRGB once when the page opens.
  onMount(() => { if (onConsole) void action(snapshot, 'lighting.refresh'); });

  // Only a capture started from this page visit may fill in the base profile. A result kept from
  // an earlier visit is never reused, so reopening the page writes nothing. The core numbers each
  // capture, so only a result numbered after the click answers it, even when an earlier attempt
  // had the same name and the same error.
  let requested = $state<{ name: string; after: number }>();
  // Announced once, for the capture started from this visit: a card description is not live.
  let captureMessage = $state('');
  const canCapture = $derived(onConsole && !blocked && reachable && requested === undefined);
  function startCapture(): void {
    if (!canCapture) return;
    const name = captureName();
    requested = { name, after: captureSeq };
    captureMessage = '';
    void action(snapshot, 'lighting.capture', { name }).then((result) => {
      // A refused request shows the section notice; nothing was sent.
      if (result !== 'applied') requested = undefined;
    });
  }
  $effect(() => {
    if (requested === undefined || captureSeq <= requested.after || capture?.name !== requested.name) return;
    if (capture.error) {
      captureMessage = t('lighting-capture-failed', { reason: reasonText(capture.error) });
      requested = undefined;
      return;
    }
    if (profiles.includes(requested.name) && !busy) {
      const name = requested.name;
      requested = undefined;
      captureMessage = t('lighting-capture-done', { name });
      if (base === none) set('base_profile', name);
    }
  });
  const captureDescription = $derived(capture?.name ? (capture.error
    ? t('lighting-capture-failed', { reason: reasonText(capture.error) })
    : t('lighting-capture-done', { name: capture.name }))
    : server === 'unknown' ? t('lighting-capture-needs-server') : t('lighting-capture-description'));
</script>

{#snippet retryButton()}
  <Button aria-disabled={blocked || !canRetry || undefined} aria-describedby={`${statusId}-message`}
    onclick={() => { if (canRetry) run('lighting.retry'); }}>
    {t('lighting-retry')}
  </Button>
{/snippet}

{#if statusKey}
  <InfoBar {tone} title={t(statusKey)} message={t(statusDetail)} messageId={`${statusId}-message`}
    action={owed ? retryButton : undefined} />
{/if}

<h2>{t('lighting-group-rules')}</h2>
<SettingsCard title={t('lighting-enable')} description={t('lighting-enable-description')}>
  {#snippet icon()}<Icon name="lightbulb" />{/snippet}
  {#snippet children(titleId, descriptionId)}
    <ToggleSwitch checked={enabled} {busy} labelledBy={titleId} describedBy={descriptionId}
      onLabel={t('ui-on')} offLabel={t('ui-off')} disabled={unavailable || (!enabled && base === none)}
      onRequestChange={(value) => { if (!blocked) void patch(snapshot, 'enabled', { op: 'override', value }); }} />
  {/snippet}
</SettingsCard>

<SettingsCard title={t('lighting-base')}
  description={t(enabled ? 'lighting-base-description-locked' : 'lighting-base-description')}>
  {#snippet children(_titleId, descriptionId)}
    <Select hideLabel label={t('lighting-base')} describedBy={descriptionId} value={base} options={choose}
      disabled={unavailable || enabled} reserveLabels={reserve}
      onRequestChange={(value) => set('base_profile', value)} />
  {/snippet}
</SettingsCard>

<SettingsCard title={t('lighting-display-off')} description={t('lighting-display-off-description')}>
  {#snippet children(_titleId, descriptionId)}
    <Select hideLabel label={t('lighting-display-off')} describedBy={descriptionId} value={displayOff}
      options={rule} disabled={unavailable} reserveLabels={reserve}
      onRequestChange={(value) => set('display_off_profile', value)} />
  {/snippet}
</SettingsCard>

<h2>{t('lighting-group-openrgb')}</h2>
<SettingsCard title={t('lighting-capture')} description={captureDescription}>
  {#snippet children(_titleId, descriptionId)}
    <Button aria-describedby={descriptionId} aria-disabled={!canCapture || undefined}
      disabled={unavailable || !onConsole} onclick={startCapture}>
      {t('lighting-capture-action')}
    </Button>
  {/snippet}
</SettingsCard>

{#if lastLoad !== undefined}
  <SettingsCard title={t('lighting-state')}
    description={t(loadKey, { reason: reasonText(lastLoad), active: active ?? '' })} />
{/if}

<SettingsCard title={t('lighting-refresh')} description={t('lighting-refresh-description')}>
  {#snippet children(_titleId, descriptionId)}
    <Button aria-describedby={descriptionId} aria-disabled={busy || undefined} disabled={unavailable || !onConsole}
      onclick={() => run('lighting.refresh')}>
      {t('lighting-refresh-action')}
    </Button>
  {/snippet}
</SettingsCard>

<div class="u-sr-only" role="status" aria-live="polite" aria-atomic="true">{captureMessage}</div>

<p class="note">{t('lighting-sdk-note')}</p>

<style>
  /* Margin 1,30,0,6 of SettingsSectionHeaderTextBlockStyle, less the 4 px gap of the .rows grid. */
  h2 {
    margin-block: calc(var(--section-heading-space-before) - var(--space-1))
      calc(var(--section-heading-space-after) - var(--space-1));
    margin-inline-start: var(--section-heading-inset);
    font-size: var(--text-size-body);
    font-weight: var(--weight-semibold);
  }

  .note {
    margin-block: var(--space-4) 0;
    color: var(--text-secondary);
  }
</style>
