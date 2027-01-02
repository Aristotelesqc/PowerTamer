<script lang="ts">
  import { tick } from 'svelte';
  import Button from '../components/Button.svelte';
  import Dialog from '../components/Dialog.svelte';
  import Icon from '../components/Icon.svelte';
  import NumberInput from '../components/NumberInput.svelte';
  import RadioGroup from '../components/RadioGroup.svelte';
  import Select from '../components/Select.svelte';
  import SettingsCard from '../components/SettingsCard.svelte';
  import SettingsExpander from '../components/SettingsExpander.svelte';
  import ToggleSwitch from '../components/ToggleSwitch.svelte';
  import { amount, formatDuration, formatNumber, t } from '../i18n.svelte';
  import { canRebaseFields, type Patch, type PatchNotice, type PatchSetting, type PatchSettings,
    type SectionSnapshot } from '../section-client';
  import { readOnlyReason, reasonKey } from './section-presentation';
  import {
    AWAY_IDLE_OPTIONS_SEC, BUSY_CORE_FLOOR_PCT, CONFIRM_SAMPLES_OPTIONS, DROWSY_DWELL_OPTIONS_SEC,
    DROWSY_FIELDS, DROWSY_PAIRS, DROWSY_PRESETS, buildPresetPatches, buildResetPatches, matchDrowsyPreset, validateDrowsyBatch,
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
  const tierNames = ['active', 'away', 'drowsy'] as const;

  let expanded = $state(false);
  let draftSnapshot = $state.raw<SectionSnapshot>();
  let changes = $state<Partial<Record<DrowsyField, number>>>({});
  let replacement = $state.raw<{ patches: Record<DrowsyField, Patch>; label: string }>();
  let editingField = $state<Threshold['field']>();
  let numberIssues = $state<Partial<Record<Threshold['field'], 'editing' | 'rejected'>>>({});
  let editorVersion = $state(0);
  let outcomeNeedsReview = $state(false);
  let reviewing = $state(false);
  let submitted = $state(false);
  let serverError = $state<PairError | 'bounds' | 'gap'>();
  let liveError = $state<PairError | 'bounds' | 'gap'>();
  let saveButton = $state<HTMLButtonElement>();
  const inputs = $state<Partial<Record<Threshold['field'], HTMLInputElement>>>({});

  const settings = $derived(snapshot.desired_settings.values);
  const settingsAvailable = $derived(snapshot.capability.unavailable_reason == null);
  const enabled = $derived(settingsAvailable ? settings.enabled?.value : undefined);
  const away = $derived(settingsAvailable ? settings.away_idle_override_sec?.value : undefined);
  const awayAvailable = $derived(away === null || (typeof away === 'number' && Number.isInteger(away)));
  const reason = $derived(!settingsAvailable ? reasonKey(snapshot.capability.unavailable_reason) :
    settings.enabled ? readOnlyReason(snapshot, settings.enabled, 'tiers.set_enabled') :
      snapshot.capability.write_role !== 'authorized_writer' ? reasonKey(snapshot.capability.owner_hint) : undefined);
  const runtime = $derived(snapshot.effective_tier_and_control);
  const runtimeUnavailable = $derived(runtime.effective_tier === 'unavailable' || runtime.cause_code === 'tier_engine_unimplemented');
  const enabledDescription = $derived([
    typeof enabled === 'boolean' && t('tiers-enabled-description'),
    runtimeUnavailable && t('tiers-runtime-unavailable'),
  ].filter(Boolean).join(' '));
  const confirmed = $derived(readDrowsyValues(snapshot));
  const drowsyAvailable = $derived(settingsAvailable && DROWSY_FIELDS.every((field) => Number.isFinite(confirmed[field])));
  const matchedPreset = $derived(drowsyAvailable ? matchDrowsyPreset(confirmed) : undefined);
  const values = $derived({ ...(draftSnapshot ? readDrowsyValues(draftSnapshot) : confirmed), ...changes });
  const hasDraftChanges = $derived(!!replacement || !!editingField || Object.keys(changes).length > 0 ||
    Object.keys(numberIssues).length > 0);
  const needsReview = $derived(!!draftSnapshot && hasDraftChanges &&
    (outcomeNeedsReview || !canRebaseFields(draftSnapshot, snapshot, DROWSY_FIELDS)));
  const drowsyDisabled = $derived(!!reason || !drowsyAvailable);
  const editorDisabled = $derived(drowsyDisabled || needsReview);
  const inheritedBalanced = $derived(matchedPreset === 'balanced' &&
    DROWSY_FIELDS.every((field) => settings[field]?.source_profile_id === 'defaults'));
  const resetUnavailable = $derived(drowsyDisabled || (inheritedBalanced && !hasDraftChanges));
  const saveUnavailable = $derived(!hasDraftChanges || (!needsReview && drowsyDisabled));
  const validation = $derived(validateDrowsyBatch(values));

  const awayOptions = $derived([
    { value: 'inherit', label: t('tiers-follow-windows') },
    ...numberOptions(AWAY_IDLE_OPTIONS_SEC, away, formatDuration),
  ]);
  const presetOptions = $derived([
    ...presetNames.map((preset) => ({
      value: preset,
      title: t(`tiers-preset-${preset}`),
      description: t(`tiers-preset-${preset}-description`, {
        duration: formatDuration(DROWSY_PRESETS[preset][dwellField]),
      }),
    })),
    ...(drowsyAvailable && !matchedPreset ? [{
      value: 'custom', title: t('tiers-preset-custom'), description: t('tiers-preset-custom-description'), disabled: true,
    }] : []),
  ]);
  const dwellOptions = $derived(numberOptions(DROWSY_DWELL_OPTIONS_SEC, confirmed[dwellField], formatDuration, values[dwellField]));
  const confirmOptions = $derived(numberOptions(CONFIRM_SAMPLES_OPTIONS, confirmed[confirmField], formatConfirm, values[confirmField]));
  const summary = $derived(drowsyAvailable ? t('tiers-custom-summary', {
    preset: t(`tiers-preset-${matchedPreset ?? 'custom'}`),
    duration: formatSetting(confirmed[dwellField], formatDuration),
  }) : t('tiers-setting-unavailable'));
  // Every summary and note combination the header's status line can show. Each one is laid out
  // in the same cell, so the line fits the widest at any size, in any language.
  const statusReserve = $derived.by(() => {
    // A named preset can be replaced by the custom one, so its label counts too.
    const summaries = [...new Set([
      ...[...presetNames, 'custom'].flatMap((preset) => presetNames.map((matched) => t('tiers-custom-summary', {
        preset: t(`tiers-preset-${preset}`), duration: formatDuration(DROWSY_PRESETS[matched][dwellField]),
      }))),
      summary,
    ])];
    const notes = [t('tiers-draft-unsaved'), t('tiers-modified'),
      ...[...presetNames.map((preset) => `tiers-preset-${preset}`), 'tiers-reset-balanced']
        .map((label) => t('ui-draft-value', { value: t(label) }))];
    return summaries.flatMap((one) => [one, ...notes.map((note) => `${one} · ${note}`)]);
  });
  const modifiedNote = $derived(!drowsyAvailable ? undefined : replacement
    ? t('ui-draft-value', { value: t(replacement.label) })
    : hasDraftChanges ? t('tiers-draft-unsaved') : !matchedPreset ? t('tiers-modified') : undefined);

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
    replacement = undefined;
    editingField = undefined;
    numberIssues = {};
    outcomeNeedsReview = false;
    submitted = false;
    serverError = undefined;
    liveError = undefined;
    handlingBatchValidation = false;
    editorVersion += 1;
  }

  function editNumber(field: Threshold['field'], editing: boolean): void {
    if (editing) {
      replacement = undefined;
      draftSnapshot ??= snapshot;
      editingField = field;
    } else if (editingField === field) {
      editingField = undefined;
    }
  }

  function stage(field: DrowsyField, value: number): void {
    if (busy) return;
    replacement = undefined;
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
    if (error.kind === 'gap') return t(pair.gapMessage, { metric: t(pair.metric), gap: amount(pair.gap) });
    const field = error.field === pair.enter.field ? pair.enter : pair.exit;
    return t('tiers-number-range-error', {
      setting: t(field.label), min: formatNumber(field.min), max: formatNumber(field.max),
    });
  }

  // Every message a pair can show. They are laid out hidden in the message's own
  // cell, so the slot is as tall as the longest one and showing a message never
  // moves the rows below it.
  function pairErrorTexts(pair: DrowsyPair): string[] {
    return [
      errorText({ kind: 'range', field: pair.enter.field }),
      errorText({ kind: 'range', field: pair.exit.field }),
      errorText({ kind: 'gap', field: pair.enter.field }),
      t('ui-patch-rejected-message'),
    ];
  }

  function finishNumberEdit(): Promise<void> | undefined {
    // Programmatic activation can leave the current editor focused.
    const input = editingField && inputs[editingField];
    if (input && document.activeElement === input) {
      input.blur();
      return tick();
    }
  }

  function reflectsBatch(source: SectionSnapshot, patches: Record<string, Patch>): boolean {
    if (source.capability.unavailable_reason != null) return false;
    return Object.entries(patches).every(([field, operation]) => {
      const setting = source.desired_settings.values[field];
      return operation.op === 'override' ? setting?.source_profile_id === 'baseline' && setting.value === operation.value :
        operation.op === 'inherit' && setting?.source_profile_id === 'defaults';
    });
  }

  async function writeBatch(base: SectionSnapshot, patches: Record<string, Patch>, custom: boolean): Promise<void> {
    if (busy) return;
    handlingBatchValidation = custom;
    const result = await patchMany(base, patches, DROWSY_FIELDS, dwellField);
    if (snapshot.connection_epoch !== base.connection_epoch) return;
    if (result === 'applied' || (result === 'persisted_apply_failed' && notice?.readback &&
        reflectsBatch(notice.readback, patches) && reflectsBatch(snapshot, patches))) {
      clearDraft();
    } else if (result === 'uncertain' || result === 'persisted_apply_failed') {
      outcomeNeedsReview = true;
      expanded = true;
    } else if (custom && (result === 'rejected' || result === 'not_persisted') &&
        (notice?.code === 'out_of_bounds' || notice?.code === 'invariant_violation')) {
      const kind = notice.code === 'out_of_bounds' ? 'range' : 'gap';
      const field = DROWSY_PAIRS.flatMap(({ enter, exit }) => [enter.field, exit.field])
        .find((field) => field === notice?.errorField);
      serverError = field ? { kind, field } : kind === 'range' ? 'bounds' : 'gap';
      liveError = serverError;
      if (field) {
        await tick();
        if (snapshot.connection_epoch === base.connection_epoch) inputs[field]?.focus();
      }
    }
  }

  async function replaceBatch(patches: Record<DrowsyField, Patch>, label: string): Promise<void> {
    if (busy) return;
    const finishingEdit = finishNumberEdit();
    if (finishingEdit) await finishingEdit;
    if (busy || drowsyDisabled) return;
    if (needsReview) {
      reviewing = true;
      return;
    }
    draftSnapshot ??= snapshot;
    replacement = { patches, label };
    await writeBatch(draftSnapshot, patches, false);
  }

  async function reset(): Promise<void> {
    if (busy || resetUnavailable) return;
    await replaceBatch(buildResetPatches(), 'tiers-reset-balanced');
  }

  async function save(): Promise<void> {
    if (busy || saveUnavailable) return;
    const finishingEdit = finishNumberEdit();
    if (finishingEdit) await finishingEdit;
    if (busy || saveUnavailable || !draftSnapshot) return;
    if (needsReview) {
      reviewing = true;
      return;
    }
    if (replacement) {
      await writeBatch(draftSnapshot, replacement.patches, false);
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
    await writeBatch(draftSnapshot, patches, true);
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

<SettingsCard title={t('tiers-enabled')} description={enabledDescription || undefined}>
  {#snippet icon()}<Icon name="power" />{/snippet}
  {#snippet children(titleId, descriptionId)}
    <div class="card-control" role="group" aria-labelledby={titleId} aria-busy={busy || undefined}
      data-setting="enabled" tabindex="-1">
      {#if typeof enabled === 'boolean'}
        <ToggleSwitch checked={enabled} {busy} disabled={!!reason} labelledBy={titleId}
          describedBy={describe(descriptionId)} onLabel={t('ui-on')} offLabel={t('ui-off')}
          onRequestChange={(value) => {
            if (busy || reason) return;
            void patch(snapshot, 'enabled', { op: 'override', value });
          }} />
      {:else}
        <span>{t('tiers-setting-unavailable')}</span>
      {/if}
      {#if reason}<small class="caption" id={reasonId}>{t(reason)}</small>{/if}
    </div>
  {/snippet}
</SettingsCard>

<SettingsCard title={t('tiers-overview')} variant="stacked">
  {#snippet icon()}<Icon name="info-outline" />{/snippet}
  <dl class="tier-overview">
    {#each tierNames as tier (tier)}
      <div>
        <dt>{t(`status-tier-${tier}`)}</dt>
        <dd>{t(`tiers-effect-${tier}`)}</dd>
      </div>
    {/each}
  </dl>
</SettingsCard>

<h2 class="group-heading">{t('tiers-group-away')}</h2>
<div class="away-card">
  <SettingsCard title={t('tiers-away-idle')} description={t('tiers-away-description')}>
    {#snippet icon()}<Icon name="clock" />{/snippet}
    {#snippet children(titleId, descriptionId)}
      <div class="card-select away-select" role="group" aria-labelledby={titleId}
        data-setting="away_idle_override_sec" tabindex="-1">
        <Select hideLabel label={t('tiers-away-idle')} describedBy={describe(descriptionId)}
          value={awayAvailable ? away === null ? 'inherit' : optionValue(away) : ''}
          options={awayAvailable ? awayOptions : []}
          placeholder={awayAvailable ? undefined : t('tiers-setting-unavailable')} disabled={!!reason || !awayAvailable}
          onRequestChange={(value) => {
            if (busy || reason) return;
            void patch(snapshot, 'away_idle_override_sec', value === 'inherit' ?
              { op: 'inherit' } : { op: 'override', value: Number(value) });
          }} />
      </div>
    {/snippet}
  </SettingsCard>
</div>

<h2 class="group-heading">{t('tiers-group-drowsy')}</h2>
<div class="presets" data-setting="drowsy-preset" tabindex="-1">
  <RadioGroup title={t('tiers-drowsy-preset')}
    description={t(drowsyAvailable ? 'tiers-drowsy-preset-description' : 'tiers-setting-unavailable')}
    value={drowsyAvailable ? matchedPreset ?? 'custom' : undefined}
    options={presetOptions} disabled={editorDisabled} {busy}
    onRequestChange={(value) => {
      const preset = presetNames.find((name) => name === value);
      if (preset) return replaceBatch(buildPresetPatches(preset), `tiers-preset-${preset}`);
    }} />
</div>


{#snippet thresholdCell(pair: DrowsyPair, field: Threshold, direction: string, errorId: string | undefined)}
  {const value = $derived(values[field.field])}
  <div class="threshold-cell">
    <small class="cell-label" aria-hidden="true">{t(direction)}</small>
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
      {#if !pair.decimal}<span aria-hidden="true">{t('tiers-percent-symbol')}</span>{/if}
    </div>
  </div>
{/snippet}

<div role="group" aria-label={t('tiers-custom-limits')} data-setting={dwellField} tabindex="-1">
  <SettingsExpander title={t('tiers-custom-limits')} {summary} note={modifiedNote} statusLine
    reserveStatus={drowsyAvailable ? statusReserve : undefined}
    {expanded} onRequestExpanded={(value) => { expanded = value; }}>
    {#snippet icon()}<Icon name="settings" />{/snippet}
    <div class="limits-container">
      <div class="limits-layout">
        <div class="duration-row">
          <span>{t('tiers-drowsy-dwell')}</span>
          <Select hideLabel label={t('tiers-drowsy-dwell')} value={optionValue(values[dwellField])}
            options={dwellOptions} placeholder={optionValue(values[dwellField]) === '' ? t('tiers-setting-unavailable') : undefined}
            disabled={editorDisabled}
            onRequestChange={(value) => { if (!busy) stage(dwellField, Number(value)); }} />
        </div>

        <div class="thresholds" role="group" aria-label={t('tiers-custom-limits')}>
          <small class="column-enter">{t('tiers-column-enter')}</small>
          <small class="column-leave">{t('tiers-column-leave')}</small>
          {#key editorVersion}
            {#each DROWSY_PAIRS as pair (pair.id)}
              {const error = $derived(pairError(pair))}
              {const errorId = $derived(error ? `${id}-${pair.id}-error` : undefined)}
              <div class="metric-pair" role="group" aria-labelledby={`${id}-${pair.id}`}>
                <div class="metric-label">
                  <span id={`${id}-${pair.id}`}>{t(pair.metric)}</span>
                  {#if pair.decimal}
                    <small class="caption" id={busyCoresHelpId}>
                      {t('tiers-metric-busy-cores-description')}<br />
                      {t('tiers-busy-cores-help', { floor: formatNumber(BUSY_CORE_FLOOR_PCT, 'percent') })}
                    </small>
                  {/if}
                </div>
                {@render thresholdCell(pair, pair.enter, 'tiers-label-enter', errorId)}
                {@render thresholdCell(pair, pair.exit, 'tiers-label-leave', errorId)}
                <p class="pair-error pt-number-error" id={errorId}>
                  {#each pairErrorTexts(pair) as text}<span class="pair-error-sizer" aria-hidden="true">{text}</span>{/each}
                  <span class="pair-error-text">{error ? errorText(error) : ''}</span>
                </p>
              </div>
            {/each}
          {/key}
        </div>

        <div class="duration-row">
          <span>{t('tiers-confirm-leave')}</span>
          <Select hideLabel label={t('tiers-confirm-leave')} value={optionValue(values[confirmField])}
            options={confirmOptions} placeholder={optionValue(values[confirmField]) === '' ? t('tiers-setting-unavailable') : undefined}
            disabled={editorDisabled}
            onRequestChange={(value) => { if (!busy) stage(confirmField, Number(value)); }} />
        </div>
        <small class="caption">{t('tiers-gap-rule')}</small>
        {#if typeof serverError === 'string'}
          <p class="pair-error pt-number-error">{errorText(serverError)}</p>
        {/if}
        <div class="u-sr-only" role="status" aria-live="polite" aria-atomic="true">
          {liveError ? errorText(liveError) : ''}
        </div>
        <div class="actions">
          <Button variant="standard" aria-disabled={resetUnavailable || undefined} onclick={reset}>
            {t('tiers-reset-balanced')}
          </Button>
          <Button variant="accent" bind:element={saveButton} aria-disabled={saveUnavailable || undefined}
            aria-label={t(needsReview ? 'tiers-review-limits' : replacement ? 'tiers-save' : 'tiers-save-limits')}
            onclick={save}>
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
        {const current = $derived(confirmed[field])}
        {const proposed = $derived(changes[field])}
        {const operation = $derived(replacement?.patches[field])}
        {#if operation || proposed !== undefined || current !== draftSnapshot.desired_settings.values[field]?.value}
          {const setting = $derived(reviewSetting(field))}
          <dt>{t(setting.label)}</dt>
          <dd>
            {drowsyAvailable ? formatSetting(current, setting.format) : t('tiers-setting-unavailable')}
            {#if proposed !== undefined}<br /><span>{t('ui-draft-value', { value: setting.format(proposed) })}</span>{/if}
            {#if operation?.op === 'inherit'}<br /><span>{t('tiers-draft-inherit')}</span>
            {:else if operation?.op === 'override' && typeof operation.value === 'number'}
              <br /><span>{t('ui-draft-value', { value: setting.format(operation.value) })}</span>
            {/if}
          </dd>
        {/if}
      {/each}
    </dl>
  </Dialog>
{/if}

<h2 class="group-heading">{t('tiers-manual-heading')}</h2>
<SettingsCard title={t('tiers-manual-title')} description={t('tiers-manual-unavailable')}>
  {#snippet icon()}<Icon name="pause" />{/snippet}
</SettingsCard>

<style>
  .tier-overview {
    display: grid;
    gap: var(--space-2);
    margin: 0;
  }

  .tier-overview > div {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-3);
  }

  .tier-overview dt {
    flex: 1 1 min-content;
    font-weight: var(--weight-semibold);
  }

  .tier-overview dd {
    flex: 3 1 var(--settings-card-content-min-inline-size);
    margin-inline-start: 0;
  }

  .presets {
    padding-inline: var(--space-4);
    padding-block: var(--space-1);
  }

  /* Margin 1,30,0,6 of SettingsSectionHeaderTextBlockStyle, less the 4 px gap of the .rows grid. */
  .group-heading {
    margin-block: calc(var(--section-heading-space-before) - var(--space-1))
      calc(var(--section-heading-space-after) - var(--space-1));
    margin-inline-start: var(--section-heading-inset);
  }

  .card-control,
  .limits-layout {
    display: grid;
    gap: var(--space-3);
  }

  .card-control {
    justify-items: start;
  }

  .card-select {
    inline-size: var(--settings-card-content-min-inline-size);
    max-inline-size: 100%;
  }

  .away-card {
    contain: inline-size;
  }

  .away-select {
    inline-size: calc(2 * var(--settings-card-content-min-inline-size) + var(--space-6));
  }

  .limits-container {
    container: drowsy-limits / inline-size;
  }

  .caption {
    display: block;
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

  .cell-label {
    display: none;
  }

  /* Always rendered, sized to the longest message, so a validation message never moves the rows below it (#212). */
  .pair-error {
    display: grid;
    grid-column: 1 / -1;
    margin-block: 0;
  }

  .pair-error-sizer,
  .pair-error-text {
    grid-area: 1 / 1;
  }

  .pair-error-sizer {
    visibility: hidden;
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

  @container drowsy-limits (inline-size < 18rem) {
    .thresholds {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
