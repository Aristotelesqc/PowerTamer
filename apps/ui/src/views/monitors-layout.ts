/** Reads the monitors section's observed context (docs/core-pipe-mock.md) and lays the monitors out. */
import { readFacts, type MonitorFacts } from './monitor-facts.ts';

export interface DisplayMode {
  x: number;
  y: number;
  width: number;
  height: number;
  refresh_hz: number | null;
  /** Degrees the monitor is turned clockwise from its native orientation. */
  rotation: Rotation;
}

export type Rotation = 0 | 90 | 180 | 270;

/** The panel's size in millimetres, in its native orientation. */
export interface PhysicalSize {
  width: number;
  height: number;
}

export interface Monitor {
  resource_id: string;
  display_name: string;
  edid_model_id: string | null;
  monitor_name: string | null;
  adapter_name: string | null;
  desktop_mode: DisplayMode | null;
  physical_size_mm: PhysicalSize | null;
  /** `null` until the core has read them. */
  facts: MonitorFacts | null;
}

export interface AmbiguousDisplay {
  display_name: string;
  physical_monitor_count: number;
  reason: string;
}

export type Discovery =
  | { state: 'pending' }
  | { state: 'failed'; code: number | null }
  | { state: 'observed'; monitors: readonly Monitor[]; ambiguous: readonly AmbiguousDisplay[] };

/** Percentages of the layout box, so the diagram scales with its container. */
export interface Tile {
  monitor: Monitor;
  left: number;
  top: number;
  width: number;
  height: number;
  rotation: Rotation;
}

export interface Layout {
  /** Width divided by height of the virtual desktop's bounding box. */
  ratio: number;
  tiles: readonly Tile[];
  /** Monitors without a known desktop position, listed after the diagram. */
  unplaced: readonly Monitor[];
}

const record = (value: unknown): Record<string, unknown> | undefined =>
  value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : undefined;
const text = (value: unknown): string | null => typeof value === 'string' && value ? value : null;
const integer = (value: unknown): number | undefined => Number.isSafeInteger(value) ? value as number : undefined;

/** Absent or anything but a quarter turn reads as native. */
const rotation = (value: unknown): Rotation =>
  value === 90 || value === 180 || value === 270 ? value : 0;

function displayMode(value: unknown): DisplayMode | null {
  const mode = record(value);
  if (!mode) return null;
  const [x, y, width, height] = [mode.x, mode.y, mode.width, mode.height].map(integer);
  if (x === undefined || y === undefined || !width || !height || width < 0 || height < 0) return null;
  const refresh = integer(mode.refresh_hz);
  return { x, y, width, height, refresh_hz: refresh && refresh > 0 ? refresh : null, rotation: rotation(mode.rotation) };
}

function physicalSize(value: unknown): PhysicalSize | null {
  const size = record(value);
  const [width, height] = [size?.width, size?.height];
  return typeof width === 'number' && typeof height === 'number' && Number.isFinite(width) && Number.isFinite(height) &&
    width > 0 && height > 0 ? { width, height } : null;
}

function monitor(value: unknown): Monitor | undefined {
  const item = record(value);
  const resource_id = text(item?.resource_id);
  const display_name = text(item?.display_name);
  if (!item || !resource_id || !display_name) return;
  return {
    resource_id, display_name,
    edid_model_id: text(item.edid_model_id),
    monitor_name: text(item.monitor_name),
    adapter_name: text(item.adapter_name),
    desktop_mode: displayMode(item.desktop_mode),
    physical_size_mm: physicalSize(item.physical_size_mm),
    facts: readFacts(item.facts),
  };
}

function ambiguous(value: unknown): AmbiguousDisplay | undefined {
  const item = record(value);
  const display_name = text(item?.display_name);
  if (!item || !display_name) return;
  return { display_name, physical_monitor_count: integer(item.physical_monitor_count) ?? 0, reason: text(item.reason) ?? '' };
}

export function readDiscovery(context: Record<string, unknown>): Discovery {
  if (context.discovery === 'failed') return { state: 'failed', code: integer(context.discovery_error) ?? null };
  if (context.discovery !== 'observed' || !Array.isArray(context.monitors)) return { state: 'pending' };
  const list = <T>(items: unknown, read: (item: unknown) => T | undefined): T[] =>
    Array.isArray(items) ? items.map(read).filter((item): item is T => item !== undefined) : [];
  return { state: 'observed', monitors: list(context.monitors, monitor), ambiguous: list(context.ambiguous_displays, ambiguous) };
}

