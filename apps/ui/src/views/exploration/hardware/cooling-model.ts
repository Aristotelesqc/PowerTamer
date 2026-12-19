import type { Reading, Scenario, ScenarioId } from '../../../exploration/scenarios';

export type PhysicalSensorId = 'cpu' | 'gpu' | 'board' | 'psu';

export type MixSensorMode = 'max' | 'min' | 'average' | 'sum' | 'difference' | 'top-n';
export type MixCurveMode = 'max' | 'min' | 'average' | 'sum' | 'difference';
/** Reduction across the inputs of one frame (space). `difference` needs exactly two inputs. */
export type SpatialMode = MixSensorMode;
/** Operation applied to the inputs an aggregate sensor keeps. Which inputs it keeps is `selectTop`, a separate choice. */
export type AggregateOperation = Exclude<SpatialMode, 'top-n'>;
/** Reduction across the frames of a window (time). */
export type TemporalMode = 'max' | 'min' | 'average';
export type AggregateGroup = 'sources' | 'cores';
export type SensorPresetId = 'hotter' | 'smoothed' | 'peaks' | 'sustained';
export type CurveInterpolation = 'linear' | 'smooth';

export interface CurvePoint {
  temp: number;
  speed: number;
}

export interface MixCustomSensor {
  id: string;
  kind: 'mix';
  nameKey?: string;
  customName?: string;
  mode: MixSensorMode;
  topN: number;
  sourceIds: string[];
}

export interface TimeAvgCustomSensor {
  id: string;
  kind: 'time-avg';
  nameKey?: string;
  customName?: string;
  sourceId: string;
  windowSec: number;
  history: number[];
}

/**
 * Spatial and temporal aggregation in a chosen order. Inputs are either selected sensors or the
 * simulated per-core readings of the processor. `history` holds the earlier raw input frames,
 * oldest first; the current frame is added when the sensor is evaluated.
 */
export interface AggregateCustomSensor {
  id: string;
  kind: 'aggregate';
  nameKey?: string;
  customName?: string;
  group: AggregateGroup;
  sourceIds: string[];
  spatial: AggregateOperation;
  /** Keeps only the N hottest inputs of each frame before `spatial` applies; null keeps all of them. */
  selectTop: number | null;
  temporal: TemporalMode;
  windowSec: number;
  /** True reduces each input over time first, then across inputs. False reduces across inputs per frame first. */
  timeFirst: boolean;
  history: number[][];
}

export type CustomSensor = MixCustomSensor | TimeAvgCustomSensor | AggregateCustomSensor;

export interface GraphCurve {
  id: string;
  kind: 'graph';
  nameKey?: string;
  customName?: string;
  sourceId: string;
  interpolation: CurveInterpolation;
  points: CurvePoint[];
}

export interface MixCurve {
  id: string;
  kind: 'mix';
  nameKey?: string;
  customName?: string;
  mode: MixCurveMode;
  curveIds: string[];
}

export type FanCurve = GraphCurve | MixCurve;

export interface FanControl {
  id: string;
  nameKey?: string;
  customName?: string;
  enabled: boolean;
  curveId: string | null;
  manualMode: boolean;
  manualPercent: number;
  calibrated: boolean;
  stepUpPctPerSec: number;
  stepDownPctPerSec: number;
  startPct: number;
  stopPct: number;
  offsetPct: number;
  minPct: number;
  maxPct: number;
  maxRpm: number;
  /** Simulated speed, in percent of duty. Only the simulation step moves it; it is never the setpoint. */
  currentPct: number;
}

export interface CoolingState {
  temps: Record<PhysicalSensorId, number>;
  sensors: CustomSensor[];
  curves: FanCurve[];
  controls: FanControl[];
  nextId: number;
  /** Simulation clock, in steps. Drives the illustrative per-core readings. */
  tick: number;
}

export interface ControlOutput {
  /** Setpoint after curve, offset, start/stop thresholds and limits. Null when nothing drives the control. */
  target: number | null;
  /** Simulated speed that follows the target through the step limits. */
  percent: number | null;
  rpm: Reading<number>;
  active: boolean;
}

export interface EvaluatedCooling {
  /** Simulated per-core temperatures of the processor, or null when its reading is unusable. */
  cores: number[] | null;
  sensorReadings: Map<string, Reading<number>>;
  curveOutputs: Map<string, { percent: number | null; drivingCurveId?: string; inputTemp?: number | null }>;
  controlOutputs: Map<string, ControlOutput>;
}

export const PHYSICAL_SENSORS: readonly { id: PhysicalSensorId; nameKey: string }[] = [
  { id: 'cpu', nameKey: 'cooling-source-cpu' },
  { id: 'gpu', nameKey: 'cooling-source-gpu' },
  { id: 'board', nameKey: 'cooling-source-board' },
  { id: 'psu', nameKey: 'cooling-source-psu' },
];

