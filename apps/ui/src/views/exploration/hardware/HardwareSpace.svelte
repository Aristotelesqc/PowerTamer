<script lang="ts">
  import SettingsCard from '../../../components/SettingsCard.svelte';
  import { t } from '../../../i18n.svelte';
  import type { Scenario } from '../../../exploration/scenarios';
  import GraphicsSpace from './GraphicsSpace.svelte';
  import ProcessorSpace from './ProcessorSpace.svelte';

  let { route, scenario }: {
    route: 'processor' | 'graphics';
    scenario: Scenario;
  } = $props();

  const disabled = $derived(scenario.disabled.includes(route));
  const profile = $derived(t('exploration-profile-' + scenario.profile));
</script>

{#if disabled}
  <SettingsCard title={t('hardware-module-disabled')} description={t('hardware-module-disabled-description')} />
{:else if route === 'processor'}
  <ProcessorSpace processor={scenario.processor} {profile} />
{:else}
  <GraphicsSpace devices={scenario.graphics} {profile} />
{/if}
