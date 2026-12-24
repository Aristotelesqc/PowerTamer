<script lang="ts">
  import { onMount, tick } from 'svelte';
  import Button from '../../../components/Button.svelte';
  import { calibrationUndoKey, clearScenarioUndo, createSnapshotSaver } from './cooling-save';
  import CalibrationDialog from '../../../components/CalibrationDialog.svelte';
  import MetricBar from '../../../components/MetricBar.svelte';
  import InfoBar from '../../../components/InfoBar.svelte';
  import PopupMenu from '../../../components/PopupMenu.svelte';
  import Select from '../../../components/Select.svelte';
  import SettingsCard from '../../../components/SettingsCard.svelte';
  import Slider from '../../../components/Slider.svelte';
  import ToggleSwitch from '../../../components/ToggleSwitch.svelte';
  import { admitted, explorationSession } from '../../../exploration/admission';
  import {
    observeModulePreference,
    saveModulePreference,
    type ModulePreference,
  } from '../../../exploration/module-preferences';
  import {
    defaultScenario,
    isScenarioId,
    scenarioIds,
    scenarioKey,
    scenarios,
    type ScenarioId,
  } from '../../../exploration/scenarios';
  import { formatList, formatNumber, t } from '../../../i18n.svelte';
  import { celsius, rpm as formatRpm } from '../measurements';
  import CoolingControlCard from './CoolingControlCard.svelte';
  import CoolingCurveCard from './CoolingCurveCard.svelte';
  import CoolingCurveEditor from './CoolingCurveEditor.svelte';
  import CoolingIcons from './CoolingIcons.svelte';
  import CoolingSensorCard from './CoolingSensorCard.svelte';
  import {
    applySensorPatch,
    cloneCoolingState,
    dutyToRpm,
    curveUsers,
    createDefaultCoolingState,
    createPresetSensor,
    evaluateCooling,
    interpolateGraphCurve,
    parseCoolingState,
    PHYSICAL_SENSORS,
    seedControlSpeeds,
    sensorUsers,
    stepCoolingSimulation,
    wouldCreateCurveCycle,
    wouldCreateSensorCycle,
    type CoolingState,
    type CustomSensor,
    type FanControl,
    type FanCurve,
    type GraphCurve,
    type PhysicalSensorId,
    type SensorPresetId,
  } from './cooling-model';

  let { epoch }: { epoch: string } = $props();

  const baseId = $props.id();
  const editorHeadingId = `${baseId}-editor-heading`;

  let modulePref = $state<ModulePreference>();
  let moduleBusy = $state(false);
  let scenarioId = $state<ScenarioId>();
  let scenarioStatus = $state<'loading' | 'unavailable' | 'saved' | 'failed'>('loading');
  const scenarioStatuses = ['loading', 'unavailable', 'saved', 'failed'] as const;

  let stateByScenario = $state<Partial<Record<ScenarioId, CoolingState>>>({});
  let running = $state(false);
  let saveState = $state<'idle' | 'saved' | 'error'>('idle');
  let wideLayout = $state(true);

  let editingCurveId = $state<string | null>(null);
  let editorInvoker = $state<HTMLElement>();
  let editorDialog = $state<HTMLDialogElement>();
  let inspectorHeading = $state<HTMLElement | null>(null);

  let controlsCollapsed = $state(false);
  let curvesCollapsed = $state(false);
  let sensorsCollapsed = $state(false);

  let selectScenarioFn: ((id: ScenarioId) => void) | undefined;
  let saveCoolingFn: (() => void) | undefined;
  let toggleModuleFn: ((enabled: boolean) => void) | undefined;

  const currentScenarioId = $derived(scenarioId ?? defaultScenario);
  const scenario = $derived(scenarios[currentScenarioId]);
  const coolingState = $derived(
    stateByScenario[currentScenarioId] ?? createDefaultCoolingState(currentScenarioId),
  );
  const moduleEnabled = $derived(modulePref === 'on');
  const scenarioDisabled = $derived(scenario.disabled.includes('cooling'));
  const canWrite = $derived(moduleEnabled && !scenarioDisabled && scenario.cooling.control === 'available');
  const slidersDisabled = $derived(scenario.cooling.temperature.state === 'unavailable');

  const evaluation = $derived(evaluateCooling(coolingState, scenario));

  const scenarioOptions = $derived(
    scenarioIds.map((id) => ({ value: id, label: t('exploration-scenario-' + id) })),
  );

  const sensorPresets: readonly SensorPresetId[] = ['hotter', 'smoothed', 'peaks', 'sustained'];

  const addMenuItems = $derived([
    { id: 'graph-curve', label: t('cooling-add-graph-curve') },
    { id: 'mix-curve', label: t('cooling-add-mix-curve') },
    { id: 'mix-sensor', label: t('cooling-add-mix-sensor') },
    { id: 'time-avg-sensor', label: t('cooling-add-time-avg-sensor') },
    { id: 'aggregate-sensor', label: t('cooling-add-aggregate-sensor') },
    { id: 'sep-presets', kind: 'separator' as const },
    ...sensorPresets.map((preset) => ({ id: `preset-${preset}`, label: t(`cooling-add-preset-${preset}`) })),
  ]);

  function sensorName(id: string): string {
    const phys = PHYSICAL_SENSORS.find((entry) => entry.id === id);
    if (phys) return t(phys.nameKey);
    const custom = coolingState.sensors.find((entry) => entry.id === id);
    if (!custom) return id;
    return custom.customName ?? (custom.nameKey ? t(custom.nameKey) : custom.id);
  }

  function curveName(curve: FanCurve): string {
    return curve.customName ?? (curve.nameKey ? t(curve.nameKey) : curve.id);
  }

  function controlName(control: FanControl): string {
    return control.customName ?? (control.nameKey ? t(control.nameKey) : control.id);
  }

  function sensorOptionLabel(id: string): string {
    const name = sensorName(id);
    const reading = evaluation.sensorReadings.get(id);
    if (reading && 'value' in reading) {
      return t('cooling-sensor-option', { name, reading: celsius(Math.round(reading.value * 10) / 10) });
    }
    return name;
  }

  const allSensorOptions = $derived([
    ...PHYSICAL_SENSORS.map(({ id }) => ({ value: id, label: sensorOptionLabel(id) })),
    ...coolingState.sensors.map((sensor) => ({ value: sensor.id, label: sensorOptionLabel(sensor.id) })),
  ]);

  const curveOptions = $derived([
    { value: '', label: t('cooling-curve-unassigned') },
    ...coolingState.curves.map((curve) => ({ value: curve.id, label: curveName(curve) })),
  ]);

  const activeGraphCurve = $derived.by<GraphCurve | undefined>(() => {
    if (!editingCurveId) return undefined;
    const found = coolingState.curves.find((curve) => curve.id === editingCurveId);
    return found?.kind === 'graph' ? found : undefined;
  });

  const boundControlNamesForEditor = $derived.by(() => {
    if (!activeGraphCurve) return [];
    return coolingState.controls
      .filter((ctrl) => !ctrl.manualMode && ctrl.curveId === activeGraphCurve.id)
      .map((ctrl) => controlName(ctrl));
  });

  function controlPreview(control: FanControl) {
    const curve = coolingState.curves.find((item) => item.id === control.curveId);
    if (control.manualMode || curve?.kind !== 'graph') return null;
    const out = evaluation.curveOutputs.get(curve.id);
    return {
      sample: (temperature: number) => interpolateGraphCurve(curve.points, temperature, curve.interpolation),
      temperature: out?.inputTemp ?? null,
      demand: out?.percent ?? null,
      points: curve.points.map((point) => ({ temperature: point.temp, demand: point.speed })),
    };
  }

  let baselineByScenario = $state<Partial<Record<ScenarioId, string>>>({});
  const dirty = $derived(JSON.stringify(coolingState) !== baselineByScenario[currentScenarioId]);

  let calibrationFor = $state<string | null>(null);
  let calibrationUndo = $state<Record<string, { startPct: number; stopPct: number; calibrated: boolean }>>({});
  const calibrationIndex = $derived(coolingState.controls.findIndex((item) => item.id === calibrationFor));
  const calibrationControl = $derived(coolingState.controls[calibrationIndex]);
  // Illustrative proposal that only depends on the position of the fan in the list; never measured.
  const proposedStart = $derived(20 + Math.max(0, calibrationIndex));
  const proposedStop = $derived(8 + Math.max(0, calibrationIndex));

  function finishCalibration(accepted: boolean): void {
    const id = calibrationFor;
    const scenarioKey = currentScenarioId;
    const start = proposedStart;
    const stop = proposedStop;
    calibrationFor = null;
    if (!accepted || !id) return;
    mutateCooling((draft) => {
      const target = draft.controls.find((item) => item.id === id);
      if (!target) return;
      calibrationUndo = {
        ...calibrationUndo,
        [calibrationUndoKey(scenarioKey, id)]: { startPct: target.startPct, stopPct: target.stopPct, calibrated: target.calibrated },
      };
      target.startPct = start;
      target.stopPct = stop;
      target.calibrated = true;
    });
  }

  function rollbackCalibration(id: string): void {
    const key = calibrationUndoKey(currentScenarioId, id);
    const previous = calibrationUndo[key];
    if (!previous) return;
    const { [key]: _removed, ...rest } = calibrationUndo;
    calibrationUndo = rest;
    mutateCooling((draft) => {
      const target = draft.controls.find((item) => item.id === id);
      if (target) Object.assign(target, previous);
    });
  }

  function discardChanges(): void {
    const baseline = baselineByScenario[currentScenarioId];
    const restored = baseline ? parseCoolingState(baseline, currentScenarioId) : null;
    if (!restored) return;
    running = false;
    editingCurveId = null;
    refusal = null;
    calibrationFor = null;
    calibrationUndo = clearScenarioUndo(calibrationUndo, currentScenarioId);
    stateByScenario = { ...stateByScenario, [currentScenarioId]: restored };
    saveState = 'idle';
  }

  let refusal = $state<{ name: string; users: string } | null>(null);

  function userName(id: string): string {
    const curve = coolingState.curves.find((item) => item.id === id);
    if (curve) return curveName(curve);
    const control = coolingState.controls.find((item) => item.id === id);
    if (control) return controlName(control);
    return sensorName(id);
  }

  function refuseDelete(name: string, userIds: string[]): void {
    refusal = { name, users: formatList(userIds.map(userName)) };
  }

  function scenarioStatusMessage(state: (typeof scenarioStatuses)[number]): string {
    return state === 'saved' ? '' : t('exploration-scenario-status-' + state);
  }

  function mutateCooling(mutator: (draft: CoolingState) => void): void {
    const draft = cloneCoolingState(coolingState);
    mutator(draft);
    stateByScenario = { ...stateByScenario, [currentScenarioId]: draft };
    saveState = 'idle';
  }

  function handleAddObject(actionId: string): void {
    if (!canWrite) return;
    let createdGraphId: string | null = null;
    mutateCooling((draft) => {
      const n = draft.nextId++;
      if (actionId === 'graph-curve') {
        const id = `curve-custom-${n}`;
        draft.curves.push({
          id,
          kind: 'graph',
          customName: t('cooling-new-graph-name', { index: formatNumber(n) }),
          sourceId: 'cpu',
          interpolation: 'linear',
          points: [
            { temp: 35, speed: 25 },
            { temp: 60, speed: 55 },
            { temp: 85, speed: 95 },
          ],
        });
        createdGraphId = id;
      } else if (actionId === 'mix-curve') {
        const defaultMembers = draft.curves.slice(0, 2).map((curve) => curve.id);
        draft.curves.push({
          id: `curve-mix-${n}`,
          kind: 'mix',
          customName: t('cooling-new-mix-curve-name', { index: formatNumber(n) }),
          mode: 'max',
          curveIds: defaultMembers,
        });
      } else if (actionId === 'mix-sensor') {
        draft.sensors.push({
          id: `sensor-mix-${n}`,
          kind: 'mix',
          customName: t('cooling-new-mix-sensor-name', { index: formatNumber(n) }),
          mode: 'max',
          topN: 2,
          sourceIds: ['cpu', 'gpu'],
        });
      } else if (actionId === 'aggregate-sensor') {
        draft.sensors.push({
          id: `sensor-aggregate-${n}`,
          kind: 'aggregate',
          customName: t('cooling-new-aggregate-name', { index: formatNumber(n) }),
          group: 'sources',
          sourceIds: ['cpu', 'gpu'],
          spatial: 'max',
          selectTop: null,
          temporal: 'average',
          windowSec: 5,
          timeFirst: false,
          history: [],
        });
      } else if (actionId.startsWith('preset-')) {
        const preset = actionId.slice('preset-'.length) as SensorPresetId;
        draft.sensors.push(createPresetSensor(
          preset,
          `sensor-preset-${preset}-${n}`,
          t(`cooling-preset-${preset}-name`, { index: formatNumber(n) }),
        ));
      } else if (actionId === 'time-avg-sensor') {
        draft.sensors.push({
          id: `sensor-avg-${n}`,
          kind: 'time-avg',
          customName: t('cooling-new-time-avg-name', { index: formatNumber(n) }),
          sourceId: 'cpu',
          windowSec: 10,
          history: Array.from({ length: 10 }, () => draft.temps.cpu),
        });
      }
    });
    if (createdGraphId) {
      editingCurveId = createdGraphId;
    }
  }

  function openEditor(curveId: string, invoker?: HTMLElement): void {
    editorInvoker = invoker;
    editingCurveId = curveId;
    if (wideLayout) {
      void tick().then(() => {
        inspectorHeading = document.getElementById(editorHeadingId);
        inspectorHeading?.focus();
      });
    }
  }

  function closeEditor(restoreFocus = true): void {
    const wasModal = editorDialog?.open;
    if (wasModal) editorDialog?.close();
    editingCurveId = null;
    if (restoreFocus && !wasModal) {
      void tick().then(() => editorInvoker?.focus());
    }
  }

  $effect(() => {
    if (!editorDialog) return;
    if (!wideLayout && activeGraphCurve && !editorDialog.open) {
      editorDialog.showModal();
    } else if ((wideLayout || !activeGraphCurve) && editorDialog.open) {
      editorDialog.close();
    }
  });

  $effect(() => {
    if (!running || !moduleEnabled || scenarioDisabled) return;
    let tickCount = 0;
    const handle = setInterval(() => {
      tickCount += 1;
      mutateCooling((draft) => {
        // Gentle illustrative thermal oscillation while running.
        const delta = Math.sin(tickCount * 0.7) * 0.6;
        draft.temps.cpu = Math.max(20, Math.min(100, Math.round((draft.temps.cpu + delta) * 10) / 10));
        stepCoolingSimulation(draft, scenario, 1);
      });
    }, 1000);
    return () => clearInterval(handle);
  });

  onMount(() => {
    const verifiedEpoch = epoch;
    const session = explorationSession(verifiedEpoch);
    let open = true;
    let switchingScenario = false;

    const media = matchMedia('(width >= 1100px)');
    wideLayout = media.matches;
    const onMediaChange = (event: MediaQueryListEvent) => {
      wideLayout = event.matches;
    };
    media.addEventListener('change', onMediaChange);

    const stopPref = observeModulePreference(session, 'cooling', 'on', (value) => {
      if (open) modulePref = value;
    });

    async function loadScenarioAndState(id: ScenarioId): Promise<void> {
      const key = `hardware.cooling.v2.${id}`;
      const stored = await session.read(key);
      if (!open) return;
      // A restored state keeps its saved speeds; only a fresh default is seeded.
      const restored = parseCoolingState(stored, id) ?? createDefaultCoolingState(id);
      stateByScenario = { ...stateByScenario, [id]: restored };
      baselineByScenario = { ...baselineByScenario, [id]: JSON.stringify(restored) };
    }

    async function init(): Promise<void> {
      if (!await admitted(verifiedEpoch)) throw new Error('EXPLORATION_NOT_ADMITTED');
      const storedScenario = await session.read(scenarioKey);
      if (!open) return;
      const resolved = isScenarioId(storedScenario) ? storedScenario : defaultScenario;
      scenarioId = resolved;
      scenarioStatus = 'saved';
      await loadScenarioAndState(resolved);
    }

    async function selectScenario(id: ScenarioId): Promise<void> {
      if (!open || !scenarioId || id === scenarioId || switchingScenario) return;
      switchingScenario = true;
      try {
        await session.write(scenarioKey, id);
        if (!open) return;
        scenarioId = id;
        scenarioStatus = 'saved';
        running = false;
        editingCurveId = null;
        calibrationFor = null;
        if (!stateByScenario[id]) {
          await loadScenarioAndState(id);
        }
      } catch {
        if (open) scenarioStatus = 'failed';
      } finally {
        switchingScenario = false;
      }
    }

    const saveSnapshot = createSnapshotSaver((key, value) => session.write(key, value));

    async function saveCooling(): Promise<void> {
      if (!open || !scenarioId) return;
      // Capture the scenario with its snapshot: the active scenario may change while the write is pending.
      const id = scenarioId;
      const snapshot = JSON.stringify(coolingState);
      try {
        const result = await saveSnapshot(id, snapshot);
        if (!open) return;
        if (result.current) baselineByScenario = { ...baselineByScenario, [id]: snapshot };
        if (scenarioId === id) saveState = 'saved';
      } catch {
        if (open && scenarioId === id) saveState = 'error';
      }
    }

    async function toggleModule(enabled: boolean): Promise<void> {
      if (moduleBusy) return;
      moduleBusy = true;
      try {
        await saveModulePreference(session, 'cooling', enabled);
        if (open) {
          modulePref = enabled ? 'on' : 'off';
          if (!enabled) {
            running = false;
            editingCurveId = null;
          }
        }
      } catch {
        if (open) modulePref = 'unavailable';
      } finally {
        moduleBusy = false;
      }
    }

    selectScenarioFn = (id) => { void selectScenario(id); };
    saveCoolingFn = () => { void saveCooling(); };
    toggleModuleFn = (enabled) => { void toggleModule(enabled); };
    void init().catch(() => { if (open) scenarioStatus = 'unavailable'; });

    return () => {
      open = false;
      media.removeEventListener('change', onMediaChange);
      stopPref();
      session.close();
      selectScenarioFn = undefined;
      saveCoolingFn = undefined;
      toggleModuleFn = undefined;
    };
  });
