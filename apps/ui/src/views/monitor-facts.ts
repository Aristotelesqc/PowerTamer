/**
 * What Windows knows about a monitor (ADR 0031 §2, docs/core-pipe-mock.md). Each fact arrives with a
 * status. A Windows default says nothing about the monitor, so it reads as unknown here, like an absent
 * fact: the page shows only what describes the monitor.
 */

export type Connection =
  'vga' | 'dvi' | 'hdmi' | 'displayport' | 'internal' | 'miracast' | 'indirect_wired' | 'virtual' | 'other';

const connections: ReadonlySet<string> = new Set<Connection>([
  'vga', 'dvi', 'hdmi', 'displayport', 'internal', 'miracast', 'indirect_wired', 'virtual', 'other',
]);

export interface ListedMode {
  /** In the panel's native orientation. */
  width: number;
  height: number;
  refresh_hz: number | null;
}

/** `available` and `unsupported` need a source that tells HDR from other colour modes; `off` only says it is not on. */
export type Hdr = 'on' | 'available' | 'off' | 'unsupported';

export interface MonitorFacts {
  connection: Connection | null;
  hdr: Hdr | null;
  bits_per_color: number | null;
  peak_nits: number | null;
  manufactured: { year: number; week: number | null; model_year: boolean } | null;
  preferred_mode: ListedMode | null;
  listed_modes: readonly ListedMode[];
}

const record = (value: unknown): Record<string, unknown> | undefined =>
  value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : undefined;
const positive = (value: unknown): number | null =>
  typeof value === 'number' && Number.isFinite(value) && value > 0 ? value : null;

function listedMode(value: unknown): ListedMode | null {
  const mode = record(value);
  const [width, height] = [positive(mode?.width), positive(mode?.height)];
  return width && height ? { width, height, refresh_hz: positive(mode?.refresh_hz) } : null;
}

export function readFacts(value: unknown): MonitorFacts | null {
  const facts = record(value);
  if (!facts) return null;
  const known = (name: string): { value: unknown; reported: boolean } | undefined => {
    const fact = record(facts[name]);
    return fact && (fact.status === 'reported' || fact.status === 'estimated')
      ? { value: fact.value, reported: fact.status === 'reported' } : undefined;
  };

  const connection = known('connection')?.value;
  const mode = known('color_mode')?.value;
  const supported = known('hdr_supported');
  const hdr = (): Hdr | null => {
    if (mode === 'hdr') return 'on';
    if (supported?.reported && supported.value === false) return 'unsupported';
    if (mode !== 'sdr' && mode !== 'wide_color') return null;
    return supported?.reported && supported.value === true ? 'available' : 'off';
  };
  const date = record(known('manufacture_date')?.value);
  const year = positive(date?.year);
  const listed = record(known('listed_modes')?.value);
  return {
    connection: typeof connection === 'string' && connections.has(connection) ? connection as Connection : null,
    hdr: hdr(),
    bits_per_color: positive(known('bits_per_color')?.value),
    // In whole nits: a peak that rounds to 0 is not one.
    peak_nits: positive(Math.round(positive(record(known('luminance_nits')?.value)?.max) ?? 0)),
    manufactured: year ? { year, week: positive(date?.week), model_year: date?.model_year === true } : null,
    preferred_mode: listedMode(listed?.preferred),
    listed_modes: Array.isArray(listed?.modes)
      ? listed.modes.map(listedMode).filter((item): item is ListedMode => item !== null) : [],
  };
}

interface CurrentMode {
  width: number;
  height: number;
  refresh_hz: number | null;
  rotation: number;
}

/** The current size in the panel's native orientation, to compare it with the modes the monitor lists. */
const native = ({ width, height, rotation }: CurrentMode) =>
  rotation === 90 || rotation === 270 ? { width: height, height: width } : { width, height };

/**
 * The resolution the monitor recommends, as the desktop would turn it, when it is above the current one. Some
 * monitors recommend less than they can show, and that is no reason to leave a higher resolution.
 */
export function betterResolution(facts: MonitorFacts, mode: CurrentMode): { width: number; height: number } | undefined {
  const [current, best] = [native(mode), facts.preferred_mode];
  if (!best || best.width * best.height <= current.width * current.height) return;
  return native({ ...mode, width: best.width, height: best.height });
}

/** The highest rate the monitor lists at the current resolution, when it is clearly above the current one. */
export function higherRefresh(facts: MonitorFacts, mode: CurrentMode): number | undefined {
  if (!mode.refresh_hz) return;
  const { width, height } = native(mode);
  const rates = facts.listed_modes
    .filter((item) => item.width === width && item.height === height)
    .map((item) => Math.round(item.refresh_hz ?? 0));
  const best = Math.max(0, ...rates);
  // 59.94 Hz and 60 Hz are the same choice.
  return best > mode.refresh_hz + 1 ? best : undefined;
}
