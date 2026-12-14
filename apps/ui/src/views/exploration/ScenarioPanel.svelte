<script lang="ts">
  import { onMount, type Snippet } from 'svelte';
  import Select from '../../components/Select.svelte';
  import SettingsCard from '../../components/SettingsCard.svelte';
  import { t } from '../../i18n.svelte';
  import type { RouteView } from '../../routes';
  import { admitted, explorationSession } from '../../exploration/admission';
  import MonitorSpace from './MonitorSpace.svelte';
  import ProfilesSpace from './ProfilesSpace.svelte';
  import ModulePreferenceGate from './ModulePreferenceGate.svelte';
  import HardwareSpace from './hardware/HardwareSpace.svelte';
  import ScenarioFacts from './ScenarioFacts.svelte';
  import { defaultScenario, isScenarioId, scenarioIds, scenarioKey, scenarios, type Scenario, type ScenarioId } from '../../exploration/scenarios';

  let { epoch, route, children }: {
    epoch: string; route: RouteView; children?: Snippet<[scenario: Scenario, id: ScenarioId]>;
  } = $props();
  let current = $state<ScenarioId>();
  let status = $state<'loading' | 'unavailable' | 'saved' | 'failed'>('loading');
  const statuses = ['loading', 'unavailable', 'saved', 'failed'] as const;
  let submit: ((id: ScenarioId) => void) | undefined;
  const options = $derived(scenarioIds.map((id) => ({ value: id, label: t('exploration-scenario-' + id) })));

  function statusMessage(state: (typeof statuses)[number]): string {
    return state === 'saved' ? '' : t('exploration-scenario-status-' + state);
  }

  onMount(() => {
    // The outer keyed block mounts a fresh panel for each verified core baseline.
    const verifiedEpoch = epoch;
    const session = explorationSession(verifiedEpoch);
    let open = true;
    let submitting = false;

    async function load(): Promise<void> {
      if (!await admitted(verifiedEpoch)) throw new Error('EXPLORATION_NOT_ADMITTED');
      const value = await session.read(scenarioKey);
      if (!open) return;
      current = isScenarioId(value) ? value : defaultScenario;
      status = 'saved';
    }

    async function select(id: ScenarioId): Promise<void> {
      if (!open || !current || id === current || submitting) return;
      submitting = true;
      try {
        await session.write(scenarioKey, id);
        if (open) {
          current = id;
          status = 'saved';
        }
      } catch {
        if (open) status = 'failed';
      } finally {
        submitting = false;
      }
    }

    submit = (id) => { void select(id); };
    void load().catch(() => { if (open) status = 'unavailable'; });
    return () => {
      open = false;
      submit = undefined;
      session.close();
    };
  });
</script>

<SettingsCard title={t('exploration-scenario-title')} description={t('exploration-scenario-description')}>
  {#snippet children(_titleId, descriptionId)}
    <Select label={t('exploration-scenario-title')} hideLabel describedBy={descriptionId}
      value={current ?? ''} placeholder={t('exploration-scenario-none')} {options} disabled={!current}
      onRequestChange={(id) => { if (isScenarioId(id)) submit?.(id); }} />
  {/snippet}
</SettingsCard>
<div class="scenario-status" aria-hidden="true">
  {#each statuses as state (state)}
    <span data-active={status === state}>{statusMessage(state)}</span>
  {/each}
</div>
<div class="u-sr-only" role="status" aria-live="polite" aria-atomic="true">
  {statusMessage(status)}
</div>
{#if current}
  {@const selected = current}
  {#snippet details()}
    {#if route.id === 'profiles'}
      <ProfilesSpace {epoch} scenario={scenarios[selected]} />
    {:else if route.id === 'monitors'}
      {#key selected}<MonitorSpace scenario={scenarios[selected]} scenarioId={selected} />{/key}
    {:else if route.id === 'processor' || route.id === 'graphics' || route.id === 'cooling'}
      <HardwareSpace route={route.id} {epoch} scenario={scenarios[selected]} scenarioId={selected} />
    {:else if children}
      {@render children(scenarios[selected], selected)}
    {:else}
      <ScenarioFacts {route} scenario={scenarios[selected]} />
    {/if}
  {/snippet}
  {#if route.id === 'control'}
    {@render details()}
  {:else}
    <ModulePreferenceGate id={route.id} {epoch}>{@render details()}</ModulePreferenceGate>
  {/if}
{/if}

<style>
  .scenario-status {
    display: grid;
    color: var(--text-secondary);
    font-size: var(--text-size-caption);
  }

  .scenario-status span {
    grid-area: 1 / 1;
  }

  .scenario-status [data-active="false"] {
    visibility: hidden;
  }
</style>
