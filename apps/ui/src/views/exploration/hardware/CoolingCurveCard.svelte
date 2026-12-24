<script lang="ts">
  import Button from '../../../components/Button.svelte';
  import PopupMenu from '../../../components/PopupMenu.svelte';
  import Select from '../../../components/Select.svelte';
  import { formatNumber, t } from '../../../i18n.svelte';
  import CoolingIcons from './CoolingIcons.svelte';
  import {
    buildCurveSvgPath,
    clamp,
    type FanCurve,
    type MixCurveMode,
  } from './cooling-model';

  interface SensorOption {
    value: string;
    label: string;
  }

  interface CurveMemberInfo {
    id: string;
    name: string;
    percent: number | null;
  }

  let {
    curve,
    outputPercent,
    inputTemp,
    drivingCurveId,
    selected,
    sensorOptions,
    availableCurvesToAdd,
    memberInfos,
    canDelete,
    canWrite,
    onEdit,
    onUpdate,
    onDuplicate,
    onDelete,
  }: {
    curve: FanCurve;
    outputPercent: number | null;
    inputTemp: number | null | undefined;
    drivingCurveId?: string;
    selected: boolean;
    sensorOptions: readonly SensorOption[];
    availableCurvesToAdd: readonly SensorOption[];
    memberInfos: readonly CurveMemberInfo[];
    canDelete: boolean;
    canWrite: boolean;
    onEdit: (invoker: HTMLElement | undefined) => void;
    onUpdate: (patch: Partial<FanCurve>) => void;
    onDuplicate: () => void;
    onDelete: () => void;
  } = $props();

  let editButton = $state<HTMLButtonElement>();
  let sparkButton = $state<HTMLButtonElement>();
  let dotElement = $state<HTMLSpanElement>();

  $effect(() => {
    if (!dotElement || dotX === null || dotY === null) return;
    dotElement.style.setProperty('--dot-x', `${dotX}%`);
    dotElement.style.setProperty('--dot-y', `${dotY}%`);
  });

  const displayName = $derived(curve.customName ?? (curve.nameKey ? t(curve.nameKey) : curve.id));
  const percentText = $derived(
    outputPercent !== null
      ? t('cooling-unit-percent', { value: formatNumber(Math.round(outputPercent * 10) / 10) })
      : t('exploration-reading-unavailable'),
  );
  const tempText = $derived(
    inputTemp !== null && inputTemp !== undefined
      ? t('exploration-unit-celsius', { value: formatNumber(Math.round(inputTemp * 10) / 10) })
      : t('exploration-reading-unavailable'),
  );

  const svgGeom = $derived(
    curve.kind === 'graph'
      ? buildCurveSvgPath(curve.points, curve.interpolation, 240, 56)
      : { line: '', area: '' },
  );

  const dotX = $derived(inputTemp !== null && inputTemp !== undefined ? clamp(inputTemp, 0, 100) : null);
  const dotY = $derived(outputPercent !== null ? clamp(outputPercent, 0, 100) : null);

  const menuItems = $derived([
    ...(curve.kind === 'graph' ? [{ id: 'edit', label: t('cooling-action-edit-curve') }] : []),
    { id: 'duplicate', label: t('cooling-action-duplicate'), disabled: !canWrite },
    { id: 'delete', label: t('cooling-action-delete'), disabled: !canWrite || !canDelete },
  ]);

  const mixModes = $derived([
    { value: 'max', label: t('cooling-mix-max') },
    { value: 'min', label: t('cooling-mix-min') },
    { value: 'average', label: t('cooling-mix-average') },
    { value: 'sum', label: t('cooling-mix-sum') },
    ...(curve.kind === 'mix' && (curve.curveIds.length === 2 || curve.mode === 'difference')
      ? [{ value: 'difference', label: t('cooling-mix-difference') }]
      : []),
  ]);

  function handleMenuAction(id: string): void {
    if (id === 'edit') onEdit(editButton);
    else if (id === 'duplicate') onDuplicate();
    else if (id === 'delete') onDelete();
  }
</script>