function baseTempsForScenario(scenarioId: ScenarioId): Record<PhysicalSensorId, number> {
  switch (scenarioId) {
    case 'simple':
    case 'sensor-gaps':
    case 'modules-off':
      return { cpu: 41, gpu: 38, board: 33, psu: 31 };
    case 'multi-gpu':
      return { cpu: 64, gpu: 68, board: 41, psu: 38 };
    case 'external-control':
      return { cpu: 55, gpu: 51, board: 38, psu: 35 };
    default:
      return { cpu: 52, gpu: 48, board: 37, psu: 34 };
  }
}

export function createDefaultCoolingState(scenarioId: ScenarioId): CoolingState {
  const temps = baseTempsForScenario(scenarioId);
  const compact = scenarioId === 'simple' || scenarioId === 'sensor-gaps' || scenarioId === 'modules-off';

  const sensors: CustomSensor[] = [
    {
      id: 'sensor-hotspot',
      kind: 'mix',
      nameKey: 'cooling-default-sensor-hotspot',
      mode: 'max',
      topN: 2,
      sourceIds: ['cpu', 'gpu'],
    },
    {
      id: 'sensor-cpu-avg',
      kind: 'time-avg',
      nameKey: 'cooling-default-sensor-cpu-avg',
      sourceId: 'cpu',
      windowSec: 10,
      history: Array.from({ length: 10 }, () => temps.cpu),
    },
  ];

  const curves: FanCurve[] = [
    {
      id: 'curve-cpu-quiet',
      kind: 'graph',
      nameKey: 'cooling-default-curve-cpu',
      sourceId: 'sensor-cpu-avg',
      interpolation: 'smooth',
      points: [
        { temp: 30, speed: 22 },
        { temp: 50, speed: 34 },
        { temp: 68, speed: 58 },
        { temp: 82, speed: 85 },
        { temp: 92, speed: 100 },
      ],
    },
    {
      id: 'curve-gpu-perf',
      kind: 'graph',
      nameKey: 'cooling-default-curve-gpu',
      sourceId: 'gpu',
      interpolation: 'linear',
      points: [
        { temp: 35, speed: 25 },
        { temp: 55, speed: 45 },
        { temp: 72, speed: 74 },
        { temp: 85, speed: 100 },
      ],
    },
    {
      id: 'curve-psu-thermal',
      kind: 'graph',
      nameKey: 'cooling-default-curve-psu',
      sourceId: 'psu',
      interpolation: 'linear',
      points: [
        { temp: 30, speed: 0 },
        { temp: 45, speed: 30 },
        { temp: 60, speed: 60 },
        { temp: 75, speed: 100 },
      ],
    },
    {
      id: 'curve-case-mix',
      kind: 'mix',
      nameKey: 'cooling-default-curve-case',
      mode: 'max',
      curveIds: ['curve-cpu-quiet', 'curve-gpu-perf'],
    },
  ];

  const makeControl = (
    id: string,
    nameKey: string,
    curveId: string | null,
    maxRpm: number,
    calibrated = true,
    enabled = true,
  ): FanControl => ({
    id,
    nameKey,
    enabled,
    curveId,
    manualMode: false,
    manualPercent: 40,
    calibrated,
    stepUpPctPerSec: 8,
    stepDownPctPerSec: 4,
    startPct: 25,
    stopPct: 15,
    offsetPct: 0,
    minPct: 20,
    maxPct: 100,
    maxRpm,
    currentPct: 0,
  });

  const controls: FanControl[] = compact
    ? [
        makeControl('ctrl-cpu', 'cooling-default-ctrl-cpu', 'curve-cpu-quiet', 2000, true),
        makeControl('ctrl-rear', 'cooling-default-ctrl-rear', 'curve-case-mix', 1600, true),
        makeControl('ctrl-psu', 'cooling-default-ctrl-psu', 'curve-psu-thermal', 1400, false),
      ]
    : [
        makeControl('ctrl-radiator', 'cooling-default-ctrl-radiator', 'curve-cpu-quiet', 2200, true),
        makeControl('ctrl-front-1', 'cooling-default-ctrl-front-1', 'curve-case-mix', 1600, true),
        makeControl('ctrl-front-2', 'cooling-default-ctrl-front-2', 'curve-case-mix', 1600, true),
        makeControl('ctrl-front-3', 'cooling-default-ctrl-front-3', 'curve-case-mix', 1600, true),
        makeControl('ctrl-rear', 'cooling-default-ctrl-rear', 'curve-case-mix', 1600, true),
        makeControl('ctrl-bottom', 'cooling-default-ctrl-bottom', 'curve-gpu-perf', 1800, true),
        makeControl('ctrl-psu', 'cooling-default-ctrl-psu', 'curve-psu-thermal', 1400, false),
      ];

  const state: CoolingState = { temps, sensors, curves, controls, nextId: 1, tick: 0 };
  seedControlSpeeds(state);
  return state;
}

