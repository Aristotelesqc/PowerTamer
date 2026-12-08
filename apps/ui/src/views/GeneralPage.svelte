<script lang="ts">
  import SettingsCard from '../components/SettingsCard.svelte';
  import { t } from '../i18n.svelte';
  import type { PatchSetting, SectionSnapshot } from '../section-client';
  import SettingRow from './SettingRow.svelte';

  let { snapshot, busy, patch }: {
    snapshot: SectionSnapshot;
    busy: boolean;
    patch: PatchSetting;
  } = $props();
  const trayAction = $derived(snapshot.actions.find(({ action_id }) => action_id === 'general.set_tray_enabled'));
</script>

<SettingRow {snapshot} {busy} {patch} name="locale" title={t('general-language')}
  description={snapshot.observed_context.locale_scope === 'all_surfaces' ? t('general-language-all-surfaces') : undefined}
  field={{ kind: 'language', action: 'general.set_locale' }} />
{#if trayAction?.unavailable_reason === 'tray_visibility_unimplemented'}
  <SettingsCard title={t('general-tray-icon')} description={t('ui-reason-tray-visibility-unimplemented')} />
{:else if trayAction && typeof snapshot.desired_settings.values.tray_icon_enabled?.value === 'boolean'}
  <SettingRow {snapshot} {busy} {patch} name="tray_icon_enabled" title={t('general-tray-icon')}
    field={{ kind: 'switch', action: 'general.set_tray_enabled' }} />
{/if}
<SettingsCard title={t('general-startup')} description={t('general-startup-unavailable')} />