</script>

<div class="cooling-workspace">
  <header class="workspace-header">
    <p class="workspace-subtitle">{t('cooling-workspace-subtitle')}</p>
    <div class="workspace-actions">
      <ToggleSwitch
        label={t('exploration-nav-cooling')}
        checked={moduleEnabled}
        disabled={modulePref === undefined || modulePref === 'unavailable'}
        busy={moduleBusy}
        onLabel={t('exploration-module-enabled')}
        offLabel={t('exploration-module-disabled')}
        onRequestChange={(enabled) => toggleModuleFn?.(enabled)}
      />
      <PopupMenu
        label={t('cooling-add-button')}
        leadingGlyph="&#xE710;"
        items={addMenuItems}
        disabled={!canWrite}
        onRequestAction={handleAddObject}
      />
    </div>
  </header>

  <section class="exploration-strip" aria-label={t('exploration-label')}>
    <div class="strip-banner">
      <svg class="strip-icon" viewBox="0 0 16 16" aria-hidden="true" focusable="false">
        <path fill-rule="evenodd" d="M8 15A7 7 0 1 0 8 1a7 7 0 0 0 0 14Zm.75-9.75a.75.75 0 1 1-1.5 0 .75.75 0 0 1 1.5 0ZM8 7a.5.5 0 0 1 .5.5v4a.5.5 0 0 1-1 0v-4A.5.5 0 0 1 8 7Z" />
      </svg>
      <p class="strip-copy">
        <strong>{t('exploration-label')}</strong>{' '}
        <span>{t('exploration-page-message')}</span>
      </p>
    </div>

    <details class="simulation-drawer">
      <summary class="simulation-summary">
        <span class="summary-chevron" aria-hidden="true">&#xE70D;</span>
        <span class="summary-title">{t('cooling-simulation-summary')}</span>
        <span class="summary-meta">{t('exploration-scenario-' + currentScenarioId)}</span>
      </summary>

      <div class="simulation-body">
        <div class="simulation-top">
          <div class="scenario-picker">
            <Select
              label={t('exploration-scenario-title')}
              value={scenarioId ?? ''}
              placeholder={t('exploration-scenario-none')}
              options={scenarioOptions}
              disabled={!scenarioId}
              onRequestChange={(id) => { if (isScenarioId(id)) selectScenarioFn?.(id); }}
            />
            <div class="scenario-status" aria-hidden="true">
              {#each scenarioStatuses as state (state)}
                <span data-active={scenarioStatus === state}>{scenarioStatusMessage(state)}</span>
              {/each}
            </div>
            <div class="u-sr-only" role="status" aria-live="polite" aria-atomic="true">
              {scenarioStatusMessage(scenarioStatus)}
            </div>
          </div>

          <div class="sim-controls">
            <Button
              variant={running ? 'accent' : 'standard'}
              disabled={!moduleEnabled || scenarioDisabled}
              onclick={() => { running = !running; }}
            >
              {running ? t('cooling-sim-pause') : t('cooling-sim-run')}
            </Button>
            <Button
              disabled={!moduleEnabled || scenarioDisabled}
              onclick={() => mutateCooling((draft) => stepCoolingSimulation(draft, scenario, 1))}
            >
              {t('cooling-sim-step')}
            </Button>
            <Button
              disabled={!moduleEnabled || scenarioDisabled}
              onclick={() => {
                running = false;
                editingCurveId = null;
                calibrationFor = null;
                calibrationUndo = clearScenarioUndo(calibrationUndo, currentScenarioId);
                const reset = createDefaultCoolingState(currentScenarioId);
                seedControlSpeeds(reset, scenario);
                stateByScenario = { ...stateByScenario, [currentScenarioId]: reset };
                saveState = 'idle';
              }}
            >
              {t('cooling-sim-reset')}
            </Button>
            <Button
              disabled={!moduleEnabled || scenarioDisabled}
              onclick={() => saveCoolingFn?.()}
            >
              {t('hardware-curve-save')}
            </Button>
            <Button
              disabled={!moduleEnabled || scenarioDisabled || !dirty}
              onclick={discardChanges}
            >
              {t('hardware-curve-discard')}
            </Button>
            {#if dirty && saveState === 'idle'}
              <span class="sim-feedback" role="status" aria-live="polite">{t('cooling-unsaved')}</span>
            {/if}
            {#if saveState !== 'idle'}
              <span class="sim-feedback" role="status" aria-live="polite">
                {saveState === 'saved' ? t('hardware-curve-saved') : t('hardware-curve-error')}
              </span>
            {/if}
          </div>
        </div>

        <div class="thermal-sliders">
          {#each PHYSICAL_SENSORS as source (source.id)}
            {@const tempVal = coolingState.temps[source.id]}
            <Slider
              label={t(source.nameKey)}
              value={tempVal}
              valueText={slidersDisabled ? t('cooling-sim-slider-blocked') : celsius(Math.round(tempVal * 10) / 10)}
              min={20}
              max={100}
              step={1}
              disabled={slidersDisabled}
              onRequestChange={(value) => {
                mutateCooling((draft) => {
                  draft.temps[source.id as PhysicalSensorId] = value;
                });
              }}
            />
          {/each}
        </div>
      </div>
    </details>
  </section>

  {#if modulePref === 'off'}
    <SettingsCard title={t('exploration-module-preference-off')} />
  {:else if modulePref === 'unavailable'}
    <SettingsCard title={t('exploration-module-preference-unavailable')} />
  {:else if scenarioDisabled}
    <SettingsCard title={t('hardware-module-disabled')} description={t('hardware-module-disabled-description')} />
  {:else if moduleEnabled}
    {#if scenario.cooling.control !== 'available'}
      <InfoBar
        tone="caution"
        title={t(scenario.cooling.control === 'other-tool' ? 'hardware-fan-other-tool' : 'exploration-fan-' + scenario.cooling.control)}
        message={t(scenario.cooling.control === 'other-tool' ? 'hardware-fan-other-tool-description' : 'hardware-fan-' + scenario.cooling.control)}
      />
    {/if}
    {#if refusal}
      <InfoBar
        tone="caution"
        title={t('cooling-delete-refused-title', { name: refusal.name })}
        message={t('cooling-delete-refused-message', { users: refusal.users })}
      />
    {/if}
    {#if scenario.cooling.temperature.state === 'stale'}
      <InfoBar
        tone="caution"
        title={t('cooling-stale-title')}
        message={t('cooling-stale-message')}
      />
    {/if}

    <div class="workspace-split" data-inspector={wideLayout && activeGraphCurve ? 'open' : undefined}>
      <div class="canvas-pane">
        <!-- Section 1: Controls -->
        <section class="cooling-section" aria-labelledby="{baseId}-controls">
          <div class="section-bar">
            <div class="section-heading-group">
              <h2 class="section-title" id="{baseId}-controls">{t('cooling-section-controls')}</h2>
              <span class="count-badge u-tabular">{formatNumber(coolingState.controls.length)}</span>
              <button
                class="help-trigger"
                type="button"
                popovertarget="{baseId}-help-controls"
                aria-label={t('cooling-help-controls-label')}
              >
                <CoolingIcons name="help" />
              </button>
              <div id="{baseId}-help-controls" class="help-popover" popover="auto">
                <p>{t('cooling-help-controls-body')}</p>
              </div>
            </div>
            <Button
              variant="subtle"
              aria-expanded={!controlsCollapsed}
              aria-label={t(controlsCollapsed ? 'cooling-section-expand-label' : 'cooling-section-collapse-label', { section: t('cooling-section-controls') })}
              onclick={() => { controlsCollapsed = !controlsCollapsed; }}
            >
              {controlsCollapsed ? t('cooling-section-expand') : t('cooling-section-collapse')}
            </Button>
          </div>

          {#if !controlsCollapsed}
            <div class="card-grid" data-align="start">
              {#each coolingState.controls as control (control.id)}
                {@const out = evaluation.controlOutputs.get(control.id)}
                <CoolingControlCard
                  {control}
                  target={out?.target ?? null}
                  percent={out?.percent ?? null}
                  rpm={out?.rpm ?? { state: 'unavailable' }}
                  preview={controlPreview(control)}
                  {curveOptions}
                  {canWrite}
                  onUpdate={(patch) => mutateCooling((draft) => {
                    const target = draft.controls.find((item) => item.id === control.id);
                    if (target) Object.assign(target, patch);
                  })}
                  canRollback={calibrationUndoKey(currentScenarioId, control.id) in calibrationUndo}
                  onCalibrate={() => { calibrationFor = control.id; }}
                  onRollback={() => rollbackCalibration(control.id)}
                  onResetTuning={() => mutateCooling((draft) => {
                    const target = draft.controls.find((item) => item.id === control.id);
                    if (target) {
                      target.stepUpPctPerSec = 8;
                      target.stepDownPctPerSec = 4;
                      target.startPct = 25;
                      target.stopPct = 15;
                      target.offsetPct = 0;
                      target.minPct = 20;
                      target.maxPct = 100;
                    }
                  })}
                />
              {/each}
            </div>
          {/if}
        </section>

        <!-- Section 2: Curves -->
        <section class="cooling-section" aria-labelledby="{baseId}-curves">
          <div class="section-bar">
            <div class="section-heading-group">
              <h2 class="section-title" id="{baseId}-curves">{t('cooling-section-curves')}</h2>
              <span class="count-badge u-tabular">{formatNumber(coolingState.curves.length)}</span>
              <button
                class="help-trigger"
                type="button"
                popovertarget="{baseId}-help-curves"
                aria-label={t('cooling-help-curves-label')}
              >
                <CoolingIcons name="help" />
              </button>
              <div id="{baseId}-help-curves" class="help-popover" popover="auto">
                <p>{t('cooling-help-curves-body')}</p>
              </div>
            </div>
            <Button
              variant="subtle"
              aria-expanded={!curvesCollapsed}
              aria-label={t(curvesCollapsed ? 'cooling-section-expand-label' : 'cooling-section-collapse-label', { section: t('cooling-section-curves') })}
              onclick={() => { curvesCollapsed = !curvesCollapsed; }}
            >
              {curvesCollapsed ? t('cooling-section-expand') : t('cooling-section-collapse')}
            </Button>
          </div>

          {#if !curvesCollapsed}
            <div class="card-grid" data-align="stretch">
              {#each coolingState.curves as curve (curve.id)}
                {@const evalCurve = evaluation.curveOutputs.get(curve.id)}
                {@const availableCurvesToAdd = coolingState.curves
                  .filter((candidate) =>
                    candidate.id !== curve.id
                    && (curve.kind !== 'mix' || !curve.curveIds.includes(candidate.id))
                    && !wouldCreateCurveCycle(coolingState.curves, curve.id, candidate.id),
                  )
                  .map((candidate) => ({ value: candidate.id, label: curveName(candidate) }))}
                {@const memberInfos = curve.kind === 'mix'
                  ? curve.curveIds.map((cid) => {
                      const member = coolingState.curves.find((item) => item.id === cid);
                      return {
                        id: cid,
                        name: member ? curveName(member) : cid,
                        percent: evaluation.curveOutputs.get(cid)?.percent ?? null,
                      };
                    })
                  : []}
                <CoolingCurveCard
                  {curve}
                  outputPercent={evalCurve?.percent ?? null}
                  inputTemp={evalCurve?.inputTemp}
                  drivingCurveId={evalCurve?.drivingCurveId}
                  selected={editingCurveId === curve.id}
                  sensorOptions={allSensorOptions}
                  {availableCurvesToAdd}
                  {memberInfos}
                  canDelete={coolingState.curves.length > 1}
                  {canWrite}
                  onEdit={(invoker) => openEditor(curve.id, invoker)}
                  onUpdate={(patch) => mutateCooling((draft) => {
                    const target = draft.curves.find((item) => item.id === curve.id);
                    if (target) Object.assign(target, patch);
                  })}
                  onDuplicate={() => mutateCooling((draft) => {
                    const n = draft.nextId++;
                    const copy = JSON.parse(JSON.stringify(curve)) as FanCurve;
                    copy.id = `curve-copy-${n}`;
                    copy.customName = t('cooling-copy-name', { name: curveName(curve) });
                    delete copy.nameKey;
                    draft.curves.push(copy);
                  })}
                  onDelete={() => {
                    const users = curveUsers(coolingState, curve.id);
                    if (users.length > 0) {
                      refuseDelete(curveName(curve), users);
                      return;
                    }
                    refusal = null;
                    if (editingCurveId === curve.id) editingCurveId = null;
                    mutateCooling((draft) => {
                      draft.curves = draft.curves.filter((item) => item.id !== curve.id);
                    });
                  }}
                />
              {/each}
            </div>
          {/if}
        </section>

        <!-- Section 3: Custom Sensors -->
        <section class="cooling-section" aria-labelledby="{baseId}-sensors">
          <div class="section-bar">
            <div class="section-heading-group">
              <h2 class="section-title" id="{baseId}-sensors">{t('cooling-section-sensors')}</h2>
              <span class="count-badge u-tabular">{formatNumber(coolingState.sensors.length)}</span>
              <button
                class="help-trigger"
                type="button"
                popovertarget="{baseId}-help-sensors"
                aria-label={t('cooling-help-sensors-label')}
              >
                <CoolingIcons name="help" />
              </button>
              <div id="{baseId}-help-sensors" class="help-popover" popover="auto">
                <p>{t('cooling-help-sensors-body')}</p>
              </div>
            </div>
            <Button
              variant="subtle"
              aria-expanded={!sensorsCollapsed}
              aria-label={t(sensorsCollapsed ? 'cooling-section-expand-label' : 'cooling-section-collapse-label', { section: t('cooling-section-sensors') })}
              onclick={() => { sensorsCollapsed = !sensorsCollapsed; }}
            >
              {sensorsCollapsed ? t('cooling-section-expand') : t('cooling-section-collapse')}
            </Button>
          </div>

          {#if !sensorsCollapsed}
            <div class="card-grid" data-align="stretch">
              {#each coolingState.sensors as sensor (sensor.id)}
                {@const validSourceIds = [
                  ...PHYSICAL_SENSORS.map((s) => s.id),
                  ...coolingState.sensors
                    .filter((candidate) => !wouldCreateSensorCycle(coolingState.sensors, sensor.id, candidate.id))
                    .map((candidate) => candidate.id),
                ]}
                {@const sourceOptions = validSourceIds.map((id) => ({ value: id, label: sensorOptionLabel(id) }))}
                {@const listsSources = sensor.kind === 'mix' || (sensor.kind === 'aggregate' && sensor.group === 'sources')}
                {@const availableSourcesToAdd = listsSources
                  ? sourceOptions.filter((opt) => !sensor.sourceIds.includes(opt.value))
                  : []}
                {@const memberInfos = listsSources
                  ? sensor.sourceIds.map((sid) => ({
                      id: sid,
                      name: sensorName(sid),
                      reading: evaluation.sensorReadings.get(sid) ?? { state: 'unavailable' },
                    }))
                  : []}
                <CoolingSensorCard
                  {sensor}
                  reading={evaluation.sensorReadings.get(sensor.id) ?? { state: 'unavailable' }}
                  {sourceOptions}
                  {availableSourcesToAdd}
                  {memberInfos}
                  cores={evaluation.cores}
                  canDelete={coolingState.sensors.length > 0}
                  {canWrite}
                  onUpdate={(patch) => mutateCooling((draft) => applySensorPatch(draft, sensor.id, patch))}
                  onDuplicate={() => mutateCooling((draft) => {
                    const n = draft.nextId++;
                    const copy = JSON.parse(JSON.stringify(sensor)) as CustomSensor;
                    copy.id = `sensor-copy-${n}`;
                    copy.customName = t('cooling-copy-name', { name: sensorName(sensor.id) });
                    delete copy.nameKey;
                    draft.sensors.push(copy);
                  })}
                  onDelete={() => {
                    const users = sensorUsers(coolingState, sensor.id);
                    if (users.length > 0) {
                      refuseDelete(sensorName(sensor.id), users);
                      return;
                    }
                    refusal = null;
                    mutateCooling((draft) => {
                      draft.sensors = draft.sensors.filter((item) => item.id !== sensor.id);
                    });
                  }}
                />
              {/each}
            </div>
          {/if}
        </section>
      </div>

      {#if wideLayout && activeGraphCurve}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <aside
          class="inspector-pane"
          aria-labelledby={editorHeadingId}
          onkeydown={(event) => {
            if (event.key === 'Escape') {
              event.stopPropagation();
              closeEditor(true);
            }
          }}
        >
          <CoolingCurveEditor
            curve={activeGraphCurve}
            headingId={editorHeadingId}
            outputPercent={evaluation.curveOutputs.get(activeGraphCurve.id)?.percent ?? null}
            inputTemp={evaluation.curveOutputs.get(activeGraphCurve.id)?.inputTemp}
            sensorOptions={allSensorOptions}
            boundControlNames={boundControlNamesForEditor}
            {canWrite}
            onUpdate={(patch) => mutateCooling((draft) => {
              const target = draft.curves.find((item) => item.id === activeGraphCurve.id);
              if (target && target.kind === 'graph') Object.assign(target, patch);
            })}
            onClose={() => closeEditor(true)}
          />
        </aside>
      {/if}
    </div>
  {/if}
</div>

<dialog
  class="curve-dialog"
  bind:this={editorDialog}
  closedby="any"
  aria-labelledby={editorHeadingId}
  onclose={() => { if (!wideLayout) editingCurveId = null; }}
>
  {#if !wideLayout && activeGraphCurve}
    <CoolingCurveEditor
      curve={activeGraphCurve}
      headingId={editorHeadingId}
      outputPercent={evaluation.curveOutputs.get(activeGraphCurve.id)?.percent ?? null}
      inputTemp={evaluation.curveOutputs.get(activeGraphCurve.id)?.inputTemp}
      sensorOptions={allSensorOptions}
      boundControlNames={boundControlNamesForEditor}
      {canWrite}
      onUpdate={(patch) => mutateCooling((draft) => {
        const target = draft.curves.find((item) => item.id === activeGraphCurve.id);
        if (target && target.kind === 'graph') Object.assign(target, patch);
      })}
      onClose={() => closeEditor(false)}
    />
  {/if}
</dialog>

<CalibrationDialog
  open={calibrationFor !== null && calibrationControl !== undefined}
  title={t('cooling-calibration-title')}
  cancel={t('cooling-calibration-cancel')}
  accept={t('cooling-calibration-accept')}
  onFinish={finishCalibration}
>
  <p><strong><bdi>{calibrationControl ? controlName(calibrationControl) : ''}</bdi></strong></p>
  <p>{t('cooling-calibration-info')}</p>
  {#each [25, 50, 75, 100] as level (level)}
    <MetricBar
      label={t('cooling-unit-percent', { value: formatNumber(level) })}
      value={level}
      valueText={formatRpm(dutyToRpm(level, calibrationControl?.maxRpm ?? 0))}
    />
  {/each}
  <strong>{t('cooling-calibration-thresholds', { start: formatNumber(proposedStart), stop: formatNumber(proposedStop) })}</strong>
</CalibrationDialog>

<style>
  .cooling-workspace {
    display: grid;
    gap: var(--space-4);
    inline-size: 100%;
    min-inline-size: 0;
  }

  .workspace-header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .workspace-subtitle {
    margin: 0;
    flex: 1 1 var(--cooling-card-min-inline-size);
    min-inline-size: 0;
    color: var(--text-secondary);
    font-size: var(--text-size-body);
    line-height: var(--leading-body);
  }

  .workspace-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
  }

  .exploration-strip {
    display: grid;
    gap: var(--space-2);
    padding-block: var(--space-2);
    padding-inline: var(--space-3);
    border: var(--stroke-width) solid var(--stroke-card);
    border-radius: var(--radius-control);
    background-color: var(--surface-card-secondary);
  }

  .strip-banner {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    min-inline-size: 0;
  }

  .strip-icon {
    flex: none;
    inline-size: var(--infobar-icon-size);
    block-size: var(--infobar-icon-size);
    fill: var(--status-info-fg);
    align-self: center;
  }

  .strip-copy {
    margin: 0;
    color: var(--text-primary);
    font-size: var(--text-size-caption);
    line-height: var(--leading-caption);

    & > span {
      color: var(--text-secondary);
    }
  }

  .simulation-drawer {
    border-block-start: var(--stroke-width) solid var(--stroke-divider);
    padding-block-start: var(--space-2);
  }

  .simulation-summary {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    list-style: none;
    font-size: var(--text-size-body-strong);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-body-strong);
    cursor: pointer;
    border-radius: var(--radius-control);

    &::marker {
      content: "";
    }
  }

  .summary-chevron {
    display: inline-grid;
    place-items: center;
    font-family: var(--font-symbol);
    font-size: var(--text-size-caption);
    color: var(--text-secondary);
    rotate: -90deg;
  }

  .summary-chevron:dir(rtl) {
    rotate: 90deg;
  }

  .simulation-drawer[open] .summary-chevron {
    rotate: 0deg;
  }

  .summary-meta {
    margin-inline-start: auto;
    color: var(--text-secondary);
    font-size: var(--text-size-caption);
    font-weight: var(--weight-regular);
    line-height: var(--leading-caption);
  }

  .simulation-body {
    display: grid;
    gap: var(--space-4);
    margin-block-start: var(--space-3);
    padding-block-start: var(--space-3);
    border-block-start: var(--stroke-width) solid var(--stroke-divider);
  }

  .simulation-top {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .scenario-picker {
    display: grid;
    gap: var(--space-1);
    min-inline-size: 0;
  }

  .scenario-status {
    display: grid;
    color: var(--text-secondary);
    font-size: var(--text-size-caption);

    & > span {
      grid-area: 1 / 1;
    }

    & [data-active="false"] {
      visibility: hidden;
    }
  }

  .sim-controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .sim-feedback {
    color: var(--text-secondary);
    font-size: var(--text-size-caption);
    line-height: var(--leading-caption);
  }

  .thermal-sliders {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--cooling-card-min-inline-size)), 1fr));
    gap: var(--space-3) var(--space-4);
  }

  .workspace-split {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-items: start;
    gap: var(--space-5);

    &[data-inspector="open"] {
      grid-template-columns: minmax(0, 1fr) var(--cooling-inspector-inline-size);
    }
  }

  .canvas-pane {
    container-type: inline-size;
    display: grid;
    gap: var(--space-6);
    min-inline-size: 0;
  }

  .cooling-section {
    display: grid;
    gap: var(--space-3);
    min-inline-size: 0;
  }

  .section-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .section-heading-group {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .section-title {
    margin: 0;
    font-family: var(--font-display);
    font-size: var(--text-size-subtitle);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-subtitle);
  }

  .count-badge {
    display: inline-grid;
    place-items: center;
    min-inline-size: var(--space-5);
    padding-block: 0;
    padding-inline: var(--space-2);
    border: var(--stroke-width) solid var(--stroke-card);
    border-radius: var(--radius-full);
    background-color: var(--surface-card-secondary);
    color: var(--text-secondary);
    font-size: var(--text-size-caption);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-body);
  }

  .help-trigger {
    display: grid;
    place-items: center;
    inline-size: var(--space-6);
    block-size: var(--space-6);
    padding: var(--space-1);
    border: var(--stroke-width) solid transparent;
    border-radius: var(--radius-full);
    background-color: transparent;
    color: var(--text-secondary);
    cursor: pointer;

    &:hover {
      background-color: var(--control-subtle-hover);
      color: var(--text-primary);
    }
  }

  .help-popover {
    position-area: block-end span-inline-end;
    position-try-fallbacks: flip-block, flip-inline, flip-block flip-inline;
    inset: auto;
    box-sizing: border-box;
    max-inline-size: min(var(--cooling-tooltip-max-inline-size), calc(100vi - 2 * var(--space-4)));
    margin-block: var(--space-1);
    margin-inline: 0;
    padding: var(--space-3);
    border: var(--stroke-width) solid var(--stroke-flyout);
    border-radius: var(--radius-overlay);
    background-color: var(--surface-picker-solid);
    box-shadow: var(--shadow-flyout);
    color: var(--text-primary);

    & > p {
      margin: 0;
      font-size: var(--text-size-caption);
      line-height: var(--leading-caption);
    }
  }

  .card-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, var(--cooling-card-min-inline-size)), 1fr));
    align-items: start;
    gap: var(--space-3);

    &[data-align="stretch"] {
      align-items: stretch;
    }
  }

  .inspector-pane {
    position: sticky;
    inset-block-start: var(--space-4);
    box-sizing: border-box;
    max-block-size: calc(100dvb - 2 * var(--space-4));
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: var(--space-4);
    border: var(--stroke-width) solid var(--stroke-card);
    border-radius: var(--radius-control);
    background-color: var(--surface-card);
  }

  .curve-dialog {
    box-sizing: border-box;
    inline-size: min(var(--dialog-max-inline-size), calc(100% - 2 * var(--space-4)));
    max-block-size: calc(100% - 2 * var(--space-4));
    padding: var(--space-5);
    border: var(--stroke-width) solid var(--stroke-card);
    border-radius: var(--radius-overlay);
    background-color: var(--surface-dialog);
    color: var(--text-primary);

    &:modal {
      overscroll-behavior: contain;
    }

    &::backdrop {
      background-color: var(--surface-scrim);
      overflow: hidden;
      overscroll-behavior: contain;
    }
  }

  @media (prefers-reduced-motion: no-preference) {
    .summary-chevron {
      transition: rotate var(--motion-duration-fast) var(--motion-ease-standard);
    }
  }
</style>