export function cloneCoolingState(state: CoolingState): CoolingState {
  return JSON.parse(JSON.stringify(state)) as CoolingState;
}

// A stored session is restored only when its shape is one this model can evaluate. These checks are
// deliberately shallow: they reject entries that would throw or produce NaN, not every odd value.
function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isFiniteNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value);
}

function isStringArray(value: unknown): boolean {
  return Array.isArray(value) && value.every((item) => typeof item === 'string');
}

function isNumberArray(value: unknown): boolean {
  return Array.isArray(value) && value.every(isFiniteNumber);
}

const SPATIAL_MODES: readonly string[] = ['max', 'min', 'average', 'sum', 'difference', 'top-n'];
const CURVE_MODES: readonly string[] = ['max', 'min', 'average', 'sum', 'difference'];
const TEMPORAL_MODES: readonly string[] = ['max', 'min', 'average'];
const CONTROL_NUMBERS = [
  'manualPercent', 'stepUpPctPerSec', 'stepDownPctPerSec', 'startPct', 'stopPct',
  'offsetPct', 'minPct', 'maxPct', 'maxRpm', 'currentPct',
] as const;

function isStoredSensor(value: unknown): boolean {
  if (!isRecord(value) || typeof value.id !== 'string') return false;
  if (value.kind === 'mix') {
    return isStringArray(value.sourceIds) && SPATIAL_MODES.includes(value.mode as string)
      && isFiniteNumber(value.topN);
  }
  if (value.kind === 'time-avg') {
    return typeof value.sourceId === 'string' && isFiniteNumber(value.windowSec) && isNumberArray(value.history);
  }
  if (value.kind === 'aggregate') {
    // `spatial: 'top-n'` and a missing `selectTop` are the legacy shape, migrated below.
    return isStringArray(value.sourceIds) && (value.group === 'sources' || value.group === 'cores')
      && SPATIAL_MODES.includes(value.spatial as string) && TEMPORAL_MODES.includes(value.temporal as string)
      && (value.selectTop === null || value.selectTop === undefined || isFiniteNumber(value.selectTop))
      && isFiniteNumber(value.windowSec) && typeof value.timeFirst === 'boolean'
      && Array.isArray(value.history) && value.history.every(isNumberArray);
  }
  return false;
}

function isStoredCurve(value: unknown): boolean {
  if (!isRecord(value) || typeof value.id !== 'string') return false;
  if (value.kind === 'graph') {
    return Array.isArray(value.points)
      && value.points.every((point) => isRecord(point) && isFiniteNumber(point.temp) && isFiniteNumber(point.speed));
  }
  if (value.kind === 'mix') return isStringArray(value.curveIds) && CURVE_MODES.includes(value.mode as string);
  return false;
}

function isStoredControl(value: unknown): boolean {
  return isRecord(value) && typeof value.id === 'string' && typeof value.enabled === 'boolean'
    && typeof value.manualMode === 'boolean' && (value.curveId === null || typeof value.curveId === 'string')
    && CONTROL_NUMBERS.every((key) => isFiniteNumber(value[key]));
}

export function parseCoolingState(raw: string | null, scenarioId: ScenarioId): CoolingState | null {
  if (!raw) return null;
  try {
    const parsed = JSON.parse(raw) as Partial<CoolingState>;
    if (
      !parsed || typeof parsed !== 'object'
      || !isRecord(parsed.temps) || !Object.values(parsed.temps).every(isFiniteNumber) || !Array.isArray(parsed.sensors)
      || !Array.isArray(parsed.curves) || !Array.isArray(parsed.controls)
      || !parsed.sensors.every(isStoredSensor) || !parsed.curves.every(isStoredCurve)
      || !parsed.controls.every(isStoredControl)
    ) {
      return null;
    }
    const base = createDefaultCoolingState(scenarioId);
    return {
      temps: { ...base.temps, ...parsed.temps },
      sensors: parsed.sensors.map((sensor) => {
        // Earlier sessions folded the hottest-N selection into the operation; split them.
        const legacy = sensor as unknown as { kind: string; spatial?: string; topN?: number };
        if (legacy.kind === 'aggregate' && legacy.spatial === 'top-n') {
          return { ...sensor, spatial: 'average', selectTop: legacy.topN ?? 1 } as CustomSensor;
        }
        return sensor;
      }),
      curves: parsed.curves,
      controls: parsed.controls,
      nextId: typeof parsed.nextId === 'number' && Number.isFinite(parsed.nextId) ? parsed.nextId : 1,
      tick: typeof parsed.tick === 'number' && Number.isSafeInteger(parsed.tick) ? parsed.tick : 0,
    };
  } catch {
    return null;
  }
}

export function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value));
}

