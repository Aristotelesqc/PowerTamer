# ADR 0005: System mutation ownership, journal and crash recovery

- Status: accepted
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

*Amended by [ADR 0011](0011-monitor-capabilities.md#supersedes) (accepted 2026-12-03; takes
effect when its replacement ships): once implemented, it retires the model data in Context, the
model-based hard-off and DPMS exceptions in section 1, and quirk removal as the section 3
recovery-only trigger, and replaces the section 7 model fields and corresponding matrix,
implementation and hardware verification clauses with per-instance evidence. Until that
replacement ships, the v0.1 model-quirk guards stand; the journal remains authoritative for
recovery.*

*Partially superseded by [ADR 0016](0016-persistent-mutations.md) (2026-12-05), §4: with
unresolved recovery, uninstall keeps the minimum local recovery store by default instead of
deleting `%LOCALAPPDATA%\PowerTamer\`; explicit discard stays available. Section 6's three
outcomes, `--restore-owned` and the v0.1 monitor journal (schema 1) stand.*

*Partially superseded by [ADR 0030](0030-monitor-layout-write.md#6-normative-interactive-exception-to-adr-0016-and-adr-0005--adr-0011)
(2026-12-16, scoped interactive exception): a user-confirmed, position-only Windows desktop layout
edit from the Monitors page (`DISPLAYCONFIG_SOURCE_MODE.position` only) creates no monitor restore
ownership or journal entry; no automatic, scheduled, profile-, or tier-driven operation and no
non-position setting may use this exception. All existing monitor recovery records, fences, and
strict recovery admission/dispatch priority over layout writes remain in force.*


*Extended and partially superseded by [ADR 0035](0035-command-line-client.md) (2026-12-19): §4's
explicit quit runs one quit routine shared by the tray, `WM_CLOSE`,
`core.quit` and the updater, which reports its restoration outcome and, with `require_clean` (or
the updater's in-process `require_swap_safe` level), may refuse to exit and keep running. A joined
plain quit still exits and keeps unresolved records. The command names `powertamer --restore-owned`
and `powertamer --forget` in §§2, 3 and 6 are superseded by `pwrtmr restore-owned` and `pwrtmr forget` with
unchanged behavior (decision 1A); the uninstaller runs `pwrtmr restore-owned` after the installer
hook has ended the core and before it takes the exclusive `update.lock` (ADR 0035 §5). Every other
rule stands.*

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
- **Pre-write checks (Principle 2):** Guards for restoring an existing record are distinct from
  guards for issuing a new protective Off:
  1. **shared authorization guards (both restore and new Off):** this session holds the physical
     console (`WTSGetActiveConsoleSessionId() == own_session`, locked or unlocked — automatic DDC
     writes come **only** from the console-holding session, failing closed if unknown); the per-user
     monitor-mutation gate (Section 2) is held and the journal is healthy; the target is resolved
     by unambiguous `resource_id` or by the restore-only exception in Section 3; and the monitor
     is not yielded to a live remote-stream lease or a foreign owner (`relinquished`).
  2. **additional guards for a new protective Off only:** the monitor is opted in; ADR 0004 control
     state is not `Disabled`, `Paused`, or `Manual override`; and off command `5` with HPD loss and
     no verified software wake path is refused by default unless a separately validated model quirk
     (#18) permits it. Opt-out, `Paused`, and `Disabled` block new Off writes, **never** the
     authorized cleanup/restore they require (`docs/spec.md`, Principle 9).
  3. **hardware pre-check (`GetVCPFeatureAndVCPFeatureReply`, `dxva2.dll`):**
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
- **Relinquishing is not restoring (permanent yield):** Reserved strictly for real ownership loss —
  `external_owner`, `user_action` (scoped to `resource_id` after confirming `0xD6 == 1` or verified
  reactivation, never a bare global `WM_DISPLAYCHANGE`), or `Passive / Yielded`:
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
- **Per-user monitor-mutation and recovery gate (same-account only):** `Local\PowerTamer.Core` is
  session-scoped and cannot prove no core runs in another session of the same account. v0.1 uses a
  per-user gate (proposed for #36 to verify: an exclusive lock on
  `%LOCALAPPDATA%\PowerTamer\journal\monitor.lock` via `CreateFileW` / `LockFileEx`, shared across
  sessions of the **same account only** and released by Windows on crash):
  - **single transaction owner & lock lifetime:** one process owns a given recovery or mutation
    transaction and holds the gate continuously through all DDC writes and durable updates (never
    recursive acquisition across parent and child processes). Never delete or recreate `monitor.lock`
    while a live handle may protect it;
  - fails closed (no DDC writes, no journal updates) when unacquired or when ownership/session state
    is unknown; serializes `session-unknown.json`; never touches a live foreign session's journal;
  - **residual cross-user handoff limit:** this gate is **not** machine-wide DDC mutual exclusion
    (different Windows accounts have separate `%LOCALAPPDATA%` directories). An in-flight native DDC
    call started by User A can finish after Fast User Switching hands the console to User B. #36 and
    #17 must test this delayed-completion handoff; if it shows an unsafe overlap, resolve it with a
    minimal cross-user exclusion or disable automatic writes in that scenario (full machine-wide
    arbitration remains in #78).
- **Single serialized journal writer:** Within a process, one writer (actor or mutex) owns the
  in-memory entry map and serializes all writes, `FlushFileBuffers` (`File::sync_all()`), and
  `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` replacements of
  `session-<id>.json.tmp -> session-<id>.json`. Per-monitor workers never touch the file directly.
- **Schema (`"schema_version": 1`):** Each entry in `"entries"` holds:
  - `record_id`: stable unique mutation/lineage ID generated when an off mutation starts and
    preserved across updates and migrations;
  - `resource_id`: device-interface path from `EnumDisplayDevicesW(...,
    EDD_GET_DEVICE_INTERFACE_NAME)` (never a display index or `\\.\DISPLAYn` alone; #17);
  - `kind`: `"monitor_ddc_power"`; `policy_layer`: `"tier_policy"`;
  - `operation`: `"off"` | `"restore"`; `command_sent`: VCP `0xD6` command (`1`, `4`, or `5`);
  - `value_before` (`u32` or `null`, pre-write evidence) and `observed_state` (`u32` or `null`, last
    read-back);
  - `phase`: `"intent"` | `"applied"` | `"verified"` | `"failed"` | `"recovery_only"` |
    `"restore_unverified"` | `"relinquished"`;
  - `confidence`: `"confirmed"` | `"presumed"` | `"uncertain"`;
  - `generation`: monotonic `u64` per `record_id` lineage (seeded on startup to
    `persisted_generation + 1`, or `1` if none);
  - `updated_at_utc` (UTC RFC 3339), `missing_since_utc` (`null` or UTC RFC 3339), and
    `unseen_startups` (`u32`, default `0`).
  - *Amended by [ADR 0012](0012-connector-scoped-monitor-recovery.md#1-connection-evidence-in-the-journal)
    (2026-12-04):* adds an optional `connection` object (`adapter_path`, `target_id`,
    `output_technology`, `edid_model`, optional `edid_serial_numeric`, `edid_serial_text`) to
    schema version 1 entries; omitted or `null` decodes as absent.
- **Write-ahead sequence (intent -> recheck -> hardware write -> outcome):**
  1. Persist `record_id`, `operation`, `command_sent`, `phase = "intent"`, `confidence = "uncertain"`
     durably **before** `SetVCPFeature` (preserving `record_id` and `value_before` during restore —
     never losing prior evidence). Persistence failure aborts with no hardware write.
  2. Recheck authorization and `generation` immediately before calling `SetVCPFeature` (Section 5).
  3. Execute `SetVCPFeature` (`dxva2.dll`) on the monitor's worker (bounded retries per #17).
  4. Verify semantically (Section 7) and persist outcome durably:
     - **`off` succeeded:** semantic match -> `verified` (`confirmed`); read-back unavailable ->
       `applied` (`presumed`); contradiction -> `failed` (`uncertain`), retained.
     - **`restore` (`0xD6 = 1`) succeeded:** semantic match (`On`) -> remove entry; **read-back
       unavailable** -> log `restore_applied_unverified` and retain a minimal non-authorizing
       `phase = "restore_unverified"` (`presumed`) record with no endless retry (resolved and
       removed on a later reliable `On` observation, or explicit `--forget`); **contradiction** ->
       keep unresolved (`phase = "failed"`, `confidence = "uncertain"`) and report failure.
     - **`off` failed:** read-back confirms `On` (`1`) -> remove entry; else keep `failed`
       (`uncertain`).
     - **`restore` failed:** keep `failed` (`uncertain`).
     - **Outcome persistence failed after hardware write:** keep the last committed `intent` on
       disk, mark recovery state degraded, and block further conflicting writes until reconciled.

### 3. Crash and restart recovery

*Partially superseded by [ADR 0019](0019-monitor-loss-at-return.md#decision) (2026-12-07):*
For the authorized local-console startup row, the missing-monitor and exact-instance DDC-read
edge cases, §4 resume, and the HPD-loss and unverified-restore matrix rows, exact active-path
return after a recorded disappearance can retire that Off lineage as `resolved_by_active_path`
without a DDC write or numeric `observed` value. Genuine semantic On reads still use
`verified_on`. The locked/remote/displays-Off rules, session and ownership guards, and ADR 0012
connector verification still apply. Track `restore_unverified` disappearance independently of
write eligibility. It remains non-authorizing, and a new Off cannot replace unresolved evidence.

- **Startup ordering:** Reconciliation runs right after the hidden window registers power-setting
  notifications and receives the initial `GUID_CONSOLE_DISPLAY_STATE` callback (or defaults to `On`
  per ADR 0004 on registration failure/timeout), **before** arming any display policy, and only
  while holding the per-user gate and verified console-session authorization.
- **Idempotent dead-session migration (by lineage):** Under the per-user gate, startup reconciles
  own `session-<id>.json` plus confirmed-inactive `session-*.json` files (via
  `WTSEnumerateSessionsW`; never touch live foreign journals; on WTS failure reconcile only own file
  with warning; reconcile `session-unknown.json` only if `ProcessIdToSessionId` also failed).
  Compare `generation` **only within the same `record_id` lineage**:
  - **same `record_id`** (interrupted migration between destination flush and source delete):
    deduplicate by highest `generation`, flush `session-<current>.json` **first**, then delete
    `session-<old>.json`;
  - **distinct `record_id` for the same `resource_id`** (independent histories): never discard one
    solely for a smaller generation or timestamp; retain unresolved evidence and reconcile
    conservatively under verified identity and authorization.
- **Recovery-only pending vs. `relinquished`:** When a monitor is opted out, its quirk is removed,
  or the monitors feature is `Disabled` or `Paused`, do **not** re-adopt it as active policy and do
  **not** mark it `relinquished`: use **`recovery_only`**. `recovery_only` retains the restore
  obligation when waking is temporarily inappropriate (locked or displays-off), permits a later
  authorized automatic restore, and never permits a new automatic Off (transitioning to
  `relinquished` only if ownership is actually lost). `relinquished` and `restore_unverified` never
  authorize automatic writes (a later reliable `On` observation resolves `restore_unverified`).
- **Exhaustive startup matrix (active and `recovery_only` entries; evaluated top-to-bottom):**
  DDC/CI off is protective; waking a monitor while locked or displays-off would re-trigger the
  DisplayPort hot-plug loop.

| Startup state | Action | Reason |
|---|---|---|
| `Passive / Yielded` (another active unlocked local session holds the console, or `WTSGetActiveConsoleSessionId() != own_session` / unreadable foreign session) | Stop writing; mark own unresolved entries `relinquished` (leave live foreign journals untouched) | Real ownership loss; never fight an active console or pretend yield was restoration |
| Locked (`WTS_SESSIONSTATE_LOCK`), remote/disconnected, or `GUID_CONSOLE_DISPLAY_STATE == Off` | Semantic read of `0xD6`; if `On` (`1`), remove entry; else if opted-in and enabled, **re-adopt** (`operation = "off"`, `generation = persisted + 1`, preserving `record_id` and `confidence`); if opted-out/disabled/paused, retain **`recovery_only`** | Keeps protective off state without re-triggering hot-plug loop, re-enabling disabled policy, or losing the later restore obligation |
| All other states: `Unlocked` (`WTS_SESSIONSTATE_UNLOCK`) or `Unknown` lock on authorized local console with `GUID_CONSOLE_DISPLAY_STATE != Off` (regardless of `GUID_SESSION_USER_PRESENCE`) | Semantic read of `0xD6`; if `On` (`1`), remove entry; else **restore** (`0xD6 = 1`), logging best-effort usability recovery for `presumed`/`uncertain` records | Unlocked/uncertain local console with displays not off restores active and `recovery_only` monitors to usable screens |

Edge cases:

- **Missing, unplugged or renamed monitor:** Match strictly by `resource_id` except for the core
  restore-only exception below. If an exact identity is ambiguous, log and do not write.
  Do not filter `EnumDisplayDevicesW` on `DISPLAY_DEVICE_ACTIVE`
  (`EnumDisplayMonitors` may still omit a detached monitor on DP HPD drop). **Never auto-prune
  unresolved records:** log `recovery_device_missing`, record `missing_since_utc` and
  `unseen_startups`, keep pending for `WM_DISPLAYCHANGE` (or move to a bounded non-authorizing
  archive after a retention period without authorizing writes to any reidentified monitor), and
  require an explicit **forget** action to discard unresolved evidence.
- **Core restore-only exception for a missing exact identity:** *(Superseded on 2026-12-04 by
  [ADR 0012](0012-connector-scoped-monitor-recovery.md#2-restore-when-the-exact-instance-is-missing):
  replaces the loose same-model candidate rule below — and resolves the earlier ADR 0011
  expectation in the paragraph below, per ADR 0011 §4 — with connector-scoped recovery on the
  recorded `adapter_path` and `target_id` with matching `edid_model`, non-contradicting EDID
  serials, single live `HMONITOR`, pre-write non-On read, and same-model multi-instance veto.
  Exact-instance Off, configuration, ownership, learned trust, offline `--restore-owned`, and
  the rest of ADR 0005 stand.)* An authorizing owned restore record
  can permit an On write to a single same-model candidate on an output with exactly one physical
  monitor and no conflicting child. Require complete native enumeration and revalidate the
  candidate at open. Veto the fallback if configuration is unavailable, if the candidate appears
  under another configured identity (including an opted-out one) or in the journal, or if another
  instance of the same model is configured or journaled.
  A pre-write power read must show a value other than On. An already-On candidate is ambiguous
  (`fallback_ambiguous`). An unavailable pre-write read also prevents the write. Resolve the
  record only after the successful On write reads back On on the same handle. If proof is
  missing, report incomplete and retain the recovery evidence. Candidate observations apply only
  to the candidate.
  A previously unseen replacement of the same model can still pass these checks. This is a
  v0.1 stopgap available to every opted-in monitor for recovery after PowerTamer turns it off.
  ADR 0011's per-instance recovery evidence is intended to supersede it. Off, configuration,
  ownership, and learned trust stay bound to exact instance identity.
- **DDC read failure on the exact instance (`GetVCPFeatureAndVCPFeatureReply` fails):** Never treat
  as proof of `on` or `off`. Under **Restore**, still attempt bounded
  `SetVCPFeature(..., 0xD6, 1)` (applying Section 2's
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
  records, and exits. The offline command requires exact identity. A missing exact identity
  returns `incomplete` (exit code `4`) and retains the record, even if a same-model device is
  present. An explicit `--forget` action discards permanently unrecoverable records.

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

After stopping any running core, the uninstaller invokes `powertamer --restore-owned` — which alone
acquires and holds the per-user gate through all DDC writes and durable updates, then releases it on
exit (no recursive gate acquisition; `monitor.lock` is never deleted while held). Uninstall
uses the command's exact-identity rule. A same-model candidate cannot clear an incomplete
result when the exact device is missing. Uninstall distinguishes three outcomes before
deleting `%LOCALAPPDATA%\PowerTamer\`:

- **Verified complete:** every owned monitor verified `On` -> delete `%LOCALAPPDATA%\PowerTamer\`
  leaving no residue.
- **Restored, unverified:** every restore call succeeded, but one or more ended `restore_unverified`
  (read-back unavailable) -> report **"restored, unverified"** (never "verified"), let the user
  preserve/export the minimal unverified report or explicitly discard it and wipe user data.
- **Incomplete:** any monitor failed, contradicted `On`, was missing, or belonged to a foreign
  session -> preserve or export a minimal unresolved-recovery report before deleting anything, tell
  the user what remains and why, and allow explicit discard. The physical power button or AC cycle
  is documented as a best-effort fallback, not a guarantee.

### 7. Semantic `0xD6` verification and status

- **Command vs. observed state:** Separate `command_sent` (`1`, `4`, `5`) from observed state. In
  MCCS, `0x05` is a write-only command that may legitimately read back as `0x04`. Verification is
  therefore **semantic per tested model capability**, not blind numeric equality.
- **Proposed per-model quirk capability fields (#18 — proposals to test on hardware, not claims
  about any model):** off command (`4` or `5`), acceptable semantic read-back values, whether
  read-back works while off, settle delay, HPD retention, and whether software DDC wake works.
- **Three verification outcomes for exact-identity writes:** The restore-only exception in
  Section 3 requires its own non-On to On transition and retains the recovery record without it.
  1. **Match:** observed state is in the acceptable semantic set -> `verified` (`confirmed`); for
     restore, removes entry.
  2. **Unavailable:** read-back unsupported or fails -> `applied` (`presumed`, "applied,
     unverified"); for restore, logs `restore_applied_unverified` and persists non-authorizing
     `restore_unverified` with no endless retry (resolved on a later reliable `On` observation; never
     labeled `verified`).
  3. **Contradiction:** read-back succeeds with an incompatible state (e.g., restore reads back
     non-On) -> `failed` (`uncertain`), retains unresolved entry and reports failure.
- **Structured log states (v0.1, [ADR 0003](0003-interface-language.md)):** `core.log` emits
  language-neutral state codes (`pending`, `applied`, `verified`, `failed`, `recovery_only`,
  `restore_unverified`, `relinquished`, `degraded`), `confidence` (`confirmed`, `presumed`,
  `uncertain`), yield causes (`external_owner`, `user_action`, `stream_lease`,
  `other_session_active`), and recovery outcomes. UI comes later (#46).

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
| DDC Off causes HPD loss | Keep pending recovery unless the exact instance or the restore-only exception verifies the wake |
| Two identical monitors configured differently | Independent instance identity; known same-model instances veto the restore-only exception |
| Off command 5 followed by valid state 4 | Semantic verification per tested model capability |
| Exact restore API success, read-back unavailable | Minimal non-authorizing `restore_unverified` durable record retained; no endless retry; resolved by later reliable `On` |
| Exact restore API success, read-back contradicts On | Retain unresolved `failed` recovery state |
| Same-model restore candidate is already On or the transition is unverified | Report incomplete and retain the owned record |
| Native DDC call blocks | No duplicate in-flight worker or unbounded thread growth |
| Corrupt/unknown journal version or failed quarantine | No blind replay; safe fail-closed degradation (no DDC writes) |
| Interrupted single-record migration (same `record_id`) | Idempotent deduplication by generation within lineage; no lost or duplicate writes |
| Two independent histories for same monitor with inverted generations (distinct `record_id`) | Generations not compared across lineages; unresolved evidence retained and reconciled conservatively |
| CLI/core start concurrently or across sessions (same account) | Per-user gate excludes concurrent journal/device mutation; single transaction owner |
| Cross-user Fast User Switching handoff with delayed native completion | Residual race tested; if unsafe overlap occurs, add minimal cross-user exclusion or disable automatic writes there |
| Feature/monitor disabled while stopped, restart locked/displays-off, then return to authorized local console | Retains `recovery_only` while unsuitable; restores automatically once authorized without re-enabling management or manual CLI |
| Shutdown deadline with unfinished restore/flush | Bounded `<= 1500 ms` loop-independent wait; durable unresolved record survives |
| Uninstall with unverified or inaccessible monitor | Reports "restored, unverified" or incomplete; preserves/exports report unless user discards |

### Alignment with ADR 0004 section 8

| ADR 0004 section 8 requirement | v0.1 status |
|---|---|
| 1. Policy-layer tagging (`tier_policy`, `hardware_baseline`, `per_process_policy`) | `policy_layer: "tier_policy"` recorded on every entry; other layers deferred (#78) |
| 2. Async convergence (serialization, generations, late-completion reconciliation, yield invalidation, states, delayed mocks) | Satisfied for DDC/CI with single journal writer, pre-call recheck, and 21-case matrix (Sections 2, 5, 7; #36); UI deferred (#46) |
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
  the 21-case deterministic failure-injection matrix.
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
  `%LOCALAPPDATA%\PowerTamer\journal\monitor.lock`):** Verify same-account cross-session exclusion,
  ACLs, automatic release on crash, fail-closed behavior, and whether delayed native DDC completions
  during cross-user Fast User Switching create an unsafe overlap.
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
