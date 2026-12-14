// Illustrative readings only. These values never identify or address hardware.
export const fanIds = ['radiator', 'intake', 'exhaust', 'graphics'] as const;
export const modes = ['quiet', 'responsive', 'combined', 'manual'] as const;
export const sources = ['cpu', 'gpu', 'custom', 'rolling'] as const;
export const operations = ['maximum', 'minimum', 'average'] as const;
export const pointCounts = [3, 5, 9];
export const temperatures = (count: number) => Array.from({ length: count }, (_, i) => 35 + 40 * i / (count - 1));

const assignments: (typeof modes[number])[] = ['quiet', 'combined', 'quiet', 'responsive'];

export function defaults() {
  return {
    fans: fanIds.map((_, i) => ({
      enabled: true, mode: assignments[i]!, manual: 50, minimum: 15, maximum: 100,
      offset: 0, start: 25, stop: 10, rise: 10, fall: 5, calibrated: false, speed: 40,
    })),
    curves: [
      { source: sources[0] as Source, points: [25, 50, 80] },
      { source: sources[1] as Source, points: [30, 65, 100] },
    ],
    mix: operations[0] as Operation, combine: operations[0] as Operation,
    cpu: 49, gpu: 42, window: 5, samples: [38, 41, 43, 46, 49],
  };
}
type Source = typeof sources[number];
type Operation = typeof operations[number];
export type Workspace = ReturnType<typeof defaults>;
export type Fan = Workspace['fans'][number];

export function combine(a: number, b: number, op: Operation) {
  return op === 'maximum' ? Math.max(a, b) : op === 'minimum' ? Math.min(a, b) : Math.round((a + b) / 2);
}

export function sensors(s: Workspace) {
  const history = s.samples.slice(1 - s.window).concat(s.cpu);
  return { cpu: s.cpu, gpu: s.gpu, custom: combine(s.cpu, s.gpu, s.mix),
    rolling: Math.round(history.reduce((sum, v) => sum + v, 0) / history.length) };
}

export const position = (temperature: number) => Math.min(1, Math.max(0, (temperature - 35) / 40));

function interpolate(points: number[], fraction: number) {
  const x = fraction * (points.length - 1);
  const i = Math.min(Math.floor(x), points.length - 2);
  return Math.round(points[i]! + (points[i + 1]! - points[i]!) * (x - i));
}

export function resample(points: number[], count: number) {
  return temperatures(count).map(degrees => interpolate(points, position(degrees)));
}

export function evaluate(s: Workspace) {
  const readings = sensors(s);
  return s.curves.map(({ source, points }) => {
    const temperature = readings[source];
    const demand = interpolate(points, position(temperature));
    return { temperature, demand, position: position(temperature) };
  });
}

export function target(fan: Fan, s: Workspace) {
  const [a, b] = evaluate(s);
  const demand = { manual: fan.manual, quiet: a!.demand, responsive: b!.demand,
    combined: combine(a!.demand, b!.demand, s.combine) }[fan.mode] + fan.offset;
  if (demand <= fan.stop || (!fan.speed && demand < fan.start)) return 0;
  return Math.max(fan.minimum, Math.min(fan.maximum, demand));
}

export function advance(s: Workspace) {
  for (const f of s.fans) {
    if (!f.enabled) continue;
    f.speed += Math.max(-f.fall, Math.min(f.rise, target(f, s) - f.speed));
  }
  s.samples = [...s.samples.slice(-9), s.cpu];
}

export function restore(json: string): Workspace {
  const s: Workspace = JSON.parse(json);
  const valid = (v: number, min = 0, max = 100) => Number.isInteger(v) && v >= min && v <= max;
  if (s?.fans?.length !== fanIds.length || !s.fans.every(f =>
    typeof f.enabled === 'boolean' && typeof f.calibrated === 'boolean' && modes.includes(f.mode) &&
    valid(f.manual) && valid(f.speed) && valid(f.minimum) && valid(f.maximum, f.minimum) &&
    valid(f.start, 1) && valid(f.stop, 0, f.start - 1) && valid(f.offset, -50, 50) &&
    valid(f.rise, 1) && valid(f.fall, 1)) ||
    s.curves?.length !== 2 || !s.curves.every(c => sources.includes(c.source) && pointCounts.includes(c.points.length) &&
      c.points.every((v, i) => valid(v, c.points[i - 1] ?? 0))) ||
    !operations.includes(s.mix) || !operations.includes(s.combine) || !valid(s.cpu, 20, 95) ||
    !valid(s.gpu, 20, 95) || !valid(s.window, 2, 10) || !Array.isArray(s.samples) ||
    s.samples.length < 1 || s.samples.length > 10 || !s.samples.every(v => valid(v, 20, 95))) {
    throw new Error('INVALID_FAN_EXAMPLE');
  }
  return s;
}
