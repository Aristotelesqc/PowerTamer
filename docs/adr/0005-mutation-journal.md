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

## Decision

### 1. Ownership and yield

- **Owned mutation:** PowerTamer owns a monitor's power state only when PowerTamer initiated the
  DDC/CI change and recorded it in the session journal.
- **Restore only what is owned:** PowerTamer never turns on a monitor it did not turn off (such as
  a monitor the user switched off by hand or one Windows put to sleep without a PowerTamer write).
- **Pre-write owner check (Principle 2):** Before writing VCP `0xD6`, PowerTamer checks:
  1. **in-core guards:** the monitor is opted into PowerTamer control; ADR 0004 control state is
     not `Disabled`, `Paused`, or `Manual override` (disabling or pausing the monitors feature
     restores owned monitors per `docs/spec.md` Principle 9); no live remote-stream lease holds
     display yield; and no other active unlocked local session holds the console (`Passive /
     Yielded`, including when `WTSGetActiveConsoleSessionId()` differs from our session and
     `WTSQuerySessionInformationW` cannot read that foreign session);
  2. **hardware state:** query current VCP `0xD6` via `GetVCPFeatureAndVCPFeatureReply`
     (`dxva2.dll`) when supported. If an unowned monitor already reports a non-On MCCS state (`2`
     Standby, `3` Suspend, `4` Off, or `5` Hard Off), another owner turned it off; leave it alone
     and take no ownership. **Quirk exception:** when `GUID_CONSOLE_DISPLAY_STATE == Off` (Windows
     turned displays off before the pre-timeout timer fired) and a per-model quirk (#18) requires
     `0xD6 = 5` to stop a hot-plug loop, PowerTamer may upgrade a Windows DPMS state (`2`, `3`, or
     `4`) to `5` and take ownership (recording the read value in `value_before`). If read-back
     fails or is unsupported, record `value_before: null` and proceed only for an explicit
     protective off action on an enabled monitor.
- **Ownership loss (permanent yield):** Triggered by `external_owner`, `user_action` (scoped
  strictly to the specific `resource_id` after confirming `0xD6 == 1` or verified reactivation of
  that monitor, never from a bare system-wide `WM_DISPLAYCHANGE`), or `Passive / Yielded`:
  1. cancel any queued write for that monitor and bump its generation;
  2. reconcile any in-flight write without issuing a competing write, then drop PowerTamer's
     ownership record from the journal **without writing** to the monitor.
- **Temporary display yield (`stream_lease`):** A remote-stream lease (ADR 0004) suspends display
  writes without relinquishing ownership:
  1. cancel queued writes and bump generation, **keeping existing owned-off records in the
     journal**;
  2. issue no display writes while any lease is live; if an in-flight `Off` finishes during a
     lease, persist its actual outcome in the journal;
  3. when the last lease ends, never replay a stale pre-stream state — reconcile fresh after
     `lease_handoff_stabilize_sec` (ADR 0004, section 2).

### 2. The journal for v0.1

- **Location:** One small durable file per session under `%LOCALAPPDATA%\PowerTamer\journal\`,
  resolved via `SHGetKnownFolderPath(FOLDERID_LocalAppData, ...)` next to `logs\session-<id>\`:
  `session-<id>.json` (`session-unknown.json` if `ProcessIdToSessionId` fails). Kept separate from
  `core.log`, which rotates and degrades silently on I/O errors (#49). While running, an empty
  active journal holds `{"schema_version":1,"entries":[]}` and is removed on clean exit if empty.
- **Single serialized journal writer:** One journal writer (actor or mutex) owns the in-memory
  entry map for the session and serializes all writes, flushes, and atomic renames of
  `session-<id>.json.tmp -> session-<id>.json`. Per-monitor workers never touch the file directly.
- **Format:** Versioned JSON (`"schema_version": 1`). Each entry in `"entries"` holds:
  - `resource_id`: monitor device-interface path from `EnumDisplayDevicesW(...,
    EDD_GET_DEVICE_INTERFACE_NAME)` (never a display index or `\\.\DISPLAYn` alone; #17);
  - `kind`: `"monitor_ddc_power"`;
  - `policy_layer`: `"tier_policy"` (constant in v0.1, reserving ADR 0004's layer split);
  - `operation`: `"off"` | `"restore"`;
  - `value_before`: VCP `0xD6` value read before the off write (`u32`), or `null` if unreadable;
  - `value_written`: target VCP `0xD6` value (`1`, `4`, or `5`);
  - `phase`: `"intent"` | `"applied"` | `"verified"` | `"failed"`;
  - `generation`: monotonic `u64` per `resource_id` (seeded on startup to `persisted_generation +
    1`, or `1` if none);
  - `updated_at_utc`: UTC RFC 3339 timestamp (`YYYY-MM-DDTHH:MM:SS.mmmZ`);
  - `missing_since_utc` (`null` or UTC RFC 3339) and `unseen_startups` (`u32`, default `0`): track
    monitors absent at reconciliation.
- **Write-ahead sequence (intent -> hardware write -> outcome):**
  1. Persist `operation` (`"off"` or `"restore"`) with `phase = "intent"` durably **before**
     calling `SetVCPFeature` (preserving `value_before` during restore). If the journal write
     fails, abort — never perform an unjournaled write.
  2. Call `SetVCPFeature` (`dxva2.dll`) on the monitor's worker (with bounded retries per #17).
  3. Persist the outcome durably:
     - **`off` succeeded:** attempt read-back (Section 7) and update to `verified` or `applied`.
     - **`restore` (`0xD6 = 1`) succeeded:** remove the entry from the journal.
     - **`off` failed:** read back `0xD6`; if read-back confirms `0xD6 == 1`, remove the entry;
       otherwise keep `phase = "failed"` (the panel may have powered off or dropped HPD).
     - **`restore` failed:** mark `phase = "failed"` and **keep** the entry — never report restore
       as achieved when rollback failed (ADR 0004, section 8).
- **Why write-ahead:** Writing `intent` first closes the crash window between `SetVCPFeature` and
  post-write persistence; crashing before `SetVCPFeature` is resolved safely on restart.
- **Atomic replace and flush:** Write the full JSON to `session-<id>.json.tmp`, flush via
  `FlushFileBuffers` (`File::sync_all()`), close the handle, and replace atomically via
  `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`.

### 3. Crash and restart recovery

- **Startup ordering:** Reconciliation runs immediately after the hidden window registers its
  power-setting notifications and receives the initial `GUID_CONSOLE_DISPLAY_STATE` callback (or,
  on registration failure/timeout, defaults `GUID_CONSOLE_DISPLAY_STATE` to `On` per ADR 0004), and
  **before** arming any idle/lock policy or issuing new mutations (ADR 0004, section 8).
- **Dead-session migration:** Startup reconciles its own `session-<id>.json` plus any
  `session-*.json` whose session ID is confirmed inactive via `WTSEnumerateSessionsW`. Any
  re-adopted or pending-missing entries from a dead `session-<old>.json` are written and flushed
  into our active `session-<current>.json` **first**, then `session-<old>.json` is deleted (along
  with reconciled empty dead-session files). If `WTSEnumerateSessionsW` fails, log a warning,
  reconcile only our own `session-<id>.json`, and leave other `session-*.json` files untouched.
  Live startup reconciles `session-unknown.json` only if `ProcessIdToSessionId` also failed in this
  run (otherwise leaves it untouched with a warning).
- **No blind restore (exhaustive matrix, evaluated top-to-bottom):** DDC/CI off is a protective
  action; waking an owned monitor while locked or while Windows holds displays off would re-trigger
  the DisplayPort hot-plug loop. For every persisted entry (any `operation` and `phase`, including
  `failed` off or `failed` restore):

| Startup state | Action | Reason |
|---|---|---|
| `Passive / Yielded` (another active unlocked local session holds the console, or `WTSGetActiveConsoleSessionId() != own_session` and `WTSQuerySessionInformationW` fails) | **Drop** without writing (leave live foreign-session journals untouched) | Never fight an active local console |
| Locked (`WTS_SESSIONSTATE_LOCK`), remote/disconnected, or `GUID_CONSOLE_DISPLAY_STATE == Off` | Read `0xD6`; if `0xD6 == 1`, **drop** without writing; else **re-adopt** as `operation = "off"` (`applied` if unverified, `generation = persisted + 1`) | Protective off state still needed; avoids re-triggering the hot-plug loop and avoids falsely adopting an already-on panel |
| All other states: `Unlocked` (`WTS_SESSIONSTATE_UNLOCK`) or `Unknown` lock state on local console with `GUID_CONSOLE_DISPLAY_STATE != Off` (regardless of `GUID_SESSION_USER_PRESENCE`) | Read `0xD6`; if `0xD6 == 1`, **drop** without writing; else **restore** (`0xD6 = 1`) | Unlocked/uncertain local console with displays not off resolves fail-safe to usable screens |

Edge cases:

- **Missing, unplugged or renamed monitor:** Match strictly by `resource_id`, never by display
  index or model ID alone. Do not filter `EnumDisplayDevicesW` on `DISPLAY_DEVICE_ACTIVE` (note
  that `EnumDisplayMonitors` may still omit a detached monitor if DP HPD drops). If absent at
  startup, log `recovery_device_missing`, write nothing to other monitors, set `missing_since_utc`
  (if unset), increment `unseen_startups`, and keep pending for `WM_DISPLAYCHANGE`. Do not prune on
  the first missing startup or after one short clean run; prune with `recovery_dropped_missing`
  only once `unseen_startups >= 3` and `>= 24 h` elapsed (provisional), or on explicit clear.
- **DDC read failure (`GetVCPFeatureAndVCPFeatureReply` fails):** Never treat a failed read as
  proof of `on` or `off`. Under **Restore**, still attempt bounded `SetVCPFeature(..., 0xD6, 1)`
  (off monitors often reject reads while accepting wake): remove on success, or keep `failed` and
  log `recovery_restore_failed`. Under **Re-adopt**, adopt as `applied` (unverified) without
  writing.
- **Corrupt or unsupported-version journal:** Never crash and never blindly replay. First
  quarantine a corrupt/unsupported main journal via `MoveFileExW` to
  `session-<id>.json.corrupt-<utc_ts>` (or `.unsupported-v<N>-<utc_ts>`), log `journal_quarantined`
  at `error`, and start empty. Then delete any leftover `session-<id>.json.tmp` with a `warn` log
  (`orphan_temp_removed`), since an unrenamed `.tmp` never committed an intent before hardware I/O.
- **Manual recovery (independent of UI and pipe, #36 / #45):** Toggling the monitor's physical
  power button (or AC power) always overrides DDC/CI. In addition, v0.1 ships `powertamer
  --restore-owned` as an **offline one-shot command**: it checks the core's singleton mutex
  (`Local\PowerTamer.Core`) and refuses without changing anything if the core is running; when
  offline, it reconciles all `session-*.json` files (including `session-unknown.json`), attempts
  `0xD6 = 1` on owned monitors, updates or removes restored records, and exits.

### 4. Shutdown, sleep and Fast Startup

Aligned with ADR 0004 sections 3 and 9:

- **`WM_QUERYENDSESSION`:** Return `TRUE` promptly; no hardware writes, no journal changes.
- **`WM_ENDSESSION(TRUE)`:** Runs on **every** `WM_ENDSESSION(TRUE)` exit — logoff, reboot, full
  shutdown, and Fast Startup — because Win32 `ENDSESSION_LOGOFF` cannot distinguish reboot from
  full shutdown or Fast Startup, and leaving a panel in `0xD6 = 5` can leave UEFI, BitLocker, or
  the next boot dark. Stop accepting new mutations, bump generations to cancel queued writes,
  dispatch parallel single-attempt `SetVCPFeature(..., 0xD6, 1)` restores across owned monitor
  workers, and **wait synchronously up to the provisional `<= 1500 ms` total budget before
  returning from `WndProc`** (the single bounded exception to "never block `WndProc`", required
  because Windows may terminate the process as soon as `WM_ENDSESSION` returns). Flush journal
  removals only for monitors whose restore succeeded; anything unfinished remains in the journal
  for the next startup, including after Fast Startup.
- **`WM_ENDSESSION(FALSE)`:** Shutdown cancelled; resume normal operation and reconcile.
- **Suspend (`PBT_APMSUSPEND`):** No slow hardware writes; cancel queued writes. Owned monitor-off
  records stay in the journal across sleep, hibernation, and hybrid sleep.
- **Resume (`PBT_APMRESUMEAUTOMATIC` / `PBT_APMRESUMESUSPEND`):** `PBT_APMRESUMEAUTOMATIC`
  reconciles owned records with Section 3's lock/display-state matrix (never waking while locked,
  remote, or `GUID_CONSOLE_DISPLAY_STATE == Off`; drop if `0xD6 == 1`). `PBT_APMRESUMESUSPEND`
  restores owned monitors (`0xD6 = 1`) if unlocked on the local console (not `Passive / Yielded`)
  and `GUID_CONSOLE_DISPLAY_STATE != Off` (unless read-back confirms `0xD6 == 1`, then drop),
  handling unlocked sleep/wake with no `WTS_SESSION_UNLOCK` event.
- **Explicit quit (`WM_CLOSE` / tray Quit):** Restore owned monitors with normal bounded retries
  (unless yielded); remove restored entries and retain `phase = "failed"` for any failed restore.

### 5. Concurrency

- **Never block `WndProc` (one bounded exception):** DDC/CI calls (`EnumDisplayMonitors`,
  `GetPhysicalMonitorsFromHMONITOR`, `GetVCPFeatureAndVCPFeatureReply`, `SetVCPFeature`,
  `DestroyPhysicalMonitors`) and journal flushes run off the message-loop thread, with the sole
  bounded exception of `WM_ENDSESSION(TRUE)` waiting up to `<= 1500 ms` for parallel cleanup
  workers (Section 4).
- **Parallel per-monitor workers, single journal writer:** Each `resource_id` has one serial worker
  (at most one DDC/CI call in flight per monitor; monitors do not block each other). All journal
  updates flow through the single serialized journal writer (Section 2).
- **Generation tags and coalescing:** Each `resource_id` has a monotonic `generation: u64` (seeded
  to `persisted_generation + 1` on startup). Any new desired state (`On`, `Off`, `YieldLoss`, or
  `LeaseYield`) increments `generation` and replaces queued intents; stale queued intents
  (`generation < latest_generation`) are discarded before touching hardware.
- **Late-completion reconciliation (ADR 0004, section 8):** An in-flight `SetVCPFeature` cannot be
  aborted mid-transfer. When it completes with `generation < latest_generation`, never merely
  ignore it:
  1. record the actual hardware outcome through the journal writer;
  2. compare the outcome against `latest_intent` at `latest_generation`;
  3. if `latest_intent` is `On` or `Off` and differs from what ran, immediately enqueue a
     converging write at `latest_generation`;
  4. if `latest_intent` is `LeaseYield`, persist the actual outcome (keeping ownership for
     post-lease reconciliation) and issue no competing write;
  5. if `latest_intent` is `YieldLoss`, log the late completion, issue no competing write, and drop
     ownership.

  Example: a lock timer starts `Off` (gen 1) and the user unlocks mid-I2C (`On`, gen 2). When gen 1
  finishes late, the core immediately dispatches `On` (gen 2) so the monitor does not stay dark.

### 6. Uninstall (#56)

After stopping any running core, the uninstaller runs `powertamer --restore-owned` to restore every
owned monitor in the user's journal(s), then deletes `%LOCALAPPDATA%\PowerTamer\` (journals, logs,
config) leaving no residue. Unrecoverable cases (unplugged monitor, firmware ignoring DDC/CI after
`0xD6 = 5`, or another user's locked session) are logged and documented; the monitor's physical
power button or AC power cycle always recovers it.

### 7. Status and verification

- **Structured log states (v0.1):** Emit language-neutral state codes
  ([ADR 0003](0003-interface-language.md)) in `core.log`: `pending`, `applied` (write succeeded,
  read-back unsupported/failed), `verified` (write succeeded and read-back matched), and `failed`
  (with error code), plus yield causes (`external_owner`, `user_action`, `stream_lease`,
  `other_session_active`) and recovery outcomes (`restored`, `adopted`, `dropped`, `missing`,
  `quarantined`). UI display comes later (#46).
- **DDC/CI verification:** After `SetVCPFeature(..., 0xD6, target)` succeeds, attempt
  `GetVCPFeatureAndVCPFeatureReply(..., 0xD6, ...)`. Match -> `verified`; unsupported or failed
  read-back -> `applied` (`verified: false`, "applied, unverified") — never fabricate `verified`
  and never treat read-back failure alone as write failure (#17).

### Alignment with ADR 0004 section 8

| ADR 0004 section 8 requirement | v0.1 status |
|---|---|
| 1. Policy-layer tagging (`tier_policy`, `hardware_baseline`, `per_process_policy`) | `policy_layer: "tier_policy"` recorded on every entry; other layers deferred |
| 2. Async convergence (per-resource serialization, generations, late-completion reconciliation, yield invalidation, `pending`/`applied`/`verified`/`failed`, delayed-completion mocks) | Satisfied for DDC/CI with single serialized journal writer (Sections 2, 5 and 7; tested in #36); UI display deferred to #46 |
| 3. Ownership, yield & effective power mode overlays | External-owner check, `Passive / Yielded`, and temporary `stream_lease` display yield satisfied for DDC/CI (Section 1); machine-wide arbitration, Process Lasso/OEM detection, and power mode overlays deferred |
| 4. Failure isolation & whole-tier rollback | Per-monitor failure isolation satisfied; multi-resource and whole-tier rollback deferred |
| 5. Startup reconciliation & bounded `WM_ENDSESSION(TRUE)` cleanup | Satisfied with exhaustive startup matrix, resume reconciliation, and synchronous `<= 1500 ms` `WM_ENDSESSION(TRUE)` wait (Sections 3 and 4) |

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

- **In-memory state only (prototype's `weTurnedOff`):** Crash or forced exit after `0xD6 = 5` loses
  ownership and leaves the monitor dark.
- **Windows Registry (`HKCU`) instead of a file:** Harder to replace multi-field records atomically
  with write-through durability, exposed to MSIX virtualization traps, and awkward to quarantine.
- **Restoring blindly at startup:** Waking an owned monitor while locked or displays-off re-triggers
  the DisplayPort hot-plug loop.
- **Writing the journal only after `SetVCPFeature` succeeds:** Leaves a crash window where hardware
  changed with no durable record.
- **Reusing `core.log` as the journal:** The diagnostic log rotates and degrades silently on I/O
  failure (`crates/powertamer/src/log.rs`), whereas recovery state must never rotate away (#49).
- **Blocking `WndProc` on routine DDC/CI writes:** Freezes message dispatch (prototype's
  `Thread.Sleep` flaw); only `WM_ENDSESSION(TRUE)` gets a bounded `<= 1500 ms` cleanup wait.

## Consequences

- `docs/spec.md` (Monitors section) links to this ADR.
- #36 implements the single serialized journal writer, atomic replace, per-monitor workers with
  monotonic generations and late-completion convergence, startup and resume reconciliation, bounded
  `WM_ENDSESSION(TRUE)` wait, offline `--restore-owned`, and deterministic failure-injection tests.
- #17 and #18 implement DDC/CI discovery, quirks, and power control on top of this contract.
- CPU, GPU, profile, and elevated write paths wait for the follow-up expansion ADR.

## Claims to verify

- **`GetVCPFeatureAndVCPFeatureReply` (`dxva2.dll`) on VCP `0xD6`:** Verify read-back support
  (including MCCS `2`/`3`/`4`/`5`) while on and while off, plus any post-write settle delay.
- **Waking from `0xD6 = 5` vs `0xD6 = 4` and HPD drop:** Verify per model (#18, #75) whether
  `SetVCPFeature(..., 0xD6, 1)` reliably wakes a powered-off monitor and whether
  `EnumDisplayMonitors` + `GetPhysicalMonitorsFromHMONITOR` still reach it when DP HPD drops
  (`DISPLAY_DEVICE_ACTIVE` is an `EnumDisplayDevicesW` flag, not `EnumDisplayMonitors`).
- **Monitor device-interface identity (`EnumDisplayDevicesW` with `EDD_GET_DEVICE_INTERFACE_NAME`)
  and clone-mode mapping:** Verify stability across display off/on, sleep/resume, Fast Startup, and
  GPU driver updates (known limits: moving a monitor to another port changes its connector `UID`,
  and major driver updates may regenerate parent PnP instance IDs). In clone/mirrored mode
  (`GetPhysicalMonitorsFromHMONITOR` returning `n > 1`), `PHYSICAL_MONITOR` carries no interface
  path and order is not guaranteed to match `EnumDisplayDevicesW`; verify mapping (e.g., via
  `QueryDisplayConfig` / `DisplayConfigGetDeviceInfo`) before acting on multi-monitor `HMONITOR`s.
- **Atomic file replacement (`FlushFileBuffers` + `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING |
  MOVEFILE_WRITE_THROUGH)`):** Verify NTFS durability and bounded retry on transient
  `ERROR_SHARING_VIOLATION` (antivirus/indexer scans).
- **Bounded `WM_ENDSESSION(TRUE)` cleanup budget:** Measure parallel single-attempt `SetVCPFeature`
  duration during logoff, reboot, shutdown, and Fast Startup to confirm `<= 1500 ms` never triggers
  Windows' blocked-shutdown screen.
- **Cross-session WTS visibility (`WTSEnumerateSessionsW`, `WTSGetActiveConsoleSessionId`,
  `WTSQuerySessionInformationW`):** Verify non-elevated behaviour against other users' sessions
  (where `WTSSessionInfoEx` commonly returns `ERROR_ACCESS_DENIED`), confirming unreadable foreign
  console sessions resolve conservatively to `Passive / Yielded`.

## Open questions (for the owner)

None.
