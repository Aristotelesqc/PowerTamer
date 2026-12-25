# ADR 0025: Update modes, pinning and explicit downgrade

- Status: accepted
- Date: 2026-12-12
- Accepted: 2026-12-12
- Amends: [ADR 0009](0009-releases-channels-updater.md) §3 (update policy, rollback and replay
  protection) and §2 (the rolling `dev-channel` keeps only the latest build)
- Builds on: [ADR 0009](0009-releases-channels-updater.md), [ADR 0021](0021-dev-before-first-release.md),
  [ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md)
- Issues: #57

*Amended by [ADR 0038](0038-resident-update-lock-transition.md#3-two-phase-resident-install-transition)
(2026-12-22) for §4 only: the updater does not start the core again after an explicit user quit
that abandoned the install, and the core can stay stopped in one residual case, when it cannot take
`update.lock` back within 5 s (or the session ends, or a supervisor that did not ACK may still own
the transaction): it logs `update_lock_lost` with the cause and the holder, keeps the staged build,
and the next sign-in starts it again.*

*Amended by [ADR 0044](0044-source-install-through-core.md#5-going-back-from-a-source-build)
(2026-12-24): in §3, a revert confirmed on a source build, to the signed build it replaced, also
waives the `non_release_build` refusal of ADR 0009 §3 for that one target; every check §3 never
waives still holds, and an unsigned previous build is not offered. In §4, when a source install had
to force the core to stop, `install.ps1` starts the installed core again if the swap cannot begin,
and the supervisor does it otherwise.*

## Context

ADR 0009 gives the user an update policy (`disabled`, `notify_only`, `download_and_prompt`,
`auto_stage_and_apply`) but treats every move to an older build as an attack: the updater rejects
any manifest older than the running build or the persisted high-water mark, and the only
exception is a confirmed `Dev -> Stable` switch. The rolling `dev-channel` also deletes every
superseded archive once a new build is promoted.

The owner will run `dev` builds as the installed application. They want to stay synchronized with
`dev` only when they choose to, to stay on a given build, and to go back to an earlier build when
`dev` becomes broken. With one build on the channel and a strict no-rollback rule, a broken `dev`
build leaves no safe, supported way back except a manual reinstall.


*Amended by [ADR 0035](0035-command-line-client.md) (2026-12-19), decision 5C: §4's installer exit code 2 now means that the manual
installer hook aborted for one of the reasons ADR 0035 §§5 and 11 list: failed pre-checks (an
automatic update holds `update.lock`, or a `powertamer.exe` or `powertamer-ui.exe` of the install
folder runs in another Windows session), a refusal other than `restoration_not_clean`, an
`install_stop` value that stops before the core has ended, an exclusive lock still refused, or a
core that survives termination; and a manual install's hook,
not the updater, starts again a core it ended, except when an automatic update took the lock, which
restarts it itself. The rule that a core asked to close is never left stopped stands.*

## Decision

### 1. Three user-facing update modes

The settings show one mode per installation, which maps onto the existing ADR 0009 policies:

| Mode | ADR 0009 policy | Behavior |
|---|---|---|
| Automatic | `auto_stage_and_apply` | Applies a newer build only when every ADR 0009 §3 hard safety gate passes. Opt-in. |
| Ask me | `download_and_prompt` | Downloads, verifies and stages a newer build, then waits for confirmation. Default, as in ADR 0009. |
| Manual | `disabled` | No background check and no timer. The installed build stays as it is until the user checks or installs one by hand. |

`notify_only` stays available to the core contract but needs no separate row in the settings.
**Manual is how a user stays on a given build:** nothing replaces the installed binaries until
the user acts. No separate pin state exists. Changing the mode never touches the installed build.

### 2. Retained history of dev builds

The `dev-channel` release keeps the most recent `N` dev builds, `N = 10`, instead of only the
latest. Each retained build keeps its immutable archive, its checksum entry and its own signed
manifest `dev-<semver-with-plus-as-dot>.json` with `.minisig`. `dev.json` and `dev.json.minisig`
stay the pointer to the latest build and keep their ADR 0009 meaning. Retention deletes builds
older than the newest `N` only after the new promotion succeeds. `stable` publishes every
official release and never drops one.

### 3. Explicit downgrade

The user may go back to an older build in two ways: one gesture to the previous build, or a pick
from the list of retained builds. Both are the only way to install a build older than the running one on the same
channel, and it is always a deliberate user action, never a background decision:

- **Revert to the previous build** is a single action, not a list: a "Revert to previous version"
  button, available on any channel while the previously installed build is known. The target is
  the build that ran before the current one, taken from the local install record. It is installed
  from the retained signed archive of that build, or from the intact `.prev` set when its files
  match the recorded `files[]` hashes, which needs no download. One confirmation names the target
  version and the running one. If the previous build is no longer retained and `.prev` is not
  intact, the action says so and the list remains available.
- **Pick from the list:** the app lists the retained builds from their signed manifests and
  installs the one the user chooses, with the same confirmation.
- The target must verify against the compiled-in key list and match the channel and `x64`.
- The user confirms the exact target version, label and publication time.
- The check "not older than the running build" and the per-channel high-water marks are waived
  for that single confirmed target, in the same way ADR 0009 waives the first check for a
  confirmed `Dev -> Stable` switch. Signature, channel, architecture, `files[]` and
  `stable_base_floor` checks are never waived.
- The target's `schema_ceilings` must be at least the config and journal schema versions already
  on disk. If an older build cannot read the data, the downgrade is refused and the error says
  so; nothing is converted or deleted.
- All ADR 0009 §3 hard safety gates, the drain and the `.prev` swap apply unchanged.
- After a downgrade the mode becomes Manual, so the updater does not immediately move forward
  again. The high-water mark does not move backward; the next accepted manifest is compared with
  the mark as before.

The list of builds comes from signed manifests only. A compromised mirror can still withhold
newer builds (the freeze boundary of ADR 0009 stands), and it cannot make the app install an
older build without the user's confirmation.

*Amended by [ADR 0027](0027-developer-mode-gates-channel-switching.md#2-what-it-controls)
(2026-12-13): "Pick from the list" is shown only while developer mode is on, for the selected
channel. "Revert to the previous build" stays available regardless of developer mode, subject to
the eligibility checks above. Its confirmation discloses when the target is a `Stable` build
without the developer-mode interface. The capability required to turn off developer mode on
`Dev` does not gate reversion.*

### 4. Restart of the core after any install result

After every install attempt the updater starts the core again, whatever the result, including a
failed or aborted install (installer exit code 2, when the core did not quit in time). A core
that was asked to close can quit later; leaving it stopped must not be a possible outcome.

### 5. Contract

Exact `general` fields and `section.action` identifiers (`updates.set_mode`,
`updates.revert_previous`, `updates.list_builds`, `updates.install_build`) are defined with the contract extension of #57,
following ADR 0006: the core computes `allowed` and `unavailable_reason`, and the window never
decides eligibility.

## Rejected

- **A separate "pin" setting.** Manual mode already guarantees that nothing changes without the
  user, and a second state adds a rule to explain.
- **Automatic rollback on a broken build.** The updater cannot know that `dev` is broken for the
  owner's use. The existing startup `.prev` rollback covers a build that crashes before readiness.
- **Waiving the high-water mark for every build.** It would reopen the replay attack ADR 0009
  closes. Only the single target confirmed by the user is exempt.
- **A branch or commit picker beyond the retained builds.** The owner chose Stable and Dev only
  (2026-12-11); arbitrary branches would need their own decision.

## Consequences & Claims to verify

- Accepting this ADR adds a dated note to ADR 0009 §§2–3, and updates the index and the
  decisions digest in the same pull request.
- The release workflow keeps the last `N` dev builds and signs a per-build manifest. Verify that
  retention never leaves `dev.json` pointing at a deleted archive.
- Verify on Windows that the revert button works with no network and no list when `.prev` is
  intact, and that a confirmed downgrade passes every safety gate, refuses an older build
  that cannot read the on-disk schema, and restarts the core after a failed install.
