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
</script>

<SettingRow {snapshot} {busy} {patch} name="locale" title={t('general-language')}
  field={{ kind: 'language', action: 'general.set_locale' }} />
{#if typeof snapshot.desired_settings.values.tray_icon_enabled?.value === 'boolean' &&
    snapshot.actions.some(({ action_id }) => action_id === 'general.set_tray_enabled')}
  <SettingRow {snapshot} {busy} {patch} name="tray_icon_enabled" title={t('general-tray-icon')}
    field={{ kind: 'switch', action: 'general.set_tray_enabled' }} />
{/if}
<SettingsCard title={t('general-startup')} description={t('general-startup-unavailable')} />
