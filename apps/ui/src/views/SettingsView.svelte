<script lang="ts">
  import { t } from '../i18n.svelte';
</script>

<main>
  <h1>{t('ui-window-title')}</h1>
  <p>{t('ui-settings-coming')}</p>
</main>

<style>
  main {
    max-inline-size: var(--content-max);
    padding-block: var(--space-6) var(--space-10);
    padding-inline: var(--space-9);
  }

  p {
    margin-block: 0;
    color: var(--text-secondary);
  }
</style>
