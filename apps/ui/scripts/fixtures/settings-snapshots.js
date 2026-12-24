export function setting(value, revision = 0, layer = 'tier_policy', reason = null) {
  return {
    value, source_revision: revision, source_profile_id: revision ? 'baseline' : 'defaults',
    policy_layer: layer, conflict_or_skip_reason: reason,
  };
}

const action = (action_id, unavailable_reason = null) => ({
  action_id, allowed: unavailable_reason === null, unavailable_reason,
});

const fact = (value, source, status = 'reported') => ({ value, status, source });
// An HDR monitor in use and an SDR one that lists a higher rate than the current one.
const hdrFacts = {
  name: fact('Example 27', 'edid'),
  manufacture_date: fact({ year: 2025, week: 14, model_year: false }, 'edid'),
  physical_size_mm: fact({ width: 597, height: 336 }, 'edid'),
  color_primaries: fact({ red: [0.68, 0.32], green: [0.265, 0.69], blue: [0.15, 0.06], white: [0.3125, 0.3291] }, 'edid'),
  connection: fact('displayport', 'wmi'),
  listed_modes: fact({
    preferred: { width: 2560, height: 1440, refresh_hz: 59.951 },
    modes: [{ width: 2560, height: 1440, refresh_hz: 143.97 }, { width: 2560, height: 1440, refresh_hz: 59.951 }],
  }, 'wmi'),
  bits_per_color: fact(10, 'dxgi'),
  color_space: fact('hdr10', 'dxgi'),
  luminance_nits: fact({ min: 0.05, max: 603, max_full_frame: 400 }, 'dxgi'),
  color_mode: fact('hdr', 'ccd'),
  hdr_supported: fact(true, 'ccd'),
};
const sdrFacts = {
  ...hdrFacts,
  name: fact('Example 24', 'edid'),
  manufacture_date: fact({ year: 2021, week: null, model_year: false }, 'edid'),
  physical_size_mm: fact({ width: 531, height: 299 }, 'edid'),
  connection: fact('hdmi', 'wmi'),
  listed_modes: fact({
    preferred: { width: 1920, height: 1080, refresh_hz: 60 },
    modes: [{ width: 1920, height: 1080, refresh_hz: 74.973 }, { width: 1920, height: 1080, refresh_hz: 60 }],
  }, 'wmi'),
  bits_per_color: fact(8, 'dxgi'),
  color_space: fact('srgb', 'dxgi'),
  // The monitor states no luminance, so Windows fills in a standard display.
  luminance_nits: fact({ min: 0.5, max: 270, max_full_frame: 270 }, 'dxgi', 'default'),
  color_mode: fact('sdr', 'ccd'),
  hdr_supported: fact(false, 'ccd'),
};
const monitor = (index, edid_model_id, monitor_name, desktop_mode, physical_size_mm, facts) => ({
  resource_id: `monitor:EXAMPLE#${index}`, display_name: `\\\\.\\DISPLAY${index}`, edid_model_id,
  physical_monitor_count: 1, monitor_name, adapter_name: 'Example Graphics Adapter', desktop_mode, physical_size_mm,
  facts,
});

// The updater contract of a `local` build (docs/core-pipe-mock.md#updater-contract).
const updateActions = [
  'updates.check_now', 'updates.install_and_restart', 'updates.set_mode', 'updates.set_channel',
  'updates.revert_previous', 'updates.list_builds', 'updates.install_build',
];
const localUpdates = {
  unavailable_reason: 'non_release_build',
  installed: { version: '0.1.0-local', label: 'v0.1.0-local', channel: 'local' },
  previous: null, phase: 'idle', target: null, progress: null, error_code: null, refusal_code: null,
  last_checked_at_utc: null, blocked_by: [], can_leave_dev: null, leave_dev_reason: null,
};

