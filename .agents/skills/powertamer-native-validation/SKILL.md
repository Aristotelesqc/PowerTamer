---
name: powertamer-native-validation
description: Build, run and capture PowerTamer natively on Windows for review evidence, including composed builds of several pull requests, without disturbing the owner's resident PowerTamer, and publish captures to ui-screenshots without leaking machine data. Use before a native build, a composed preview, a capture session or a push to ui-screenshots.
---

# PowerTamer native validation

The governing rules are the [visual review evidence rule](../../../apps/ui/AGENTS.md#visual-review-evidence),
[DESIGN.md's visual evidence section](../../../DESIGN.md#visual-evidence), the machine-data rule
in [AGENTS.md](../../../AGENTS.md#rules), the [worktree rules](../../../docs/agents/pr-workflow.md)
and the [ui-screenshots README](https://github.com/Aristotelesqc/PowerTamer/blob/ui-screenshots/README.md).
Where this skill and those rules disagree, the rules win. This skill is the practical procedure.

## One composed build

- When several pull requests must be reviewed together, assemble them once in a temporary
  detached worktree under `../PowerTamer-worktrees/<topic>`: check out one pushed head with
  `--detach`, merge the other pushed heads into it, and build once. Do not rebuild per pull request
  or per capture.
- Set `CARGO_TARGET_DIR` to a short absolute path outside the worktree (for example
  `C:\pt-target\<topic>`) and copy the two executables into their own folder (for example
  `C:\pt-build\<topic>`). Never build into, copy into or launch from the installed folder (the
  per-user installer's `InstallLocation`, `%LOCALAPPDATA%\PowerTamer\` by default, ADR 0034) or
  any folder under it ([releasing guide](../../../docs/releasing.md)).
- Record, in the capture folder's `README.md` or `MANIFEST.md`: the assembly commit and tree, each
  constituent pull request head, the `dev` base, the rebuild commands, and the size and SHA-256 of
  `powertamer.exe` and `powertamer-ui.exe`. `review/eacef7e` on `ui-screenshots` is a worked example.
- Before removing the temporary worktree, save the exact conflict resolutions as a patch
  (`git show --cc <assembly>` plus `git diff <parent> <assembly> -- <file>` for each resolved file)
  next to the captures. Never reconstruct a resolution from memory afterwards.
- Remove the temporary worktree when the captures are published, as the worktree rules
  require.

## The owner's resident PowerTamer

- The owner dogfoods a resident real core. Never stop it: no `taskkill /IM powertamer.exe`, no
  `Stop-Process -Name powertamer`, nothing that matches by image name. Stop only the processes
  you started, by the PID you recorded when you started them.
- Run review builds against an isolated mock core, `powertamer.exe --mock --mock-pipe=<tag>`
  (`--mock-profile=exploratory` and `--tray` where needed), paired with
  `powertamer-ui.exe --mock-pipe=<tag>` and the same profile, as in
  [ADR 0018](../../../docs/adr/0018-isolated-mock-instance.md). It coexists with the resident core.
  `apps/ui/scripts/Capture-MockWindow.ps1 -BinaryDirectory <folder> -OutputDirectory <dir>` does
  this and stops only the processes it started.
- A capture on the real core needs the resident instance gone: the core holds a per-session
  single-instance guard. Ask the owner to quit PowerTamer from its tray menu, then start the
  review build; never kill the resident process yourself. Label real-core captures as measured
  evidence from the owner's machine.

## Captures

- Capture the states the change affects, in the languages, schemes, widths and text scaling that
  exercise it (for dialogs, earlier runs used French at 480 px and 200% text). Name and file them
  as the ui-screenshots README says, with the checks report.
- Open and look at every image yourself before describing it. Never describe a capture from its
  file name, a test count or another agent's report.

## Before pushing to ui-screenshots

Scan everything you are about to push, text files and images alike, for machine-specific data:
user names and `C:\Users\...` paths, machine names, build paths, serial numbers and monitor
instance IDs. Check PNG text chunks as well as the visible pixels, including window titles and
address bars. Remove or redact before committing; a pushed leak stays in the branch history.
