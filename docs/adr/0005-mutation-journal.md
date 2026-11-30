# ADR 0005: System mutation ownership, journal and crash recovery

- Status: proposed
- Date: 2026-11-30
- Scope: minimal (v0.1); to be expanded by a later ADR
- Builds on: [ADR 0004](0004-tier-state-machine.md) (sections 3, 8 and 9)
- Issues: #45 (this ADR), #36 (implementation), #11 (parent), #78 (expansion ADR); coordinates with
  #12, #16, #17, #18, #46, #49, #56, #59, #75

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

### 1. Ownership confidence, pre-write checks and yield

- **Fundamental DDC/CI limit:** DDC/CI cannot prove who changed a monitor. Read-back cannot identify
  the writer, and crashing right before vs. right after `SetVCPFeature` leaves the same durable
  `intent` and non-On hardware state. Records therefore carry **causation confidence**, not proof of
  exclusive ownership:
  - `confirmed`: write succeeded and semantic read-back matched;
  - `presumed`: write succeeded, no reliable read-back;
  - `uncertain`: durable `intent`, failed write, or failed outcome commit with unknown hardware
    effect.
- **Usability recovery, not exclusive-ownership guarantee:** PowerTamer only initiates recovery for
  monitors with a journal record, never arbitrary unrecorded monitors. Recovering `presumed` or
  `uncertain` records is a **named, logged, best-effort return to a usable display**, never
  advertised as guaranteed restoration of PowerTamer-only changes.
- **Restore target vs. `value_before`:** `value_before` is ownership and recovery evidence; monitor
  policy chooses the restore target (`0xD6 = 1`, On) for usability (even if a quirk recorded DPMS
  `2`/`3`/`4`). **Constraint for #78:** a later ADR must **not** carry this usability-target rule
  over to persistent CPU or GPU settings, where exact previous values and conditional restoration
  matter.
