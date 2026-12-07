<script lang="ts">
  import { tick } from 'svelte';
  import Button from '../components/Button.svelte';
  import Dialog from '../components/Dialog.svelte';
  import NumberInput from '../components/NumberInput.svelte';
  import Select from '../components/Select.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import SettingsExpander from '../components/SettingsExpander.svelte';
  import ToggleSwitch from '../components/ToggleSwitch.svelte';
  import { formatDuration, formatNumber, t } from '../i18n.svelte';
  import { canRebaseFields, type Patch, type PatchNotice, type PatchSetting, type PatchSettings,
    type SectionSnapshot } from '../section-client';
  import { readOnlyReason, reasonKey } from './section-presentation';
  import {
    AWAY_IDLE_OPTIONS_SEC, BUSY_CORE_FLOOR_PCT, CONFIRM_SAMPLES_OPTIONS, DROWSY_DWELL_OPTIONS_SEC,
    DROWSY_FIELDS, DROWSY_PAIRS, DROWSY_PRESETS, buildPresetPatches, matchDrowsyPreset, validateDrowsyBatch,
    type DrowsyField, type DrowsyPair, type DrowsyPreset, type DrowsyValues, type PairError, type Threshold,
  } from './tiers-presets';

  interface Props {
    snapshot: SectionSnapshot;
    busy: boolean;
    patch: PatchSetting;
    patchMany: PatchSettings;
    notice?: PatchNotice;
    handlingBatchValidation?: boolean;
  }

  let { snapshot, busy, patch, patchMany, notice, handlingBatchValidation = $bindable(false) }: Props = $props();
  const id = $props.id();
  const reasonId = `${id}-reason`;
  const busyCoresHelpId = `${id}-busy-cores-help`;
  const dwellField = 'drowsy_dwell_sec';
  const confirmField = 'load_exit_confirm_samples';
  const presetNames = Object.keys(DROWSY_PRESETS) as DrowsyPreset[];

  let expanded = $state(false);
  let draftSnapshot = $state.raw<SectionSnapshot>();
  let changes = $state<Partial<Record<DrowsyField, number>>>({});
  let editingField = $state<Threshold['field']>();
  let numberIssues = $state<Partial<Record<Threshold['field'], 'editing' | 'rejected'>>>({});
  let editorVersion = $state(0);
  let uncertainDraft = $state(false);
  let reviewing = $state(false);
  let submitted = $state(false);
  let serverError = $state<PairError | 'bounds' | 'gap'>();
  let liveError = $state<PairError | 'bounds' | 'gap'>();
  let saveButton = $state<HTMLButtonElement>();
  const inputs = $state<Partial<Record<Threshold['field'], HTMLInputElement>>>({});

  const settings = $derived(snapshot.desired_settings.values);
  const enabled = $derived(settings.enabled?.value);
  const away = $derived(settings.away_idle_override_sec?.value);
  const reason = $derived(settings.enabled ? readOnlyReason(snapshot, settings.enabled, 'tiers.set_enabled') :
    snapshot.capability.write_role !== 'authorized_writer' ? reasonKey(snapshot.capability.unavailable_reason) : undefined);
  const unavailable = $derived(busy || !!reason);
  const confirmed = $derived(readDrowsyValues(snapshot));
  const matchedPreset = $derived(matchDrowsyPreset(confirmed));
  const values = $derived({ ...(draftSnapshot ? readDrowsyValues(draftSnapshot) : confirmed), ...changes });
  const hasDraftChanges = $derived(!!editingField || Object.keys(changes).length > 0 || Object.keys(numberIssues).length > 0);
  const needsReview = $derived(!!draftSnapshot && hasDraftChanges &&
    (uncertainDraft || !canRebaseFields(draftSnapshot, snapshot, DROWSY_FIELDS)));
  const editorDisabled = $derived(unavailable || needsReview);
  const resetUnavailable = $derived(unavailable || (matchedPreset === 'balanced' && !hasDraftChanges));
  const saveUnavailable = $derived(!hasDraftChanges || busy || (!needsReview && !!reason));
  const validation = $derived(validateDrowsyBatch(values));

  const awayOptions = $derived([
    { value: 'inherit', label: t('tiers-follow-windows') },
    ...numberOptions(AWAY_IDLE_OPTIONS_SEC, away, formatDuration),
  ]);
  const presetOptions = $derived([
    ...presetNames.map((preset) => ({ value: preset, label: t(`tiers-preset-${preset}`) })),
    ...(!matchedPreset ? [{ value: 'custom', label: t('tiers-preset-custom'), disabled: true }] : []),
  ]);
  const dwellOptions = $derived(numberOptions(DROWSY_DWELL_OPTIONS_SEC, confirmed[dwellField], formatDuration, values[dwellField]));
  const confirmOptions = $derived(numberOptions(CONFIRM_SAMPLES_OPTIONS, confirmed[confirmField], formatConfirm, values[confirmField]));
  const summary = $derived(t('tiers-custom-summary', {
    preset: t(`tiers-preset-${matchedPreset ?? 'custom'}`),
    duration: formatSetting(confirmed[dwellField], formatDuration),
  }));

  $effect(() => {
    if (busy) reviewing = false;
    if (!hasDraftChanges) draftSnapshot = undefined;
  });

  function readDrowsyValues(source: SectionSnapshot): DrowsyValues {
    return Object.fromEntries(DROWSY_FIELDS.map((field) => [field, source.desired_settings.values[field]?.value]));
  }

  function numberOptions(options: readonly number[], confirmed: unknown, format: (value: number) => string, shown = confirmed) {
    // A conflicted draft can still show an earlier, unlisted value.
    const extraValues = [...new Set([confirmed, shown])].filter((value): value is number =>
      typeof value === 'number' && Number.isInteger(value) && !options.includes(value),
    );
    return [...options.map((value) => ({ value: String(value), label: format(value) })),
      ...extraValues.map((value) => ({ value: String(value), label: format(value), disabled: true }))];
  }

  function optionValue(value: unknown): string {
    return typeof value === 'number' ? String(value) : '';
  }

  function formatConfirm(samples: number): string {
    return formatNumber(samples - 1, 'second');
  }

  function formatSetting(value: unknown, format: (value: number) => string): string {
    return typeof value === 'number' ? format(value) : t('ui-unknown');
  }

  function describe(descriptionId: string | undefined): string | undefined {
    return [descriptionId, reason && reasonId].filter(Boolean).join(' ') || undefined;
  }

  function clearDraft(): void {
    draftSnapshot = undefined;
    changes = {};
    editingField = undefined;
    numberIssues = {};
    uncertainDraft = false;
    submitted = false;
    serverError = undefined;
    liveError = undefined;
    handlingBatchValidation = false;
    editorVersion += 1;
  }

  function editNumber(field: Threshold['field'], editing: boolean): void {
    if (editing) {
      draftSnapshot ??= snapshot;
      editingField = field;
    } else if (editingField === field) {
      editingField = undefined;
    }
  }

  function stage(field: DrowsyField, value: number): void {
    draftSnapshot ??= snapshot;
    if (value === draftSnapshot.desired_settings.values[field]?.value) delete changes[field];
    else changes[field] = value;
    serverError = undefined;
    liveError = undefined;
  }

  function reportNumberIssue(field: Threshold['field'], draft: boolean, rejected: boolean): void {
    const previous = numberIssues[field];
    if (draft || rejected) {
      draftSnapshot ??= snapshot;
      numberIssues[field] = rejected ? 'rejected' : 'editing';
      if (rejected && previous !== 'rejected') liveError = { kind: 'range', field };
    } else {
      delete numberIssues[field];
      if (liveError && typeof liveError === 'object' && liveError.field === field) liveError = undefined;
    }
  }

  function pairError(pair: DrowsyPair): PairError | undefined {
    const entryIssue = numberIssues[pair.enter.field];
    const exitIssue = numberIssues[pair.exit.field];
    const checked = submitted ? validation.errors[pair.id] : undefined;
    if (entryIssue) return { kind: 'range', field: pair.enter.field };
    if (checked?.field === pair.enter.field) return checked;
    if (exitIssue) return { kind: 'range', field: pair.exit.field };
    if (checked) return checked;
    if (typeof serverError === 'object' &&
        (serverError.field === pair.enter.field || serverError.field === pair.exit.field)) return serverError;
  }

  function errorText(error: PairError | 'bounds' | 'gap'): string {
    if (error === 'bounds') return t('ui-patch-bounds');
    if (error === 'gap') return t('tiers-patch-gap');
    const pair = DROWSY_PAIRS.find(({ enter, exit }) => enter.field === error.field || exit.field === error.field);
    if (!pair) return t('ui-patch-rejected-message');
    if (error.kind === 'gap') return t(pair.gapMessage, { metric: t(pair.metric), gap: formatNumber(pair.gap) });
    const field = error.field === pair.enter.field ? pair.enter : pair.exit;
    return t('tiers-number-range-error', {
      setting: t(field.label), min: formatNumber(field.min), max: formatNumber(field.max),
    });
  }

  async function applyPreset(preset: DrowsyPreset): Promise<void> {
    if (unavailable) return;
    handlingBatchValidation = false;
    const result = await patchMany(snapshot, buildPresetPatches(preset), DROWSY_FIELDS, dwellField);
    if (result === 'applied') clearDraft();
    if (result === 'uncertain' && draftSnapshot) uncertainDraft = true;
  }

  async function reset(): Promise<void> {
    if (resetUnavailable) return;
    if (matchedPreset === 'balanced') clearDraft();
    else await applyPreset('balanced');
  }

  async function save(): Promise<void> {
    if (saveUnavailable) return;
    // A programmatic activation can leave the current editor focused.
    if (editingField && document.activeElement === inputs[editingField]) {
      inputs[editingField]?.blur();
      await tick();
    }
    if (saveUnavailable || !draftSnapshot) return;
    if (needsReview) {
      reviewing = true;
      return;
    }
    submitted = true;
    serverError = undefined;
    const firstError = DROWSY_PAIRS.map(pairError).find((error) => error !== undefined);
    if (firstError) {
      liveError = firstError;
      await tick();
      inputs[firstError.field]?.focus();
      return;
    }
    liveError = undefined;
    const patches: Record<string, Patch> = {};
    for (const field of DROWSY_FIELDS) {
      const value = changes[field];
      if (value !== undefined) patches[field] = { op: 'override', value };
    }
    handlingBatchValidation = true;
    const result = await patchMany(draftSnapshot, patches, DROWSY_FIELDS, dwellField);
    if (result === 'applied') clearDraft();
    else if (result === 'uncertain') uncertainDraft = true;
    else if (result === 'rejected') {
      await tick();
      if (notice?.code === 'out_of_bounds' || notice?.code === 'invariant_violation') {
        const kind = notice.code === 'out_of_bounds' ? 'range' : 'gap';
        const field = DROWSY_PAIRS.flatMap(({ enter, exit }) => [enter.field, exit.field])
          .find((field) => field === notice?.errorField);
        serverError = field ? { kind, field } : kind === 'range' ? 'bounds' : 'gap';
        liveError = serverError;
      }
    }
  }

  async function closeReview(outcome: 'close' | 'escape' | 'primary'): Promise<void> {
    reviewing = false;
    if (outcome === 'primary') clearDraft();
    await tick();
    if (saveButton?.checkVisibility()) saveButton.focus();
  }

  function reviewSetting(field: DrowsyField): { label: string; format: (value: number) => string } {
    if (field === dwellField) return { label: 'tiers-drowsy-dwell', format: formatDuration };
    if (field === confirmField) return { label: 'tiers-confirm-leave', format: formatConfirm };
    const pair = DROWSY_PAIRS.find(({ enter, exit }) => enter.field === field || exit.field === field);
    const label = pair?.enter.field === field ? pair.enter.label : pair?.exit.label;
    return { label: label ?? 'tiers-custom-limits', format: (value) => formatNumber(value, pair?.decimal ? undefined : 'percent') };
  }
