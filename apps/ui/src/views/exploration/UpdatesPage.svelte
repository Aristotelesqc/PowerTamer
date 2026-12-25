<script lang="ts">
  import Button from '../../components/Button.svelte';
  import Dialog from '../../components/Dialog.svelte';
  import Icon from '../../components/Icon.svelte';
  import RadioGroup from '../../components/RadioGroup.svelte';
  import Select from '../../components/Select.svelte';
  import SettingsCard from '../../components/SettingsCard.svelte';
  import SettingsExpander from '../../components/SettingsExpander.svelte';
  import ToggleSwitch from '../../components/ToggleSwitch.svelte';
  import { formatUtcDate, t } from '../../i18n.svelte';
  import { buildFor, channels, isDowngrade, latestStable, modes, phases, retainedBuilds, returnStates, useUpdates } from './update-session';

  const updates = useUpdates();
  const installed = $derived(buildFor($updates.installed)!);
  const previous = $derived(buildFor($updates.previous));
  const working = $derived(['checking', 'downloading', 'verifying', 'installing'].includes($updates.phase));
  const disabled = $derived(!$updates.ready || working);
  const modeOptions = $derived(modes.map((mode) => ({
    value: mode, title: t('exploration-updates-' + mode), description: t('exploration-updates-' + mode + '-description'),
  })));
  const channelOptions = $derived(channels.map((channel) => ({
    value: channel, label: t('exploration-updates-channel-' + channel),
  })));
  const retained = $derived(retainedBuilds($updates.channel));
  const blocked = $derived(installed.channel === 'dev' && $updates.leave !== 'available');
  const reasons = returnStates.filter((state) => state !== 'available');
  const returnOptions = $derived(returnStates.map((value) => ({ value, label: t('exploration-updates-return-' + value) })));
  const reasonId = $props.id();
  let expanded = $state(false);
  let target = $state<ReturnType<typeof buildFor>>();
  let developerOpen = $state(false);
  // Kept after closing so the dialog text does not change while it fades out.
  let developerKind = $state<'enable' | 'disable'>('enable');
  let trigger: HTMLElement | undefined;
  const stableTarget = latestStable();

  function buildCopy(build: NonNullable<typeof target>, includeTime = false) {
    return { channel: t('exploration-updates-channel-' + build.channel), version: build.version, label: build.label, published: formatUtcDate(build.published, includeTime) };
  }

  function review(build: NonNullable<typeof target>): void {
    trigger = document.activeElement instanceof HTMLElement ? document.activeElement : undefined;
    target = build;
  }

  function requestDeveloper(requested: boolean): void {
    trigger = document.activeElement instanceof HTMLElement ? document.activeElement : undefined;
    // On Stable, turning it off only hides the controls (ADR 0027 §4); on Dev it is a switch.
    if (!requested && installed.channel !== 'dev') {
      void updates.setDeveloper(false);
      return;
    }
    developerKind = requested ? 'enable' : 'disable';
    developerOpen = true;
  }

  function closeDeveloper(reason: 'close' | 'escape' | 'primary'): void {
    developerOpen = false;
    if (reason === 'primary' && !disabled) {
      if (developerKind === 'enable') void updates.setDeveloper(true);
      else void updates.leaveDev();
    }
    if (trigger?.checkVisibility()) trigger.focus();
  }

  function close(reason: 'close' | 'escape' | 'primary'): void {
    const selected = target;
    target = undefined;
    if (reason === 'primary' && selected && !disabled) void updates.install(selected);
    if (trigger?.checkVisibility()) trigger.focus();
  }
</script>

