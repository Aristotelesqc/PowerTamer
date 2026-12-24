import type { SectionSnapshot } from '../section-client';

/** A build as the updater contract describes it (docs/core-pipe-mock.md#updater-contract). */
export interface UpdateBuild {
  version: string;
  label: string;
  channel: string;
}

export interface UpdatesContext {
  unavailable_reason: string | null;
  installed: UpdateBuild | null;
  phase: string;
  target: UpdateBuild | null;
  progress: { received_bytes: number; total_bytes: number } | null;
  error_code: string | null;
  /** Why the last install was refused, while its build stays staged. */
  refusal_code: string | null;
  last_checked_at_utc: string | null;
  blocked_by: readonly string[];
}

export const updateModes = ['automatic', 'ask', 'manual'] as const;

const phases = ['idle', 'checking', 'up_to_date', 'available', 'downloading', 'verifying', 'staged', 'error'];
const unavailableReasons = ['non_release_build', 'module_unimplemented', 'not_installed', 'update_unconfigured'];
const errorCodes = [
  'update_network_error', 'update_signature_invalid', 'update_checksum_mismatch', 'update_archive_invalid',
  'update_rollback_blocked', 'update_rollback_triggered', 'update_other_session_active', 'update_in_progress',
  // ADR 0036 §4: local file failures name their cause.
  'update_disk_full', 'update_file_error',
  // ADR 0038 §3: a mock opened from the installed copy holds its files.
  'update_mock_running',
];
// Refusals of a staged build that name what the user has to end first.
const actionableRefusals = ['update_mock_running', 'update_other_session_active'];
// The safety checks that hold back an install the user confirmed; the others only hold Automatic.
const confirmedInstallGates = ['lease', 'ddc_job', 'other_session_active'];

export interface Message {
  key: string;
  args?: { label?: string; percent?: number; checked?: string };
}

const isObject = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null;

function build(value: unknown): UpdateBuild | null {
  return isObject(value) && typeof value.label === 'string' && typeof value.version === 'string' &&
    typeof value.channel === 'string' ? { version: value.version, label: value.label, channel: value.channel } : null;
}

/** The updater part of the General observed context, or nothing when the core does not report one. */
export function updatesContext(snapshot: SectionSnapshot): UpdatesContext | undefined {
  const value = snapshot.observed_context.updates;
  if (!isObject(value) || typeof value.phase !== 'string') return;
  const progress = value.progress;
  return {
    // Only an explicit null means the updater can act; anything else stays unavailable (fail closed).
    unavailable_reason: value.unavailable_reason === null ? null
      : typeof value.unavailable_reason === 'string' ? value.unavailable_reason : 'unknown',
    installed: build(value.installed),
    phase: value.phase,
    target: build(value.target),
    progress: isObject(progress) && Number.isFinite(progress.received_bytes) && Number.isFinite(progress.total_bytes)
      ? { received_bytes: progress.received_bytes as number, total_bytes: progress.total_bytes as number } : null,
    error_code: typeof value.error_code === 'string' ? value.error_code : null,
    refusal_code: typeof value.refusal_code === 'string' ? value.refusal_code : null,
    // A timestamp the date formatter cannot read is dropped, so the card falls back to no date.
    last_checked_at_utc: typeof value.last_checked_at_utc === 'string' && Number.isFinite(Date.parse(value.last_checked_at_utc))
      ? value.last_checked_at_utc : null,
    blocked_by: Array.isArray(value.blocked_by) ? value.blocked_by.filter((gate) => typeof gate === 'string') : [],
  };
}

function percent({ received_bytes, total_bytes }: NonNullable<UpdatesContext['progress']>): number | undefined {
  if (!(total_bytes > 0) || received_bytes < 0) return;
  return Math.min(100, Math.floor((received_bytes / total_bytes) * 100));
}

const errorKey = (code: string) => `general-updates-${code.replaceAll('_', '-')}`;

