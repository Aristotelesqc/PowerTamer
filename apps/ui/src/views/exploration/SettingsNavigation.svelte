<script lang="ts">
  import Button from '../../components/Button.svelte';
  import { t } from '../../i18n.svelte';
  import { settingsPages } from './settings-pages';

  let { current, open }: { current: string; open: (id: string) => void } = $props();
  const links = [{ id: 'general', title: 'exploration-settings-application' }, ...settingsPages];
</script>

<nav aria-label={t('ui-nav-settings')}>
  {#each links as { id, title } (id)}
    <Button variant={current === id ? 'accent' : 'standard'} aria-current={current === id ? 'page' : undefined}
      data-route-id={id} onclick={() => open(id)}>{t(title)}</Button>
  {/each}
</nav>

<style>
  nav {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
</style>
