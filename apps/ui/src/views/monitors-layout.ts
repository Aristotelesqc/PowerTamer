/** Reads the monitors section's observed context (docs/core-pipe-mock.md) and lays the monitors out. */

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

export interface Monitor {
  resource_id: string;
  display_name: string;
  edid_model_id: string | null;
  monitor_name: string | null;
  adapter_name: string | null;
  desktop_mode: DisplayMode | null;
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

export function layOut(monitors: readonly Monitor[]): Layout {
  const placed = monitors.filter((item): item is Monitor & { desktop_mode: DisplayMode } => item.desktop_mode !== null);
  const unplaced = monitors.filter(({ desktop_mode }) => desktop_mode === null);
  if (placed.length === 0) return { ratio: 16 / 9, tiles: [], unplaced };
  const left = Math.min(...placed.map(({ desktop_mode: mode }) => mode.x));
  const top = Math.min(...placed.map(({ desktop_mode: mode }) => mode.y));
  const width = Math.max(...placed.map(({ desktop_mode: mode }) => mode.x + mode.width)) - left;
  const height = Math.max(...placed.map(({ desktop_mode: mode }) => mode.y + mode.height)) - top;
  // Keyboard order follows the drawing: left to right, then top to bottom.
  const ordered = [...placed].sort((a, b) => a.desktop_mode.x - b.desktop_mode.x || a.desktop_mode.y - b.desktop_mode.y);
  const tiles = ordered.map(({ desktop_mode: mode, ...rest }) => ({
    monitor: { ...rest, desktop_mode: mode },
    left: (mode.x - left) / width * 100,
    top: (mode.y - top) / height * 100,
    width: mode.width / width * 100,
    height: mode.height / height * 100,
    rotation: mode.rotation,
  }));
  return { ratio: width / height, tiles, unplaced };
}

/** The monitor's commercial name when Windows has one, otherwise its EDID model or output. */
export function monitorTitle(item: Monitor): string {
  return item.monitor_name ?? item.edid_model_id ?? item.display_name;
}

/** Titles by resource id. Identical monitors get a number in layout order, as Windows numbers outputs. */
export function monitorLabels(monitors: readonly Monitor[]): ReadonlyMap<string, string> {
  const { tiles, unplaced } = layOut(monitors);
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
