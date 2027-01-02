<script lang="ts">
  import Button from '../../../components/Button.svelte';
  import NumberInput from '../../../components/NumberInput.svelte';
  import Select from '../../../components/Select.svelte';
  import { formatList, formatNumber, t } from '../../../i18n.svelte';
  import Icon from '../../../components/Icon.svelte';
  import {
    buildCurveSvgPath,
    clamp,
    type CurveInterpolation,
    type CurvePoint,
    type GraphCurve,
  } from './cooling-model';

  interface SensorOption {
    value: string;
    label: string;
  }

  let {
    curve,
    headingId,
    outputPercent,
    inputTemp,
    sensorOptions,
    boundControlNames,
    canWrite,
    onUpdate,
    onClose,
  }: {
    curve: GraphCurve;
    headingId: string;
    outputPercent: number | null;
    inputTemp: number | null | undefined;
    sensorOptions: readonly SensorOption[];
    boundControlNames: readonly string[];
    canWrite: boolean;
    onUpdate: (patch: Partial<GraphCurve>) => void;
    onClose: () => void;
  } = $props();

  const PLOT_W = 240;
  const PLOT_H = 140;
  const TICKS = [0, 20, 40, 60, 80, 100] as const;

  let selectedIndex = $state(0);
  let draggingIndex = $state<number | null>(null);
  let svgElement = $state<SVGSVGElement>();
  let nameDraft = $state('');
  let lastCurveId = $state('');

  const displayName = $derived(curve.customName ?? (curve.nameKey ? t(curve.nameKey) : curve.id));

  $effect(() => {
    if (curve.id !== lastCurveId) {
      lastCurveId = curve.id;
      nameDraft = displayName;
      selectedIndex = 0;
    } else if (selectedIndex >= curve.points.length) {
      selectedIndex = Math.max(0, curve.points.length - 1);
    }
  });

  const safeIndex = $derived(clamp(selectedIndex, 0, Math.max(0, curve.points.length - 1)));
  const selectedPoint = $derived(curve.points[safeIndex] ?? { temp: 40, speed: 40 });
  const tempMin = $derived(safeIndex > 0 ? curve.points[safeIndex - 1]!.temp + 1 : 0);
  const tempMax = $derived(safeIndex < curve.points.length - 1 ? curve.points[safeIndex + 1]!.temp - 1 : 100);

  const svgGeom = $derived(buildCurveSvgPath(curve.points, curve.interpolation, PLOT_W, PLOT_H));

  const liveX = $derived(inputTemp !== null && inputTemp !== undefined ? (clamp(inputTemp, 0, 100) / 100) * PLOT_W : null);
  const liveY = $derived(outputPercent !== null ? PLOT_H - (clamp(outputPercent, 0, 100) / 100) * PLOT_H : null);

  const interpolationOptions = $derived([
    { value: 'linear', label: t('cooling-interp-linear') },
    { value: 'smooth', label: t('cooling-interp-smooth') },
  ]);

  const toX = (temp: number) => (clamp(temp, 0, 100) / 100) * PLOT_W;
  const toY = (speed: number) => PLOT_H - (clamp(speed, 0, 100) / 100) * PLOT_H;

  function clientToPlot(clientX: number, clientY: number): { temp: number; speed: number } | null {
    if (!svgElement) return null;
    const ctm = svgElement.getScreenCTM();
    if (!ctm) return null;
    const pt = svgElement.createSVGPoint();
    pt.x = clientX;
    pt.y = clientY;
    const mapped = pt.matrixTransform(ctm.inverse());
    const temp = Math.round(clamp((mapped.x / PLOT_W) * 100, 0, 100));
    const speed = Math.round(clamp(((PLOT_H - mapped.y) / PLOT_H) * 100, 0, 100));
    return { temp, speed };
  }

  function updatePoint(index: number, nextTemp: number, nextSpeed: number): void {
    const prev = index > 0 ? curve.points[index - 1]!.temp + 1 : 0;
    const next = index < curve.points.length - 1 ? curve.points[index + 1]!.temp - 1 : 100;
    const clampedTemp = clamp(Math.round(nextTemp), prev, next);
    const clampedSpeed = clamp(Math.round(nextSpeed), 0, 100);
    const updated = curve.points.map((point, idx) =>
      idx === index ? { temp: clampedTemp, speed: clampedSpeed } : point,
    );
    onUpdate({ points: updated });
  }

  function handlePlotPointerDown(event: PointerEvent & { currentTarget: SVGSVGElement }): void {
    if (!canWrite) return;
    const target = event.target as Element | null;
    const handle = target?.closest<SVGGElement>('[data-point-index]');
    if (handle) {
      const idx = Number(handle.dataset.pointIndex);
      if (Number.isInteger(idx)) {
        selectedIndex = idx;
        draggingIndex = idx;
        event.currentTarget.setPointerCapture(event.pointerId);
        handle.focus();
      }
      return;
    }

    if (curve.points.length >= 16) return;
    const coords = clientToPlot(event.clientX, event.clientY);
    if (!coords) return;
    if (curve.points.some((point) => Math.abs(point.temp - coords.temp) < 1)) return;
    const nextPoints: CurvePoint[] = [...curve.points, coords].sort((a, b) => a.temp - b.temp);
    const insertedIdx = nextPoints.findIndex((p) => p.temp === coords.temp);
    selectedIndex = Math.max(0, insertedIdx);
    onUpdate({ points: nextPoints });
  }

  function handlePlotPointerMove(event: PointerEvent): void {
    if (draggingIndex === null || !canWrite) return;
    const coords = clientToPlot(event.clientX, event.clientY);
    if (!coords) return;
    updatePoint(draggingIndex, coords.temp, coords.speed);
  }

  function handlePlotPointerUp(event: PointerEvent & { currentTarget: SVGSVGElement }): void {
    if (draggingIndex !== null) {
      draggingIndex = null;
      if (event.currentTarget.hasPointerCapture(event.pointerId)) {
        event.currentTarget.releasePointerCapture(event.pointerId);
      }
    }
  }

  function addPointButton(): void {
    if (!canWrite || curve.points.length >= 16) return;
    let bestIdx = 0;
    let bestGap = -1;
    for (let i = 0; i < curve.points.length - 1; i += 1) {
      const gap = curve.points[i + 1]!.temp - curve.points[i]!.temp;
      if (gap > bestGap) {
        bestGap = gap;
        bestIdx = i;
      }
    }
    if (bestGap < 2) return;
    const p0 = curve.points[bestIdx]!;
    const p1 = curve.points[bestIdx + 1]!;
    const mid: CurvePoint = {
      temp: Math.round((p0.temp + p1.temp) / 2),
      speed: Math.round((p0.speed + p1.speed) / 2),
    };
    const nextPoints = [...curve.points];
    nextPoints.splice(bestIdx + 1, 0, mid);
    selectedIndex = bestIdx + 1;
    onUpdate({ points: nextPoints });
  }

  function removePointButton(): void {
    if (!canWrite || curve.points.length <= 2) return;
    const nextPoints = curve.points.filter((_, idx) => idx !== safeIndex);
    selectedIndex = Math.max(0, Math.min(safeIndex, nextPoints.length - 1));
    onUpdate({ points: nextPoints });
  }

  function handlePointKeydown(index: number, event: KeyboardEvent): void {
    if (!canWrite) return;
    const step = event.shiftKey ? 5 : 1;
    const point = curve.points[index];
    if (!point) return;
    switch (event.key) {
      case 'ArrowLeft':
        event.preventDefault();
        updatePoint(index, point.temp - step, point.speed);
        break;
      case 'ArrowRight':
        event.preventDefault();
        updatePoint(index, point.temp + step, point.speed);
        break;
      case 'ArrowUp':
        event.preventDefault();
        updatePoint(index, point.temp, point.speed + step);
        break;
      case 'ArrowDown':
        event.preventDefault();
        updatePoint(index, point.temp, point.speed - step);
        break;
      case 'Delete':
      case 'Backspace':
        event.preventDefault();
        selectedIndex = index;
        removePointButton();
        break;
    }
  }

  function numberError(min: number, max: number): string {
    return t('cooling-number-bounds', { min: formatNumber(min), max: formatNumber(max) });
  }