- **Pre-write checks (Principle 2):** Before issuing VCP `0xD6`, PowerTamer checks:
  1. **authorization and in-core guards:** this session holds the physical console
     (`WTSGetActiveConsoleSessionId() == own_session`, locked or unlocked — automatic DDC writes
     come **only** from the console-holding session, failing closed if unknown); the per-user
     monitor-mutation gate (Section 2) is held and the journal is healthy; the monitor is opted in
     and has an unambiguous `resource_id` (never write on ambiguous identity); ADR 0004 control
     state is not `Disabled`, `Paused`, or `Manual override` (disabling/pausing restores owned
     monitors per `docs/spec.md` Principle 9); no live remote-stream lease holds display yield; and
     off command `5` with HPD loss and no verified software wake path is refused by default unless a
     separately validated and accepted model quirk (#18) permits it.
  2. **hardware pre-check (`GetVCPFeatureAndVCPFeatureReply`, `dxva2.dll`):**
     - **Explicit user-off / external non-On:** If an unowned monitor already reports a non-On MCCS
       state (`2` Standby, `3` Suspend, `4` Off, `5` Hard Off), leave it alone and record no
       ownership.
     - **Model-specific protective quirk exception:** Scoped strictly to a validated model quirk
       (#18) when `GUID_CONSOLE_DISPLAY_STATE == Off` requires command `5` to stop a hot-plug loop:
       PowerTamer may upgrade a Windows DPMS state (`2`/`3`/`4`) to `5`, recording the read value in
       `value_before`. Never generalize to arbitrary monitors or treat an observed Off state as
       proof that Windows (rather than the user) turned the monitor off.
     - **`value_before: null`:** If pre-write read-back is unsupported or fails, record
       `value_before: null` and proceed only for an explicit protective off action on an enabled
       monitor (yielding `presumed` confidence unless post-write semantic read-back matches).
     - **External change between read and write:** DDC/CI has no compare-and-swap; PowerTamer
       narrows the window by rechecking authorization and `generation` right before `SetVCPFeature`
       (Section 5) and reflects any uncertainty through `confidence`.
- **Relinquishing is not restoring (permanent yield):** Triggered by `external_owner`, `user_action`
  (scoped strictly to `resource_id` after confirming `0xD6 == 1` or verified reactivation, never a
  bare system-wide `WM_DISPLAYCHANGE`), or `Passive / Yielded`:
  1. cancel queued writes, bump generation, and stop all automatic writes;
  2. if `0xD6 == 1` is confirmed, remove the record; if the off state may still be physically in
     place (including `Passive / Yielded` or an in-flight `Off` finishing after yield), retain a
     non-authorizing **`relinquished`** (unresolved) record rather than claiming restoration. A
     `relinquished` record never authorizes automatic writes and is never blindly re-adopted; only
     explicit manual recovery (under its own gate/context checks) or an explicit **forget** action
     clears it.
- **Temporary display yield (`stream_lease`):** A remote-stream lease (ADR 0004) suspends display
  writes without relinquishing ownership: cancel queued writes, bump generation, keep owned-off
  records, persist the real outcome of any in-flight `Off`, issue no display writes while any lease
  is live, and reconcile fresh after `lease_handoff_stabilize_sec` when the last lease ends.

### 2. The journal and cross-session gate for v0.1

- **Location and fail-closed rule:** One durable JSON file per session under
  `%LOCALAPPDATA%\PowerTamer\journal\session-<id>.json` (`SHGetKnownFolderPath(FOLDERID_LocalAppData,
  ...)`, next to `logs\session-<id>\`; `session-unknown.json` if `ProcessIdToSessionId` fails).
  While running, an empty active journal holds `{"schema_version":1,"entries":[]}` and is removed on
  clean exit if empty. Unlike `core.log` (#49), the journal **may not degrade**: if it cannot be
  opened, parsed, quarantined, or durably updated, **all DDC writes are blocked**.
- **Per-user monitor-mutation and recovery gate:** `Local\PowerTamer.Core` is session-scoped and
  cannot prove no core runs in another session of the same account. Because physical monitors are
  shared across sessions, v0.1 introduces a per-user gate (proposed for #36 to verify: an exclusive
  OS file lock on `%LOCALAPPDATA%\PowerTamer\journal\monitor.lock` via `CreateFileW` / `LockFileEx`,
  shared by every session of the account and automatically released by Windows on process crash):
  - held across all DDC writes and durable journal updates by the resident writer, startup
    migration, `--restore-owned`, and uninstall recovery;
  - fails closed (no DDC writes, no journal updates) when it cannot be acquired or when ownership or
    session state is unknown;
  - serializes `session-unknown.json` so multiple unknown writers can never run concurrently;
  - never permits modifying or reconciling a live foreign session's journal.
- **Single serialized journal writer:** Within a process, one writer (actor or mutex) owns the
  in-memory entry map and serializes all writes, `FlushFileBuffers` (`File::sync_all()`), and
  `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` replacements of
  `session-<id>.json.tmp -> session-<id>.json`. Per-monitor workers never touch the file directly.
- **Schema (`"schema_version": 1`):** Each entry in `"entries"` holds:
  - `resource_id`: device-interface path from `EnumDisplayDevicesW(...,
    EDD_GET_DEVICE_INTERFACE_NAME)` (never a display index or `\\.\DISPLAYn` alone; #17);
  - `kind`: `"monitor_ddc_power"`; `policy_layer`: `"tier_policy"`;
  - `operation`: `"off"` | `"restore"`; `command_sent`: VCP `0xD6` command (`1`, `4`, or `5`);
  - `value_before` (`u32` or `null`, pre-write evidence) and `observed_state` (`u32` or `null`, last
    read-back);
  - `phase`: `"intent"` | `"applied"` | `"verified"` | `"failed"` | `"relinquished"`;
  - `confidence`: `"confirmed"` | `"presumed"` | `"uncertain"`;
  - `generation`: monotonic `u64` per `resource_id` (seeded on startup to `persisted_generation +
    1`, or `1` if none);
  - `updated_at_utc` (UTC RFC 3339), `missing_since_utc` (`null` or UTC RFC 3339), and
    `unseen_startups` (`u32`, default `0`).
- **Write-ahead sequence (intent -> recheck -> hardware write -> outcome):**
  1. Persist `operation`, `command_sent`, `phase = "intent"`, `confidence = "uncertain"` durably
     **before** `SetVCPFeature` (preserving `value_before` during restore — never overwriting an
     unresolved record in a way that loses prior evidence). Persistence failure aborts with no
     hardware write.
  2. Recheck authorization and `generation` immediately before calling `SetVCPFeature` (Section 5).
  3. Execute `SetVCPFeature` (`dxva2.dll`) on the monitor's worker (bounded retries per #17).
  4. Verify semantically (Section 7) and persist outcome durably:
     - **`off` succeeded:** semantic match -> `verified` (`confirmed`); read-back unavailable ->
       `applied` (`presumed`); contradiction -> `failed` (`uncertain`), retained.
     - **`restore` (`0xD6 = 1`) succeeded:** semantic match (`On`) -> remove entry; **read-back
       unavailable** -> log explicit `restore_applied_unverified` and remove active ownership so it
       does not retry endlessly (never labeled `verified`); **contradiction** -> keep unresolved
       (`phase = "failed"`, `confidence = "uncertain"`) and report failure.
     - **`off` failed:** read-back confirms `On` (`1`) -> remove entry; else keep `failed`
       (`uncertain`).
     - **`restore` failed:** keep `failed` (`uncertain`).
     - **Outcome persistence failed after hardware write:** keep the last committed `intent` on
       disk, mark recovery state degraded, and block further conflicting writes until reconciled.

### 3. Crash and restart recovery

- **Startup ordering:** Reconciliation runs right after the hidden window registers power-setting
  notifications and receives the initial `GUID_CONSOLE_DISPLAY_STATE` callback (or defaults to `On`
  per ADR 0004 on registration failure/timeout), **before** arming any display policy, and only
  while holding the per-user gate and verified console-session authorization.
- **Idempotent dead-session migration:** Under the per-user gate, startup reconciles own
  `session-<id>.json` plus confirmed-inactive `session-*.json` files (via `WTSEnumerateSessionsW`;
  never touch live foreign-session journals; on WTS failure reconcile only own file with warning).
  Live startup reconciles `session-unknown.json` only if `ProcessIdToSessionId` also failed in this
  run (guarded by the per-user gate). If both destination and source contain entries for the same
  `resource_id` (e.g., crash between destination flush and source deletion), deduplicate by highest
  `generation` while preserving unresolved evidence, flush `session-<current>.json` **first**, then
  delete `session-<old>.json` (and empty dead-session files).
- **Config changed while stopped:** If a monitor is no longer opted in, its quirk was removed, or
  the monitors feature is now disabled, **do not silently re-adopt it as active policy**. Treat its
  entry as **recovery-only**: restore when authorized and safe, or retain as pending recovery-only
  (`relinquished`, no automatic off writes) when lock/display/ownership prohibits waking it.
- **Exhaustive startup matrix (active, non-`relinquished` entries; evaluated top-to-bottom):**
  DDC/CI off is protective; waking an owned monitor while locked or displays-off would re-trigger
  the DisplayPort hot-plug loop. `relinquished` entries are never auto-acted on or re-adopted.

| Startup state | Action | Reason |
|---|---|---|
| `Passive / Yielded` (another active unlocked local session holds the console, or `WTSGetActiveConsoleSessionId() != own_session` / unreadable foreign session) | Stop writing; mark own unresolved entries `relinquished` (leave live foreign journals untouched) | Never fight an active local console or pretend yield was restoration |
| Locked (`WTS_SESSIONSTATE_LOCK`), remote/disconnected, or `GUID_CONSOLE_DISPLAY_STATE == Off` | Semantic read of `0xD6`; if `On` (`1`), remove entry; else if opted-in, **re-adopt** (`operation = "off"`, `generation = persisted + 1`, preserving `confidence`); if opted-out/disabled, retain as recovery-only (`relinquished`) | Keeps protective off state without re-triggering hot-plug loop, falsely adopting an on panel, or re-enabling disabled policy |
| All other states: `Unlocked` (`WTS_SESSIONSTATE_UNLOCK`) or `Unknown` lock on authorized local console with `GUID_CONSOLE_DISPLAY_STATE != Off` (regardless of `GUID_SESSION_USER_PRESENCE`) | Semantic read of `0xD6`; if `On` (`1`), remove entry; else **restore** (`0xD6 = 1`), logging best-effort usability recovery for `presumed`/`uncertain` records | Unlocked/uncertain local console with displays not off resolves fail-safe to usable screens |

Edge cases:

- **Missing, unplugged or renamed monitor:** Match strictly by `resource_id`; if identity is
  ambiguous, log and do not write. Do not filter `EnumDisplayDevicesW` on `DISPLAY_DEVICE_ACTIVE`
  (`EnumDisplayMonitors` may still omit a detached monitor on DP HPD drop). **Never auto-prune
  unresolved records:** log `recovery_device_missing`, record `missing_since_utc` and
  `unseen_startups`, keep pending for `WM_DISPLAYCHANGE` (or move to a bounded non-authorizing
  archive after a retention period without authorizing writes to any reidentified monitor), and
  require an explicit **forget** action to discard unresolved evidence.
- **DDC read failure (`GetVCPFeatureAndVCPFeatureReply` fails):** Never treat as proof of `on` or
  `off`. Under **Restore**, still attempt bounded `SetVCPFeature(..., 0xD6, 1)` (applying Section 2's
  `restore_applied_unverified` policy on write success, or keeping `failed`). Under **Re-adopt**,
  retain `applied` / `presumed` without writing.
- **Corrupt or unsupported journal / failed quarantine:** Never crash and never blindly replay.
  Quarantine a corrupt/unsupported main journal via `MoveFileExW` to
  `session-<id>.json.corrupt-<utc_ts>` (or `.unsupported-v<N>-<utc_ts>`), log `journal_quarantined`
  at `error`, and start empty; then delete any leftover `.tmp` (`orphan_temp_removed`, `warn`). If
  opening, parsing, or quarantining fails, **block all DDC writes** (fail closed).
- **Manual recovery (independent of UI and pipe, #36 / #45):** Toggling the monitor's physical
  power button (or AC power cycle) is an independent **best-effort fallback** (not a guarantee across
  all firmware). v0.1 also ships `powertamer --restore-owned` as an **offline one-shot command**: it
  acquires and holds the **per-user monitor-mutation gate** (not merely `Local\PowerTamer.Core`),
  refusing without changes if a core or another recovery run holds the gate (or session checks fail);
  when acquired, it reconciles inactive `session-*.json` files (including `session-unknown.json` and
  explicitly requested `relinquished` records under its own checks), attempts `0xD6 = 1`, updates
  records, and exits. An explicit `--forget` action discards permanently unrecoverable records.

### 4. Shutdown, sleep, resume and Fast Startup

Aligned with ADR 0004 sections 3 and 9:

- **`WM_QUERYENDSESSION`:** Return `TRUE` promptly; no hardware writes, no journal changes.
- **`WM_ENDSESSION(TRUE)`:** Runs on **every** `WM_ENDSESSION(TRUE)` exit (logoff, reboot, full
  shutdown, Fast Startup), because Win32 `ENDSESSION_LOGOFF` cannot distinguish reboot from full
  shutdown or Fast Startup.
  - **Yield precedence:** Shutdown **never** authorizes a write to a resource yielded to a live
    remote-stream lease (`stream_lease`) or a foreign owner (`Passive / Yielded` / `relinquished`).
    Clearing in-memory leases during shutdown does not prove the streaming host released display
    ownership.
  - **Whole-path `<= 1500 ms` budget & loop-independent wait:** Stop new mutations, bump
    generations to cancel queued writes, dispatch parallel single-attempt `SetVCPFeature(..., 0xD6,
    1)` restores for eligible owned monitors, and wait synchronously on worker completion primitives
    (never depending on the message loop dispatching a completion) up to a **total `<= 1500 ms`
    budget covering the entire cleanup path** — queueing, intent persistence, hardware calls, and
    durable outcome updates. This is the sole bounded exception to "never block `WndProc`". At the
    deadline, stop waiting immediately and keep any unfinished/uncommitted recovery records on disk
    for the next startup (including after Fast Startup); never promise all monitors finish in time.
- **`WM_ENDSESSION(FALSE)`:** Shutdown cancelled; resume normal operation and reconcile.
- **Suspend (`PBT_APMSUSPEND`):** No slow hardware writes; cancel queued writes. Owned records stay
  in the journal across sleep, hibernation, and hybrid sleep.
- **Resume (`PBT_APMRESUMEAUTOMATIC` / `PBT_APMRESUMESUSPEND`):** Reconcile using **fresh**
  post-resume observations (re-queried lock, console session, and display state — never stale
  pre-suspend state): `PBT_APMRESUMEAUTOMATIC` applies Section 3's matrix (never waking while
  locked, remote, or displays-off); `PBT_APMRESUMESUSPEND` restores owned monitors when unlocked on
  the authorized local console with `GUID_CONSOLE_DISPLAY_STATE != Off` (dropping if `0xD6 == 1`),
  covering unlocked sleep/wake with no `WTS_SESSION_UNLOCK` event.
- **Explicit quit (`WM_CLOSE` / tray Quit):** Restore eligible owned monitors with normal bounded
  retries; retain unresolved `failed` records if restore fails or read-back contradicts On.

### 5. Concurrency and blocked native calls

- **Never block `WndProc` (one bounded exception):** DDC/CI calls (`EnumDisplayMonitors`,
  `GetPhysicalMonitorsFromHMONITOR`, `GetVCPFeatureAndVCPFeatureReply`, `SetVCPFeature`,
  `DestroyPhysicalMonitors`) and journal flushes run off the message-loop thread, except the
  loop-independent `<= 1500 ms` wait in `WM_ENDSESSION(TRUE)` (Section 4).
- **Per-monitor serial worker, bounded global concurrency, single journal writer:** At most one
  native DDC call in flight per `resource_id` — **never spawn a second worker for a monitor while a
  call is still in flight**, and never accumulate abandoned threads. Bound global concurrent DDC
  calls across monitors (shared DDC buses). If a native call exceeds a logical timeout, mark
  degraded and reconcile once the call returns or on restart. All journal updates flow through the
  single serialized journal writer behind the per-user gate (Section 2).
- **Pre-call recheck & coalescing:** Each `resource_id` has monotonic `generation: u64` (seeded to
  `persisted_generation + 1`). New intents (`On`, `Off`, `YieldLoss`, `LeaseYield`) increment
  `generation` and coalesce/replace queued intents. **After committing `intent` and immediately
  before calling `SetVCPFeature`**, recheck authorization and `latest_generation`; if superseded,
  cancelled, or yielded during disk persistence, abort before touching hardware and reconcile.
- **Late-completion reconciliation (ADR 0004, section 8):** When an in-flight `SetVCPFeature`
  completes with `generation < latest_generation`, never merely ignore it:
  1. record the real hardware outcome through the journal writer (if outcome persistence fails, keep
     last committed `intent`, report degraded, and block conflicting writes);
  2. compare against `latest_intent` at `latest_generation`;
  3. if `latest_intent` is `On` or `Off` and differs, immediately enqueue a converging write at
     `latest_generation`;
  4. if `latest_intent` is `LeaseYield`, persist the real outcome (keeping ownership for post-lease
     reconciliation) and issue no competing write;
  5. if `latest_intent` is `YieldLoss`, persist `relinquished` if off state may remain, log it
     (never reporting restoration), and issue no competing write.

### 6. Uninstall (#56)

After stopping any running core, the uninstaller acquires the per-user gate and runs `powertamer
--restore-owned`. Uninstall distinguishes **complete** from **incomplete** restoration:

- **Complete:** all owned monitors restored cleanly -> delete `%LOCALAPPDATA%\PowerTamer\` leaving
  no residue.
- **Incomplete:** any monitor could not be restored (missing, contradicting read-back, firmware
  ignoring DDC/CI, or foreign session) -> preserve or export a minimal unresolved-recovery report
  before deleting anything, inform the user what remains and why, and allow explicit discard if the
  user still wants a clean wipe. The physical power button or AC cycle is documented as a
  best-effort fallback, not a guarantee.

### 7. Semantic `0xD6` verification and status

- **Command vs. observed state:** Separate `command_sent` (`1`, `4`, `5`) from observed state. In
  MCCS, `0x05` is a write-only command that may legitimately read back as `0x04`. Verification is
  therefore **semantic per tested model capability**, not blind numeric equality.
- **Proposed per-model quirk capability fields (#18 — proposals to test on hardware, not claims
  about any model):** off command (`4` or `5`), acceptable semantic read-back values, whether
  read-back works while off, settle delay, HPD retention, and whether software DDC wake works.
- **Three verification outcomes:**
  1. **Match:** observed state is in the acceptable semantic set -> `verified` (`confirmed`); for
     restore, removes entry.
  2. **Unavailable:** read-back unsupported or fails -> `applied` (`presumed`, "applied,
     unverified"); for restore, logs `restore_applied_unverified` and finishes without endless retry
     (never labeled `verified`).
  3. **Contradiction:** read-back succeeds with an incompatible state (e.g., restore reads back
     non-On) -> `failed` (`uncertain`), retains unresolved entry and reports failure.
- **Structured log states (v0.1, [ADR 0003](0003-interface-language.md)):** `core.log` emits
  language-neutral state codes (`pending`, `applied`, `verified`, `failed`, `relinquished`,
  `degraded`), `confidence` (`confirmed`, `presumed`, `uncertain`), yield causes (`external_owner`,
  `user_action`, `stream_lease`, `other_session_active`), and recovery outcomes. UI comes later
  (#46).

### Deterministic failure-injection matrix (#36 / #17)

Tested deterministically with fake DDC and journal adapters before hardware integration:

| Case | Expected invariant |
|---|---|
| Crash after durable intent, before hardware write | Recovery recognizes `uncertain` causation; no false `verified` ownership |
| Crash after hardware write, before outcome | Durable intent survives; authorized contextual recovery |
| Intent persistence fails | No hardware write |
| Outcome persistence fails after hardware mutation | Last durable recovery evidence retained; degraded state reported; conflicting writes blocked |
| Unlock during Off | Latest authorized On converges after late Off |
| Lease acquisition during Off | No competing display writes; late outcome preserved for post-lease handoff |
| Ownership/session yield during Off | No unauthorized restore; unresolved `relinquished` evidence retained |
| DDC Off causes HPD loss | No write to another monitor; pending recovery retained |
| Two identical monitors configured differently | Independent instance identity; no index/model fallback |
| Off command 5 followed by valid state 4 | Semantic verification per tested model capability |
| Restore API success, read-back unavailable | Explicit `restore_applied_unverified` outcome; no endless retry |
| Restore API success, read-back contradicts On | Retain unresolved `failed` recovery state |
| Native DDC call blocks | No duplicate in-flight worker or unbounded thread growth |
| Corrupt/unknown journal version or failed quarantine | No blind replay; safe fail-closed degradation (no DDC writes) |
| Interrupted dead-session migration | Idempotent recovery; no lost or duplicate records |
| CLI/core start concurrently or across sessions | Per-user gate excludes concurrent journal/device mutation |
| Feature disabled or monitor opt-out before restart | Recovery-only handling; no silent active policy re-adoption |
| Shutdown deadline with unfinished restore/flush | Bounded `<= 1500 ms` loop-independent wait; durable unresolved record survives |
| Uninstall with inaccessible monitor | Explicit incomplete restoration; unresolved report kept/exported unless user discards |

### Alignment with ADR 0004 section 8

| ADR 0004 section 8 requirement | v0.1 status |
|---|---|
| 1. Policy-layer tagging (`tier_policy`, `hardware_baseline`, `per_process_policy`) | `policy_layer: "tier_policy"` recorded on every entry; other layers deferred (#78) |
| 2. Async convergence (serialization, generations, late-completion reconciliation, yield invalidation, states, delayed mocks) | Satisfied for DDC/CI with single journal writer, pre-call recheck, and 19-case matrix (Sections 2, 5, 7; #36); UI deferred (#46) |
| 3. Ownership, yield & effective power mode overlays | Console-only write guard, per-user gate, `relinquished` vs. `stream_lease` yield satisfied for DDC/CI (Sections 1–2); machine-wide arbitration, Lasso/OEM detection, power mode overlays deferred (#78) |
| 4. Failure isolation & whole-tier rollback | Per-monitor failure isolation satisfied; multi-resource and whole-tier rollback deferred (#78) |
| 5. Startup reconciliation & bounded `WM_ENDSESSION(TRUE)` cleanup | Satisfied with exhaustive startup matrix, fresh-observation resume, and whole-path `<= 1500 ms` loop-independent wait (Sections 3–4) |

### Deferred: to be expanded later

Tracked in **#78**: a later expansion ADR will supersede or extend this minimal version before any
non-monitor persistent mutation lands:

- **CPU and plan mutations, and the GPU module:** exact-value snapshot, verification, and
  conditional restore semantics for Windows power plans, effective power mode overlays
  (`PowerGetEffectiveOverlayScheme`), CPU settings, and NVML/vendor GPU limits (never reusing
  monitor usability-target restoration).
- **Tier overlays and profiles (#59):** separating `hardware_baseline` and `per_process_policy`
  from transient `tier_policy`, and tracking per-field ownership across composable profiles.
- **Multi-resource transactions and whole-tier rollback:** grouping required versus optional
  mutations and defining rollback order when a required compute mutation fails.
- **`powertamer-elevated` writes:** privileged recovery records, caller authentication, and trust
  boundaries between core and helper (ADR 0007, #47).
- **Machine-wide arbitration across sessions:** enforcing single-active-session write rules for
  machine-wide resources (power plans, CPU, GPU) and optional service-level ownership (#45, #49).
- **The full status UI:** exposing per-resource states (`pending`, `applied`, `verified`, `failed`,
  `relinquished`, `degraded`), recovery notices, and forget/clear controls over the named-pipe
  contract (ADR 0006, #46).
- **Detection of other tools as owners beyond v0.1:** reading live Process Lasso configuration
  (#22) and OEM tuning utilities before writing shared settings.

## Rejected

- **In-memory state only (prototype's `weTurnedOff`):** Crash or forced exit after `0xD6 = 5` loses
  recovery evidence and leaves the monitor dark.
- **Windows Registry (`HKCU`) instead of a file:** Harder to replace multi-field records atomically
  with write-through durability, exposed to MSIX virtualization traps, and awkward to quarantine.
- **Restoring blindly at startup:** Waking an owned monitor while locked or displays-off re-triggers
  the DisplayPort hot-plug loop.
- **Writing the journal only after `SetVCPFeature` succeeds:** Leaves a crash window where hardware
  changed with no durable record.
- **Reusing `core.log` as the journal:** Diagnostic logging rotates and degrades silently (#49); the
  recovery journal must fail closed and never rotate away.
- **Using `Local\PowerTamer.Core` alone for `--restore-owned`:** Session-scoped mutexes cannot
  exclude a core running in another session of the same account.
- **Blocking `WndProc` on routine DDC/CI writes:** Freezes message dispatch (prototype's
  `Thread.Sleep` flaw); only `WM_ENDSESSION(TRUE)` gets a bounded `<= 1500 ms` loop-independent wait.

## Consequences

- `docs/spec.md` (Monitors section) links to this ADR.
- #36 implements the per-user gate, single serialized journal writer, atomic replace, per-monitor
  workers with bounded global concurrency and pre-call recheck, startup/resume reconciliation,
  whole-path `<= 1500 ms` `WM_ENDSESSION(TRUE)` wait, offline `--restore-owned` / `--forget`, and
  the 19-case deterministic failure-injection matrix.
- #17 and #18 implement DDC/CI discovery, semantic quirk capability fields, and power control on top
  of this contract.
- Non-monitor persistent mutations wait for the expansion ADR tracked in #78.

## Claims to verify

- **`GetVCPFeatureAndVCPFeatureReply` (`dxva2.dll`) on VCP `0xD6`:** Verify semantic read-back
  (including command `5` reading back `4`, and MCCS `2`/`3`/`4`/`5`) while on and while off, plus
  settle delay.
- **Waking from `0xD6 = 5` vs `0xD6 = 4` and HPD drop:** Verify per model (#18, #75) whether
  `SetVCPFeature(..., 0xD6, 1)` wakes a powered-off monitor and whether `EnumDisplayMonitors` +
  `GetPhysicalMonitorsFromHMONITOR` still reach it when DP HPD drops (`DISPLAY_DEVICE_ACTIVE` is an
  `EnumDisplayDevicesW` flag, not `EnumDisplayMonitors`), plus actual physical button behavior.
- **Monitor device-interface identity (`EnumDisplayDevicesW` with `EDD_GET_DEVICE_INTERFACE_NAME`)
  and clone-mode mapping:** Verify stability across display off/on, sleep/resume, Fast Startup, and
  driver updates (known limits: port changes alter connector `UID`; major driver updates can change
  parent PnP IDs). In clone mode (`GetPhysicalMonitorsFromHMONITOR` returning `n > 1`),
  `PHYSICAL_MONITOR` carries no interface path; verify mapping (e.g., `QueryDisplayConfig` /
  `DisplayConfigGetDeviceInfo`) before acting on multi-monitor `HMONITOR`s.
- **Per-user monitor-mutation gate (`CreateFileW` / `LockFileEx` on
  `%LOCALAPPDATA%\PowerTamer\journal\monitor.lock`):** Verify cross-session mutual exclusion for the
  same account, ACLs, automatic lock release on process crash, and fail-closed behavior.
- **Atomic file replacement (`FlushFileBuffers` + `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING |
  MOVEFILE_WRITE_THROUGH)`):** Verify NTFS durability under failure injection and bounded retry on
  transient `ERROR_SHARING_VIOLATION` (antivirus/indexer scans).
- **Whole-path `WM_ENDSESSION(TRUE)` cleanup budget:** Measure queueing, persistence, parallel
  single-attempt `SetVCPFeature`, and outcome flush during logoff, reboot, shutdown, and Fast
  Startup to confirm `<= 1500 ms` never triggers Windows' blocked-shutdown screen.
- **Cross-session WTS visibility (`WTSEnumerateSessionsW`, `WTSGetActiveConsoleSessionId`,
  `WTSQuerySessionInformationW`):** Verify non-elevated behaviour against foreign sessions (where
  `WTSSessionInfoEx` commonly returns `ERROR_ACCESS_DENIED`), confirming fail-closed resolution to
  `Passive / Yielded`.

## Open questions (for the owner)

None.
