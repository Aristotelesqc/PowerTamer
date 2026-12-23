<script lang="ts">
  import Button from '../components/Button.svelte';
  import Dialog from '../components/Dialog.svelte';
  import RadioGroup from '../components/RadioGroup.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import { formatNumber, formatUtcDate, t } from '../i18n.svelte';
  import type { RunAction, SectionSnapshot } from '../section-client';
  import { reasonKey } from './section-presentation';
  import { updateModes, updatesStatus, type Message, type UpdateBuild, type UpdatesContext } from './updates-presentation';

  let { snapshot, context, busy, action }: {
    snapshot: SectionSnapshot;
    context: UpdatesContext;
    busy: boolean;
    action: RunAction;
  } = $props();
  const modeSetting = $derived(snapshot.desired_settings.values.update_mode);
  const status = $derived(updatesStatus(context, typeof modeSetting?.value === 'string' ? modeSetting.value : undefined));
  // The mode only changes something once the updater can act on this build.
  const showMode = $derived(context.unavailable_reason === null && !!modeSetting);
  function restriction(actionId: string) {
    const descriptor = snapshot.actions.find((entry) => entry.action_id === actionId);
    return descriptor?.allowed ? undefined : reasonKey(descriptor?.unavailable_reason);
  }

  const checkReason = $derived(restriction('updates.check_now'));
  const installReason = $derived(restriction('updates.install_and_restart'));
  const modeReason = $derived(restriction('updates.set_mode'));
  const showInstall = $derived(context.unavailable_reason === null && !!context.target?.label &&
    (context.phase === 'available' || context.phase === 'staged'));
  const detail = $derived([
    status.detail && format(status.detail),
    context.unavailable_reason === null && checkReason && t(checkReason),
    showInstall && installReason && installReason !== checkReason && t(installReason),
  ].filter(Boolean).join(' '));

  // A later check can replace the staged build. Never transfer consent to a different target.
  let review = $state.raw<{ target: UpdateBuild; download: boolean; epoch: SectionSnapshot['connection_epoch'] }>();
  const changed = $derived(review && (review.epoch !== snapshot.connection_epoch ||
    !showInstall || review.target.version !== context.target?.version ||
    review.target.label !== context.target?.label || review.target.channel !== context.target?.channel));

  function close(reason: 'primary' | 'close' | 'escape') {
    if (reason === 'primary' && review && !changed && !installReason && !busy) {
      void action(snapshot, 'updates.install_and_restart', { target: review.target });
    }
    review = undefined;
  }

  const mode = $derived(updateModes.find((value) => value === modeSetting?.value));
  const modeOptions = $derived(updateModes.map((value) => ({
    value,
    title: t(`general-updates-mode-${value}`),
    description: t(`general-updates-mode-${value}-description`),
  })));

  function format({ key, args }: Message): string {
    if (!args) return t(key);
    return t(key, {
      ...(args.label !== undefined && { label: args.label }),
      ...(args.percent !== undefined && { percent: formatNumber(args.percent, 'percent') }),
      ...(args.checked !== undefined && { checked: formatUtcDate(args.checked, true) }),
    });
  }
</script>

<div class="status" data-update-phase={context.unavailable_reason === null ? context.phase : 'unavailable'}>
  <SettingsCard title={format(status.title)} description={detail || undefined}>
    {#snippet icon()}<span class="pt-card-glyph">&#xE895;</span>{/snippet}
    {#snippet children(_, descriptionId)}
      {#if context.unavailable_reason === null}
        <div class="actions">
          <Button disabled={!!checkReason} aria-disabled={busy || undefined} aria-describedby={descriptionId}
            onclick={() => { if (!busy && !checkReason) void action(snapshot, 'updates.check_now'); }}>
            {t('general-updates-check')}
          </Button>
          {#if showInstall}
            <Button variant="accent" disabled={!!installReason} aria-disabled={busy || undefined}
              aria-describedby={descriptionId} onclick={() => {
                if (!busy && !installReason && context.target) {
                  review = { target: context.target, download: context.phase === 'available', epoch: snapshot.connection_epoch };
                }
              }}>{t('general-updates-install')}</Button>
          {/if}
        </div>
      {/if}
    {/snippet}
  </SettingsCard>
</div>
<!-- Announce only the headline, so a download in progress does not re-read the whole card. -->
<div class="u-sr-only" role="status" aria-live="polite" aria-atomic="true">{format(status.title)}</div>
{#if showMode}
  <div class="mode" data-setting="update_mode" tabindex="-1">
    <RadioGroup title={t('general-updates-mode')} description={modeReason && t(modeReason)}
      value={mode} options={modeOptions} disabled={!!modeReason} {busy}
      onRequestChange={async (value) => {
        if (!busy && !modeReason) await action(snapshot, 'updates.set_mode', { update_mode: value });
      }} />
  </div>
{/if}

<Dialog open={!!review} title={t('general-updates-confirm')} closeLabel={t('general-updates-cancel')}
  primary={{ label: t('general-updates-install'), disabled: busy || !!installReason || !!changed }}
  onRequestClose={close}>
  {#if review}
    <p>{t(review.download ? 'general-updates-confirm-download' : 'general-updates-confirm-detail',
      { label: review.target.label })}</p>
    {#if changed}
      <p role="alert">{t('general-updates-changed')}</p>
    {:else if installReason}
      <p role="alert">{t(installReason)}</p>
    {/if}
  {/if}
</Dialog>

<style>
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .status {
    display: grid;
  }

  .mode {
    padding-inline: var(--space-4);
    padding-block: var(--space-1);
  }
</style>
