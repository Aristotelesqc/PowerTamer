<script lang="ts">
  import SettingsCard from '../../../components/SettingsCard.svelte';
  import { t } from '../../../i18n.svelte';
  import type { Scenario, ScenarioId } from '../../../exploration/scenarios';
  import CoolingSpace from './CoolingSpace.svelte';
  import GraphicsSpace from './GraphicsSpace.svelte';
  import ProcessorSpace from './ProcessorSpace.svelte';

  let { route, scenario, scenarioId, epoch }: {
    route: 'processor' | 'graphics' | 'cooling';
    scenario: Scenario;
    scenarioId: ScenarioId;
    epoch: string;
  } = $props();

  const disabled = $derived(scenario.disabled.includes(route));
  const profile = $derived(t('exploration-profile-' + scenario.profile));
</script>

{#if disabled}
  <SettingsCard title={t('hardware-module-disabled')} description={t('hardware-module-disabled-description')} />
{:else if route === 'processor'}
  <ProcessorSpace processor={scenario.processor} {profile} />
{:else if route === 'graphics'}
  {#key scenarioId}
    <GraphicsSpace devices={scenario.graphics} {profile} />
  {/key}
{:else}
  {#key scenarioId}
    <CoolingSpace cooling={scenario.cooling} {profile} {epoch} {scenarioId} />
  {/key}
{/if}
