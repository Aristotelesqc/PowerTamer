<script lang="ts">
  import Button from '../components/Button.svelte';
  import Dialog from '../components/Dialog.svelte';
  import Icon from '../components/Icon.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import { t } from '../i18n.svelte';
  import type { PatchSettings, SectionSnapshot } from '../section-client';
  import { readOnlyReason } from './section-presentation';

  // One "Restore defaults" action per settings section, instead of a Reset beside each
  // control. The page lists the settings it shows (one item per control, grouping the
  // fields behind it); only those that this profile overrides and that can be written
  // now are restored, in a single patch, after a confirmation that names them.
  interface Item {
    title: string;
    fields: readonly string[];
    action?: string;
    // Shown in the confirmation when this item is among those restored.
    note?: (snapshot: SectionSnapshot) => string | undefined;
  }

  let { snapshot, busy, patchMany, items }: {
    snapshot: SectionSnapshot;
    busy: boolean;
    patchMany: PatchSettings;
    items: readonly Item[];
  } = $props();

  const baseline = $derived(snapshot.desired_settings.profile_id === 'baseline');
  const restorable = $derived(baseline ? items.flatMap((item) => {
    const changed = item.fields.filter((field) => {
      const setting = snapshot.desired_settings.values[field];
      return setting?.source_profile_id === 'baseline' && !readOnlyReason(snapshot, setting, item.action);
    });
    return changed.length ? [{ item, changed }] : [];
  }) : []);
  const unavailable = $derived(busy || restorable.length === 0);
  let confirming = $state(false);
  // What the dialog shows and the owner confirms; the patch sends exactly this, narrowed
  // to what is still restorable, so a change arriving while the dialog is open is never
  // restored unseen.
  let confirmed = $state.raw<readonly { item: Item; changed: readonly string[] }[]>([]);
  let button = $state<HTMLButtonElement>();

  $effect(() => {
    if (unavailable) confirming = false;
  });

  function open(): void {
    if (unavailable) return;
    confirmed = restorable.map(({ item, changed }) => ({ item, changed: [...changed] }));
    confirming = true;
  }

  async function close(outcome: 'close' | 'escape' | 'primary'): Promise<void> {
    const shown = confirmed;
    confirming = false;
    confirmed = [];
    if (outcome === 'primary' && !unavailable) {
      const current = new Set(restorable.flatMap(({ changed }) => changed));
      const patches = Object.fromEntries(shown.flatMap(({ changed }) =>
        changed.filter((field) => current.has(field)).map((field) => [field, { op: 'inherit' as const }])));
      if (Object.keys(patches).length > 0) await patchMany(snapshot, patches);
    }
    if (button?.checkVisibility()) button.focus();
  }
</script>

<SettingsCard title={t('ui-section-reset-title')}
  description={t(restorable.length === 0 && snapshot.capability.write_role === 'authorized_writer'
    ? 'ui-section-reset-none' : 'ui-section-reset-description')}>
  {#snippet icon()}<Icon name="restore" />{/snippet}
  {#snippet children()}
    <Button bind:element={button} aria-disabled={unavailable || undefined}
      onclick={open}>
      {t('ui-section-reset-action')}
    </Button>
  {/snippet}
</SettingsCard>

<Dialog open={confirming} title={t('ui-section-reset-confirm-title')} closeLabel={t('ui-section-reset-cancel')}
  primary={{ label: t('ui-section-reset-action'), disabled: unavailable }} onRequestClose={close}>
  <p>{t('ui-section-reset-confirm')}</p>
  <ul>
    {#each confirmed as { item } (item.fields.join())}
      <li>{item.title}{#if item.note?.(snapshot)}{' — '}{item.note(snapshot)}{/if}</li>
    {/each}
  </ul>
</Dialog>
