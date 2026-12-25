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
in this session, and it keeps `update.lock` until the files are in place. If it stopped a core, it
starts PowerTamer again after a success and after a refusal.

A refusal ends with code 2 and changes no file. If a program starts again during the copy, the
installer also ends with code 2, but some files may already be replaced: run it again. After such a
failed copy, a silent install starts PowerTamer again at once; otherwise it starts when the installer
window is closed. `%LOCALAPPDATA%\PowerTamer\logs\installer.log` says which step ended the core.

The uninstaller works the same way, but never ends a core by force and does not start one after a
removal. When the core could not confirm that its monitors are on again, a message says so.

## Commands

- `pwrtmr --help` or `pwrtmr <command> --help` shows English or French help.
  Running `pwrtmr` without a command prints help on standard error and exits 2 (`missing_arg`).
- `pwrtmr --version` prints the client identity and the matching core identity when online.
- `pwrtmr status` asks the core for its Status section. Success prints
  `status=ok running=true`. Use `--json` for the snapshot. If the pipe is unavailable,
  the standalone check reports whether this session has a core. A result with
  `source=saved` confirms only presence or absence, never responsiveness.
- `pwrtmr quit [--require-clean] [--no-wait]` requests the same user stop as Quit in the tray.
  The core attempts restoration. By default the client waits for the process to exit.
  With `--no-wait` it returns after the reply, so a successful result does not prove process exit.
  With `--require-clean`, the core refuses this request unless restoration is verified,
  workers have stopped and the settings window has exited. Another concurrent plain quit
  can still cause the process to exit.

Global options may precede or follow the command. `--timeout <seconds>` takes a positive
whole number. The default budget is 30 seconds for quit and 15 for status. Each status
handshake and read is limited to two seconds. On non-stable builds, `--mock-pipe <tag>`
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
| 3 | Restoration unverified, unavailable or unknown after loss of the reply and confirmed process exit. |
| 4 | Incomplete stop. Inspect `restoration`, `unresolved`, `workers_in_flight` and `ui_exited`. |
| 5 | Refused. Inspect `reason`, for example `restoration_not_clean`. |
| 10 | No responding core. A missing mock reports `status=not_running`. |
| 11 | Core rejected a parameter or value. |
| 12 | Timeout. A quit wait reports `stage=connecting`, `restoring` or `exiting`. |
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
The only supported standalone method is `core.status` with empty parameters. It reads one
request envelope (at most 256 KiB) and returns one response without a length prefix.
The core takes a shared update lock and bounds standard input and output independently.
This path never starts a resident instance.

Agents can use the CLI for setup and inspection. To validate a graphical interaction,
exercise the actual control and observe the result in the product.
