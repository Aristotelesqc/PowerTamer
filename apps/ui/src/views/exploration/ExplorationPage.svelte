<script lang="ts">
  import { version } from '../../../package.json';
  import InfoBar from '../../components/InfoBar.svelte';
  import SettingsCard from '../../components/SettingsCard.svelte';
  import { t } from '../../i18n.svelte';
  import type { RouteView } from '../../routes';
  import ModuleSetting from './ModuleSetting.svelte';
  import SettingsModules from './SettingsModules.svelte';
  import UpdatesPage from './UpdatesPage.svelte';
  import { isModule } from './module-settings';

  let { route, open }: { route: RouteView; open: (id: string) => void } = $props();
  let enabled = $state<boolean>();
</script>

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
  <SettingsCard title={t('general-build-title')} description={t('general-build-version', { version })} />
  <SettingsCard title={t('exploration-settings-about-license')} description={t('exploration-settings-about-license-description')} />
  <SettingsCard title={t('exploration-settings-about-security')} description={t('exploration-settings-about-security-description')} />
{:else if isModule(route.id)}
  {#key route.id}
    <ModuleSetting id={route.id} onState={(value) => { enabled = value; }} />
  {/key}
  {#if enabled === true}
    <p class="summary">{t('exploration-module-detail-pending')}</p>
  {/if}
{:else}
  <p class="summary">{t('exploration-summary-' + route.id)}</p>
{/if}

<style>
  .summary {
    margin-block: var(--space-4) 0;
    color: var(--text-secondary);
  }
</style>