export function realSettingsSnapshots(connection_epoch = '1') {
  const windows = {
    presence: 'present', input_origin: 'unknown_origin', display_state: 'on', power_source: 'short_term',
    session_locked: false, console_connected: true, remote_connected: false, session_logged_on: true,
    suspended: false, energy_saver: null, active_scheme: null, away_inhibitors: null, cpu_metrics: null,
    external_owners: null, pdh_sampler_state: 'unavailable', sampling_suspended: true,
  };
  const snapshot = (section, values, observed_context, actions, unavailable_reason = null) => ({
    section, revision: 1, connection_epoch,
    capability: {
      scope: section === 'tiers' ? 'machine' : 'session',
      write_role: unavailable_reason ? 'read_only_yielding' : 'authorized_writer', unavailable_reason, owner_hint: null,
    },
    observed_context, actions,
    desired_settings: { profile_id: 'baseline', revision: 1, values },
    effective_tier_and_control: {
      effective_tier: 'unavailable', control_mode: 'unavailable', tiers_enabled: false, passive_yielded: false,
      cause_code: 'tier_engine_unimplemented', manual_override: null, remote_stream_leases: [],
    },
    verified_applied_settings: [],
  });
  const evidence = (value, source, freshness, confidence) => ({
    value, source, freshness, confidence, observed_at_utc_ms: 1,
  });
  return {
    status: snapshot('status', {}, windows, [action('core.quit', 'read_only_section')], 'read_only_section'),
    general: snapshot('general', {
      locale: setting('system', 0, 'hardware_baseline'),
      tray_icon_enabled: setting(true, 0, 'hardware_baseline', 'tray_visibility_unimplemented'),
      theme: setting('system', 0, 'hardware_baseline'),
      update_mode: setting('ask', 0, 'hardware_baseline', 'non_release_build'),
    }, { locale_scope: 'all_surfaces', updates: localUpdates }, [
      action('general.set_locale'), action('general.set_tray_enabled', 'tray_visibility_unimplemented'),
      action('general.set_theme'), ...updateActions.map((id) => action(id, 'non_release_build')),
    ]),
    keepAwake: snapshot('keepAwake', { enabled: setting(false, 0, 'hardware_baseline') }, {
      active: null, session_enabled: true, apply_pending: false, apply_error: null,
      reason_error: 'power_set_request_failed',
      competing_keep_awake: [
        {
          tool_id: 'powertoys_awake', detection_source: 'process_and_config', active: null,
          process: evidence(true, 'process', 'observed', 'process_presence_only'),
          setting: evidence({ mode: 'indefinite', keep_display_on: false },
            'powertoys_awake_settings_json', 'stale', 'persisted_setting_only'),
        },
        {
          tool_id: 'caffeine', detection_source: 'process', active: null,
          process: evidence(true, 'process', 'observed', 'process_presence_only'), setting: null,
        },
      ],
    }, [action('keepAwake.set_enabled')]),
    monitors: snapshot('monitors', {
      layout_scale: setting('physical', 0, 'hardware_baseline'),
      layout_anchor: setting('start', 0, 'hardware_baseline'),
    }, {
      discovery: 'observed', discovery_error: null,
      monitors: [
        monitor('1', 'EXA0027', 'Example 27', { x: 0, y: 0, width: 2560, height: 1440, refresh_hz: 144, rotation: 0 }, { width: 597, height: 336 }, hdrFacts),
        monitor('2', 'EXA0024', 'Example 24', { x: -1080, y: -240, width: 1080, height: 1920, refresh_hz: 60, rotation: 90 }, { width: 531, height: 299 }, sdrFacts),
      ],
      ambiguous_displays: [],
    }, [
      action('monitors.set_layout_scale'), action('monitors.set_layout_anchor'),
      ...['monitors.set_opt_in', 'monitors.restore_now', 'monitors.forget_record'].map((id) => action(id, 'module_unimplemented')),
    ]),
    lighting: snapshot('lighting', {
      enabled: setting(false, 0, 'hardware_baseline'),
      base_profile: setting('', 0, 'hardware_baseline'),
      display_off_profile: setting('', 0, 'hardware_baseline'),
    }, {
      server: 'reachable', protocol_version: 6, active_profile_supported: true,
      profiles: ['Day', 'Night'], last_load: null, active_profile: null, restore_owed: false, last_capture: null,
      console: true, displays: 'on',
    }, [action('lighting.refresh'), action('lighting.retry'), action('lighting.capture')]),
    tiers: snapshot('tiers', Object.fromEntries(Object.entries({
      enabled: false, drowsy_dwell_sec: 120, drowsy_enter_core_pct: 25, drowsy_exit_core_pct: 50,
      drowsy_enter_total_pct: 10, drowsy_exit_total_pct: 20, drowsy_enter_busy_cores: 0.5,
      drowsy_exit_busy_cores: 0.8, away_idle_override_sec: null, load_exit_confirm_samples: 2,
      manual_override_ttl_sec: 1800,
    }).map(([key, value]) => [key, setting(value)])), windows, [
      action('tiers.set_enabled'),
      ...['tiers.pause', 'tiers.resume', 'tiers.override_away', 'tiers.override_drowsy',
        'tiers.override_release', 'lease.release', 'lease.release_all'].map((id) => action(id, 'module_unimplemented')),
    ]),
  };
}
