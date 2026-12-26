# ADR 0046: Source-install entry point and Smart App Control gate timing

- Status: proposed
- Date: 2026-12-26
- Partially supersedes: [ADR 0044](0044-source-install-through-core.md#consequences) (Consequences, last item only: the two real-PC checks before #300 is written)
- Extends: [ADR 0044](0044-source-install-through-core.md) §2 (where installed version and commit are read) and §4 (entry point, probe timing, and outside-install-folder refusal)
- Builds on: [ADR 0029](0029-pr-mock-preview-launcher.md), [ADR 0035](0035-command-line-client.md)
- Issues: #300, #354, #57

## Context

[ADR 0044](0044-source-install-through-core.md#consequences) ends with a pre-implementation gate:

> To check on a real PC before #300 is written: whether an agent's terminal reads and writes the
> real `AppData`, and how Smart App Control treats an unsigned local build.

Real-PC observations on 2026-12-25 (`#300`) established the following facts (no machine-specific
identifiers recorded):

- **Packaged-host virtualization.** One packaged (MSIX) agent host virtualized both `%APPDATA%`
  and `%LOCALAPPDATA%` into per-package `LocalCache` storage, detected by the probe described in
  `AGENTS.md`. Writes there are invisible to Explorer and other unpackaged processes.
- **Smart App Control on the reference PC.** Smart App Control was off on the owner's reference PC,
  and unsigned local builds ran with exit code 0 and produced no CodeIntegrity 3076 or 3077 events.
  That PC therefore cannot exercise Smart App Control ON without altering the owner's security
  settings, which must not be done.
- **Running core location.** A running PowerTamer core (`powertamer.exe`) can come from a build
  folder rather than the install folder.
- **Uninstall registry lag.** The Windows uninstall registry entry's `DisplayVersion` can lag
  behind the files actually installed.

**Not observed on a real PC:**

- A `.cmd` opened by a double-click in File Explorer starts `cmd.exe`, which starts Windows
  PowerShell 5.1. On 2026-12-25 a trial file did this on a GitHub-hosted Windows runner, opened by a
  command: the window reached the real `AppData` and a program it started outlived it. Nobody has
  yet double-clicked it in File Explorer on a personal PC, so whether that window reaches the real
  `AppData` there, finds the build tools, and lets a program outlive it is still unknown. Other
  agent terminals (including unpackaged hosts) also remain to be tested.

Keeping both ADR 0044 checks as hard prerequisites before any #300 code is written stalls slices
that do not depend on a double-click trial, even though the virtualization defect has a direct
fail-closed mitigation and Smart App Control ON cannot be exercised on the reference PC today.

## Decision

### 1. Packaged-host refusal, entry point, and trial timing

- **Fail-closed virtualization probe.** At startup, before building or modifying anything,
  `install.ps1 -FromSource` probes both `%APPDATA%` and `%LOCALAPPDATA%` for MSIX
  package-virtualized `LocalCache` redirection (extending the `AGENTS.md` check to cover both
  roots). It stops immediately with a clear refusal if either root is virtualized **or if the probe
  cannot tell**. No option or flag skips or bypasses the probe.
- **Refuse administrator rights.** `install.ps1 -FromSource` refuses to run with administrator
  rights, preserving
  [ADR 0029 §5](0029-pr-mock-preview-launcher.md#5-installation-manager--dual-mode-installps1-and-local---signed-transition-300-57)
  (ordinary user privileges).
- **Entry point (`install-from-source.cmd`).** `install-from-source.cmd`:
  - invokes Windows PowerShell 5.1 by its full `System32` path;
  - requests `-ExecutionPolicy RemoteSigned` for that run only (**never `Bypass`**; a policy set
    by an organization still wins);
  - never resolves `powershell.exe` from the checkout;
  - writes the outcome to a gitignored log file outside `AppData`; and
  - stays open so the person sees the result.
- **Who opens the entry point.** A person opens `install-from-source.cmd`. An agent inside a
  packaged host **never** opens it, by any means (`AGENTS.md`). An agent in an unpackaged terminal
  may run `install.ps1 -FromSource` itself and pass on the person's explicit answer
  ([ADR 0044 §2](0044-source-install-through-core.md#2-one-approval-bound-to-what-it-names)), after
  the same checks.
- **Approval identity unchanged (ADR 0044 §2).** The single approval message of
  [ADR 0044 §2](0044-source-install-through-core.md#2-one-approval-bound-to-what-it-names) is
  preserved verbatim: shown after the source is sealed and before any candidate code runs, bound
  to the full commit SHA, sealed source digest, build recipe with tool versions, and the installed
  build's version and commit, including re-approval if any bound identity value changes before the
  core stops (and the core refusing a package whose commit or source digest is not the approved
  one). **Installed version and commit** are read from the **installed executables**, never from
  the Windows uninstall registry. An agent may show the message and pass on the person's explicit
  answer to that message, never its own judgment, an earlier yes, or a standing instruction.
- **Running core outside the install folder.** Only one core runs in a session. When the running
  core does not run from the install folder, the script names that folder, asks the person to quit
  it, and stops without ever closing or ending it (re-checked before step 5 and before any forced
  step). This refusal differs deliberately from ordinary NSIS maintenance under
  [ADR 0035 §5](0035-command-line-client.md#5-quit).
- **Slices 3–7 of #300:**
  - Slice 3: core reads and verifies a source package (no caller yet).
  - Slice 4: running core installs a verified source package via the existing update path.
  - Slice 5: detached swap after a forced stop (needs a child process to outlive the script's
    window).
  - Slice 6: `install.ps1 -FromSource` and `install-from-source.cmd`.
  - Slice 7: first-install packaging (per-user installer built from the sealed copy).
- **Trial timing.** Slices 3 and 4 may be written upon acceptance. The harmless real-PC
  double-click trial (confirming that the window reaches the real `AppData`, finds the build tools,
  and lets a child process outlive the window) must run **before slices 5 and 6 are written**; if
  it fails, another ADR decides how the install starts and slices 5–6 wait. The integrated
  `install-from-source.cmd` with `pwrtmr start` (including job-breakaway behavior,
  [ADR 0035 §4](0035-command-line-client.md#4-launching-powertamerexe-from-pwrtmr)) is tried again
  at slice 6 acceptance.

### 2. Smart App Control gate timing

- The real-PC Smart App Control verification moves from "before #300 is written" to **before the
  first official release**, tracked under **`#57`**.
- Verification must test with Smart App Control **ON** (not evaluation mode alone, which does not
  demonstrate the blocked-program UX) on a PC that already has it enabled — never by toggling the
  owner's setting.
- Blocked-program errors must be distinct and actionable:
  - owned by **`install.ps1`** (the caller) when `pt-build` itself cannot start;
  - owned by **`pt-build`** (propagated by `install.ps1`) when Cargo build scripts/proc-macros or
    built executables are blocked.
- In line with
  [ADR 0029 §4](0029-pr-mock-preview-launcher.md#honest-cooperative-trust-boundary), neither error
  ever suggests disabling, pausing, or weakening Smart App Control.

### 3. Phased delivery of #300

- Replacement over an existing install (slices 3–6) may land and be dogfooded independently of
  first-install packaging (slice 7), so packaging work does not delay dogfooding or core product
  work.
- The first-install rules of
  [ADR 0029 §5](0029-pr-mock-preview-launcher.md#5-installation-manager--dual-mode-installps1-and-local---signed-transition-300-57)
  and
  [ADR 0034 §1](0034-update-in-installer-folder.md#1-the-install-folder-is-the-one-the-installer-recorded)
  remain unchanged for slice 7.

## Owner decisions

Pending owner review. Accepting this ADR adopts the "Recommended (written above)" column.

| # | Question | Recommended (written above) | Other options (not taken) |
|---|---|---|---|
| 1 | Entry point (§1) | **A:** double-click `install-from-source.cmd`, while unpackaged terminals may run `install.ps1 -FromSource` | **B:** terminal only |
| 2 | Trial timing (§1) | **B:** before slices 5 and 6, while slices 3 and 4 start upon acceptance | **A:** at the end of slice 6. **C:** before any code |
| 3 | Smart App Control ON check (§2) | **A:** before the first official release, tracked under `#57` | **B:** before any code |
| 4 | Phased delivery (§3) | **A:** replacement (slices 3–6) before first install (slice 7) | **B:** both together |

## Rejected alternatives

- **Toggling Smart App Control on the owner's reference PC.** Altering the owner's OS security
  settings to run a pre-implementation check is unacceptable.
- **Accepting Smart App Control evaluation mode alone.** Evaluation mode does not demonstrate the
  blocked-program UX.
- **Using `-ExecutionPolicy Bypass` in `install-from-source.cmd`.** Requesting `RemoteSigned` for
  that run only preserves organization-set policies instead of bypassing script policy broadly.
- **Adding a flag to skip the `AppData` / `LocalCache` virtualization probe, or proceeding when the
  probe cannot tell.** Either re-opens the silent failure where writes land in per-package storage
  that Explorer and unpackaged processes never see.
- **Closing or terminating a core running outside the install folder.** A dev build from a build
  folder may hold unsaved work or active diagnostics; the script names its folder, asks the person
  to quit it, and stops.
- **Holding slices 3 and 4 until both real-PC checks finish.** Neither slice depends on a
  double-click trial or a Smart App Control ON PC.

## Consequences

- While this ADR is `proposed`, no accepted ADR is modified. **Dated `Partially superseded by` and
  `Extended by` notes in [ADR 0044](0044-source-install-through-core.md) (Consequences last item,
  §2, and §4) will be added only upon owner acceptance**, in the acceptance pull request.
- If accepted:
  - #300 slices 3 and 4 may be written immediately without waiting for the real-PC double-click
    trial or a Smart App Control ON PC;
  - the harmless real-PC double-click trial runs before slices 5 and 6 are written; if it fails,
    another ADR decides how the install starts and slices 5–6 wait;
  - the integrated `install-from-source.cmd` with `pwrtmr start` is tried again at slice 6
    acceptance;
  - #300 slice 7 (first-install packaging) may follow independently without delaying dogfooding;
  - Smart App Control ON verification is required before the first official release, tracked under
    `#57`.
- Tests required for #300:
  - virtualization probe refusing when `%APPDATA%` or `%LOCALAPPDATA%` is redirected into
    `LocalCache` or when the probe cannot tell, with no bypass flag;
  - administrator-rights refusal;
  - `install-from-source.cmd` invoking the full `System32` Windows PowerShell 5.1 path with
    `-ExecutionPolicy RemoteSigned` (never `Bypass`), never resolving `powershell.exe` from the
    checkout, writing its outcome log outside `AppData`, and staying open;
  - unpackaged-terminal invocation of `install.ps1 -FromSource` running the same checks;
  - approval metadata reading installed version and commit from installed executables rather than
    the uninstall registry, and re-asking if any bound identity value changes before the core stops;
  - a running core outside the install folder named and refused without ever being closed or ended,
    re-checked before step 5 and before any forced step;
  - distinct blocked-program errors owned by `install.ps1` when `pt-build` cannot start and by
    `pt-build` (propagated by `install.ps1`) when Cargo build scripts/proc-macros or built
    executables are blocked, without suggesting disabling or weakening Smart App Control.
