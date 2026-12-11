<script lang="ts">
  import { tick, type Snippet } from 'svelte';
  import Button from '../components/Button.svelte';
  import Dialog from '../components/Dialog.svelte';
  import NumberInput from '../components/NumberInput.svelte';
  import Select from '../components/Select.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import ToggleSwitch from '../components/ToggleSwitch.svelte';
  import { formatNumber, t } from '../i18n.svelte';
  import { canRebaseDraft, type PatchSetting, type SectionSnapshot } from '../section-client';
  import { languageKey, languages, readOnlyReason, reasonKey } from './section-presentation';

  type Field =
    | { kind: 'switch' | 'language'; action: string }
    | { kind: 'number'; min: number; max: number; decimal?: boolean; nullable?: boolean;
        unit?: 'second' | 'percent'; gap?: number; dependency?: { name: string; title: string } };

  interface Props {
    snapshot: SectionSnapshot;
    name: string;
    title: string;
    description?: string;
    icon?: Snippet;
    field: Field;
    busy: boolean;
    patch: PatchSetting;
  }

  let { snapshot, name, title, description, icon, field, busy, patch }: Props = $props();
  const setting = $derived(snapshot.desired_settings.values[name]);
  const value = $derived(setting?.value);
  const reason = $derived(setting
    ? readOnlyReason(snapshot, setting, 'action' in field ? field.action : undefined)
    : 'ui-section-missing');
  const bounded = $derived(field.kind === 'number' ? field : undefined);
  const dependencies = $derived(bounded?.dependency ? [bounded.dependency.name] : []);
  const baselineOverride = $derived(setting?.source_profile_id === 'baseline' &&
    snapshot.desired_settings.profile_id === 'baseline');
  const choice = $derived(typeof value === 'string' ? value : undefined);
  const inheritedLanguage = ':inherit';
  const chosenLanguage = $derived(baselineOverride ? (choice ?? '') : inheritedLanguage);
  const options = $derived([
    {
      value: inheritedLanguage,
      label: choice !== undefined && !baselineOverride
        ? t('general-language-inherited', { language: formatValue(choice) })
        : t('general-language-inherit'),
    },
    ...(choice !== undefined && !languageKey(choice) ? [{ value: choice, label: choice, disabled: true }] : []),
    ...languages.map((language) => ({ value: language, label: t(`general-language-${language}`) })),
  ]);

  function formatValue(value: unknown): string {
    if (typeof value === 'string') {
      const key = languageKey(value);
      return key ? t(key) : value;
    }
    if (typeof value === 'boolean') return t(value ? 'ui-on' : 'ui-off');
    if (typeof value === 'number') return formatNumber(value, bounded?.unit);
    return t(value === null && bounded?.nullable ? 'tiers-follow-windows' : 'ui-unknown');
  }

  const valueLabel = $derived(formatValue(value));
  const helpId = $props.id();
  let applyButton = $state<HTMLButtonElement>();
  let editingSnapshot = $state.raw<SectionSnapshot>();
  let draft = $state.raw<{ value: number; snapshot: SectionSnapshot }>();
  let rejectedEdit = $state(false);
  let uncertainDraft = $state(false);
  let reviewing = $state(false);
  let editorVersion = $state(0);
  const editorValue = $derived(draft?.value ??
    (editingSnapshot ? editingSnapshot.desired_settings.values[name]?.value : value));
  const needsReview = $derived(!!draft &&
    (uncertainDraft || !canRebaseDraft(draft.snapshot, snapshot, name, dependencies)));
  const applyUnavailable = $derived(busy || (!draft && !editingSnapshot) ||
    (!needsReview && (!!reason || rejectedEdit)));

  $effect(() => {
    if (busy) reviewing = false;
  });

  function editNumber(editing: boolean, rejected = false): void {
    if (editing) {
      editingSnapshot ??= snapshot;
      rejectedEdit = false;
    } else {
      editingSnapshot = undefined;
      rejectedEdit = rejected;
    }
  }

  function proposeNumber(proposed: number): void {
    draft = { value: proposed, snapshot: draft?.snapshot ?? editingSnapshot ?? snapshot };
  }

  async function applyNumber(): Promise<void> {
    if (applyUnavailable || !draft) return;
    if (needsReview) {
      reviewing = true;
      return;
    }
    const submitted = draft;
    const result = await patch(submitted.snapshot, name, { op: 'override', value: submitted.value }, dependencies);
    if ((result === 'applied' || result === 'persisted_apply_failed') &&
        snapshot.connection_epoch === submitted.snapshot.connection_epoch) draft = undefined;
    if (result === 'uncertain') uncertainDraft = true;
  }

  async function closeReview(outcome: 'close' | 'escape' | 'primary'): Promise<void> {
    reviewing = false;
    if (outcome === 'primary') {
      draft = undefined;
      rejectedEdit = false;
      uncertainDraft = false;
    }
    await tick();
    if (applyButton?.checkVisibility()) applyButton.focus();
  }

  async function reset(): Promise<void> {
    if (busy) return;
    const submitted = snapshot;
    const result = await patch(submitted, name, { op: 'inherit' });
    if (result === 'applied' && snapshot.connection_epoch === submitted.connection_epoch) {
      draft = undefined;
      editingSnapshot = undefined;
      rejectedEdit = false;
      uncertainDraft = false;
      editorVersion += 1;
    } else if (result === 'uncertain' && draft) {
      uncertainDraft = true;
    }
  }
