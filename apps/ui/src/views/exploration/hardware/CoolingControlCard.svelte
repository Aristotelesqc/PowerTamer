<script lang="ts">
  import Button from '../../../components/Button.svelte';
  import CurvePreview from '../../../components/CurvePreview.svelte';
  import MetricBar from '../../../components/MetricBar.svelte';
  import NumberInput from '../../../components/NumberInput.svelte';
  import PopupMenu from '../../../components/PopupMenu.svelte';
  import Select from '../../../components/Select.svelte';
  import ToggleSwitch from '../../../components/ToggleSwitch.svelte';
  import type { Reading } from '../../../exploration/scenarios';
  import { formatNumber, t } from '../../../i18n.svelte';
  import { readingText, rpm as formatRpm } from '../measurements';
  import CoolingIcons from './CoolingIcons.svelte';
  import { clamp, type FanControl } from './cooling-model';

  interface CurveOption {
    value: string;
    label: string;
  }

  let {
    control,
    target,
    percent,
    rpm,
    preview,
    curveOptions,
    canWrite,
    onUpdate,
    canRollback,
    onCalibrate,
    onRollback,
    onResetTuning,
  }: {
    control: FanControl;
    /** Setpoint (demand after limits). The speed below follows it through the step limits. */
    target: number | null;
    percent: number | null;
    rpm: Reading<number>;
    /** The assigned graph curve with the operating point, or null (manual, mixed or unassigned). */
    preview: {
      sample: (temperature: number) => number;
      temperature: number | null;
      demand: number | null;
      points: readonly { temperature: number; demand: number }[];
    } | null;
    curveOptions: readonly CurveOption[];
    canWrite: boolean;
    onUpdate: (patch: Partial<FanControl>) => void;
    /** True when an accepted calibration can still be rolled back. */
    canRollback: boolean;
    /** Opens the calibration dialog; thresholds change only when it is accepted. */
    onCalibrate: () => void;
    onRollback: () => void;
    onResetTuning: () => void;
  } = $props();

  let renaming = $state(false);
  let draftName = $state('');
  // Illustrative only: the unit changes how the manual command is entered, never what a device receives.
  let manualUnit = $state<'percent' | 'rpm'>('percent');

  const displayName = $derived(control.customName ?? (control.nameKey ? t(control.nameKey) : control.id));
  const percentText = $derived(
    !control.enabled
      ? t('cooling-control-off')
      : percent !== null
        ? t('cooling-unit-percent', { value: formatNumber(Math.round(percent * 10) / 10) })
        : t('exploration-reading-unavailable'),
  );
  const targetText = $derived(
    !control.enabled
      ? t('cooling-control-off')
      : target !== null
        ? t('cooling-unit-percent', { value: formatNumber(Math.round(target * 10) / 10) })
        : t('exploration-reading-unavailable'),
  );
  const rpmText = $derived(
    !control.enabled
      ? formatRpm(0)
      : readingText(rpm, formatRpm),
  );

  const manualUnitOptions = $derived([
    { value: 'percent', label: t('cooling-manual-unit-percent') },
    { value: 'rpm', label: t('cooling-manual-unit-rpm') },
  ]);

  const menuItems = $derived([
    {
      id: 'manual',
      kind: 'checkbox' as const,
      checked: control.manualMode,
      label: t('cooling-action-manual-override'),
      disabled: !canWrite,
    },
    { id: 'calibrate', label: t('cooling-action-calibrate'), disabled: !canWrite },
    { id: 'rollback', label: t('cooling-action-rollback-calibration'), disabled: !canWrite || !canRollback },
    { id: 'rename', label: t('cooling-action-rename'), disabled: !canWrite },
    { id: 'sep', kind: 'separator' as const },
    { id: 'reset', label: t('cooling-action-reset-tuning'), disabled: !canWrite },
  ]);

  function handleMenuAction(id: string): void {
    if (id === 'manual') {
      onUpdate({ manualMode: !control.manualMode, enabled: true });
    } else if (id === 'calibrate') {
      onCalibrate();
    } else if (id === 'rollback') {
      onRollback();
    } else if (id === 'rename') {
      draftName = displayName;
      renaming = true;
    } else if (id === 'reset') {
      onResetTuning();
    }
  }

  function commitRename(): void {
    const trimmed = draftName.trim();
    if (trimmed) onUpdate({ customName: trimmed });
    renaming = false;
  }

  function numberError(min: number, max: number): string {
    return t('cooling-number-bounds', { min: formatNumber(min), max: formatNumber(max) });
  }
