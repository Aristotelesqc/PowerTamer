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

  const competing = $derived(snapshot.observed_context.competing_keep_awake);
  const tools = new Map([
    ['powertoys_awake', 'keep-awake-tool-powertoys'],
    ['process_lasso_keep_awake', 'keep-awake-tool-process-lasso'],
    ['caffeine', 'keep-awake-tool-caffeine'],
  ]);
</script>

<SettingRow {snapshot} {busy} {patch} name="enabled" title={t('keep-awake-enabled')}
  description={t('keep-awake-idle-sleep')} field={{ kind: 'switch', action: 'keepAwake.set_enabled' }} />
<SettingsCard title={t('keep-awake-other-tools')}>
  {#if Array.isArray(competing) && competing.length}
    <ul>
      {#each competing as detection}
        <li>{t('keep-awake-tool-status', {
          tool: t(tools.get(detection?.tool_id) ?? 'keep-awake-tool-other'),
          state: t(detection?.active === true ? 'keep-awake-tool-active' :
            detection?.active === false ? 'keep-awake-tool-inactive' : 'ui-unknown'),
        })}</li>
      {/each}
    </ul>
  {:else}
    <span>{t(Array.isArray(competing) ? 'keep-awake-none-detected' : 'ui-unknown')}</span>
  {/if}
</SettingsCard>

<style>
  ul {
    margin-block: 0;
    padding-inline-start: var(--space-5);
  }
</style>
