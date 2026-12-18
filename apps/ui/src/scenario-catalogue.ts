import type { ExplorationRouteId } from './exploration';
import type { SettingsPage } from './section-client';

const integratedPages = ['status', 'tiers', 'keepAwake', 'monitors', 'lighting', 'general'] as const;
const exploratoryPages = [
  'status', 'processor', 'graphics', 'cooling', 'profiles', 'activity', 'control',
] as const satisfies readonly ExplorationRouteId[];

type ScenarioAdapter = 'browser' | 'exploratory';
type ScenarioEntry = { description: `preview-scenario-${string}-description` } & (
  | { adapter: 'browser'; pages: readonly SettingsPage[] }
  | { adapter: 'exploratory'; pages: readonly ExplorationRouteId[] }
);

/** Shared discovery metadata. Fixture operations and machine payloads stay in their adapters. */
export const scenarioCatalogue = {
  baseline: { adapter: 'browser', description: 'preview-scenario-baseline-description', pages: integratedPages },
  'keep-awake-crowded': {
    adapter: 'browser', description: 'preview-scenario-keep-awake-crowded-description', pages: ['keepAwake'],
  },
  'keep-awake-unknown': {
    adapter: 'browser', description: 'preview-scenario-keep-awake-unknown-description', pages: ['keepAwake'],
  },
  'keep-awake-apply-failed': {
    adapter: 'browser', description: 'preview-scenario-keep-awake-apply-failed-description', pages: ['keepAwake'],
  },
  'tiers-unavailable': {
    adapter: 'browser', description: 'preview-scenario-tiers-unavailable-description', pages: ['tiers'],
  },
  'tiers-yielding': { adapter: 'browser', description: 'preview-scenario-tiers-yielding-description', pages: ['tiers'] },
  'tiers-extreme-limits': {
    adapter: 'browser', description: 'preview-scenario-tiers-extreme-limits-description', pages: ['tiers'],
  },
  'general-yielding': {
    adapter: 'browser', description: 'preview-scenario-general-yielding-description', pages: ['general'],
  },
  'status-degraded': {
    adapter: 'browser', description: 'preview-scenario-status-degraded-description', pages: ['status'],
  },
  'status-unrecognized-cause': {
    adapter: 'browser', description: 'preview-scenario-status-unrecognized-cause-description', pages: ['status'],
  },
  disconnected: { adapter: 'browser', description: 'preview-scenario-disconnected-description', pages: integratedPages },
  'updates-unimplemented': { adapter: 'browser', description: 'preview-scenario-updates-unimplemented-description', pages: ['general'] },
  'updates-up-to-date': { adapter: 'browser', description: 'preview-scenario-updates-up-to-date-description', pages: ['general'] },
  'updates-available': { adapter: 'browser', description: 'preview-scenario-updates-available-description', pages: ['general'] },
  'updates-downloading': { adapter: 'browser', description: 'preview-scenario-updates-downloading-description', pages: ['general'] },
  'updates-staged': { adapter: 'browser', description: 'preview-scenario-updates-staged-description', pages: ['general'] },
  'updates-error': { adapter: 'browser', description: 'preview-scenario-updates-error-description', pages: ['general'] },
  hybrid: { adapter: 'exploratory', description: 'preview-scenario-hybrid-description', pages: exploratoryPages },
  simple: { adapter: 'exploratory', description: 'preview-scenario-simple-description', pages: exploratoryPages },
  'multi-gpu': { adapter: 'exploratory', description: 'preview-scenario-multi-gpu-description', pages: exploratoryPages },
  'sensor-gaps': {
    adapter: 'exploratory', description: 'preview-scenario-sensor-gaps-description', pages: exploratoryPages,
  },
  'external-control': {
    adapter: 'exploratory', description: 'preview-scenario-external-control-description', pages: exploratoryPages,
  },
  'monitor-loss': {
    adapter: 'exploratory', description: 'preview-scenario-monitor-loss-description', pages: exploratoryPages,
  },
  stale: { adapter: 'exploratory', description: 'preview-scenario-stale-description', pages: exploratoryPages },
  'modules-off': {
    adapter: 'exploratory', description: 'preview-scenario-modules-off-description', pages: exploratoryPages,
  },
  'source-recovery': {
    adapter: 'exploratory', description: 'preview-scenario-source-recovery-description', pages: exploratoryPages,
  },
} as const satisfies Record<string, ScenarioEntry>;

type Catalogue = typeof scenarioCatalogue;
type CatalogueId = keyof Catalogue;
export type ScenarioId<Adapter extends ScenarioAdapter = ScenarioAdapter> = {
  [Id in CatalogueId]: Catalogue[Id]['adapter'] extends Adapter ? Id : never;
}[CatalogueId];

const entries = Object.entries(scenarioCatalogue);
export const browserScenarios = Object.fromEntries(entries.filter(([, entry]) => entry.adapter === 'browser')) as
  Pick<Catalogue, ScenarioId<'browser'>>;

const machineEntries = entries.filter(([, entry]) => entry.adapter === 'exploratory');
export const exploratoryScenarios = {
  ids: machineEntries.map(([id]) => id as ScenarioId<'exploratory'>),
  defaultId: 'hybrid' satisfies ScenarioId<'exploratory'>,
  pages: [...new Set(machineEntries.flatMap(([, entry]) => entry.pages))],
} as const;
