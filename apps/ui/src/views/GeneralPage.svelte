<script lang="ts">
  import RadioGroup from '../components/RadioGroup.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import AboutSection from './AboutSection.svelte';
  import { t } from '../i18n.svelte';
  import type { PatchSetting, RunAction, SectionSnapshot } from '../section-client';
  import { readOnlyReason, themeOf, themes } from './section-presentation';
  import SettingRow from './SettingRow.svelte';
  import UpdatesSection from './UpdatesSection.svelte';
  import { updatesContext } from './updates-presentation';

  let { snapshot, busy, patch, action, showAbout = true, showUpdates = true }: {
    snapshot: SectionSnapshot;
    busy: boolean;
    patch: PatchSetting;
    action: RunAction;
    showAbout?: boolean;
    /** The exploratory profile shows its own Updates page instead. */
    showUpdates?: boolean;
  } = $props();
  const updates = $derived(updatesContext(snapshot));
  const trayAction = $derived(snapshot.actions.find(({ action_id }) => action_id === 'general.set_tray_enabled'));
  const themeSetting = $derived(snapshot.desired_settings.values.theme);
  const themeReason = $derived(themeSetting
    ? readOnlyReason(snapshot, themeSetting, 'general.set_theme') : 'ui-section-missing');
  const themeOptions = $derived(themes.map((theme) => ({
    value: theme,
    title: t(`general-theme-${theme}`),
    description: theme === 'system' ? t('general-theme-system-description') : undefined,
  })));
</script>

<h2>{t('general-preferences')}</h2>
<SettingRow {snapshot} {busy} {patch} name="locale" title={t('general-language')}
  description={t(snapshot.observed_context.locale_scope === 'all_surfaces'
    ? 'general-language-all-surfaces' : 'general-language-window')}
  field={{ kind: 'language', action: 'general.set_locale' }}>
  {#snippet icon()}<span class="pt-card-glyph">&#xE774;</span>{/snippet}
</SettingRow>
{#if themeSetting}
  <div class="theme" data-setting="theme" tabindex="-1">
    <RadioGroup title={t('general-theme')} description={t('general-theme-description')}
      value={typeof themeSetting.value === 'string' ? themeOf(themeSetting.value) : undefined} options={themeOptions}
      disabled={!!themeReason} {busy}
      onRequestChange={async (value) => {
        if (themeReason) return;
        const theme = themeOf(value);
        // The default is inherited, so the section reset has nothing left to restore.
        await patch(snapshot, 'theme', theme === 'system' ? { op: 'inherit' } : { op: 'override', value: theme });
      }} />
  </div>
{:else}
  <SettingsCard title={t('general-appearance')} description={t('general-appearance-windows')}>
    {#snippet icon()}<span class="pt-card-glyph">&#xE7F4;</span>{/snippet}
  </SettingsCard>
{/if}

<h2>{t('general-windows-integration')}</h2>
<SettingsCard title={t('general-startup')} description={t('general-startup-unavailable')}>
  {#snippet icon()}<span class="pt-card-glyph">&#xE7E8;</span>{/snippet}
</SettingsCard>
{#if trayAction?.unavailable_reason === 'tray_visibility_unimplemented'}
  <SettingsCard title={t('general-tray-icon')} description={t('ui-reason-tray-visibility-unimplemented')}>
    {#snippet icon()}<span class="pt-card-glyph">&#xE7E7;</span>{/snippet}
  </SettingsCard>
{:else if trayAction && typeof snapshot.desired_settings.values.tray_icon_enabled?.value === 'boolean'}
  <SettingRow {snapshot} {busy} {patch} name="tray_icon_enabled" title={t('general-tray-icon')}
    description={t('general-tray-description')} field={{ kind: 'switch', action: 'general.set_tray_enabled' }}>
    {#snippet icon()}<span class="pt-card-glyph">&#xE7E7;</span>{/snippet}
  </SettingRow>
{/if}

{#if showUpdates && updates}
<h2>{t('general-updates')}</h2>
<UpdatesSection {snapshot} context={updates} {busy} {action} />
{/if}

{#if showAbout}
<h2>{t('general-about')}</h2>
<AboutSection />
<p class="hint">{t('general-diagnostics-description')}</p>
{/if}

<style>
  /* Margin 1,30,0,6 of SettingsSectionHeaderTextBlockStyle, less the 4 px gap of the .rows grid. */
  h2 {
    margin-block: calc(var(--section-heading-space-before) - var(--space-1))
      calc(var(--section-heading-space-after) - var(--space-1));
    margin-inline-start: var(--section-heading-inset);
    font-size: var(--text-size-body);
    font-weight: var(--weight-semibold);
  }

  .hint {
    margin-block: var(--space-2) 0;
    color: var(--text-secondary);
  }

  .theme {
    padding-inline: var(--space-4);
    padding-block: var(--space-1);
  }
</style>
