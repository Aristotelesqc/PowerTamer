import { sample } from '../../../components/curve-preview/interpolate.ts';

// Illustrative readings only. These values never identify or address hardware.
export const fanIds = ['radiator', 'intake', 'exhaust', 'graphics'] as const;
export const modes = ['quiet', 'responsive', 'combined', 'manual'] as const;
export const sources = ['cpu', 'gpu', 'board', 'psu'] as const;
export const operations = ['maximum', 'minimum', 'average'] as const;
export const groups = ['both', 'cores', ...sources, 'mix'] as const;
export const recipes = ['hotter', 'smoothed', 'peaks', 'sustained'] as const;
export type Recipe = typeof recipes[number];
export const functions = [...operations, 'sum', 'difference'] as const;
type Operation = typeof functions[number];
type Group = typeof groups[number];
export type Source = typeof sources[number] | number;
export const coreCount = 16;

export function recipe(id: Recipe) {
  const cores = id === 'peaks' || id === 'sustained';
  return {
    inputs: ['cpu', 'gpu'] as Source[], id, group: (cores ? 'cores' : id === 'smoothed' ? 'cpu' : 'both') as Group,
    count: 10, seconds: id === 'hotter' ? 1 : 5, timeFirst: id === 'peaks',
    across: (cores ? 'average' : 'maximum') as Operation,
    over: (id === 'smoothed' ? 'average' : 'maximum') as Operation,
  };
}

const assignments: (typeof modes[number])[] = ['quiet', 'combined', 'quiet', 'responsive'];

export function defaults() {
  return {
    fans: fanIds.map((_, i) => ({
      enabled: true, mode: assignments[i]!, manual: 50, minimum: 15, maximum: 100,
      offset: 0, start: 25, stop: 10, rise: 10, fall: 5, calibrated: false, speed: 40,
    })),
    curves: [
      { source: 0 as Source, xs: [20, 35, 45, 55, 65, 75, 90], points: [15, 25, 38, 50, 64, 80, 100], smooth: true },
      { source: 'gpu' as Source, xs: [25, 35, 50, 55, 65, 75], points: [20, 30, 55, 65, 85, 100], smooth: true },
    ],
    rules: [recipe('hotter'), recipe('smoothed')],
    combine: operations[0] as Operation, cpu: 49, gpu: 42, board: 34, psu: 38, time: 0,
    history: Array.from({ length: 30 }, (_, i) => ({ board: 34, psu: 38, cpu: 40 + i % 9, gpu: 38 + i % 6, time: i - 30 })),
  };
}
export type Workspace = ReturnType<typeof defaults>;
export type Fan = Workspace['fans'][number];

export function combine(a: number, b: number, op: Operation) {
  return Math.max(0, Math.min(100, Math.round(aggregate([a, b], op))));
}

type Frame = Workspace['history'][number];

function aggregate(values: number[], op: Operation) {
  if (op === 'sum') return values.reduce((sum, v) => sum + v, 0);
  if (op === 'difference') return values[0]! - values[1]!;
  if (op === 'average') return values.reduce((sum, v) => sum + v, 0) / values.length;
  return op === 'maximum' ? Math.max(...values) : Math.min(...values);
}

function inputs(frame: Frame, group: Exclude<Group, 'mix'>) {
  if (group === 'both') return [frame.cpu, frame.gpu];
  if (group !== 'cores') return [frame[group]];
  // Independent illustrative per-core readings with a moving hot spot.
  return Array.from({ length: coreCount }, (_, i) =>
    Math.max(20, Math.min(100, frame.cpu + ((i * 7 + frame.time * 3) % 17 + 17) % 17 - 8)));
}

type Rule = ReturnType<typeof recipe>;

export function calculate(frames: Frame[], rule: Rule, upstream: number[][] = []) {
  const start = Math.max(0, frames.length - rule.seconds);
  const rows = frames.slice(start).map((frame, index) => rule.group === 'mix'
    ? rule.inputs.map(source => typeof source === 'number' ? upstream[source]![start + index]! : frame[source])
    : inputs(frame, rule.group));
  const reduce = (values: number[]) => aggregate(rule.group === 'cores'
    ? values.toSorted((a, b) => b - a).slice(0, rule.count) : values, rule.across);
  const time = (values: number[]) => aggregate(values, rule.over);
  const value = rule.timeFirst
    ? reduce(rows[0]!.map((_, i) => time(rows.map(row => row[i]!))))
    : time(rows.map(reduce));
  return Math.round(value * 10) / 10;
}

export function sensors(s: Workspace) {
  // Earlier slots are the only legal inputs. Recompute the bounded history in
  // dependency order so edits never mix old and new formulas in a time window.
  const frames = [...s.history, s];
  const series: number[][] = [];
  for (const rule of s.rules) {
    series.push(frames.map((_, i) => calculate(frames.slice(0, i + 1), rule, series)));
  }
  return series.map(row => row.at(-1)!);
}

