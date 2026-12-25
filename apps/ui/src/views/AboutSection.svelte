<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import { buildInfo, displayVersion } from '../build-info';
  import { t } from '../i18n.svelte';
  import { isolated } from '../languages';

  // One build never changes while the window is open, so the section cannot shift.
  const build = buildInfo();
</script>

<SettingsCard title={t('about-version')} description={isolated(displayVersion(build))}>
  {#snippet icon()}<Icon name="info-outline" />{/snippet}
</SettingsCard>
<SettingsCard title={t('about-commit')} description={build.commit ?? t('about-commit-unknown')}>
  {#snippet icon()}<Icon name="code" />{/snippet}
</SettingsCard>
<SettingsCard title={t('about-channel')} description={t(`about-channel-${build.channel}`)}>
  {#snippet icon()}<Icon name="diagnostic" />{/snippet}
</SettingsCard>
<p class="note">{t('about-note')}</p>
{#if build.dirty}<p class="note">{t('about-dirty')}</p>{/if}

<style>
  .note {
    margin-block: var(--space-2) 0;
    color: var(--text-secondary);
  }
</style>
