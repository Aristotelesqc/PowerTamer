# `powertamer`

Always-on core process for PowerTamer.

## Current slice (v0.1 monitors)

This slice builds on the core lifecycle window and adds headless v0.1 DDC/CI monitor management
and write-ahead crash recovery (ADR 0005), replacing `prototypes/pa278qv-guard/`:

- **Singleton & hidden window:** Per-session `Local\PowerTamer.Core` mutex and hidden top-level
  window (`WS_EX_TOOLWINDOW`, never `HWND_MESSAGE`) listening for lock/unlock, console/remote
  connect/disconnect, display power state, AC/DC power source, user presence, suspend/resume,
  `WM_DISPLAYCHANGE`, `TaskbarCreated`, and two-phase `WM_QUERYENDSESSION` / `WM_ENDSESSION`.
- **Runtime discovery & instance identity:** Enumerates displays via `EnumDisplayMonitors`,
  `EnumDisplayDevicesW(..., EDD_GET_DEVICE_INTERFACE_NAME)` (without filtering on
  `DISPLAY_DEVICE_ACTIVE`), and `GetPhysicalMonitorsFromHMONITOR`. Separate identical monitors
  keep distinct `resource_id`s; clone-mode / multi-monitor `HMONITOR`s with unverified mapping are
  reported as ambiguous and skipped.
- **Data-driven quirks table:** Embedded table keyed by EDID model ID (`AUS2700` from reference-PC
  measured evidence: `0xD6 = 5` protective off before Windows' display timeout, `0xD6 = 1` wake,
  10 s lead time; unknown read-back and HPD retention fields remain marked unknown). Monitors not
  matching a protective quirk are left untouched.
- **Protective policy & one-shot timers:**
  - On session lock: reads `GUID_VIDEO_CONSOLE_LOCK_TIMEOUT` (falling back to
    `GUID_VIDEO_POWERDOWN_TIMEOUT` only when `0`) for the active AC/DC source and arms a single
    one-shot `SetTimer` deadline at `timeout - lead_time` (or `max(1, timeout / 2)` for short
    timeouts). Distinguishes `"never"` (`0`) from unreadable values.
  - On `GUID_CONSOLE_DISPLAY_STATE == Off`: turns managed monitors off (`0xD6 = 5`).
  - On `GUID_CONSOLE_DISPLAY_STATE == On` or session unlock: restores owned monitors (`0xD6 = 1`),
    respecting per-instance `wake_at_lock_screen` when locked. A missing restore gets one-shot
    follow-ups at approximately +2 s, +5 s, and +15 s after retry exhaustion. A newer intent,
    session lock, lock deadline, display Off, or shutdown cancels them. `WM_DISPLAYCHANGE` can
    still trigger a restore.
  - On `PBT_APMSUSPEND`: cancels queued writes and keeps journal entries on disk; on
    `PBT_APMRESUMEAUTOMATIC` / `PBT_APMRESUMESUSPEND`: reconciles using fresh post-resume WTS and
    display observations.
  - On `WM_ENDSESSION(TRUE)`: runs a bounded synchronous `<= 1500 ms` loop-independent restore
    budget across eligible owned monitors, preserving any unfinished records for startup recovery.
- **Write-ahead journal, gate & serial workers:**
  - Per-user lock-file gate (`monitor.lock` via `CreateFileW` / `LockFileEx`), held continuously
    across writes and journal updates, failing closed if unavailable.
  - Single serialized journal writer performing atomic replace (`sync_all` + `MoveFileExW` with
    `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`).
  - One serial worker per `resource_id`, bounded global DDC concurrency (`2`), monotonic
    generations, pre-call recheck immediately before `SetVCPFeature`, late-completion convergence,
    and semantic `0xD6` verification (`verified`/`confirmed`, `applied`/`presumed`, `failed`/`uncertain`,
    `recovery_only`, `restore_unverified`, `relinquished`).
  - Startup reconciliation runs after initial `GUID_CONSOLE_DISPLAY_STATE` (or a 1 s fallback),
    migrating confirmed-inactive foreign journals by `record_id` lineage before arming policy.
  - Restore workers check the exact interface first. If it is missing, an On write can use the
    only same-model output with one physical monitor and a matching child, including inactive
    children. A competing child interface makes the physical handle ambiguous. The matched child
    must be unknown to configuration and the journal, and the record must have no other known
    same-model instance. Off requires the exact interface.

