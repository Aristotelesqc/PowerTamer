# `powertamer`

`powertamer.exe` is PowerTamer's core: the always-on background process that runs in each
Windows user session. It owns PowerTamer's settings, authorization and system actions. It shows the
notification-area icon, holds the keep-awake request, protects opted-in monitors over DDC/CI,
keeps a recovery journal, serves the main window (`powertamer-ui.exe`, in
[`apps/ui/`](../../apps/ui/README.md)) over a local named pipe, and provides the command line
described below. It replaces the [PA278QV guard prototype](../../prototypes/pa278qv-guard/README.md).

## Core features

Its base is the hidden lifecycle window, the headless v0.1 DDC/CI monitor management and
write-ahead crash recovery ([ADR 0005](../../docs/adr/0005-mutation-journal.md)):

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
  - On display On, session unlock, or user presence when the display and lock state permit waking,
    attempts to restore owned monitors, respecting per-instance `wake_at_lock_screen` when locked.
    A missing restore gets one-shot follow-ups at approximately +2 s, +5 s, and +15 s after retry
    exhaustion. The log includes the result and error code of each follow-up DDC read. A newer
    intent, session lock, lock deadline, display Off, or shutdown cancels the follow-ups.
    `WM_DISPLAYCHANGE` can resolve a returning monitor or trigger a pending restore.
  - When another session takes the console (Remote Desktop, another Windows user) or Windows cannot
    say who holds it: stops all monitor writes and marks owned records `relinquished`. Protection
    comes back once this session is verified to hold the console again, asked at each console event,
    on resume and, while the console counts as lost, at lock and unlock. A monitor with a
    `relinquished` record stays blocked until `--restore-owned` or `--forget`.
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
  - Restore workers check the exact interface first. If it is missing, owned recovery can use
    one unambiguous same-model candidate on the recorded connector, subject to the evidence and
    readback requirements in [ADR 0012](../../docs/adr/0012-connector-scoped-monitor-recovery.md).
    Off requires the exact interface.

### General and Keep-awake settings