export function interpolateGraphCurve(points: readonly CurvePoint[], temp: number, mode: CurveInterpolation): number {
  if (points.length === 0) return 0;
  if (points.length === 1 || temp <= points[0]!.temp) return clamp(points[0]!.speed, 0, 100);
  const last = points.at(-1)!;
  if (temp >= last.temp) return clamp(last.speed, 0, 100);

  let idx = 0;
  while (idx < points.length - 1 && temp > points[idx + 1]!.temp) idx += 1;
  const p0 = points[idx]!;
  const p1 = points[idx + 1]!;
  const dx = p1.temp - p0.temp;
  if (dx <= 0) return clamp(p0.speed, 0, 100);
  const t = (temp - p0.temp) / dx;

  if (mode === 'linear' || points.length < 3) {
    return clamp(p0.speed + t * (p1.speed - p0.speed), 0, 100);
  }

  // Fritsch–Carlson monotone piecewise cubic Hermite interpolation.
  const tangents = computeMonotoneTangents(points);
  const m0 = tangents[idx]!;
  const m1 = tangents[idx + 1]!;
  const t2 = t * t;
  const t3 = t2 * t;
  const h00 = 2 * t3 - 3 * t2 + 1;
  const h10 = t3 - 2 * t2 + t;
  const h01 = -2 * t3 + 3 * t2;
  const h11 = t3 - t2;
  return clamp(h00 * p0.speed + h10 * dx * m0 + h01 * p1.speed + h11 * dx * m1, 0, 100);
}

function computeMonotoneTangents(points: readonly CurvePoint[]): number[] {
  const n = points.length;
  const deltas: number[] = [];
  for (let i = 0; i < n - 1; i += 1) {
    const dx = points[i + 1]!.temp - points[i]!.temp;
    deltas.push(dx > 0 ? (points[i + 1]!.speed - points[i]!.speed) / dx : 0);
  }
  const tangents = new Array<number>(n).fill(0);
  tangents[0] = deltas[0]!;
  tangents[n - 1] = deltas[n - 2]!;
  for (let i = 1; i < n - 1; i += 1) {
    const d0 = deltas[i - 1]!;
    const d1 = deltas[i]!;
    if (d0 * d1 <= 0) {
      tangents[i] = 0;
    } else {
      tangents[i] = (d0 + d1) / 2;
    }
  }
  for (let i = 0; i < n - 1; i += 1) {
    const d = deltas[i]!;
    if (d === 0) {
      tangents[i] = 0;
      tangents[i + 1] = 0;
    } else {
      const a = tangents[i]! / d;
      const b = tangents[i + 1]! / d;
      const mag = Math.hypot(a, b);
      if (mag > 3) {
        const scale = 3 / mag;
        tangents[i] = scale * a * d;
        tangents[i + 1] = scale * b * d;
      }
    }
  }
  return tangents;
}

export function buildCurveSvgPath(
  points: readonly CurvePoint[],
  mode: CurveInterpolation,
  width: number,
  height: number,
): { line: string; area: string } {
  if (points.length === 0) return { line: '', area: '' };
  const toX = (temp: number) => (clamp(temp, 0, 100) / 100) * width;
  const toY = (speed: number) => height - (clamp(speed, 0, 100) / 100) * height;
  const samples: string[] = [];

  if (mode === 'linear' || points.length < 3) {
    const first = points[0]!;
    const last = points.at(-1)!;
    samples.push(`M 0 ${toY(first.speed).toFixed(2)}`);
    samples.push(`L ${toX(first.temp).toFixed(2)} ${toY(first.speed).toFixed(2)}`);
    for (let i = 1; i < points.length; i += 1) {
      samples.push(`L ${toX(points[i]!.temp).toFixed(2)} ${toY(points[i]!.speed).toFixed(2)}`);
    }
    if (last.temp < 100) samples.push(`L ${width.toFixed(2)} ${toY(last.speed).toFixed(2)}`);
  } else {
    const steps = 60;
    for (let i = 0; i <= steps; i += 1) {
      const temp = (i / steps) * 100;
      const speed = interpolateGraphCurve(points, temp, mode);
      samples.push(`${i === 0 ? 'M' : 'L'} ${toX(temp).toFixed(2)} ${toY(speed).toFixed(2)}`);
    }
  }

  const line = samples.join(' ');
  const area = `${line} L ${width.toFixed(2)} ${height.toFixed(2)} L 0 ${height.toFixed(2)} Z`;
  return { line, area };
}

export function dutyToRpm(percent: number, maxRpm: number): number {
  if (percent <= 0) return 0;
  const normalized = clamp(percent, 0, 100) / 100;
  // Realistic nonlinear idle floor (~28% of max RPM at minimum spin).
  const rpm = maxRpm * (0.22 + 0.78 * normalized);
  return Math.round(rpm / 10) * 10;
}

