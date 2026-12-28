<script lang="ts">
  import Button from '../../../components/Button.svelte';
  import PopupMenu from '../../../components/PopupMenu.svelte';
  import Select from '../../../components/Select.svelte';
  import type { Reading } from '../../../exploration/scenarios';
  import { amount, formatNumber, t } from '../../../i18n.svelte';
  import { celsius, readingText } from '../measurements';
  import Icon from '../../../components/Icon.svelte';
  import {
    clamp,
    CORE_COUNT,
    MAX_WINDOW_SEC,
    type AggregateGroup,
    type AggregateOperation,
    type CustomSensor,
    type SpatialMode,
    type TemporalMode,
  } from './cooling-model';

  interface SensorOption {
    value: string;
    label: string;
  }

  interface SensorMemberInfo {
    id: string;
    name: string;
    reading: Reading<number>;
  }

  let {
    sensor,
    reading,
    sourceOptions,
    availableSourcesToAdd,
    memberInfos,
    cores,
    canDelete,
    canWrite,
    onUpdate,
    onDuplicate,
    onDelete,
  }: {
    sensor: CustomSensor;
    reading: Reading<number>;
    sourceOptions: readonly SensorOption[];
    availableSourcesToAdd: readonly SensorOption[];
    memberInfos: readonly SensorMemberInfo[];
    /** Simulated per-core temperatures, shown when an aggregate sensor reads the processor cores. */
    cores: readonly number[] | null;
    canDelete: boolean;
    canWrite: boolean;
    onUpdate: (patch: Partial<CustomSensor>) => void;
    onDuplicate: () => void;
    onDelete: () => void;
  } = $props();

  const displayName = $derived(sensor.customName ?? (sensor.nameKey ? t(sensor.nameKey) : sensor.id));
  const valueText = $derived(readingText(reading, (val) => celsius(Math.round(val * 10) / 10)));

  const menuItems = $derived([
    { id: 'duplicate', label: t('cooling-action-duplicate'), disabled: !canWrite },
    { id: 'delete', label: t('cooling-action-delete'), disabled: !canWrite || !canDelete },
  ]);

  const spatialMode = $derived<SpatialMode>(
    sensor.kind === 'mix' ? sensor.mode : sensor.kind === 'aggregate' ? sensor.spatial : 'max',
  );
  const readsCores = $derived(sensor.kind === 'aggregate' && sensor.group === 'cores');
  const inputCount = $derived(
    readsCores ? CORE_COUNT : sensor.kind === 'time-avg' ? 1 : sensor.sourceIds.length,
  );
  const spatialModes = $derived([
    { value: 'max', label: t('cooling-mix-max') },
    { value: 'min', label: t('cooling-mix-min') },
    { value: 'average', label: t('cooling-mix-average') },
    ...(readsCores ? [] : [{ value: 'sum', label: t('cooling-mix-sum') }]),
    ...(!readsCores && (inputCount === 2 || spatialMode === 'difference')
      ? [{ value: 'difference', label: t('cooling-mix-difference') }]
      : []),
    ...(sensor.kind === 'aggregate' ? [] : [{ value: 'top-n', label: t('cooling-sensor-top-n') }]),
  ]);
  const temporalModes = $derived([
    { value: 'max', label: t('cooling-mix-max') },
    { value: 'min', label: t('cooling-mix-min') },
    { value: 'average', label: t('cooling-mix-average') },
  ]);
  const groupOptions = $derived([
    { value: 'sources', label: t('cooling-aggregate-group-sources') },
    { value: 'cores', label: t('cooling-aggregate-group-cores') },
  ]);
  const orderOptions = $derived([
    { value: 'space-first', label: t('cooling-aggregate-order-space-first') },
    { value: 'time-first', label: t('cooling-aggregate-order-time-first') },
  ]);
  const topCount = $derived(
    Math.min(sensor.kind === 'mix' ? sensor.topN : 1, Math.max(1, inputCount)),
  );
  const keptCount = $derived(
    sensor.kind === 'aggregate' ? Math.min(sensor.selectTop ?? inputCount, Math.max(1, inputCount)) : 0,
  );
  function setKept(next: number): void {
    onUpdate({ selectTop: next >= inputCount ? null : Math.max(1, next) });
  }
  // An aggregate keeps `keptCount` cores, so the strip highlights all of them.
  const highlighted = $derived(sensor.kind === 'aggregate' ? keptCount : topCount);
  const hottestFloor = $derived(
    cores ? [...cores].sort((a, b) => b - a)[Math.min(highlighted, cores.length) - 1] ?? 0 : 0,
  );

  function handleMenuAction(id: string): void {
    if (id === 'duplicate') onDuplicate();
    else if (id === 'delete') onDelete();
  }
</script>

