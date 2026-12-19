<script lang="ts">
  import SettingsCard from '../../../components/SettingsCard.svelte';
  import { t } from '../../../i18n.svelte';
  import type { Scenario, ScenarioId } from '../../../exploration/scenarios';
  import GraphicsSpace from './GraphicsSpace.svelte';
  import ProcessorSpace from './ProcessorSpace.svelte';

  let { route, scenario, scenarioId }: {
    route: 'processor' | 'graphics';
    scenario: Scenario;
    scenarioId: ScenarioId;
  } = $props();

  const disabled = $derived(scenario.disabled.includes(route));
  const profile = $derived(t('exploration-profile-' + scenario.profile));
</script>

{#if disabled}
  <SettingsCard title={t('hardware-module-disabled')} description={t('hardware-module-disabled-description')} />
{:else if route === 'processor'}
  <ProcessorSpace processor={scenario.processor} {profile} />
{:else}
  <!-- A new scenario starts the graphics page afresh, even when it lists the same device ids. -->
  {#key scenarioId}<GraphicsSpace devices={scenario.graphics} {profile} />{/key}
{/if}
