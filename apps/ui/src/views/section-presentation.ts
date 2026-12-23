import type { ResolvedSetting, SectionSnapshot } from '../section-client';

export function reasonKey(reason: string | null | undefined, fallback = 'ui-reason-read-only'): string {
  switch (reason) {
    case 'external_owner':
    case 'yielded_external_owner':
      return 'ui-reason-external-owner';
    case 'other_session_active':
    case 'yielded_other_session':
      return 'ui-reason-other-session';
    case 'stream_lease_active':
    case 'yielded_stream_lease':
      return 'ui-reason-stream';
    case 'unsupported_hardware':
    case 'unsupported_capability':
      return 'ui-reason-unsupported';
    case 'update_in_progress':
      return 'general-updates-update-in-progress';
    case 'update_other_session_active':
      return 'general-updates-update-other-session-active';
    case 'update_unconfigured':
      return 'general-updates-unavailable-update_unconfigured-detail';
    case 'update_not_staged':
      return 'general-updates-not-staged';
    case 'module_unimplemented':
      return 'ui-reason-unimplemented';
    case 'subsystem_degraded':
    case 'degraded':
      return 'ui-reason-degraded';
    case 'unavailable':
      return 'ui-section-missing';
    case 'config_unreadable':
      return 'ui-reason-config-unreadable';
    case 'config_unavailable':
      return 'ui-reason-config-unavailable';
    case 'config_locked':
      return 'ui-reason-config-locked';
    case 'config_write_interrupted':
      return 'ui-reason-config-write-interrupted';
    case 'config_io_failed':
      return 'ui-reason-config-io-failed';
    case 'tray_visibility_unimplemented':
      return 'ui-reason-tray-visibility-unimplemented';
    case 'read_only_section':
      return 'ui-reason-read-only-section';
    case 'read_only_yielding':
      return 'ui-reason-read-only';
    case 'pipe_unavailable':
      return 'ui-reason-pipe-unavailable';
    case 'keep_awake_apply_timeout':
      return 'keep-awake-apply-pending';
    case 'keep_awake_apply_unavailable':
    case 'keep_awake_apply_cancelled':
    case 'power_create_request_failed':
    case 'power_set_request_failed':
    case 'power_clear_request_failed':
      return 'keep-awake-apply-error';
    case 'evidence_unknown':
      return 'ui-reason-unknown';
    case 'guardrail_blocked':
      return 'ui-reason-guardrail';
    case 'apply_failed_breaker':
      return 'ui-reason-apply-failed';
    case 'elevation_required':
      return 'ui-reason-elevation';
    default:
      return fallback;
  }
}

export function sectionNoticeKey(snapshot: SectionSnapshot): string | undefined {
  const { write_role, unavailable_reason, owner_hint } = snapshot.capability;
  if ((snapshot.section === 'status' || snapshot.section === 'monitors') && unavailable_reason === 'read_only_section') return;
  // Monitors saves only the page's display preferences, so its notice can say what still works.
  if (snapshot.section === 'monitors' && (unavailable_reason ?? owner_hint) === 'config_unreadable') {
    return 'monitors-view-unreadable';
  }
  switch (unavailable_reason ?? owner_hint) {
    case 'external_owner':
    case 'yielded_external_owner':
      return 'ui-section-conflict';
    case 'subsystem_degraded':
    case 'degraded':
    case 'config_unreadable':
      return 'ui-section-degraded';
    case 'config_unavailable':
    case 'unavailable':
      return 'ui-section-missing';
    case 'evidence_unknown':
      return 'ui-section-unknown';
  }
  if (write_role === 'unsupported') return 'ui-section-unsupported';
  if (write_role === 'read_only_yielding') return 'ui-section-read-only';
}

/** The message under a section notice, or nothing when the notice says it all. */
export function sectionNoticeMessageKey(snapshot: SectionSnapshot): string | undefined {
  const key = sectionNoticeKey(snapshot);
  if (key === 'monitors-view-unreadable') return 'monitors-view-unreadable-message';
  const reason = reasonKey(snapshot.capability.unavailable_reason ?? snapshot.capability.owner_hint);
  return key && reason !== 'ui-reason-read-only' ? reason : undefined;
}

export function codedKey(value: unknown, keys: Readonly<Record<string, string>>): string {
  return typeof value === 'string' && Object.hasOwn(keys, value) ? keys[value]! : 'ui-unknown';
}

export const tierKeys = {
  active: 'status-tier-active', away: 'status-tier-away', drowsy: 'status-tier-drowsy',
  unavailable: 'status-tier-unavailable',
};

