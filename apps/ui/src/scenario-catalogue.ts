import type { SettingsPage } from './section-client';

const integratedPages = ['status', 'tiers', 'keepAwake', 'general'] as const;

/** Scenario discovery for the browser laboratory. The fixture owns the simulated core operations. */
export const browserScenarios = {
  baseline: { description: 'The simulated core as it starts.', pages: integratedPages },
  'keep-awake-crowded': {
    description: 'Four competing keep-awake tools, one unknown, mixed freshness and activity.', pages: ['keepAwake'],
  },
  'keep-awake-unknown': { description: 'Competing tools could not be determined.', pages: ['keepAwake'] },
  'keep-awake-apply-failed': {
    description: 'The setting is saved but the system refused to apply it.', pages: ['keepAwake'],
  },
  'tiers-unavailable': { description: 'The tier settings cannot be read.', pages: ['tiers'] },
  'tiers-yielding': { description: 'Another owner controls the tiers: read only.', pages: ['tiers'] },
  'tiers-extreme-limits': {
    description: 'Custom limits at the edges of their ranges, with the longest values.', pages: ['tiers'],
  },
  'general-yielding': {
    description: 'The general settings are read only because the configuration cannot be read.', pages: ['general'],
  },
  'status-degraded': { description: 'A tier policy failed to apply; the cause is shown.', pages: ['status'] },
  'status-unrecognized-cause': { description: 'The core reports a reason this window cannot explain.', pages: ['status'] },
  disconnected: { description: 'The connection to the core was lost and re-established with a new epoch.', pages: integratedPages },
} as const satisfies Record<string, { description: string; pages: readonly SettingsPage[] }>;

const defaultExploratoryScenario = 'hybrid';
const exploratoryPages: readonly string[] = ['processor', 'graphics', 'cooling', 'monitors', 'profiles', 'control'];

/** Scenario discovery for verified exploration. Labels come from the exploration catalogs by ID. */
export const exploratoryScenarios = {
  ids: [defaultExploratoryScenario, 'simple', 'multi-gpu', 'sensor-gaps', 'external-control', 'monitor-loss',
    'stale', 'modules-off', 'source-recovery'],
  defaultId: defaultExploratoryScenario,
  pages: exploratoryPages,
} as const;