### Not included yet

- Tier engine (`Active` / `Away` / `Drowsy`) and adaptive CPU load sampling (#13).
- Remote-stream leases (`stream_lease`, #75): an internal `display_yield` hook is wired into the
  worker pool (`set_display_yield`) so leases can plug in cleanly later without changing the
  mutation engine.
- Keep-awake (`PowerCreateRequest`, #12), tray icon (`Shell_NotifyIcon`, #14), and settings UI (#46).
- Per-monitor configurable idle timeouts (#19) and CPU/GPU mutations (#78).

## CLI options

All CLI output uses language-neutral `key=value` codes and data (ADR 0003).

- `--version`: print the package version and exit.
- `--log-dir <path>`: override the base log directory (logs use `session-<id>\core.log` inside
  `<path>`).
- `--journal-dir <path>`: override the journal directory (contains `session-<id>.json` and
  `monitor.lock`).
- `--list-monitors`: enumerate monitors at runtime and print `resource_id`, `resource_hash`,
  `display`, `model`, `managed`, `state_flags`, and `physical_count` (plus any `ambiguous` outputs).
- `--restore-owned`: offline one-shot recovery. Refuses without changes if `Local\PowerTamer.Core`
  or `monitor.lock` is held or if the session does not hold the physical console. Otherwise
  acquires `monitor.lock`, reconciles inactive journals, attempts `0xD6 = 1`, and exits with `0`
  (`verified_complete`), `3` (`restored_unverified`), `4` (`incomplete`), or `5` (`refused`).
  The command and the uninstall recovery flow require the exact monitor identity. If that
  identity is missing, recovery is incomplete and keeps the record even if Windows lists a
  same-model device.
- `--forget <record_id|all>`: offline command (requires stopped core and `monitor.lock`) that
  discards permanently unrecoverable journal records.

## Journal and diagnostic log locations

### Mutation journal

- Default directory: `%LOCALAPPDATA%\PowerTamer\journal\` (via `SHGetKnownFolderPath(FOLDERID_LocalAppData)`).
- Per-session file: `session-<id>.json` (or `session-unknown.json` when `ProcessIdToSessionId`
  fails), with `{"schema_version":1,"entries":[]}` while active and removed on clean exit when
  empty.
- Per-user lock file: `monitor.lock`.
- New Off records can hold optional `connection` evidence with the adapter device interface
  path, adapter-relative target ID, output technology, EDID model, and optional serial
  corroboration. Records without this evidence can only be restored by exact identity.
- Corrupt or unsupported journals are quarantined to `session-<id>.json.corrupt-<utc>` or
  `.unsupported-v<N>-<utc>` and never blindly replayed; if opening, parsing, quarantining, or
  updating fails, all DDC writes are blocked (fail closed).

### Diagnostic log

- Default location: `%LOCALAPPDATA%\PowerTamer\logs\session-<id>\core.log` (`1 MiB` x `4` files
  rotating JSON Lines, `schema: 1`, `snake_case` event codes). Non-owner instances log
  `already_running` to `duplicate.log`.
- `ddc_restore_attempt` identifies the write path as `exact` or `connector`.
  `ddc_restore_fallback_connector_match` records the selected output, child hash, state flags,
  physical count, and `same_physical_unit_verified: false`.
  `ddc_restore_fallback_rejected` logs why the candidate was ineligible, including
  `fallback_ambiguous` if it was already On. An On write with a non-On reading before and an On
  reading afterward logs `verified_fallback_transition` for the candidate. If the transition
  cannot be verified, the journal keeps the recovery evidence. Timed follow-ups use the exact
  instance.
  `ddc_restore_missing_snapshot` lists the outputs and their children's model IDs, hashes,
  and state flags on each missing attempt. Snapshot lines are capped at 8 KiB and flag
  truncation.