export const controlKeys = {
  automatic: 'status-mode-automatic', disabled: 'status-mode-disabled', paused: 'status-mode-paused',
  manual_override: 'status-mode-manual', remote_stream_lease: 'status-mode-stream',
  shutdown: 'status-mode-shutdown', unavailable: 'status-mode-unavailable',
};

const statusCauseKeys: Readonly<Record<string, string>> = {
  apply_failed: 'status-cause-apply-failed',
  away_idle_timeout_never: 'status-cause-idle-never',
  console_connected: 'status-cause-console-connected',
  console_disconnected: 'status-cause-console-disconnected',
  core_shutdown: 'status-cause-shutdown',
  display_state_changed: 'status-cause-display-changed',
  evidence_unknown: 'status-cause-context-unavailable',
  external_owner: 'status-cause-external-owner',
  idle_timeout: 'status-cause-idle',
  local_input: 'status-cause-local',
  low_load_dwell: 'status-cause-low-load',
  manual_override_away: 'status-cause-manual',
  manual_override_drowsy: 'status-cause-manual',
  manual_override_expired: 'status-cause-manual-expired',
  manual_override_released: 'status-cause-manual-released',
  module_unimplemented: 'status-cause-unavailable',
  observed_context_changed: 'status-cause-context-changed',
  other_session_active: 'status-cause-yielded',
  pdh_unavailable: 'status-cause-load-unavailable',
  policy_disabled: 'status-cause-disabled',
  policy_enabled: 'status-cause-enabled',
  policy_paused: 'status-cause-paused',
  power_context_changed: 'status-cause-power-changed',
  probable_local: 'status-cause-local',
  remote_session_connected: 'status-cause-remote',
  remote_session_disconnected: 'status-cause-remote-ended',
  remote_stream_lease_acquired: 'status-cause-stream',
  remote_stream_lease_expired: 'status-cause-stream-expired',
  remote_stream_lease_handoff_complete: 'status-cause-stream-handoff',
  remote_stream_lease_overridden: 'status-cause-stream-overridden',
  remote_stream_lease_released: 'status-cause-stream-released',
  remote_stream_process_exited: 'status-cause-stream-process-exited',
  session_locked: 'status-cause-locked',
  session_unlocked: 'status-cause-unlocked',
  stale_evidence: 'status-cause-stale',
  startup_initial_active: 'status-cause-startup-active',
  startup_initial_away: 'status-cause-startup-away',
  startup_other_session: 'status-cause-yielded',
  subsystem_degraded: 'status-cause-degraded',
  sustained_load: 'status-cause-load',
  system_resumed: 'status-cause-resumed',
  system_suspended: 'status-cause-suspended',
  tier_engine_unimplemented: 'status-cause-unavailable',
  tiers_disabled: 'status-cause-disabled',
  unsupported_hardware: 'status-cause-unsupported',
  user_present: 'status-cause-local',
};

export function statusCauseKey(value: unknown): string {
  if (value === undefined || value === null || value === '') return 'status-cause-absent';
  return typeof value === 'string' && Object.hasOwn(statusCauseKeys, value)
    ? statusCauseKeys[value]!
    : 'status-cause-unrecognized';
}

export const powerSourceKeys = {
  ac: 'status-power-ac', dc: 'status-power-dc', short_term: 'status-power-short-term',
};

export function keepAwakeActiveKey(value: unknown): string {
  return value === true ? 'keep-awake-tool-active' : value === false ? 'keep-awake-tool-inactive' : 'ui-unknown';
}

export const detectionSourceKeys = {
  process: 'keep-awake-detection-process', config_file: 'keep-awake-detection-config',
  process_and_config: 'keep-awake-detection-process-and-config',
};

export const freshnessKeys = {
  pending: 'keep-awake-freshness-pending', unavailable: 'keep-awake-freshness-unavailable',
  observed: 'keep-awake-freshness-observed', stale: 'keep-awake-freshness-stale',
};

export function readOnlyReason(snapshot: SectionSnapshot, setting: ResolvedSetting, actionId?: string) {
  const capability = snapshot.capability;
  const action = actionId && snapshot.actions.find((entry) => entry.action_id === actionId);
  if (capability.write_role === 'authorized_writer' && (!actionId || (action && action.allowed))) return;
  return reasonKey(
    setting.conflict_or_skip_reason || (action && action.unavailable_reason) ||
    capability.unavailable_reason || capability.owner_hint,
  );
}

export const languages = ['system', 'en', 'fr'] as const;

export function languageKey(value: string): string | undefined {
  return languages.find((language) => language === value) && `general-language-${value}`;
}

export const themes = ['system', 'light', 'dark'] as const;
export type Theme = typeof themes[number];

export function themeOf(value: unknown): Theme {
  return themes.find((theme) => theme === value) ?? 'system';
}
