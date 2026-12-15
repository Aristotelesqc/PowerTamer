import type { Reading, Scenario, ScenarioId } from '../../../exploration/scenarios';

export type PhysicalSensorId = 'cpu' | 'gpu' | 'board' | 'psu';

export type MixSensorMode = 'max' | 'average' | 'top-n';
export type MixCurveMode = 'max' | 'min' | 'average';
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

export type CustomSensor = MixCustomSensor | TimeAvgCustomSensor;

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

export function parseCoolingState(raw: string | null, scenarioId: ScenarioId): CoolingState | null {
  if (!raw) return null;
  try {
    const parsed = JSON.parse(raw) as Partial<CoolingState>;
    if (
      !parsed || typeof parsed !== 'object'
      || !parsed.temps || !Array.isArray(parsed.sensors)
      || !Array.isArray(parsed.curves) || !Array.isArray(parsed.controls)
    ) {
      return null;
    }
    const base = createDefaultCoolingState(scenarioId);
    return {
      temps: { ...base.temps, ...parsed.temps },
      sensors: parsed.sensors,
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
    if (sensor.kind === 'mix') stack.push(...sensor.sourceIds);
    else stack.push(sensor.sourceId);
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
        const nums = values.map((r) => r.value);
        let computed = nums[0]!;
        if (sensor.mode === 'max') {
          computed = Math.max(...nums);
        } else if (sensor.mode === 'average') {
          computed = nums.reduce((a, b) => a + b, 0) / nums.length;
        } else {
          const sorted = [...nums].sort((a, b) => b - a);
          const slice = sorted.slice(0, clamp(sensor.topN, 1, sorted.length));
          computed = slice.reduce((a, b) => a + b, 0) / slice.length;
        }
        out = { state: allFresh ? 'fresh' : 'stale', value: Math.round(computed * 10) / 10 };
      } else if (readings.some((r) => r.state === 'error')) {
        out = { state: 'error' };
      } else if (readings.some((r) => r.state === 'loading')) {
        out = { state: 'loading' };
      }
    } else {
      const src = evalCustom(sensor.sourceId);
      if ('value' in src) {
        const window = Math.max(1, sensor.history.length);
        const sum = sensor.history.reduce((a, b) => a + b, 0);
        const avg = window > 0 ? sum / window : src.value;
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
      const children = curve.curveIds
        .map((cid) => ({ id: cid, eval: evalCurve(cid) }))
        .filter((entry): entry is { id: string; eval: { percent: number; drivingCurveId?: string } } => entry.eval.percent !== null);
      if (children.length > 0) {
        if (curve.mode === 'max') {
          let best = children[0]!;
          for (const child of children) {
            if (child.eval.percent > best.eval.percent) best = child;
          }
          out = { percent: Math.round(best.eval.percent * 10) / 10, drivingCurveId: best.id };
        } else if (curve.mode === 'min') {
          let best = children[0]!;
          for (const child of children) {
            if (child.eval.percent < best.eval.percent) best = child;
          }
          out = { percent: Math.round(best.eval.percent * 10) / 10, drivingCurveId: best.id };
        } else {
          const avg = children.reduce((acc, child) => acc + child.eval.percent, 0) / children.length;
          out = { percent: Math.round(avg * 10) / 10 };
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

  return { sensorReadings, curveOutputs, controlOutputs };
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
  const updatedReadings = evaluateSensors(state, scenario);
  const curveOutputs = evaluateCurves(state, updatedReadings);
  for (const control of state.controls) {
    const target = computeControlTargetPercent(control, curveOutputs);
    if (target === null) continue;
    control.currentPct = stepControlSpeed(control, target, elapsedSeconds);
  }
  state.tick += 1;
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