</script>

<SettingsCard title={t('tiers-enabled')} description={t('tiers-enabled-description')}>
  {#snippet children(titleId, descriptionId)}
    <div class="card-control" role="group" aria-labelledby={titleId} data-setting="enabled" tabindex="-1">
      {#if typeof enabled === 'boolean'}
        <ToggleSwitch checked={enabled} {busy} disabled={!!reason} labelledBy={titleId}
          describedBy={describe(descriptionId)} onLabel={t('ui-on')} offLabel={t('ui-off')}
          onRequestChange={(value) => { void patch(snapshot, 'enabled', { op: 'override', value }); }} />
      {/if}
      {#if reason}<small class="caption" id={reasonId}>{t(reason)}</small>{/if}
    </div>
  {/snippet}
</SettingsCard>

<h2 class="group-heading">{t('tiers-group-away')}</h2>
<SettingsCard title={t('tiers-away-idle')} description={t('tiers-away-description')}>
  {#snippet icon()}<span class="pt-card-glyph">&#xE917;</span>{/snippet}
  {#snippet children(titleId, descriptionId)}
    <div role="group" aria-labelledby={titleId} data-setting="away_idle_override_sec" tabindex="-1">
      <Select hideLabel label={t('tiers-away-idle')} describedBy={describe(descriptionId)}
        value={away === null ? 'inherit' : optionValue(away)} options={awayOptions}
        placeholder={away === undefined ? t('ui-unknown') : undefined} disabled={unavailable}
        onRequestChange={(value) => {
          void patch(snapshot, 'away_idle_override_sec', value === 'inherit' ?
            { op: 'inherit' } : { op: 'override', value: Number(value) });
        }} />
    </div>
  {/snippet}
</SettingsCard>

<h2 class="group-heading">{t('tiers-group-drowsy')}</h2>
<SettingsCard title={t('tiers-drowsy-preset')} description={t('tiers-drowsy-preset-description')}>
  {#snippet icon()}<span class="pt-card-glyph">&#xE9E9;</span>{/snippet}
  {#snippet children(_titleId, descriptionId)}
    <Select hideLabel label={t('tiers-drowsy-preset')} describedBy={describe(descriptionId)}
      value={matchedPreset ?? 'custom'} options={presetOptions} disabled={unavailable}
      onRequestChange={(value) => {
        const preset = presetNames.find((name) => name === value);
        if (preset) void applyPreset(preset);
      }} />
  {/snippet}
</SettingsCard>

{#snippet thresholdCell(pair: DrowsyPair, field: Threshold, direction: string, errorId: string | undefined)}
  {@const value = values[field.field]}
  <div class="threshold-cell">
    <span class="cell-label" aria-hidden="true">{t(direction)}</span>
    <div class="value-unit">
      <NumberInput hideLabel label={t(field.label)} inlineErrors={false} invalid={!!errorId}
        externalErrorId={errorId} describedBy={pair.decimal ? busyCoresHelpId : undefined}
        bind:element={inputs[field.field]}
        value={typeof value === 'number' ? value : null}
        min={field.min} max={field.max} step={pair.step} allowAnyStep={pair.decimal} disabled={editorDisabled}
        errorMessage={() => t('tiers-invalid-number')} rejectionMessage={() => t('tiers-invalid-number')}
        onRequestChange={(value) => stage(field.field, value)}
        onEditingChange={(editing) => editNumber(field.field, editing)}
        onIssueChange={(draft, rejected) => reportNumberIssue(field.field, !!draft, !!rejected)} />
      {#if !pair.decimal}<span class="unit-suffix" aria-hidden="true">{t('tiers-percent-symbol')}</span>{/if}
    </div>
  </div>
{/snippet}

<div role="group" aria-label={t('tiers-custom-limits')} data-setting={dwellField} tabindex="-1">
  <SettingsExpander title={t('tiers-custom-limits')} {summary}
    note={!matchedPreset || hasDraftChanges ? t('tiers-modified') : undefined}
    {expanded} onRequestExpanded={(value) => { expanded = value; }}>
    <div class="limits-container">
      <div class="limits-layout">
        <div class="duration-row">
          <span>{t('tiers-drowsy-dwell')}</span>
          <Select hideLabel label={t('tiers-drowsy-dwell')} value={optionValue(values[dwellField])}
            options={dwellOptions} placeholder={values[dwellField] === undefined ? t('ui-unknown') : undefined}
            disabled={editorDisabled}
            onRequestChange={(value) => stage(dwellField, Number(value))} />
        </div>

        <div class="thresholds" role="group" aria-label={t('tiers-custom-limits')}>
          <span class="column-enter">{t('tiers-column-enter')}</span>
          <span class="column-leave">{t('tiers-column-leave')}</span>
          {#key editorVersion}
            {#each DROWSY_PAIRS as pair (pair.id)}
              {@const error = pairError(pair)}
              {@const errorId = error ? `${id}-${pair.id}-error` : undefined}
              <div class="metric-pair" role="group" aria-labelledby={`${id}-${pair.id}`}>
                <div class="metric-label">
                  <span id={`${id}-${pair.id}`}>{t(pair.metric)}</span>
                  {#if pair.decimal}
                    <small class="caption" id={busyCoresHelpId}>
                      {t('tiers-busy-cores-help', { floor: formatNumber(BUSY_CORE_FLOOR_PCT, 'percent') })}
                    </small>
                  {/if}
                </div>
                {@render thresholdCell(pair, pair.enter, 'tiers-label-enter', errorId)}
                {@render thresholdCell(pair, pair.exit, 'tiers-label-leave', errorId)}
                {#if error}<p class="pair-error" id={errorId}>{errorText(error)}</p>{/if}
              </div>
            {/each}
          {/key}
        </div>

        <div class="duration-row">
          <span>{t('tiers-confirm-leave')}</span>
          <Select hideLabel label={t('tiers-confirm-leave')} value={optionValue(values[confirmField])}
            options={confirmOptions} placeholder={values[confirmField] === undefined ? t('ui-unknown') : undefined}
            disabled={editorDisabled}
            onRequestChange={(value) => stage(confirmField, Number(value))} />
        </div>
        <small class="caption">{t('tiers-gap-rule')}</small>
        {#if typeof serverError === 'string'}<p class="pair-error">{errorText(serverError)}</p>{/if}
        <div class="live-error" role="status" aria-live="polite" aria-atomic="true">
          {liveError ? errorText(liveError) : ''}
        </div>
        <div class="actions">
          <Button variant="standard" aria-disabled={resetUnavailable || undefined} onclick={reset}>
            {t('tiers-reset-balanced')}
          </Button>
          <Button variant="accent" bind:element={saveButton} aria-disabled={saveUnavailable || undefined}
            aria-label={t(needsReview ? 'tiers-review-limits' : 'tiers-save-limits')} onclick={save}>
            {t(needsReview ? 'ui-review-draft' : 'tiers-save')}
          </Button>
        </div>
      </div>
    </div>
  </SettingsExpander>
</div>

{#if needsReview && draftSnapshot}
  <Dialog open={reviewing} title={t('tiers-custom-limits')} closeLabel={t('ui-keep-draft')}
    primary={{ label: t('ui-discard-draft') }} onRequestClose={closeReview}>
    <p>{t('ui-review-draft-message')}</p>
    <dl class="review-values">
      {#each DROWSY_FIELDS as field (field)}
        {@const current = confirmed[field]}
        {@const proposed = changes[field]}
        {#if proposed !== undefined || current !== draftSnapshot.desired_settings.values[field]?.value}
          {@const setting = reviewSetting(field)}
          <dt>{t(setting.label)}</dt>
          <dd>
            {formatSetting(current, setting.format)}
            {#if proposed !== undefined}<br />{t('ui-draft-value', { value: setting.format(proposed) })}{/if}
          </dd>
        {/if}
      {/each}
    </dl>
  </Dialog>
{/if}

<style>
  .group-heading {
    margin-block: var(--space-5) var(--space-2);
    font-size: var(--text-size-body-strong);
    line-height: var(--leading-body-strong);
    font-weight: var(--weight-semibold);
  }

  .card-control,
  .limits-layout {
    display: grid;
    gap: var(--space-3);
  }

  .card-control {
    justify-items: start;
  }

  .limits-container {
    container: drowsy-limits / inline-size;
  }

  .caption,
  .pair-error {
    font-size: var(--text-size-caption);
    line-height: var(--leading-caption);
  }

  .caption {
    display: block;
    color: var(--text-secondary);
  }

  .duration-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2) var(--space-4);
  }

  .thresholds {
    display: grid;
    grid-template-columns: minmax(0, 1.4fr) minmax(0, 1fr) minmax(0, 1fr);
    gap: var(--space-3);
  }

  .column-enter,
  .column-leave {
    color: var(--text-secondary);
    font-size: var(--text-size-caption);
    line-height: var(--leading-caption);
  }

  .column-enter {
    grid-column: 2;
  }

  .column-leave {
    grid-column: 3;
  }

  .metric-pair {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
    align-items: start;
    row-gap: var(--space-1);
  }

  .threshold-cell,
  .value-unit {
    display: grid;
    inline-size: 100%;
    min-inline-size: 0;
  }

  .threshold-cell {
    gap: var(--space-1);
  }

  .value-unit {
    grid-template-columns: minmax(0, var(--settings-card-content-min-inline-size));
    grid-auto-columns: auto;
    grid-auto-flow: column;
    align-items: center;
    gap: var(--space-1);
  }

  .unit-suffix,
  .cell-label {
    color: var(--text-secondary);
  }

  .cell-label {
    display: none;
  }

  .pair-error {
    grid-column: 1 / -1;
    margin-block: 0;
    color: var(--status-critical-fg);
  }

  .live-error {
    position: absolute;
    overflow: hidden;
    inline-size: var(--stroke-width);
    block-size: var(--stroke-width);
    padding: 0;
    border: 0;
    margin: 0;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: end;
    gap: var(--space-2);
  }

  .review-values {
    overflow-wrap: anywhere;
  }

  @container drowsy-limits (inline-size < 34rem) {
    .thresholds {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    }

    .column-enter,
    .column-leave {
      display: none;
    }

    .metric-label {
      grid-column: 1 / -1;
    }

    .cell-label {
      display: block;
    }
  }
</style>