<article class="sensor-card">
  <header class="card-head">
    <span class="card-icon" aria-hidden="true">
      <Icon name={sensor.kind === 'time-avg' ? 'sensor-average' : 'sensor-mix'} />
    </span>
    <h3 class="card-title" title={displayName}><bdi>{displayName}</bdi></h3>
    <div class="card-menu">
      <PopupMenu
        label={t('cooling-sensor-actions', { name: displayName })}
        items={menuItems}
        variant="subtle"
        compact
        iconOnly
        onRequestAction={handleMenuAction}
      />
    </div>
  </header>

  {#if sensor.kind !== 'time-avg'}
    {#if sensor.kind === 'aggregate'}
      <Select
        size="compact"
        hideLabel
        label={t('cooling-aggregate-group-label', { name: displayName })}
        value={sensor.group}
        options={groupOptions}
        disabled={!canWrite}
        onRequestChange={(value) => onUpdate(
          value === 'cores'
            ? { group: 'cores' as AggregateGroup, selectTop: 10, history: [], ...(sensor.kind === 'aggregate' && (sensor.spatial === 'sum' || sensor.spatial === 'difference') ? { spatial: 'average' as AggregateOperation } : {}) }
            : { group: 'sources' as AggregateGroup, selectTop: null, sourceIds: sensor.sourceIds.length > 0 ? sensor.sourceIds : ['cpu'], history: [] },
        )}
      />
    {/if}
    <div class="mix-controls">
      <Select
        size="compact"
        hideLabel
        label={t('cooling-sensor-function-label', { name: displayName })}
        value={spatialMode}
        options={spatialModes}
        disabled={!canWrite}
        onRequestChange={(value) => onUpdate(
          sensor.kind === 'mix' ? { mode: value as SpatialMode } : { spatial: value as AggregateOperation },
        )}
      />
      {#if !readsCores}
        <Select
          size="compact"
          hideLabel
          label={t('cooling-sensor-add-source', { name: displayName })}
          value=""
          placeholder={t('cooling-sensor-add-placeholder')}
          options={availableSourcesToAdd}
          disabled={!canWrite || availableSourcesToAdd.length === 0 || spatialMode === 'difference'}
          onRequestChange={(value) => {
            if (value && !sensor.sourceIds.includes(value)) {
              onUpdate(sensor.kind === 'aggregate'
                ? { sourceIds: [...sensor.sourceIds, value], history: [] }
                : { sourceIds: [...sensor.sourceIds, value] });
            }
          }}
        />
      {/if}
    </div>

    {#if sensor.kind === 'aggregate'}
      <div class="stepper-row">
        <span class="stepper-label">{t('cooling-aggregate-select-top')}</span>
        <div class="stepper" role="group" aria-label={t('cooling-aggregate-select-top')}>
          <Button
            aria-label={t('cooling-sensor-top-n-decrease')}
            disabled={!canWrite || keptCount <= 1}
            onclick={() => setKept(keptCount - 1)}
          >-</Button>
          <span class="stepper-value u-tabular">{formatNumber(keptCount)}</span>
          <Button
            aria-label={t('cooling-sensor-top-n-increase')}
            disabled={!canWrite || keptCount >= inputCount}
            onclick={() => setKept(keptCount + 1)}
          >+</Button>
        </div>
      </div>
    {/if}

    {#if sensor.kind === 'mix' && spatialMode === 'top-n'}
      <div class="stepper-row">
        <span class="stepper-label">{t('cooling-sensor-top-n-count')}</span>
        <div class="stepper">
          <Button
            aria-label={t('cooling-sensor-top-n-decrease')}
            disabled={!canWrite || topCount <= 1}
            onclick={() => onUpdate({ topN: Math.max(1, topCount - 1) })}
          >-</Button>
          <span class="stepper-value u-tabular">{formatNumber(topCount)}</span>
          <Button
            aria-label={t('cooling-sensor-top-n-increase')}
            disabled={!canWrite || topCount >= Math.max(1, inputCount)}
            onclick={() => onUpdate({ topN: Math.min(Math.max(1, inputCount), topCount + 1) })}
          >+</Button>
        </div>
      </div>
    {/if}

    {#if sensor.kind === 'aggregate'}
      <div class="mix-controls">
        <Select
          size="compact"
          hideLabel
          label={t('cooling-aggregate-temporal-label', { name: displayName })}
          value={sensor.temporal}
          options={temporalModes}
          disabled={!canWrite}
          onRequestChange={(value) => onUpdate({ temporal: value as TemporalMode })}
        />
        <Select
          size="compact"
          hideLabel
          label={t('cooling-aggregate-order-label', { name: displayName })}
          value={sensor.timeFirst ? 'time-first' : 'space-first'}
          options={orderOptions}
          disabled={!canWrite}
          onRequestChange={(value) => onUpdate({ timeFirst: value === 'time-first' })}
        />
      </div>
      <div class="stepper-row">
        <span class="stepper-label">{t('cooling-sensor-window-label')}</span>
        <div class="stepper" role="group" aria-label={t('cooling-sensor-window-label')}>
          <Button
            aria-label={t('cooling-sensor-window-decrease')}
            disabled={!canWrite || sensor.windowSec <= 1}
            onclick={() => onUpdate({ windowSec: clamp(sensor.windowSec - 1, 1, MAX_WINDOW_SEC) })}
          >-</Button>
          <span class="stepper-value u-tabular">{t('cooling-unit-seconds', { value: formatNumber(sensor.windowSec) })}</span>
          <Button
            aria-label={t('cooling-sensor-window-increase')}
            disabled={!canWrite || sensor.windowSec >= MAX_WINDOW_SEC}
            onclick={() => onUpdate({ windowSec: clamp(sensor.windowSec + 1, 1, MAX_WINDOW_SEC) })}
          >+</Button>
        </div>
      </div>
    {/if}

    {#if readsCores}
      <svg
        class="core-strip"
        viewBox="0 0 160 32"
        role="img"
        aria-label={t('cooling-aggregate-cores-label', { name: displayName, count: amount(CORE_COUNT) })}
      >
        {#each cores ?? [] as core, i (i)}
          {const height = $derived(Math.max(1, ((clamp(core, 20, 100) - 20) / 80) * 30))}
          <rect
            class="core-bar"
            data-top={core >= hottestFloor ? 'true' : undefined}
            x={i * 10}
            y={32 - height}
            width="8"
            {height}
          />
        {/each}
      </svg>
    {:else}
    <ul class="member-list" aria-label={t('cooling-sensor-sources-list', { name: displayName })}>
      {#each memberInfos as member (member.id)}
        <li class="member-item">
          <span class="member-name" dir="auto" title={member.name}>{member.name}</span>
          <span class="member-value u-tabular">
            {readingText(member.reading, (val) => celsius(Math.round(val * 10) / 10))}
          </span>
          <button
            class="member-remove"
            type="button"
            disabled={!canWrite || sensor.sourceIds.length <= (spatialMode === 'difference' ? 2 : 1)}
            aria-label={t('cooling-remove-member', { member: member.name })}
            onclick={() => onUpdate({ sourceIds: sensor.sourceIds.filter((id) => id !== member.id) })}
          >
            <Icon name="dismiss" />
          </button>
        </li>
      {/each}
    </ul>
    {/if}

    <footer class="sensor-footer u-tabular">
      <span class="footer-label">{t('cooling-output-label')}</span>
      <strong class="readout-val">{valueText}</strong>
    </footer>
  {:else}
    <Select
      size="compact"
      hideLabel
      label={t('cooling-sensor-source-label', { name: displayName })}
      value={sensor.sourceId}
      options={sourceOptions}
      disabled={!canWrite}
      onRequestChange={(value) => onUpdate({ sourceId: value, history: [] })}
    />

    <footer class="sensor-footer u-tabular">
      <strong class="readout-val">{valueText}</strong>
      <div class="stepper" role="group" aria-label={t('cooling-sensor-window-label')}>
        <Button
          aria-label={t('cooling-sensor-window-decrease')}
          disabled={!canWrite || sensor.windowSec <= 2}
          onclick={() => onUpdate({ windowSec: clamp(sensor.windowSec - 2, 2, 120) })}
        >-</Button>
        <span class="stepper-value u-tabular">{t('cooling-unit-seconds', { value: formatNumber(sensor.windowSec) })}</span>
        <Button
          aria-label={t('cooling-sensor-window-increase')}
          disabled={!canWrite || sensor.windowSec >= 120}
          onclick={() => onUpdate({ windowSec: clamp(sensor.windowSec + 2, 2, 120) })}
        >+</Button>
      </div>
    </footer>
  {/if}
</article>

<style>
  .sensor-card {
    container-type: inline-size;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    border: var(--stroke-width) solid var(--stroke-card);
    border-radius: var(--radius-control);
    background-color: var(--surface-card);
    color: var(--text-primary);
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

  .mix-controls {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--cooling-control-number-inline-size)), 1fr));
    gap: var(--space-2);
  }

  .stepper-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .stepper-label,
  .footer-label {
    color: var(--text-secondary);
    font-size: var(--text-size-caption);
    line-height: var(--leading-caption);
  }

  .stepper {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }

  .stepper-value {
    min-inline-size: var(--space-6);
    text-align: center;
    font-size: var(--text-size-body);
    font-weight: var(--weight-semibold);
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
    border-radius: var(--radius-control);
    background-color: var(--surface-card-secondary);
    font-size: var(--text-size-caption);
    line-height: var(--leading-caption);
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

  .sensor-footer {
    margin-block-start: auto;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding-block-start: var(--space-2);
    border-block-start: var(--stroke-width) solid var(--stroke-divider);
  }

  .core-strip {
    display: block;
    inline-size: 100%;
    block-size: var(--space-9);
  }

  .core-bar {
    fill: var(--text-disabled);

    &[data-top="true"] {
      fill: var(--accent-fill-default);
    }
  }

  .readout-val {
    font-family: var(--font-display);
    font-size: var(--text-size-subtitle);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-subtitle);
  }
</style>
