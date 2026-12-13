<script lang="ts">
  import ScenarioPanel from './ScenarioPanel.svelte';
  import InfoBar from '../../components/InfoBar.svelte';
  import { t } from '../../i18n.svelte';
  import type { RouteView } from '../../routes';
  import { exploratoryScenarios } from '../../scenario-catalogue';

  let { route, epoch }: { route: RouteView; epoch?: string } = $props();
  const hasScenario = $derived(exploratoryScenarios.pages.includes(route.id));
</script>

<InfoBar title={t('exploration-label')} message={t('exploration-page-message')} />
{#if hasScenario && epoch}
  {#key epoch}<ScenarioPanel {route} {epoch} />{/key}
{:else}
  <p class="summary">{t(`exploration-summary-${route.id}`)}</p>
{/if}

<style>
  .summary {
    margin-block: var(--space-4) 0;
    color: var(--text-secondary);
  }
</style>
