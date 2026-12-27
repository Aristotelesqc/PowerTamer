# ADR 0046: Source-install entry point and Smart App Control gate timing

- Status: accepted
- Date: 2026-12-26
- Accepted: 2026-12-26
- Partially supersedes: [ADR 0044](0044-source-install-through-core.md#consequences) (Consequences, last item only: the two real-PC checks before #300 is written)
- Extends: [ADR 0044](0044-source-install-through-core.md) §2 (where installed version and commit are read) and §4 (entry point, probe timing, and outside-install-folder refusal)
- Builds on: [ADR 0029](0029-pr-mock-preview-launcher.md), [ADR 0035](0035-command-line-client.md)
- Issues: #300, #354, #57, #565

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
- **2026-12-26 unpackaged-terminal probe.** On 2026-12-26, one unpackaged agent terminal passed the
  `%APPDATA%` / `%LOCALAPPDATA%` `LocalCache` probe without running a full Explorer double-click or
  worker-independence trial. That single probe does not validate other terminals, Explorer
  double-click behavior, tool discovery, or worker lifetime.

**Not observed on a real PC:**

- A `.cmd` opened by a double-click in File Explorer starts `cmd.exe`, which starts Windows
  PowerShell 5.1. On 2026-12-25 a trial file did this on a GitHub-hosted Windows runner, opened by a
  command: the window reached the real `AppData` and a program it started outlived it. Nobody has
  yet double-clicked it in File Explorer on a personal PC, so whether that window reaches the real
  `AppData` there, finds the build tools, and lets a program outlive it is still unknown. Other
  agent terminals also remain to be tested.
- Independent build-worker survival across a PowerTamer quit/relaunch and UI reconnection has not
  yet been verified on a personal PC.

**2026-12-26 owner direction (`#565`):** For an existing installed developer build,
`General -> Updates` is the target primary everyday entry point, while `install-from-source.cmd`
and unpackaged terminal / `pwrtmr` workflows remain permanent paths for bootstrap, repair,
on-demand script installs, and human-requested agent runs.

Keeping both ADR 0044 checks as hard prerequisites before any #300 code is written stalls
caller-agnostic core slices that do not depend on a double-click or worker trial, even though the
virtualization defect has a direct fail-closed mitigation and Smart App Control ON cannot be
exercised on the reference PC today.

## Decision

### 1. Packaged-host refusal, entry point, and trial timing

- **Entry-point hierarchy.**
  - **`General -> Updates` (`#565`, invoking a trusted core operation)** is the target primary daily
    path for an existing installed developer build.
  - **`install-from-source.cmd` (Explorer double-click) and unpackaged terminal / `pwrtmr`** remain
    permanent paths for bootstrap (first install), repair of a stuck core, manual on-demand script
    installs, and human-requested agent runs.
- **On-demand default; background preparation strictly opt-in.** Clean installations default to
  `manual`. By default, the script path (`install.ps1 -FromSource` / `install-from-source.cmd`)
  runs the full build-and-install chain **on demand**. Background download and compilation (`#565`)
  is strictly an **opt-in configurable option**, governed by a separate ADR (amending
  [ADR 0044](0044-source-install-through-core.md) §§1–2 and
  [ADR 0029](0029-pr-mock-preview-launcher.md) §§2–5) before dependent code lands; until that ADR
  is accepted,
  [ADR 0044 §2](0044-source-install-through-core.md#2-one-approval-bound-to-what-it-names)'s single
  pre-build approval stays in force.
- **Day-one CLI parity ([ADR 0035 §14](0035-command-line-client.md#14-parity-with-the-interface-the-command-line-grows-with-every-feature)).**
  Every source-update option, preparation trigger, status/cancellation control, and explicit
  installation confirmation exposed in the UI must also be wired through `pwrtmr` via the shared
  core contract — reflecting that *human-first* includes a person asking an agent in an unpackaged
  terminal to run or prepare an update — while strictly preserving
  [ADR 0044 §2](0044-source-install-through-core.md#2-one-approval-bound-to-what-it-names) (the
  agent shows the exact bound approval message and relays the person's explicit yes for that
  message; never autonomous approval, never from a packaged MSIX host). *Honest limit (mirroring
  [ADR 0044 §1](0044-source-install-through-core.md#1-the-core-installs-a-source-package-and-only-that)):*
  "never autonomous approval" is an agent and policy boundary, because the same-user pipe cannot
  cryptographically distinguish a human's relayed yes from another same-user caller.
- **Fail-closed virtualization probe.** At startup, before building or modifying anything,
  `install.ps1 -FromSource` **and any standalone or source-update `pwrtmr` path** probe both
  `%APPDATA%` and `%LOCALAPPDATA%` for MSIX package-virtualized `LocalCache` redirection (extending
  the `AGENTS.md` check to cover both roots). They stop immediately with a clear refusal if either
  root is virtualized **or if the probe cannot tell**. No option or flag skips or bypasses the
  probe.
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
  may run `install.ps1 -FromSource` or `pwrtmr` itself and pass on the person's explicit answer
  ([ADR 0044 §2](0044-source-install-through-core.md#2-one-approval-bound-to-what-it-names)), after
  the same checks. Never autonomous approval; never from a packaged MSIX host.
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
  it, and stops without ever closing or ending it (re-checked before the swap after a forced stop
  and before any forced step). This refusal differs deliberately from ordinary NSIS maintenance
  under [ADR 0035 §5](0035-command-line-client.md#5-quit).
- **Slices 3–7 of #300 (caller-agnostic slices 3 and 4):**
  - Slice 3: core reads and verifies a source package (extensible verification carrying display
    metadata such as commit, date, subject, digests, and `schema_ceilings`; no caller yet).
  - Slice 4: running core installs a verified source package via the existing update path
    (`updates.install_source` core action accepting explicit package path, full `SHA-40`
    `expected_commit`, full canonical `SHA-256` `expected_source_digest`,
    `expected_installed_version`, and `expected_installed_commit`; the caller verifies recipe and
    tool versions before calling `updates.install_source`, preserving
    [ADR 0044 §2](0044-source-install-through-core.md#2-one-approval-bound-to-what-it-names)'s
    binding). The core **never deletes the caller's external package folder** (on success,
    temporary refusal, or permanent refusal); only the core's internal copy under `updates\`
    follows [ADR 0044 §1](0044-source-install-through-core.md#1-the-core-installs-a-source-package-and-only-that)
    until a separate follow-up ADR amends it for a durable candidate slot.
  - Slices 3 and 4 must be **caller-agnostic** so `install.ps1`, `pwrtmr`, and
    `General -> Updates` (`#565`) share the exact same core contract with zero rework.
  - Slice 5: detached swap after a forced stop (needs a child process to outlive the script's
    window).
  - Slice 6: `install.ps1 -FromSource` and `install-from-source.cmd`.
  - Slice 7: first-install packaging (per-user installer built from the sealed copy).
- **Trial timing.** Slices 3 and 4 may be written upon acceptance. Before slices 5 and 6 (or
  `#565`'s independent build worker) are written, run the harmless real-PC trial covering
  **both**:
  - (a) the Explorer double-click `.cmd` window (confirming that the window reaches the real
    `AppData`, finds the build tools, and lets a child process outlive the window); and
  - (b) **independent worker survival across PowerTamer quit/relaunch and UI reconnection**.
  If either fails, another ADR decides the start/worker mechanism and dependent slices wait. The
  integrated `install-from-source.cmd` with `pwrtmr start` (including job-breakaway behavior,
  [ADR 0035 §4](0035-command-line-client.md#4-launching-powertamerexe-from-pwrtmr)) is tried again
  at slice 6 acceptance.

*Amended by [ADR 0047](0047-background-source-preparation.md#5-day-one-pwrtmr-cli-parity-host-safety-and-564-independence) §§1–3
and 5 (2026-12-27). The separate ADR that this section waits for is accepted: background preparation
is opt-in and off by default, and a prepared candidate is kept. When a person asks for it, any
agent, packaged (MSIX) or not, may ask the running core through `pwrtmr` to prepare or install an
update; from a packaged host it still never starts the script, `install-from-source.cmd`,
`pt-build.exe`, an installer or PowerTamer itself. Before the first use from a packaged host, a
real-PC check confirms that `pwrtmr` reaches the core. When no core answers, the agent stops and
says so. The virtualization probe covers the programs that
build, write or replace files themselves (`install.ps1 -FromSource`, the builder, and the core
before `updates.install_source`), not a `pwrtmr` command that only asks the running core.
`updates.install_source` also takes `expected_package_digest`. Trial (a) gates `#300` slices 5 and 6
alone, and trial (b) gates only the independent build worker. An agent still never approves in the
person's place, the probe has no bypass, and every other rule of this section stands.*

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

The owner accepted **A / B / A / A** on 2026-12-26, adopting the "Decision (written above)" column.

| # | Question | Decision (written above) | Other options (not taken) |
|---|---|---|---|
| 1 | Entry points (§1) | **A:** `General -> Updates` primary daily path for installed dev builds + full `pwrtmr` CLI parity + `install-from-source.cmd` / unpackaged terminal kept permanently for bootstrap, repair, on-demand script installs, and human-asked agent runs (with `#565` background prep strictly opt-in under a separate ADR) | **B:** double-click `.cmd` / terminal only. **C:** terminal only |
| 2 | Trial timing (§1) | **B:** before slices 5–6 and `#565`'s independent worker (covering both Explorer double-click and worker independence/reconnection), while slices 3–4 start upon acceptance | **A:** at the end of slice 6. **C:** before any code |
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
  double-click trial, a worker-independence trial, or a Smart App Control ON PC.
- **Silent or default-on background compilation without explicit opt-in.** Compiling source code
  executes build scripts, proc-macros, and frontend tooling with ordinary user privileges and
  consumes CPU, I/O, and disk. Clean installs default to `manual`, and background preparation
  (`#565`) is strictly opt-in under a separate ADR amending ADR 0044 §§1–2 and ADR 0029 §§2–5.

## Consequences

- Dated `Partially superseded by` and `Extended by` notes are added in
  [ADR 0044](0044-source-install-through-core.md) (Consequences last item, §2, and §4) as part of
  this acceptance.
- In effect:
  - #300 caller-agnostic slices 3 and 4 may be written immediately without waiting for the real-PC
    trial or a Smart App Control ON PC, so `install.ps1`, `pwrtmr`, and `General -> Updates`
    (`#565`) share the exact same core contract with zero rework;
  - the harmless real-PC trial covering both (a) the Explorer double-click `.cmd` window and
    (b) independent worker survival across PowerTamer quit/relaunch and UI reconnection runs
    before slices 5 and 6 and before `#565`'s independent build worker are written; if either
    fails, another ADR decides the start/worker mechanism and dependent slices wait;
  - the integrated `install-from-source.cmd` with `pwrtmr start` is tried again at slice 6
    acceptance;
  - background preparation (`#565`) remains strictly opt-in and gated on a separate ADR amending
    ADR 0044 §§1–2 and ADR 0029 §§2–5 before dependent code lands; until then, ADR 0044 §2's single
    pre-build approval stays in force;
  - every source-update control exposed in the UI carries day-one `pwrtmr` CLI parity through the
    shared core contract (ADR 0035 §14), while keeping approval strictly human-only and never from
    a packaged MSIX host;
  - #300 slice 7 (first-install packaging) may follow independently without delaying dogfooding;
  - Smart App Control ON verification is required before the first official release, tracked under
    `#57`.
- Tests required for #300:
  - caller-agnostic slice 3 package verification preserving display metadata (commit, date,
    subject, digests, `schema_ceilings`) and slice 4 `updates.install_source` accepting explicit
    package path, full `SHA-40` `expected_commit`, full canonical `SHA-256`
    `expected_source_digest`, `expected_installed_version`, and `expected_installed_commit` (with
    caller verification of recipe/tool versions), never deleting the caller's external package
    folder on success, temporary refusal, or permanent refusal (only the internal copy under
    `updates\` follows ADR 0044 §1 until a follow-up ADR amends it);
  - virtualization probe in `install.ps1 -FromSource` and any standalone or source-update
    `pwrtmr` path refusing when `%APPDATA%` or `%LOCALAPPDATA%` is redirected into `LocalCache` or
    when the probe cannot tell, with no bypass flag;
  - administrator-rights refusal;
  - `install-from-source.cmd` invoking the full `System32` Windows PowerShell 5.1 path with
    `-ExecutionPolicy RemoteSigned` (never `Bypass`), never resolving `powershell.exe` from the
    checkout, writing its outcome log outside `AppData`, and staying open;
  - unpackaged-terminal invocation of `install.ps1 -FromSource` and `pwrtmr` running the same
    checks and honoring human-only bound approval (with the honest same-user-pipe limit);
  - approval metadata reading installed version and commit from installed executables rather than
    the uninstall registry, and re-asking if any bound identity value changes before the core stops;
  - a running core outside the install folder named and refused without ever being closed or ended,
    re-checked before the swap after a forced stop and before any forced step;
  - distinct blocked-program errors owned by `install.ps1` when `pt-build` cannot start and by
    `pt-build` (propagated by `install.ps1`) when Cargo build scripts/proc-macros or built
    executables are blocked, without suggesting disabling or weakening Smart App Control.
