// Named, deterministic scenarios for the browser fixture (settings-pages.html), the
// scenario laboratory of the harness (#202, ADR 0022 section 4). Each one puts the
// simulated core in a state the real pages must be able to show: the same snapshots,
// capabilities and action descriptors the contracts define, only with other values.
// Nothing here touches a real machine, and a scenario never changes the transport or
// write authority. Select one with `?scenario=<id>` or `settingsFixture.applyScenario(id)`.
//
// Scenarios are fixture data for development: they are not shipped (the fixture is not a
// build input). Native equivalents belong to the exploratory mock profile (ADR 0022).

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

export const SCENARIOS = {
  baseline: {
    description: 'The simulated core as it starts.',
    // Destinations (by position: status, tiers, keep-awake, general) that show this state.
    pages: [0, 1, 2, 3],
    apply: async () => {},
  },
  'keep-awake-crowded': {
    description: 'Four competing keep-awake tools, one unknown, mixed freshness and activity.',
    // Destinations (by position: status, tiers, keep-awake, general) that show this state.
    pages: [2],
    apply: async ({ hooks }) => hooks.setKeepAwake({ competing_keep_awake: structuredClone(crowded) }),
  },
  'keep-awake-unknown': {
    description: 'Competing tools could not be determined.',
    // Destinations (by position: status, tiers, keep-awake, general) that show this state.
    pages: [2],
    apply: async ({ hooks }) => hooks.setKeepAwake({ competing_keep_awake: null }),
  },
  'keep-awake-apply-failed': {
    description: 'The setting is saved but the system refused to apply it.',
    // Destinations (by position: status, tiers, keep-awake, general) that show this state.
    pages: [2],
    apply: async ({ hooks }) => hooks.setKeepAwake({ session_enabled: true, active: false, apply_error: 'power_set_request_failed' }),
  },
  'tiers-unavailable': {
    description: 'The tier settings cannot be read.',
    // Destinations (by position: status, tiers, keep-awake, general) that show this state.
    pages: [1],
    apply: async ({ hooks }) => hooks.setTiersUnavailable('config_unreadable'),
  },
  'tiers-yielding': {
    description: 'Another owner controls the tiers: read only.',
    // Destinations (by position: status, tiers, keep-awake, general) that show this state.
    pages: [1],
    apply: async ({ hooks }) => hooks.yieldTiers('external_owner'),
  },
  'tiers-extreme-limits': {
    description: 'Custom limits at the edges of their ranges, with the longest values.',
    // Destinations (by position: status, tiers, keep-awake, general) that show this state.
    pages: [1],
    apply: async ({ hooks }) => {
      for (const [field, value] of Object.entries({
        drowsy_dwell_sec: 3600, drowsy_enter_core_pct: 50, drowsy_exit_core_pct: 95,
        drowsy_enter_total_pct: 40, drowsy_exit_total_pct: 80, drowsy_enter_busy_cores: 2, drowsy_exit_busy_cores: 4,
        manual_override_ttl_sec: 14400,
      })) await hooks.setTier(field, value);
    },
  },
  'general-yielding': {
    description: 'The general settings are read only because the configuration cannot be read.',
    // Destinations (by position: status, tiers, keep-awake, general) that show this state.
    pages: [3],
    apply: async ({ hooks }) => hooks.yieldGeneral('config_unreadable'),
  },
  'status-degraded': {
    description: 'A tier policy failed to apply; the cause is shown.',
    // Destinations (by position: status, tiers, keep-awake, general) that show this state.
    pages: [0],
    apply: async ({ hooks }) => hooks.setStatusState({ effective_tier: 'away', control_mode: 'automatic', cause_code: 'apply_failed' }),
  },
  'status-unrecognized-cause': {
    description: 'The core reports a reason this window cannot explain.',
    // Destinations (by position: status, tiers, keep-awake, general) that show this state.
    pages: [0],
    apply: async ({ hooks }) => hooks.setStatusState({ effective_tier: 'active', control_mode: 'automatic', cause_code: 'future_cause' }),
  },
  disconnected: {
    description: 'The connection to the core was lost and re-established with a new epoch.',
    // Destinations (by position: status, tiers, keep-awake, general) that show this state.
    pages: [0, 1, 2, 3],
    apply: async ({ hooks }) => hooks.reconnect(),
  },
};

export const SCENARIO_IDS = Object.keys(SCENARIOS);
export const SCENARIO_INFO = Object.fromEntries(
  Object.entries(SCENARIOS).map(([id, { description, pages }]) => [id, { description, pages }]),
);
