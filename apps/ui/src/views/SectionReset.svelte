<script lang="ts">
  import Button from '../components/Button.svelte';
  import Dialog from '../components/Dialog.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import { t } from '../i18n.svelte';
  import type { PatchSettings, SectionSnapshot } from '../section-client';

  // One "Restore defaults" action per settings section, instead of a Reset beside each
  // control. It returns every value this profile overrides to its inherited default in
  // a single patch, after confirmation.
  let { snapshot, busy, patchMany }: {
    snapshot: SectionSnapshot;
    busy: boolean;
    patchMany: PatchSettings;
  } = $props();

  const overridden = $derived(snapshot.desired_settings.profile_id === 'baseline'
    ? Object.entries(snapshot.desired_settings.values)
      .filter(([, setting]) => setting?.source_profile_id === 'baseline')
      .map(([field]) => field)
    : []);
  const writable = $derived(snapshot.capability.write_role === 'authorized_writer');
  const unavailable = $derived(busy || !writable || overridden.length === 0);
  let confirming = $state(false);
  let button = $state<HTMLButtonElement>();

  $effect(() => {
    if (busy || !writable) confirming = false;
  });

  async function close(outcome: 'close' | 'escape' | 'primary'): Promise<void> {
    confirming = false;
    if (outcome === 'primary' && !unavailable) {
      await patchMany(snapshot, Object.fromEntries(overridden.map((field) => [field, { op: 'inherit' as const }])));
    }
    if (button?.checkVisibility()) button.focus();
  }
</script>

<SettingsCard title={t('ui-section-reset-title')}
  description={t(writable && overridden.length === 0 ? 'ui-section-reset-none' : 'ui-section-reset-description')}>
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
  {#if overridden.includes('locale')}<p>{t('ui-section-reset-confirm-language')}</p>{/if}
</Dialog>
