# ADR 0020: Real core contract extensions

- Status: accepted
- Date: 2026-12-08
- Partially supersedes: the closed v1 `effective_tier` and `control_mode` value sets in [ADR 0006](0006-contracts-protocol-mock.md#1-section-contracts) §1 (and the matching `TrayState` fields in [§3](0006-contracts-protocol-mock.md#3-tray-status--badge-contract-14-63))
- Extends: [ADR 0006](0006-contracts-protocol-mock.md) §1 (keep-awake runtime observations) and §2 (section write outcomes and error reporting)
- Builds on: [ADR 0003](0003-interface-language.md), [ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md), [ADR 0006](0006-contracts-protocol-mock.md)
- Issues: #15, #12, #50, #51, #46

## Context

The settings window needs to know whether the resident core can report a tier, whether a failed
write saved the user's changes, and whether Keep-awake is holding a live request in this session.

## Decision

### 1. Report unavailable tier state in v1

Before `v0.1.0` ships, while no external v1 clients are deployed, extend the closed sets within
`protocol_version = 1`:

- `effective_tier`: `"active" | "away" | "drowsy" | "unavailable"`
- `control_mode`: `"automatic" | "disabled" | "paused" | "manual_override" | "remote_stream_lease" | "shutdown" | "unavailable"`

When the tier engine is unimplemented or unavailable, report `"unavailable"` in both fields and
require a language-neutral `cause_code` such as `"tier_engine_unimplemented"`. Reserve `"active"`
and `"disabled"` for actual tier and control states. `tiers_enabled` reflects configured intent.
Typed v1 clients and fixtures must accept `"unavailable"`.

### 2. Report typed write outcomes

Failed `section.patch` responses report a typed `WriteOutcome` in `error.details.write_outcome`
alongside the error code, such as `ErrorCode::Degraded` (`"degraded"`):

- `"not_persisted"` means the core knows the patch made no durable change.
- `"persisted_apply_failed"` means the core saved the patch and runtime application failed.
- `"uncertain"` means the core cannot establish whether the patch was saved.

The bridge or client reports `"not_dispatched"` when a pre-send interruption prevents pipe dispatch.
Preserve the draft for `"not_persisted"` and `"not_dispatched"`. For `"persisted_apply_failed"`,
show the apply failure and resync the saved values. For `"uncertain"`, fetch a fresh snapshot before
resolving the draft. Keep unsaved edits through resync, leave a healthy connection open, and never
replay the write automatically.

### 3. Keep-awake preference and session requests

`keep-awake.json` stores one preference per Windows user account and supplies the default at
session startup. Each Windows session creates and manages only its own live request through
`PowerCreateRequest` and `PowerSetRequest(PowerRequestSystemRequired)`. Windows combines effective
system-required requests across active sessions with logical OR. A disabled setting in another
session or account cannot cancel an active request. [Windows request lifecycle](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powersetrequest), [Windows request counts](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-poclearpowerrequest).

In `keepAwake`, `desired_settings.values.enabled` holds the saved preference. `observed_context`
reports the session's `session_enabled` intent and whether its request is live in `active`
(`Option<bool>`, with `null` for unknown). It reports request failures in `apply_error`, failures
with the localized request reason in `reason_error`, and pending application in `apply_pending`.
Passive detections in `competing_keep_awake` use `active: null` when Windows cannot attribute a
live request to the detected third-party tool.

## Rejected

- Bump `protocol_version` to v2 before `v0.1.0`. The v1 clients and fixtures can ship together.
- Share or cancel another session's live `PowerRequestSystemRequired`. Each session owns its request.

## Consequences & Claims to verify

- ADR 0006 §§1–3 (including the `TrayState` fields repeating §1) are aligned with this decision. In the dependent
  implementation, align the UI `WriteOutcome` type and run real-core, mock-core, and UI parity
  tests for unavailable tiers, all write outcomes, draft resync on a healthy connection, and
  unknown Keep-awake observations.
- On Windows, verify that concurrent sessions of the same account share the startup preference,
  different accounts have independent preferences, and disabling Keep-awake in one session
  leaves another session's live request intact. Verify the idle-sleep effect while Windows
  honors the request.
