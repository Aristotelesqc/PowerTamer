import type { ScenarioId as CatalogueScenarioId } from '../scenario-catalogue';

/** Connection-scoped adapter key for the selected machine scenario. */
export const scenarioKey = 'scenario.selected';

export const scenarioIds = __PT_EXPLORATORY_SCENARIOS__.ids;
export const scenarioPages = __PT_EXPLORATORY_SCENARIOS__.pages;
export type ScenarioId = CatalogueScenarioId<'exploratory'>;
export const defaultScenario = __PT_EXPLORATORY_SCENARIOS__.defaultId;

export type Reading<T> =
  | { state: 'fresh' | 'stale'; value: T }
  | { state: 'loading' | 'error' | 'unavailable' };

interface CoreGroup {
  kind: 'performance' | 'efficiency' | 'uniform';
  /** Load in percent for each logical processor, grouped by physical core. */
  cores: readonly (readonly number[])[];
}

interface GraphicsDevice {
  id: 'integrated' | 'discrete';
  load: Reading<number>;
  power: Reading<number>;
  limitAllowed: boolean;
  baselineQualified?: boolean;
}

interface Monitor {
  id: 'primary' | 'secondary';
  resolution: readonly [width: number, height: number];
  state: 'connected' | 'missing';
  sampleReply?: 'readable' | 'unknown';
}

export interface Scenario {
  processor: {
    groups: readonly CoreGroup[];
    state: Reading<number>;
    owner: 'system' | 'process-tool';
  };
  graphics: readonly GraphicsDevice[];
  cooling: {
    temperature: Reading<number>;
    fanSpeed: Reading<number>;
    validatedCurve?: boolean;
    control: 'available' | 'unsupported' | 'permission-required' | 'other-tool';
  };
  monitors: readonly Monitor[];
  profile: 'balanced' | 'quiet' | 'responsive';
  disabled: readonly ('processor' | 'graphics' | 'cooling')[];
  memory: { usedGiB: number; capacityGiB: number };
}

const fresh = (value: number): Reading<number> => ({ state: 'fresh', value });
const unavailable = { state: 'unavailable' } as const;

const primary: Monitor = { id: 'primary', resolution: [1920, 1080], state: 'connected' };
const secondary: Monitor = { id: 'secondary', resolution: [2560, 1440], state: 'connected', sampleReply: 'readable' };

const iGpu: GraphicsDevice = { id: 'integrated', load: fresh(12), power: unavailable, limitAllowed: false };
const dGpu: GraphicsDevice = { id: 'discrete', load: fresh(47), power: fresh(82), limitAllowed: true, baselineQualified: true };

const hybrid: Scenario = {
  processor: {
    groups: [
      { kind: 'performance', cores: [[66, 43], [41, 22], [59, 28], [30, 15]] },
      { kind: 'efficiency', cores: [[9], [13], [22], [7]] },
    ],
    state: fresh(30),
    owner: 'system',
  },
  graphics: [iGpu],
  cooling: { temperature: fresh(49), fanSpeed: fresh(830), control: 'available' },
  monitors: [primary, secondary],
  profile: 'balanced',
  disabled: [],
  memory: { usedGiB: 7.4, capacityGiB: 16 },
};

const simple: Scenario = {
  processor: {
    groups: [{ kind: 'uniform', cores: [[15, 8], [19, 6], [21, 11], [12, 4]] }],
    state: fresh(12),
    owner: 'system',
  },
  graphics: [iGpu],
  cooling: { temperature: fresh(39), fanSpeed: unavailable, control: 'unsupported' },
  monitors: [primary],
  profile: 'quiet',
  disabled: [],
  memory: { usedGiB: 3.2, capacityGiB: 8 },
};

export const scenarios = {
  hybrid,
  simple,
  'multi-gpu': {
    ...hybrid, graphics: [iGpu, dGpu], profile: 'responsive',
    cooling: { temperature: fresh(61), fanSpeed: fresh(1160), control: 'available' },
    memory: { usedGiB: 12.8, capacityGiB: 32 },
  },
  'sensor-gaps': {
    ...simple, cooling: { temperature: unavailable, fanSpeed: unavailable, control: 'permission-required' },
  },
  'external-control': {
    ...hybrid,
    processor: { ...hybrid.processor, owner: 'process-tool' },
    cooling: { ...hybrid.cooling, control: 'other-tool' },
  },
  'monitor-loss': {
    ...hybrid, monitors: [primary, { ...secondary, state: 'missing' }],
  },
  stale: {
    ...hybrid,
    processor: { ...hybrid.processor, state: { state: 'stale', value: 30 } },
    graphics: [{ ...iGpu, load: { state: 'stale', value: 12 } }],
    cooling: { ...hybrid.cooling, temperature: { state: 'stale', value: 49 } },
  },
  'modules-off': {
    ...simple, disabled: ['processor', 'graphics', 'cooling'],
  },
  'source-recovery': {
    ...hybrid,
    processor: { ...hybrid.processor, state: { state: 'loading' } },
    graphics: [{ ...iGpu, load: { state: 'error' } }],
    cooling: { ...hybrid.cooling, fanSpeed: { state: 'loading' } },
  },
} as const satisfies Record<ScenarioId, Scenario>;

export function isScenarioId(value: unknown): value is ScenarioId {
  return scenarioIds.some((id) => id === value);
}
