import type { ModulePreference } from '../../exploration/module-preferences';
import type { Scenario, ScenarioId } from '../../exploration/scenarios';

export const profileIds = ['balanced', 'quiet', 'responsive'] as const;
export type ProfileId = typeof profileIds[number];
export const profileModules = ['processor', 'graphics', 'cooling'] as const;
type ProfileModule = typeof profileModules[number];
export type Preferences = Partial<Record<ProfileModule, ModulePreference>>;

interface Entry {
  module: ProfileModule;
  required: boolean;
  source: string;
  kind: 'policy' | 'prerequisite';
}

const processor = (source: string): Entry => ({ module: 'processor', source, required: true, kind: 'policy' });
const graphics: Entry = { module: 'graphics', source: 'graphics-envelope', required: false, kind: 'prerequisite' };
const fanCurve: Entry = { module: 'cooling', source: 'fan-curve', required: false, kind: 'prerequisite' };

const contents: Record<ProfileId, readonly Entry[]> = {
  balanced: [processor('balanced')],
  quiet: [processor('quiet'), fanCurve],
  responsive: [processor('responsive'), graphics],
};

type Reason = 'reading' | 'preference-off' | 'preference-unavailable' | 'scenario-off' |
  'owner' | 'not-fresh' | 'unsupported' | 'permission' | 'prerequisite-missing';

function issue(entry: Entry, scenario: Scenario, id: ScenarioId, preferences: Preferences): Reason | undefined {
  const preference = preferences[entry.module];
  if (preference === undefined) return 'reading';
  if (preference === 'off') return 'preference-off';
  if (preference === 'unavailable') return 'preference-unavailable';
  if (scenario.disabled.includes(entry.module)) return 'scenario-off';

  switch (entry.module) {
    case 'processor':
      if (scenario.processor.owner === 'process-tool') return 'owner';
      if (scenario.processor.state.state !== 'fresh') return 'not-fresh';
      return;
    case 'graphics':
      if (!scenario.graphics.some((device) => device.limitAllowed)) return 'unsupported';
      // Only the two-device fixture includes a separately qualified graphics baseline.
      return id === 'multi-gpu' ? undefined : 'prerequisite-missing';
    case 'cooling':
      if (scenario.cooling.control === 'unsupported') return 'unsupported';
      if (scenario.cooling.control === 'permission-required') return 'permission';
      if (scenario.cooling.control === 'other-tool') return 'owner';
      // This fixture includes a supported controller but no active, validated curve revision.
      return 'prerequisite-missing';
  }
}

export function previewProfile(profile: ProfileId, scenario: Scenario, id: ScenarioId, preferences: Preferences) {
  const entries = contents[profile].map((entry) => ({ ...entry, reason: issue(entry, scenario, id, preferences) }));
  const blocked = entries.some(({ required, reason }) => required && reason && reason !== 'reading');
  const pending = entries.some(({ reason }) => reason === 'reading');
  const skipped = entries.some(({ required, reason }) => !required && reason && reason !== 'reading');
  return { entries, status: blocked ? 'blocked' : pending ? 'reading' : skipped ? 'partial' : 'ready' } as const;
}
