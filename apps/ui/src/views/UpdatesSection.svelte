<script lang="ts">
  import RadioGroup from '../components/RadioGroup.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import { formatNumber, formatUtcDate, t } from '../i18n.svelte';
  import type { PatchSetting, SectionSnapshot } from '../section-client';
  import { readOnlyReason } from './section-presentation';
  import { updateModes, updatesStatus, type Message, type UpdatesContext } from './updates-presentation';

  let { snapshot, context, busy, patch }: {
    snapshot: SectionSnapshot;
    context: UpdatesContext;
    busy: boolean;
    patch: PatchSetting;
  } = $props();
  const modeSetting = $derived(snapshot.desired_settings.values.update_mode);
  const status = $derived(updatesStatus(context, typeof modeSetting?.value === 'string' ? modeSetting.value : undefined));
  // The mode only changes something once the updater can act on this build.
  const showMode = $derived(context.unavailable_reason === null && !!modeSetting);
  const modeReason = $derived(modeSetting ? readOnlyReason(snapshot, modeSetting, 'updates.set_mode') : undefined);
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
  <SettingsCard title={format(status.title)} description={status.detail && format(status.detail)}>
    {#snippet icon()}<span class="pt-card-glyph">&#xE895;</span>{/snippet}
  </SettingsCard>
</div>
<!-- Announce only the headline, so a download in progress does not re-read the whole card. -->
<div class="u-sr-only" role="status" aria-live="polite" aria-atomic="true">{format(status.title)}</div>
{#if showMode}
  <div class="mode" data-setting="update_mode" tabindex="-1">
    <RadioGroup title={t('general-updates-mode')} description={modeReason && t(modeReason)}
      value={mode} options={modeOptions} disabled={!!modeReason} {busy}
      onRequestChange={async (value) => {
        if (modeReason) return;
        // Ask me is the default: inherit it so Restore defaults has nothing left to restore.
        await patch(snapshot, 'update_mode', value === 'ask' ? { op: 'inherit' } : { op: 'override', value });
      }} />
  </div>
{/if}

<style>
  .status {
    display: grid;
  }

  .mode {
    padding-inline: var(--space-4);
    padding-block: var(--space-1);
  }
</style>