export type LayoutScale = 'physical' | 'windows';
/** Which edge of a neighbour stays fixed when Windows shows no exact alignment. */
export type LayoutAnchor = 'start' | 'center' | 'end';

export interface LayoutOptions {
  /** Windows pixels (default) or real size. */
  scale?: LayoutScale;
  anchor?: LayoutAnchor;
}

type Placeable = Monitor & { desktop_mode: DisplayMode };

/** A rectangle in layout units: pixels in Windows mode, millimetres at real size. */
interface Box {
  monitor: Placeable;
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Pixel tolerance of an exact alignment in Windows. */
const ALIGNED = 1;

const median = (values: readonly number[]): number | undefined => {
  if (values.length === 0) return;
  const sorted = [...values].sort((a, b) => a - b);
  const middle = sorted.length >> 1;
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1]! + sorted[middle]!) / 2;
};

const turned = (mode: DisplayMode) => mode.rotation === 90 || mode.rotation === 270;

const overlaps = (a: Box, b: Box): boolean => {
  const slack = 1e-6;
  return a.x < b.x + b.width - slack && b.x < a.x + a.width - slack &&
    a.y < b.y + b.height - slack && b.y < a.y + a.height - slack;
};

/** Which side of `from` the monitor `to` touches, when they share an edge with a positive overlap length. */
function side(from: DisplayMode, to: DisplayMode): 'right' | 'left' | 'below' | 'above' | undefined {
  const rows = Math.min(from.y + from.height, to.y + to.height) - Math.max(from.y, to.y);
  const columns = Math.min(from.x + from.width, to.x + to.width) - Math.max(from.x, to.x);
  if (rows > 0 && to.x === from.x + from.width) return 'right';
  if (rows > 0 && to.x + to.width === from.x) return 'left';
  if (columns > 0 && to.y === from.y + from.height) return 'below';
  if (columns > 0 && to.y + to.height === from.y) return 'above';
}

/** Each monitor's rectangle at real size, placed against the monitors it touches in Windows. */
function realSize(placed: readonly Placeable[], anchor: LayoutAnchor): Box[] {
  const known = placed.flatMap(({ desktop_mode: mode, physical_size_mm: mm }) =>
    mm ? [(turned(mode) ? mm.height : mm.width) / mode.width] : []);
  const fallback = median(known) ?? 1;
  const size = ({ desktop_mode: mode, physical_size_mm: mm }: Placeable) => {
    if (!mm) return { width: mode.width * fallback, height: mode.height * fallback };
    return turned(mode) ? { width: mm.height, height: mm.width } : { width: mm.width, height: mm.height };
  };
  const primary = placed.find(({ desktop_mode: mode }) => mode.x === 0 && mode.y === 0) ?? placed[0]!;
  const boxes = new Map<Placeable, Box>([[primary, { monitor: primary, x: 0, y: 0, ...size(primary) }]]);
  const queue = [primary];
  for (let head = 0; head < queue.length; head += 1) {
    const from = queue[head]!;
    const base = boxes.get(from)!;
    const a = from.desktop_mode;
    const perPixel = base.width / a.width;
    for (const next of placed) {
      if (boxes.has(next)) continue;
      const b = next.desktop_mode;
      const where = side(a, b);
      if (!where) continue;
      const box: Box = { monitor: next, x: 0, y: 0, ...size(next) };
      const sideBySide = where === 'right' || where === 'left';
      // Along the shared edge, in the axis across the placement direction.
      const [start, length, origin, otherStart, otherLength] = sideBySide
        ? [a.y, a.height, base.y, b.y, b.height] : [a.x, a.width, base.x, b.x, b.width];
      const [span, other] = sideBySide ? [base.height, box.height] : [base.width, box.width];
      const startGap = otherStart - start;
      const endGap = otherStart + otherLength - (start + length);
      const centreGap = startGap + (otherLength - length) / 2;
      let along: number;
      if (Math.abs(startGap) <= ALIGNED) along = origin;
      else if (Math.abs(endGap) <= ALIGNED) along = origin + span - other;
      else if (Math.abs(centreGap) <= ALIGNED) along = origin + (span - other) / 2;
      else if (anchor === 'end') along = origin + span + endGap * perPixel - other;
      else if (anchor === 'center') along = origin + (span - other) / 2 + centreGap * perPixel;
      else along = origin + startGap * perPixel;
      if (sideBySide) {
        box.y = along;
        box.x = where === 'right' ? base.x + base.width : base.x - box.width;
      } else {
        box.x = along;
        box.y = where === 'below' ? base.y + base.height : base.y - box.height;
      }
      // Panels of different sizes can collide further along; push outward until the way is clear.
      for (let blocker = [...boxes.values()].find((item) => overlaps(box, item)); blocker;
        blocker = [...boxes.values()].find((item) => overlaps(box, item))) {
        if (where === 'right') box.x = blocker.x + blocker.width;
        else if (where === 'left') box.x = blocker.x - box.width;
        else if (where === 'below') box.y = blocker.y + blocker.height;
        else box.y = blocker.y - box.height;
      }
      boxes.set(next, box);
      queue.push(next);
    }
  }
  const origin = primary.desktop_mode;
  return placed.map((item) => {
    const known = boxes.get(item);
    if (known) return known;
    // Not connected to the primary: keep the pixel offset from it, but never draw over another monitor.
    const box: Box = {
      monitor: item, x: (item.desktop_mode.x - origin.x) * fallback, y: (item.desktop_mode.y - origin.y) * fallback,
      ...size(item),
    };
    for (let blocker = [...boxes.values()].find((other) => overlaps(box, other)); blocker;
      blocker = [...boxes.values()].find((other) => overlaps(box, other))) {
      box.x = blocker.x + blocker.width;
    }
    boxes.set(item, box);
    return box;
  });
}

