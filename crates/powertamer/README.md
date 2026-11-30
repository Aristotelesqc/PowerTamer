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
- Panic diagnostics: a startup panic hook logs a `panic` event (with message and location) and
  flushes before aborting in release builds (`panic = "abort"`), while `wnd_proc` catches
  unwinding panics in non-abort builds, flushes, and exits with a non-zero code.

### Not included yet

- Tier engine (`Active` / `Away` / `Drowsy`) and adaptive sampling.
- Keep-awake (`PowerCreateRequest`) and the tray icon (`Shell_NotifyIcon`), which require
  localized strings.
- System mutations (DDC/CI monitor power, power plans, CPU/GPU tuning) and the mutation journal.

This slice makes no changes to the machine.

## CLI options

- `--version`: print the package version and exit.
- `--log-dir <path>`: override the default log directory (useful for tests and diagnostics).

## Diagnostic log

### Location

By default, logs are written under `%LOCALAPPDATA%\PowerTamer\logs\core.log`, resolved via
`SHGetKnownFolderPath(FOLDERID_LocalAppData)`.

Active log rotation keeps `core.log` plus up to three rotated archives (`core.1.log` through
`core.3.log`) at 1 MiB per file (about 4 MiB total).

### Format

Each line is a JSON object (JSON Lines) with:

- `ts`: UTC timestamp in RFC 3339 with milliseconds (from `GetSystemTimePreciseAsFileTime`).
- `level`: `"info"`, `"warn"`, or `"error"`.
- `event`: `snake_case` diagnostic event code (no user-facing sentences).
- `run`: 16-character hex correlation ID unique to the process run.
- Additional typed event fields (for example `kind`, `state`, `source`, `session_id`, `changed`).