export function wouldCreateSensorCycle(
  sensors: readonly CustomSensor[],
  targetId: string,
  candidateSourceId: string,
): boolean {
  if (candidateSourceId === targetId) return true;
  const map = new Map(sensors.map((sensor) => [sensor.id, sensor]));
  const visited = new Set<string>();
  const stack = [candidateSourceId];
  while (stack.length > 0) {
    const current = stack.pop()!;
    if (current === targetId) return true;
    if (visited.has(current)) continue;
    visited.add(current);
    const sensor = map.get(current);
    if (!sensor) continue;
    if (sensor.kind === 'time-avg') stack.push(sensor.sourceId);
    else if (sensor.kind === 'mix' || sensor.group === 'sources') stack.push(...sensor.sourceIds);
  }
  return false;
}

export function wouldCreateCurveCycle(
  curves: readonly FanCurve[],
  targetId: string,
  candidateCurveId: string,
): boolean {
  if (candidateCurveId === targetId) return true;
  const map = new Map(curves.map((curve) => [curve.id, curve]));
  const visited = new Set<string>();
  const stack = [candidateCurveId];
  while (stack.length > 0) {
    const current = stack.pop()!;
    if (current === targetId) return true;
    if (visited.has(current)) continue;
    visited.add(current);
    const curve = map.get(current);
    if (curve?.kind === 'mix') stack.push(...curve.curveIds);
  }
  return false;
}

export const CORE_COUNT = 16;
export const MAX_WINDOW_SEC = 120;

/** Illustrative per-core temperatures: a hot spot that moves with the simulation clock. Never hardware data. */
export function coreTemperatures(cpuTemp: number, tick: number): number[] {
  return Array.from({ length: CORE_COUNT }, (_, i) =>
    Math.round(clamp(cpuTemp + ((((i * 7 + tick * 3) % 17) + 17) % 17) - 8, 20, 100) * 10) / 10);
}

/** Reduces values by a spatial mode. Returns null when the mode cannot apply (difference needs exactly two). */
export function reduceValues(values: readonly number[], mode: SpatialMode, topN = 1): number | null {
  if (values.length === 0) return null;
  switch (mode) {
    case 'max': return Math.max(...values);
    case 'min': return Math.min(...values);
    case 'average': return values.reduce((a, b) => a + b, 0) / values.length;
    case 'sum': return values.reduce((a, b) => a + b, 0);
    case 'difference': return values.length === 2 ? values[0]! - values[1]! : null;
    default: {
      const top = [...values].sort((a, b) => b - a).slice(0, clamp(Math.round(topN), 1, values.length));
      return top.reduce((a, b) => a + b, 0) / top.length;
    }
  }
}

/**
 * Applies the spatial and temporal reductions of a window of frames in the configured order.
 * Order matters: the maximum over time of per-frame averages differs from the average of per-input maxima.
 */
export function aggregateFrames(
  frames: readonly (readonly number[])[],
  spatial: AggregateOperation,
  selectTop: number | null,
  temporal: TemporalMode,
  timeFirst: boolean,
): number | null {
  if (frames.length === 0) return null;
  const across = (values: readonly number[]) => reduceValues(
    selectTop === null ? values : [...values].sort((a, b) => b - a).slice(0, clamp(Math.round(selectTop), 1, values.length)),
    spatial,
  );
  if (!timeFirst) {
    const perFrame = frames.map(across);
    if (perFrame.some((value) => value === null)) return null;
    return reduceValues(perFrame as number[], temporal);
  }
  const width = frames[0]!.length;
  const perInput: number[] = [];
  for (let i = 0; i < width; i += 1) {
    const reduced = reduceValues(frames.map((frame) => frame[i]!), temporal);
    if (reduced === null) return null;
    perInput.push(reduced);
  }
  return across(perInput);
}

/** Raw input frame of an aggregate sensor, or the reading that explains why there is none. */
function aggregateFrame(
  sensor: AggregateCustomSensor,
  read: (id: string) => Reading<number> | undefined,
  tick: number,
): { frame: number[]; fresh: boolean } | { reading: Reading<number> } {
  const ids = sensor.group === 'cores' ? ['cpu'] : sensor.sourceIds;
  const inputs = ids.map((id) => read(id) ?? ({ state: 'unavailable' } as Reading<number>));
  const usable = inputs.filter((r): r is { state: 'fresh' | 'stale'; value: number } => 'value' in r);
  if (inputs.length === 0 || usable.length !== inputs.length) {
    if (inputs.some((r) => r.state === 'error')) return { reading: { state: 'error' } };
    if (inputs.some((r) => r.state === 'loading')) return { reading: { state: 'loading' } };
    return { reading: { state: 'unavailable' } };
  }
  const fresh = usable.every((r) => r.state === 'fresh');
  return {
    frame: sensor.group === 'cores' ? coreTemperatures(usable[0]!.value, tick) : usable.map((r) => r.value),
    fresh,
  };
}

