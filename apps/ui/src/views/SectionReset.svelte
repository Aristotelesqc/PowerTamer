<script lang="ts">
  import Button from '../components/Button.svelte';
  import Dialog from '../components/Dialog.svelte';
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
  let button = $state<HTMLButtonElement>();

  $effect(() => {
    if (unavailable) confirming = false;
  });

  async function close(outcome: 'close' | 'escape' | 'primary'): Promise<void> {
    confirming = false;
    if (outcome === 'primary' && !unavailable) {
      const patches = Object.fromEntries(restorable.flatMap(({ changed }) =>
        changed.map((field) => [field, { op: 'inherit' as const }])));
      await patchMany(snapshot, patches);
    }
    if (button?.checkVisibility()) button.focus();
  }
</script>

<SettingsCard title={t('ui-section-reset-title')}
  description={t(restorable.length === 0 && snapshot.capability.write_role === 'authorized_writer'
    ? 'ui-section-reset-none' : 'ui-section-reset-description')}>
  {#snippet icon()}<span class="pt-card-glyph">&#xE777;</span>{/snippet}
  {#snippet children()}
    <Button bind:element={button} aria-disabled={unavailable || undefined}
      onclick={() => { if (!unavailable) confirming = true; }}>
      {t('ui-section-reset-action')}
    </Button>
  {/snippet}
</SettingsCard>

<Dialog open={confirming} title={t('ui-section-reset-confirm-title')} closeLabel={t('ui-section-reset-cancel')}
  primary={{ label: t('ui-section-reset-action'), disabled: unavailable }} onRequestClose={close}>
  <p>{t('ui-section-reset-confirm')}</p>
  <ul>
    {#each restorable as { item } (item.title)}
      <li>{item.title}{#if item.note?.(snapshot)}{' — '}{item.note(snapshot)}{/if}</li>
    {/each}
  </ul>
</Dialog>
