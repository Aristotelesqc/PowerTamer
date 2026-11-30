# ADR 0005: System mutation ownership, journal and crash recovery

- Status: proposed
- Date: 2026-11-30
- Scope: minimal (v0.1); to be expanded by a later ADR
- Builds on: [ADR 0004](0004-tier-state-machine.md) (sections 3, 8 and 9)
- Issues: #45 (this ADR), #36 (implementation), #11 (parent); coordinates with #12, #16, #17, #18,
  #46, #49, #56, #59, #75

## Context

Headless v0.1 replaces `prototypes/pa278qv-guard/`. The prototype stopped a DisplayPort hot-plug
loop on the reference PC's ASUS PA278QV (EDID `AUS2700`, example and measured evidence only) by
powering the monitor off over DDC/CI (VCP `0xD6`) before Windows' display timeout and back on at
unlock. It held ownership only in an in-memory boolean (`weTurnedOff`), blocked `WndProc` with
`Thread.Sleep`, matched a hardcoded hardware ID on `pm[0]` only, and had no crash or shutdown
recovery.

v0.1 discovers monitors at runtime, keeps quirks as data (#16–#18), and runs on the core skeleton
in `crates/powertamer/` (hidden top-level window, typed observations, per-session rotating log).
The **only** persistent system mutation in v0.1 is a monitor's DDC/CI power state (VCP `0xD6`).
Keep-awake power requests (#12, `PowerCreateRequest` + `PowerSetRequest`) are tied to a kernel
handle that Windows releases automatically when the process exits or crashes; they require lifecycle
logging and tests, not durable journal entries.

This ADR defines the minimal ownership, journaling, concurrency and recovery contract needed for
v0.1, while leaving a clean path for later expansion.

## Decision

### 1. Ownership and yield

- **Owned mutation:** PowerTamer owns a monitor's power state only when PowerTamer initiated the
  DDC/CI change and recorded it in the session journal.
- **Restore only what is owned:** PowerTamer never turns on a monitor it did not turn off (for
  example, a monitor the user switched off by hand or one Windows put to sleep without a PowerTamer
  DDC/CI write).
- **Pre-write owner check (Principle 2):** Before writing VCP `0xD6`, PowerTamer checks:
  1. in-core guards: the monitor is opted into PowerTamer control, no live remote-stream lease
     holds display yield (ADR 0004), and no other active unlocked local session holds the console
     (`Passive / Yielded`, ADR 0004);
  2. hardware state: query current VCP `0xD6` with `GetVCPFeatureAndVCPFeatureReply` (`dxva2.dll`)
     when supported. If the monitor already reports standby or off (`4` or `5`) while PowerTamer
     does not own it, another owner (the user, firmware, or another tool) turned it off; leave it
     alone and record no ownership. If read-back fails or is unsupported, record `value_before` as
     `null` (`unknown`) and proceed only for an explicit protective off action on an enabled
     monitor.
- **Yield:** When another owner, a user action (for example, read-back shows `0xD6 == 1` or an
  unrequested arrival/reactivation), another active unlocked local session (`Passive / Yielded`),
  or a live remote-stream lease takes over:
  1. cancel any queued write for that monitor and bump its generation;
  2. drop PowerTamer's ownership record from the journal **without writing** to the monitor.

  Under a remote-stream lease, display yield holds while any lease is live. When the last lease
  ends, PowerTamer never replays a stale pre-stream state; it reconciles fresh after
  `lease_handoff_stabilize_sec` (ADR 0004, section 2).

### 2. The journal for v0.1

- **Location:** One small durable file per session under `%LOCALAPPDATA%\PowerTamer\journal\`,
  resolved with `SHGetKnownFolderPath(FOLDERID_LocalAppData, ...)` next to `logs\session-<id>\`:
  `%LOCALAPPDATA%\PowerTamer\journal\session-<id>.json` (`session-unknown.json` if
  `ProcessIdToSessionId` fails). Separate from `core.log`, because diagnostic logs rotate and
  degrade silently on I/O errors (#49).
- **Format:** Minimal, versioned JSON (`"schema_version": 1`). Holds only currently owned or
  in-flight monitor records; an entry is removed once restore completes and is reconciled. Each
  record contains:
  - `resource_id`: monitor device-interface path from `EnumDisplayDevicesW(...,
    EDD_GET_DEVICE_INTERFACE_NAME)` (never a display index or `\\.\DISPLAYn` alone; #17);
  - `kind`: `"monitor_ddc_power"`;
  - `policy_layer`: `"tier_policy"` (constant in v0.1, reserving ADR 0004's layer split);
  - `value_before`: VCP `0xD6` value read before the write (`u32`), or `null` if unreadable;
  - `value_written`: target VCP `0xD6` value (`1`, `4`, or `5`);
  - `phase`: `"intent"` | `"applied"` | `"verified"` | `"failed"`;
  - `generation`: monotonic `u64` per `resource_id`;
  - `updated_at_utc`: UTC RFC 3339 timestamp (`YYYY-MM-DDTHH:MM:SS.mmmZ`).
- **Write-ahead sequence (intent, then hardware write, then outcome):**
  1. Write the updated journal with `phase = "intent"` durably **before** calling `SetVCPFeature`.
     If the journal cannot be written, abort the mutation — never perform an unjournaled write.
  2. Call `SetVCPFeature` (`dxva2.dll`) on the resource worker (with bounded retries per #17).
  3. Persist the outcome durably:
     - **Off succeeded:** attempt read-back verification (Section 7) and update to `verified` or
       `applied`.
     - **Restore (`0xD6 = 1`) succeeded:** remove the owned record from the journal.
     - **Off failed:** mark `phase = "failed"` and keep the record unless read-back positively
       confirms `0xD6 == 1` (the monitor may have powered off or dropped HPD before replying).
     - **Restore failed:** mark `phase = "failed"` and **keep** the record — never report restore
       as achieved when rollback failed (ADR 0004, section 8).
- **Why write-ahead:** A crash or power loss after `SetVCPFeature` powers the monitor off but
  before post-write persistence would leave an unrecorded dark monitor if the journal were written
  only after the call. Writing `intent` first guarantees startup reconciliation sees the change;
  crashing before `SetVCPFeature` is harmlessly resolved on restart.
- **Atomic replace and flush:** Write the full JSON to a sibling temporary file
  (`session-<id>.json.tmp`), flush data and metadata to disk with `FlushFileBuffers` (Rust
  `File::sync_all()`), close the handle, and atomically replace the target via `MoveFileExW` with
  `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`.

### 3. Crash and restart recovery

At startup, **before** any new mutation or initial display policy runs (ADR 0004, section 8), the
core reconciles its own session journal plus any `session-*.json` files whose session ID is no
longer active (checked via `WTSEnumerateSessionsW`, covering logoff/logon or reboot into a new
session ID). Journals belonging to other live sessions are left untouched.

**No blind restore:** In v0.1, DDC/CI off is a protective action. Turning an owned monitor back on
unconditionally at startup while the session is locked or Windows holds displays off would
re-trigger the DisplayPort hot-plug loop on affected models. For each owned record (`intent`,
`applied`, `verified`, or `failed` restore), reconciliation chooses one action:

| Startup state | Action | Reason |
|---|---|---|
| Unlocked (`WTSQuerySessionInformationW` `WTSSessionInfoEx` == `WTS_SESSIONSTATE_UNLOCK`), local console (not `Passive / Yielded`), and console display not Off (`GUID_CONSOLE_DISPLAY_STATE != Off`, `GUID_SESSION_USER_PRESENCE != Absent`) | **Restore** (`0xD6 = 1`), unless read-back already reports `0xD6 == 1` (then **drop** without writing) | User is present at an unlocked desk; monitor should be usable |
| Locked, remote/disconnected, or `GUID_CONSOLE_DISPLAY_STATE == Off` | **Re-adopt** (keep off, retain journal record under a fresh generation) | Protective off state is still needed; turning on would re-trigger the hot-plug loop. Next unlock (or configured lock-screen wake) restores it |
| Another active unlocked local session holds the console (`Passive / Yielded`) | **Drop** without writing (or leave untouched if owned by that live session) | Never fight an active local user's console |

Edge cases:

- **Missing, unplugged or renamed monitor:** Match strictly by `resource_id`, never by display
  index or model ID alone, and never filter on `DISPLAY_DEVICE_ACTIVE` (a monitor powered off over
  DDC/CI may clear that flag). If the monitor is still absent at startup, log
  `recovery_device_missing`, write nothing to any other monitor, and keep the record pending for
  `WM_DISPLAYCHANGE` during the current run. If it remains unseen on clean exit (or at a subsequent
  startup), prune the record with a warning so permanently removed or port-moved monitors do not
  linger indefinitely.
- **DDC read failure (`GetVCPFeatureAndVCPFeatureReply` fails):** Never treat a failed read as
  proof of `on` or `off`. If startup state calls for **restore**, still attempt a bounded
  `SetVCPFeature(..., 0xD6, 1)` (monitors powered off over DDC often reject reads while still
  accepting wake); clear ownership on write success (`applied`, unverified if read-back still
  fails), or retain `failed`, log `recovery_restore_failed`, and rely on manual recovery. If
  startup state calls for **re-adopt**, adopt as `applied` (unverified) without writing.
- **Corrupt or unsupported-version journal:** Never crash startup and never blindly replay.
  Quarantine the file via `MoveFileExW` to `session-<id>.json.corrupt-<utc_ts>` (or
  `.unsupported-v<N>-<utc_ts>`), log `journal_quarantined` at `error` level, and start with an
  empty journal. Delete any orphan `.tmp` file when a valid main journal exists; quarantine an
  orphan `.tmp` if no main journal exists.
- **Manual recovery (independent of UI and pipe, #36 / #45):** Pressing the monitor's physical
  power button (or power-cycling AC) always overrides DDC/CI without PowerTamer. In addition, #36
  may expose a headless recovery flag (such as `powertamer --restore-owned`) that reads the
  journal and attempts `0xD6 = 1` without the settings window or named pipe.

### 4. Shutdown, sleep and Fast Startup

Aligned with ADR 0004 sections 3 and 9:

- **`WM_QUERYENDSESSION`:** Return `TRUE` promptly; perform no hardware writes and no journal
  changes.
- **`WM_ENDSESSION(TRUE)`:** Stop accepting new mutations and bump generations to cancel queued
  writes. Run a **bounded best-effort cleanup** (provisional total budget `<= 1500 ms`, single
  `SetVCPFeature(..., 0xD6, 1)` attempt per owned monitor, no multi-second retries) and flush
  completed removals. Whatever does not complete before the budget expires or Windows terminates
  the process remains in the journal and is reconciled at the next start — including after **Fast
  Startup** (which delivers `WM_ENDSESSION(TRUE)` before kernel hibernation, followed by a cold
  start).
- **`WM_ENDSESSION(FALSE)`:** Shutdown cancelled; resume normal operation and reconcile desired
  state.
- **Suspend (`PBT_APMSUSPEND`):** Perform **no slow hardware writes** in the handler; cancel queued
  writes. The journal already records any owned monitor-off state for resume
  (`PBT_APMRESUMEAUTOMATIC` / `PBT_APMRESUMESUSPEND`) or cold boot after hibernation or power loss.
- **Explicit quit (`WM_CLOSE` / tray Quit):** Restore owned monitors with normal bounded retries
  (unless yielded), leaving the journal empty.

### 5. Concurrency

- **Never block `WndProc`:** All DDC/CI calls (`EnumDisplayMonitors`,
  `GetPhysicalMonitorsFromHMONITOR`, `GetVCPFeatureAndVCPFeatureReply`, `SetVCPFeature`,
  `DestroyPhysicalMonitors`) and blocking journal flushes run off the message-loop thread.
- **One serial worker per resource:** At most one hardware operation is in flight per
  `resource_id`. Different monitors do not block each other, and two writes to the same monitor
  never race.
- **Generation tags and coalescing:** Each `resource_id` has a monotonic `generation: u64`. Any new
  desired state (`On`, `Off`, or `Yield`) increments `generation` and replaces any queued intent.
  Queued intents with `generation < latest_generation` are discarded before touching hardware.
- **Late-completion reconciliation (ADR 0004, section 8):** An already in-flight `SetVCPFeature`
  cannot be aborted mid-transfer. When it completes with `generation < latest_generation`, the core
  **never merely ignores it**:
  1. record the actual hardware outcome and update the journal;
  2. compare the outcome against `latest_intent` at `latest_generation`;
  3. if `latest_intent` is `On` or `Off` and differs from what just ran, immediately enqueue a
     converging write at `latest_generation`;
  4. if `latest_intent` is `Yield`, issue no competing write, log the late completion, and drop
     ownership.

  Example: a lock timer starts `Off` (gen 1) and the user unlocks during the I2C transfer
  (`latest_intent = On`, gen 2). When gen 1 finishes late, the core sees the monitor was just
  powered off while `latest_intent` is `On`, and immediately dispatches `On` (gen 2) so the monitor
  does not stay dark.

### 6. Uninstall (#56)

Before removing binaries and user data, the uninstaller runs PowerTamer's recovery path
(`powertamer --restore-owned` or equivalent) to restore every monitor owned in the current user's
journal(s), then deletes `%LOCALAPPDATA%\PowerTamer\` (journals, logs, config) leaving no residue.

What uninstall cannot restore — an unplugged monitor, a monitor whose firmware stops answering
DDC/CI after `0xD6 = 5`, or another user's locked session — is logged and documented: the monitor's
physical power button or AC power cycle always recovers it.

### 7. Status and verification

- **Structured log states (v0.1):** Every monitor mutation logs language-neutral state codes
  ([ADR 0003](0003-interface-language.md)) in `core.log`: `pending` (intent persisted, queued or in
  flight), `applied` (write succeeded, read-back unsupported or failed), `verified` (write
  succeeded and read-back matched), and `failed` (write or recovery failed, with error code). Yield
  events (`external_owner`, `user_action`, `stream_lease`, `other_session_active`) and recovery
  outcomes (`restored`, `adopted`, `dropped`, `missing`, `quarantined`) are logged the same way.
  Surfacing these states in the settings window comes later (#46).
- **DDC/CI verification:** After `SetVCPFeature(..., 0xD6, target)` succeeds, attempt
  `GetVCPFeatureAndVCPFeatureReply(..., 0xD6, ...)`. If it returns the expected power mode, promote
  the record to `verified`. If read-back is unsupported or fails (common while a DisplayPort panel
  is powered off), keep the state as `applied` (`verified: false`, "applied, unverified") — never
  fabricate `verified`, and never treat a read-back failure alone as a write failure (#17).

### Alignment with ADR 0004 section 8

| ADR 0004 section 8 requirement | v0.1 status |
|---|---|
| 1. Policy-layer tagging (`tier_policy`, `hardware_baseline`, `per_process_policy`) | `policy_layer: "tier_policy"` recorded on every entry; other layers deferred |
| 2. Async convergence (per-resource serialization, generations, late-completion reconciliation, yield invalidation, `pending`/`applied`/`verified`/`failed`, delayed-completion mocks) | Satisfied for DDC/CI (Sections 5 and 7; tested in #36); UI display deferred to #46 |
| 3. Ownership, yield & effective power mode overlays | External-owner check, `Passive / Yielded`, and live-lease display yield satisfied for DDC/CI (Section 1); machine-wide arbitration, Process Lasso/OEM detection, and power mode overlays deferred |
| 4. Failure isolation & whole-tier rollback | Per-monitor failure isolation satisfied; multi-resource and whole-tier rollback deferred |
| 5. Startup reconciliation & bounded `WM_ENDSESSION(TRUE)` cleanup | Satisfied (Sections 3 and 4) |

### Deferred: to be expanded later

A later ADR will supersede or extend this minimal version before any of the following land:

- **CPU and plan mutations, and the GPU module:** snapshot, verification, and restore semantics for
  Windows power plans, effective power mode overlays (`PowerGetEffectiveOverlayScheme`), CPU
  settings, and NVML/vendor GPU limits.
- **Tier overlays and profiles (#59):** separating `hardware_baseline` and `per_process_policy`
  from transient `tier_policy`, and tracking per-field ownership across composable profiles.
- **Multi-resource transactions and whole-tier rollback:** grouping required versus optional
  mutations and defining rollback order when a required compute mutation fails.
- **`powertamer-elevated` writes:** privileged recovery records, caller authentication, and trust
  boundaries between core and helper (ADR 0007, #47).
- **Machine-wide arbitration across sessions:** enforcing single-active-session write rules for
  machine-wide resources (power plans, CPU, GPU) and optional service-level ownership (#45, #49).
- **The full status UI:** exposing per-resource states (`pending`, `applied`, `verified`, `failed`,
  `yielded`), recovery notices, and manual clear actions over the named-pipe contract (ADR 0006,
  #46).
- **Detection of other tools as owners beyond v0.1:** reading live Process Lasso configuration
  (#22) and OEM tuning utilities before writing shared settings.

## Rejected

- **In-memory state only (prototype's `weTurnedOff`):** A crash, power loss, or forced exit after
  `0xD6 = 5` loses ownership and leaves the monitor dark or unreconciled.
- **Windows Registry (`HKCU`) instead of a file:** Harder to replace multi-field records atomically
  with write-through durability, exposed to MSIX registry virtualization traps, and awkward to
  quarantine on corruption.
- **Restoring blindly at startup:** Turning an owned monitor on while the session is locked or
  displays are off re-triggers the DisplayPort hot-plug loop on affected monitors.
- **Writing the journal only after `SetVCPFeature` succeeds:** Leaves a crash window where hardware
  changed state with no durable record.
- **Reusing `core.log` as the journal:** The diagnostic log rotates and degrades silently on I/O
  failure (`crates/powertamer/src/log.rs`), whereas recovery state must never rotate away or drop
  silently (#49).
- **Blocking `WndProc` on DDC/CI writes:** Freezes message dispatch and `WM_ENDSESSION`, repeating
  the prototype's `Thread.Sleep` flaw.

## Consequences

- `docs/spec.md` (Monitors section) links to this ADR.
- #36 implements the v0.1 journal, atomic replace, per-resource serial worker with generations and
  late-completion convergence, startup reconciliation, bounded `WM_ENDSESSION(TRUE)` cleanup, and
  deterministic failure-injection tests (crash between intent and write, crash after write, delayed
  completion racing unlock, missing monitor, read-back failure, corrupt/future-version journal).
- #17 and #18 implement DDC/CI monitor discovery, quirks, and power control on top of this
  contract.
- CPU, GPU, profile, and elevated write paths wait for the follow-up expansion ADR.

## Claims to verify

- **`GetVCPFeatureAndVCPFeatureReply` (`dxva2.dll`) on VCP `0xD6`:** Verify read-back support and
  reliability while the monitor is on and while it is powered off (`0xD6 = 4/5`), plus any settle
  delay needed after `SetVCPFeature`.
- **Waking from `0xD6 = 5` vs `0xD6 = 4` and HPD drop:** Verify per model (#18, #75) whether
  `SetVCPFeature(..., 0xD6, 1)` reliably wakes a powered-off monitor and whether
  `EnumDisplayMonitors` + `GetPhysicalMonitorsFromHMONITOR` still reach it when DisplayPort HPD
  drops (without filtering on `DISPLAY_DEVICE_ACTIVE`).
- **Monitor device-interface identity stability (`EnumDisplayDevicesW` with
  `EDD_GET_DEVICE_INTERFACE_NAME`):** Verify stability across display off/on, sleep/resume, Fast
  Startup, GPU driver updates, and port changes, and verify mapping every `PHYSICAL_MONITOR` handle
  behind an `HMONITOR` back to its specific `resource_id`.
- **Atomic file replacement (`FlushFileBuffers` + `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING |
  MOVEFILE_WRITE_THROUGH)`):** Verify NTFS durability and transient sharing-violation behaviour
  (for example, antivirus/indexer scans briefly locking the file) and whether a bounded retry is
  needed.
- **Bounded `WM_ENDSESSION(TRUE)` cleanup budget:** Measure single-attempt `SetVCPFeature` duration
  during logoff, shutdown, and Fast Startup to confirm the provisional `<= 1500 ms` budget never
  triggers Windows' blocked-shutdown screen.
- **Non-elevated `WTSEnumerateSessionsW`:** Verify cross-session visibility for skipping live
  session journals and detecting `Passive / Yielded`.

## Open questions (for the owner)

1. **CLI manual recovery in v0.1 (`powertamer --restore-owned`):** Should #36 ship a minimal
   headless `--restore-owned` flag now (also reused later by #56 uninstall), or rely solely on the
   monitor's physical power button for v0.1 and add the CLI flag in #56?
2. **`WM_ENDSESSION(TRUE)` on shutdown vs logoff:** The draft runs bounded best-effort restore on
   all `WM_ENDSESSION(TRUE)` exits (so logoff restores the login screen and reboot does not leave a
   screen dark in UEFI/another OS). Confirm whether full shutdown/Fast Startup should do this or
   skip DDC writes and let the next boot reconcile.