/** Builds the sensor of a named preset. The presets mirror the recipes of the #276 prototype. */
export function createPresetSensor(preset: SensorPresetId, id: string, customName: string): AggregateCustomSensor {
  const base = {
    id, kind: 'aggregate' as const, customName, history: [] as number[][],
  };
  switch (preset) {
    case 'hotter':
      return { ...base, group: 'sources', sourceIds: ['cpu', 'gpu'], spatial: 'max', selectTop: null, temporal: 'max', windowSec: 1, timeFirst: false };
    case 'smoothed':
      return { ...base, group: 'sources', sourceIds: ['cpu'], spatial: 'max', selectTop: null, temporal: 'average', windowSec: 5, timeFirst: false };
    case 'peaks':
      return { ...base, group: 'cores', sourceIds: [], spatial: 'average', selectTop: 10, temporal: 'max', windowSec: 5, timeFirst: true };
    default:
      return { ...base, group: 'cores', sourceIds: [], spatial: 'average', selectTop: 10, temporal: 'max', windowSec: 5, timeFirst: false };
  }
}

function evaluateSensors(state: CoolingState, scenario: Scenario): Map<string, Reading<number>> {
  const result = new Map<string, Reading<number>>();
  const tempState = scenario.cooling.temperature.state;

  for (const { id } of PHYSICAL_SENSORS) {
    const value = Math.round(state.temps[id] * 10) / 10;
    if (tempState === 'unavailable' || tempState === 'loading' || tempState === 'error') {
      result.set(id, { state: tempState });
    } else {
      result.set(id, { state: tempState, value });
    }
  }

  const sensorMap = new Map(state.sensors.map((sensor) => [sensor.id, sensor]));
  const visiting = new Set<string>();

  const evalCustom = (id: string): Reading<number> => {
    const cached = result.get(id);
    if (cached) return cached;
    const sensor = sensorMap.get(id);
    if (!sensor || visiting.has(id)) return { state: 'unavailable' };
    visiting.add(id);

    let out: Reading<number> = { state: 'unavailable' };
    if (sensor.kind === 'mix') {
      const readings = sensor.sourceIds.map((src) => evalCustom(src));
      const values = readings.filter((r): r is { state: 'fresh' | 'stale'; value: number } => 'value' in r);
      if (values.length > 0 && values.length === readings.length) {
        const allFresh = values.every((r) => r.state === 'fresh');
        const computed = reduceValues(values.map((r) => r.value), sensor.mode, sensor.topN);
        if (computed !== null) out = { state: allFresh ? 'fresh' : 'stale', value: Math.round(computed * 10) / 10 };
      } else if (readings.some((r) => r.state === 'error')) {
        out = { state: 'error' };
      } else if (readings.some((r) => r.state === 'loading')) {
        out = { state: 'loading' };
      }
    } else if (sensor.kind === 'aggregate') {
      const input = aggregateFrame(sensor, evalCustom, state.tick);
      if ('reading' in input) {
        out = input.reading;
      } else {
        const compatible = sensor.history.filter((frame) => frame.length === input.frame.length);
        const window = clamp(Math.round(sensor.windowSec), 1, MAX_WINDOW_SEC);
        const earlier = window > 1 ? compatible.slice(-(window - 1)) : [];
        const frames = [...earlier, input.frame];
        const value = aggregateFrames(frames, sensor.spatial, sensor.selectTop, sensor.temporal, sensor.timeFirst);
        if (value !== null) out = { state: input.fresh ? 'fresh' : 'stale', value: Math.round(value * 10) / 10 };
      }
    } else {
      const src = evalCustom(sensor.sourceId);
      if ('value' in src) {
        // With no recorded history (just reset), the average is the current value, never a zero-filled window.
        const samples = sensor.history.length > 0 ? sensor.history : [src.value];
        const avg = samples.reduce((a, b) => a + b, 0) / samples.length;
        out = { state: src.state, value: Math.round(avg * 10) / 10 };
      } else {
        out = src;
      }
    }

    visiting.delete(id);
    result.set(id, out);
    return out;
  };

  for (const sensor of state.sensors) evalCustom(sensor.id);
  return result;
}