<SettingsCard title={t('exploration-updates-installed')} description={t('exploration-updates-build', buildCopy(installed))}>
  {#snippet icon()}<Icon name="info-outline" />{/snippet}
</SettingsCard>

<SettingsCard title={t('exploration-updates-status')} variant="stacked">
  {#snippet children()}
    <div class="status-line">
      <div class="status" role="status">
        {#each phases as phase (phase)}
          <span aria-hidden={$updates.phase !== phase}>{t('exploration-updates-phase-' + phase)}</span>
        {/each}
      </div>
      <div class="actions">
        <Button {disabled} onclick={updates.check}>{t('exploration-updates-check')}</Button>
        <Button variant="accent" aria-disabled={disabled || !$updates.target || undefined}
          onclick={() => {
            if (!disabled && $updates.target) review($updates.target);
          }}>{t('exploration-updates-review')}</Button>
      </div>
    </div>
  {/snippet}
</SettingsCard>

<RadioGroup title={t('exploration-updates-mode')} value={$updates.mode} options={modeOptions} {disabled}
  onRequestChange={(mode) => updates.setMode(mode as typeof $updates.mode)} />
<SettingsCard title={t('exploration-updates-previous')} description={previous
  ? t('exploration-updates-build', buildCopy(previous)) : t('exploration-updates-no-previous')}>
  {#snippet children()}
    <Button {disabled} aria-disabled={!previous || undefined}
      onclick={() => { if (!disabled && previous) review(previous); }}>{t('exploration-updates-revert')}</Button>
  {/snippet}
</SettingsCard>

<div class="developer">
  <SettingsCard title={t('exploration-updates-developer')} description={t('exploration-updates-developer-description')}>
    {#snippet children(titleId, descriptionId)}
      <ToggleSwitch labelledBy={titleId} describedBy={descriptionId + ' ' + reasonId} checked={$updates.developer}
        disabled={disabled || blocked} onLabel={t('ui-on')} offLabel={t('ui-off')} onRequestChange={requestDeveloper} />
    {/snippet}
  </SettingsCard>
  <!-- Every reason shares one cell, so the reserved height never changes (ADR 0027 §5). -->
  <p class="reason" id={reasonId}>
    {#each reasons as state (state)}
      <span aria-hidden={!blocked || $updates.leave !== state}>{t('exploration-updates-unavailable-' + state)}</span>
    {/each}
  </p>
</div>

<SettingsCard title={t('exploration-updates-return')} description={t('exploration-updates-return-description')}>
  {#snippet children(_, descriptionId)}
    <Select label={t('exploration-updates-return')} hideLabel describedBy={descriptionId}
      value={$updates.leave} options={returnOptions} {disabled}
      onRequestChange={(state) => updates.simulateReturn(state as typeof $updates.leave)} />
  {/snippet}
</SettingsCard>

{#if $updates.developer}
<SettingsCard title={t('exploration-updates-channel')} description={t('exploration-updates-channel-description')}>
  {#snippet children(_, descriptionId)}
    <Select label={t('exploration-updates-channel')} hideLabel describedBy={descriptionId}
      value={$updates.channel} options={channelOptions} {disabled}
      onRequestChange={(channel) => updates.setChannel(channel as typeof $updates.channel)} />
  {/snippet}
</SettingsCard>

<SettingsExpander title={t('exploration-updates-retained')} description={t('exploration-updates-retained-description')}
  {expanded} onRequestExpanded={(value) => { expanded = value; }}>
  <ul class="history">
    {#each retained as build (build.version)}
      <li>
        <span>{t('exploration-updates-build', buildCopy(build))}</span>
        {#if !build.canInstall}
          <small>{t(build.incompatible ? 'exploration-updates-phase-incompatible' : 'exploration-updates-phase-unavailable')}</small>
        {/if}
        <Button disabled={disabled || !build.canInstall || build.version === installed.version}
          aria-label={t('exploration-updates-review-version', { version: build.version })}
          onclick={() => review(build)}>{t('exploration-updates-review')}</Button>
      </li>
    {/each}
  </ul>
</SettingsExpander>
{/if}

<Dialog open={developerOpen}
  title={t(developerKind === 'disable' ? 'exploration-updates-developer-disable-title' : 'exploration-updates-developer-enable-title')}
  closeLabel={t('exploration-updates-cancel')}
  primary={{ label: t(developerKind === 'disable' ? 'exploration-updates-developer-disable' : 'exploration-updates-developer-enable'), disabled: disabled || (developerKind === 'disable' && blocked) }}
  onRequestClose={closeDeveloper}>
  {#if developerKind === 'disable'}
    <p>{t('exploration-updates-developer-disable-body', { current: installed.version, ...buildCopy(stableTarget, true) })}</p>
  {:else}
    <p>{t('exploration-updates-developer-enable-body')}</p>
  {/if}
</Dialog>

<Dialog open={!!target} title={t('exploration-updates-confirm-title')} closeLabel={t('exploration-updates-cancel')}
  primary={target?.canInstall ? { label: t('exploration-updates-install'), disabled } : undefined} onRequestClose={close}>
  {#if target}
    <p>{t('exploration-updates-confirm-body', { current: installed.version, ...buildCopy(target, true) })}</p>
    {#if isDowngrade(installed, target)}
      <p>{t('exploration-updates-downgrade-warning')}</p>
    {/if}
    {#if target.lacksDeveloperMode}
      <p>{t('exploration-updates-no-interface-warning')}</p>
    {/if}
    {#if !target.canInstall}
      <p>{t(target.incompatible ? 'exploration-updates-phase-incompatible' : 'exploration-updates-phase-unavailable')}</p>
    {/if}
  {/if}
</Dialog>

<style>
  .status-line {
    display: grid;
    gap: var(--space-2);
  }

  .status {
    display: grid;
    color: var(--text-secondary);
  }

  .status span {
    grid-area: 1 / 1;
  }

  .status span[aria-hidden="true"] {
    visibility: hidden;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .developer {
    display: grid;
    gap: var(--space-1);
  }

  .reason {
    display: grid;
    margin: 0;
    padding-inline: var(--space-4);
    color: var(--text-secondary);
  }

  .reason span {
    grid-area: 1 / 1;
  }

  .reason span[aria-hidden="true"] {
    visibility: hidden;
  }

  .history {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-4);
    margin: 0;
    list-style: none;
  }

  .history li {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-2);
  }
</style>