| Section | Saved settings and live behavior |
| --- | --- |
| General | `general.json` stores `General.locale` and the main window's theme (`General.theme`). The core reports `locale_scope: "all_surfaces"`. At startup and immediately after a patch, the locale applies to the main window, tray menu and tooltip, and the Keep-awake reason shown by `powercfg /requests`. The `system` setting follows the Windows display language. An explicit locale stays in effect when Windows changes its display language. The section also reports the updater's mode, state and actions, all unavailable until the updater ships (#57); see [the updater contract](../../docs/core-pipe-mock.md#updater-contract). |
| Keep-awake | `keep-awake.json` stores the startup default for the Windows user account. Each running session controls its own `PowerRequestSystemRequired` request. Windows combines active requests across concurrent sessions with a logical OR, so a session with Keep-awake disabled leaves other sessions' active requests in effect. |

### Keep-awake

Keep-awake is off by default. When enabled, the core holds a Windows
`PowerRequestSystemRequired` request to prevent automatic idle sleep under supported
conditions. The display can still power down and Windows honors explicit sleep or hibernation.
The core releases the request on quit and confirmed session end. On resume, AC/DC changes, and
changes to the localized reason, it activates a new request before releasing the old one and
retains the old request if activation fails. The tray contract's `keep_awake_active` reports
whether a request may still be held, including after failed cleanup. Windows policy and power-request overrides can
still affect idle sleep. [Windows power request semantics](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powersetrequest)

The offline `--keep-awake on|off` command saves `keep-awake.json` alongside `monitors.json` under
the same `monitors.lock`. Start the core after an offline edit to use the new setting. A missing,
unreadable, or invalid preference or an unavailable config lock starts keep-awake off.
An offline edit backs up corrupt or UTF-8 BOM-prefixed content to
`keep-awake.json.corrupt-<UTC timestamp>` before replacement and reports the suffix in its output.
Edits preserve unfamiliar top-level fields in valid version 1 files. An unsupported schema
version requires a compatible writer.

The core samples `CallNtPowerInformation(SystemExecutionState, …)` before acquiring its request
at startup, after release, and on demand while its request is off. The
`system_execution_state` diagnostic reports the system-required, display-required and
away-mode bits. While PowerTamer's own request may still be held, the state is
`unknown_while_ours_active`. A sample covers the whole system, including unrecognized holders.
It supplies no holder identity. Tools that simulate input can reset the idle timer with no
observable request bit. Verify how Windows reports `PowerSetRequest`,
`SetThreadExecutionState` and away mode on supported Windows builds. [Windows API reference](https://learn.microsoft.com/en-us/windows/win32/api/powerbase/nf-powerbase-callntpowerinformation)

One background worker reads a process snapshot and documented settings at startup, on resume or
power-source notifications, and on demand. It keeps only the latest queued read. The section-read
hook reports pending evidence as unknown until a read completes. The core starts and quits
without waiting for the worker. Each fact records its source, the time it was observed when
available, and whether it describes a saved setting, executable presence, or the system aggregate.
The observation time records when the core read the source. A saved preference can differ from the
running application's behaviour.

- **PowerToys Awake** reads `%LOCALAPPDATA%\Microsoft\PowerToys\Awake\settings.json` and checks
  `name`, `version`, `properties.mode` and `properties.keepDisplayOn`. It reports passive,
  indefinite, timed or expirable as the saved mode. The process snapshot separately reports
  `PowerToys.Awake.exe` presence. Verify the documented
  `1.0` schema on installed versions. Standalone command-line modes can differ from the saved
  setting. [Microsoft Awake documentation](https://learn.microsoft.com/en-us/windows/powertoys/awake#custom-settings)
- **Process Lasso** looks for `ProcessGovernor.exe` and reads the default per-user
  `%APPDATA%\ProcessLasso\config\prolasso.ini`. It reports whether the documented
  `[PowerManagement]` lists `PC` and `Display` contain anti-sleep rules. The temporary system-wide
  toggle reports `unknown`. The default file shows configured rules. Verify the live profile and
  rule matches separately for customized paths, profiles, or services.
  [Bitsum INI reference](https://bitsum.com/apps/process-lasso/docs/reference/ini-config/#powermanagement)
  [Bitsum config paths](https://bitsum.com/apps/process-lasso/docs/reference/config-paths/)
- **Caffeine** reports executable presence with effect `unknown`. Its paused and active
  modes can run under the same name. [Zhorn Software documentation](https://www.zhornsoftware.co.uk/caffeine/index.html)

The reason shown by `powercfg /requests` comes from the embedded Fluent
catalogs in [`locales/`](../../locales/). The core looks through the Windows user's UI language
preferences in order and selects the first language with a catalog (`fr-CA` uses French).
It checks the preferences again on `WM_SETTINGCHANGE`. Catalog selection defaults to English,
and resolution failures fall back to English and then the stable key.
Workspace tests check syntax, IDs and the reason's argument and attribute signature.

**Modern Standby (S0ix).** Microsoft documents that on battery, system and execution power
requests end five minutes after the sleep timeout expires. Use AC for continuous keep-awake on
Modern Standby and verify the result on the target machine. Whether a system-required request
is sufficient with the display off, and how an execution-required request affects S0ix versus S3,
remain hardware checks for #12. [Windows power request semantics](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powersetrequest)

### Notification area

The core adds a `NOTIFYICON_VERSION_4` icon to its hidden top-level window and re-adds it on
`TaskbarCreated`. The enabled glyph carries at most one badge, in order of precedence. A
degraded journal, unresolved monitor failure, or monitor still missing after bounded attempts
on return shows an error. An active keep-awake request shows a keep-awake badge when no
higher-priority status applies. A missing monitor gets a named status and one notification balloon
asking the owner to use its power button. When the exact monitor reappears on an available active
display path, the record closes and the alert clears without another DDC write. A successful restore
with unavailable read-back can retain an unverified journal record without an attention badge.
The tooltip combines the product name and current status. The tooltip, balloon and menu use the
embedded English and French Fluent catalogs. The tooltip limit is 128 UTF-16 code units including
the terminator.
[Tray contract](../../docs/adr/0006-contracts-protocol-mock.md#3-tray-status--badge-contract-14-63)

Right-click, press Enter or Space on the focused icon, or use the context-menu key to open the
native menu. The first line shows the current status.

- **Open PowerTamer** brings an open main window to the front, or starts `powertamer-ui.exe`
  from the same folder as `powertamer.exe`.
- **Keep the PC awake** checks the current session's intent. The core loads the account-wide
  preference on startup and saves a tray change in the CLI's `keep-awake.json` before applying it
  in this session. The tray and resident pipe use the same live apply
  path and config lane. The core's shared `monitors.lock` lease excludes offline edits and an
  exclusive `keep-awake.lock` serializes file edits across sessions.
- **Open the log folder** opens the resolved per-session log directory, including a
  `--log-dir` override.
- **Start with Windows** reads the current user's scheduled task when the menu opens. Turning
  it on registers the executable at its current path. A task pointing to an old location appears
  unchecked, and selecting the item repairs the path.
- **Quit** dispatches the existing window-close path for keep-awake release and bounded
  monitor restoration.

The offline `--restore-owned` command also handles inactive session migration and explicit
recovery of relinquished records under its offline checks.

The Windows GDI+ PNG codec decodes the embedded white-alpha layers. The core picks the closest
16, 20, 24 or 32 px size for the primary taskbar DPI, applies the role colors, cuts the badge
ring, and overlays one badge. The glyph is redrawn on relevant Windows messages.
[Layer composition](../../assets/icons/README.md#how-the-core-uses-the-tray-layers)

#### Claims to verify on Windows 11

- Restart Explorer while the core is running. Check that a single icon returns with its
  original tooltip and working menu, with a new `tray_icon_added` log event.
- Change the accent and switch the Windows theme. Verify `WM_SETTINGCHANGE`
  (`ImmersiveColorSet`) leads to one redrawn icon within a second in both taskbar themes.
  Verify `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\SystemUsesLightTheme`
  identifies the taskbar theme. Under `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent`,
  check the second and sixth RGBA swatches of `AccentPalette` for the lighter and darker shade.
  For a dark taskbar with `Themes\Personalize\ColorPrevalence` enabled, check
  `Explorer\Accent\StartColorMenu` as the background estimate. Compare the estimate against
  the visible taskbar with transparency on and off. With a shade below 3:1 against the modeled
  background, verify fallback to `#60CDFF` on dark and `#0078D4` on light.
- Toggle Windows contrast themes. Verify `SPI_GETHIGHCONTRAST` selects `COLOR_WINDOWTEXT`
  for all layers and that this color reads clearly against the notification area in each theme.
- Navigate the icon and menu with Narrator in English and French. Check the tooltip, status
  line, check mark, disabled items, unique mnemonics, and Escape and outside-click dismissal.
  Check that focus returns to the notification area. Verify tooltip rendering with long
  French and non-BMP text.
- Change primary display scaling with the core open, including 100%, 125%, 150% and 200%.
  Check `GetDpiForWindow` on `Shell_TrayWnd` (with `GetDpiForSystem` fallback),
  `WM_DPICHANGED` and the shell's DPI-related `TaskbarCreated` behavior. Verify the icon remains
  sharp and singular, including in taskbar overflow and across display reconfiguration.
  [Windows taskbar messages](https://learn.microsoft.com/en-us/windows/win32/shell/taskbar)

### Start with Windows

Autostart is off by default. Enable it from the tray or run `powertamer --autostart on`.
`powertamer --autostart off` removes the task and `powertamer --autostart status` prints `on`,
`off`, `points_elsewhere`, or `modified`. These commands also work while the core is running.
Run `on` from the new executable after moving the ZIP contents or to repair a modified task.
New registrations pass only `--background` to start the resident without activating Settings.
Checking status leaves older tasks without arguments untouched, including disabled tasks.
The executable path must be free of `%` because Task Scheduler expands it.

The task lives under `\PowerTamer` in Task Scheduler and includes the current user's SID in its
name. It uses that user's logon trigger and least-privilege interactive token. It can start and
keep running on battery, has no execution time limit, ignores a new launch while the task's
instance is running, and retries up to three times at one-minute intervals after a failure.
The CLI records task changes and errors under `%LOCALAPPDATA%\PowerTamer\logs\autostart`.
Tray actions are recorded in the running core's log. The tray shows when a change is pending or
failed. If the task status is unavailable, the other tray commands remain available. CLI task
errors return exit code `6`, including when another autostart operation holds the lock.

### Install or upgrade from the portable ZIP

Verify the Windows x64 ZIP using the [release instructions](../../docs/releasing.md#verify-a-downloaded-zip).
Extract `powertamer.exe`, `LICENSE` and `README.txt` into a user-writable folder outside
`%LOCALAPPDATA%\PowerTamer\`, and launch `powertamer.exe` without arguments. A copy extracted by
hand never updates itself ([ADR 0034](../../docs/adr/0034-update-in-installer-folder.md)). The executable
contains its Fluent catalogs and tray graphics. To upgrade in place, choose **Quit** from the
tray, replace the three files with the verified versions, and start PowerTamer again.

### Uninstall the portable ZIP

Quit PowerTamer from the tray. In the local physical console session, run
`powertamer --uninstall`. If using PowerShell with the release executable, pipe the command to
`Out-Host` before checking `$LASTEXITCODE` so PowerShell waits for the GUI-subsystem executable.
If PowerTamer used a custom `--journal-dir`, pass the same path to uninstall.

Uninstall uses the offline `--restore-owned` path, then removes the per-user autostart task. The
command prints the exact `executable` path. After exit code `0`, you can remove that file and any
other files you extracted from the ZIP. The `install_dir`, `config_dir`, `logs_dir`, and
`journal_dir` lines identify locations. Review individual files separately if you want to clean
up PowerTamer settings or logs. Keep the executable and recovery journal after a nonzero exit.

| Exit code | Result |
| --- | --- |
| `0` | Recovery verified complete and the task is absent |
| `3` | Restored, unverified, and the task is absent |
| `4` | Recovery incomplete and the task is absent |
| `5` | Uninstall refused, for example because the core is running, another autostart operation is in progress, or recovery is unavailable in this session |
| `6` | Recovery verified complete, task removal failed |
| `7` | Restored, unverified, and task removal failed |
| `8` | Recovery incomplete and task removal failed |
| `9` | Install or user data path could not be resolved |

If task removal failed, retry `powertamer --autostart off`, then rerun uninstall.

A `journal_set_aside` line means that a [recovery journal could not be read](#mutation-journal), so
a monitor that PowerTamer turned off may still be off. Check that every monitor is on, and use its
power button if it is not. Then run `powertamer --forget all` and rerun uninstall. If forget prints
`set_aside_kept` with a number above 0, sign out the other open Windows sessions and run it again.

### Main window connection

The core serves the main window's sections (General, Keep-awake, Status, Tiers, Monitors) over a
per-session named pipe. [`docs/core-pipe-mock.md`](../../docs/core-pipe-mock.md) describes what
each section reports and which settings the window can change. Builds on the `local`, `pr` and
`dev` channels also accept `--mock` (with an optional `--mock-profile=exploratory`,
[ADR 0022](../../docs/adr/0022-mock-profiles.md)), which serves simulated sections with the same
protocol on its own mock pipe (`PowerTamer.Mock.v1.s<session>.<tag>`,
[ADR 0018](../../docs/adr/0018-isolated-mock-instance.md)) instead of starting the core; `--help`
does not list them, and stable builds leave them out. On those builds, the tray in developer mode
also offers **Open conformance mock** and **Open exploratory mock**
([ADR 0028](../../docs/adr/0028-in-app-mock-launcher.md)).

### Code that exists but is not active yet

- **Tier engine** (`src/tiers/`): the pure tier selection logic of
  [ADR 0004](../../docs/adr/0004-tier-state-machine.md). The core saves the tier settings from the
  window, but does not run the engine: the effective tier is reported as unavailable
  (`tier_engine_unimplemented`).
- **Collection layer** (`src/collection.rs`): the shared acquisition policy of
  [ADR 0013](../../docs/adr/0013-collection-layer.md), not yet wired to the event loop.
- **Updater** (`src/updater/`): signed update manifest verification, the update state machine,
  its hard safety gates and mode policy, the persisted anti-replay state
  (`%LOCALAPPDATA%\PowerTamer\updates\state.json`) and `updates\update.lock`
  ([ADR 0009](../../docs/adr/0009-releases-channels-updater.md),
  [ADR 0025](../../docs/adr/0025-update-modes-pinning-downgrade.md),
  [ADR 0034](../../docs/adr/0034-update-in-installer-folder.md)). The General section renders its
  idle state; nothing checks, downloads or installs yet
  ([#57](https://github.com/Aristotelesqc/PowerTamer/issues/57)).

### Planned

Open issues for the core, not built yet:

- Tier engine, event-driven ([#13](https://github.com/Aristotelesqc/PowerTamer/issues/13)), and
  the shared demand-driven collection layer ([#239](https://github.com/Aristotelesqc/PowerTamer/issues/239)).
- Generalized persistent mutation ownership and recovery
  ([#240](https://github.com/Aristotelesqc/PowerTamer/issues/240), [ADR 0016](../../docs/adr/0016-persistent-mutations.md)), the base for CPU
  and GPU changes ([#20](https://github.com/Aristotelesqc/PowerTamer/issues/20),
  [#23](https://github.com/Aristotelesqc/PowerTamer/issues/23)).
- Remote-stream leases ([#75](https://github.com/Aristotelesqc/PowerTamer/issues/75)): an internal
  `display_yield` hook is already wired into the worker pool (`set_display_yield`) so leases can
  plug in later without changing the mutation engine.
- Per-monitor timeouts ([#19](https://github.com/Aristotelesqc/PowerTamer/issues/19)), learning
  each monitor's Off behaviour ([#178](https://github.com/Aristotelesqc/PowerTamer/issues/178)) and
  per-code VCP probes ([#296](https://github.com/Aristotelesqc/PowerTamer/issues/296)).
- Hiding the tray icon, which needs a reliable way to open the window while it is hidden; the
  pipe refuses the setting today (`tray_visibility_unimplemented`,
  [#14](https://github.com/Aristotelesqc/PowerTamer/issues/14)).
- Keep-awake schedules ([#76](https://github.com/Aristotelesqc/PowerTamer/issues/76)) and reducing
  repeated lines in `core.log` ([#185](https://github.com/Aristotelesqc/PowerTamer/issues/185)).

## CLI options

With no action flag, PowerTamer starts the core. The CLI reports stable codes and data
(ADR 0003), with localized help and recovery hints. In PowerShell, pipe commands that print
output to `Out-Host` so the shell waits for the release executable.

- `--help` prints the CLI reference in the preferred supported Windows UI language.
- `--version`: print the build identity and exit without starting the core.
  A stable release prints `powertamer 0.1.0 (v0.1.0, stable)`. A clean local build prints
  `powertamer 0.1.0-local (v0.1.0-local, local)`. Tracked Git changes add `+dirty` to
  the local SemVer. When Git metadata is unavailable, including in a source archive without
  `.git`, the build uses the clean local format with commit SHA, first-parent count, and build
  timestamp unset. Build timestamps come from the commit's UTC committer time when Git
  metadata is available.
- `--log-dir <path>`: override the base log directory (logs use `session-<id>\core.log` inside
  `<path>`).
- `--journal-dir <path>`: override the journal directory (contains `session-<id>.json` and
  `monitor.lock`).
- `--config-dir <path>`: override the default `%LOCALAPPDATA%\PowerTamer\config\` when starting
  the core, listing monitors or editing monitor or keep-awake settings.
- `--keep-awake on|off` saves the preference for the next core start. It uses the default
  or overridden configuration directory and exits with code `5` while the core is running or
  the config lock is unavailable.
- `--autostart on|off|status` configures or reads the current user's logon task. It can run
  alongside the core.
- `--uninstall` runs offline recovery, removes the current user's logon task and prints the
  exact executable path and data locations.
- `--list-monitors`: enumerate monitors at runtime and print `resource_id`, `resource_hash`,
  `display`, `model`, `managed`, `opted_in`, `wake_at_lock`, `state_flags`, and `physical_count`
  (plus any `ambiguous` outputs).
- `--opt-in <resource_id>`: opt a monitor instance into management using the ID from the monitor
  list. Protective Off also requires an eligible monitor quirk. Run with the core stopped.
- `--opt-out <resource_id>`: opt a monitor instance out of management. Run with the core stopped.
- `--wake-at-lock true|false`: set whether the monitor may wake at the lock screen when opting
  in or out.
- `--restore-owned`: offline one-shot recovery. Refuses without changes if `Local\PowerTamer.Core`
  or `monitor.lock` is held or if the session does not hold the physical console. Otherwise
  acquires `monitor.lock`, reconciles inactive journals, attempts `0xD6 = 1`, and exits with `0`
  (`verified_complete`), `3` (`restored_unverified`), `4` (`incomplete`), or `5` (`refused`).
  The command and the uninstall recovery flow require the exact monitor identity. If that
  identity is missing, recovery is incomplete and keeps the record even if Windows lists a
  same-model device. A journal set aside, from any session and any earlier run, also makes the
  recovery incomplete: the output has a line `journal_set_aside count=<n>`, or
  `journal_set_aside error=list_failed` if they cannot be listed. If the journal folder itself cannot
  be read, the output is `status=incomplete` with the reason `journal_degraded` or
  `journal_migration_degraded`.
- `--forget <record_id|all>`: offline command (requires stopped core and `monitor.lock`) that
  discards permanently unrecoverable journal records. `all` also deletes the journals set aside for
  this session, for an unknown one and for those that Windows confirms are gone. It prints how many
  it deleted (`set_aside_removed`) and how many stay (`set_aside_kept`). For one that stays because
  another session is open, sign that session out and run `--forget all` again. Exit code `4` means
  that a step failed, and `reason` names it: opening this session's journal (`journal_degraded`),
  merging the others (`journal_migration_degraded`), listing or deleting the journals set aside
  (`set_aside_list_failed`, `set_aside_remove_failed`), or saving (`journal_write_failed`). Repair
  the access to the journal folder, then try again.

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
  `.unsupported-v<N>-<utc>` and never blindly replayed; if opening, quarantining, or updating
  fails, all DDC writes are blocked (fail closed). A journal that is not valid UTF-8 is corrupt too.
  Only `--forget all` deletes these files.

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
