<script lang="ts">
  import SettingsCard from '../components/SettingsCard.svelte';
  import { buildInfo, displayVersion } from '../build-info';
  import { t } from '../i18n.svelte';
  import { isolated } from '../languages';

  // One build never changes while the window is open, so the section cannot shift.
  const build = buildInfo();
</script>

<SettingsCard title={t('about-version')} description={isolated(displayVersion(build))}>
  {#snippet icon()}<span class="pt-card-glyph">&#xE946;</span>{/snippet}
</SettingsCard>
<SettingsCard title={t('about-commit')} description={build.commit ?? t('about-commit-unknown')}>
  {#snippet icon()}<span class="pt-card-glyph">&#xE943;</span>{/snippet}
</SettingsCard>
<SettingsCard title={t('about-channel')} description={t(`about-channel-${build.channel}`)}>
  {#snippet icon()}<span class="pt-card-glyph">&#xE9D9;</span>{/snippet}
</SettingsCard>
<p class="note">{t('about-note')}</p>
{#if build.dirty}<p class="note">{t('about-dirty')}</p>{/if}

<style>
  .note {
    margin-block: var(--space-2) 0;
    color: var(--text-secondary);
  }
</style>
