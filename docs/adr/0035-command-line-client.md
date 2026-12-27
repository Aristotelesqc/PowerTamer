# ADR 0035: `pwrtmr.exe`, the command-line interpreter for PowerTamer

- Status: accepted
- Date: 2026-12-18
- Accepted: 2026-12-19
- Builds on: [ADR 0003](0003-interface-language.md) (language-neutral codes, catalogs),
  [ADR 0004](0004-tier-state-machine.md) (startup tier resolution, pause),
  [ADR 0005](0005-mutation-journal.md) (explicit quit, offline recovery commands, uninstall
  outcomes), [ADR 0010](0010-message-catalogs.md) (catalog format),
  [ADR 0018](0018-isolated-mock-instance.md) (mock pipes),
  [ADR 0020](0020-real-core-contract-extensions.md) (write outcomes),
  [ADR 0034](0034-update-in-installer-folder.md) (install folder, `files[]`)
- Extends: [ADR 0006](0006-contracts-protocol-mock.md) §1 (the `core.quit` result and
  optional `require_clean` and `installer_stop` parameters, a new `core.open_ui` action in the `status` section, a
  `source: "saved"` marker on snapshots answered without a core, an optional `wake_at_lock` on
  `monitors.set_opt_in`) and §2 (`pwrtmr` as a second
  same-session local client, the reasons `quit_in_progress`, `restoration_not_clean`,
  `requires_core`, `core_not_answering`, `not_running`, `job_no_breakaway`, `file_exists`,
  `path_limit` and `not_installed`, a "show page" signal from the core to `powertamer-ui`, a
  one-request internal channel on `powertamer.exe`, the `cli_output` and `cli_timeout` values in
  the `welcome` capabilities, and a droppable `log.line` event topic);
  [ADR 0005](0005-mutation-journal.md) §4 (explicit quit reports its restoration outcome and may
  refuse to exit when restoration is not clean)
- Amends: [ADR 0006](0006-contracts-protocol-mock.md) §3 (the second-launch rule applies only
  to a launch of `powertamer.exe` without arguments); [ADR 0009](0009-releases-channels-updater.md)
  §1 (`pwrtmr --version` joins the build-identity surfaces) and §3 (`pwrtmr.exe` itself takes no
  `update.lock`, the `powertamer.exe` it launches does; install step 3 runs the shared quit routine
  in process instead of signalling `WM_CLOSE`, and keeps its keep-awake hand-off; under
  `update_stop=quit_anyway`, step 3 no longer aborts on a restoration that is not clean, §13);
  [ADR 0006](0006-contracts-protocol-mock.md) §3 again under `second_launch=nothing` (§13)
- By the owner's decisions of 2026-12-18 (1A, 2C, 3D, 5C): amends [ADR 0004](0004-tier-state-machine.md)
  startup resolution (the internal "start paused" input, decision 2C),
  [ADR 0034](0034-update-in-installer-folder.md) (Context: the installer hook stops the core
  through an ordered fallback that ends in terminating it, restarts a core it ended, and exits
  with code 2 in the cases §§5 and 11 list, having stopped nothing when a pre-check fails, decision
  5C) and §2
  (`files[]` may name `cli\pwrtmr.exe`, decision 3D); [ADR 0025](0025-update-modes-pinning-downgrade.md)
  §4 (installer code 2 now covers the cases §§5 and 11 list, and the hook,
  not the updater, starts again a core it ended, decision 5C); supersedes in
  part the command names `powertamer --restore-owned` and
  `powertamer --forget` in [ADR 0005](0005-mutation-journal.md) §3 and §6 (decision 1A), which
  become `pwrtmr restore-owned` and `pwrtmr forget` with unchanged behavior
- Amends [ADR 0032](0032-openrgb-lighting-rules.md) §6 for stop intent in the shared routine.
  Owner clarification 2026-12-19 covers §§5, 9 and 13.
- Issues: #341 (this ADR), #340 (parent); slices #342 (quit), #343 (generic verbs and reference),
  #344 (shortcuts), #345 (watch), #346 (`do`/`undo` lease hooks, with #75), #357 (start), #358
  (offline commands), #359 (`open`); settings #367 to #371 and #381 (§13), advanced settings #380, #378 (`logs`), #379
  (Diagnostics report), #372 (logging audit), #393 (parity rule and check, §14), #394 (`shell`,
  §15), #395 (MCP mode, evaluation); related #347 (second launch opens the settings window), #57
  (updater)

