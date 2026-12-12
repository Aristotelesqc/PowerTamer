<script lang="ts">
  import { onMount } from 'svelte';
  import Button from '../../components/Button.svelte';
  import SettingsCard from '../../components/SettingsCard.svelte';
  import ToggleSwitch from '../../components/ToggleSwitch.svelte';
  import { useExploration } from '../../exploration/admission';
  import { t } from '../../i18n.svelte';
  import { defaultModuleState, type ModuleId } from './module-settings';

  let { id, open, onState }: {
    id: ModuleId; open?: (id: string) => void; onState?: (enabled: boolean) => void;
  } = $props();
  const session = useExploration();
  const defaultState = $derived(defaultModuleState(id));
  let enabled = $state<boolean>();
  let ready = $state(false);
  let busy = $state(false);
  let failed = $state(false);
  const statusIds = ['enabled', 'disabled', 'unsupported', 'unavailable'] as const;
  const status = $derived(defaultState === 'unsupported' ? 'unsupported' :
    failed ? 'unavailable' : enabled ? 'enabled' : 'disabled');

  onMount(() => {
    let live = true;
    void session.read('module.' + id).then((stored) => {
      if (!live) return;
      enabled = defaultState !== 'unsupported' && (stored === null ? defaultState === 'on' : stored === 'on');
      onState?.(enabled);
    }).catch(() => { if (live) failed = true; }).finally(() => { if (live) ready = true; });
    return () => { live = false; };
  });

  async function change(value: boolean): Promise<void> {
    if (!ready || busy || defaultState === 'unsupported') return;
    busy = true;
    try {
      await session.write('module.' + id, value ? 'on' : 'off');
      enabled = value;
      failed = false;
      onState?.(value);
    } catch {
      failed = true;
    } finally {
      busy = false;
    }
  }
</script>

<SettingsCard title={t('exploration-nav-' + id)} description={t('exploration-summary-' + id)}>
  {#snippet children(titleId, descriptionId)}
    <div class="controls">
      <div role="status" class="status">
        {#each statusIds as key (key)}
          <span aria-hidden={!ready || status !== key}>{t('exploration-module-' + key)}</span>
        {/each}
      </div>
      {#if defaultState !== 'unsupported'}
        <ToggleSwitch labelledBy={titleId} describedBy={descriptionId} checked={enabled ?? defaultState === 'on'}
          disabled={!ready} {busy} onLabel={t('ui-on')} offLabel={t('ui-off')} onRequestChange={change} />
      {/if}
      {#if open}
        <Button aria-label={t('exploration-module-open', { module: t('exploration-nav-' + id) })}
          onclick={() => open(id)}>{t('exploration-module-open-short')}</Button>
      {/if}
    </div>
  {/snippet}
</SettingsCard>

<style>
  .controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2) var(--space-3);
    min-inline-size: 0;
  }

  .status {
    display: grid;
    color: var(--text-secondary);
  }

  .status span {
    grid-area: 1 / 1;
  }

  .status span[aria-hidden="true"] {
    visibility: hidden;
  }
</style>