</script>

<div class="editor">
  <header class="editor-head">
    <div class="editor-title-group">
      <span class="editor-icon" aria-hidden="true"><Icon name="curve-graph" /></span>
      <h2 class="editor-title" id={headingId} tabindex="-1">{t('cooling-editor-title')}</h2>
    </div>
    <Button variant="subtle" aria-label={t('cooling-editor-close')} onclick={onClose}>
      <span class="close-icon" aria-hidden="true"><Icon name="dismiss" /></span>
    </Button>
  </header>

  <div class="editor-fields">
    <div class="field-group">
      <label class="field-label" for="{headingId}-name">{t('cooling-editor-name')}</label>
      <input
        id="{headingId}-name"
        class="text-input"
        type="text"
        disabled={!canWrite}
        value={nameDraft}
        oninput={(event) => {
          nameDraft = event.currentTarget.value;
          const trimmed = nameDraft.trim();
          if (trimmed) onUpdate({ customName: trimmed });
        }}
      />
    </div>

    <div class="field-pair">
      <Select
        size="compact"
        label={t('cooling-editor-source')}
        value={curve.sourceId}
        options={sensorOptions}
        disabled={!canWrite}
        onRequestChange={(value) => onUpdate({ sourceId: value })}
      />
      <Select
        size="compact"
        label={t('cooling-editor-interpolation')}
        value={curve.interpolation}
        options={interpolationOptions}
        disabled={!canWrite}
        onRequestChange={(value) => onUpdate({ interpolation: value as CurveInterpolation })}
      />
    </div>

    <p class="bound-note">
      {#if boundControlNames.length > 0}
        {t('cooling-editor-bound', { controls: formatList(boundControlNames) })}
      {:else}
        {t('cooling-editor-unbound')}
      {/if}
    </p>
  </div>

  <div class="plot-box">
    <div class="plot-status u-tabular">
      <span>{t('cooling-editor-live-label')}</span>
      <strong>
        {inputTemp !== null && inputTemp !== undefined
          ? t('exploration-unit-celsius', { value: formatNumber(Math.round(inputTemp * 10) / 10) })
          : t('exploration-reading-unavailable')}
        {' · '}
        {outputPercent !== null
          ? t('cooling-unit-percent', { value: formatNumber(Math.round(outputPercent * 10) / 10) })
          : t('exploration-reading-unavailable')}
      </strong>
    </div>

    <svg
      bind:this={svgElement}
      class="plot-svg"
      viewBox="-26 -10 282 174"
      role="application"
      aria-label={t('cooling-editor-graph-label', { name: displayName })}
      onpointerdown={handlePlotPointerDown}
      onpointermove={handlePlotPointerMove}
      onpointerup={handlePlotPointerUp}
      onpointercancel={handlePlotPointerUp}
    >
      {#each TICKS as tick (tick)}
        {const gx = $derived(toX(tick))}
        {const gy = $derived(toY(tick))}
        <line class="plot-grid" x1="0" y1={gy} x2={PLOT_W} y2={gy} />
        <line class="plot-grid" x1={gx} y1="0" x2={gx} y2={PLOT_H} />
        <text class="plot-tick plot-tick-y u-tabular" x="-6" y={gy + 3}>{tick}</text>
        <text class="plot-tick plot-tick-x u-tabular" x={gx} y={PLOT_H + 14}>{tick}</text>
      {/each}

      <rect class="plot-frame" x="0" y="0" width={PLOT_W} height={PLOT_H} />
      <path class="plot-area" d={svgGeom.area} />
      <path class="plot-line" d={svgGeom.line} />

      {#if liveX !== null}
        <line class="plot-live-line" x1={liveX} y1="0" x2={liveX} y2={PLOT_H} />
      {/if}
      {#if liveX !== null && liveY !== null}
        <circle class="plot-live-dot" cx={liveX} cy={liveY} r="4.5" />
      {/if}

      {#each curve.points as point, idx (idx)}
        {const px = $derived(toX(point.temp))}
        {const py = $derived(toY(point.speed))}
        {const isSelected = $derived(idx === safeIndex)}
        <g
          class="plot-point"
          data-selected={isSelected ? 'true' : undefined}
          data-point-index={idx}
          role="slider"
          tabindex="0"
          aria-label={t('cooling-editor-point-handle', { index: formatNumber(idx + 1) })}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={point.speed}
          aria-valuetext={t('cooling-editor-point-valuetext', {
            temp: formatNumber(point.temp),
            speed: formatNumber(point.speed),
          })}
          onfocus={() => { selectedIndex = idx; }}
          onkeydown={(event) => handlePointKeydown(idx, event)}
        >
          <circle class="point-hit" cx={px} cy={py} r="10" />
          <circle class="point-knob" cx={px} cy={py} r={isSelected ? 5.5 : 4.2} />
        </g>
      {/each}
    </svg>
  </div>

  <div class="point-controls">
    <div class="point-inputs">
      <NumberInput
        compact
        label={t('cooling-editor-point-temp')}
        value={selectedPoint.temp}
        min={tempMin}
        max={tempMax}
        disabled={!canWrite}
        errorMessage={() => numberError(tempMin, tempMax)}
        rejectionMessage={() => numberError(tempMin, tempMax)}
        onRequestChange={(val) => updatePoint(safeIndex, val, selectedPoint.speed)}
      />
      <NumberInput
        compact
        label={t('cooling-editor-point-speed')}
        value={selectedPoint.speed}
        min={0}
        max={100}
        disabled={!canWrite}
        errorMessage={() => numberError(0, 100)}
        rejectionMessage={() => numberError(0, 100)}
        onRequestChange={(val) => updatePoint(safeIndex, selectedPoint.temp, val)}
      />
    </div>
    <div class="point-actions">
      <Button disabled={!canWrite || curve.points.length >= 16} onclick={addPointButton}>
        {t('cooling-editor-add-point')}
      </Button>
      <Button disabled={!canWrite || curve.points.length <= 2} onclick={removePointButton}>
        {t('cooling-editor-remove-point')}
      </Button>
    </div>
  </div>

  <p class="hysteresis-note">{t('cooling-editor-hysteresis-note')}</p>
</div>

<style>
  .editor {
    display: grid;
    gap: var(--space-4);
    color: var(--text-primary);
  }

  .editor-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding-block-end: var(--space-2);
    border-block-end: var(--stroke-width) solid var(--stroke-divider);
  }

  .editor-title-group {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-inline-size: 0;
  }

  .editor-icon,
  .close-icon {
    display: grid;
    place-items: center;
    inline-size: var(--space-4);
    block-size: var(--space-4);
  }

  .editor-title {
    margin: 0;
    font-family: var(--font-display);
    font-size: var(--text-size-subtitle);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-subtitle);
  }

  .editor-fields {
    display: grid;
    gap: var(--space-3);
  }

  .field-group {
    display: grid;
    gap: var(--space-1);
  }

  .field-label {
    font-size: var(--text-size-body);
    line-height: var(--leading-body);
  }

  .text-input {
    box-sizing: border-box;
    inline-size: 100%;
    min-block-size: var(--control-min-block-size);
    padding-block: var(--button-padding-block-start) var(--button-padding-block-end);
    padding-inline: var(--space-3);
    border: var(--stroke-width) solid var(--stroke-control);
    border-block-end-color: var(--stroke-control-strong);
    border-radius: var(--radius-control);
    background-color: var(--control-fill-default);
    color: var(--text-primary);
    font: inherit;

    &:focus {
      border-block-end-color: var(--accent-fill-default);
      background-color: var(--control-fill-input-active);
    }

    &:disabled {
      background-color: var(--control-fill-disabled);
      color: var(--text-disabled);
    }
  }

  .field-pair {
    display: grid;
    grid-template-columns: minmax(0, 1.4fr) minmax(0, 1fr);
    gap: var(--space-2);
  }

  .bound-note,
  .hysteresis-note {
    margin: 0;
    color: var(--text-secondary);
    font-size: var(--text-size-caption);
    line-height: var(--leading-caption);
  }

  .plot-box {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-3);
    border: var(--stroke-width) solid var(--stroke-card);
    border-radius: var(--radius-control);
    background-color: var(--surface-card-secondary);
  }

  .plot-status {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-2);
    font-size: var(--text-size-caption);
    line-height: var(--leading-caption);

    & > span {
      color: var(--text-secondary);
    }
  }

  .plot-svg {
    display: block;

    /* Its text is placed for a plot that starts on the left, whatever the language. */
    direction: ltr;
    inline-size: 100%;
    max-block-size: var(--cooling-plot-max-block-size);
    touch-action: none;
    user-select: none;
  }

  .plot-frame {
    fill: none;
    stroke: var(--stroke-control-strong);
    stroke-width: var(--stroke-width);
  }

  .plot-grid {
    stroke: var(--stroke-divider);
    stroke-width: var(--stroke-width);
  }

  .plot-tick {
    fill: var(--text-tertiary);
    font-size: var(--text-size-caption);
  }

  .plot-tick-y {
    text-anchor: end;
  }

  .plot-tick-x {
    text-anchor: middle;
  }

  .plot-area {
    fill: var(--cooling-accent-tint);
  }

  .plot-line {
    fill: none;
    stroke: var(--accent-fill-default);
    stroke-width: var(--focus-width);
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .plot-live-line {
    stroke: var(--text-secondary);
    stroke-width: var(--stroke-width);
    stroke-dasharray: var(--space-1) var(--space-1);
  }

  .plot-live-dot {
    fill: var(--accent-fill-default);
    stroke: var(--surface-card);
    stroke-width: var(--focus-width);
  }

  .plot-point {
    cursor: grab;

    &:focus-visible {
      outline: var(--focus-width) solid var(--focus-outer);
      outline-offset: var(--focus-offset);
    }
  }

  .point-hit {
    fill: transparent;
  }

  .point-knob {
    fill: var(--control-solid-fill);
    stroke: var(--accent-fill-default);
    stroke-width: var(--focus-width);
  }

  .plot-point[data-selected="true"] .point-knob {
    fill: var(--accent-fill-default);
    stroke: var(--text-on-accent-primary);
  }

  .point-controls {
    display: grid;
    gap: var(--space-3);
  }

  .point-inputs {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3) var(--space-4);
  }

  .point-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  @media (forced-colors: active) {
    .plot-line {
      stroke: Highlight;
    }

    .point-knob,
    .plot-live-dot {
      forced-color-adjust: none;
      fill: Highlight;
      stroke: Canvas;
    }
  }
</style>
