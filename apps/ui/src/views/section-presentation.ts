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
    case 'module_unimplemented':
      return 'ui-reason-unimplemented';
    case 'subsystem_degraded':
      return 'ui-reason-degraded';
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