export function evaluate(s: Workspace, readings = sensors(s)) {
  return s.curves.map(({ source, xs, points, smooth }) => {
    const temperature = typeof source === 'number' ? readings[source]! : s[source];
    const demand = Math.round(sample(xs, points, temperature, smooth));
    return { temperature, demand, position: Math.min(1, Math.max(0, temperature / 100)) };
  });
}

export function target(fan: Fan, s: Workspace, values = evaluate(s)) {
  const [a, b] = values;
  const demand = { manual: fan.manual, quiet: a!.demand, responsive: b!.demand,
    combined: combine(a!.demand, b!.demand, s.combine) }[fan.mode] + fan.offset;
  if (demand <= fan.stop || (!fan.speed && demand < fan.start)) return 0;
  return Math.max(fan.minimum, Math.min(fan.maximum, demand));
}

export function advance(s: Workspace) {
  const values = evaluate(s);
  for (const f of s.fans) {
    if (!f.enabled) continue;
    f.speed += Math.max(-f.fall, Math.min(f.rise, target(f, s, values) - f.speed));
  }
  s.history = [...s.history.slice(-29), { cpu: s.cpu, gpu: s.gpu, board: s.board, psu: s.psu, time: s.time }];
  s.time++;
}

export function restore(json: string): Workspace {
  const s: Workspace = JSON.parse(json);
  const valid = (v: number, min = 0, max = 100) => Number.isInteger(v) && v >= min && v <= max;
  if (s?.fans?.length !== fanIds.length || !s.fans.every(f =>
    typeof f.enabled === 'boolean' && typeof f.calibrated === 'boolean' && modes.includes(f.mode) &&
    valid(f.manual) && valid(f.speed) && valid(f.minimum) && valid(f.maximum, f.minimum) &&
    valid(f.start, 1) && valid(f.stop, 0, f.start - 1) && valid(f.offset, -50, 50) &&
    valid(f.rise, 1) && valid(f.fall, 1)) ||
    !Array.isArray(s.rules) || !valid(s.rules.length, 1, 8) || !s.rules.every((r, i) =>
      Array.isArray(r.inputs) && valid(r.inputs.length, 1, i + sources.length) &&
      new Set(r.inputs).size === r.inputs.length &&
      r.inputs.every(v => typeof v === 'number' ? valid(v, 0, i - 1) : sources.includes(v)) &&
      (r.across !== 'difference' || (r.group === 'mix' && r.inputs.length === 2)) &&
      recipes.includes(r.id) && groups.includes(r.group) && functions.includes(r.across) && (r.group === 'mix' || r.across !== 'sum') && operations.some(op => op === r.over) &&
      valid(r.seconds, 1, 30) && valid(r.count, 1, coreCount) && typeof r.timeFirst === 'boolean') ||
    s.curves?.length !== 2 || !s.curves.every(c =>
      (typeof c.source === 'number' ? valid(c.source, 0, s.rules.length - 1) : sources.includes(c.source)) &&
      typeof c.smooth === 'boolean' && Array.isArray(c.xs) && Array.isArray(c.points) &&
      valid(c.points.length, 2, 32) && c.xs.length === c.points.length &&
      c.xs.every((x, i) => valid(x, (c.xs[i - 1] ?? -1) + 1)) &&
      c.points.every((v, i) => valid(v, c.points[i - 1] ?? 0))) ||
    !functions.includes(s.combine) || !valid(s.board, 20, 95) || !valid(s.psu, 20, 95) || !valid(s.cpu, 20, 95) || !valid(s.gpu, 20, 95) ||
    !Number.isSafeInteger(s.time) || !Array.isArray(s.history) || s.history.length !== 30 ||
    !s.history.every(v => valid(v.board, 20, 95) && valid(v.psu, 20, 95) && valid(v.cpu, 20, 95) && valid(v.gpu, 20, 95) && Number.isSafeInteger(v.time))) {
    throw new Error('INVALID_FAN_EXAMPLE');
  }
  return s;
}

export function removeRule(state: Workspace, index: number) {
  if (state.rules.length <= 1 || !state.rules[index] ||
    state.curves.some(curve => curve.source === index) ||
    state.rules.some(rule => rule.group === 'mix' && rule.inputs.includes(index))) return false;
  const shift = (id: Source) => typeof id === 'number' && id > index ? id - 1 : id;
  state.rules.splice(index, 1);
  for (const curve of state.curves) curve.source = shift(curve.source);
  for (const rule of state.rules) {
    if (rule.group !== 'mix' && rule.inputs.includes(index)) rule.inputs = ['cpu', 'gpu'];
    rule.inputs = rule.inputs.map(shift);
  }
  return true;
}
