<script lang="ts">
  import Button from '../../../components/Button.svelte';
  import PopupMenu from '../../../components/PopupMenu.svelte';
  import Select from '../../../components/Select.svelte';
  import type { Reading } from '../../../exploration/scenarios';
  import { formatNumber, t } from '../../../i18n.svelte';
  import { celsius, readingText } from '../measurements';
  import CoolingIcons from './CoolingIcons.svelte';
  import { clamp, type CustomSensor, type MixSensorMode } from './cooling-model';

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

  const mixModes = $derived([
    { value: 'max', label: t('cooling-mix-max') },
    { value: 'average', label: t('cooling-mix-average') },
    { value: 'top-n', label: t('cooling-sensor-top-n') },
  ]);

  function handleMenuAction(id: string): void {
    if (id === 'duplicate') onDuplicate();
    else if (id === 'delete') onDelete();
  }
</script>

<article class="sensor-card">
  <header class="card-head">
    <span class="card-icon" aria-hidden="true">
      <CoolingIcons name={sensor.kind === 'mix' ? 'sensor-mix' : 'sensor-avg'} />
    </span>
    <h3 class="card-title" title={displayName}>{displayName}</h3>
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

  {#if sensor.kind === 'mix'}
    <div class="mix-controls">
      <Select
        size="compact"
        hideLabel
        label={t('cooling-sensor-function-label', { name: displayName })}
        value={sensor.mode}
        options={mixModes}
        disabled={!canWrite}
        onRequestChange={(value) => onUpdate({ mode: value as MixSensorMode })}
      />
      <Select
        size="compact"
        hideLabel
        label={t('cooling-sensor-add-source', { name: displayName })}
        value=""
        placeholder={t('cooling-sensor-add-placeholder')}
        options={availableSourcesToAdd}
        disabled={!canWrite || availableSourcesToAdd.length === 0}
        onRequestChange={(value) => {
          if (value && !sensor.sourceIds.includes(value)) {
            onUpdate({ sourceIds: [...sensor.sourceIds, value] });
          }
        }}
      />
    </div>

    {#if sensor.mode === 'top-n'}
      <div class="stepper-row">
        <span class="stepper-label">{t('cooling-sensor-top-n-count')}</span>
        <div class="stepper">
          <Button
            aria-label={t('cooling-sensor-top-n-decrease')}
            disabled={!canWrite || sensor.topN <= 1}
            onclick={() => onUpdate({ topN: Math.max(1, sensor.topN - 1) })}
          >-</Button>
          <span class="stepper-value u-tabular">{formatNumber(sensor.topN)}</span>
          <Button
            aria-label={t('cooling-sensor-top-n-increase')}
            disabled={!canWrite || sensor.topN >= Math.max(1, sensor.sourceIds.length)}
            onclick={() => onUpdate({ topN: Math.min(Math.max(1, sensor.sourceIds.length), sensor.topN + 1) })}
          >+</Button>
        </div>
      </div>
    {/if}

    <ul class="member-list" aria-label={t('cooling-sensor-sources-list', { name: displayName })}>
      {#each memberInfos as member (member.id)}
        <li class="member-item">
          <span class="member-name" title={member.name}>{member.name}</span>
          <span class="member-value u-tabular">
            {readingText(member.reading, (val) => celsius(Math.round(val * 10) / 10))}
          </span>
          <button
            class="member-remove"
            type="button"
            disabled={!canWrite || sensor.sourceIds.length <= 1}
            aria-label={t('cooling-remove-member', { member: member.name })}
            onclick={() => onUpdate({ sourceIds: sensor.sourceIds.filter((id) => id !== member.id) })}
          >
            <CoolingIcons name="close" />
          </button>
        </li>
      {/each}
    </ul>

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

  .member-name {
    min-inline-size: 0;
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
    inline-size: var(--space-5);
    block-size: var(--space-5);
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

  .readout-val {
    font-family: var(--font-display);
    font-size: var(--text-size-subtitle);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-subtitle);
  }
</style>