function evaluateCurves(
  state: CoolingState,
  sensorReadings: Map<string, Reading<number>>,
): Map<string, { percent: number | null; drivingCurveId?: string; inputTemp?: number | null }> {
  const result = new Map<string, { percent: number | null; drivingCurveId?: string; inputTemp?: number | null }>();
  const curveMap = new Map(state.curves.map((curve) => [curve.id, curve]));
  const visiting = new Set<string>();

  const evalCurve = (id: string): { percent: number | null; drivingCurveId?: string; inputTemp?: number | null } => {
    const cached = result.get(id);
    if (cached) return cached;
    const curve = curveMap.get(id);
    if (!curve || visiting.has(id)) return { percent: null };
    visiting.add(id);

    let out: { percent: number | null; drivingCurveId?: string; inputTemp?: number | null } = { percent: null };
    if (curve.kind === 'graph') {
      const reading = sensorReadings.get(curve.sourceId);
      if (reading && 'value' in reading) {
        const pct = interpolateGraphCurve(curve.points, reading.value, curve.interpolation);
        out = { percent: Math.round(pct * 10) / 10, inputTemp: reading.value };
      } else {
        out = { percent: null, inputTemp: null };
      }
    } else {
      // ADR 0015: every referenced input is required, so one unresolved child leaves the mix unresolved.
      const children = curve.curveIds.map((cid) => ({ id: cid, percent: evalCurve(cid).percent }));
      if (children.length > 0 && children.every((child) => child.percent !== null)) {
        const values = children.map((child) => child.percent as number);
        if (curve.mode === 'max' || curve.mode === 'min') {
          const best = children.reduce((a, b) =>
            (curve.mode === 'max' ? b.percent! > a.percent! : b.percent! < a.percent!) ? b : a);
          out = { percent: Math.round(best.percent! * 10) / 10, drivingCurveId: best.id };
        } else {
          const combined = reduceValues(values, curve.mode);
          if (combined !== null) out = { percent: Math.round(clamp(combined, 0, 100) * 10) / 10 };
        }
      }
    }

    visiting.delete(id);
    result.set(id, out);
    return out;
  };

  for (const curve of state.curves) evalCurve(curve.id);
  return result;
}

export function computeControlTargetPercent(
  control: FanControl,
  curveOutputs: Map<string, { percent: number | null }>,
): number | null {
  if (!control.enabled) return 0;
  let demand: number | null = null;
  if (control.manualMode) {
    demand = clamp(control.manualPercent, 0, 100);
  } else if (control.curveId) {
    const curveOut = curveOutputs.get(control.curveId);
    if (curveOut && curveOut.percent !== null) {
      demand = clamp(curveOut.percent + control.offsetPct, 0, 100);
    }
  }
  if (demand === null) return null;

  const wasRunning = control.currentPct > 0;
  if (!wasRunning && demand < control.startPct) return 0;
  if (wasRunning && demand <= control.stopPct && control.stopPct < control.startPct) return 0;
  return clamp(demand, control.minPct, control.maxPct);
}

/**
 * Seeds each control's simulated speed with its current target. Used only to build a starting
 * state (default or reset); edits must never call it, so a changed input moves the target and
 * the simulation step moves the speed.
 */
export function seedControlSpeeds(state: CoolingState, scenario?: Scenario): void {
  const sensorReadings = scenario
    ? evaluateSensors(state, scenario)
    : new Map<string, Reading<number>>(
        [
          ...PHYSICAL_SENSORS.map(({ id }) => [id, { state: 'fresh', value: state.temps[id] } as const] as const),
        ],
      );
  if (!scenario) {
    // Seed custom sensors during default initialization.
    for (const sensor of state.sensors) {
      if (sensor.kind === 'time-avg') {
        const src = sensorReadings.get(sensor.sourceId);
        if (src && 'value' in src) sensorReadings.set(sensor.id, src);
      } else {
        const vals = sensor.sourceIds
          .map((id) => sensorReadings.get(id))
          .filter((r): r is { state: 'fresh'; value: number } => Boolean(r && 'value' in r))
          .map((r) => r.value);
        if (vals.length > 0) {
          sensorReadings.set(sensor.id, { state: 'fresh', value: Math.max(...vals) });
        }
      }
    }
  }
  const curveOutputs = evaluateCurves(state, sensorReadings);
  for (const control of state.controls) {
    const target = computeControlTargetPercent(control, curveOutputs);
    if (target !== null) control.currentPct = Math.round(target * 10) / 10;
  }
}

export function evaluateCooling(state: CoolingState, scenario: Scenario): EvaluatedCooling {
  const sensorReadings = evaluateSensors(state, scenario);
  const curveOutputs = evaluateCurves(state, sensorReadings);
  const controlOutputs = new Map<string, ControlOutput>();

  const fanState = scenario.cooling.fanSpeed.state;
  const controlAllowed = scenario.cooling.control === 'available';

  for (const control of state.controls) {
    const target = computeControlTargetPercent(control, curveOutputs);
    const effectivePct = !control.enabled
      ? 0
      : controlAllowed && target !== null
        ? control.currentPct
        : null;

    let rpm: Reading<number>;
    if (fanState === 'loading' || fanState === 'error' || fanState === 'unavailable') {
      rpm = { state: fanState };
    } else if (effectivePct === null) {
      rpm = scenario.cooling.fanSpeed.state === 'stale'
        ? { state: 'stale', value: dutyToRpm(control.currentPct, control.maxRpm) }
        : { state: 'fresh', value: dutyToRpm(control.currentPct || 35, control.maxRpm) };
    } else {
      rpm = { state: fanState, value: dutyToRpm(effectivePct, control.maxRpm) };
    }

    controlOutputs.set(control.id, {
      target: control.enabled ? (target !== null ? Math.round(target * 10) / 10 : null) : 0,
      percent: effectivePct !== null ? Math.round(effectivePct * 10) / 10 : null,
      rpm,
      active: control.enabled && controlAllowed,
    });
  }

  const cpu = sensorReadings.get('cpu');
  const cores = cpu && 'value' in cpu ? coreTemperatures(cpu.value, state.tick) : null;
  return { cores, sensorReadings, curveOutputs, controlOutputs };
}

