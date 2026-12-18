// Named, deterministic scenarios for the browser fixture (settings-pages.html), the
// scenario laboratory of the harness (#202, ADR 0022 section 4). Each one puts the
// simulated core in a state the real pages must be able to show: the same snapshots,
// capabilities and action descriptors the contracts define, only with other values.
// Nothing here touches a real machine, and a scenario never changes the transport or
// write authority. Select one with `?scenario=<id>` or `settingsFixture.applyScenario(id)`.
//
import { browserScenarios } from '../../src/scenario-catalogue.ts';

const evidence = (value, source, freshness, confidence) => ({
  value, source, freshness, confidence, observed_at_utc_ms: 1,
});

const crowded = [
  {
    tool_id: 'powertoys_awake', detection_source: 'process_and_config', active: true,
    process: evidence(true, 'process', 'observed', 'process_presence_only'),
    setting: evidence({ mode: 'timed', keep_display_on: true }, 'powertoys_awake_settings_json', 'observed', 'persisted_setting_only'),
  },
  {
    tool_id: 'process_lasso_keep_awake', detection_source: 'config_file', active: false,
    process: null,
    setting: evidence({ mode: 'indefinite', keep_display_on: false }, 'process_lasso_config', 'stale', 'persisted_setting_only'),
  },
  {
    tool_id: 'caffeine', detection_source: 'process', active: null,
    process: evidence(true, 'process', 'pending', 'process_presence_only'), setting: null,
  },
  {
    tool_id: 'a_tool_this_window_does_not_know', detection_source: 'process', active: null,
    process: evidence(true, 'process', 'unavailable', 'process_presence_only'), setting: null,
  },
];

// An installed Dev release that the updater can act on, and the next build on its channel.
const devRelease = {
  unavailable_reason: null,
  installed: { version: '0.2.0-dev.41', label: 'v0.2.0-dev.41', channel: 'dev' },
  last_checked_at_utc: '2026-12-18T09:30:00Z',
};
const nextDev = { version: '0.2.0-dev.42', label: 'v0.2.0-dev.42', channel: 'dev' };

export const scenarioOperations = {
  baseline: async () => {},
  'keep-awake-crowded': (hooks) => hooks.setKeepAwake({ competing_keep_awake: structuredClone(crowded) }),
  'keep-awake-unknown': (hooks) => hooks.setKeepAwake({ competing_keep_awake: null }),
  'keep-awake-apply-failed': (hooks) => hooks.setKeepAwake({
    session_enabled: true, active: false, apply_error: 'power_set_request_failed',
  }),
  'tiers-unavailable': (hooks) => hooks.setTiersUnavailable('config_unreadable'),
  'tiers-yielding': (hooks) => hooks.yieldTiers('external_owner'),
  'tiers-extreme-limits': async (hooks) => {
    for (const [field, value] of Object.entries({
      drowsy_dwell_sec: 3600, drowsy_enter_core_pct: 50, drowsy_exit_core_pct: 95,
      drowsy_enter_total_pct: 40, drowsy_exit_total_pct: 80, drowsy_enter_busy_cores: 2, drowsy_exit_busy_cores: 4,
      manual_override_ttl_sec: 14400,
    })) await hooks.setTier(field, value);
  },
  'general-yielding': (hooks) => hooks.yieldGeneral('config_unreadable'),
  'status-degraded': (hooks) => hooks.setStatusState({
    effective_tier: 'away', control_mode: 'automatic', cause_code: 'apply_failed',
  }),
  'status-unrecognized-cause': (hooks) => hooks.setStatusState({
    effective_tier: 'active', control_mode: 'automatic', cause_code: 'future_cause',
  }),
  disconnected: (hooks) => hooks.reconnect(),
  'updates-unimplemented': (hooks) => hooks.setUpdates({
    unavailable_reason: 'module_unimplemented', installed: devRelease.installed,
  }),
  'updates-up-to-date': (hooks) => hooks.setUpdates({ ...devRelease, phase: 'up_to_date' }),
  'updates-available': (hooks) => hooks.setUpdates({ ...devRelease, phase: 'available', target: nextDev }),
  'updates-downloading': (hooks) => hooks.setUpdates({
    ...devRelease, phase: 'downloading', target: nextDev, progress: { received_bytes: 7_340_032, total_bytes: 17_301_504 },
  }),
  'updates-staged': (hooks) => hooks.setUpdates({ ...devRelease, phase: 'staged', target: nextDev, blocked_by: ['lease'] }),
  'updates-error': (hooks) => hooks.setUpdates({
    ...devRelease, phase: 'error', target: nextDev, error_code: 'update_signature_invalid',
  }),
};

export const SCENARIO_IDS = Object.keys(browserScenarios);
export const SCENARIO_INFO = Object.fromEntries(
  Object.entries(browserScenarios).map(([id, { description, pages }]) => [id, {
    description,
    // The layout contract opens pages by route id.
    pages,
  }]),
);
