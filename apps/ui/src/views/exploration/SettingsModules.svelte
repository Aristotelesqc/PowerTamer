<script lang="ts">
  import Button from '../../components/Button.svelte';
  import Icon from '../../components/Icon.svelte';
  import SettingsCard from '../../components/SettingsCard.svelte';
  import { t } from '../../i18n.svelte';
  import ModuleSetting from './ModuleSetting.svelte';
  import { modules } from './module-settings';

  let { open }: { open: (id: string) => void } = $props();
</script>

<SettingsCard title={t('ui-nav-settings')} description={t('exploration-module-settings-description')}>
  {#snippet icon()}<Icon name="settings" />{/snippet}
</SettingsCard>

<h2>{t('exploration-settings-automation-controls')}</h2>
{#each [{ id: 'tiers', title: 'tiers-title' }, { id: 'keepAwake', title: 'keep-awake-title' }] as { id, title } (id)}
  <SettingsCard title={t(title)} description={t('exploration-module-integrated-description')}>
    {#snippet children()}
      <Button aria-label={t('exploration-module-open', { module: t(title) })} onclick={() => open(id)}>
        {t('exploration-module-open-short')}
      </Button>
    {/snippet}
  </SettingsCard>
{/each}

<h2>{t('exploration-settings-module-choices')}</h2>
{#each modules as id (id)}
  <ModuleSetting {id} {open} />
{/each}

<style>
  h2 {
    margin-block: var(--space-5) var(--space-2);
    font-size: var(--text-size-body);
    font-weight: var(--weight-semibold);
  }
</style>