export function stepCoolingSimulation(state: CoolingState, scenario: Scenario, elapsedSeconds = 1): void {
  const sensorReadings = evaluateSensors(state, scenario);
  for (const sensor of state.sensors) {
    if (sensor.kind === 'time-avg') {
      const src = sensorReadings.get(sensor.sourceId);
      if (src && 'value' in src) {
        const next = [...sensor.history, src.value];
        const limit = clamp(sensor.windowSec, 1, 120);
        sensor.history = next.slice(-limit);
      }
    }
  }
  for (const sensor of state.sensors) {
    if (sensor.kind !== 'aggregate') continue;
    const input = aggregateFrame(sensor, (id) => sensorReadings.get(id), state.tick);
    if ('frame' in input) {
      const compatible = sensor.history.filter((frame) => frame.length === input.frame.length);
      sensor.history = [...compatible, input.frame].slice(-(MAX_WINDOW_SEC - 1));
    }
  }
  state.tick += 1;
  const updatedReadings = evaluateSensors(state, scenario);
  const curveOutputs = evaluateCurves(state, updatedReadings);
  for (const control of state.controls) {
    const target = computeControlTargetPercent(control, curveOutputs);
    if (target === null) continue;
    control.currentPct = stepControlSpeed(control, target, elapsedSeconds);
  }
}

/**
 * Moves the simulated speed one step toward the target. A start and a stop bypass the step
 * limits (ADR 0015 section 2, step 4); ordinary changes respect the configured steps.
 */
export function stepControlSpeed(control: FanControl, target: number, elapsedSeconds = 1): number {
  const speed = control.currentPct;
  if (target <= 0) return 0;
  if (speed <= 0) return Math.round(Math.min(target, Math.max(control.minPct, control.startPct)) * 10) / 10;
  const diff = target - speed;
  if (Math.abs(diff) < 0.1) return Math.round(target * 10) / 10;
  if (diff > 0) {
    const maxDelta = Math.max(0.5, control.stepUpPctPerSec) * elapsedSeconds;
    return Math.round(Math.min(target, speed + maxDelta) * 10) / 10;
  }
  const maxDelta = Math.max(0.5, control.stepDownPctPerSec) * elapsedSeconds;
  return Math.round(Math.max(target, speed - maxDelta) * 10) / 10;
}

/** Sensors, curves and controls that read a sensor. A used sensor cannot be deleted. */
export function sensorUsers(state: CoolingState, id: string): string[] {
  return [
    ...state.sensors.filter((sensor) =>
      sensor.id !== id && (sensor.kind === 'time-avg'
        ? sensor.sourceId === id
        : (sensor.kind === 'mix' || sensor.group === 'sources') && sensor.sourceIds.includes(id))).map((s) => s.id),
    ...state.curves.filter((curve) => curve.kind === 'graph' && curve.sourceId === id).map((c) => c.id),
  ];
}

/** Curves that mix a curve and controls that follow it. A used curve cannot be deleted. */
export function curveUsers(state: CoolingState, id: string): string[] {
  return [
    ...state.curves.filter((curve) => curve.kind === 'mix' && curve.curveIds.includes(id)).map((c) => c.id),
    ...state.controls.filter((control) => control.curveId === id).map((c) => c.id),
  ];
}

const INPUT_KEYS = ['group', 'sourceIds', 'sourceId'];
const NAME_KEYS = ['customName', 'nameKey'];

function dependsOn(sensors: readonly CustomSensor[], id: string, upstreamId: string): boolean {
  return wouldCreateSensorCycle(sensors, upstreamId, id) && id !== upstreamId;
}

/**
 * Applies a patch to a sensor and keeps recorded history honest. Frames recorded from an old input
 * set or an old definition are never mixed with new ones: the sensor's own history is cleared when
 * its inputs change, and the history of every sensor downstream is cleared when its definition
 * changes, because those frames hold values the old definition produced.
 */
export function applySensorPatch(state: CoolingState, id: string, patch: Partial<CustomSensor>): void {
  const target = state.sensors.find((sensor) => sensor.id === id);
  if (!target) return;
  const keys = Object.keys(patch).filter((key) => !NAME_KEYS.includes(key) && key !== 'history');
  Object.assign(target, patch);
  if (keys.length === 0) return;
  if (keys.some((key) => INPUT_KEYS.includes(key)) && 'history' in target) target.history = [];
  for (const sensor of state.sensors) {
    if (sensor.id !== id && 'history' in sensor && dependsOn(state.sensors, sensor.id, id)) sensor.history = [];
  }
}
