# ADR 0047: Opt-in background source preparation, bundled build tool, and durable source candidate

- Status: proposed
- Date: 2026-12-26
- Partially supersedes: [ADR 0044](0044-source-install-through-core.md#1-the-core-installs-a-source-package-and-only-that) §1 (a prepared candidate is kept in its own durable slot after a refusal or a failure; the core's internal copy under `updates\source\` is still deleted) and [§2](0044-source-install-through-core.md#2-one-approval-bound-to-what-it-names) (split preparation approval vs explicit installation confirmation, for builds of merged `dev` commits prepared through the core, in the background or by hand); [ADR 0029](0029-pr-mock-preview-launcher.md#3-preview-manager-cfgpowertamer_mock--developer_mode-298-299) §3 ("Never auto-compile" and normal-quit preview-build draining), §2 step 5 and §4 (Gate 1 and "No silent approval inheritance": the approval of each build), for opt-in upstream `dev` source preparation only
- Amends: [ADR 0034](0034-update-in-installer-folder.md#2-the-swap-touches-only-the-program-files) §2 (`files[]` allowlist for bundled `tools\pt-build.exe` on `local` and `dev` channels, and worker cancellation on updates/uninstalls); [ADR 0029](0029-pr-mock-preview-launcher.md#2-build-manager-toolspt-build-297) §§2, [4](0029-pr-mock-preview-launcher.md#4-honest-cooperative-trust-model-anti-toctou-admission-and-mock-only-execution), [5](0029-pr-mock-preview-launcher.md#5-installation-manager--dual-mode-installps1-and-local---signed-transition-300-57) (managed internal Git mirror, bundled tool provenance, and `General -> Updates` daily source-prep flow); [ADR 0046](0046-source-install-gates.md#1-packaged-host-refusal-entry-point-and-trial-timing) §1 (virtualization probe scope, agent-initiated updates through the running core, trial (a)/(b) split, and `expected_package_digest`); [ADR 0044](0044-source-install-through-core.md#1-the-core-installs-a-source-package-and-only-that) §1 (Limits: a build prepared through the core runs the bundled `pt-build.exe`, not one from a verified checkout) and [§4](0044-source-install-through-core.md#4-when-the-clean-stop-fails-the-steps-of-decision-5c) (the script also ends an active build before the swap that follows a forced stop); [ADR 0035](0035-command-line-client.md#5-quit) §§5, [11](0035-command-line-client.md#11-packaging-and-reaching-pwrtmr) (the installer hook also ends an active build); [ADR 0009](0009-releases-channels-updater.md#3-signed-native-auto-updater) §3 and [ADR 0038](0038-resident-update-lock-transition.md#1-two-lock-separation) §1 (`tools\pt-build.exe` runs from the install folder without `update.lock`); ADR 0038 §§[3](0038-resident-update-lock-transition.md#3-two-phase-resident-install-transition), [5](0038-resident-update-lock-transition.md#5-unchanged-invariants) (before an update replaces any file, the core also ends an active build, and refuses if it does not end)
- Extends: [ADR 0035](0035-command-line-client.md#14-parity-with-the-interface-the-command-line-grows-with-every-feature) §14 (day-one `pwrtmr` CLI parity for all source-prep settings, triggers, status, cancellation, and installation actions)
- Builds on: [ADR 0004](0004-tier-state-machine.md), [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0021](0021-dev-before-first-release.md), [ADR 0025](0025-update-modes-pinning-downgrade.md), [ADR 0027](0027-developer-mode-gates-channel-switching.md), [ADR 0028](0028-in-app-mock-launcher.md), [ADR 0036](0036-updater-staged-build-and-capability-names.md)
- Issues: #565, #300, #354, #57

## Context

[ADR 0046](0046-source-install-gates.md#1-packaged-host-refusal-entry-point-and-trial-timing)
establishes `General -> Updates` (`#565`) as the target everyday entry point for an existing
installed developer build, while keeping `install-from-source.cmd`, `install.ps1 -FromSource`, and
unpackaged terminal / `pwrtmr` workflows permanently for bootstrap, repair of a stuck core,
on-demand script installs, and human-requested agent runs. It also keeps clean installs defaulting
to `manual` and leaves [ADR 0044 §2](0044-source-install-through-core.md#2-one-approval-bound-to-what-it-names)'s
single pre-build approval in force until a separate ADR amends ADR 0044 §§1–2 and ADR 0029 §§2–5.

Three practical gaps remain before `#565` can deliver a reliable everyday workflow on top of
caller-agnostic `#300` slices 3 and 4:

1. **Tooling and source independence.** An installed developer build does not assume a clean,
   up-to-date local checkout exists. Today `pt-build` is not bundled with the installed app, and
   [ADR 0034 §2](0034-update-in-installer-folder.md#2-the-swap-touches-only-the-program-files)
   restricts `files[]` to top-level program files plus `cli\pwrtmr.exe`. Relying on an arbitrary
   user checkout risks dirty trees, detached HEADs, malicious Git config, or missing repositories.
2. **Background preparation vs explicit replacement.** For dogfooding merged `dev` commits without
   waiting interactively through every Cargo and Vite build, the owner wants an explicit, revocable
   opt-in allowing PowerTamer to check, download, or compile verified merged `dev` commits in the
   background (`#565`), while **never** replacing the installed core automatically. Under
   [ADR 0044 §1](0044-source-install-through-core.md#1-the-core-installs-a-source-package-and-only-that),
   an internal source copy is deleted on refusal or failure, and under
   [ADR 0029 §3](0029-pr-mock-preview-launcher.md#explicit-human-trigger-deferred-ci-artifacts-and-build-orchestration-299),
   the core never auto-compiles and drains active builds on quit.
3. **Coexistence with PowerTamer's own purpose, CLI parity, and notifications.** Background builds
   must not silently request `keep-awake`, fight `Drowsy`, lock out signed updates or uninstalls,
   depend on `#564` notifications being present or enabled, or expose UI-only operations absent from
   `pwrtmr` ([ADR 0035 §14](0035-command-line-client.md#14-parity-with-the-interface-the-command-line-grows-with-every-feature)).

Owner direction from `#565` and `#300` (2026-12-26) calls for explicit opt-in background
check/download/compile of merged `dev` commits, full day-one `pwrtmr` parity, and keeping `#564`
independent. This proposed ADR defines that design for owner review before any `#565` background
preparation code lands.

## Decision

### 1. Bundled `pt-build.exe` and Windows-safe managed internal Git mirror

- **`tools\pt-build.exe` in `files[]` (ADR 0034 §2 amendment).** Eligible developer builds bundle
  `pt-build.exe` at the single additional subfolder path `tools\pt-build.exe` inside the
  [ADR 0034 §1](0034-update-in-installer-folder.md#1-the-install-folder-is-the-one-the-installer-recorded)
  install folder, listed in both the NSIS per-user installer and `files[]` with the same path,
  size, and `SHA-256` checks as `cli\pwrtmr.exe`
  ([ADR 0035 §11](0035-command-line-client.md#11-packaging-and-reaching-pwrtmr)).
  - **Eligible channels (Owner choice 1B):** Only `local` and `dev` builds carry
    `tools\pt-build.exe`. `pr` builds and `stable` builds never ship it.
  - **Order of delivery.** The core accepts `tools\pt-build.exe` in a source package, as an
    optional file, before `#300` slice 5 raises `source_install` to `1`. If that is not done in
    time, the package raises its `source_install` version, and an older core refuses it with a
    message that names the ordinary installer.
  - **Strict `stable` exclusion:** `stable` builds never ship `tools\pt-build.exe`, any `tools\`
    directory entry, or any source-preparation UI, IPC descriptor, worker, or catalog key,
    regardless of `developer_mode`. A CI artifact-exclusion check verifies assembled `stable`
    packages and installers contain none of them.
  - **Trusted provenance only:** The core invokes only its bundled `tools\pt-build.exe` from the
    verified install folder — never a binary, wrapper, or build script resolved from a candidate
    checkout, a user worktree, or `PATH` (preserving
    [ADR 0029 §2](0029-pr-mock-preview-launcher.md#2-build-manager-toolspt-build-297)).
- **Worker coordination on updates and uninstalls (Owner choice 2B).** An active build is
  cancelled, and its process tree has ended, before a signed update, a source update (**Update and
  restart**), a manual install, or an uninstall replaces or removes any file. Compiled pieces stay
  in the build cache, so little work is lost.
  - Cancelling ends the build's whole job object, then waits up to 5 s. For an update, the core
    does it. If the tree has still not ended, the update is refused, says why, and changes no file,
    as for any file in use ([ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater)).
  - For a manual install or an uninstall, the installer hook treats a build as it treats
    `pwrtmr.exe` ([ADR 0035 §11](0035-command-line-client.md#11-packaging-and-reaching-pwrtmr)),
    core running or not: after it has stopped the core, it asks the build to stop and waits up to
    5 s. Under `escalate`, the default, it then terminates what remains; under the other
    `install_stop` values it aborts with code 2 before it changes any file.
  - When `install.ps1 -FromSource` goes past the clean stop
    ([ADR 0044 §4](0044-source-install-through-core.md#4-when-the-clean-stop-fails-the-steps-of-decision-5c)),
    the script does the same before its swap, although `tools\pt-build.exe` is in a subfolder. If it
    stops there, it changes no file and starts the installed core again.
  - No build starts again before that update, install, or uninstall ends: queued builds wait, and
    a builder started meanwhile refuses. How the builder learns it is left to the implementation; a
    probe that holds no lock is allowed.
  - The worker runs strictly unelevated (never via [ADR 0007](0007-elevated-helper.md)), never
    holds `update.lock` or `staging.lock` (§3), and never runs from a candidate checkout.
- **App-managed internal Git mirror (no working tree).** Background preparation uses a dedicated
  bare Git mirror managed by PowerTamer under `build-cache\` (outside the replaced program files
  per [ADR 0034 §1](0034-update-in-installer-folder.md#1-the-install-folder-is-the-one-the-installer-recorded)),
  with no checked-out working tree. It never depends on, reads, or mutates a user's personal clone
  or worktree, eliminating failures and risks from dirty, detached, or missing checkouts.
- **Windows-safe Git isolation.** Git starts from an **empty environment**, as `pt-build` already
  does (blocking ambient variables such as `GIT_SSL_NO_VERIFY`, `GIT_SSH_COMMAND`, or custom config
  overrides). Every Git invocation by the managed mirror and bundled `pt-build.exe` also applies
  strict fail-closed isolation:
  - `GIT_CONFIG_NOSYSTEM=1` and global/user Git configuration disabled (isolated empty config,
    blocking `filter.*`, `diff.*.textconv`, `core.fsmonitor`, `core.sshCommand`, `include.*`,
    `includeIf.*`, `alias.*`, and `url.*.insteadOf`);
  - `GIT_ALLOW_PROTOCOL=https` (blocking `file://`, `ext::`, `ssh://`, and local-path transports);
  - `http.followRedirects=false`;
  - `core.symlinks=false`, `core.fsmonitor=false`, and `core.hooksPath` pointed to an empty
    controlled directory;
  - `GIT_NO_REPLACE_OBJECTS=1`;
  - canonical `https://github.com/Aristotelesqc/PowerTamer.git` URL pinned directly (rejecting
    rewrites, redirects to other repositories, or alternate remotes);
  - explicit disk-usage, object/pack-size, file-count, and network/command timeout bounds;
  - **fresh reachability verification:** before preparing or compiling a commit, verify directly
    against the canonical remote that the exact full `SHA-40` commit is merged and reachable on
    `dev` (or `main` when explicitly targeted by an on-demand path) — never trusting cached mirror
    objects or refs alone.
- **Permanent script and repair fallback.** `install.ps1 -FromSource` and `install-from-source.cmd`
  remain permanent paths for bootstrap (first install), repair of a stuck or incompatible core,
  and on-demand manual or human-requested agent runs
  ([ADR 0046 §1](0046-source-install-gates.md#1-packaged-host-refusal-entry-point-and-trial-timing)).
  Smart App Control blocked-program errors remain distinct and actionable per
  [ADR 0046 §2](0046-source-install-gates.md#2-smart-app-control-gate-timing) and never suggest
  disabling, pausing, or weakening Smart App Control.

### 2. Revocable preparation consent vs explicit installation confirmation

- **Honest threat model (NOT an OS sandbox).** Compiling PowerTamer executes `build.rs`, Cargo
  proc-macros, `pnpm` lifecycle scripts, and `vite.config.ts` with the interactive user's ordinary
  Windows privileges. Separating preparation consent from installation confirmation is a **UX,
  availability, and operational-safety boundary** — it is **NOT** OS isolation against a
  compromised commit merged into `dev`. Trust rests on protected upstream `dev`
  (`Aristotelesqc/PowerTamer`), code review, and branch protection.
  ([ADR 0029 §4](0029-pr-mock-preview-launcher.md#honest-cooperative-trust-boundary) states the same
  cooperative boundary for previews.)
- **On-demand / manual default and distinct mode names.** Clean installations default to `manual`.
  By default, script installs (`install.ps1 -FromSource` / `install-from-source.cmd`) run the full
  build-and-install chain on demand. The provisional `#565` **source-update modes** are explicitly
  distinct from [ADR 0025 §1](0025-update-modes-pinning-downgrade.md#1-three-user-facing-update-modes)'s
  **signed** update modes (`Automatic`, `Ask me`, `Manual`):

  | Source-update mode | Network checks | Snapshot download/seal | Background compilation | Auto-install |
  |---|---|---|---|---|
  | `manual` *(default)* | None | None | None (on-demand only) | Never |
  | `check_only` | Merged `dev` remote check | None | None | Never |
  | `download_only` | Merged `dev` remote check | Sealed source snapshot (zero candidate code executed) | None | Never |
  | `download_and_compile` | Merged `dev` remote check | Sealed source snapshot | Compiles verified merged `dev` commit into durable candidate slot | Never |

  On `local` builds, **signed** automatic update checks and applies remain off
  ([ADR 0029 §5](0029-pr-mock-preview-launcher.md#5-installation-manager--dual-mode-installps1-and-local---signed-transition-300-57),
  [ADR 0044 §1](0044-source-install-through-core.md#1-the-core-installs-a-source-package-and-only-that)).
- **Scoped revocable opt-in (Owner decision 4).** Background preparation applies **only** when all
  of the following hold:
  1. the installed build is an eligible developer build carrying bundled `tools\pt-build.exe` (§1);
  2. `developer_mode` is `true` ([ADR 0027](0027-developer-mode-gates-channel-switching.md));
  3. the user has explicitly opted in to `check_only`, `download_only`, or `download_and_compile`;
  4. the target commit is freshly verified as merged on upstream `dev` of
     `Aristotelesqc/PowerTamer` — never arbitrary pull requests, external forks, dirty trees, or
     multi-PR compositions.
  - **Immediate revocation:** Returning the source-update mode to `manual`, or turning off /
    leaving `developer_mode`, immediately revokes the preparation grant: queued work is cleared,
    any active worker receives a cancel request, and future checks stop. An already-ready candidate
    remains in `updates\source-candidates\` until the user explicitly clicks **Discard** or
    installs it. Choosing a mode that allows less stops, in the same way, what the new mode does not
    allow.
  - **Renewed consent on material trust changes:** A change of the upstream repository or of the
    target branch pauses background preparation until the person consents again. A new
    `pt-build.exe` that arrives through a verified install, and tool versions or lock files that a
    merged commit asks for, do **not** revoke consent. They are shown with the candidate, before
    **Update and restart**.
  - **One consent for the background builds.** `download_and_compile` compiles each new merged
    `dev` commit without asking again. The consent shown before it is turned on says so, and says
    that a build runs the code of that commit (threat model above).
  - **Prepared by hand (`manual` / Phase 1).** Pressing **Prepare** in `General -> Updates`, or
    its `pwrtmr` equivalent, shows the values of the message of
    [ADR 0044 §2](0044-source-install-through-core.md#2-one-approval-bound-to-what-it-names) (exact
    commit, source digest, recipe, and installed build). It says that this approval only builds, and
    that the installed PowerTamer is not replaced before **Update and restart**, the second explicit
    approval. Neither changes the source-update mode.
    In **Phase 1**, **Prepare** runs bundled `tools\pt-build.exe` under `build.lock` as a child of
    the running core (stopping cleanly when PowerTamer quits), so Phase 1 does not depend on trial
    (b); **Phase 2** adds the independent worker that survives ordinary quit/relaunch, gated on
    trial (b).
  - **Hard mode boundaries:** `manual` performs zero background network requests. `download_only`
    executes zero candidate code (no `build.rs`, proc-macros, `pnpm` lifecycle scripts, or
    `vite.config.ts`), sealing the snapshot only per
    [ADR 0029 §2](0029-pr-mock-preview-launcher.md#2-build-manager-toolspt-build-297).
  - **On-demand scripts and previews unchanged:** On-demand `install.ps1 -FromSource` keeps
    [ADR 0044 §2](0044-source-install-through-core.md#2-one-approval-bound-to-what-it-names)'s
    single pre-build approval (extended by ADR 0046 §1), and preview builds keep
    [ADR 0029 §4](0029-pr-mock-preview-launcher.md#4-honest-cooperative-trust-model-anti-toctou-admission-and-mock-only-execution)'s
    two approvals.
- **Explicit replacement only.** Only an explicit **Update and restart** action (invoked through
  the UI or `pwrtmr`) authorizes replacing the installed core — **never** normal quit, relaunch,
  Windows reboot, countdown, or notification dismissal.
  - The action binds the exact candidate and installed identity (extending caller-agnostic `#300`
    slice 4 and amending
    [ADR 0046 §1](0046-source-install-gates.md#1-packaged-host-refusal-entry-point-and-trial-timing)):
    full `SHA-40` `expected_commit`, full canonical `SHA-256` `expected_source_digest`, full
    canonical `SHA-256` `expected_package_digest` (the only value that distinguishes two builds of
    the same commit), `expected_installed_version` and `expected_installed_commit` (read from the
    **installed executables**, never the Windows uninstall registry), and caller-verified recipe and
    tool versions/provenance.
  - **Zero silent substitution:** If a newer merged `dev` commit finishes compiling before the user
    confirms, confirmation never silently swaps in the newer candidate. Either the exact confirmed
    candidate is verified and installed, or the stale confirmation is refused and the user must
    confirm the new candidate explicitly.
  - **Full both-phase revalidation:** Replacement runs through the core's existing source-install
    path with full [ADR 0038 §3](0038-resident-update-lock-transition.md#3-two-phase-resident-install-transition)
    both-phase revalidation: package manifest, file sizes and `SHA-256`, `schema_ceilings`,
    `developer_mode`, reparse-point checks, `other_session_active` fail-closed gate, and
    [ADR 0044 §3](0044-source-install-through-core.md#3-developer-mode-a-live-stream-and-an-open-mock)
    live-stream lease and open-mock refusals.

### 3. Durable prepared candidate slot and independent worker lifecycle

- **Immutable digest-named directories with atomic pointer swap.** Compiled source candidates are
  stored under `updates\source-candidates\<package_digest>\` (containing matched `powertamer.exe`,
  `powertamer-ui.exe`, `cli\pwrtmr.exe`, optional `tools\pt-build.exe` on `local` and `dev` builds,
  and the typed package manifest), published into a **durable source candidate slot** by an atomic
  pointer swap after full verification. An install still copies the candidate to
  `updates\source\`, and deletes that copy as ADR 0044 §1 says: only the candidate stays.
- **Strictly separate from signed staging.** `updates\source-candidates\` is strictly separate from
  [ADR 0036](0036-updater-staged-build-and-capability-names.md)'s signed staging folder
  `updates\staged\` (and from the core's in-flight install copy under `updates\source\`). It never
  becomes, replaces, hides, or discards a staged signed build and never moves signed per-channel
  high-water marks.
- **Durability and retention.** Unlike the core's internal copy, which
  [ADR 0044 §1](0044-source-install-through-core.md#1-the-core-installs-a-source-package-and-only-that)
  deletes after every result, the durable source candidate slot:
  - survives ordinary app quit and relaunch;
  - survives Windows reboot;
  - survives temporary install vetoes (live `Remote-stream lease`, open installed mock,
    `other_session_active`, unclean drain, or user cancellation before Phase 2);
  - **preserves the last valid candidate** if a newer background build fails, is cancelled, or fails
    verification;
  - is cleared only by an explicit **Discard** action, by its own successful install, by a newer
    valid candidate that takes its place, or by the core when a later verification finds the
    candidate itself invalid (never for a temporary refusal). A signed update does not clear it.
- **One owner for the slot.** The builder writes a candidate elsewhere, moves it in complete by
  renaming its folder, and records it in the preparation state. It never moves the pointer and never
  deletes a candidate. Only the core verifies a candidate and moves or clears the pointer, and only
  while it holds `staging.lock` and no `update-tx.json` exists. Under the same conditions it deletes
  only the candidates that it has itself installed, replaced, found invalid when it verified them,
  or been asked to discard, never one that it has not examined yet. With no core running, new
  candidates wait until a core runs.
- **Failed first start.** A candidate that fails its first start remains recorded by package digest
  (not version), so it does not block another build sharing the same pre-publication version number
  ([ADR 0021 §2](0021-dev-before-first-release.md#2-versions-and-build-identity-before-publication),
  [ADR 0044 §1](0044-source-install-through-core.md#1-the-core-installs-a-source-package-and-only-that)).
- **Independent worker lifecycle.**
  - The preparation worker holds `build.lock` and updates atomic preparation state only — it
    **never** acquires `update.lock` or `staging.lock`.
  - Unlike [ADR 0029 §3](0029-pr-mock-preview-launcher.md#explicit-human-trigger-deferred-ci-artifacts-and-build-orchestration-299)'s
    rule draining preview builds on normal quit, an opt-in upstream `dev` preparation worker stays
    alive across ordinary PowerTamer quit and relaunch. Upon relaunch, both `General -> Updates` and
    `pwrtmr` reconnect to the active worker's atomic state and bounded log stream, showing real
    phase progress (or honest indeterminate status when step totals are unknown — never fabricated
    percentages), cancellation, and actionable localized errors.
  - **Coalescing and concurrency limit:** At most one build runs at a time under `build.lock`.
    Rapid merges on `dev` coalesce cleanly (superseded unstarted queue entries are replaced by the
    newest verified merged `dev` commit without interrupting or spawning a second concurrent build).
  - **Update and uninstall fencing:** Worker cancellation before signed updates, **Update and
    restart**, manual installs, and uninstalls follows the single rule in §1 (Owner choice 2B) so no
    worker ever stalls P0 recovery or leaves binaries locked.

### 4. Configurable resource policies and `Drowsy` coexistence (ADR 0004)

Resource policy is a **separate configurable setting** from the source-update mode (§2), letting
users choose how aggressively PowerTamer constrains compilation independently of whether it checks,
downloads, or compiles:

| Resource policy | Behavior |
|---|---|
| **Energy saving** | Defers or pauses background builds whenever PowerTamer is reducing consumption (e.g., `Drowsy`, DC/battery power, or Energy Saver active). |
| **Balanced** *(default, Owner choice 3A)* | Bounded parallelism (e.g., `-j 2`, configurable), low CPU priority across the child process tree (`cargo`, `rustc`, `node`, `pnpm`, `link.exe`), **paused on battery and UPS (DC) power** (quiet hours optional/deferred; measure whether even two compilers keep one core busy and prevent reaching `Drowsy`). |
| **Availability first** | Allows background preparation to continue while `Away` (subject to configured battery/quiet-hour rules) without requesting `keep-awake` or blocking sleep. |

- **Process-tree priority.** `PROCESS_MODE_BACKGROUND_BEGIN` applies to the calling process, and
  Microsoft does not document that child processes inherit it. A Windows job object therefore sets
  a low CPU priority class and the CPU cap for the whole tree. Low disk I/O priority is wanted, and
  how to give it to the compilers is measured during implementation, not promised here.
- **Zero implicit `keep-awake`.** Background preparation never calls `SetThreadExecutionState`,
  never acquires a keep-awake request, and never blocks explicit sleep, hibernation, or OS idle
  transitions ([ADR 0004](0004-tier-state-machine.md)). Across suspend/resume, the worker pauses
  cleanly or reports an interrupted/resumable state without leaving orphaned locks or corrupted
  candidates.
- **`Drowsy` coexistence and thrashing test.** Because
  [ADR 0004 §2](0004-tier-state-machine.md#2-independent-inputs) and
  [§5](0004-tier-state-machine.md#5-principle-6-superseded-adaptive-observation) evaluate `Drowsy`
  using PDH `max_core_util` (alongside `total_util` and `busy_core_equivalents`), implementation
  must verify on real hardware that bounded low-priority compilation load neither unexpectedly
  holds the PC out of `Drowsy` via `max_core_util` nor creates pause/resume thrashing cycles under
  **Energy saving** or **Balanced**.

### 5. Day-one `pwrtmr` CLI parity, host safety, and `#564` independence

- **Day-one `pwrtmr` parity ([ADR 0035 §14](0035-command-line-client.md#14-parity-with-the-interface-the-command-line-grows-with-every-feature)).**
  Every source-preparation setting (source-update mode, resource policy, parallelism/quiet-hours
  settings), preparation trigger (check/download/compile now), status/progress/log query, cancel,
  discard, and explicit **Update and restart** confirmation action is defined in
  `powertamer-contracts` ([ADR 0006](0006-contracts-protocol-mock.md)) and exposed through `pwrtmr`
  with zero engine logic in the CLI. `pwrtmr` follows the background-by-default rule
  ([ADR 0035 §1](0035-command-line-client.md#1-roles-pwrtmrexe-interprets-powertamerexe-decides))
  and the agent-use rule ([ADR 0035 §10](0035-command-line-client.md#10-agent-use)).
- **Fail-closed virtualization probe and honest pipe limit (amends ADR 0046 §1).** Any program that
  builds, writes, or replaces files itself for a source update runs the fail-closed `%APPDATA%` /
  `%LOCALAPPDATA%` `LocalCache` virtualization probe first, on its own folders, and refuses if
  either root is virtualized or if the probe cannot tell, with no bypass flag. That covers
  `install.ps1 -FromSource`, the builder, and the core before it accepts `updates.install_source`.
  A `pwrtmr` command that only asks the running core, and commands such as `quit`, `forget`, and
  `restore-owned`, are not concerned. Mirroring
  [ADR 0044 §1](0044-source-install-through-core.md#1-the-core-installs-a-source-package-and-only-that)
  and [ADR 0046 §1](0046-source-install-gates.md#1-packaged-host-refusal-entry-point-and-trial-timing),
  "never autonomous approval" is an agent and policy boundary because the same-user named pipe
  cannot cryptographically distinguish a human's relayed yes from another same-user caller.
- **Updates started by an agent (amends ADR 0046 §1; owner decision of 2026-12-26).** When a person
  asks for it, any agent, in any harness, packaged (MSIX) or not, may ask the **running core**,
  through `pwrtmr`, to prepare or install an update. The core starts the builder and does the
  replacement. For each step it asks for, the build and then the replacement, the agent shows the
  message of that step (§2) and passes on the person's answer to it
  ([ADR 0044 §2](0044-source-install-through-core.md#2-one-approval-bound-to-what-it-names)). An
  agent in an unpackaged terminal may also run `install.ps1 -FromSource`, as ADR 0046 §1 sets.
  - From a packaged host, an agent never starts `install.ps1`, `install-from-source.cmd`,
    `pt-build.exe`, an installer, or PowerTamer itself, directly or through Explorer, a scheduled
    task, or any other route.
  - When no core answers, the agent stops and says so. The person opens `install-from-source.cmd`
    or the installer, or asks an agent in an unpackaged terminal.
  - The agent reads the result from the core, never from `AppData` or the registry.
  - Before the first use, a real-PC check confirms that `pwrtmr` reaches the core from a packaged
    host.
- **`#564` independence.** `General -> Updates` remains fully usable — showing active progress,
  bounded logs, warnings, failures, ready candidate metadata, cancel, discard, and **Update and
  restart** — when `#564` notifications are absent, unimplemented, or disabled.
- **Localization and accessibility.** All user-facing strings, progress states, errors, and
  confirmation dialogs use matched English and French Fluent catalog keys
  ([ADR 0003](0003-interface-language.md)), make no left-to-right or Latin-script assumptions
  ([ADR 0043](0043-any-script-and-lagging-translations.md)), and expose accessible determinate or
  indeterminate progress and keyboard-operable controls.

## Owner decisions

*Choices recorded on 2026-12-26 following the review of `fb56757a`. The ADR remains `proposed`
until the owner reviews the revised text and formally accepts it.*

| # | Question | Owner choice (2026-12-26) | Other options (not taken) |
|---|---|---|---|
| 1 | Eligible channels for bundled `tools\pt-build.exe` (§1) | **B:** `local` and `dev` only (not `pr`, not `stable`; verified in CI). | **A:** `local`, `dev`, and `pr`. |
| 2 | Active worker coordination on signed updates, **Update and restart**, and uninstalls (§1, §3) | **B:** cancel the active build and wait for its process tree to end before replacing or removing any file; compiled pieces stay in the build cache. | **A:** copy-on-run for the worker image plus bounded cancel/drain on uninstall. |
| 3 | Default background-compilation resource policy (§4) | **A:** Balanced, paused on battery and UPS (DC) power (measure whether it keeps the PC out of `Drowsy`). | **B:** Energy saving. **C:** Availability first. |
| 4 | Opt-in revocable preparation grant on merged `dev` (§2) | **A:** `manual` default, explicit revocable opt-in for `check_only` / `download_only` / `download_and_compile`, explicit **Update and restart** only. | **B:** keep single pre-build approval for every UI build too. |
| 5 | Updates started by an agent (§5) | Any agent, in any harness (packaged MSIX or not), may ask the running core via `pwrtmr` to prepare or install an update on the owner's request; the core does the work. | Banning packaged-host agents from asking the running core. |

## Rejected alternatives

- **Treating split preparation/installation consent as an OS security sandbox.** Compilation runs
  arbitrary build scripts, proc-macros, and frontend tooling with ordinary user privileges; an
  honest threat model places trust in protected upstream `dev`, never in UX separation.
- **Defaulting clean installs to `download_and_compile`, or auto-installing on quit/relaunch/reboot.**
  Consumes CPU, I/O, disk, and network unasked, and removes the user's explicit control over when
  the resident core is replaced.
- **Bundling `tools\pt-build.exe` in `stable` or `pr` builds.** `stable` excludes developer build
  tooling completely, and `pr` builds are never installed as the resident core under ADR 0029 §5.
- **Copy-on-run worker image surviving across an update (Decision 2A).** Adds a second copy of the
  tool to verify and clean up and lets an old tool finish a build after the update; cancelling and
  preserving the build cache is simpler and avoids stale tool execution.
- **Building from a user's mutable Git checkout or without Windows-safe Git isolation.** Breaks
  reliability on dirty or missing checkouts and exposes background invocations to untrusted Git
  config, hooks, `fsmonitor`, `insteadOf`, `file://`, and `ext::` transports.
- **Holding `update.lock` or `staging.lock` during background compilation, or draining a healthy
  `dev` build on ordinary quit.** Blocks signed updates needlessly and loses long compile progress
  simply because the user closed PowerTamer temporarily.
- **Reusing [ADR 0036](0036-updater-staged-build-and-capability-names.md) `updates\staged\` for
  source candidates, or deleting candidates on temporary refusals.** Mixes unsigned source builds
  with signed staged updates and wastes rebuilds after a transient live stream or open mock veto.
- **Requesting implicit `keep-awake` during background compilation.** Contradicts PowerTamer's
  core autonomy and power-management contract ([ADR 0004](0004-tier-state-machine.md)).
- **Making `General -> Updates` depend on `#564` notifications.** Prevents users who turn off
  notifications (or builds before `#564` lands) from discovering, managing, or confirming updates.

## Consequences

- **On acceptance (not yet applied):** Add dated `Partially superseded by` / `Amended by` /
  `Extended by` back-notes in
  [ADR 0044](0044-source-install-through-core.md) (§§1–2, 4),
  [ADR 0046](0046-source-install-gates.md) (§1),
  [ADR 0029](0029-pr-mock-preview-launcher.md) (§§2–5),
  [ADR 0034](0034-update-in-installer-folder.md) (§2),
  [ADR 0035](0035-command-line-client.md) (§§5, 11, 14),
  [ADR 0009](0009-releases-channels-updater.md) (§3), and
  [ADR 0038](0038-resident-update-lock-transition.md) (§§1, 3, 5); append to `AGENTS.md` (after "Do
  not work around the host's containment from inside the session."): *"One exception: when the owner
  asks for it, the session may ask the running core to update PowerTamer through `pwrtmr` (ADR 0047
  §5), and reports only the result that the core gives."*; update [docs/adr/README.md](README.md) and
  [docs/adr/DECISIONS.md](DECISIONS.md) to move ADR 0047 into force; and align `docs/spec.md`
  where needed.
- **Trial timing (amends ADR 0046 §1):**
  - **Trial (a)** (Explorer double-click `.cmd` window reaching real `AppData`, locating build
    tools, and letting a child outlive the window) gates **`#300` slices 5 and 6** alone.
  - **Trial (b)** (independent worker survival across PowerTamer quit/relaunch and UI reconnection,
    with a harmless stand-in) gates only **Phase 2's independent build worker** of this ADR.
  - A real-PC check confirming **`pwrtmr` reaches the running core from a packaged host** gates
    agent-initiated updates from packaged harnesses (§5).
  If any check fails, only the slices depending on it wait for another ADR.
- **Phased `#565` delivery:** Phase 1 delivers manual `General -> Updates` UI + `pwrtmr` parity
  (reusing caller-agnostic `#300` slices 3–4, with **Prepare** bound to the running core so it
  stops on quit) before Phase 2 adds opt-in background automation and the independent worker.
  Before `#300` slice 5 raises `source_install` to `1`, the core accepts optional
  `tools\pt-build.exe` in a source package (§1).
- **Smart App Control timing unchanged:** Real-PC Smart App Control ON verification remains gated
  before the first official release under `#57`
  ([ADR 0046 §2](0046-source-install-gates.md#2-smart-app-control-gate-timing)).
- **Tests required when implementing `#565`:**
  - zero background network activity in `manual`;
  - zero candidate code execution in `download_only`;
  - **Prepare** in `manual` mode requiring an approval that names only the build (§2), separate
    **Update and restart** approval for replace, and stopping cleanly on quit in Phase 1;
  - rapid-merge coalescing and single-build exclusion under `build.lock` (no concurrent builds);
  - immediate revocation on returning to `manual` or leaving `developer_mode` (keeping any
    already-ready candidate until **Discard** or install); renewed consent on upstream repository
    or target branch change, and **no** consent lapse when a verified install updates
    `pt-build.exe` or merged commits change tool versions or lock files;
  - stale-candidate / newer-build-arrived rejection proving zero silent substitution and full
    bound identity validation (full `SHA-40`, canonical `SHA-256` `expected_source_digest` and
    `expected_package_digest`, installed version/commit from installed executables, recipe/tool
    provenance) plus full ADR 0038 §3 both-phase revalidation;
  - `Drowsy` coexistence and pause/resume thrashing under PDH `max_core_util` (measuring whether
    two compilers keep one core busy), plus verified Job Object low CPU priority class and CPU cap
    across `cargo`, `rustc`, `node`, `pnpm`, and `link.exe`;
  - battery/DC and UPS pause, sleep/resume, and zero implicit `keep-awake` calls;
  - Phase 2 ordinary quit and relaunch during active compilation (worker survives, UI and `pwrtmr`
    reconnect to real progress or honest indeterminate status);
  - Windows reboot with a ready candidate in `updates\source-candidates\` (durable candidate
    survives and never auto-installs);
  - failed newer build preserving the previous valid candidate, explicit **Discard**, pointer moves
    and candidate cleanup by the core alone (never by the worker, without `staging.lock`, or while
    `update-tx.json` exists), and a candidate added during that cleanup surviving it;
  - strict separation from ADR 0036 `updates\staged\`, plus cancellation and tree-exit before
    signed updates, **Update and restart**, manual installs, uninstalls, and the script's swap
    after a forced stop, with and without a running core (preserving build cache), each `install_stop` value, a refused update that changes
    no file when the tree does not end in time, and no build starting before the end;
  - Windows-safe Git isolation (empty environment, `GIT_CONFIG_NOSYSTEM=1`, disabled user/global
    config blocking `filter.*`, `diff.*.textconv`, `core.fsmonitor`, `core.sshCommand`,
    `include.*`, `includeIf.*`, `alias.*`, `url.*.insteadOf`; `GIT_ALLOW_PROTOCOL=https`;
    `http.followRedirects=false`; `core.symlinks=false`; empty controlled `core.hooksPath`;
    `GIT_NO_REPLACE_OBJECTS=1`; pinned canonical HTTPS URL; fresh remote merged-on-`dev`
    reachability verification; disk/object/timeout bounds);
  - CI artifact-exclusion check proving `stable` and `pr` builds contain zero `pt-build.exe` and
    `stable` builds contain zero `tools\` or source-preparation UI, IPC, or catalog entries;
  - fail-closed `LocalCache` virtualization probe refusal on `install.ps1 -FromSource`, the
    builder, and the core before accepting `updates.install_source` — while `pwrtmr` commands that
    only ask the running core and `quit`, `forget`, and `restore-owned` stay unaffected;
  - real-PC check confirming `pwrtmr` reaches the running core from a packaged host and verifying
    the packaged-host agent reports only core-returned results;
  - `General -> Updates` remaining completely usable when `#564` notifications are absent or off;
  - matched EN/FR Fluent catalog keys, script/direction safety, and accessible progress states.