<article class="curve-card" data-kind={curve.kind} data-selected={selected ? 'true' : undefined}>
  <div class="card-body">
    <header class="card-head">
      <span class="card-icon" aria-hidden="true">
        <CoolingIcons name={curve.kind === 'graph' ? 'curve-graph' : 'curve-mix'} />
      </span>
      <h3 class="card-title" title={displayName}><bdi>{displayName}</bdi></h3>
      <div class="card-menu">
        <PopupMenu
          label={t('cooling-curve-actions', { name: displayName })}
          items={menuItems}
          variant="subtle"
          compact
          iconOnly
          onRequestAction={handleMenuAction}
        />
      </div>
    </header>

    {#if curve.kind === 'graph'}
      <Select
        size="compact"
        hideLabel
        label={t('cooling-curve-source-label', { name: displayName })}
        value={curve.sourceId}
        options={sensorOptions}
        disabled={!canWrite}
        onRequestChange={(value) => onUpdate({ sourceId: value })}
      />

      <div class="graph-meta">
        <div class="graph-readout u-tabular">
          <strong class="readout-pct">{percentText}</strong>
          <span class="readout-temp">{tempText}</span>
        </div>
        <Button variant="subtle" bind:element={editButton} onclick={() => onEdit(editButton)}>
          {t('cooling-curve-edit')}
        </Button>
      </div>
    {:else}
      <div class="mix-controls">
        <Select
          size="compact"
          hideLabel
          label={t('cooling-curve-function-label', { name: displayName })}
          value={curve.mode}
          options={mixModes}
          disabled={!canWrite}
          onRequestChange={(value) => onUpdate({ mode: value as MixCurveMode })}
        />
        <Select
          size="compact"
          hideLabel
          label={t('cooling-curve-add-member', { name: displayName })}
          value=""
          placeholder={t('cooling-curve-add-placeholder')}
          options={availableCurvesToAdd}
          disabled={!canWrite || availableCurvesToAdd.length === 0 || curve.mode === 'difference'}
          onRequestChange={(value) => {
            if (value && !curve.curveIds.includes(value)) {
              onUpdate({ curveIds: [...curve.curveIds, value] });
            }
          }}
        />
      </div>

      <ul class="member-list" aria-label={t('cooling-curve-members-list', { name: displayName })}>
        {#each memberInfos as member (member.id)}
          <li class="member-item" data-driving={drivingCurveId === member.id ? 'true' : undefined}>
            <span class="member-name" dir="auto" title={member.name}>{member.name}</span>
            <span class="member-value u-tabular">
              {member.percent !== null
                ? t('cooling-unit-percent', { value: formatNumber(Math.round(member.percent * 10) / 10) })
                : t('exploration-reading-unavailable')}
            </span>
            <button
              class="member-remove"
              type="button"
              disabled={!canWrite || curve.curveIds.length <= (curve.kind === 'mix' && curve.mode === 'difference' ? 2 : 1)}
              aria-label={t('cooling-remove-member', { member: member.name })}
              onclick={() => onUpdate({ curveIds: curve.curveIds.filter((id) => id !== member.id) })}
            >
              <CoolingIcons name="close" />
            </button>
          </li>
        {/each}
      </ul>

      <footer class="mix-footer u-tabular">
        <span class="mix-footer-label">{t('cooling-output-label')}</span>
        <strong class="readout-pct">{percentText}</strong>
      </footer>
    {/if}
  </div>

  {#if curve.kind === 'graph'}
    <button
      class="sparkline-button"
      type="button"
      bind:this={sparkButton}
      aria-label={t('cooling-curve-open-editor', { name: displayName })}
      onclick={() => onEdit(sparkButton)}
    >
      <svg class="sparkline-svg" viewBox="0 0 240 56" preserveAspectRatio="none" aria-hidden="true" focusable="false">
        <line class="sparkline-grid" x1="0" y1="14" x2="240" y2="14" vector-effect="non-scaling-stroke" />
        <line class="sparkline-grid" x1="0" y1="28" x2="240" y2="28" vector-effect="non-scaling-stroke" />
        <line class="sparkline-grid" x1="0" y1="42" x2="240" y2="42" vector-effect="non-scaling-stroke" />
        {#if dotX !== null}
          <line
            class="sparkline-marker"
            x1={(dotX / 100) * 240}
            y1="0"
            x2={(dotX / 100) * 240}
            y2="56"
            vector-effect="non-scaling-stroke"
          />
        {/if}
        <path class="sparkline-area" d={svgGeom.area} />
        <path class="sparkline-line" d={svgGeom.line} vector-effect="non-scaling-stroke" />
      </svg>
      {#if dotX !== null && dotY !== null}
        <span class="sparkline-dot" bind:this={dotElement} aria-hidden="true"></span>
      {/if}
    </button>
  {/if}
</article>

<style>
  .curve-card {
    container-type: inline-size;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    border: var(--stroke-width) solid var(--stroke-card);
    border-radius: var(--radius-control);
    background-color: var(--surface-card);
    color: var(--text-primary);
    min-inline-size: 0;
    overflow: clip;

    &[data-selected="true"] {
      border-color: var(--accent-fill-default);
    }
  }

  .card-body {
    flex: 1 1 auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    min-inline-size: 0;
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

  .card-menu {
    justify-self: end;
  }

  .graph-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    min-inline-size: 0;
  }

  .graph-readout {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--space-1) var(--space-2);
    min-inline-size: 0;
  }

  .readout-pct {
    font-family: var(--font-display);
    font-size: var(--text-size-subtitle);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-subtitle);
  }

  .readout-temp {
    color: var(--text-secondary);
    font-size: var(--text-size-caption);
    line-height: var(--leading-caption);
  }

  .sparkline-button {
    /* The dot follows the curve, which does not turn in a right-to-left language. */
    direction: ltr;
    position: relative;
    display: block;
    inline-size: 100%;
    block-size: var(--cooling-sparkline-block-size);
    padding: 0;
    border: 0;
    border-block-start: var(--stroke-width) solid var(--stroke-divider);
    background-color: var(--surface-card-secondary);
    cursor: pointer;

    &:hover {
      background-color: var(--control-subtle-hover);
    }

    &:focus-visible {
      outline-offset: calc(-1 * var(--focus-width));
    }
  }

  .sparkline-svg {
    display: block;
    inline-size: 100%;
    block-size: 100%;
  }

  .sparkline-grid {
    stroke: var(--stroke-divider);
    stroke-width: var(--stroke-width);
  }

  .sparkline-marker {
    stroke: var(--text-tertiary);
    stroke-width: var(--stroke-width);
    stroke-dasharray: var(--space-1) var(--space-1);
  }

  .sparkline-area {
    fill: var(--cooling-accent-tint);
  }

  .sparkline-line {
    fill: none;
    stroke: var(--accent-fill-default);
    stroke-width: var(--focus-width);
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .sparkline-dot {
    --dot-x: 0%;
    --dot-y: 0%;

    position: absolute;
    inset-inline-start: var(--dot-x);
    inset-block-end: var(--dot-y);
    inline-size: var(--space-2);
    block-size: var(--space-2);
    border: var(--stroke-width) solid var(--surface-card);
    border-radius: var(--radius-full);
    background-color: var(--accent-fill-default);
    outline: var(--space-1) solid var(--cooling-accent-glow);
    translate: -50% 50%;
    pointer-events: none;
  }

  .mix-controls {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--cooling-control-number-inline-size)), 1fr));
    gap: var(--space-2);
  }

  .member-list {
    display: grid;
    gap: var(--space-1);
    max-block-size: var(--cooling-list-max-block-size);
    margin: 0;
    padding: 0;
    list-style: none;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-gutter: stable;
  }

  .member-item {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: center;
    gap: var(--space-2);
    padding-block: var(--space-1);
    padding-inline: var(--space-2);
    border-inline-start: var(--nav-indicator-inline-size) solid transparent;
    border-radius: var(--radius-control);
    background-color: var(--surface-card-secondary);
    font-size: var(--text-size-caption);
    line-height: var(--leading-caption);

    &[data-driving="true"] {
      border-inline-start-color: var(--accent-fill-default);
      background-color: var(--cooling-accent-tint);
    }
  }

  /* The name is cut at its own end (dir="auto") and stays at the start of the row. */
  .member-name {
    justify-self: start;
    min-inline-size: 0;
    max-inline-size: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .member-value {
    color: var(--text-secondary);
  }

  .member-item[data-driving="true"] .member-value {
    color: var(--accent-text);
    font-weight: var(--weight-semibold);
  }

  .member-remove {
    display: grid;
    place-items: center;
    inline-size: var(--space-6);
    block-size: var(--space-6);
    padding: 0;
    border: 0;
    border-radius: var(--radius-control);
    background-color: transparent;
    color: var(--text-secondary);
    cursor: pointer;

    &:disabled {
      color: var(--text-disabled);
      cursor: default;
    }

    &:hover:not(:disabled) {
      background-color: var(--control-subtle-hover);
      color: var(--text-primary);
    }
  }

  .mix-footer {
    margin-block-start: auto;
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-2);
    padding-block-start: var(--space-2);
    border-block-start: var(--stroke-width) solid var(--stroke-divider);
  }

  .mix-footer-label {
    color: var(--text-secondary);
    font-size: var(--text-size-caption);
    line-height: var(--leading-caption);
  }

  @media (forced-colors: active) {
    .curve-card[data-selected="true"] {
      border-color: Highlight;
      border-width: var(--focus-width);
    }

    .sparkline-line {
      stroke: Highlight;
    }

    .sparkline-dot {
      forced-color-adjust: none;
      background-color: Highlight;
      border-color: Canvas;
    }
  }
</style>