export function layOut(monitors: readonly Monitor[], { scale = 'windows', anchor = 'start' }: LayoutOptions = {}): Layout {
  const placed = monitors.filter((item): item is Placeable => item.desktop_mode !== null);
  const unplaced = monitors.filter(({ desktop_mode }) => desktop_mode === null);
  if (placed.length === 0) return { ratio: 16 / 9, tiles: [], unplaced };
  const boxes: Box[] = scale === 'physical' ? realSize(placed, anchor) : placed.map((item) => ({
    monitor: item, x: item.desktop_mode.x, y: item.desktop_mode.y,
    width: item.desktop_mode.width, height: item.desktop_mode.height,
  }));
  const left = Math.min(...boxes.map(({ x }) => x));
  const top = Math.min(...boxes.map(({ y }) => y));
  const width = Math.max(...boxes.map((box) => box.x + box.width)) - left;
  const height = Math.max(...boxes.map((box) => box.y + box.height)) - top;
  // Keyboard order follows the drawing: left to right, then top to bottom.
  const key = (value: number) => Math.round(value * 1000);
  const ordered = [...boxes].sort((a, b) => key(a.x) - key(b.x) || key(a.y) - key(b.y));
  const tiles = ordered.map((box) => ({
    monitor: box.monitor,
    left: (box.x - left) / width * 100,
    top: (box.y - top) / height * 100,
    width: box.width / width * 100,
    height: box.height / height * 100,
    rotation: box.monitor.desktop_mode.rotation,
  }));
  return { ratio: width / height, tiles, unplaced };
}

// Exact Windows alignments take precedence. Offer a reference point only when
// it changes the relative placement of the drawn panels.
export function canAdjustPlacement(monitors: readonly Monitor[]): boolean {
  const placed = monitors.filter((item): item is Placeable => item.desktop_mode !== null);
  if (placed.length < 2) return false;
  const start = realSize(placed, 'start');
  return realSize(placed, 'end').some(({ x, y }, index) =>
    Math.abs(x - start[index]!.x) > 1e-6 || Math.abs(y - start[index]!.y) > 1e-6);
}

/** The monitor's commercial name when Windows has one, otherwise its EDID model or output. */
export function monitorTitle(item: Monitor): string {
  return item.monitor_name ?? item.edid_model_id ?? item.display_name;
}

/** Titles by resource id. Identical monitors get a number in layout order, as Windows numbers outputs. */
export function monitorLabels(monitors: readonly Monitor[], options?: LayoutOptions): ReadonlyMap<string, string> {
  const { tiles, unplaced } = layOut(monitors, options);
  const ordered = [...tiles.map(({ monitor }) => monitor), ...unplaced];
  const counts = new Map<string, number>();
  for (const item of ordered) counts.set(monitorTitle(item), (counts.get(monitorTitle(item)) ?? 0) + 1);
  const seen = new Map<string, number>();
  return new Map(ordered.map((item) => {
    const title = monitorTitle(item);
    if (counts.get(title) === 1) return [item.resource_id, title];
    const index = (seen.get(title) ?? 0) + 1;
    seen.set(title, index);
    return [item.resource_id, `${title} (${index})`];
  }));
}
