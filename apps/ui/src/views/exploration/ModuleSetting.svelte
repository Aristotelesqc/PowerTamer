<script lang="ts">
  import { onMount } from 'svelte';
  import Button from '../../components/Button.svelte';
  import SettingsCard from '../../components/SettingsCard.svelte';
  import ToggleSwitch from '../../components/ToggleSwitch.svelte';
  import { useExploration } from '../../exploration/admission';
  import { observeModulePreference, saveModulePreference } from '../../exploration/module-preferences';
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

  onMount(() => {
    const fallback = defaultModuleState(id);
    if (fallback === 'unsupported') return;
    return observeModulePreference(session, id, fallback, (preference) => {
      ready = true;
      failed = preference === 'unavailable';
      if (failed) return;
      enabled = preference === 'on';
      onState?.(enabled);
    });
  });

  async function change(value: boolean): Promise<void> {
    if (!ready || busy || defaultState === 'unsupported') return;
    busy = true;
    try {
      await saveModulePreference(session, id, value);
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
      {#if defaultState === 'unsupported'}
        <span class="status">{t('exploration-module-unsupported')}</span>
      {:else}
        <div class="switch-slot">
          <div aria-hidden={failed || undefined} inert={failed}>
            <ToggleSwitch labelledBy={titleId} describedBy={descriptionId} checked={enabled ?? defaultState === 'on'}
              disabled={!ready} {busy} onLabel={t('exploration-module-enabled')} offLabel={t('exploration-module-disabled')}
              onRequestChange={change} />
          </div>
          <span role="status" class="status" aria-hidden={!failed}>{t('exploration-module-unavailable')}</span>
        </div>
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

  .switch-slot {
    display: grid;
    place-items: center end;
  }

  .switch-slot > div,
  .switch-slot > span {
    grid-area: 1 / 1;
  }

  .status {
    color: var(--text-secondary);
  }

  .switch-slot > [aria-hidden="true"] {
    visibility: hidden;
  }
</style>