</script>

{#if setting || draft}
  <SettingsCard {title} {description} {icon}>
    {#snippet children(titleId, descriptionId)}
      <div class="setting" role="group" aria-labelledby={titleId} data-setting={name} tabindex="-1">
        {#if bounded}
          <span role="status">{t('ui-current-value', { value: valueLabel })}</span>
          {#if !reason || draft || editingSnapshot}
            <div class="number-edit">
              {#key editorVersion}
                <NumberInput
                  label={t('ui-new-value', { setting: title })}
                  describedBy={helpId}
                  value={typeof editorValue === 'number' ? editorValue : null}
                  min={bounded.min}
                  max={bounded.max}
                  step={bounded.decimal ? 0.01 : 1}
                  allowAnyStep={bounded.decimal}
                  disabled={busy || !!reason || needsReview}
                  errorMessage={() => t('tiers-invalid-number')}
                  rejectionMessage={() => t('tiers-invalid-number')}
                  onEditingChange={editNumber}
                  onRequestChange={proposeNumber}
                />
              {/key}
              <Button bind:element={applyButton} aria-disabled={applyUnavailable || undefined}
                aria-label={t(needsReview ? 'ui-review-setting' : 'ui-apply-setting', { setting: title })}
                onclick={applyNumber}>
                {t(needsReview ? 'ui-review-draft' : 'ui-apply')}
              </Button>
            </div>
          {/if}
          <small id={helpId}>
            {t('tiers-range', { min: formatNumber(bounded.min, bounded.unit), max: formatNumber(bounded.max, bounded.unit) })}
            {#if bounded.gap !== undefined}
              {t(bounded.unit === 'percent' ? 'tiers-exit-gap-points' : 'tiers-exit-gap',
                { gap: formatNumber(bounded.gap) })}
            {/if}
          </small>
        {:else if reason}
          <span>{valueLabel}</span>
        {:else if field.kind === 'switch' && typeof value === 'boolean'}
          <!-- Reset keeps a reserved slot before the switch, hidden and inert until the
               value is overridden, so revealing it never resizes the control and moves
               the switch or reflows the card (#199). -->
          <div class="switch-row">
            {#if !reason}
              <span class="reset-slot" aria-hidden={!baselineOverride || undefined} inert={!baselineOverride}>
                <Button variant="subtle" aria-disabled={busy || undefined}
                  aria-label={t('ui-reset-setting', { setting: title })} onclick={reset}>
                  {t('ui-reset')}
                </Button>
              </span>
            {/if}
            <ToggleSwitch
              checked={value}
              {busy}
              labelledBy={titleId}
              describedBy={descriptionId}
              onLabel={t('ui-on')}
              offLabel={t('ui-off')}
              onRequestChange={(requested) => { void patch(snapshot, name, { op: 'override', value: requested }); }}
            />
          </div>
        {:else if field.kind === 'language' && choice !== undefined}
          <Select
            hideLabel
            label={t('general-language-choice')}
            describedBy={descriptionId}
            reserveLabels={[t('general-language-inherit'), ...languages.map((language) =>
              t('general-language-inherited', { language: formatValue(language) }))]}
            value={chosenLanguage}
            {options}
            disabled={busy}
            onRequestChange={(requested) => {
              if (requested === inheritedLanguage) void reset();
              else void patch(snapshot, name, { op: 'override', value: requested });
            }}
          />
        {:else}
          <span>{valueLabel}</span>
        {/if}
        {#if reason}
          <small>{t(reason)}</small>
        {:else if setting?.conflict_or_skip_reason}
          <small>{t(reasonKey(setting.conflict_or_skip_reason, 'ui-reason-skipped'))}</small>
        {/if}
        {#if !reason && baselineOverride && field.kind === 'number'}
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

{#if bounded && draft}
  <Dialog open={reviewing} {title} closeLabel={t('ui-keep-draft')}
    primary={{ label: t('ui-discard-draft') }} onRequestClose={closeReview}>
    <p>{t('ui-review-draft-message')}</p>
    <p>{t('ui-current-value', { value: valueLabel })}</p>
    <p>{t('ui-draft-value', { value: formatValue(draft.value) })}</p>
    {#if bounded.dependency}
      <p>{t('ui-related-value', {
        setting: t(bounded.dependency.title),
        value: formatValue(snapshot.desired_settings.values[bounded.dependency.name]?.value),
      })}</p>
    {/if}
  </Dialog>
{/if}

<style>
  .setting {
    display: grid;
    justify-items: start;
    gap: var(--space-1);
    max-inline-size: 100%;
  }

  .switch-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2) var(--space-4);
    max-inline-size: 100%;
  }

  .reset-slot[aria-hidden="true"] {
    visibility: hidden;
  }

  .number-edit {
    display: grid;
    justify-items: start;
    gap: var(--space-2);
    max-inline-size: 100%;
  }
</style>
