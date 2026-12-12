<script lang="ts">
  import { onMount } from 'svelte';
  import InfoBar from '../../../components/InfoBar.svelte';
  import { admitted, explorationSession } from '../../../exploration/admission';
  import { defaultScenario, isScenarioId, scenarios, type ScenarioId } from '../../../exploration/scenarios';
  import { t } from '../../../i18n.svelte';
  import ModulePreferenceGate from '../ModulePreferenceGate.svelte';
  import HardwareSpace from './HardwareSpace.svelte';

  let { route, epoch }: { route: 'processor' | 'graphics' | 'cooling'; epoch: string } = $props();
  let selection = $state<ScenarioId>();
  let unavailable = $state(false);

  onMount(() => {
    const currentEpoch = epoch;
    const session = explorationSession(currentEpoch);
    let open = true;
    async function load() {
      if (!await admitted(currentEpoch)) throw new Error('EXPLORATION_NOT_ADMITTED');
      const stored = await session.read('scenario.selected');
      if (open) selection = isScenarioId(stored) ? stored : defaultScenario;
    }
    void load().catch(() => { if (open) unavailable = true; });
    return () => { open = false; session.close(); };
  });
</script>

{#if selection}
  <ModulePreferenceGate id={route} {epoch}>
    <HardwareSpace {route} {epoch} scenario={scenarios[selection]} scenarioId={selection} />
  </ModulePreferenceGate>
{:else}
  <InfoBar title={t(unavailable ? 'hardware-connection-unavailable' : 'hardware-loading')} />
{/if}
