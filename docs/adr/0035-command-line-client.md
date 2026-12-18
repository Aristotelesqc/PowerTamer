# ADR 0035: `pwrtmr.exe`, the command-line interpreter for PowerTamer

- Status: proposed
- Date: 2026-12-18
- Builds on: [ADR 0003](0003-interface-language.md) (language-neutral codes, catalogs),
  [ADR 0004](0004-tier-state-machine.md) (startup tier resolution, pause),
  [ADR 0005](0005-mutation-journal.md) (explicit quit, offline recovery commands),
  [ADR 0006](0006-contracts-protocol-mock.md) (sections, pipe protocol, local tools, hide-tray
  fallback), [ADR 0009](0009-releases-channels-updater.md) (build identity, `update.lock`, install
  step 3), [ADR 0010](0010-message-catalogs.md) (catalog format),
  [ADR 0020](0020-real-core-contract-extensions.md) (write outcomes), and ADR 0034 (installer
  folder and `files[]`, proposed in #329)
- Extends: [ADR 0006](0006-contracts-protocol-mock.md) §2 (a second same-session local client
  besides `powertamer-ui`, and a one-shot internal request channel on `powertamer.exe`) and §1
  (the `core.quit` result)
- Supersedes in part (only if the owner picks option 1A or 1B below): the command names
  `powertamer --restore-owned` and `powertamer --forget` in
  [ADR 0005](0005-mutation-journal.md) §3 and §6, which become `pwrtmr restore-owned` and
  `pwrtmr forget`. Their behavior is unchanged.
- Issues: #341 (this ADR), #340 (parent); slices #342 (quit), #343 (generic verbs and reference),
  #344 (shortcuts), #345 (watch), #346 (`do`/`undo` lease hooks, with #75), #357 (start), #358
  (offline commands), #359 (`open`); related #347 (second launch opens the settings window), #57 (updater)

## Context

The owner wants a complete, documented command line that can replace most actions of the
application, so that scripts, agents, automations and power users can drive PowerTamer beyond
what the interface offers. The first command needed is a clean quit: today the only ways to stop
the core are the tray menu's Quit and a `WM_CLOSE` posted to its hidden window, which the NSIS
installer hook does with `FindWindowW("PowerTamerCoreWindow")` and a 30 s wait.

What exists on `dev` (36365fa):

- `powertamer.exe` carries a set of offline actions as flags: `--list-monitors`, `--opt-in`,
  `--opt-out`, `--keep-awake`, `--restore-owned`, `--autostart`, `--uninstall`, `--forget`, plus
  `--help`, `--version` and the location options `--config-dir`, `--journal-dir`, `--log-dir`.
  They print language-neutral `key=value` lines and use exit codes 0 to 6. Configuration edits
  refuse while a core runs (`status=refused reason=core_running`).
- The release `powertamer.exe` is a Windows GUI-subsystem program that calls
  `AttachConsole(ATTACH_PARENT_PROCESS)` to print. PowerShell and `cmd` do not wait for a
  GUI-subsystem program, so `$LASTEXITCODE` and the output order are lost. That makes it a poor
  target for scripts.
- The real core answers `section.get`, `section.list`, `section.patch`, `section.action`,
  `events.subscribe` and `events.unsubscribe`. Of the actions, it implements
  `tiers.set_enabled`, `keepAwake.set_enabled`, `general.set_locale`, `general.set_theme`,
  `monitors.set_layout_scale` and `monitors.set_layout_anchor`. `core.quit` and the others answer
  `module_unimplemented`.
- ADR 0006 §2 already names short-lived CLI `do`/`undo` lease hooks as local pipe clients, and §3
  requires that launching `powertamer` again while a core runs opens or focuses the settings
  window. The code does not do that yet (#347).
- ADR 0009 §3 install step 3 aborts an update when restoration fails or times out, or when a DDC
  worker is still in flight, so whatever stops the core must report the restoration outcome.

The owner chose a separate console program named `pwrtmr.exe` (2026-12-18) and set these
requirements (2026-12-18, in French; translated):

- it must work standalone and also talk to a running `PowerTamer.exe`;
- "No core function in pwrtmr, it is only a command-line interpreter. PowerTamer.exe stays the
  seat of the engine and the only connection point of the UI.";
- `powertamer.exe` has no window unless it is launched for one, so `pwrtmr` can call it without a
  window flashing;
- by default a command is transparent and runs in the background: it must not bring an open
  settings window to the front or take focus, unless that is the command's purpose; and the
  command line may also open the window, which is handy for agents.

## Decision

### 1. Roles: `pwrtmr.exe` interprets, `powertamer.exe` decides

- `pwrtmr.exe` is a **console-subsystem** program installed beside `powertamer.exe`. It parses
  the command line, builds protocol requests, sends them, and formats the answers. It holds **no
  engine logic**: no settings validation, no bounds, no journal, monitor, lock or tier code, and
  no direct read or write of PowerTamer's configuration, journal or log files.
- `powertamer.exe` stays the seat of the engine and the only process the settings window
  (`powertamer-ui`) connects to. Every rule about what may be read, written or done, online or
  offline, is enforced there.
- Every command typed in a terminal goes through `pwrtmr`. `pwrtmr` reaches the engine in exactly
  one of two ways, chosen per command as §2 describes:
  - **Online:** over the core's session pipe (ADR 0006 §2), as one more same-user local client.
  - **Standalone:** by launching `powertamer.exe` once through its internal request channel
    (§3), waiting for it, and relaying its answer and exit code.
- The command-line grammar, help text, output formats, exit codes and reference documentation
  belong to `pwrtmr`. The user-facing command line of `powertamer.exe` shrinks to what Windows,
  the installer, the logon task and developers must pass at startup (§8).
- **Background by default.** No `pwrtmr` command opens a window, shows the settings window,
  brings an already open settings window to the front, or takes keyboard focus, unless opening the
  window is the command's stated purpose (`open`, `start --open`). An open settings window may
  still refresh its content when a command changes a setting, as it does for any change.
- Code sharing: `pwrtmr` may depend on `powertamer-contracts` for the wire types, section and
  action identifiers, and the pipe client. It never depends on the engine crate.

### 2. Online or standalone: how `pwrtmr` picks

For each command, `pwrtmr`:

1. Opens the session pipe `\\.\pipe\PowerTamer.Core.v1.s<session_id>`. If it opens, `pwrtmr`
   verifies the server peer as ADR 0006 §2 requires, with the expected image being
   `powertamer.exe` in `pwrtmr`'s own folder, then sends `hello` with client name `pwrtmr` and its
   build version. A mismatched protocol or build answers exit 9 (§7). On success the command runs
   **online**.
2. If no pipe answers, the command runs **standalone**: `pwrtmr` sends the same request through
   the internal channel (§3). `powertamer.exe` then decides, under its own locks, whether the
   request can run without a core:
   - if no core runs, it answers the request from saved state;
   - if a core holds the singleton but its pipe is not answering yet (starting, stopping or
     `updating_draining`), it answers `status=unavailable reason=core_not_answering`;
   - if a core starts while it works, its existing recheck applies and it answers
     `status=refused reason=core_running`.
3. A command that needs a running core (live state, transient actions, `watch`, lease hooks)
   answers `status=not_running`, exit 6, when no core runs. `quit` and `status` are the exceptions
   (§5, §6).

`pwrtmr` never writes a file to decide anything, and never falls back from online to standalone
for a write: when a core runs, every write goes through the pipe, so it cannot race the core's own
writes. This keeps the race rule in one place, the engine: offline writes happen only in
`powertamer.exe`, only under the exclusive configuration lock, and only after it has checked that
no core holds the singleton (the existing `edit_config_offline` rule, generalized to every
section that standalone mode writes).

A write made standalone is saved to the same files the core reads at startup, with the same
schema and revision handling, so the next core start picks it up. Nothing has to merge it into a
live core, because no core was running when it was written.

### 3. The internal request channel of `powertamer.exe`

- `powertamer.exe --request` reads **one** request from standard input and writes **one**
  response to standard output, then exits. The request and response are the ADR 0006 §2 JSON
  envelopes (`type`, `id`, `method`, `params` / `ok`, `result`, `error_code`, `details`) without
  the length prefix and without the handshake. Its exit code mirrors the response so that a
  broken pipe still tells `pwrtmr` what happened (0 for `ok`, otherwise the §7 code).
- Methods it answers standalone:
  - `section.get` and `section.list` on saved settings, marking every snapshot with
    `"source": "saved"` and leaving live observations out;
  - `section.patch` on the sections whose saved settings the core reads at startup, with the same
    validation the core applies over the pipe (same code path), under the exclusive configuration
    lock; a field whose validation needs live state answers `requires_core`;
  - `section.action` for the actions that make sense without a core: `monitors.set_opt_in`,
    `monitors.forget_record`, `keepAwake.set_enabled`, and the other `set_*` actions that only
    write saved settings; any other action answers `requires_core`;
  - offline-only methods for today's offline flags: `offline.list_monitors`,
    `offline.restore_owned`, `offline.forget`, `offline.uninstall`, `offline.autostart`
    (`on`/`off`/`status`), and `core.status` (whether a core holds the singleton in this session).
- The channel is internal: it is documented in `docs/cli.md` under "Internal interface" as a
  contract between the two programs of one build, not as a user command, and it may change with
  any build. `pwrtmr` only calls the `powertamer.exe` of its own folder.
- An internal launch **never opens a window** and never opens the settings window. It takes no
  part in ADR 0006 §3's second-launch rule (#347), which applies only to a launch without
  arguments. It never starts a core, never takes the singleton for longer than the existing
  offline commands do, and never runs while it would make a second core: when a core runs, the
  request either does not need the singleton or answers `core_running`.
- Before launching `powertamer.exe`, `pwrtmr` takes the shared `update.lock` as every launch must
  (ADR 0009 §3). If an exclusive holder has it, `pwrtmr` answers
  `status=refused reason=update_in_progress`, exit 5. A process that holds the exclusive
  `update.lock` (the updater, the installer) never calls `pwrtmr`.

### 4. Command grammar

```text
pwrtmr [global options] <command> [arguments]
```

Global options: `--json`, `--timeout <seconds>`, `--help`, `--version`, and the location options
`--config-dir`, `--journal-dir`, `--log-dir`, which are passed to `powertamer.exe` in standalone
mode and to `start`. With a core running, a location option answers
`status=refused reason=core_running`, exit 5, because the running core's locations are fixed.

Commands, by slice:

| Command | Online (pipe) | Standalone (`--request`) | Slice |
|---|---|---|---|
| `status` | `section.get status` summary | `core.status`: `running=false` | #342 |
| `quit [--no-wait]` | `section.action core.quit` (§5) | `status=not_running`, exit 0 | #342 |
| `start [options]` | `status=already_running`, exit 0 | launches the core (§6) | #357 |
| `sections` | `section.list` | `section.list`, saved settings | #343 |
| `get <section> [<field>...]` | `section.get` | `section.get`, saved settings | #343 |
| `set <section> <field>=<value>...` | `section.patch` `override` | `section.patch`, offline | #343 |
| `reset <section> <field>...` | `section.patch` `inherit` | `section.patch`, offline | #343 |
| `release <section> <field>...` | `section.patch` `release` | `requires_core` | #343 |
| `actions [<section>]` | descriptors with `allowed` / `unavailable_reason` | `requires_core` | #343 |
| `action <action_id> [<key>=<value>...]` | `section.action` | `section.action`, offline subset | #343 |
| shortcuts (`pause`, `resume`, `keep-awake on\|off`, `monitors list\|opt-in\|opt-out\|forget`, `locale`, `theme`) | the matching action or patch | the matching offline method | #344, #358 |
| `restore-owned`, `uninstall`, `forget`, `autostart on\|off\|status` | `restore-owned` and `uninstall` answer `core_running`, exit 5; `forget` uses `monitors.forget_record`; `autostart` runs standalone | the `offline.*` methods | #358 |
| `open [<page>]` | launch or bring forward the settings window on a page (§6) | `status=not_running`, exit 6 | #359 |
| `watch [<section>...]` | `events.subscribe`, one line or JSON object per event | `requires_core`, exit 6 | #345 |
| `do` / `undo` | ADR 0006 `lease.*` hooks, unbound leases | `requires_core`, exit 6 | #346 |

- `set`, `reset`, `release` and `action` accept `--expect-revision <n>` (`expected_revision`) and
  `--profile <id>` (`profile_id`). Keyed resource entries, such as a monitor, take
  `--resource <resource_id>`.
- A value that parses as a JSON literal (number, `true`, `false`, `null`, quoted string, array,
  object) is sent as that JSON value; anything else is sent as a string.
- The generic verbs are the contract; shortcuts are thin aliases that expand to a generic verb and
  print the same result. The `action` verb is named `action`, not `do`, because ADR 0006 §2
  already gives `do` and `undo` to the lease hooks.
- Unknown commands and malformed arguments answer the existing usage codes
  (`missing_arg`, `invalid_arg`, `unknown_arg`, `conflicting_args`) with exit 2.

### 5. `quit`

```text
pwrtmr quit [--timeout <seconds>] [--no-wait]
```

- **No core:** prints `status=not_running` and exits 0, so that scripts can call it
  unconditionally.
- **Core running:** `pwrtmr` records the core's process ID from the pipe
  (`GetNamedPipeServerProcessId`) and opens it with `SYNCHRONIZE`, then sends `section.action`
  `core.quit` with `params: {}`.
- The core runs **one quit routine** shared by the tray's Quit, `WM_CLOSE`, `core.quit` and
  ADR 0009 install step 3: stop keep-awake, then the bounded restoration of eligible owned
  monitors of ADR 0005 §4. It answers the request **after** restoration and **before** closing
  its listeners, with:

  ```json
  {
    "restoration": "complete" | "none_owned" | "incomplete",
    "unresolved_records": 0,
    "workers_in_flight": 0
  }
  ```

  then removes its tray icon, closes its pipe listeners and the settings window, and exits.
- `pwrtmr` then waits for the process handle (unless `--no-wait`) and prints, for example,
  `status=stopped restoration=complete`:

  | Outcome | Output | Exit |
  |---|---|---|
  | Stopped; `complete` or `none_owned` | `status=stopped restoration=<value>` | 0 |
  | Stopped; `incomplete`, unresolved records or workers in flight | `status=stopped restoration=incomplete unresolved=<n> workers_in_flight=<n>` | 4 |
  | Answer lost but the process ended (pipe closed early, second concurrent `quit`) | `status=stopped restoration=unknown` | 3 |
  | Core refused (`action_unavailable`, e.g. `update_in_progress`) | `status=refused reason=<reason>` | 5 |
  | No answer or no exit within the timeout | `status=timeout stage=restoring\|exiting` | 8 |
  | Core answers `module_unimplemented` or `unknown_method` (older build) | `status=unsupported reason=<code>` | 9 |

- The default timeout is **45 s**: the installer hook's 30 s for restoration plus 10 s for the
  process to exit, plus a margin.
- A second `quit` while one is running gets `action_unavailable` with `quit_in_progress`; it
  waits for the same process to end and reports `restoration=unknown`, exit 3.
- The installer hook and the updater keep their `WM_CLOSE` path. They may call `pwrtmr quit`
  (before taking the exclusive `update.lock`) once the installed `pwrtmr.exe` supports it, falling
  back to `WM_CLOSE` on exit 9 for older builds. The updater's abort rule reads the same outcome:
  anything but `complete` or `none_owned` aborts the update.

### 6. `start`

```text
pwrtmr start [--no-wait] [--timeout <seconds>] [launch options]
```

- `start` launches the `powertamer.exe` of its own folder, detached, with no console and no
  window, and with only the startup arguments this ADR keeps (§8). It never searches `PATH`.
- With a core already running it launches nothing and prints `status=already_running`, exit 0.
  It does not trigger the second-launch rule.
- By default it waits until the new core answers the handshake (default timeout 15 s), then
  prints `status=started core_version=<semver>`; on timeout, `status=timeout stage=starting`,
  exit 8. `--no-wait` returns once the process is created.
- Launch options fall into three kinds:
  - **Saved settings** (`--set <section>.<field>=<value>`, and shortcuts such as
    `--keep-awake on`): written through the standalone channel **before** the launch, so the core
    starts with them and no window exists where it runs without them. They are persistent; the
    help says so.
  - **Transient state that must hold from the core's first decision** (today only `--paused`):
    ADR 0004 starts a core in `Away` at once when the session is locked or remote, so a pause sent
    after the handshake can arrive too late. How this reaches the core is owner decision 2.
  - **After start** (`--open [<page>]`): the `open` request of §6a, sent over the pipe once the
    core answers.
- One-off debug tier overrides (`tiers.override_*`) are not launch options; they stay `action`
  commands on a running core.

### 6a. `open`

```text
pwrtmr open [<page>]
```

- `<page>` is one of the settings window's pages, which are section identifiers (`status`,
  `general`, `keepAwake`, `tiers`, `monitors`); without it the window opens where it would
  from the tray.
- `pwrtmr` sends a new core request, `section.action` `core.open_ui` with
  `params: { "page"?: string }`. The core launches `powertamer-ui` on that page, or, if it is
  already open, tells it to show that page and come to the front. ADR 0006 §3's second-launch
  rule (#347) uses the same request without a page.
- Because `open`'s purpose is to show the window, it is the one command allowed to take focus.
  `pwrtmr` calls `AllowSetForegroundWindow` for the settings window's process before it asks, since
  Windows lets a background process come forward only with that permission.
- With no core running, `open` answers `status=not_running`, exit 6; `pwrtmr start --open` starts
  the core first. An unknown page answers `unknown_section`, exit 7.

### 7. Output and exit codes

- **Default output:** one record per line, space-separated `key=value` pairs with
  language-neutral codes, as today's offline commands print. A value that contains a space, `=`,
  `"` or a control character is written as a JSON string literal.
- **`--json`:** standard output carries exactly one JSON object
  (`{"status": ..., "reason"?: ..., "result"?: ..., "details"?: ...}`), or one object per line for
  `watch`. Core `details` pass through unchanged.
- Diagnostics go to standard error; scripts read standard output only.
- Help (`--help`, `<command> --help`) is localized through the en and fr catalogs (ADR 0003,
  ADR 0010). Machine output is never localized.
- Exit codes, shared by every command:

  | Code | Meaning |
  |---|---|
  | 0 | Done |
  | 1 | Failed: an operating-system call or unexpected error |
  | 2 | Usage: unknown command, missing or invalid argument |
  | 3 | Done but unverified (restoration not verified, quit answer lost) |
  | 4 | Incomplete: done in part, something left unresolved |
  | 5 | Refused: the current state forbids it (`core_running`, `action_unavailable`, `revision_conflict`, lock busy, `update_in_progress`, `unauthorized_writer`) |
  | 6 | Needs a running core, or the core does not answer (`not_running`, `core_not_answering`, `requires_core`) |
  | 7 | Rejected value (`invalid_params`, `out_of_bounds`, `invariant_violation`, `unknown_section`, unknown action) |
  | 8 | Timed out |
  | 9 | Incompatible or unsupported (`version_mismatch`, peer check failed, `unknown_method`, `module_unimplemented`) |

  Today's offline commands keep their meanings for 0 to 5. The `--autostart` failure that exits 6
  today becomes 1 under `pwrtmr`, since 6 now means "needs a running core".

### 8. What `powertamer.exe` keeps on its own command line

- No arguments: start the core (logon task, installer, `pwrtmr start`). With a core already
  running, the ADR 0006 §3 second-launch rule applies (#347).
- `--version`: ADR 0009 §1 build identity, used by release checks. `pwrtmr --version` prints its
  own identity line in the same format and, online, the core's.
- `--config-dir`, `--journal-dir`, `--log-dir`: startup locations for development and tests.
- `--request`: the internal channel (§3).
- The mock options (`--mock`, `--mock-pipe`, `--mock-profile`, `--mock-state`, `--tray`), which
  the settings window's mock launcher and the development scripts pass (ADR 0018, 0028, 0029).
- `--help`: a short text that names `pwrtmr` for commands.
- Any startup argument owner decision 2 adds.

The old offline action flags leave the user-facing surface of `powertamer.exe`; owner decision 1
says when. The logon task keeps launching `powertamer.exe` with no arguments; the autostart code
already rejects a task that carries `<Arguments>`.

### 9. Reference documentation

- `docs/cli.md` is the user reference: synopsis, every command and option, output keys, and the
  exit-code table. Its command part is generated from `pwrtmr`'s command table, and its section,
  field and action part from `powertamer-contracts`. A CI step regenerates it and fails on any
  difference, without network or LLM.
- `docs/cli.md` has a separate "Internal interface" part for §3, marked as not a user command.
- The README's command examples and `docs/releasing.md` point to `pwrtmr`.

### 10. Packaging

- `pwrtmr.exe` is a new binary target built in the same workspace, release-profile identical to
  the other binaries. It ships in the portable ZIP, in the NSIS installer's file list, and in the
  signed manifest's `files[]` (ADR 0034 §2: a file joins `files[]` only after the installer installs
  and removes it). Its build identity follows ADR 0009 §1.
- How `pwrtmr` is reached from a terminal is owner decision 3.

## Rejected alternatives

- **Keep every command in `powertamer.exe`.** The release build is a GUI-subsystem program, so
  terminals don't wait for it and exit codes are lost; switching it to the console subsystem would
  flash a console window at every logon start.
- **A `powertamer.com` twin beside `powertamer.exe`.** `cmd` prefers `.com` when the extension is
  omitted, but PowerShell resolution, the logon task and the installer handle the pair
  inconsistently, and two programs with one name confuse support.
- **`pwrtmr` with its own copy of the engine's offline code** (validation, locks, journal).
  Rejected by the owner's principle: two implementations of one rule drift, and the UI and the CLI
  could disagree on what is valid.
- **`pwrtmr` writing configuration files directly while a core runs.** It would race the core's
  writes and bypass its validation; writes go through the pipe instead.
- **Parsing today's `key=value` output of the offline flags inside `pwrtmr`.** It works for a
  first slice, but every new offline method would need its own parser; one JSON request channel
  reuses the protocol's own envelopes and error codes.

## Consequences

- One grammar, one output contract and one exit-code table for every terminal command, whatever
  mode it runs in.
- The engine keeps sole ownership of validation and files; `pwrtmr` can be tested against the mock
  core and a fake `--request` runner without Windows hardware.
- `powertamer.exe` gains one internal method family (`--request`) and loses its user-facing
  offline flags. Every mention of those flags must move: README, `docs/releasing.md`, the release
  notes template in `.github/workflows/release.yml`, the tray message
  `tray-status-autostart-uninstall-retry` (en and fr), the settings mockup, and tests.
- The real core must implement `core.quit` and the shared quit routine with an outcome (#342), and
  `core.open_ui`, which the second-launch rule (#347), `open` and `start --open` share (#359).
- Every slice tests the background rule: with the settings window open, its commands leave the
  window where it is and the foreground window unchanged. The quit slice (#342) also tests that
  `quit` closes the window without bringing it forward first.
- A standalone command costs one short `powertamer.exe` launch; online commands cost one pipe
  round trip.
- ADR 0009 §1's list of programs that print `--version` gains `pwrtmr`; its `update.lock` rule
  covers `pwrtmr` through §3.

## Claims to verify

1. A GUI-subsystem `powertamer.exe` launched by `pwrtmr` with redirected standard handles
   (`STARTF_USESTDHANDLES`, no console, `CREATE_NO_WINDOW`) writes to those handles, and its
   `AttachConsole(ATTACH_PARENT_PROCESS)` call neither fails the write nor replaces the handles.
2. `pwrtmr` launched from PowerShell 5.1 and 7, `cmd` and Windows Terminal waits and sets
   `$LASTEXITCODE` / `%ERRORLEVEL%`.
3. `GetNamedPipeServerProcessId` plus `OpenProcess(SYNCHRONIZE)` gives `pwrtmr` a handle it can
   wait on for a core of the same user and session.
4. The core can answer `core.quit` after restoration and before closing its listeners without
   blocking its message loop, within ADR 0005 §4's bounds.
5. The core's startup takes its shared lease on the configuration lock before it reads the saved
   settings that standalone mode writes, so a write in progress finishes before the core reads.
6. A `pwrtmr start` from a locked or remote session with `--paused` reaches the core before its
   first tier decision under the mechanism the owner picks.
7. With the settings window open and another program in the foreground, commands other than
   `open` leave the foreground window unchanged, and `open` brings the settings window forward
   (`AllowSetForegroundWindow` granted by `pwrtmr`).
8. The NSIS installer installs and removes `pwrtmr.exe`, and the CI check of ADR 0034 §2 sees it
   in both `files[]` and the installer list.

## Owner decision needed

1. **The old offline flags of `powertamer.exe`** (`--list-monitors`, `--opt-in`, `--opt-out`,
   `--keep-awake`, `--restore-owned`, `--autostart`, `--uninstall`, `--forget`).
   - **A. Remove them in the slice that adds their `pwrtmr` commands (#358). Recommended.** No
     release is published yet (the repository has none), so nothing outside this repository can
     depend on them; every caller inside it moves in the same PR. One way to do each thing from
     the first release on.
   - **B. Keep them one release as hidden aliases** that print a deprecation line on standard
     error, then remove them. Costs a second parser and help text for a release, for users who
     don't exist yet.
   - **C. Keep both surfaces permanently.** Two documented ways to do the same thing, which the
     owner's principle rules out.
2. **How `start --paused` reaches the core.**
   - **A. Over the pipe after the core answers.** No new startup argument, but a core started in a
     locked or remote session may already be in `Away` when the pause arrives.
   - **B. A new startup argument for every launch option.** No gap, but `powertamer.exe` grows a
     second option surface that duplicates `pwrtmr`'s.
   - **C. Hybrid. Recommended.** Saved settings are written before launch (§6), `--open` goes over
     the pipe, and only transient state that must hold from the first decision gets an internal
     startup argument; today that is `powertamer.exe --start-paused`, documented under "Internal
     interface", not for users.
3. **How a terminal finds `pwrtmr`.**
   - **A. The installer adds the install folder to the user's `PATH`** and removes it on uninstall.
     **Recommended:** `pwrtmr quit` works in any terminal, which is what agents and scripts expect.
     `powertamer.exe` and `powertamer-ui.exe` also become reachable by name, which is harmless.
   - **B. Nothing on `PATH`.** Scripts call
     `& "$env:LOCALAPPDATA\PowerTamer\pwrtmr.exe"` (or the chosen install folder); no change to
     the user's environment.
   - **C. A checkbox in the installer**, on by default. Most flexible, one more installer page
     and test case.
4. **Default output for people.**
   - **A. Language-neutral `key=value` lines, plus `--json`. Recommended:** the same text for
     scripts and people, nothing to translate but the help, and it matches today's offline
     commands.
   - **B. Translated sentences by default, `key=value` with `--porcelain`.** Friendlier to read,
     but every result line needs catalog keys in English and French, and scripts must remember the
     flag.
