# `powertamer`

Always-on core process for PowerTamer.

## Current slice

This initial slice implements the core process lifecycle only:

- Single-instance guard per Windows session via the named mutex `Local\PowerTamer.Core`.
- Hidden top-level window (never shown, not `HWND_MESSAGE`) listening for Windows lifecycle
  notifications: session lock/unlock, console/remote connect/disconnect, logon/logoff, console
  display state, AC/DC power source, user presence, suspend/resume, `TaskbarCreated`, and
  `WM_QUERYENDSESSION` / `WM_ENDSESSION`.
- Pure translation from Win32 message payloads into typed `Observation` values and last-known
  input tracking.
- Bounded rotating JSON Lines diagnostic logging.
- Clean exit on `WM_CLOSE`, `WM_DESTROY`, and `WM_ENDSESSION`.
- Panic diagnostics: a startup panic hook logs a `panic` event (with a capped message and
  basename-only `file:line` location) and flushes before aborting in release builds
  (`panic = "abort"`), while `wnd_proc` catches unwinding panics in non-abort builds, flushes, and
  exits with a non-zero code.

### Not included yet

- Tier engine (`Active` / `Away` / `Drowsy`) and adaptive sampling.
- Keep-awake (`PowerCreateRequest`) and the tray icon (`Shell_NotifyIcon`), which require
  localized strings.
- System mutations (DDC/CI monitor power, power plans, CPU/GPU tuning) and the mutation journal.

This slice makes no changes to the machine.

## CLI options

- `--version`: print the package version and exit.
- `--log-dir <path>`: override the default base log directory (logs still use
  `session-<id>\core.log` inside `<path>`; useful for tests and diagnostics).

## Diagnostic log

### Location

By default, logs are written under `%LOCALAPPDATA%\PowerTamer\logs\session-<id>\core.log`,
resolved via `SHGetKnownFolderPath(FOLDERID_LocalAppData)` and `ProcessIdToSessionId` (or
`session-unknown` if the session ID cannot be queried).

Only the session's `Local\PowerTamer.Core` mutex owner writes to or rotates `core.log`, keeping
`core.log` plus up to three rotated archives (`core.1.log` through `core.3.log`) at 1 MiB per
file (about 4 MiB total). A duplicate instance truncates `duplicate.log` in the same session
folder and writes a single `already_running` line without rotating.

If rotation repeatedly fails, writing stops at a hard ceiling of 2 MiB (twice the 1 MiB file
limit). When the diagnostic log is unavailable (at startup or on write/ceiling failures), the
core keeps running in degraded mode, counts dropped lines, and emits a `log_degraded` warning with
`dropped_lines` once writing works again.

### Format

Each line is a JSON object (JSON Lines) with:

- `schema`: integer log format version (`1`).
- `ts`: UTC timestamp in RFC 3339 with milliseconds (from `GetSystemTimePreciseAsFileTime`).
- `level`: `"info"`, `"warn"`, or `"error"`.
- `event`: `snake_case` diagnostic event code (no user-facing sentences).
- `run`: 16-character hex correlation ID unique to the process run.
- `seq`: per-run monotonic sequence number starting at `1`.
- Additional typed event fields (for example `kind`, `state`, `source`, `session_id`, `changed`,
  `dropped_lines`).