*Amended by [ADR 0038](0038-resident-update-lock-transition.md#3-two-phase-resident-install-transition)
(2026-12-22) for §5 only: the updater runs the quit routine before it takes the exclusive
`update.lock`. During an updater-owned stop, a tray Quit, a user `core.quit` or an unclassified
`WM_CLOSE` before Phase 2 joins it and wins (the install is abandoned and the core exits; a
`require_clean` request exits only on a clean outcome); a request during Phase 2 is held until the
supervisor's ACK or recovery; `installer_stop` stays refused with `update_in_progress`.*

*Amended by [ADR 0044](0044-source-install-through-core.md#4-when-the-clean-stop-fails-the-steps-of-decision-5c)
(2026-12-24): in §3, the internal channel of `powertamer.exe` gains two requests that only a source
install uses: a read-only check that answers even while a core hangs, and a swap that takes
`staging.lock`, then `update.lock` exclusively instead of shared, and leads to a core start through
the supervisor. In §5, the ordered stop also serves `install.ps1 -FromSource` over an installed
core, with the limits of ADR 0044 §4: unlike the installer, it ends at a live `Remote-stream lease`
or an open installed mock when the core answers, and never ends a running supervisor. `install_stop`
(§13) applies to it as to the installer. The updater itself still never uses `WM_CLOSE` or
termination.*

*Amended by [ADR 0047](0047-background-source-preparation.md#1-bundled-pt-buildexe-and-windows-safe-managed-internal-git-mirror) §1
(2026-12-27): in §§5 and 11, for a manual install or an uninstall, the installer hook also ends an
active source build, core running or not. After it has stopped the core, it asks the build to stop
and waits up to 5 s. Under `escalate` it then terminates what remains; under the other
`install_stop` values it aborts with code 2 before it changes any file. The hook's checks, the order
of its steps for the core, and its restart rule stand.*

*Extended by [ADR 0047](0047-background-source-preparation.md#5-day-one-pwrtmr-cli-parity-host-safety-and-564-independence) §5
(2026-12-27): §14's parity covers every source-preparation setting, trigger, status, cancellation,
**Discard** and **Update and restart**, from the first day.*

## Context

The owner wants a complete, documented command line that can replace most actions of the
application, so that scripts, agents, automations and power users can drive PowerTamer beyond
what the interface offers. The first command needed is a clean quit: today the only ways to stop
the core are the tray menu's Quit and a `WM_CLOSE` posted to its hidden window, which the NSIS
installer hook does with `FindWindowW("PowerTamerCoreWindow")` and a 30 s wait.

What exists on `dev` (1cff955):

- `powertamer.exe` carries offline actions as flags: `--list-monitors`, `--opt-in`, `--opt-out`
  (with `--wake-at-lock`), `--keep-awake`, `--restore-owned`, `--autostart`, `--uninstall`,
  `--forget`, plus `--help`, `--version` and the location options `--config-dir`, `--journal-dir`,
  `--log-dir`. They print language-neutral `key=value` lines. Their exit codes are per command:
  `--restore-owned` uses 0, 3, 4, 5; `--uninstall` uses 0 and 3 to 9 (combined recovery and
  task-removal outcomes, published in `crates/powertamer/README.md`); `--autostart` failures use
  6; `--keep-awake`, `--opt-in`/`--opt-out` and `--forget` use 4 for a failed write and 5 for a
  refusal. Configuration edits refuse while a core runs (`status=refused reason=core_running`).
- The release `powertamer.exe` is a Windows GUI-subsystem program that calls
  `AttachConsole(ATTACH_PARENT_PROCESS)` to print. PowerShell does not wait for a GUI-subsystem
  program unless its output is piped (the README documents `| Out-Host` before reading
  `$LASTEXITCODE`), and an interactive `cmd` prompt does not wait either. Scripts must work around
  it.
- The real core answers `section.get`, `section.list`, `section.patch`, `section.action`,
  `events.subscribe` and `events.unsubscribe`. Of the actions, it implements
  `tiers.set_enabled`, `keepAwake.set_enabled`, `general.set_locale`, `general.set_theme`,
  `monitors.set_layout_scale` and `monitors.set_layout_anchor`. `core.quit` and the others answer
  `module_unimplemented`.
- The explicit quit path (`WM_CLOSE`, tray Quit) stops keep-awake, then calls the worker pool's
  `quit_restore`, which returns at once when the core does not hold the monitor gate, and
  otherwise waits up to 10 s for workers. It reports nothing.
- ADR 0006 §2 already names short-lived CLI `do`/`undo` lease hooks as local pipe clients, and §3
  requires that launching `powertamer` again while a core runs opens or focuses the settings
  window. The code does not do that yet (#347).
- ADR 0009 §3 install step 3 aborts an update when restoration fails or times out, or when a DDC
  worker is still in flight, and waits for `powertamer-ui.exe` to exit; whatever stops the core
  must therefore report the restoration outcome, and the updater must be able to abort with the
  application still running.
- No release is published yet: nothing outside this repository calls these flags.

The owner chose a separate console program named `pwrtmr.exe` (2026-12-18) and set these
requirements (2026-12-18, in French; translated):

- it must work standalone and also talk to a running `PowerTamer.exe`;
- "No core function in pwrtmr, it is only a command-line interpreter. PowerTamer.exe stays the
  seat of the engine and the only connection point of the UI.";
- `powertamer.exe` has no window unless it is launched for one, so `pwrtmr` can call it without a
  window flashing;
- by default a command is transparent and runs in the background: it must not bring an already
  open settings window to the front or take focus, unless that is the command's purpose; the
  command line may also open the window, which is handy for agents;
- clear boundaries for agents: using the command line does not replace testing the interface as a
  person would; the rule depends on the goal (a screenshot of a page may use the command line to
  reach it; testing a button means clicking it).

Later the same day the owner added (2026-12-18, in French; translated): the commands are meant to
be extended, so that in the end every function, button and option of the interface can be driven
from the command line, letting an AI agent control the application headless, for development and
for advanced users who want an LLM to help with configuration, without embedding an LLM in the
application; and quick one-shot commands should be distinguished from a console in which commands
are typed without relaunching `pwrtmr`.

## Decision

### 1. Roles: `pwrtmr.exe` interprets, `powertamer.exe` decides

- `pwrtmr.exe` is a **console-subsystem** program installed with `powertamer.exe`. It parses the
  command line, builds protocol requests, sends them, and formats the answers. It holds **no
  engine logic**: no settings validation or bounds, no journal, monitor, tier or lock code
  (`update.lock` included), and no direct read or write of PowerTamer's configuration, journal or
  log files.
- `powertamer.exe` stays the seat of the engine and the only process the settings window
  (`powertamer-ui`) connects to. Every rule about what may be read, written or done, online or
  offline, is enforced there.
- Every command typed in a terminal goes through `pwrtmr`. `pwrtmr` reaches the engine in one of
  two ways, chosen per command as §2 describes:
  - **Online:** over the core's session pipe (ADR 0006 §2), as one more same-user local client.
  - **Standalone:** by launching `powertamer.exe` once through its internal request channel
    (§3), waiting for it, and relaying its answer and exit code.
- **Background by default.** No `pwrtmr` command opens a window, shows the settings window,
  brings an already open settings window to the front, or takes keyboard focus, unless showing
  the window is the command's stated purpose (`open`, `start --open`). An action whose stated
  purpose is a visible effect outside the settings window (today only `monitors.identify`, §14)
  shows it without taking focus. An open settings window may
  still refresh its content when a command changes a setting, as it does for any change.
- The command-line grammar, help text, output formats, exit codes and reference documentation
  belong to `pwrtmr`. The user-facing command line of `powertamer.exe` shrinks to what Windows,
  the installer, the logon task and developers pass at startup (§9).
- Code sharing: `pwrtmr` may depend on `powertamer-contracts` for the wire types, section and
  action identifiers, and the pipe client. It never depends on the engine crate.

### 2. Online or standalone: how `pwrtmr` picks

For each command, `pwrtmr`:

1. Opens the session pipe `\\.\pipe\PowerTamer.Core.v1.s<session_id>`. If it opens, `pwrtmr`
   verifies the server peer as ADR 0006 §2 requires, with the expected image being the
   `powertamer.exe` that §11 locates, then sends `hello` with client name `pwrtmr` and
   its build version. A protocol or build mismatch answers exit 13 (§8). On success the command
   runs **online**. A core in `updating_draining` still answers on its pipe and refuses what it
   must with `update_in_progress`.
2. If no pipe answers, the command runs **standalone**: `pwrtmr` sends the same request through
   the internal channel (§3). `powertamer.exe` then decides:
   - if no core of this user runs, in this session or another, it answers the request from saved
     state under its own locks (§3);
   - if this session's core holds the singleton but its pipe does not answer yet (starting, or
     stopping), it answers `core_not_answering`. `pwrtmr` retries the pipe, then the internal
     channel, until the command's timeout (default 15 s for every command but `quit`), then
     exits 10. Read-only methods are the exception: `section.get` and `section.list` on saved
     settings, `offline.logs` `path` and `show`, and `core.status` answer from the files at once,
     marked `"source": "saved"`, so a hung core's settings and logs stay readable; every
     configuration and journal write is an atomic replace (ADR 0005 §2), so such a read never sees
     a torn file;
   - if a core of this user runs in another session, it holds the configuration lease lock, so
     writes and offline actions answer `config_locked` (exit 5), as today's offline commands do;
     reads of saved settings still answer.

   After the first `core_not_answering`, `pwrtmr` retries only the pipe, every 250 ms, so that a
   slow start does not launch a stream of `powertamer.exe --request` processes. For a read-only
   command, a pipe that opens but does not complete the handshake within 2 s, or that does not
   answer the read itself within 2 s after it, counts as not answering, and the read goes to the
   internal channel, which answers from the files while this session's core holds the singleton.
3. A command that needs a running core (live state, transient actions, `watch`, lease hooks)
   answers `not_running`, exit 10, when no core runs. `status`, `quit` and `start` handle "no
   core" themselves (§5, §6).

`pwrtmr` never writes a file, and never falls back from online to standalone for a write once a
pipe has answered: while a core runs, every write goes through the pipe, so it cannot race the
core's own writes. A write made standalone goes to the same files the core reads at startup,
with the same schema and revision handling, so the next core start picks it up; no live core
existed to merge it into.

Where "the exclusive configuration lock" is named in this ADR, it means the lock today's offline
edits take: the configuration lease lock (`monitors.lock` beside the configuration files) that a
running core holds shared for its whole run, plus any per-section lock the write needs (for
example `keep-awake.lock`), in the ADR 0009 §3 lock order. A standalone write holds that lock for
at most 1 s, and a core that starts meanwhile waits up to 2 s for it instead of today's 200 ms;
both bounds are part of #358.

### 3. The internal request channel of `powertamer.exe`

- `powertamer.exe --request` reads **one** request from standard input (at most 256 KiB, the
  pipe's frame limit) and writes **one** response to standard output, then exits; standard output
  carries nothing else. The request and
  response are the ADR 0006 §2 envelopes as `powertamer-contracts` defines them (`envelope`,
  `id`, `correlation_id`, `method`, `params`; response `ok`, `result`, nested `error` with its
  `error_code` and `details`), without the length prefix and without the handshake. `pwrtmr`
  passes its build identity on the command line, `powertamer.exe --request --client-build
  <ADR 0009 §1 identity>`, because the request envelope rejects unknown fields; a different build
  answers `version_mismatch`. Its exit code
  mirrors the response (§8), so that a lost standard output still tells `pwrtmr` what happened.
- In this mode `powertamer.exe` skips `AttachConsole`, opens no window and no tray icon, takes the
  shared `update.lock` before anything else (answering `update_in_progress` if an exclusive holder
  has it), never takes the singleton longer than today's offline commands do, and never starts a
  core.
- Methods it answers standalone:
  - `section.get` and `section.list` on saved settings, marking each snapshot with
    `"source": "saved"` and leaving live observations out;
  - `section.patch` on the sections whose saved settings the core reads at startup, through the
    same validation code the core applies over the pipe, under the exclusive configuration lock,
    with a bound of 2 s on the lock wait; a field whose validation needs live state answers
    `action_unavailable` with `requires_core`;
  - `section.action` for actions whose contract descriptor marks them as writing saved settings
    only (today `monitors.set_opt_in` with its `wake_at_lock` flag, `keepAwake.set_enabled`,
    `general.set_locale`, `general.set_theme`), so a new action of that kind works standalone with
    no change to this list; any other action answers `requires_core`;
  - offline methods: today's offline flags (`offline.list_monitors`, `offline.restore_owned`,
    `offline.forget` with `record_id` or `all`, `offline.uninstall`, `offline.autostart` with
    `on`/`off`/`status`), and the new `offline.path` (`on`/`off`/`status`, §13), `offline.logs`
    (`path`, `show`, `export`; §8) and `core.status` (whether a core holds the singleton in this
    session);
  - `core.close_window`: post `WM_CLOSE` to this session's core window and wait for it to go,
    exactly as the installer hook does, for a core whose pipe never answers (§5).
- The channel is internal: `docs/cli.md` documents it under "Internal interface" as a contract
  between the two programs of one build, not a user command, and it may change with any build.
  Any same-user process can run it; like the pipe, it is not a security boundary (ADR 0006 §2),
  and it validates every request as the pipe does.

### 4. Launching `powertamer.exe` from `pwrtmr`

- `pwrtmr` only launches the `powertamer.exe` that §11 locates, never through `PATH`, with the
  working directory set to that file's folder.
- It launches it with `CREATE_NO_WINDOW` and `STARTF_FORCEOFFFEEDBACK` (no busy cursor). A
  `--request` launch inherits only the three standard handles it redirects, through an explicit
  inherited-handle list. A `start` launch inherits no handle at all (`bInheritHandles = FALSE`, no
  `STARTF_USESTDHANDLES`), so that `$s = pwrtmr start` returns instead of waiting for the core to
  close `pwrtmr`'s output; it also uses `DETACHED_PROCESS` and `CREATE_BREAKAWAY_FROM_JOB`, so that a core started from an agent's job
  object does not die with that job without restoring monitors. If the job forbids breakaway,
  `start` refuses with `job_no_breakaway`, exit 5, rather than start a core that may be killed.
- Every internal launch carries an argument (`--request`, or `--background` for `start`), so none
  of them triggers the second-launch rule (§9).

### 5. `quit`

```text
pwrtmr quit [--require-clean] [--timeout <seconds>] [--no-wait]
```

- **No core:** prints `status=not_running` and exits 0, so that scripts can call it
  unconditionally.
- **Core running:** `pwrtmr` records the core's process ID from the pipe
  (`GetNamedPipeServerProcessId`), opens it with `SYNCHRONIZE`, then sends `section.action`
  `core.quit` with `params: {}` or `{ "require_clean": true }`.
- **Lighting follows the reason for stopping** (ADR 0032 §6). The installer hook adds
  `--installer-stop` to both quit attempts below. This internal switch adds the optional
  boolean `installer_stop: true` to `core.quit` alongside any `require_clean`. Absent or false
  means user quit. This is an intent hint only. It grants no authority and changes no monitor,
  locking, refusal or exit checks. The updater supplies maintenance intent in process.
  An unclassified `WM_CLOSE` follows the maintenance rule because the installer uses it too.
  The initiating request fixes lighting intent. Joining requests cannot change it.
- Only once the routine commits to exit, before worker shutdown, apply ADR 0032 §6 once.
  By default tray Quit and user `core.quit` attempt at most one owed base load within the
  2.5 s best-effort wait. Maintenance sends nothing, waits for no lighting operation and
  preserves the debt for the successor. A refused exit sends nothing. Keep the console-only
  guard, settings #383 and #384 and journal on failure. Lighting debt does not change the
  monitor outcome or block the swap. Uninstall handles an owed restore separately during
  cleanup (#364), after the stop and before removing files.
- The core runs **one quit routine**, shared by the tray's Quit, `WM_CLOSE`, `core.quit` and the
  updater's install step 3 (ADR 0009 §3):
  1. Enter `quitting`: refuse new writes, actions and lease acquisitions with
     `action_unavailable` / `quit_in_progress`.
  2. Stop keep-awake (when the updater runs the routine, hand it off as ADR 0009 §3 step 3
     says), close `powertamer-ui` and wait for its process to exit (bounded, 5 s), and run the
     bounded restoration of eligible owned monitors (ADR 0005 §4; today 10 s for workers).
  3. Compute the outcome:

     ```json
     {
       "restoration": "complete" | "none_owned" | "restored_unverified" | "incomplete" | "unavailable",
       "unresolved_records": 0,
       "workers_in_flight": 0,
       "ui_exited": true
     }
     ```

     `none_owned` means the core held the monitor gate and owned nothing; `unavailable` means it
     did not hold the gate, so it could not restore or check (never reported as `none_owned`).
  4. If `require_clean` is set and the outcome is not clean (`restoration` other than `complete`
     or `none_owned`, a worker in flight, or `ui_exited` false), answer each `require_clean`
     request with `action_unavailable` / `restoration_not_clean` and the outcome in `details`. If
     no joined request asked for a plain quit, leave `quitting`, re-arm keep-awake as the saved
     setting says, resume normal tier decisions and keep running. The updater uses this mode to
     abort with the application intact. The settings window stays closed; the user reopens it.
     Under `update_stop=quit_anyway` (§13) the updater runs the routine at an in-process
     `require_swap_safe` level instead, which refuses in the same way only on a worker in flight or
     `ui_exited` false and accepts any `restoration`; it is not a pipe parameter.
  5. Otherwise write the outcome to every joined pipe request and flush each client pipe
     (bounded, 500 ms per client) before closing the pipe listeners, so that no answer is lost in
     the teardown; then remove the tray icon and exit.
- Every quit request that arrives while the routine runs, from `pwrtmr`, the tray or `WM_CLOSE`,
  joins it. A joined request without `require_clean` keeps ADR 0005 §4's rule that an explicit
  quit exits: if any request asked for a plain quit, the routine goes on to step 5 even when it
  refuses the `require_clean` requests. A `require_clean` request that joins a plain quit gets the
  same check: it is refused if the outcome is not clean, and the core still exits for the others.
- `pwrtmr` sends `core.quit` and `core.open_ui` without `expected_revision` (optional in ADR 0006
  §1), so a concurrent change of the `status` section never rejects them with
  `revision_conflict`.
- `pwrtmr` waits for the process handle and prints, for example,
  `status=stopped restoration=complete`. `--no-wait` returns once the answer arrives, without
  waiting for the process to end.

  | Outcome | Output | Exit |
  |---|---|---|
  | No core | `status=not_running` | 0 |
  | Stopped; `complete` or `none_owned` | `status=stopped restoration=<value>` | 0 |
  | Stopped; `restored_unverified` | `status=stopped restoration=restored_unverified` | 3 |
  | Stopped; `unavailable` (no gate, nothing checked) | `status=stopped restoration=unavailable` | 3 |
  | Stopped; `incomplete`, workers in flight, or the settings window did not exit | `status=stopped restoration=<value> unresolved=<n> workers_in_flight=<n> ui_exited=<bool>` | 4 |
  | Answer lost but the process ended | `status=stopped restoration=unknown` | 3 |
  | `require_clean` and not clean (the core keeps running, unless another request asked for a plain quit) | `status=refused reason=restoration_not_clean restoration=<value>` | 5 |
  | Not stopped: other refusal (`update_in_progress`, stricter mode already running) | `status=refused reason=<reason>` | 5 |
  | No answer or no exit within the timeout | `status=timeout stage=connecting\|restoring\|exiting` | 12 |
  | Core answers `unknown_method` or `module_unimplemented` | `status=unsupported reason=<code>` | 13 |

- The default timeout is 30 s, the installer hook's window: the core's 10 s worker budget, the
  settings window's 5 s, and margin for the process to exit.
- **A core that never completes the handshake** (starting, hung, or its pipe name taken): after
  the timeout, a plain `pwrtmr quit` falls back to the internal `core.close_window`, which posts
  `WM_CLOSE` as the installer does, and reports `restoration=unknown`, exit 3, because `WM_CLOSE`
  returns no outcome. With `--require-clean` it never falls back: it reports
  `status=timeout stage=connecting`, exit 12, and leaves the core alone. A core that completed the
  handshake but did not answer `core.quit` in time gets no fallback either (`stage=restoring` or
  `exiting`, exit 12). With `--mock-pipe` (§8) it never falls back either, so a hung mock core
  can never lead to a `WM_CLOSE` posted to the real core of the same session.
- **Who uses it:** the updater runs inside the core and calls the routine directly with
  `require_clean`, keeping ADR 0009 §3's order (exclusive `update.lock` first, then the stop).
  The NSIS installer hook (a manual install or an uninstall, ADR 0034's Context) stops the core
  **before** it takes the exclusive `update.lock` (a running core holds that lock shared, ADR 0009
  §3), then takes the lock and aborts if it cannot, so a core or `powertamer.exe --request` started
  in between makes the install fail closed. A manual install is also the way out when the clean
  stop itself is broken and its fix ships only in the new build, so the hook never stays blocked on
  a running core (owner decision 5C).

  Before it stops anything, the hook makes three checks; if one fails it aborts with ADR 0034's
  code 2, having stopped nothing, so only here is the running application left as it was:
  - it requests `update.lock` shared without waiting and releases it at once; a refusal means an
    automatic update holds it exclusively (ADR 0009 §3), and that update owns the stop;
  - it looks for a `powertamer.exe` or `powertamer-ui.exe` of the install folder in another
    Windows session (the hook never stops another session's processes);
  - it reads `install_stop` (§13) with `pwrtmr --kv --timeout 5 get general install_stop`, which
    answers from saved settings even when the core hangs (§2); a missing `pwrtmr.exe` (older
    builds), any failure or an unknown value means `escalate`.

  It then stops this session's core in this order, deciding by whether the core's process has
  ended, not by the exit code alone, and going to the lock as soon as it has. It always passes
  `--kv` and `--timeout`, so `cli_output` and `cli_timeout` never change what it parses or how long
  it waits.
  1. `pwrtmr --kv quit --installer-stop --require-clean --timeout 30`.
  2. `pwrtmr --kv quit --installer-stop --timeout 30`, only after `status=refused reason=restoration_not_clean`
     (exit 5). The core exits even when restoration is not clean; the journal keeps every
     unresolved record (ADR 0005 §4). Any other refusal (`update_in_progress`, `quit_in_progress`)
     aborts with code 2 and goes no further: a plain quit joining that routine would make the core
     exit in the middle of the updater's abort.
  3. `WM_CLOSE` to `PowerTamerCoreWindow` and a 30 s wait, when the installed build has no
     `pwrtmr.exe`, step 1 timed out at `stage=connecting`, or it ended with any exit other than 0,
     5 and 12 (an older `pwrtmr` that rejects an option answers 2).
  4. **Termination**, after a timeout at `stage=restoring` or `exiting` (a second quit would only
     join the stuck routine), or when step 2 or 3 did not end the core: `TerminateProcess` on every
     `powertamer.exe` and `powertamer-ui.exe` whose image is in the install folder and that runs in
     the installer's own Windows session, then a 5 s wait. This skips the core's restore and flush,
     which is safe because the journal and every configuration file are only ever replaced
     atomically (`MoveFileExW` with write-through, ADR 0005 §2), so a killed process leaves the
     last flushed file, and Windows releases its locks and pipe when it ends.

  When the core has ended but the exclusive lock is still refused (the settings window, a mock
  core or a `--request` child of the install folder still holds it shared), the hook waits 5 s and,
  under `escalate`, applies step 4 to what remains, then tries the lock once more. Steps 3 and 4
  depend on `install_stop`: `no_terminate` stops after step 3 and `clean_only` after step 1, with
  code 2 when the core still runs.

  At uninstall, once the core has ended and after §11's wait for `pwrtmr`, and **before** it takes
  the exclusive lock, the uninstaller runs the installed `pwrtmr restore-owned` (ADR 0005 §6,
  decision 1A), whose `powertamer.exe --request` needs the shared lock, applies ADR 0005 §6's three
  outcomes, and only then takes the lock and removes files; a core or `--request` started in
  between makes the lock fail and the uninstall abort with code 2.

  Once the hook has ended a core at any step, it never leaves PowerTamer stopped (ADR 0025 §4's
  rule for a core asked to close). It first releases the exclusive lock if it holds it, then,
  after a completed install (once the files are copied) or after any abort with code 2 (install or
  uninstall), runs the installed `pwrtmr start --no-wait` (§4, §6: no inherited handle, breakaway
  from the installer's job, nothing opened if a core already runs), or, for an installed build
  without `pwrtmr.exe`, `powertamer.exe` without arguments. Startup reconciliation then restores
  any monitor the old core left off now, not at the next sign-in. One exception: if the exclusive
  lock is still refused after the core has ended and a shared request for it also fails, an
  automatic update took it after the pre-check; the hook aborts with code 2 and starts no core,
  because that update restarts it (ADR 0025 §4). The hook logs which step ended the core. After step 4 an interactive install tells the user PowerTamer had to
  be forced to stop and has been started again; a silent install only logs it.

  The updater inside the core never uses steps 2 to 4: it runs the routine with `require_clean`,
  or at the `require_swap_safe` level under `update_stop=quit_anyway` (§13, step 4 above), and an
  automatic update that cannot stop that way waits for a later attempt or for a manual install. Both orders are the defaults of user settings (§13).

### 6. `start`

```text
pwrtmr start [--no-wait] [--timeout <seconds>] [launch options]
```

- With a core already answering, `start` launches nothing. It sends saved-setting options and
  `--paused` over the pipe as `set` and `pause` would, and `--open` as `open` would, then prints
  `status=already_running`, exit 0, or the exit code of the first option that fails.
- Otherwise it launches `powertamer.exe --background` (§4), plus the location options and any
  startup input decision 2 adds. `--background` means: start the core if none runs; if one
  already runs (a race with another launch), exit at once with `already_running`, never opening
  or focusing the settings window. When the launch loses that race, `pwrtmr start` connects to
  the winning core and applies its options over the pipe as in the already-running case above,
  since that core may have read its settings before the standalone write.
- By default it waits until the core answers the handshake (default timeout 15 s), then prints
  `status=started core_version=<semver>`; on timeout, `status=timeout stage=starting`, exit 12.
  `--no-wait` returns once the process exists.
- Launch options fall into three kinds:
  - **Saved settings** (`--set <section>.<field>=<text>` or `--set <section>.<field>:=<json>`,
    and shortcuts such as `--keep-awake on`): written through the internal channel **before** the launch, so the core
    starts with them. They persist; the help says so.
  - **Transient state that must hold from the core's first decision** (today only `--paused`):
    ADR 0004 starts a core in `Away` at once when the session is locked or remote, so a pause sent
    after the handshake can arrive too late. It reaches the core through the internal startup input of decision 2C.
  - **After start** (`--open [<page>]`): the `open` request of §7, sent once the core answers.
- One-off debug tier overrides (`tiers.override_*`) are not launch options; they stay `action`
  commands on a running core.

### 7. `open`

```text
pwrtmr open [<page>]
```

- `<page>` is one of the settings window's pages, which are section identifiers (`status`,
  `general`, `keepAwake`, `tiers`, `monitors`); without it the window opens where it would from
  the tray.
- `pwrtmr` sends `section.action` `core.open_ui` (in the `status` section) with
  `params: { "page"?: string }`. The core launches `powertamer-ui` on that page, or, if it is
  already open, sends it a "show page" signal so it shows that page and comes forward. The
  second-launch rule (#347) uses the same action without a page. During an update the action
  answers `update_in_progress`.
- `open` and `start --open` are the only commands allowed to bring the window forward. `pwrtmr`
  calls `AllowSetForegroundWindow` for the **core's** process (known from the pipe) before it
  asks, and the core passes the right on to `powertamer-ui` when it launches or signals it.
  Windows grants that right only while `pwrtmr` itself may set the foreground; when it may not (an
  agent running in the background), the window opens or switches page without taking focus. The
  core answers `core.open_ui` with whether the window came to the foreground, as the settings
  window reports it, and `open` prints `focused=true` or `focused=false`, exit 0 either way.
- With no core running, `open` answers `not_running`, exit 10; `pwrtmr start --open` starts the
  core first. An unknown page answers `unknown_section`, exit 11.

### 8. Command grammar, output and exit codes

*Extended on 2026-12-22 by [ADR 0042](0042-pwrtmr-hardware-and-signals.md#decision): a
`hardware` command reads `hardware.describe` online only; `watch` takes `--signals`, `--interval`
and `--per-core` to select telemetry signals, with the reason `no_signal_accepted` (exit 5) and
`status=unsupported reason=no_telemetry` (exit 13). Every other rule of this section stands.*

```text
pwrtmr [global options] <command> [arguments]
```

Global options: `--json`, `--kv` (forces `key=value` lines whatever the output setting, §13),
`--timeout <seconds>`, `--help`, `--version`, and the location options
`--config-dir`, `--journal-dir`, `--log-dir`, passed to `powertamer.exe` in standalone mode and to
`start`. With a core running, a location option answers `status=refused reason=core_running`,
exit 5, because the running core's locations are fixed. On non-stable builds,
`--mock-pipe <tag> [--mock-profile conformance|exploratory]` (default `conformance`; the mock's
`hello` check requires the profile to match) talks only to that isolated mock core (ADR 0018) and
never runs standalone, so it never touches real settings or the journal; no answer gives
`not_running`, exit 10.

| Command | Online (pipe) | Standalone (`--request`) | Slice |
|---|---|---|---|
| `status` | `section.get status` summary, `running=true` | `core.status`: `running=false` | #342 |
| `quit` | `core.quit` (§5) | `status=not_running`, exit 0 | #342 |
| `start` | `status=already_running`, exit 0 | launches the core (§6) | #357 |
| `open [<page>]` | `core.open_ui` (§7) | `not_running`, exit 10 | #359 |
| `sections` | `section.list` | `section.list`, saved | #343 |
| `get <section> [<field>...]` | `section.get` | `section.get`, saved | #343 |
| `set <section> <field>=<text> \| <field>:=<json>...` | `section.patch` `override` | `section.patch`, saved | #343 |
| `reset <section> <field>...` | `section.patch` `inherit` | `section.patch`, saved | #343 |
| `release <section> <field>...` | `section.patch` `release` | `requires_core`, exit 10 | #343 |
| `actions [<section>]` | descriptors with `allowed` / `unavailable_reason` | `requires_core`, exit 10 | #343 |
| `action <action_id> [<key>=<text> \| <key>:=<json>...]` | `section.action` | offline subset (§3) | #343 |
| shortcuts: `pause`, `resume`, `keep-awake on\|off`, `locale`, `theme`, `monitors list`, `monitors opt-in\|opt-out <resource_id> [--wake-at-lock true\|false]` | matching action or patch | matching offline method | #344, #358 |
| `restore-owned`, `uninstall`, `forget <record_id\|all>` | refuse `core_running`, exit 5 (as today) | `offline.*` methods | #358 |
| `autostart on\|off\|status` | runs standalone (no core state) | `offline.autostart` | #358 |
| `path on\|off\|status` | `general.set_cli_path` action, or `section.get general` for `status` (§13) | `offline.path` | #370 |
| `logs path\|show\|follow\|export <file.zip>` | the core reads its log files and answers (`follow` through `events.subscribe`) | `offline.logs` (`path`, `show`, `export`); `follow` answers `requires_core`, exit 10 | #378 |
| `watch [<section>...]` | `events.subscribe`; one line or JSON object per event; exits with `status=stopped`, exit 0, when the core closes the pipe, and never reconnects | `requires_core`, exit 10 | #345 |
| `do` / `undo` | ADR 0006 `lease.*` hooks, unbound leases | `requires_core`, exit 10 | #346 |
| `shell [--batch] [--stop-on-error]` | one connection for the session (§15) | each line runs standalone (§15) | #394 |

- **Values:** `field=value` always sends a string; `field:=<json>` sends a JSON value (number,
  `true`, `false`, `null`, array, object, or a quoted string). PowerShell 5.1 strips embedded
  quotes from native arguments, so the string form never depends on quoting.
- `set`, `reset`, `release` and `action` accept `--expect-revision <n>` (`expected_revision`) and
  `--profile <id>` (`profile_id`). A keyed resource entry, such as a monitor, takes
  `--resource <resource_id>`, and `pwrtmr` builds the patch key the section's contract in
  `powertamer-contracts` defines for that entry; `docs/cli.md` shows each shape.
- The generic verbs are the contract; shortcuts are thin aliases that expand to a generic verb.
  The action verb is `action`, not `do`, because ADR 0006 §2 gives `do` and `undo` to the lease
  hooks. `forget <record_id|all>` is the journal command of ADR 0005 and stays standalone; the
  online `monitors.forget_record` (by resource) is reached with `action`.
- **`logs`** (the option the owner chose in the logging audit, #372): `pwrtmr` never opens a log file
  itself. With a core running, the core reads its files and answers over the pipe; without one,
  or with a core that does not answer (§2), `powertamer.exe --request` reads them under its own
  rules. The core reads off its message loop (ADR 0005 §5), under its own 10 s deadline instead of
  ADR 0006's 2 s default.
  - `logs path` prints this session's log folder and the other log folders.
  - `logs show [--level warn|error] [--run current|<id>] [--since <duration>] [--event <pattern>]
    [--source core|ui|cli] [-n <count>]` prints at most `-n` matching lines (default 200, at most
    2,000), oldest first, across the active file and its archives. The core trims the answer to
    fit one frame (256 KiB, ADR 0006 §2) and then adds `truncated=true` and the id of the first
    line it left out, so a caller can page on with `--since`.
  - `logs follow` takes the same filters, needs a running core, and subscribes to a new
    `log.line` event topic (an extension of ADR 0006 §2) that is droppable like
    `telemetry.sample`: a slow reader loses the oldest lines and gets a `dropped=<n>` record with
    the next line it receives, never `slow_client`.
  - `logs export <file.zip>` builds the redacted report of the Diagnostics section (#379).
    `pwrtmr` turns the argument into an absolute local path from its working directory
    (`GetFullPathNameW`) and refuses device names, alternate data streams and `\\?\` or UNC
    paths (`invalid_arg`, exit 2). The core (or `powertamer.exe --request`) creates the file with
    create-new semantics, answers `status=refused reason=file_exists`, exit 5, when it exists,
    deletes a partial file on failure, and answers with the path and the report's preview in one
    answer (`preview` in `--json`, one `preview_line=` record per line otherwise). `pwrtmr`
    itself still writes no file.
  - Output follows this section (`key=value` by default, `--json`, language-neutral codes). The
    recovery commands that #358 moves behind `pwrtmr` keep their own log on the
    `powertamer.exe` side (#372).
- `monitors list` prints the same keys in both modes where they exist, plus `source=live` or
  `source=saved`; `docs/cli.md` lists both shapes.
- Unknown commands and malformed arguments answer the existing usage codes (`missing_arg`,
  `invalid_arg`, `unknown_arg`, `conflicting_args`) with exit 2.

**Output.**

- Default: one record per line, space-separated `key=value` pairs with language-neutral codes, as
  today's offline commands print. A value that contains a space, `=`, `"`, `\` or a control
  character is written as a JSON string literal.
- `--json`: standard output carries exactly one JSON object
  (`{"status": ..., "reason"?: ..., "result"?: ..., "details"?: ...}`), or one object per line for
  `watch`, `logs follow` and `shell --batch` (§15). Core `details` pass through unchanged.
- Diagnostics go to standard error; scripts read standard output only.
- Help (`--help`, `<command> --help`) is localized through the en and fr catalogs (ADR 0003,
  ADR 0010). Machine output is never localized.

**Exit codes.** Codes 0 to 5 are shared by every command. 0, 2, 3 and 5 keep today's meanings;
4 narrows to "done in part", and 1 takes today's failed writes. 6 to 9 are left to
command-specific outcomes (today only `uninstall`'s combined outcomes, unchanged); new shared
outcomes start at 10.

| Code | Meaning |
|---|---|
| 0 | Done |
| 1 | Failed: an operating-system call, a failed write (`degraded` / `not_persisted`), or an unexpected error (`internal_error`; `invalid_frame`, `invalid_utf8`, `invalid_json`, `handshake_required` and `slow_client`, which mean a bug in `pwrtmr`) |
| 2 | Usage: unknown command, missing or invalid argument |
| 3 | Done but unverified (restoration not verified, quit answer lost, `degraded` / `uncertain`) |
| 4 | Incomplete: done in part, something left unresolved (`degraded` / `persisted_apply_failed`) |
| 5 | Refused: the current state forbids it (`core_running`, `action_unavailable` for a state reason, `revision_conflict`, `unauthorized_writer`, `lease_conflict`, `lease_not_found`, `queue_full`, `config_locked`, `update_in_progress`, `quit_in_progress`, `file_exists`, `path_limit`, `not_installed`, `job_no_breakaway`) |
| 6–9 | Command-specific (documented per command; `uninstall` keeps 6 to 9) |
| 10 | Needs a running core, or the core does not answer (`not_running`, `core_not_answering`, `requires_core`) |
| 11 | Rejected value (`invalid_params`, `out_of_bounds`, `invariant_violation`, `unknown_section`, `action_unavailable` / `unknown_action`) |
| 12 | Timed out (`timeout`, `cancelled`, or a wait that ran out) |
| 13 | Incompatible or unsupported (`version_mismatch`, peer check failed, `unknown_method`, `action_unavailable` / `module_unimplemented`) |

Mapping: `pwrtmr` maps by `error.error_code`; for `action_unavailable` it maps by
`unavailable_reason`, and for `degraded` by its write outcome, as the table shows. Any code or
reason it does not know maps to 5. Changes against today's flags: the `--autostart` failure that
exits 6 becomes 1; a failed write of `--keep-awake`, `--opt-in`/`--opt-out` or `--forget`, and
`config_dir_unavailable`, which exit 4 today, become 1, since 4 now means "done in part".

### 9. What `powertamer.exe` keeps on its own command line

- No arguments: start the core from the Start menu or another manual launch. When it is
  already running, open or focus Settings (#347), unless the tray icon is visible and the
  user chose `second_launch=nothing`. When the icon is hidden always open or focus Settings
  so the user can return to the app (spec Principle 9). Keep the saved preference.
- `--background`: start the core for `pwrtmr start`, logon and maintenance starts. Never
  open or focus a window, even if a manual launch wins the singleton race (§6).
- `--request`: the internal channel (§3).
- `--version`: ADR 0009 §1 build identity, used by release checks. `pwrtmr --version` prints its
  own line in the same format and, online, the core's.
- `--config-dir`, `--journal-dir`, `--log-dir`: startup locations for development and tests.
- The mock options (`--mock`, `--mock-pipe`, `--mock-profile`, `--mock-state`, `--tray`), which
  the settings window's mock launcher and the development scripts pass (ADR 0018, 0028, 0029).
- `--help`: a short text that names `pwrtmr` for commands.
- `--start-paused`, the internal startup input of decision 2C.

The old offline action flags leave the user-facing surface of `powertamer.exe`; decision 1A
removes them in #358. Register the logon task with exactly `--background`. Update task validation
in the same slice. Recognize legacy no-argument tasks only under the existing ownership
checks and migrate them when updating registration. Preserve disabled state and reject
other arguments or foreign tasks. An old unmarked launch remains indistinguishable from
a manual one until migration.

### 10. Agent use

The command line serves setup, state and automation; it is not evidence that the interface works.
Which to use depends on the goal:

- **Reaching a state or a page** (start the core, set a setting, open the Monitors page to take a
  screenshot of it): an agent may use `pwrtmr`, including `open <page>`.
- **Testing what the interface does** (a button, a toggle, a dialog, keyboard navigation, what a
  person sees after an action): the agent drives the real settings window as a person would, by
  clicking and typing, and takes its screenshots there. Setting the same value with `pwrtmr` does
  not test the control.

This rule lands in `apps/ui/AGENTS.md` and in `docs/cli.md` with the `open` slice (#359).

### 11. Packaging and reaching `pwrtmr`

- `pwrtmr.exe` is a new binary target in the same workspace, with the same release profile. It
  ships in the portable ZIP, the NSIS installer's file list, and the signed manifest's `files[]`
  (ADR 0034 §2), at the same relative path in all three, so that portable and installed copies
  have one layout. Its build identity follows ADR 0009 §1.
- `pwrtmr.exe` lives in the ADR 0034 install folder, in its `cli\` subfolder (decision 3D). It uses the `powertamer.exe` of the install folder: its own folder, or its parent
  under 3D; never one found through `PATH`.
- While a `pwrtmr` process runs, its file is in use, and `pwrtmr` takes no `update.lock`, so
  nothing else keeps it out of the way of a copy. `pwrtmr` commands are short, except `watch` and
  `do`, which exit when the core closes their pipe, and `shell` (§15), which outlives a core but
  exits when an update drains it.
  - The updater's swap treats an in-use `pwrtmr.exe` like any other file it cannot replace (fail
    closed, ADR 0009 §3). A shell connected to a core that enters `updating_draining` prints that
    an update is waiting for it and exits 0, so it never holds the swap back.
  - The NSIS installer hook, after it has stopped the core (§5), waits up to 5 s for every running
    `pwrtmr.exe` of the install folder to exit. Under `escalate` it then terminates those that
    remain in its own session (an open shell loses its session; `pwrtmr` writes no file and holds
    no lock, so nothing else is lost); under the other `install_stop` values it aborts with ADR
    0034's code 2 before it copies anything.

### 12. Reference documentation

- `docs/cli.md` is the user reference: synopsis, every command and option, output keys, and the
  exit-code table. Its command part is generated from `pwrtmr`'s command table, and its section,
  field and action part from `powertamer-contracts`. A CI step regenerates it and fails on any
  difference, without network or LLM.
- `docs/cli.md` has a separate "Internal interface" part for §3 and the internal arguments of
  §9, marked as not user commands, and the agent rule of §10.
- The README's command examples, `crates/powertamer/README.md` and `docs/releasing.md` point to
  `pwrtmr`.

### 13. Settings: the decisions above are defaults

The owner wants every behavior this ADR decides to be a user setting, with the decision as its
default. Each setting below is a field of the `general` section (ADR 0006), settable with
`pwrtmr set general <field>=<value>`, and validated by the core like any other field. Everyday
settings also have a control in the Settings page. **Advanced** settings have none, by the
owner's choice of 2026-12-18: they are changed with `pwrtmr set` (online or standalone), or by
editing the configuration file while PowerTamer is stopped, under the rules of the
advanced-settings ADR (#380). Each setting has its issue.

| Setting | Default (decision) | Other values | Where | Issue |
|---|---|---|---|---|
| `install_stop`: how a manual install or an uninstall stops a running core | `escalate`: the four steps of §5 (5C) | `no_terminate` (stops after `WM_CLOSE`, else code 2); `clean_only` (code 2 unless the clean quit succeeds, 5A) | advanced; read by the installer hook as §5 says, `escalate` when that read fails | #367 |
| `update_stop`: whether an automatic update may quit when restoration is not clean | `clean_only` (§5) | `quit_anyway`: the updater runs the routine at the `require_swap_safe` level (§5 step 4) and goes on when `restoration` is `restored_unverified`, `incomplete` or `unavailable`; it still aborts when a worker is in flight or the settings window did not exit, and never uses `WM_CLOSE` or termination | advanced | #368 |
| `cli_output`: output of `pwrtmr` on a console | `key_value` (4A) | `text` (translated sentences, 4B) | advanced; `--json` and `--kv` always override it | #369 |
| `cli_timeout`: default wait of a command once the core has answered | unset (`inherit`): each command's own default (§5, §2) | seconds, from 5 to 300; for `quit` never below 30 s, the quit routine's bound | advanced; `--timeout` always overrides it | #381 |
| `cli_on_path`: the `cli\` folder in the user's `PATH` | `true` (3D) | `false` | installer checkbox, Settings (General page, Command line group), `pwrtmr path on\|off\|status` (action `general.set_cli_path`) | #370 |
| `second_launch`: a launch without arguments while a core runs | `open_window` (#347) | `nothing` (visible tray icon only) | Settings (General page) | #371 |

- `cli_output` applies only when standard output is a console (`GetConsoleMode` succeeds on it).
  When standard output is redirected or piped, `pwrtmr` prints `key=value` whatever the setting,
  so scripts and agents always read the fixed keys without a flag (decision 6). The value reaches
  `pwrtmr` in the `welcome` capabilities online and in the `--request` answer standalone (an
  extension of ADR 0006 §2), so it costs no extra round trip. `text` needs an en and fr catalog
  key for every result line, decision 4B's cost, added with #369.
- `cli_timeout` also reaches `pwrtmr` only in a core's answer, so it never changes the wait for a
  first answer (connecting, `core_not_answering`, `start`'s handshake), which keeps each
  command's default.
- `cli_on_path` is not stored: `HKCU\Environment` is its source of truth, and reads and
  `path status` report whether the entry is there; `pwrtmr set general cli_on_path=…` runs the
  `general.set_cli_path` action. A write is made by the core,
  `powertamer.exe --request` or the installer, followed by `WM_SETTINGCHANGE`; the caveats of
  decision 3 apply, and a `PATH` that would exceed its limit is left unchanged and answered
  `path_limit`. `path on` refuses with `not_installed` (ADR 0034 §1) for a copy that is not the
  installed build, such as one extracted from the ZIP. On an upgrade the installer's checkbox
  starts from whether the entry is there, and a silent install keeps it as it is. Uninstall
  removes the entry whatever its state.
- `second_launch=nothing` amends ADR 0006 §3, only while the tray icon is visible. Explain the
  exception in General and retain the choice when the icon is hidden (§9).
- Some behaviors stay fixed because scripts, agents or safety depend on them; owner decision 6
  lists them with their reasons, and the owner kept them fixed.

### 14. Parity with the interface: the command line grows with every feature

The owner wants every function, button and option of the interface, the settings window and the
tray menu, to be drivable from the command line in the end, so that an AI agent can control
PowerTamer headless (for development dogfooding, and for advanced users who want an LLM to help
with configuration) without an LLM inside the application (2026-12-18). The commands of §8 are
therefore a floor, not a closed list.

- **The rule.** Everything the interface does that changes PowerTamer's state, starts a
  PowerTamer operation, or reads PowerTamer's state or data goes through a field or an action of
  the core's contract (`powertamer-contracts`, ADR 0006), or, where no core is involved, an
  offline method of §3 (as `autostart` and `path` do). `pwrtmr`'s generic verbs (`get`, `set`,
  `reset`, `action`) then reach it with no code in `pwrtmr`, and `docs/cli.md`, generated from the
  same contracts (§12), documents it. The exceptions are:
  - presentation of the window itself: scrolling, size and position, focus, title, the theme
    applied from the saved setting, open dialogs and unsaved input, which page is shown (reached
    with `open <page>`, §7), and what it reads from Windows only to draw itself (accent colour, its
    own launch identity);
  - development-only paths that a stable build does not contain (mock launch, exploration);
  - desktop helpers that change no PowerTamer state, each listed with its reason in the check.
- **New features.** The issue or ADR of every new feature names the contract fields and actions it
  adds. A shortcut verb (§8) is optional and comes later if it helps.
- **The check.** A deterministic CI script (`scripts/check-cli-parity.py`, no network, no LLM)
  lists every permission granted in `apps/ui/src-tauri/capabilities*/*.json` (app commands and
  Tauri's own `core:*` permissions), every command in `build.rs` and `generate_handler!`, every
  `invoke(...)` call in `apps/ui/src` (a call whose command is not a string literal fails), every
  `@tauri-apps/*` import, every use of `localStorage`, `sessionStorage` or `indexedDB`, and every
  tray `MenuAction`. It fails on any entry that its allowlist does not class under one of the
  exceptions above or as "forwards a contract request" or "offline method", and on an allowlist
  entry that no longer exists.
- **Today's gaps.** On `dev`, two commands do work in the settings window's own process:
  - `identify_monitors` draws the monitor numbers on screen. #393 moves it behind a core action
    (`monitors.identify`) whose stated purpose is that visible effect: the labels never take focus
    (`WS_EX_NOACTIVATE`), so the action joins §1's exceptions, and `docs/cli.md` lists it as one
    that shows something;
  - `open_display_settings` opens Windows' display settings, which is not PowerTamer's state;
    the check classes it as a desktop helper (a script opens `ms-settings:display` itself).
- **Where the rule lands.** `AGENTS.md`, `apps/ui/AGENTS.md` and `docs/cli.md`, with #393.
- **Agents.** Driving PowerTamer headless is reaching a state (§10), so the agent-use rule is
  unchanged: testing what the interface does still means clicking it.
- **Later surfaces.** A local MCP mode of `pwrtmr` that exposes the same commands as tools to the
  user's own LLM client is evaluated in #395. It would be a thin adapter over the same commands
  and contracts, with no engine logic, as #202 asks of RenderRail's surfaces; this ADR decides
  nothing about it.

### 15. `shell`: a console without relaunching `pwrtmr`

```text
pwrtmr [global options] shell [--batch] [--stop-on-error]
```

By owner decision 7 (option A), only `pwrtmr shell` opens the console. `pwrtmr` without a command
prints the help on standard error and exits 2 (`missing_arg`, §8), so a script that forgets its
arguments fails at once instead of waiting for input.

- **Session and lines.**
  - Global options given before `shell` apply to the whole session; a line may override `--json`,
    `--kv` and `--timeout` for itself. `--mock-pipe`, `--mock-profile` and the location options are
    session-only: typed on a line they answer `invalid_arg`, exit 2. A session with `--mock-pipe`
    never runs a line standalone: with no mock core answering, each line answers `not_running`,
    exit 10, as a one-shot command does (§8).
  - A line is split into arguments with the Windows command-line rules (`CommandLineToArgvW`) and
    read as UTF-8 (a byte-order mark is ignored); an empty line or one starting with `#` is
    skipped; a line over 256 KiB answers `invalid_arg`. Each line is a command of §8 without the
    `pwrtmr` prefix, with the same grammar, output keys and exit codes; `shell` itself is refused.
  - Each line chooses online or standalone afresh, as a one-shot command does (§2). The session's
    connection opens on the first online line and closes after 30 s without a line, so an idle
    shell holds none of the core's pipe instances (ADR 0006 §2). A line whose write could not be
    sent reconnects or goes standalone; a write that was sent and whose answer is lost is never
    sent again, and the line reports `status=unknown reason=answer_lost`, exit 3.
  - After a `version_mismatch` (a new build was installed), the shell says it must be restarted and
    exits 13. When its core enters `updating_draining`, it exits 0 (§11).
- **Interactive mode** (standard input is a console, no `--batch`):
  - completion of commands, sections, fields and actions comes from `pwrtmr`'s command table and
    the identifiers in `powertamer-contracts`; when a core answers, its descriptors (`section.list`,
    action descriptors with `allowed`) narrow it to what that core offers;
  - history is kept in memory for the session only, because `pwrtmr` writes no file;
  - `help` and `<command> --help` print the localized help (§8);
  - `exit`, or end of input (Ctrl+Z then Enter), leaves the shell. `quit` keeps its meaning and
    stops the core, and the shell's opening line says so;
  - `watch` and `logs follow` run until Ctrl+C, which returns to the prompt; Ctrl+C during any other
    line stops waiting and returns to the prompt, and a late answer is discarded by its
    `correlation_id`;
  - an error prints its result and never ends the shell; the background rule (§1) holds.
- **Batch mode** (`--batch`, or standard input that is not a console), for agents and scripts:
  - one command per line on standard input, one JSON object per line on standard output:
    `{"line": <n>, "exit": <code>, ...}` followed by the fields of that command's `--json`
    object (§8); `--kv` and `--json` on a line are accepted and ignored; `help`, `--help` and
    `--version` lines answer one object with the text in `text`; `watch` and `logs follow` answer
    `invalid_arg`, exit 2;
  - `--stop-on-error` stops at the first non-zero exit;
  - the process exits 0 when every command exited 0, otherwise with the first non-zero code.
- The shell adds no command and no behavior of its own: each line goes through the same code
  path as the one-shot command. Slice: #394.

## Rejected alternatives

- **Keep every command in `powertamer.exe`.** The release build is a GUI-subsystem program, so
  terminals don't wait for it without workarounds; switching it to the console subsystem would
  flash a console window at every logon start.
- **A `powertamer.com` twin beside `powertamer.exe`.** `cmd` prefers `.com` when the extension is
  omitted, but PowerShell resolution, the logon task and the installer handle the pair
  inconsistently, and two programs with one name confuse support.
- **`pwrtmr` with its own copy of the engine's offline code** (validation, locks, journal).
  Rejected by the owner's principle: two implementations of one rule drift, and the settings
  window and the command line could disagree on what is valid.
- **`pwrtmr` writing configuration files directly while a core runs.** It would race the core's
  writes and bypass its validation.
- **Parsing today's `key=value` output of the offline flags inside `pwrtmr`.** Every new offline
  method would need its own parser; one request channel reuses the protocol's envelopes and error
  codes.
- **`pwrtmr` taking `update.lock`.** It would put lock code in the interpreter; the
  `powertamer.exe` it launches takes the lock instead.
- **Sniffing JSON in `field=value`.** A string field could never be set to `123`, `true` or
  `null` from PowerShell 5.1.

## Consequences

- One grammar, one output contract and one exit-code table for every terminal command, whatever
  mode it runs in.
- The engine keeps sole ownership of validation, locks and files; `pwrtmr` can be tested against
  the mock core (`--mock-pipe`) and a fake `--request` runner without Windows hardware.
- `powertamer.exe` gains the internal channel and the `--background` form, and loses its
  user-facing offline flags. Every mention of those flags moves: README,
  `crates/powertamer/README.md`, `docs/releasing.md`, the release notes template in
  `.github/workflows/release.yml`, the help catalogs `locales/{en,fr}/cli.ftl`, the tray message `tray-status-autostart-uninstall-retry` (en
  and fr), the settings mockup, and tests.
- The real core must implement `core.quit` and the shared quit routine with its outcome and
  `require_clean` mode (#342), and `core.open_ui` with the "show page" signal, shared by #347,
  `open` and `start --open` (#359). The core's startup wait on the configuration lock grows from
  200 ms to 2 s (#358). The real core also implements `monitors.set_opt_in` (with
  `wake_at_lock`), `tiers.pause` and `tiers.resume`, which answer `module_unimplemented` today,
  through an action dispatch that takes structured parameters rather than the one-argument path
  the implemented actions use (#344).
- Every slice tests the background rule: with the settings window open and another program in
  front, its commands leave the foreground window unchanged and do not move the settings window.
  The quit slice (#342) also tests that `quit` closes the window without bringing it forward
  first, and that `quit`'s default timeout stays above the core's quit bounds.
  Test both installer attempts, user and updater stops, joined requests and refused exits
  with a pending lighting restore. For #347 and #371 cover both icon states, both saved
  choices, a logon race, and migration of disabled and enabled owned tasks.
- A standalone command costs one short `powertamer.exe` launch; online commands cost one pipe
  round trip.
- The installer hook (`installer-hooks.nsh`, ADR 0034) grows its pre-checks, the ordered stop,
  the restart of a core it ended and, at uninstall, the call to `pwrtmr restore-owned` (#342,
  #367).
- Every new feature names its contract fields and actions, and a CI check keeps the interface
  from gaining a function the command line cannot reach (§14, #393); `pwrtmr shell` adds an
  interactive console and a batch mode for agents on the same code path (§15, #394).
- Six settings (§13, #367 to #371, #381) join the `general` section, two of them in the
  Settings page and four advanced (#380); each
  slice that implements a behavior implements its setting or leaves its issue open.

## Claims to verify

1. A GUI-subsystem `powertamer.exe` launched by `pwrtmr` with redirected standard handles
   (`STARTF_USESTDHANDLES`, `CREATE_NO_WINDOW`) writes to those handles when `--request` skips
   `AttachConsole`.
2. `pwrtmr` launched from PowerShell 5.1 and 7, `cmd` and Windows Terminal waits and sets
   `$LASTEXITCODE` / `%ERRORLEVEL%`, and shows no busy cursor during standalone commands.
3. `GetNamedPipeServerProcessId` plus `OpenProcess(SYNCHRONIZE)` gives `pwrtmr` a handle it can
   wait on for a core of the same user and session.
4. The core can run the quit routine, answer, and only then close its listeners without blocking
   its message loop beyond ADR 0005 §4's bounds; concurrent quits from the tray and the pipe get
   one answer.
5. With the core's startup wait extended (§2), a core started during a standalone write starts
   with the written settings and never runs with its configuration unavailable.
6. `CREATE_BREAKAWAY_FROM_JOB` lets a core started from a terminal or agent job survive the job's
   end; when the job forbids it, `start` refuses as §4 says.
7. With the settings window open and another program in the foreground, commands other than
   `open` leave the foreground unchanged; `open` brings the window forward when `pwrtmr` holds
   the foreground right, and reports `focused=false` otherwise.
8. A `pwrtmr start --paused` from a locked or remote session holds the pause from the core's
   first tier decision through the internal startup input of decision 2C.
9. The NSIS installer installs and removes `pwrtmr.exe` (in its subfolder under decision 3D), and
   the ADR 0034 §2 CI check sees it in both `files[]` and the installer list, once ADR 0034 §2
   allows the `cli\` entry under decision 3D.
10. A process terminated at any point of a journal, configuration or keep-awake write (step 4 of
    the installer hook, §5) leaves the previous or the new file, never a torn one, and a leftover
    `*.json.tmp` is ignored or removed at the next start; a core terminated during an in-flight
    `SetVCPFeature` exits within the hook's 5 s wait, or the hook treats it as surviving; and the
    core the hook starts again restores a monitor the old one left off under ADR 0005's startup
    rules.
11. The core the installer hook starts again (§5) runs with the user's normal token, outside the
    installer's job and without its console, as a core started by the logon task does, both for
    an interactive and a silent install.

## Owner decisions

The owner chose 1A, 2C, 3D and 4A on 2026-12-18, the options this ADR recommends, and chose 5C,
their own proposal, the same day; the sections above follow them. The other options stay listed for the record.
Later that day the owner asked that every behavior decided here be a user setting with the
decision as its default: 3D, 4A and 5C are the defaults of the settings in §13. The owner then
kept fixed the behaviors decision 6 lists, and chose to make the most technical settings advanced
(no control in the interface, #380). That evening the owner asked that the command line be
extensible to every function of the interface (§14) and chose 7A for the console (§15).

1. **The old offline flags of `powertamer.exe`** (`--list-monitors`, `--opt-in`, `--opt-out`,
   `--keep-awake`, `--restore-owned`, `--autostart`, `--uninstall`, `--forget`).
   - **A. Remove them in the slice that adds their `pwrtmr` commands (#358). Recommended.** No
     release is published, so nothing outside this repository depends on them; every caller
     inside it moves in the same PR. One way to do each thing from the first release on.
   - **B. Keep them one release as hidden aliases** that print a deprecation line on standard
     error, then remove them. Costs a second parser and help text for a release, for users who
     don't exist yet.
   - **C. Keep both surfaces permanently.** Two documented ways to do the same thing, which the
     owner's principle rules out.
2. **How `start --paused` reaches the core.**
   - **A. Over the pipe after the core answers.** No new startup input, but a core started in a
     locked or remote session may already be in `Away` when the pause arrives.
   - **B. A startup input for every launch option.** No gap, but `powertamer.exe` grows a second
     option surface that duplicates `pwrtmr`'s.
   - **C. Hybrid. Recommended.** Saved settings are written before launch (§6), `--open` goes
     over the pipe, and only transient state that must hold from the first decision gets an
     internal startup input; today that is `powertamer.exe --background --start-paused`,
     documented under "Internal interface". It amends ADR 0004's startup resolution: a core started
     paused resolves its first tier as paused.
3. **How a terminal finds `pwrtmr`.** Any folder added to the user's `PATH` is user-writable, so
   every process of that user, elevated ones included, then searches a folder that same-user code
   can write to; and NSIS can truncate a long `PATH`.
   - **A. The installer adds the install folder to the user's `PATH`** and removes it on uninstall.
     `pwrtmr quit` works in any terminal, but `powertamer.exe`, `powertamer-ui.exe` and
     `uninstall.exe` also become reachable by name.
   - **B. Nothing on `PATH`.** Scripts call the full path, for example
     `& "$env:LOCALAPPDATA\PowerTamer\pwrtmr.exe"`. No change to the user's environment.
   - **C. A checkbox in the installer** for A, on by default. One more installer page and test.
   - **D. A `cli\` subfolder holding only `pwrtmr.exe`, added to the user's `PATH`.
     Recommended.** `pwrtmr` works in any terminal and is the only PowerTamer program reachable
     by name; the `PATH` risk above remains but is limited to one folder PowerTamer installs and
     removes. Cost: ADR 0034 §2 allows only plain file names in `files[]` today, so this option
     amends it to allow exactly one subfolder entry, `cli\pwrtmr.exe`, with the same archive
     checks.
4. **Default output for people.**
   - **A. Language-neutral `key=value` lines, plus `--json`. Recommended:** the same text for
     scripts and people, nothing to translate but the help, and it matches today's offline
     commands.
   - **B. Translated sentences by default, `key=value` with `--porcelain`.** Friendlier to read,
     but every result line needs catalog keys in English and French, and scripts must remember the
     flag.
5. **Whether a manual install requires a clean quit** (§5; the updater does by default,
   `update_stop`). An abort
   keeps ADR 0034's code 2.
   - **A. `pwrtmr quit --require-clean`.** The installer refuses to run while a monitor PowerTamer
     turned off has not been restored, and the user keeps a running core; they retry later.
   - **B. A plain `pwrtmr quit`.** The core always quits, as `WM_CLOSE` does today; the outcome is
     only reported, and a monitor left off is recovered by the next core start (ADR 0005).
   - **C. An ordered fallback, chosen (owner's proposal), as the default of the `install_stop`
     setting (§13, #367), where A and a middle value stay available.** Clean quit first, then a plain quit,
     then `WM_CLOSE`, then termination of the core's processes in the installer's session (§5).
     A broken clean stop can never block the install that fixes it, and the clean path still
     runs whenever it works. Cost: up to about a minute and a half in the worst case, counting the
     hook's own waits, and a terminated core reports no outcome; the hook starts the core again,
     which restores what it left off.
6. **Behaviors this ADR keeps fixed** rather than making them settings (§13). The owner kept
   them fixed on 2026-12-18 for the reasons given.
   - **Background by default** (commands other than `open` never show or focus the window, and an
     action that shows something, such as `monitors.identify`, never takes focus): a
     setting would make the same script steal the foreground on one machine and not another;
     anyone who wants the window passes `--open` or runs `open`.
   - **Exit codes, output keys and the grammar:** they are the contract scripts and agents
     parse; a setting would break them silently. `cli_output` changes only what a console shows,
     never redirected output (§13).
   - **Safety limits:** the installer never terminates another Windows session's processes;
     `pwrtmr` inherits no handles into the core and takes no `update.lock`; `--mock-pipe` never
     runs standalone and never posts `WM_CLOSE`; the updater never terminates the core, and never
     swaps files while a worker is in flight or the settings window runs; the installer hook never
     stops a core during an automatic update, and starts again a core it ended (§5). Each protects
     against data loss, a monitor left off, or acting on the wrong core, which no user choice
     should undo.
   - **Internal mechanisms** (decisions 1A and 2C, the internal request channel): they change no
     behavior a user sees.
   - **The agent-use rule (§10):** a rule for agents working on the repository, not a behavior
     of the application.
   - **The shell's grammar and batch format (§15):** the same contract as one-shot commands, which
     agents parse; and the parity rule (§14), which keeps every function reachable.

   Timeouts, first kept fixed, became the advanced `cli_timeout` (§13); `--timeout` still
   overrides it, so a script that passes it waits the same everywhere. The output's keys stay
   fixed whatever `cli_output` says, because a redirected output always uses them.
7. **How the console opens** (§15). Chosen by the owner on 2026-12-18: A.
   - **A. Only `pwrtmr shell` opens it; `pwrtmr` without a command prints the help.** The most
     predictable for scripts: a script that forgets its arguments fails at once.
   - **B. `pwrtmr` without a command also opens it when run in a terminal**, as `python` does.
     Quicker to type, but a script that forgets its arguments waits for input instead of failing.
