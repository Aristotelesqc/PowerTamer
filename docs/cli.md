# PowerTamer command line

The development build of `pwrtmr.exe` uses the PowerTamer core of the same build.
Use the console program beside `powertamer.exe` or in its `cli\` subfolder. The installer and the ZIP
of a development build put it in `cli\`; the folder is not on `PATH` yet, so call the program by its
full path.

## What the installer does to a running PowerTamer

Before it stops anything, the installer refuses while an update or another installer runs, or while
PowerTamer runs from the same folder in another Windows session. Then it stops the core in this order
([ADR 0035](adr/0035-command-line-client.md) §5), and goes on as soon as the core has ended:

1. `pwrtmr quit --require-clean`;
2. `pwrtmr quit`, only when the core answered that the stop would not be clean;
3. a window message, when `pwrtmr` is missing, does not work or gets no connection;
4. ending the core and the settings window of this folder and this session, when the core is stuck or
   has no window.

It then waits up to 5 seconds for the installed `pwrtmr` to finish and ends the commands that still run
in this session, keeps `update.lock` until the files are in place, and waits up to 10 seconds each for
`powertamer.exe` and `powertamer-ui.exe` to become writable before replacing any file. If it stopped a
core, it starts PowerTamer again with `pwrtmr start --no-wait`, after a success and after a refusal.
When that fails, or when the installer runs as administrator, it starts `powertamer.exe --background`
itself, always as the signed-in user. That core can stay in a job of Windows or of the program that
ran the installer, and end with it (#557).

A refusal ends with code 2 and changes no file. If a program starts again during the copy, the
installer also ends with code 2, but some files may already be replaced: run it again. After such a
failed copy, a silent install starts PowerTamer again at once; otherwise it starts when the installer
window is closed. `%LOCALAPPDATA%\PowerTamer\logs\installer.log` says which step ended the core and,
when `PtPrepare` refuses a locked file before copying (`before copy`), or when `.onInstFailed` runs
after checks (reporting whether any executable timestamp changed plus a post-failure probe, marking
`stage uncertain` when no file changed), the file name, Windows error code, and holding program or
service names when Restart Manager reports them (never user paths).

The uninstaller works the same way, but never ends a core by force and does not start one after a
removal. When the core could not confirm that its monitors are on again, a message says so.

## Commands

- `pwrtmr --help` or `pwrtmr <command> --help` shows English or French help.
  Running `pwrtmr` without a command prints help on standard error and exits 2 (`missing_arg`).
- `pwrtmr --version` prints the client identity and the matching core identity when online. When
  the real pipe belongs to a `powertamer.exe` of the same user and session from another folder, it
  prints only `pwrtmr`'s own identity.
- `pwrtmr status` asks the core for its Status section. Success prints
  `status=ok running=true commit=<commit>`. Use `--json` for the snapshot. If the pipe is unavailable,
  or belongs to a `powertamer.exe` of the same user and session from another folder, the standalone
  check reports whether this session has a core using the installed files. A result with
  `source=saved` confirms only presence or absence, never responsiveness. `commit` is the full
  commit of the running core or, when none runs (or another folder's core holds the pipe), of the
  installed files. A build made without Git has none. Other commands and `--mock-pipe` still fail
  with `peer_check_failed` (exit 13) when the peer is from another folder.
- `pwrtmr start [--no-wait]` starts the core in the background, without opening a window, and waits
  until it answers. It prints `status=started core_version=<version>`, or `status=already_running`
  when a core already answers. The started core stays when the console, the caller or its job ends.
  When that job does not allow it, nothing starts: `status=refused reason=job_no_breakaway`. `pwrtmr`
  cannot see a second job around the first one, which could still end the core. Wait for `quit` to
  finish before `start`, because a core that is stopping still counts as running. With
  `--no-wait`, `status=started` only says that the program was launched. A core that never answers
  gives `status=timeout stage=starting`.
- `pwrtmr get <section> [<setting>...]` prints `status=ok section=<section> revision=<number>`, then
  one line `field=<setting> value=<value>` for each setting, or only for those named. The sections
  are `status`, `monitors`, `tiers`, `keepAwake`, `general` and `lighting`. `--json` gives the whole
  snapshot: also what the core observes, and the actions of the section with the reason when one is
  not available. When no core answers, the settings come from the files, with `source=saved` and
  nothing that only a running core knows. The value of a file that cannot be read is `null`, and
  `capability.unavailable_reason` says why in `--json`.
- `pwrtmr action <action> [<name>=<text>...] [<name>:=<json>...]` runs an action of the core, for
  example `pwrtmr action general.set_theme theme=dark`. `=` always sends a text, and `:=` a JSON
  value: a number, `true`, `false`, `null`, an array, an object or a quoted string.
  `--expect-revision <number>` refuses the action when the section has changed since that revision.
  The answer comes when the core accepts the action, which can go on after it. Without a core, the
  result is `status=refused reason=requires_core`. `action core.quit` sends the
  same request as `quit`, with its options as parameters, for example `require_clean:=true`.
- `pwrtmr quit [--require-clean] [--no-wait]` requests the same user stop as Quit in the tray.
  The core attempts restoration. By default the client waits for the process to exit.
  With `--no-wait` it returns after the reply, so a successful result does not prove process exit.
  With `--require-clean`, the core refuses this request unless restoration is verified,
  workers have stopped and the settings window has exited. Another concurrent plain quit
  can still cause the process to exit.

Global options may precede or follow the command. `--timeout <seconds>` takes a positive
whole number. The default budget is 30 seconds for quit and 15 for the other commands. Each
handshake and read of a command other than quit is limited to two seconds. On non-stable builds, `--mock-pipe <tag>`
selects only that isolated pipe. `--mock-profile conformance|exploratory` requires the tag
and defaults to conformance. A missing mock never redirects to the real core.

## Script output

Use `--kv` for space-separated key=value output (default) or `--json` for one object
with `status` and optional `reason`, `result` and `details`. Help and version use
`result.text` in JSON. The client preserves error details.

| Exit | Meaning |
| --- | --- |
| 0 | Success. If no core is present, quit prints `status=not_running`. A clean quit prints `status=stopped restoration=complete` or `none_owned`. |
| 1 | Operating system, framing or internal error. |
| 2 | Invalid command or arguments. |
| 3 | Restoration unverified, unavailable or unknown after loss of the reply and confirmed process exit. For an action, `write_outcome=uncertain`: it may have run. |
| 4 | Incomplete stop. Inspect `restoration`, `unresolved`, `workers_in_flight` and `ui_exited`. For an action, `write_outcome=persisted_apply_failed`: the setting is saved but not applied. |
| 5 | Refused. Inspect `reason`, for example `restoration_not_clean`, `revision_conflict` or `job_no_breakaway`. |
| 10 | No responding core (`core_not_answering`), or a command that needs one (`requires_core`). A missing mock reports `status=not_running`. |
| 11 | Core rejected a parameter or value. |
| 12 | Timeout. A quit wait reports `stage=connecting`, `restoring` or `exiting`, and a start `stage=starting`. After `stage=answering`, an action may still have run. |
| 13 | Unsupported operation, peer verification failure or version mismatch. |

When the real pipe is missing, quit asks the matching executable once whether this session
has a core. If present, quit retries the pipe every 250 ms within the original timeout.
A timeout never proves that the core stopped. `pwrtmr` does not yet use window messages
as a fallback. Do not use this check alone to decide whether files are safe to replace.

## Internal interface

Logon registrations use `powertamer.exe --background`. A duplicate background launch exits
without bringing Settings forward. This flag cannot be combined with another action.

The installer-only `--installer-stop` flag marks a quit as maintenance, preserving lighting
restoration for the successor. It grants no additional permissions. The client invokes
`powertamer.exe --request --client-build <identity>` with redirected standard handles.
The standalone methods are `core.status` with empty parameters, `core.close_window` with empty
parameters (posts `WM_CLOSE` only to the real `PowerTamerCoreWindow` owned by this installed program
in this session and waits up to 30 seconds; a core from elsewhere answers
`core_outside_install_folder`, exit 5), `section.get` from the saved settings, and `section.action`,
which only says why the action cannot run without a core. Two more serve only
`install.ps1 -FromSource`: `updates.source_install_precheck` (readiness mode with `{}` and package
mode with `SourceInstallParams`) and `updates.source_install_swap` (see
[core-pipe-mock.md](core-pipe-mock.md)). It reads one request
envelope (at most 256 KiB) and returns one response without a length prefix. It reads the request
first, then takes the update lock: shared, or exclusive for the swap. Standard input and output are
bounded independently. Only the swap leads to a core start, through the supervisor.

Agents can use the CLI for setup and inspection. To validate a graphical interaction,
exercise the actual control and observe the result in the product.

## Installing from source (`install-from-source.cmd` / `install.ps1 -FromSource`)

On an existing installation with developer mode enabled, you can replace the installed PowerTamer
with a merged source commit without signing keys ([ADR 0044](adr/0044-source-install-through-core.md),
[ADR 0046](adr/0046-source-install-gates.md)):

- Double-click `install-from-source.cmd` in File Explorer (starts Windows PowerShell 5.1 from
  `System32` with `-NoProfile -ExecutionPolicy RemoteSigned`, never `Bypass`, logs to
  `install-from-source.log` beside `install.ps1`, and pauses at the end).
- Or run `install.ps1 -FromSource` from an ordinary (non-administrator) unpackaged terminal.
  Without `-FromSource`, the script stops and explains that signed releases do not exist yet.

Options for `install.ps1`:

- `-FromSource`: required to build and install from a merged source commit.
- `-Commit <newest|dev|checkout|<full SHA-40>>`: target commit (default: newest commit on `dev`).
- `-Language <en|fr>`: override message catalog language (default: Windows UI language, fallback `en`).
- `-Approve` with `-ExpectedCommit`, `-ExpectedSourceDigest`, `-ExpectedRecipeDigest`,
  `-ExpectedInstalledVersion`, and `-ExpectedInstalledCommit`: non-interactive continuation using
  the exact values shown in the approval message. Never looks for a newer `dev` commit.

Exit codes: `0` success or user cancellation, `1` refusal or ordinary failure, `2` invalid
arguments, `4` `AppData` virtualization probe refusal, `5` Windows blocked a program (without
suggesting changing Smart App Control), `6` another source install is already running, `20`
non-interactive terminal requires approval with `-Approve`.

This first script slice uses only the clean stop path. When a clean stop fails or the installed
core cannot start, it stops clearly without forcing processes closed. Forced-stop steps and swap
recovery follow in the next slice.