</script>

<article class="control-card" data-inactive={!control.enabled || !canWrite || undefined}>
  <header class="card-head">
    <span class="card-icon" aria-hidden="true">
      <CoolingIcons name="fan" />
    </span>
    {#if renaming}
      <form class="rename-form" onsubmit={(event) => { event.preventDefault(); commitRename(); }}>
        <input
          class="rename-input"
          type="text"
          aria-label={t('cooling-rename-label')}
          bind:value={draftName}
          onkeydown={(event) => {
            if (event.key === 'Escape') {
              event.stopPropagation();
              renaming = false;
            }
          }}
        />
        <Button type="submit" variant="subtle">{t('cooling-rename-save')}</Button>
      </form>
    {:else}
      <h3 class="card-title" title={displayName}><bdi>{displayName}</bdi></h3>
    {/if}
    <div class="card-menu">
      <PopupMenu
        label={t('cooling-control-actions', { name: displayName })}
        items={menuItems}
        variant="subtle"
        compact
        iconOnly
        onRequestAction={handleMenuAction}
      />
    </div>
  </header>

  <div class="assign-row">
    <ToggleSwitch
      hideStateLabel
      checked={control.enabled}
      disabled={!canWrite}
      label={t('cooling-control-enable', { name: displayName })}
      onLabel={t('ui-on')}
      offLabel={t('ui-off')}
      onRequestChange={(checked) => onUpdate({ enabled: checked })}
    />
    <div class="assign-control">
      {#if control.manualMode}
        <div class="manual-box">
          <Select
            size="compact"
            hideLabel
            label={t('cooling-manual-unit-label', { name: displayName })}
            value={manualUnit}
            options={manualUnitOptions}
            disabled={!canWrite || !control.enabled}
            onRequestChange={(value) => { manualUnit = value === 'rpm' ? 'rpm' : 'percent'; }}
          />
          {#if manualUnit === 'rpm'}
            <NumberInput
              compact
              hideLabel
              inlineErrors={false}
              label={t('cooling-control-manual-speed-rpm', { name: displayName })}
              value={Math.round(control.manualPercent * control.maxRpm / 100)}
              min={0}
              max={control.maxRpm}
              step={10}
              disabled={!canWrite || !control.enabled}
              errorMessage={() => numberError(0, control.maxRpm)}
              rejectionMessage={() => numberError(0, control.maxRpm)}
              onRequestChange={(value) => onUpdate({ manualPercent: clamp(Math.round(value * 100 / control.maxRpm), 0, 100) })}
            />
          {:else}
            <NumberInput
              compact
              hideLabel
              inlineErrors={false}
              label={t('cooling-control-manual-speed', { name: displayName })}
              value={control.manualPercent}
              min={0}
              max={100}
              step={1}
              disabled={!canWrite || !control.enabled}
              errorMessage={() => numberError(0, 100)}
              rejectionMessage={() => numberError(0, 100)}
              onRequestChange={(value) => onUpdate({ manualPercent: clamp(Math.round(value), 0, 100) })}
            />
          {/if}
          <span class="manual-tag">{t('cooling-manual-tag')}</span>
        </div>
      {:else}
        <Select
          size="compact"
          hideLabel
          label={t('cooling-control-curve', { name: displayName })}
          value={control.curveId ?? ''}
          placeholder={t('cooling-curve-unassigned')}
          options={curveOptions}
          disabled={!canWrite || !control.enabled}
          onRequestChange={(value) => onUpdate({ curveId: value || null })}
        />
      {/if}
    </div>
  </div>

  <div class="readout-row u-tabular">
    <strong class="readout-pct">{percentText}</strong>
    <span class="readout-rpm">{rpmText}</span>
  </div>

  <div class="readout-target">
    <MetricBar
      label={t('cooling-target-label')}
      value={control.enabled ? (target ?? 0) : 0}
      valueText={targetText}
    />
  </div>

  {#if preview && !control.manualMode}
    <div class="curve-preview">
      <CurvePreview
        label={t('cooling-control-curve-preview', { name: displayName })}
        sample={preview.sample}
        temperature={preview.temperature}
        demand={preview.demand}
        points={preview.points}
      />
    </div>
  {/if}

  <footer class="card-footer">
    <div class="footer-meta">
      <span class="status-note">
        {control.calibrated ? t('cooling-calibrated') : t('cooling-uncalibrated')}
      </span>
      <details class="tuning-details">
        <summary class="tuning-summary">
          <span class="tuning-chevron" aria-hidden="true">&#xE70D;</span>
          <span>{t('cooling-tuning-summary')}</span>
        </summary>
        <div class="tuning-grid">
          <NumberInput
            compact
            label={t('cooling-tuning-step-up')}
            value={control.stepUpPctPerSec}
            min={1}
            max={50}
            disabled={!canWrite}
            errorMessage={() => numberError(1, 50)}
            rejectionMessage={() => numberError(1, 50)}
            onRequestChange={(val) => onUpdate({ stepUpPctPerSec: clamp(Math.round(val), 1, 50) })}
          />
          <NumberInput
            compact
            label={t('cooling-tuning-step-down')}
            value={control.stepDownPctPerSec}
            min={1}
            max={50}
            disabled={!canWrite}
            errorMessage={() => numberError(1, 50)}
            rejectionMessage={() => numberError(1, 50)}
            onRequestChange={(val) => onUpdate({ stepDownPctPerSec: clamp(Math.round(val), 1, 50) })}
          />
          <NumberInput
            compact
            label={t('cooling-tuning-start')}
            value={control.startPct}
            min={0}
            max={100}
            disabled={!canWrite}
            errorMessage={() => numberError(0, 100)}
            rejectionMessage={() => numberError(0, 100)}
            onRequestChange={(val) => {
              const startPct = clamp(Math.round(val), 0, 100);
              onUpdate({ startPct, stopPct: Math.min(control.stopPct, startPct) });
            }}
          />
          <NumberInput
            compact
            label={t('cooling-tuning-stop')}
            value={control.stopPct}
            min={0}
            max={control.startPct}
            disabled={!canWrite}
            errorMessage={() => numberError(0, control.startPct)}
            rejectionMessage={() => numberError(0, control.startPct)}
            onRequestChange={(val) => onUpdate({ stopPct: clamp(Math.round(val), 0, control.startPct) })}
          />
          <NumberInput
            compact
            label={t('cooling-tuning-offset')}
            value={control.offsetPct}
            min={-50}
            max={50}
            disabled={!canWrite}
            errorMessage={() => numberError(-50, 50)}
            rejectionMessage={() => numberError(-50, 50)}
            onRequestChange={(val) => onUpdate({ offsetPct: clamp(Math.round(val), -50, 50) })}
          />
          <NumberInput
            compact
            label={t('cooling-tuning-min')}
            value={control.minPct}
            min={0}
            max={control.maxPct}
            disabled={!canWrite}
            errorMessage={() => numberError(0, control.maxPct)}
            rejectionMessage={() => numberError(0, control.maxPct)}
            onRequestChange={(val) => onUpdate({ minPct: clamp(Math.round(val), 0, control.maxPct) })}
          />
          <NumberInput
            compact
            label={t('cooling-tuning-max')}
            value={control.maxPct}
            min={control.minPct}
            max={100}
            disabled={!canWrite}
            errorMessage={() => numberError(control.minPct, 100)}
            rejectionMessage={() => numberError(control.minPct, 100)}
            onRequestChange={(val) => onUpdate({ maxPct: clamp(Math.round(val), control.minPct, 100) })}
          />
        </div>
      </details>
    </div>
  </footer>
</article>

<style>
  .control-card {
    container-type: inline-size;
    box-sizing: border-box;
    display: grid;
    gap: var(--space-3);
    padding: var(--space-4);
    border: var(--stroke-width) solid var(--stroke-card);
    border-radius: var(--radius-control);
    background-color: var(--surface-card);
    color: var(--text-primary);
    min-inline-size: 0;

    &[data-inactive="true"] {
      background-color: var(--surface-card-secondary);
    }
  }

  .card-head {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--space-2);
    min-inline-size: 0;
  }

  .card-icon {
    display: grid;
    place-items: center;
    inline-size: var(--space-5);
    block-size: var(--space-5);
    color: var(--text-primary);
  }

  .card-title {
    margin: 0;
    min-inline-size: 0;
    font-size: var(--text-size-body-strong);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-body-strong);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: clip;
    overflow-wrap: anywhere;
  }

  .rename-form {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    min-inline-size: 0;
  }

  .rename-input {
    box-sizing: border-box;
    flex: 1 1 auto;
    min-inline-size: 0;
    min-block-size: var(--control-min-block-size);
    padding-block: var(--button-padding-block-start) var(--button-padding-block-end);
    padding-inline: var(--space-2);
    border: var(--stroke-width) solid var(--stroke-control-strong);
    border-radius: var(--radius-control);
    background-color: var(--control-fill-input-active);
    color: var(--text-primary);
    font: inherit;
  }

  .card-menu {
    justify-self: end;
  }

  .assign-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    min-inline-size: 0;
  }

  .assign-control {
    flex: 1 1 var(--cooling-control-number-inline-size);
    min-inline-size: 0;
  }

  .manual-box {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .manual-tag {
    color: var(--accent-text);
    font-size: var(--text-size-caption);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-caption);
  }

  .readout-row {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-2);
    padding-block: var(--space-1);
    border-block-start: var(--stroke-width) solid var(--stroke-divider);
  }

  .readout-pct {
    font-family: var(--font-display);
    font-size: var(--text-size-subtitle);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-subtitle);
  }

  .readout-target {
    color: var(--text-secondary);
    font-size: var(--text-size-caption);
    line-height: var(--leading-caption);
  }

  .curve-preview {
    inline-size: 100%;
    max-inline-size: calc(var(--cooling-sparkline-block-size) * 3);
  }

  .readout-rpm {
    color: var(--text-secondary);
    font-size: var(--text-size-body);
    line-height: var(--leading-body);
  }

  .card-footer {
    border-block-start: var(--stroke-width) solid var(--stroke-divider);
    padding-block-start: var(--space-2);
  }

  .footer-meta {
    display: grid;
    gap: var(--space-2);
  }

  .status-note {
    color: var(--text-secondary);
    font-size: var(--text-size-caption);
    line-height: var(--leading-caption);
  }

  .tuning-details {
    min-inline-size: 0;
  }

  .tuning-summary {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    list-style: none;
    color: var(--accent-text);
    font-size: var(--text-size-caption);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-caption);
    cursor: pointer;
    border-radius: var(--radius-control);

    &::marker {
      content: "";
    }
  }

  .tuning-chevron {
    display: inline-grid;
    place-items: center;
    font-family: var(--font-symbol);
    font-size: var(--text-size-caption);
    rotate: -90deg;
  }

  .tuning-chevron:dir(rtl) {
    rotate: 90deg;
  }

  .tuning-details[open] .tuning-chevron {
    rotate: 0deg;
  }

  @media (prefers-reduced-motion: no-preference) {
    .tuning-chevron {
      transition: rotate var(--motion-duration-fast) var(--motion-ease-standard);
    }
  }

  .tuning-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--cooling-control-number-inline-size)), 1fr));
    gap: var(--space-2);
    margin-block-start: var(--space-3);
    padding-block-start: var(--space-3);
    border-block-start: var(--stroke-width) solid var(--stroke-divider);
  }
</style>
