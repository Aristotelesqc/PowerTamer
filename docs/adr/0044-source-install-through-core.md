# ADR 0044: A source build is installed by the running core

- Status: accepted
- Date: 2026-12-24
- Accepted: 2026-12-24
- Partially supersedes: [ADR 0009](0009-releases-channels-updater.md#3-signed-native-auto-updater)
  §3, for a source install only: the signature and signed channel manifest checks, the refusal on
  `local` builds, the comparison with the running version, and, only once a clean stop has failed,
  the refusals and safety gates that §4 below lists; and, for that last case only,
  [ADR 0016](0016-persistent-mutations.md#4-ownership-and-lifecycle-recovery) §4 "Update", which
  restates the same two refusals, in its drain and in its deferral
- Amends: [ADR 0025](0025-update-modes-pinning-downgrade.md) §3 (one more waiver for a revert that
  starts from a source build) and §4 (who starts the core again after a forced stop),
  [ADR 0029](0029-pr-mock-preview-launcher.md#5-installation-manager--dual-mode-installps1-and-local---signed-transition-300-57)
  §1 ("core updater gates unchanged") and §5 (how `-FromSource` replaces an installed core, one
  approval, developer mode),
  [ADR 0034](0034-update-in-installer-folder.md) §§1–3 (a source package as a second kind of
  update package), [ADR 0035](0035-command-line-client.md) §3 (one internal request that takes the
  exclusive lock and leads to a core start) and §5 (the ordered stop also serves `install.ps1 -FromSource`),
  [ADR 0036](0036-updater-staged-build-and-capability-names.md) §§1–2 (a source package is never
  the staged build), [ADR 0038](0038-resident-update-lock-transition.md) §§3 and 5 (what both
  phases verify in place of the signature, and a second way into Phase 2)
- Extends: [ADR 0027](0027-developer-mode-gates-channel-switching.md) (`developer_mode` also gates
  a source install over an installed core)
- Builds on: [ADR 0005](0005-mutation-journal.md), [ADR 0006](0006-contracts-protocol-mock.md),
  [ADR 0021](0021-dev-before-first-release.md), [ADR 0032](0032-openrgb-lighting-rules.md)
- Issues: #300, #297, #57, #353, #354, #366, #367, #451

## Context

[ADR 0029
§5](0029-pr-mock-preview-launcher.md#5-installation-manager--dual-mode-installps1-and-local---signed-transition-300-57)
makes `install.ps1 -FromSource` a permanent way to install PowerTamer: a trusted tool builds a
known commit, and the result is installed with `channel = local`, without a signing key. When a
core is already installed, it asks for an explicit confirmation, a safe shutdown with owned
restoration, the exclusive `update.lock`, a check of the data versions, a `.prev` backup and a
startup rollback.

Only one piece of code will do all of that: the updater inside the core, with its known-good
supervisor ([ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater), [ADR
0038](0038-resident-update-lock-transition.md)). The per-user installer has no `.prev`, no
restricted first start and no way back. But ADR 0009 §3 lets that updater install only a signed
build, newer than the running one unless the person confirms a downgrade, and it turns the updater
off on a `local` build. ADR 0029 §5 waives part of this only for the opposite move, from `local` to
a signed channel.

Three more points have no answer in the accepted ADRs, and a fourth is almost complete:

- **When the clean stop fails.** Owner decision 5C ([ADR 0035
  §5](0035-command-line-client.md#5-quit)) gives four ordered steps, ending in termination, to the
  installer hook only. ADR 0029 §5 asks for a safe shutdown with no bypass of `updating_draining`.
  ADR 0009 §3 and ADR 0038 §5 say that the updater never sends `WM_CLOSE` and never terminates the
  core.
- **One approval or two.** ADR 0029 §4 asks for an approval before compiling. §5 "additionally
  requires" an explicit confirmation to replace the core. Neither says whether one message may
  carry both.
- **A live stream or an open mock.** The updater refuses both (ADR 0009 §3, ADR 0038 §3). The
  installer hook checks neither before it stops the core.
- **Going back from a source build to the signed build it replaced.** ADR 0025 §3 already offers
  the revert on any channel, and ADR 0027 §2 already takes the previous build's channel from the
  local install record. Only the `non_release_build` refusal of ADR 0009 §3 stands in the way: ADR
  0029 §5 waives it for the move to a signed channel, and no ADR waives it for a revert.

## Decision

### 1. The core installs a source package, and only that

`install.ps1 -FromSource`, when PowerTamer is already installed, asks the running core to install
the package through the installed `pwrtmr` and a core action (ADR 0035 §14). The core uses the path
it has for updates. For this path only:

- **Not checked:** the Minisign signature, the signed channel manifest and what only it carries
  (channel, address, publication date, high-water marks, `min_supported_upgrade_from`,
  `stable_base_floor`), the refusal on a `local` build (`non_release_build`), and "newer than the
  running build", because every local build of a version has the same number ([ADR 0021
  §2](0021-dev-before-first-release.md#2-versions-and-build-identity-before-publication)).
- **Checked instead, by the core, in both phases of ADR 0038 §3:** a package manifest written by
  `pt-build` with channel `local`, architecture `x64`, a full commit SHA and a digest of the sealed
  source, both equal to those in the request, and the size and SHA-256 of every file, with no file
  missing or added and the path rules of ADR 0034 §2.
- **Every other rule holds:** the installed build check and `install_location_unsupported` (ADR
  0034 §1), the hard safety gates and refusals of a user-confirmed install, the other-session
  check, the data versions on disk against what the package can read, `staging.lock` and
  `update.lock`, the drain, the clean stop with restoration, `update-tx.json`, `.prev`, the
  known-good supervisor, the restricted first start, the automatic return to the previous build,
  the restart of the core after any result, and `DisplayVersion`. Sections 3 and 4 give the only
  exceptions.

Limits:

- The commit is already merged into `dev` or `main` of `Aristotelesqc/PowerTamer`. ADR 0029 §5 bars
  an arbitrary pull request from the real core. This ADR also bars an edited tree and a
  composition. The script and `pt-build` check this, because the core has no Git.
- The trusted script and `pt-build` run from a checkout verified as such a merged commit, separate
  from the sealed source, never from the sealed source or its `PATH` (ADR 0029 §2).
- It is always asked for by a person. No update mode, check, schedule or network answer starts it,
  and it never goes through or replaces the elevated helper (ADR 0007).
- The installed build reports `local`. Automatic checks and installs stay off, and it never passes
  for a signed build. It moves no high-water mark.

**A package of its own.** The core copies the package into its own folder under `updates\`, named
by the package digest, and verifies the copy. It is a folder of files, not the ZIP of ADR 0034 §3.
It never becomes, replaces, hides or discards the staged signed build of ADR 0036 §1, and it is
deleted after success, refusal or failure. So the rule of ADR 0036 §2, a refused install stays
staged, does not apply to it: asking again costs a copy, not a download. A package that failed its
first start is recorded by digest, not by version, so it does not block another build that has the
same version number.

A first `-FromSource` install, with nothing installed, stays as ADR 0029 §5 and ADR 0034 §1 set it.

**Honest limit.** A local digest proves that the files are intact, not who made them. A program
that runs as the same user can already replace files in the install folder, which that user owns,
so this path gives it no new right (ADR 0006 §2 makes the same statement about the pipe).

*Amended by [ADR 0047](0047-background-source-preparation.md#1-bundled-pt-buildexe-and-windows-safe-managed-internal-git-mirror) §1
(2026-12-27): in §1, Limits, a build prepared through the core runs the `tools\pt-build.exe` bundled
in the install folder, not one from a verified checkout. The other limits stand: the commit is
already merged, no update mode or schedule ever installs, and the build reports `local`.*

*Partially superseded by [ADR 0047](0047-background-source-preparation.md#3-durable-prepared-candidate-slot-and-independent-worker-lifecycle) §3
(2026-12-27): a prepared candidate is kept after a refusal or a failure; see the note at the end of
§2.*

### 2. One approval, bound to what it names

One message, shown after the source is sealed and before any of its code runs, covers both the
build and the replacement. It says in plain words that the installed PowerTamer will be replaced,
and it shows the full commit SHA, the digest of the sealed source, the build recipe with its tool
versions, and the version and commit of the installed build.

- The yes is bound to those values. If any of them changes before the core stops, the script asks
  again, and the core refuses a package whose commit or source digest is not the approved one. This
  satisfies Gate 1 of ADR 0029 §4 and the "explicit user confirmation" of §5.
- An agent may show the message and pass on the person's answer to that message. Its own judgment,
  an earlier yes, or a standing instruction is not an answer.
- The two approvals of a preview (build, then launch) do not change.

*Extended by [ADR 0046](0046-source-install-gates.md#1-packaged-host-refusal-entry-point-and-trial-timing)
§1 (2026-12-26): the installed build's version and commit are read from the installed executables,
never from the Windows uninstall registry. In caller-agnostic `#300` slice 4, `updates.install_source`
accepts an explicit package path, full `SHA-40` `expected_commit`, full canonical `SHA-256`
`expected_source_digest`, `expected_installed_version`, and `expected_installed_commit`; the caller
verifies recipe and tool versions before calling `updates.install_source`, and the core never
deletes the caller's external package folder (on success, temporary refusal, or permanent refusal;
only the core's internal copy under `updates\` follows §1 until a separate follow-up ADR amends it
for a durable candidate slot). Honest limit (mirroring §1): "never autonomous approval" is an agent
and policy boundary, because the same-user pipe cannot cryptographically distinguish a human's
relayed yes from another same-user caller. Surviving rules: §2's single pre-build approval bound to
those exact identity values, re-approval if any bound value changes before the core stops, the core
refusing a package whose commit or source digest is not the approved one, the human-only agent
boundary (never autonomous approval, never from a packaged MSIX host), and the two approvals of a
preview stay in force until a separate follow-up ADR amends §§1–2.*

*Partially superseded by [ADR 0047](0047-background-source-preparation.md#2-revocable-preparation-consent-vs-explicit-installation-confirmation) §§2,
3 and 5 (2026-12-27), for builds of merged `dev` commits prepared through the core, in the
background or by hand, only. In §1, a prepared candidate is kept in its own slot,
`updates\source-candidates\`, after a refusal or a failure; the core's internal copy under
`updates\source\` is still deleted after every result. In §2, one approval no longer covers both the
build and the replacement: preparing has its own approval, or the revocable background consent, and
**Update and restart** is the explicit approval to replace, bound to the commit, the source digest,
the package digest, the installed build and the recipe. An agent passes on the person's answer to
each step. `install.ps1 -FromSource` keeps the single approval above.*

### 3. Developer mode, a live stream and an open mock

- **Developer mode.** Over an installed core, the core accepts a source install only while
  `developer_mode` is on, and otherwise refuses with `developer_mode_off`. The mode is always on in
  `dev` and off by default in `stable` (ADR 0027 §1). In `local` and `pr` the code already has it
  on by default, and this ADR keeps that. This narrows "permanently supported" in ADR 0029 §5: the
  mode has to be turned on once. A first install has no such condition.
- **A live `Remote-stream lease`, or an installed mock that is open.** When the core answers that
  one of them holds, the script says which one and stops there. It does not go on to the steps of
  §4, although the installer would. The way out is part of the message: end the stream or close the
  mock, then run the script again. A lease left behind by mistake ends with the program that holds
  it, after at most 4 h when no program is bound to it, or when PowerTamer quits (ADR 0004 §2).
- **Another Windows session** that uses the install folder stops the script, as ADR 0035 §5 sets
  for the installer.

These three are safety limits, so they are not settings, unlike the behaviors of ADR 0035 §13. A
mock is protected only as long as the core answers: after a forced stop, step 4 of §4 may close one
that still holds the install folder.

### 4. When the clean stop fails: the steps of decision 5C

A source install is a manual install for ADR 0035 §5. A clean stop that is itself broken must not
block the build that repairs it. The steps and their limits are the installer's, in the same order.

**First, a check that stops nothing.** The script runs the installed `powertamer.exe` once through
the internal channel of ADR 0035 §3, with a read-only request that works even while a core hangs.
It answers whether this build knows the source install, whether developer mode is on (the saved
value, or the default of its channel), whether the package is valid, and whether it can read the
data on disk. The script itself checks the rest: another session that uses the folder, whether it
reads and writes the real `AppData` (AGENTS.md, packaged hosts), and whether a program it starts
can outlive the caller's job (`job_no_breakaway`, ADR 0035 §4). If one check fails, the script says
so and nothing was touched. If the installed build is too old to know the request, the script says
to install an ordinary build first.

**PowerTamer is installed but not running.** The script starts it and waits for its answer. If it
cannot start or never answers, the script goes on from step 3 when a process is there, and
otherwise directly to the swap described below.

1. **Clean stop.** The core runs Phase 1 and Phase 2 of ADR 0038 §3 itself and hands over to the
   supervisor. Nothing below happens when this works. A monitor command still running when the core
   is asked is waited for first, 30 s at most.
2. **Plain quit,** as an installer stop, only when the core has answered that its stop was not
   clean (`restoration_not_clean`: monitors not restored, a monitor command still running, or the
   window not closed), or has refused only because a monitor command was still running after the
   wait of step 1. Any other refusal ends the script, which reports it and forces nothing: another
   update, a quit in progress, a live stream, an open mock, developer mode off, another session,
   data that the package cannot read, or a bad package.
3. **`WM_CLOSE`,** then 30 s, when the core never answers a connection.
4. **Termination,** when the core has started to stop (`updating_draining`) and is still there 30 s
   later, or when it outlives step 2 or 3. If the core has ended and a program of the install
   folder still holds `update.lock` 5 s later, this step applies to that program. Only programs
   whose image is directly in the install folder, never in a subfolder such as `updates\`, and that
   run in this Windows session are ended.

- **Never during a swap.** Before each of steps 2 to 4, and again before the swap below, the script
  checks whether a supervisor runs, and waits for it for a bounded time instead of acting. If the
  supervisor gives up and the old core is still there, the steps go on. If a supervisor still runs
  when the wait ends, the script stops and reports it. The exclusive lock alone does not prove a
  supervisor, because the core itself holds it just before the hand-over (ADR 0038 §3).
- **`install_stop`** (ADR 0035 §13, #367) applies to a source install as to the installer:
  `no_terminate` ends after step 3 and `clean_only` after step 1. The default is all four steps.
- **What a forced stop gives up.** The refusals of ADR 0009 §3 for a failed restoration or a
  monitor command in flight do not apply after steps 2 to 4, and the stream, monitor command and
  yielded-session gates can no longer be read. When the core never answered, the script cannot know
  whether a stream was live, and its result says so. The recovery records are kept, never discarded
  (ADR 0005), and the core that starts next, new or previous, restores what is owed. Lighting
  follows the maintenance rule of ADR 0032 §6.
- **The updater itself does not change.** A signed update, automatic or confirmed, never uses steps
  2 to 4 (ADR 0009 §3, ADR 0038 §5).

**The swap after a forced stop.** The core that would have done the swap is gone. The script runs
the **installed** `powertamer.exe` once, through the internal channel of ADR 0035 §3, with a
request that only this path uses. That process:

1. takes `staging.lock`, then `update.lock` exclusively, both without waiting, where other requests
   take `update.lock` shared;
2. looks at the transaction record: with none, or one that is `staging` or `committed`, it cleans
   up and goes on. Any other phase means a swap was interrupted: recovery runs as at an ordinary
   start (ADR 0009 §3 step 6), and the script reports that instead of installing;
3. repeats the first check and the other-session check, now under the exclusive lock;
4. writes the transaction record, starts a copy of itself as the supervisor with the inherited
   lock, and exits once that supervisor has confirmed.

The rest is Phase 2 of ADR 0038 §3, with this process in the place of the core, including what that
section does when the supervisor does not confirm. The new build never supervises its own install.
If the swap cannot begin, the script starts the installed core again (ADR 0025 §4). The two
exceptions of ADR 0038 §3 remain: a person who quits PowerTamer during the clean stop, and a lock
that cannot be taken back.

If the installed program cannot do even this, the way out is the ordinary installer, which has the
same steps but no `.prev`.

*Extended by [ADR 0046](0046-source-install-gates.md#1-packaged-host-refusal-entry-point-and-trial-timing)
§1 (2026-12-26): `General -> Updates` (`#565`, invoking a trusted core operation) is the target
primary daily path for an existing installed developer build, while `install-from-source.cmd`
(Explorer double-click) and unpackaged terminal / `pwrtmr` stay permanently for bootstrap, repair,
on-demand script installs, and human-requested agent runs; clean installs default to `manual`, and
background preparation (`#565`) is strictly opt-in under a separate ADR amending §§1–2 and ADR 0029
§§2–5. Every source-update option, preparation trigger, status/cancellation control, and explicit
installation confirmation exposed in the UI carries day-one `pwrtmr` CLI parity via the shared core
contract ([ADR 0035 §14](0035-command-line-client.md#14-parity-with-the-interface-the-command-line-grows-with-every-feature)),
preserving §2's human-only bound approval and the honest same-user-pipe limit. At startup, before
building or modifying anything, `install.ps1 -FromSource` and any standalone or source-update
`pwrtmr` path probe both `%APPDATA%` and `%LOCALAPPDATA%` for MSIX `LocalCache` redirection and
stop immediately if either root is virtualized or if the probe cannot tell, with no option or flag
to skip or bypass it; `install.ps1 -FromSource` also refuses administrator rights (preserving ADR
0029 §5). `install-from-source.cmd` invokes Windows PowerShell 5.1 by its full `System32` path with
`-ExecutionPolicy RemoteSigned` for that run only (never `Bypass`; organization policy still wins),
never resolves `powershell.exe` from the checkout, writes its outcome to a gitignored log file
outside `AppData`, and stays open; a person opens it (packaged-host agents never do;
unpackaged-terminal agents may run `install.ps1 -FromSource` or `pwrtmr` after the same checks).
When the running core does not run from the install folder, the script names that folder, asks the
person to quit it, and stops without ever closing or ending it, re-checked before the swap after a
forced stop and before any forced step (differing deliberately from ordinary NSIS maintenance under
[ADR 0035 §5](0035-command-line-client.md#5-quit)). Surviving rules: §4's read-only pre-check, the
ordered four-step stop and `install_stop` levels, never acting during a swap or ending a
supervisor, forced-stop disclosures and kept recovery records, installed-core supervision of the
swap (never the new build), and the rule that a signed update never uses steps 2 to 4 all stand.*

*Amended by [ADR 0047](0047-background-source-preparation.md#1-bundled-pt-buildexe-and-windows-safe-managed-internal-git-mirror) §1
(2026-12-27): when the script goes past the clean stop, it also ends an active source build before
its swap, although `tools\pt-build.exe` is in a subfolder. It asks the build to stop and waits up to
5 s, then follows `install_stop`: under `escalate` it terminates what remains; otherwise it stops
there, changes no file and starts the installed core again. The limit of step 4 stands for every
other program.*

### 5. Going back from a source build

"Revert to previous version" stays offered on a source build when the build it replaced was signed
and its `.prev` set is intact, or its signed archive is still retained.

- **Already accepted:** the revert itself, on any channel; the previous build's own channel, read
  from the local install record; the waiver of the version comparison and of the high-water marks;
  and Manual mode afterwards (ADR 0025 §3). Developer mode does not matter (ADR 0027 §2).
- **New:** the `non_release_build` refusal of ADR 0009 §3 is also waived for that one confirmed
  target, as ADR 0029 §5 already does for the move to a signed channel. Without this, the button
  that ADR 0025 §3 promises "on any channel" would never work on a source build.
- **Never waived:** the target's signature, its recorded channel, architecture and `files[]`,
  `stable_base_floor`, the data versions on disk, the hard safety gates, the drain, the locks and
  `.prev`.

When the previous build was unsigned, the revert is not offered, because ADR 0025 §3 needs a target
that verifies against the signing keys. The way back is a source install of an older merged commit
that knows this path, or the ordinary installer. The automatic return after a failed first start
does not depend on this: it always applies.

## Owner decisions

The owner accepted this ADR as written on 2026-12-24, which accepts the "Decision" column. Section 5
is not in this list: it completes an accepted decision.

| # | Question | Decision (written above) | Other choice, not taken |
|---|---|---|---|
| 1 | The clean stop fails: may the script force the app to close? (§4) | Yes, with the installer's four steps | Stop there: a build with a broken stop can then be repaired only by the ordinary installer, without the automatic return |
| 2 | One yes for building and replacing, or two? (§2) | One, which says that the app will be replaced | Two: the install waits for a second answer after the build |
| 3 | Require developer mode over an installed app? (§3) | Yes, as a fixed limit | No: any `stable` install can be replaced by an unsigned build in one approval |
| 4 | A stream or a mock is open (§3) | Stop and say so, as a fixed limit | Go on like the installer: the stream loses its hold on the monitors, and the mock is closed |

## Rejected alternatives

- **The script runs the installer and keeps its own backup.** Less code in the core, but the new
  build starts with full rights over the monitors before it has proven that it starts, and nothing
  recovers if the PC stops midway. ADR 0029 §5 already requires `.prev` and startup rollback.
- **A local signing key.** It would keep the signature check, but a key on the same account proves
  nothing more than the digest does, and it is one more secret to protect.
- **The new build supervises its own install after a forced stop.** ADR 0009 §3 forbids it: an
  untested program must not be the one that brings the old one back.
- **Making a source package the staged build.** A person could then lose a verified signed update,
  or install an unsigned one from the ordinary "Install and restart" button.
- **Reverting to an unsigned previous build.** Possible later, with file hashes recorded at install
  time. It is left out until a need is shown, because the automatic return already covers a build
  that does not start.

## Consequences

- #300 implements the script and this path, after #449, #353 and #354, the first slice of #297 and
  the installer stop of #342. The `install_stop` setting itself (#367) may come later. #451
  implements §5.
- The core contract gains one action, two internal requests (the check and the swap), the refusal
  `developer_mode_off` on it, and a readable result of the last source install. `pwrtmr` reaches
  them without new code (ADR 0035 §14).
- Tests: first install, replacement, a core that is installed but not running, a build that
  crashes, hangs or never becomes ready, an interruption at each step, each step of §4, a hang just
  before the hand-over, a live stream, an open mock, another session, developer mode off, a wrong
  digest or commit, newer data on disk, two builds with the same version number, a waiting signed
  update left untouched, a supervisor never ended by step 4, and the revert of §5.
- To check on a real PC before #300 is written: whether an agent's terminal reads and writes the
  real `AppData`, and how Smart App Control treats an unsigned local build.

*Partially superseded by [ADR 0046](0046-source-install-gates.md) (2026-12-26), last bullet only
(the two real-PC checks before `#300` is written): caller-agnostic `#300` slices 3 and 4 may be
written immediately upon acceptance. The harmless real-PC trial moves to before slices 5 and 6 (and
before `#565`'s independent build worker) and covers both (a) the Explorer double-click `.cmd`
window (real `AppData`, build tools, child outliving the window) and (b) independent worker survival
across PowerTamer quit/relaunch and UI reconnection; if either fails, another ADR decides the
start/worker mechanism and dependent slices wait, and the integrated `install-from-source.cmd` with
`pwrtmr start` is tried again at slice 6 acceptance. Smart App Control ON verification (not
evaluation mode alone, never toggling the owner's setting) moves to before the first official
release, tracked under `#57`, with distinct blocked-program errors owned by `install.ps1` (when
`pt-build` cannot start) and `pt-build` (propagated by `install.ps1` for Cargo build
scripts/proc-macros or built executables), never suggesting disabling or weakening Smart App Control.
Replacement over an existing install (slices 3–6) may land and be dogfooded independently of
first-install packaging (slice 7); the first-install rules of ADR 0029 §5 and ADR 0034 §1 stay
unchanged for slice 7. All other Consequences items, §§1, 3, and 5, and the unamended rules of §§2
and 4 stand.*
