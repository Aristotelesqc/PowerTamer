<script lang="ts">
  import SettingsCard from '../components/SettingsCard.svelte';
  import { t } from '../i18n.svelte';
  import type { PatchSetting, SectionSnapshot } from '../section-client';
  import SettingRow from './SettingRow.svelte';
  import { codedKey, detectionSourceKeys, freshnessKeys, keepAwakeActiveKey } from './section-presentation';

  let { snapshot, busy, patch }: {
    snapshot: SectionSnapshot;
    busy: boolean;
    patch: PatchSetting;
  } = $props();

  const context = $derived(snapshot.observed_context);
  const competing = $derived(context.competing_keep_awake);
  const tools = new Map([
    ['powertoys_awake', 'keep-awake-tool-powertoys'],
    ['process_lasso_keep_awake', 'keep-awake-tool-process-lasso'],
    ['caffeine', 'keep-awake-tool-caffeine'],
  ]);
</script>

<SettingRow {snapshot} {busy} {patch} name="enabled" title={t('keep-awake-enabled')}
  description={t('keep-awake-idle-sleep')} field={{ kind: 'switch', action: 'keepAwake.set_enabled' }} />
<SettingsCard title={t('keep-awake-session')}>
  <ul>
    <li>{t('keep-awake-session-intent', { state: t(context.session_enabled === true ? 'ui-on' :
      context.session_enabled === false ? 'ui-off' : 'ui-unknown') })}</li>
    <li>{t('keep-awake-windows-request', { state: t(keepAwakeActiveKey(context.active)) })}</li>
    {#if context.apply_pending === true}<li>{t('keep-awake-apply-pending')}</li>{/if}
    {#if typeof context.apply_error === 'string'}<li>{t('keep-awake-apply-error')}</li>{/if}
    {#if typeof context.reason_error === 'string'}<li>{t('keep-awake-reason-error')}</li>{/if}
  </ul>
</SettingsCard>
<SettingsCard title={t('keep-awake-other-tools')}>
  {#if Array.isArray(competing) && competing.length}
    <ul>
      {#each competing as detection (detection.tool_id)}
        <li>
          {t('keep-awake-tool-status', {
            tool: t(tools.get(detection.tool_id) ?? 'keep-awake-tool-other'),
            state: t(keepAwakeActiveKey(detection.active)),
          })}
          {#if 'detection_source' in detection}
            <ul>
              <li>{t('keep-awake-tool-source', { source: t(codedKey(detection.detection_source, detectionSourceKeys)) })}</li>
              {#if detection.process}
                <li>{t('keep-awake-tool-process-freshness', {
                  freshness: t(codedKey(detection.process.freshness, freshnessKeys)),
                })}</li>
              {/if}
              {#if detection.setting}
                <li>{t('keep-awake-tool-config-freshness', {
                  freshness: t(codedKey(detection.setting.freshness, freshnessKeys)),
                })}</li>
              {/if}
            </ul>
          {/if}
        </li>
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
