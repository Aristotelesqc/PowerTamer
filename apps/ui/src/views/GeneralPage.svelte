<script lang="ts">
  import SettingsCard from '../components/SettingsCard.svelte';
  import { t } from '../i18n.svelte';
  import type { Patch, SectionSnapshot } from '../section-client';
  import SettingRow from './SettingRow.svelte';

  let { snapshot, busy, patch }: {
    snapshot: SectionSnapshot;
    busy: boolean;
    patch: (snapshot: SectionSnapshot, name: string, operation: Patch) => Promise<void>;
  } = $props();
</script>

<SettingRow {snapshot} {busy} {patch} name="locale" title={t('general-language')}
  field={{ kind: 'language', action: 'general.set_locale' }} />
<SettingsCard title={t('general-startup')} description={t('general-startup-unavailable')} />
