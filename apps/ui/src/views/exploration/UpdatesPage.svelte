<script lang="ts">
  import Button from '../../components/Button.svelte';
  import Dialog from '../../components/Dialog.svelte';
  import RadioGroup from '../../components/RadioGroup.svelte';
  import Select from '../../components/Select.svelte';
  import SettingsCard from '../../components/SettingsCard.svelte';
  import SettingsExpander from '../../components/SettingsExpander.svelte';
  import { formatUtcDate, t } from '../../i18n.svelte';
  import { buildFor, channels, isDowngrade, modes, phases, retainedBuilds, useUpdates } from './update-session';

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
  let expanded = $state(false);
  let target = $state<ReturnType<typeof buildFor>>();
  let trigger: HTMLElement | undefined;

  function buildCopy(build: NonNullable<typeof target>, includeTime = false) {
    return { version: build.version, label: build.label, published: formatUtcDate(build.published, includeTime) };
  }

  function review(build: NonNullable<typeof target>): void {
    trigger = document.activeElement instanceof HTMLElement ? document.activeElement : undefined;
    target = build;
  }

  function close(reason: 'close' | 'escape' | 'primary'): void {
    const selected = target;
    target = undefined;
    if (reason === 'primary' && selected && !disabled) void updates.install(selected);
    if (trigger?.checkVisibility()) trigger.focus();
  }
</script>

<SettingsCard title={t('exploration-updates-installed')} description={t('exploration-updates-build', buildCopy(installed))}>
  {#snippet icon()}<span class="pt-card-glyph">&#xE946;</span>{/snippet}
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
<SettingsCard title={t('exploration-updates-channel')} description={t('exploration-updates-channel-description')}>
  {#snippet children(_, descriptionId)}
    <Select label={t('exploration-updates-channel')} hideLabel describedBy={descriptionId}
      value={$updates.channel} options={channelOptions} {disabled}
      onRequestChange={(channel) => updates.setChannel(channel as typeof $updates.channel)} />
  {/snippet}
</SettingsCard>

<SettingsCard title={t('exploration-updates-previous')} description={previous
  ? t('exploration-updates-build', buildCopy(previous)) : t('exploration-updates-no-previous')}>
  {#snippet children()}
    <Button {disabled} aria-disabled={!previous || undefined}
      onclick={() => { if (!disabled && previous) review(previous); }}>{t('exploration-updates-revert')}</Button>
  {/snippet}
</SettingsCard>

{#if $updates.channel === 'dev'}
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
{:else}
<SettingsCard title={t('exploration-updates-retained')} description={t('exploration-updates-retained-stable')} />
{/if}

<Dialog open={!!target} title={t('exploration-updates-confirm-title')} closeLabel={t('exploration-updates-cancel')}
  primary={target?.canInstall ? { label: t('exploration-updates-install'), disabled } : undefined} onRequestClose={close}>
  {#if target}
    <p>{t('exploration-updates-confirm-body', { current: installed.version, ...buildCopy(target, true) })}</p>
    {#if isDowngrade(installed, target)}
      <p>{t('exploration-updates-downgrade-warning')}</p>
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
