import type { Patch } from '../section-client';

// ADR 0004, section 4.
export const DROWSY_FIELDS = [
  'drowsy_dwell_sec',
  'drowsy_enter_core_pct',
  'drowsy_exit_core_pct',
  'drowsy_enter_total_pct',
  'drowsy_exit_total_pct',
  'drowsy_enter_busy_cores',
  'drowsy_exit_busy_cores',
  'load_exit_confirm_samples',
] as const;

export type DrowsyField = typeof DROWSY_FIELDS[number];
export type DrowsyValues = Partial<Record<DrowsyField, unknown>>;
export type DrowsyPreset = 'cautious' | 'balanced' | 'saver';

export const DROWSY_PRESETS = {
  cautious: {
    drowsy_dwell_sec: 300,
    drowsy_enter_core_pct: 15,
    drowsy_exit_core_pct: 40,
    drowsy_enter_total_pct: 5,
    drowsy_exit_total_pct: 15,
    drowsy_enter_busy_cores: 0.3,
    drowsy_exit_busy_cores: 0.65,
    load_exit_confirm_samples: 1,
  },
  balanced: {
    drowsy_dwell_sec: 120,
    drowsy_enter_core_pct: 25,
    drowsy_exit_core_pct: 50,
    drowsy_enter_total_pct: 10,
    drowsy_exit_total_pct: 20,
    drowsy_enter_busy_cores: 0.5,
    drowsy_exit_busy_cores: 0.8,
    load_exit_confirm_samples: 2,
  },
  saver: {
    drowsy_dwell_sec: 60,
    drowsy_enter_core_pct: 35,
    drowsy_exit_core_pct: 65,
    drowsy_enter_total_pct: 15,
    drowsy_exit_total_pct: 30,
    drowsy_enter_busy_cores: 0.75,
    drowsy_exit_busy_cores: 1.1,
    load_exit_confirm_samples: 3,
  },
} as const satisfies Record<DrowsyPreset, Record<DrowsyField, number>>;

export const AWAY_IDLE_OPTIONS_SEC = [60, 120, 180, 300, 600, 900, 1200, 1800, 2700, 3600, 7200] as const;
export const DROWSY_DWELL_OPTIONS_SEC = [30, 60, 120, 300, 600, 900, 1800, 3600] as const;
export const CONFIRM_SAMPLES_OPTIONS = [1, 2, 3, 4, 5] as const;
export const BUSY_CORE_FLOOR_PCT = 10;

type ThresholdField = Exclude<DrowsyField, 'drowsy_dwell_sec' | 'load_exit_confirm_samples'>;

export interface Threshold {
  field: ThresholdField;
  label: string;
  min: number;
  max: number;
}

interface Pair {
  id: 'core' | 'total' | 'busy_cores';
  metric: string;
  enter: Threshold;
  exit: Threshold;
  gap: number;
  gapMessage: string;
  step: number;
  decimal: boolean;
}

export const DROWSY_PAIRS = [
  {
    id: 'core',
    metric: 'tiers-metric-busiest-core',
    enter: { field: 'drowsy_enter_core_pct', label: 'tiers-enter-core', min: 5, max: 50 },
    exit: { field: 'drowsy_exit_core_pct', label: 'tiers-exit-core', min: 20, max: 95 },
    gap: 10, gapMessage: 'tiers-pair-gap-points', step: 1, decimal: false,
  },
  {
    id: 'total',
    metric: 'tiers-metric-all-cores',
    enter: { field: 'drowsy_enter_total_pct', label: 'tiers-enter-total', min: 2, max: 40 },
    exit: { field: 'drowsy_exit_total_pct', label: 'tiers-exit-total', min: 5, max: 80 },
    gap: 5, gapMessage: 'tiers-pair-gap-points', step: 1, decimal: false,
  },
  {
    id: 'busy_cores',
    metric: 'tiers-metric-busy-cores',
    enter: { field: 'drowsy_enter_busy_cores', label: 'tiers-enter-busy-cores', min: 0.1, max: 2.0 },
    exit: { field: 'drowsy_exit_busy_cores', label: 'tiers-exit-busy-cores', min: 0.3, max: 4.0 },
    gap: 0.25, gapMessage: 'tiers-pair-gap', step: 0.01, decimal: true,
  },
] as const satisfies readonly Pair[];

export type DrowsyPair = typeof DROWSY_PAIRS[number];
export type PairError = { kind: 'range' | 'gap'; field: ThresholdField };

export function matchDrowsyPreset(values: DrowsyValues): DrowsyPreset | undefined {
  const presets = Object.keys(DROWSY_PRESETS) as DrowsyPreset[];
  return presets.find((preset) => DROWSY_FIELDS.every((field) => {
    const actual = values[field];
    const expected = DROWSY_PRESETS[preset][field];
    return actual === expected ||
      ((field === 'drowsy_enter_busy_cores' || field === 'drowsy_exit_busy_cores') &&
        typeof actual === 'number' && Math.abs(actual - expected) <= 1e-9);
  }));
}

export function buildPresetPatches(preset: DrowsyPreset): Record<DrowsyField, Patch> {
  return Object.fromEntries(DROWSY_FIELDS.map((field) =>
    [field, { op: 'override', value: DROWSY_PRESETS[preset][field] }],
  )) as Record<DrowsyField, Patch>;
}

export function buildResetPatches(): Record<DrowsyField, Patch> {
  return Object.fromEntries(DROWSY_FIELDS.map((field) => [field, { op: 'inherit' }])) as Record<DrowsyField, Patch>;
}

function withinBounds(value: unknown, { min, max }: Threshold, decimal: boolean): value is number {
  return typeof value === 'number' && Number.isFinite(value) &&
    value >= min && value <= max && (decimal || Number.isInteger(value));
}

export function validateDrowsyBatch(values: DrowsyValues): {
  errors: Partial<Record<Pair['id'], PairError>>;
  firstInvalidField?: ThresholdField;
} {
  const errors: Partial<Record<Pair['id'], PairError>> = {};
  let firstInvalidField: ThresholdField | undefined;
  for (const pair of DROWSY_PAIRS) {
    const enter = values[pair.enter.field];
    const exit = values[pair.exit.field];
    let error: PairError | undefined;
    if (!withinBounds(enter, pair.enter, pair.decimal)) error = { kind: 'range', field: pair.enter.field };
    else if (!withinBounds(exit, pair.exit, pair.decimal)) error = { kind: 'range', field: pair.exit.field };
    else if (!(exit >= enter + pair.gap)) error = { kind: 'gap', field: pair.exit.field };
    if (error) {
      errors[pair.id] = error;
      firstInvalidField ??= error.field;
    }
  }
  return { errors, firstInvalidField };
}
