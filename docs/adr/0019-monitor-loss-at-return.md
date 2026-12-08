# ADR 0019: Monitor loss at return

- Status: accepted
- Date: 2026-12-07
- Supersedes, in part: the monitor recovery evidence rules in
  [ADR 0005](0005-mutation-journal.md) §§3–4 and its recovery tables, the tray badge precedence
  and menu data in [ADR 0006](0006-contracts-protocol-mock.md) §3 (including its Consequences
  badge mapping), and gate 4 of `auto_stage_and_apply` in
  [ADR 0009](0009-releases-channels-updater.md#3-signed-native-auto-updater) §3 for resolved
  monitor obligations
- Amends: the hardware result and exact-identity follow-up timing in
  [ADR 0012](0012-connector-scoped-monitor-recovery.md) (Consequences and §2)
- Issues: #179 (owner decision), #109 (hardware evidence), #14 (tray), #178 (settings follow-up)

## Context

On the reference PC in #109, an opted-in DisplayPort monitor left the device list 1.2 seconds
after DDC Off. At return, exact restore could not find it. Windows still listed the connector
as unavailable, with no usable `HMONITOR`. Pressing the monitor's power button brought it back.
The subsequent On write succeeded without read-back confirmation, leaving `restore_unverified`.
The tray was silent during the loss and raised a warning after the monitor returned (#179).

## Decision

### 1. Record disappearance and recognize return

Record `missing_since_utc` when a fresh, successful enumeration first confirms that the exact
monitor is absent after the latest Off attempt that could have reached the device. Discovery for
absence must include inactive devices. Bind the observation to the exact `resource_id` and the
durable `record_id` for that Off, preserving it across restore attempts in the same lineage. An
unavailable connector, an unusable DDC handle, or a display-change notification can prompt discovery.
Each alone is insufficient to establish absence. Failed discovery and ambiguous identity leave
the last confirmed evidence intact and establish neither absence nor return.

During authorized reconciliation, reappearance of that exact instance on a live, active display
path with `targetAvailable` true after its recorded disappearance is sufficient recovery-resolution
evidence. Durably retire that record as `resolved_by_active_path` without issuing a DDC write.
This path can resolve recovery when a semantic DDC read is unavailable. Omit the numeric `observed`
field for `resolved_by_active_path`. When an actual semantic DDC read establishes On, use
`verified_on` with the measured `VCP_POWER_ON` value (`0xD6 = 1`). Preserve genuine non-On read
results in diagnostics as well.

- Use fresh worker discovery and match the exact monitor instance. A connector-only match cannot
  retire a record this way. A reachable connector candidate still requires the non-On pre-read,
  successful On write, and On read-back on the same handle under [ADR 0012 §2][connector-recovery].
- Immediately before the serialized journal commit, recheck the current worker generation,
  matching Off lineage and record, and existing journal and ownership guards. Require an authorized
  local console with the session unlocked, displays on, and no remote session, live stream lease,
  or shutdown in progress. Reject stale snapshots, any intervening identity or topology change,
  and any conflicting in-flight native write.
- A current semantic DDC read of the exact instance that reports non-On vetoes active-path
  retirement. Retain the durable record when discovery fails, evidence is unknown or ambiguous,
  or any commit guard fails. Reconcile again from fresh evidence when authorized.

### 2. Report exhausted loss

A loss incident starts with the first confirmed disappearance for an unresolved Off lineage. It
ends when that record is durably resolved by usable recovery evidence or explicitly forgotten
under ADR 0005. Retries and later return events for the same unresolved disappearance do not start
another incident. Track absence and loss-alert eligibility for `RestoreUnverified` independently
of `authorizes_automatic_restore()`. That phase remains non-authorizing. Keep `restore_unverified`
visible in status and diagnostic telemetry while removing its standalone warning-badge trigger.
Block a new Off for the instance while its prior record is unresolved. A later Off may never
silently replace unresolved evidence or inherit its disappearance marker.

At return from sleep or lock, start a bounded recovery window when reconciliation is authorized
and finish it before alerting. Run only authorized restores and follow-up observations, and log
actual follow-up DDC read results. Follow-up timings such as 2, 5, and 15 seconds are implementation
choices. At exhaustion, require fresh discovery confirming the exact instance is still missing for
that lineage before raising the loss alert.
If terminal discovery fails or identity is ambiguous, retain the record and report discovery as
unknown in status and diagnostics. End the bounded attempt without treating unknown as missing or
recovered, without issuing a new loss balloon, and without extending retries indefinitely. A later
relevant event may trigger fresh reconciliation. A confirmed-present monitor with a failed restore
gets a named restore-error status under the existing badge precedence.

For exhausted loss, show the error badge and a status line naming the monitor. Request one native
tray balloon (`NIF_INFO`) per incident per core session asking the user to press the monitor's
power button. Retries within that session must not replay the balloon. After a core restart, the
tray error badge and status line resume from the durable record, and at most one balloon may be
submitted again if the monitor remains missing after startup reconciliation. Confirmed return before
exhaustion suppresses the loss alert. A confirmed late return clears that monitor's loss status
and badge contribution, removes its queued balloon, and dismisses its displayed balloon. Recompute
the tray from any remaining incidents and other badge triggers. Order pending alerts and balloons
by exhaustion time, with exact instance identity as a stable tie-breaker. Show the first outstanding
alert in the status line. Use the English and French catalogs ([ADR 0003](0003-interface-language.md))
for the text. Windows Focus Assist or notification policy can suppress the balloon. The tray error
badge and status line are authoritative.

### 3. Apply the updater gate

Under [ADR 0009 §3][updater-gate], a durably retired `resolved_by_active_path` record no longer
counts as unresolved for `auto_stage_and_apply`. The other update gates still apply. Retained
lost or `restore_unverified` records continue to block automatic apply, including when the tray
alert has cleared or discovery is unknown. Explicit restart uses ADR 0009's existing clean
restoration or compatible journal handoff requirements and refusal conditions. Preserve all
unresolved evidence through a compatible handoff.

### 4. Remove the manual tray command

Both ordinary tray menus drop “Turn monitors back on”. The user can use the monitor's power
button when automatic restore fails. Eligible startup and Quit recovery and offline
`--restore-owned` retain their existing guards. Any future advanced diagnostic action requires
separate authorization and must state that a usable DDC handle is required for a DDC wake.

## Rejected

- Keep the menu item. A lost monitor may need its power button. Active return closes the record.
- Alert on every retry. A monitor can return during bounded recovery.
- Require a DDC read to close. Read-back can be unavailable after the exact monitor is active.

## Consequences

Under the [documentation alignment rule](../../AGENTS.md#sources-of-truth), this acceptance PR
aligns [docs/spec.md](../spec.md), the affected ADR notes, and the [ADR index](README.md). Update
the #14 tray acceptance criteria before #181 lands.

The settings follow-up (#178) covers incident history and suggestions to test alternative Off
command `0x04` or another cable or port. MCCS calls `0x04` Off. Qualify actual behavior, including
whether the monitor stays reachable and can be woken, on each instance before recommending it.

## Claims to verify

- Check balloon display and dismissal on Windows 11 with Focus Assist and notification settings.
- On the #109 reference PC, measure when the exact display path becomes available and active
  relative to device re-enumeration and the final follow-up.

[connector-recovery]: 0012-connector-scoped-monitor-recovery.md#2-restore-when-the-exact-instance-is-missing
[updater-gate]: 0009-releases-channels-updater.md#3-signed-native-auto-updater
