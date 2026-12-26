# ADR 0046: Source-install entry point and Smart App Control gate timing

- Status: proposed
- Date: 2026-12-26
- Amends: [ADR 0044](0044-source-install-through-core.md) (Consequences pre-implementation gate for #300; §2/§4 unpackaged entry-point mechanics)
- Builds on: [ADR 0029](0029-pr-mock-preview-launcher.md), [ADR 0035](0035-command-line-client.md)
- Issues: #300, #354, #57

## Context

[ADR 0044](0044-source-install-through-core.md#consequences) ends with a pre-implementation gate:

> To check on a real PC before #300 is written: whether an agent's terminal reads and writes the
> real `AppData`, and how Smart App Control treats an unsigned local build.

Real-PC checks run on 2026-12-25 for #300 established the following facts (no machine-specific
identifiers recorded):

- **Packaged-host virtualization.** A shell launched by a packaged (MSIX) desktop agent host (for
  example, the Claude desktop app) virtualized both `%APPDATA%` and `%LOCALAPPDATA%` into
  per-package `LocalCache` storage, detected by the probe described in `AGENTS.md`. Writes there
  are invisible to Explorer and other unpackaged processes.
- **Smart App Control on the reference PC.** Smart App Control is off on the owner's reference PC.
  An unsigned local build executed with exit code 0 and produced no CodeIntegrity event 3076 or
  3077. That PC therefore cannot exercise Smart App Control ON or evaluation mode without altering
  the owner's security settings, which must not be done.
- **Additional runtime observations.** A running `powertamer.exe` may have been launched from a
  build folder rather than the install folder. The uninstall registry entry's `DisplayVersion` can
  lag behind the files actually installed. Double-clicking a `.cmd` launcher in Explorer starts
  `System32` Windows PowerShell 5.1 directly as an unpackaged process, with no agent in the
  terminal.

Keeping both checks as hard prerequisites before any #300 code is written stalls slices 3–5 even
though the virtualization defect has a direct fail-closed mitigation and Smart App Control ON /
evaluation mode cannot be exercised on the reference PC today.

## Decision

### 1. Packaged-host refusal and unpackaged human entry point (`install-from-source.cmd`)

- **Fail-closed virtualization probe.** At startup, before building or modifying anything,
  `install.ps1 -FromSource` probes both `%APPDATA%` and `%LOCALAPPDATA%` for MSIX
  package-virtualized `LocalCache` redirection (extending the `AGENTS.md` check to cover both
  roots). If either root is virtualized, it stops immediately with a clear refusal and offers no
  flag to skip or bypass the probe.
- **Unpackaged human entry point.** `install-from-source.cmd` is the unpackaged human double-click
  entry point for running a source install from Explorer without an agent in the terminal:
  - it invokes Windows PowerShell 5.1 by its full `System32` path and never resolves
    `powershell.exe` from the checkout or `PATH`;
  - it writes the outcome to a gitignored log file outside `AppData`; and
  - it keeps its console window open so the person sees the result.
- **Approval identity unchanged (ADR 0044 §2).** The single approval message of
  [ADR 0044 §2](0044-source-install-through-core.md#2-one-approval-bound-to-what-it-names) is
  preserved verbatim: shown after the source is sealed and before any candidate code runs, bound
  to the full commit SHA, sealed source digest, build recipe with tool versions, and the installed
  build's version and commit. Those installed values are read from the **installed executables**,
  not from the uninstall registry entry, which can lag behind them. An agent may show the message
  and pass on the person's explicit answer to that message, never its own judgment, an earlier yes,
  or a standing instruction.
- **Running core outside the install folder.** Pre-flight checks distinguish a running
  `powertamer.exe` launched from a build folder from one running from the install folder so the
  script does not mistake an unrelated dev binary for the installed core.
- **Trial timing.** The real-PC trial of the unpackaged `install-from-source.cmd` path and of
  `pwrtmr start` job-breakaway behavior (`job_no_breakaway`,
  [ADR 0035 §4](0035-command-line-client.md#4-launching-powertamerexe-from-pwrtmr)) moves from
  "before #300 is written" to the **acceptance/dogfood gate of #300 slice 6**, rather than
  blocking implementation of slices 3–5.

### 2. Smart App Control verification gate moved to pre-release

- On 2026-12-25, Smart App Control was off on the reference PC (unsigned local build exited 0, no
  CodeIntegrity 3076 or 3077 events). Because that PC cannot test ON or evaluation mode without
  changing the owner's security settings, that real-PC verification moves from "before #300 is
  written" to **before the first official release**, to be executed on a PC that already has Smart
  App Control enabled or in evaluation mode.
- Both `pt-build` and `install.ps1 -FromSource` must surface a distinct, actionable
  blocked-program error when OS policy blocks `pt-build` itself, a Cargo build script or
  proc-macro, or any built executable. In line with
  [ADR 0029 §4](0029-pr-mock-preview-launcher.md#honest-cooperative-trust-boundary), that message
  never suggests disabling, pausing, or weakening Smart App Control.

### 3. Phased delivery of #300

- Replacement over an existing install (#300 slices 3–6) may land and be dogfooded independently
  of first-install packaging (#300 slice 7), so packaging work does not delay dogfooding or core
  product work.
- All first-install rules of
  [ADR 0029 §5](0029-pr-mock-preview-launcher.md#5-installation-manager--dual-mode-installps1-and-local---signed-transition-300-57)
  and
  [ADR 0034 §1](0034-update-in-installer-folder.md#1-the-install-folder-is-the-one-the-installer-recorded)
  remain unchanged for slice 7 when it lands.

## Owner decisions

Pending owner review. Accepting this ADR adopts column "Decision A (recommended, written above)".

| # | Question | Decision A (recommended, written above) | Alternative B (not taken) |
|---|---|---|---|
| 1 | Unpackaged entry point and real-PC trial timing (§1) | Probe both `%APPDATA%` and `%LOCALAPPDATA%` and fail closed with no bypass; add `install-from-source.cmd` using full `System32` PowerShell 5.1; read installed version/commit from executables; trial `install-from-source.cmd` and `pwrtmr start` breakaway at slice 6 acceptance/dogfood | Require the full unpackaged real-PC trial before writing slices 3–5, or omit a dedicated Explorer `.cmd` entry point |
| 2 | Smart App Control verification gate timing (§2) | Move ON / evaluation mode real-PC verification to before the first official release on a PC that already has it enabled; require distinct blocked-program errors without advising disabling it | Keep #300 blocked until a Smart App Control-enabled test PC is obtained before implementation |
| 3 | Phased delivery of #300 (§3) | Allow replacement over an existing install (slices 3–6) to land and be dogfooded independently of first-install packaging (slice 7) | Hold slices 3–6 until first-install packaging (slice 7) is complete |

## Rejected alternatives

- **Toggling Smart App Control on the owner's reference PC.** Altering the owner's OS security
  settings to run a pre-implementation check is unacceptable (and turning Smart App Control back on
  on Windows 11 after disabling it is not a routine toggle).
- **Adding a flag to skip the `AppData` / `LocalCache` virtualization probe.** A bypass flag
  re-opens the exact silent failure where an agent writes to per-package storage that Explorer and
  unpackaged processes never see.
- **Keeping #300 slices 3–5 blocked indefinitely.** Neither an unbuilt `install-from-source.cmd`
  nor an unavailable Smart App Control-enabled PC prevents safely designing, implementing, and
  unit-testing slices 3–5 against the fail-closed contract.

## Consequences

- While this ADR is `proposed`, no accepted ADR is modified. **Dated `Amended by` notes in
  [ADR 0044](0044-source-install-through-core.md) (Consequences pre-implementation gate and §2/§4
  entry-point mechanics) will be added only upon owner acceptance**, in the acceptance pull request.
- If accepted:
  - #300 slices 3–5 may proceed without waiting for a Smart App Control-enabled PC or an unpackaged
    trial of slice 6 code;
  - #300 slice 6 acceptance/dogfood validates `install-from-source.cmd` and `pwrtmr start`
    job-breakaway on a real PC;
  - #300 slice 7 (first-install packaging) may follow independently without delaying dogfooding;
  - pre-release verification before the first official release includes Smart App Control ON and
    evaluation mode on a PC where it is already enabled.
- Tests required for #300: virtualization probe refusing when `%APPDATA%` or `%LOCALAPPDATA%`
  is redirected into `LocalCache` (with no bypass flag); `install-from-source.cmd` invoking the
  full `System32` Windows PowerShell 5.1 path, writing its outcome log outside `AppData`, and
  staying open; approval metadata reading version and commit from installed executables rather than
  the uninstall registry entry; build-folder `powertamer.exe` distinguished from the installed
  core; and distinct blocked-program errors for `pt-build`, Cargo build scripts, and built
  executables without suggesting weakening Smart App Control.
