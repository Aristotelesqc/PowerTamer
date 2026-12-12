<script lang="ts">
  import HardwareRoute from './hardware/HardwareRoute.svelte';
  import InfoBar from '../../components/InfoBar.svelte';
  import { t } from '../../i18n.svelte';
  import type { RouteView } from '../../routes';

  let { route, epoch }: { route: RouteView; epoch?: string } = $props();
</script>

<InfoBar title={t('exploration-label')} message={t('exploration-page-message')} />
{#if epoch && (route.id === 'processor' || route.id === 'graphics' || route.id === 'cooling')}
  {#key epoch}<HardwareRoute route={route.id} {epoch} />{/key}
{:else}
  <p class="summary">{t(`exploration-summary-${route.id}`)}</p>
{/if}

<style>
  .summary {
    margin-block: var(--space-4) 0;
    color: var(--text-secondary);
  }
</style>
