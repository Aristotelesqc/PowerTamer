<script lang="ts">
  import InfoBar from '../components/InfoBar.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import SettingsExpander from '../components/SettingsExpander.svelte';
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
  const request = $derived(context.active === true ? 'keep-awake-request-active' :
    context.active === false ? 'keep-awake-request-inactive' : 'keep-awake-request-unknown');
  const competing = $derived(context.competing_keep_awake);
  const tools = new Map([
    ['powertoys_awake', 'keep-awake-tool-powertoys'],
    ['process_lasso_keep_awake', 'keep-awake-tool-process-lasso'],
    ['caffeine', 'keep-awake-tool-caffeine'],
  ]);
  let expanded = $state(false);
</script>

<SettingsCard title={t('keep-awake-session')} description={t(request)} variant="stacked">
  {#snippet icon()}<span class="pt-card-glyph">&#xEC32;</span>{/snippet}
  <ul aria-live="polite" aria-atomic="true">
    <li>{t('keep-awake-windows-request', { state: t(keepAwakeActiveKey(context.active)) })}</li>
    <li>{t('keep-awake-session-intent', { state: t(context.session_enabled === true ? 'ui-on' :
      context.session_enabled === false ? 'ui-off' : 'ui-unknown') })}</li>
  </ul>
</SettingsCard>

{#if context.apply_pending === true}
  <InfoBar title={t('keep-awake-request-pending')} message={t('keep-awake-apply-pending')} />
{/if}
{#if typeof context.apply_error === 'string'}
  <InfoBar tone="caution" title={t('keep-awake-request-problem')} message={t('keep-awake-apply-error')} />
{/if}
{#if typeof context.reason_error === 'string'}
  <InfoBar tone="caution" title={t('keep-awake-reason-problem')} message={t('keep-awake-reason-error')} />
{/if}

<SettingRow {snapshot} {busy} {patch} name="enabled" title={t('keep-awake-enabled')}
  description={t('keep-awake-idle-sleep')} field={{ kind: 'switch', action: 'keepAwake.set_enabled' }}>
  {#snippet icon()}<span class="pt-card-glyph">&#xEC32;</span>{/snippet}
</SettingRow>

<SettingsCard title={t('keep-awake-windows-title')} description={t('keep-awake-windows-description')}>
  {#snippet icon()}<span class="pt-card-glyph">&#xE917;</span>{/snippet}
</SettingsCard>

{#if Array.isArray(competing) && competing.length}
  <SettingsExpander title={t('keep-awake-other-tools')} description={t('keep-awake-other-tools-description')}
    {expanded} onRequestExpanded={(value) => { expanded = value; }}>
    {#snippet icon()}<span class="pt-card-glyph">&#xE713;</span>{/snippet}
    <div class="detections">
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
    </div>
  </SettingsExpander>
{:else}
  <SettingsCard title={t('keep-awake-other-tools')}
    description={t(Array.isArray(competing) ? 'keep-awake-none-detected' : 'keep-awake-tools-unknown')}>
    {#snippet icon()}<span class="pt-card-glyph">&#xE713;</span>{/snippet}
  </SettingsCard>
{/if}

<style>
  ul {
    margin-block: 0;
    padding-inline-start: var(--space-5);
  }

  .detections {
    padding: var(--space-4);
  }
</style>
