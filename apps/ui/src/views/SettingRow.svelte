<script lang="ts">
  import { tick } from 'svelte';
  import Button from '../components/Button.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import ToggleSwitch from '../components/ToggleSwitch.svelte';
  import { formatNumber, t } from '../i18n.svelte';
  import type { Patch, SectionSnapshot } from '../section-client';
  import { languageKey, languages, readOnlyReason, reasonKey } from './section-presentation';

  type Field =
    | { kind: 'switch' | 'language'; action: string }
    | { kind: 'number'; min: number; max: number; decimal?: boolean; nullable?: boolean;
        unit?: 'second' | 'percent'; gap?: number };

  interface Props {
    snapshot: SectionSnapshot;
    name: string;
    title: string;
    description?: string;
    field: Field;
    busy: boolean;
    patch: (snapshot: SectionSnapshot, name: string, operation: Patch) => Promise<void>;
  }

  let { snapshot, name, title, description, field, busy, patch }: Props = $props();
  const setting = $derived(snapshot.desired_settings.values[name]);
  const value = $derived(setting?.value);
  const reason = $derived(setting && readOnlyReason(snapshot, setting, 'action' in field ? field.action : undefined));
  const bounded = $derived(field.kind === 'number' ? field : undefined);
  const baselineOverride = $derived(setting?.source_profile_id === 'baseline' &&
    snapshot.desired_settings.profile_id === 'baseline');
  const choice = $derived(typeof value === 'string' ? value : undefined);
  const valueLabel = $derived.by(() => {
    if (choice !== undefined) {
      const key = languageKey(choice);
      return key ? t(key) : choice;
    }
    if (typeof value === 'boolean') return t(value ? 'ui-on' : 'ui-off');
    if (typeof value === 'number') return formatNumber(value, bounded?.unit);
    return t(value === null && bounded?.nullable ? 'tiers-follow-windows' : 'ui-unknown');
  });

  const helpId = $props.id();
  let group = $state<HTMLDivElement>();
  let numberInput = $state<HTMLInputElement>();
  let invalid = $state(false);
  let draftSnapshot: SectionSnapshot | undefined;

  function changeLanguage(event: Event & { currentTarget: HTMLSelectElement }): void {
    const requested = event.currentTarget.value;
    event.currentTarget.value = choice ?? '';
    if (!busy && requested !== choice) void patch(snapshot, name, { op: 'override', value: requested });
  }

  function editNumber(): void {
    if (!numberInput) return;
    invalid = false;
    if (numberInput.value || numberInput.validity.badInput) {
      draftSnapshot ??= snapshot;
    } else {
      draftSnapshot = undefined;
    }
  }

  function submitNumber(event: SubmitEvent): void {
    event.preventDefault();
    if (busy || !numberInput) return;
    if (!numberInput.validity.valid) {
      invalid = true;
      numberInput.focus();
      return;
    }
    void patch(draftSnapshot ?? snapshot, name, { op: 'override', value: numberInput.valueAsNumber });
    numberInput.value = '';
    draftSnapshot = undefined;
  }

  async function reset(event: MouseEvent): Promise<void> {
    if (busy) return;
    const trigger = event.currentTarget;
    await patch(snapshot, name, { op: 'inherit' });
    await tick();
    if (trigger instanceof Element && !trigger.isConnected && document.activeElement === document.body) {
      group?.focus();
    }
  }
</script>

{#if setting}
  <SettingsCard {title} {description}>
    {#snippet children(titleId, descriptionId)}
      <div class="setting" role="group" aria-labelledby={titleId} tabindex="-1" bind:this={group}>
        {#if reason}
          <span>{valueLabel}</span>
          <small>{t(reason)}</small>
        {:else if field.kind === 'switch' && typeof value === 'boolean'}
          <ToggleSwitch
            checked={value}
            {busy}
            labelledBy={titleId}
            describedBy={descriptionId}
            onLabel={t('ui-on')}
            offLabel={t('ui-off')}
            onRequestChange={(requested) => { void patch(snapshot, name, { op: 'override', value: requested }); }}
          />
        {:else if field.kind === 'language' && choice !== undefined}
          <select
            value={choice}
            aria-labelledby={titleId}
            aria-describedby={descriptionId}
            aria-disabled={busy || undefined}
            onchange={changeLanguage}
          >
            {#if !languageKey(choice)}
              <option value={choice} disabled>{choice}</option>
            {/if}
            {#each languages as language (language)}
              <option value={language}>{t(`general-language-${language}`)}</option>
            {/each}
          </select>
        {:else if bounded}
          <span role="status">{t('ui-current-value', { value: valueLabel })}</span>
          <form novalidate onsubmit={submitNumber}>
            <input
              type="number"
              bind:this={numberInput}
              required
              min={bounded.min}
              max={bounded.max}
              step={bounded.decimal ? 'any' : 1}
              readonly={busy}
              aria-label={t('ui-new-value', { setting: title })}
              aria-describedby={invalid ? `${helpId} ${helpId}-error` : helpId}
              aria-invalid={invalid || undefined}
              oninput={editNumber}
            />
            <Button type="submit" aria-disabled={busy || undefined} aria-label={t('ui-apply-setting', { setting: title })}>
              {t('ui-apply')}
            </Button>
          </form>
          <span role="status" id={`${helpId}-error`}>{invalid ? t('tiers-invalid-number') : ''}</span>
        {:else}
          <span>{valueLabel}</span>
        {/if}
        {#if bounded}
          <small id={helpId}>
            {t('tiers-range', { min: formatNumber(bounded.min, bounded.unit), max: formatNumber(bounded.max, bounded.unit) })}
            {#if bounded.gap !== undefined}
              {t(bounded.unit === 'percent' ? 'tiers-exit-gap-points' : 'tiers-exit-gap',
                { gap: formatNumber(bounded.gap) })}
            {/if}
          </small>
        {/if}
        {#if !reason && setting.conflict_or_skip_reason}
          <small>{t(reasonKey(setting.conflict_or_skip_reason, 'ui-reason-skipped'))}</small>
        {/if}
        <small>
          {#if setting.source_profile_id === 'defaults'}
            {t('ui-source-default')}
          {:else if setting.source_profile_id === 'baseline'}
            {t('ui-source-baseline')}
          {:else}
            {t('ui-source-profile', { profile: setting.source_profile_id })}
          {/if}
        </small>
        {#if !reason && baselineOverride}
          <div>
            <Button variant="subtle" aria-disabled={busy || undefined}
              aria-label={t('ui-reset-setting', { setting: title })} onclick={reset}>
              {t('ui-reset')}
            </Button>
          </div>
        {/if}
      </div>
    {/snippet}
  </SettingsCard>
{/if}

<style>
  .setting {
    display: grid;
    justify-items: start;
    gap: var(--space-1);
    max-inline-size: 100%;
  }

  form {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  span[role="status"]:empty {
    position: absolute;
  }

  input {
    inline-size: var(--space-10);
    flex-grow: 1;
    min-inline-size: min(100%, calc(var(--space-10) + var(--space-9)));
  }
</style>
