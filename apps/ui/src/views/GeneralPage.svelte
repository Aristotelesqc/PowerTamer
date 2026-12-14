<script lang="ts">
  import { version } from '../../package.json';
  import RadioGroup from '../components/RadioGroup.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import SettingsExpander from '../components/SettingsExpander.svelte';
  import { t } from '../i18n.svelte';
  import type { PatchSetting, SectionSnapshot } from '../section-client';
  import { readOnlyReason, themeOf, themes } from './section-presentation';
  import SettingRow from './SettingRow.svelte';

  let { snapshot, busy, patch, showAbout = true }: {
    snapshot: SectionSnapshot;
    busy: boolean;
    patch: PatchSetting;
    showAbout?: boolean;
  } = $props();
  const trayAction = $derived(snapshot.actions.find(({ action_id }) => action_id === 'general.set_tray_enabled'));
  const themeSetting = $derived(snapshot.desired_settings.values.theme);
  const themeReason = $derived(themeSetting
    ? readOnlyReason(snapshot, themeSetting, 'general.set_theme') : 'ui-section-missing');
  const themeOptions = $derived(themes.map((theme) => ({
    value: theme,
    title: t(`general-theme-${theme}`),
    description: theme === 'system' ? t('general-theme-system-description') : undefined,
  })));
  let expanded = $state(false);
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

{#if showAbout}
<h2>{t('general-about')}</h2>
<SettingsExpander title={t('general-build-title')} description={t('general-build-version', { version })}
  {expanded} onRequestExpanded={(value) => { expanded = value; }}>
  {#snippet icon()}<span class="pt-card-glyph">&#xE946;</span>{/snippet}
  <div class="support">
    <p>{t('general-build-description')}</p>
    <p>{t('general-diagnostics-description')}</p>
  </div>
</SettingsExpander>
{/if}

<style>
  h2 {
    margin-block: var(--space-5) var(--space-2);
    font-size: var(--text-size-body);
    font-weight: var(--weight-semibold);
  }

  .theme {
    padding-inline: var(--space-4);
    padding-block: var(--space-1);
  }

  .support {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-4);
  }

  p {
    margin: 0;
  }
</style>
