<script lang="ts">
  import AboutSection from '../AboutSection.svelte';
  import ScenarioPanel from './ScenarioPanel.svelte';
  import InfoBar from '../../components/InfoBar.svelte';
  import SettingsCard from '../../components/SettingsCard.svelte';
  import { t } from '../../i18n.svelte';
  import type { RouteView } from '../../routes';
  import ModuleSetting from './ModuleSetting.svelte';
  import SettingsModules from './SettingsModules.svelte';
  import UpdatesPage from './UpdatesPage.svelte';
  import CoolingSpace from './hardware/CoolingSpace.svelte';
  import { isModule } from './module-settings';
  import { scenarioPages } from '../../exploration/scenarios';

  let { route, epoch, open }: { route: RouteView; epoch?: string; open: (id: string) => void } = $props();
  // Activity uses its own scenario view in #257. Keep its current placeholder here.
  const hasScenario = $derived(route.id !== 'activity' && scenarioPages.some((page) => page === route.id));
  let modulePreference = $state<{ id: string; enabled: boolean }>();
  const enabled = $derived(modulePreference?.id === route.id ? modulePreference.enabled : undefined);
</script>

{#if route.id === 'cooling' && epoch}
  {#key epoch}<CoolingSpace {epoch} />{/key}
{:else}
  <InfoBar title={t('exploration-label')} message={t('exploration-page-message')} />
  {#if route.id === 'settings-modules'}
    <SettingsModules {open} />
  {:else if route.id === 'settings-updates'}
    <UpdatesPage />
  {:else if route.id === 'settings-elevated'}
    <SettingsCard title={t('exploration-elevated-status')} description={t('exploration-elevated-status-description')} />
    <SettingsCard title={t('exploration-elevated-roles')} description={t('exploration-elevated-roles-description')} />
  {:else if route.id === 'settings-data'}
    <SettingsCard title={t('exploration-data-settings')} description={t('exploration-data-settings-description')} />
    <SettingsCard title={t('exploration-data-diagnostics')} description={t('general-diagnostics-description')} />
  {:else if route.id === 'settings-about'}
    <AboutSection />
    <SettingsCard title={t('exploration-settings-about-license')} description={t('exploration-settings-about-license-description')} />
    <SettingsCard title={t('exploration-settings-about-security')} description={t('exploration-settings-about-security-description')} />
  {:else if isModule(route.id)}
    {const moduleId = $derived(route.id)}
    {#key moduleId}
      <ModuleSetting id={moduleId} onState={(value) => { modulePreference = { id: moduleId, enabled: value }; }} />
    {/key}
    {#if hasScenario && epoch}
      <!-- ScenarioPanel owns the disabled-module notice through ModulePreferenceGate. -->
      {#key epoch}<ScenarioPanel {route} {epoch} />{/key}
    {:else if enabled === false}
      <SettingsCard title={t('exploration-module-preference-off')} />
    {:else if enabled}
      <p class="summary">{t('exploration-module-detail-pending')}</p>
    {/if}
  {:else if hasScenario && epoch}
    {#key epoch}<ScenarioPanel {route} {epoch} />{/key}
  {:else}
    <p class="summary">{t('exploration-summary-' + route.id)}</p>
  {/if}
{/if}

<style>
  .summary {
    margin-block: var(--space-4) 0;
    color: var(--text-secondary);
  }
</style>
