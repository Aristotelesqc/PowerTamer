<script lang="ts">
  import InfoBar from '../../components/InfoBar.svelte';
  import { t } from '../../i18n.svelte';
  import type { RouteView } from '../../routes';

  let { route }: { route: RouteView } = $props();
</script>

<InfoBar title={t('exploration-label')} message={t('exploration-page-message')} />
<p class="summary">{t(`exploration-summary-${route.id}`)}</p>

<style>
  .summary {
    margin-block: var(--space-4) 0;
    color: var(--text-secondary);
  }
</style>
