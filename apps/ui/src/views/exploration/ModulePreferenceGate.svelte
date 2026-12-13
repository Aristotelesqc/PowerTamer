<script lang="ts">
  import { type Snippet } from 'svelte';
  import SettingsCard from '../../components/SettingsCard.svelte';
  import { explorationSession } from '../../exploration/admission';
  import { observeModulePreference, type ModulePreference } from '../../exploration/module-preferences';
  import { t } from '../../i18n.svelte';

  let { epoch, id, children }: { epoch: string; id: string; children: Snippet } = $props();
  let preference = $state<ModulePreference>();

  $effect(() => {
    const session = explorationSession(epoch);
    const moduleId = id;
    preference = undefined;
    const stop = observeModulePreference(session, moduleId, 'on', (value) => { preference = value; });
    return () => { stop(); session.close(); };
  });
</script>

{#if preference === 'on'}
  {@render children()}
{:else if preference === 'off'}
  <SettingsCard title={t('exploration-module-preference-off')} />
{:else if preference === 'unavailable'}
  <SettingsCard title={t('exploration-module-preference-unavailable')} />
{/if}
