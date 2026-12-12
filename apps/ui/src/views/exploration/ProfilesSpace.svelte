<script lang="ts">
  import { onMount } from 'svelte';
  import InfoBar from '../../components/InfoBar.svelte';
  import Select from '../../components/Select.svelte';
  import SettingsCard from '../../components/SettingsCard.svelte';
  import { explorationSession } from '../../exploration/admission';
  import { observeModulePreference } from '../../exploration/module-preferences';
  import type { Scenario, ScenarioId } from '../../exploration/scenarios';
  import { t } from '../../i18n.svelte';
  import { previewProfile, profileIds, profileModules, type Preferences, type ProfileId } from './profile-preview';

  let { epoch, scenario, scenarioId }: { epoch: string; scenario: Scenario; scenarioId: ScenarioId } = $props();
  let selected = $state<ProfileId>();
  let preferences = $state.raw<Preferences>({});
  const profile = $derived(selected ?? scenario.profile);
  const options = $derived(profileIds.map((value) => ({ value, label: t('exploration-profile-' + value) })));
  const preview = $derived(previewProfile(profile, scenario, scenarioId, preferences));

  onMount(() => {
    const session = explorationSession(epoch);
    const subscribers = profileModules.map((id) => observeModulePreference(session, id, 'on',
      (preference) => { preferences = { ...preferences, [id]: preference }; }));
    return () => { subscribers.forEach((stop) => stop()); session.close(); };
  });
</script>

<SettingsCard title={t('profile-preview-current')} description={t('exploration-profile-' + scenario.profile)}>
  {#snippet icon()}<span class="pt-card-glyph">&#xE8FD;</span>{/snippet}
</SettingsCard>
<SettingsCard title={t('profile-preview-select')} description={t('profile-preview-select-description')}>
  {#snippet children(_titleId, descriptionId)}
    <Select label={t('profile-preview-select')} hideLabel describedBy={descriptionId}
      value={profile} {options} onRequestChange={(id) => { selected = profileIds.find((option) => id === option); }} />
  {/snippet}
</SettingsCard>

<InfoBar tone={preview.status === 'blocked' ? 'caution' : 'info'}
  title={t('profile-preview-summary-' + preview.status)}
  message={t('profile-preview-state-context', {
    profile: t('exploration-profile-' + profile), detail: t('profile-preview-detail-' + preview.status),
  })} />

<SettingsCard title={t('profile-preview-constituents')} variant="stacked">
  <ul class="constituents" role="list">
    {#each preview.entries as entry (entry.module)}
      <li>
        <div class="row-heading">
          <strong>{t('exploration-nav-' + entry.module)}</strong>
          <span>{t(entry.required ? 'profile-preview-required' : 'profile-preview-optional')}</span>
        </div>
        <dl>
          <div><dt>{t('profile-preview-source')}</dt><dd>{t('profile-preview-source-' + entry.source)}</dd></div>
          <div><dt>{t('profile-preview-intent')}</dt><dd>{t('profile-preview-change-' + entry.source)}</dd></div>
          <div>
            <dt>{t('profile-preview-result')}</dt>
            <dd>
              {#if entry.reason === 'reading'}
                {t('profile-preview-reason-reading')}
              {:else if entry.reason}
                {t(entry.required ? 'profile-preview-blocked' : 'profile-preview-skipped',
                  { reason: t('profile-preview-reason-' + entry.reason) })}
              {:else if preview.status === 'blocked'}
                {t('profile-preview-held')}
              {:else}
                {t(entry.kind === 'prerequisite' ? 'profile-preview-confirmed' : 'profile-preview-included')}
              {/if}
            </dd>
          </div>
        </dl>
      </li>
    {/each}
  </ul>
</SettingsCard>

<style>
  .constituents {
    display: grid;
    gap: var(--space-3);
    padding: 0;
    margin: 0;
    list-style: none;
  }

  li + li {
    border-block-start: var(--stroke-width) solid var(--stroke-card);
    padding-block-start: var(--space-3);
  }

  .row-heading {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-3);
    margin-block-end: var(--space-2);
  }

  .row-heading span,
  dt {
    color: var(--text-secondary);
  }

  dl {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--settings-card-content-min-inline-size)), 1fr));
    gap: var(--space-2) var(--space-3);
    margin: 0;
  }

  dd {
    margin: 0;
  }
</style>