/**
 * What the status card says: a headline that names the state and an optional detail. The core decides
 * eligibility (ADR 0006); this only words the state it reports.
 */
export function updatesStatus(context: UpdatesContext, mode?: string): { title: Message; detail?: Message } {
  const reason = context.unavailable_reason;
  if (reason !== null) {
    if (unavailableReasons.includes(reason)) {
      return { title: { key: `general-updates-unavailable-${reason}` }, detail: { key: `general-updates-unavailable-${reason}-detail` } };
    }
    // A reason this window does not know yet: say only that updates are unavailable.
    return { title: { key: 'general-updates-unavailable' } };
  }
  const label = context.target?.label;
  const checked = context.last_checked_at_utc ?? undefined;
  const lastChecked = checked ? { key: 'general-updates-last-checked', args: { checked } } : undefined;
  if (!phases.includes(context.phase)) return { title: { key: 'general-updates-phase-unknown' } };
  const title = { key: `general-updates-phase-${context.phase}` };
  switch (context.phase) {
    case 'idle':
    case 'up_to_date':
      return { title, detail: lastChecked };
    case 'available':
      return { title, detail: label ? { key: 'general-updates-not-downloaded', args: { label } } : undefined };
    case 'downloading': {
      const share = context.progress ? percent(context.progress) : undefined;
      if (!label) return { title };
      return {
        title,
        detail: share === undefined ? { key: 'general-updates-build', args: { label } }
          : { key: 'general-updates-downloading-progress', args: { label, percent: share } },
      };
    }
    case 'verifying':
      return { title, detail: label ? { key: 'general-updates-verifying-detail', args: { label } } : undefined };
    case 'staged': {
      const refusal = context.refusal_code;
      if (refusal && actionableRefusals.includes(refusal)) return { title, detail: { key: errorKey(refusal) } };
      if (!label) return { title };
      if (refusal && !context.blocked_by.some((gate) => confirmedInstallGates.includes(gate))) {
        return { title, detail: { key: 'general-updates-staged-refused', args: { label } } };
      }
      return {
        title,
        // Only Automatic installs by itself once the safety checks pass; the other modes wait for the user.
        detail: {
          key: !context.blocked_by.length ? 'general-updates-staged-detail'
            : mode === 'automatic' ? 'general-updates-staged-waiting' : 'general-updates-staged-blocked',
          args: { label },
        },
      };
    }
    case 'error': {
      const code = context.error_code;
      return { title, detail: { key: code && errorCodes.includes(code) ? errorKey(code) : 'general-updates-error-other' } };
    }
    default:
      return { title };
  }
}

/** Every message the status card can show, for the catalog test. */
export const updatesMessageKeys = [
  'general-updates-check', 'general-updates-install', 'general-updates-confirm',
  'general-updates-cancel', 'general-updates-changed', 'general-updates-not-staged',
  'general-updates', 'general-updates-mode', 'general-updates-unavailable',
  ...unavailableReasons.flatMap((reason) => [`general-updates-unavailable-${reason}`, `general-updates-unavailable-${reason}-detail`]),
  ...phases.map((phase) => `general-updates-phase-${phase}`), 'general-updates-phase-unknown',
  ...errorCodes.map(errorKey), 'general-updates-error-other',
  ...updateModes.flatMap((mode) => [`general-updates-mode-${mode}`, `general-updates-mode-${mode}-description`]),
] as const;

export const updatesMessageSignatures: Readonly<Record<string, readonly string[]>> = {
  'general-updates-confirm-detail': ['label'],
  'general-updates-confirm-download': ['label'],
  'general-updates-last-checked': ['checked'],
  'general-updates-not-downloaded': ['label'],
  'general-updates-build': ['label'],
  'general-updates-downloading-progress': ['label', 'percent'],
  'general-updates-verifying-detail': ['label'],
  'general-updates-staged-detail': ['label'],
  'general-updates-staged-waiting': ['label'],
  'general-updates-staged-blocked': ['label'],
  'general-updates-staged-refused': ['label'],
};
