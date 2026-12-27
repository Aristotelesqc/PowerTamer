# ADR 0009: Versions, branches, release channels and signed auto-updates

- Status: accepted
- Date: 2026-12-02
- Builds on: [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md), [ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md), [ADR 0006](0006-contracts-protocol-mock.md)
- Issues: #90 (this ADR), #57 (packaging/signing/updates), #39 (parent), #14 (tray controls); coordinates with #12, #47, #49, #56

## Context

PowerTamer ships as a native Windows 11 desktop application composed of `powertamer` (always-on
user-session core), `powertamer-ui` (on-demand Tauri 2 + WebView2 settings window,
[ADR 0001](0001-ui-stack.md)), and the optional `powertamer-elevated` helper
([docs/spec.md](../spec.md), `#47`). Before the first public baseline (`v0.1.0`) is tagged and
distributed, the repository needs one unambiguous contract for:

1. **Versioning and deterministic build identity** across `main` releases, `dev` rolling builds,
   pull-request CI artifacts, and local developer builds (adapted from the owner's Flourprint ADR
   0016);
2. **Branching and release publishing** so `main` stays a clean, verifiable release line while
   day-to-day integration moves to `dev` once `v0.1.0` lands;
3. **Signed native auto-updates** owned solely by the Rust core (`powertamer`) while keeping
   `powertamer-ui` strictly offline ([ADR 0001](0001-ui-stack.md)), respecting user autonomy
   (Principle 9), never breaking active tier/stream/journal safety invariants
   ([ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md)), and preserving
   the privilege boundary around `powertamer-elevated` (`#47`).

**Numbering note:** This ADR is numbered `0009` because `0007` is reserved for `#47` (elevated
helper security model) and `0008` is reserved for `#48` (Process Lasso migration / coexistence
architecture).

*Partially superseded by [ADR 0007](0007-elevated-helper.md) (2026-12-05): Context, the
section 3 packaging bullet and section 3's "Elevated helper trust boundary" describe a separate
`powertamer-elevated.exe`. The elevated roles are instead a protected Program Files copy of the
same `powertamer.exe`, updated only by an elevated maintenance step that verifies the pinned
Minisign signature inside protected staging. The per-user layout, safe swap, `.prev`, the rule
never to cross the privilege boundary silently and the fail-closed version and
`elevated_helper_protocol_version` checks stand; ADR 0007's Alignment section adds the drain
and fan-handback conditions before either swap.*

*Partially superseded by [ADR 0021](0021-dev-before-first-release.md) (2026-12-09): `dev` is
created before the first official release. Section 2 "Activation staging around `v0.1.0`" and
the section 1 bump-sequence rules that tie creating `dev` and its first `MINOR` bump to `v0.1.0`
no longer apply before that release: no version bump, tag or publication accompanies a promotion
until the owner prepares the first official release and chooses its number. From that release on,
sections 1–2 apply in full. Sections 1 build identity (with ADR 0021's pre-publication table) and
3 stand.*

*Amended by [ADR 0025](0025-update-modes-pinning-downgrade.md) (2026-12-12): §2's rolling
`dev-channel` keeps the latest 10 dev builds with per-build signed manifests instead of only the
latest, and §3's update policies are presented as three user modes (Automatic, Ask me, Manual).
§3's rollback and replay protection stands, with one exception: a build older than the running
one, or older than the high-water mark, is installed only when the user confirms that exact target
through a "revert to previous version" action or a pick from the retained builds, and never
because a manifest is replayed. Signature, channel, architecture, `files[]`, `stable_base_floor`,
`schema_ceilings` against the data on disk, the hard safety gates and the `.prev` swap are never
waived. The core restarts after any install result.*

*Partially superseded by [ADR 0016](0016-persistent-mutations.md) (2026-12-05), §§2, 4:
section 3's drain before a swap and `schema_ceilings.journal` cover every journal store
PowerTamer keeps, not only the v0.1 monitor journal. The swap, `.prev` and fail-closed
readiness rules stand.*

*Amended by [ADR 0029](0029-pr-mock-preview-launcher.md#5-installation-manager--dual-mode-installps1-and-local---signed-transition-300-57)
(2026-12-16, narrow): §3's `non_release_build` / running-version comparison may be waived solely
for a single, explicit, user-confirmed transition of an installed `local` build onto an official
signed `Stable` or `Dev` channel (with `Dev` gated on `developer_mode == true`). Automatic updates
remain off on `local` and `pr`, there is no blanket migration authorization, and Minisign signature
verification (`[active_key, next_key]`), channel/`arch`, `size_bytes` + `SHA-256` + `files[]`,
`schema_ceilings`, exclusive `update.lock`, `updating_draining`, peer-session checks, hard safety
gates, and `.prev` backup and rollback are never waived.*

*Amended by [ADR 0034](0034-update-in-installer-folder.md) (2026-12-18): §3's per-user install
directory is the folder the per-user installer records as `InstallLocation`
(`%LOCALAPPDATA%\PowerTamer\` by default) instead of `%LOCALAPPDATA%\PowerTamer\bin\`, and a
build outside it reports `not_installed`. The swap, `.prev` backup and rollback cover only the
signed `files[]` set, which names only files the installer installs, and never touch the
uninstaller or the data folders. What §3 keeps outside `bin\` (configuration, journals, `updates\`
and the supervisor copy) now stays outside those program files and may sit in subfolders of the
install folder. `update.lock`, `update-tx.json`, staging, the supervisor copy and (new) the
`.prev` backups are in `%LOCALAPPDATA%\PowerTamer\updates\`, on the install folder's volume
(otherwise `install_location_unsupported`). The update package stays the ZIP; every other §3 rule
stands.*


*Amended by [ADR 0035](0035-command-line-client.md) (2026-12-19): §1's build-identity surfaces include `pwrtmr --version`. In §3,
`pwrtmr.exe` takes no `update.lock` (the `powertamer.exe` it launches does), install step 3 runs
the shared quit routine in process instead of signalling `WM_CLOSE` and keeps its keep-awake
hand-off, and, for an automatic update under the user setting `update_stop=quit_anyway`, step 3
runs the routine at the in-process `require_swap_safe` level (not a pipe parameter), which accepts
a restoration that is not clean but still aborts on a DDC worker in flight or a settings window
that did not exit; the updater never uses `WM_CLOSE` or termination. `pwrtmr.exe` is one more file the swap replaces. Every other §3
rule, including the exclusive lock and the hard safety gates, stands.*
*Amended by [ADR 0036](0036-updater-staged-build-and-capability-names.md) (2026-12-18): in §3, a
check may run while a build is `available` or `staged` (never during an install); a newer build
replaces the staged one only once it is verified and staged, the per-channel high-water marks
rise only then, and a failed download or verification leaves the staged build installable. A
build staged from another channel is discarded when the channel changes. An install of a staged
build refused by a hard safety gate, or stopped before the swap with the running build intact,
keeps it `staged`, with the holding gates reported, instead of discarding it. Signed manifest `capabilities` identifiers
are lowercase ASCII words joined by single hyphens, each listed once; any other name makes the
manifest `update_archive_invalid`, and the publication workflow refuses to sign it. A local file
failure while downloading or staging is `update_disk_full` or `update_file_error`, and the
updater does not read `SHA256SUMS.txt`, which is published for manual downloads (ADR 0036 §4). Every other
§3 rule stands.*
*Amended by [ADR 0038](0038-resident-update-lock-transition.md#3-two-phase-resident-install-transition)
(2026-12-22): in §3, a resident-initiated install no longer takes the exclusive `update.lock` at
step 1. Under `updates\staging.lock` and its shared lease, the core drains, re-checks admission
and runs the step 3 quit routine first; only then does it drop its shared lease and take the
exclusive one without blocking (100 ms for the UI's handle to close), and on any refusal it takes
the shared lease back within 5 s or logs `update_lock_lost` and exits. `powertamer-ui.exe` and
installed mocks hold a shared `update.lock`. A supervisor that does not ACK is ended through its
own process handle, and `update-tx.json` is removed only once its exit or the release of the lock
is proven. The strict lock order has one non-blocking exception (ADR 0038 §4). Every other §3 rule
stands.*

*Partially superseded by [ADR 0044](0044-source-install-through-core.md#decision) (2026-12-24), for
a source install only: a merged commit built by `pt-build`, asked for by a person through
`install.ps1 -FromSource`. In §3, over an installed core with `developer_mode` on, the core may
install such a package without the Minisign signature and the signed channel manifest checks, on a
`local` build too, and without the comparison with the running version; it checks the package's own
manifest, digests and commit instead. Every other §3 rule holds for it too: the hard safety gates
and refusals of a user-confirmed install, the locks, the drain and the clean stop with restoration,
the data version checks, `update-tx.json`, `.prev`, the known-good supervisor, the restricted first
start and the rollback. Only once the clean stop has failed do the ordered steps of ADR 0044 §4
apply. After them, the refusals for a failed restoration or a monitor command in flight no longer
hold, and the live stream, monitor command and yielded-session gates can no longer be read; the
other-session check is repeated under the exclusive lock. The `non_release_build` refusal is also
waived for one confirmed revert from a source build to the signed build it replaced (ADR 0044 §5). A
signed update, automatic or confirmed, keeps every §3 rule: it never accepts an unsigned package,
never sends `WM_CLOSE` and never terminates the core. Automatic checks and installs stay off on
`local`.*

*Amended by [ADR 0047](0047-background-source-preparation.md#1-bundled-pt-buildexe-and-windows-safe-managed-internal-git-mirror) §1
(2026-12-27): in §3, `tools\pt-build.exe`, present in `local` and `dev` builds only, runs from the
install folder without taking `update.lock`. Instead, an active build is cancelled and its process
tree has ended before a signed update, a source update, a manual install or an uninstall replaces or
removes any file, and no build starts again before the end. If the tree has not ended after 5 s, the
core refuses the update and changes no file. Every other §3 rule, including the exclusive lock and
the hard safety gates, stands.*

## Decision

### 1. Versioning and build identity

#### Single source of truth

- Root [Cargo.toml](../../Cargo.toml) (`[workspace.package].version`) holds one canonical SemVer
  `MAJOR.MINOR.PATCH` string shared across all workspace crates (`version.workspace = true`). Once
  `powertamer-ui` lands, `tauri.conf.json` and `package.json` versions stay synchronized with
  `[workspace.package].version` (checked in CI).
- PowerTamer remains in `0.x` (`0.1.0`, `0.2.0`, …) until the owner explicitly approves `1.0.0`.
- **Bump sequence (matching Flourprint ADR 0016):**
  - `v0.1.0` ships first from `main` with `0.1.0` in `Cargo.toml`.
  - Immediately upon creating `dev` from `main` — and right after each `dev -> main` release
    promotion — `dev`'s root `Cargo.toml` is bumped to the **next** `MINOR` version
    (`MAJOR.(MINOR+1).0`, resetting `PATCH` to `0`, e.g. `0.2.0` after `0.1.0` ships on `main`).
  - When `dev` is promoted to `main` via a merge-commit PR, `main` receives that already-bumped
    version (`0.2.0`) and tags `v0.2.0`, while `dev` immediately advances to `0.3.0`.
  - **`main` hotfix:** increments `PATCH` directly on `main` (for example `0.1.0` -> `0.1.1`)
    without waiting for `dev`; merging `main -> dev` preserves `dev`'s higher `MINOR` version in
    `Cargo.toml`.
- `Cargo.toml` is never rewritten automatically on routine `dev` or pull-request commits.
  Pre-release and build metadata are computed at build time from the target branch's `Cargo.toml`
  plus git history.

#### Deterministic build identity

Every build computes a machine-readable SemVer string and a human-readable display label from:

1. `<version>` / `<next-version>` / `<base-version>`: read directly from root `Cargo.toml` of the
   built branch (or the target base branch for a pull request). Because `dev` already holds the next
   `MINOR` version (`0.2.0` after `v0.1.0`), both `dev` rolling builds and PRs targeting `dev` derive
   `<next-version>` / `<base-version>` directly from `dev`'s `Cargo.toml` without arithmetic
   guessing;
2. `<merges>`: first-parent commit count (`git rev-list --first-parent --count HEAD`), counting
   **all** commits along the first-parent chain (both direct commits and merge commits, not only
   merge commits), requiring full git history (`fetch-depth: 0` in CI so shallow clones never
   undercount); `<merges4>` is `<merges>` zero-padded to at least four digits (e.g. `0042`);
3. `<sha7>`: 7-character lowercase abbreviated commit hash (`git rev-parse --short=7 HEAD`);
4. `<code-name>`: deterministic `<adjective>-<noun>` code name indexed solely from commit SHA bytes
   via a clean, curated static adjective/noun wordlist table compiled into `build.rs` / a shared
   version crate (never random, clock-based, or fetched at build time), so rebuilding the same
   commit always yields the exact same label across `powertamer` and `powertamer-ui`;
5. `dirty`: CI builds (`main`, `dev`, pull requests) MUST run on a clean working tree (`dirty: false`,
   failing CI if tracked files are modified); local non-CI builds report `dirty: true | false`.

| Build context | SemVer (`core_version` / `--version`) | Display label |
|---|---|---|
| `main` release | `<version>` (e.g. `0.1.0`) | `v<version>` (e.g. `v0.1.0`) |
| `dev` rolling build | `<next-version>-dev.<merges>+<sha7>` | `v<next-version>.<merges4>-<code-name>` |
| Pull request `<n>` | `<base-version>-pr.<n>.<merges>+<sha7>` | `v<base-version>.<merges4>-pr<n>-<code-name>` |
| Local non-CI build | `<version>-local` (or `<version>-local+dirty`) | `v<version>-local` |

- `dev` pre-release SemVer (`<next-version>-dev.<merges>+<sha7>`) sorts strictly above the already
  released `main` version and strictly below the upcoming `<next-version>` `main` release under
  SemVer 2.0.0 precedence.
- A build script (`build.rs`) backed by the shared version/wordlist table embeds the resolved fields
  (`semver`, `label`, `channel`, `commit_sha7`, `merge_count` — preserving the field name for the
  first-parent commit count — and `dirty`) into both `powertamer` and `powertamer-ui` at compile
  time from CI environment inputs (falling back to `<version>-local` and local git dirty inspection
  when built locally without CI release metadata).

#### Surfacing build identity

The exact same build identity is surfaced across all runtime surfaces:

1. **CLI `--version`:** both `powertamer --version` and `powertamer-ui --version` print
   `<binary> <semver> (<label>, <channel>)` without launching the tray, hidden window, or UI shell;
2. **Named-pipe handshake ([ADR 0006](0006-contracts-protocol-mock.md)):** `powertamer-ui` sends
   its matching `<semver>` in `hello.client_version`, and `welcome.core_version` carries the core's
   `<semver>` accompanied by an additive `build` object (`label`, `channel`, `commit_sha7`,
   `merge_count`, `dirty`) without breaking `protocol_version: 1`;
3. **Structured log (`core.log`, `#49` / `#60`):** in v0.1 (`"schema": 1` in
   `crates/powertamer/src/log.rs`, which supports flat `FieldValue::{Str, Bool, U64, I64}` pairs
   only), startup and run-header events emit flat build fields (`version`, `build_label`,
   `build_channel`, `commit_sha7`, `merge_count`, `dirty`) until `#60` introduces `schema_version: 2`;
4. **Native tray tooltip and menu header (`#14`):** formatted through
   [ADR 0003](0003-interface-language.md) `tray.*` Fluent catalog keys from core data;
5. **Settings -> General (`#50`–`#54`):** displayed via the `general` section snapshot
   ([ADR 0006](0006-contracts-protocol-mock.md)) using `general.*` catalog keys.

---

### 2. Two-branch release model

PowerTamer uses two permanent branches: **`main` (stable)** and **`dev` (integration)**. A third
permanent `canary` branch is explicitly deferred (see Rejected below).

#### Activation staging around `v0.1.0`

1. **`v0.1.0` ships directly from `main` first** (`#79` + `#14` minimal tray + `#12` keep-awake) so
   `main` holds a real, working, tagged baseline before integration diverges. Pre-`v0.1.0` PRs on
   `main` (when no `v*` tag exists yet) are never blocked by release-version bump checks.
2. **Immediately upon `v0.1.0` release**, `dev` is created from `main`, its `Cargo.toml` version is
   bumped to `0.2.0`, and `dev` becomes the default integration target for feature and fix pull
   requests.
3. Updating [AGENTS.md](../../AGENTS.md) so pull-request instructions target `dev` (instead of
   `main`) lands in its own dedicated non-release PR on `main` right after `v0.1.0` ships.

#### Branch and release rules

| Ref | Purpose | Version / tag rule | Published output |
|---|---|---|---|
| `main` | Stable releases | **Release PRs** (`dev -> main` promotion or hotfix carrying a `Cargo.toml` bump) MUST use a merge commit (never squashed) and raise `Cargo.toml` version strictly above the **highest SemVer `v*` tag reachable on `main`** (enforced on release publication / release PRs). **Non-release governance/docs PRs** to `main` (e.g. `AGENTS.md`, ADRs) and pre-`v0.1.0` PRs do NOT require a version bump and do NOT publish a release | On a release bump / tag on `main`: GitHub Release `v<version>` containing per-user portable archive `powertamer-v<version>-windows-x64.zip`, `SHA256SUMS.txt`, `stable.json` + detached Minisign signature `stable.json.minisig`, and GitHub Build Provenance Attestation (`actions/attest-build-provenance`) |
| `dev` | Rolling integration | Default PR target after `v0.1.0`; carries `<next-version>` in `Cargo.toml` and builds as `<next-version>-dev.<merges>+<sha7>` | Updates rolling GitHub pre-release **`dev-channel`** by uploading immutable version/commit-identified archive `powertamer-<semver>-windows-x64.zip` and `SHA256SUMS.txt` before promoting `dev.json` + detached Minisign signature `dev.json.minisig` (preserving the prior archive until promotion completes) |
| Pull request `<n>` | Pre-merge validation | `<base-version>-pr.<n>.<merges>+<sha7>` from target branch `Cargo.toml` | CI workflow artifacts only (never public releases or channel manifests) |

- **Release vs. non-release `main` PR separation:**
  - The CI release job triggers only when a commit on `main` bumps `[workspace.package].version` in
    `Cargo.toml` (or via an explicit release tag/dispatch) and compares against the **highest SemVer
    `v*` tag reachable from `main`** (`git tag --merged main --list 'v*'`, sorted by SemVer
    precedence so `v0.1.1` hotfix tags never confuse `0.2.0` checks).
  - Non-release documentation, ADR, or governance PRs to `main` leave `Cargo.toml` unchanged, pass
    normal CI checks without a version-bump failure, and trigger no release publication.
- **Merge-commit preservation (`dev -> main` and `main -> dev`):**
  - Promoting `dev -> main` MUST use a merge commit (never squash or rebase-merge) so first-parent
    history, commit hashes, and tag ancestry stay intact (matching [AGENTS.md](../../AGENTS.md)
    merge-commit rules).
  - Hotfixes merged to `main` (bumping `PATCH` and publishing `vX.Y.Z`) MUST be merged back down
    (`main -> dev`) via a reviewed merge-commit pull request so `dev` remains descended from `main`
    and never loses hotfixes (keeping `dev`'s higher `MINOR` version in `Cargo.toml`).
- **Fail-closed, recoverable rolling `dev-channel` promotion:** GitHub Releases asset replacement
  updates multiple assets sequentially rather than as a single-step multi-asset atomic commit;
  therefore `dev-channel` publication provides **fail-closed integrity and recoverable promotion**,
  never single-step multi-asset atomicity:
  - **Immutable archive upload before metadata promotion:** CI publishes immutable
    version/commit-identified archive filenames (`powertamer-<semver>-windows-x64.zip`, paired with
    `SHA256SUMS.txt`), uploads and verifies them on `dev-channel` **before** promoting `dev.json`
    and `dev.json.minisig`, preserves the previously referenced archive while promotion runs, and
    deletes superseded old archives only **after** `dev.json` and `dev.json.minisig` promotion
    succeeds.
  - **Serialized publication & tip/high-water check:** The `dev-channel` release workflow runs under
    a serialized workflow `concurrency` group without mid-promotion cancellation
    (`cancel-in-progress: false`) and verifies immediately before promoting `dev.json` that the
    built commit is still the current `dev` branch tip and strictly above the currently published
    `dev` high-water mark, so slower older workflows can never overwrite newer metadata.
  - **Bounded client retries:** Because `dev.json` and `dev.json.minisig` are replaced as separate
    assets, an updater encountering a transiently mismatched `dev.json` / `dev.json.minisig` pair
    performs bounded retries with short backoff and fails closed with `update_signature_invalid` if
    the mismatch persists.
- **CI release prerequisites:** Release jobs run with `fetch-depth: 0` (exact first-parent commit
  count), locked builds (`--locked`), full test/lint gates, and least-privilege GitHub permissions
  (`contents: write`, `id-token: write`, `attestations: write` scoped strictly to release workflows
  on protected branches, never to PR workflows).
- **No Authenticode certificate during `0.x`:** During `0.x`, releases do not carry a Windows
  Authenticode (`signtool`) code-signing certificate. Release authenticity relies on detached
  Minisign/Ed25519 verification (`*.json.minisig` against compiled-in public keys) for auto-updates,
  together with GitHub Build Provenance Attestation (`actions/attest-build-provenance`) and
  `SHA256SUMS.txt` for initial manual downloads. Expected Windows SmartScreen warnings on first
  manual download/execution during `0.x` are documented in release documentation; adopting an
  Authenticode certificate is deferred to a future decision.
- **Deferred `canary` branch:** Do **not** create a third permanent `canary` branch until a real
  `N+2` release-stabilization overlap requires it. Introducing a third branch requires its own future
  ADR (matching Flourprint ADR 0018).

---

### 3. Signed native auto-updater

#### Channels, Principle 9 autonomy, and non-release guards

- **Channels:** `Stable` *(default)* and `Dev` *(opt-in)*. Users switch channels from the native
  tray menu (`#14`, via `tray.*` catalog keys) or Settings -> General (`general` section in
  [ADR 0006](0006-contracts-protocol-mock.md)).
  *Amended by [ADR 0027](0027-developer-mode-gates-channel-switching.md#decision) (2026-12-13):
  channel selection requires developer mode, which defaults to off on `Stable`. An installed or
  selected `Dev` channel requires the mode to be on, including from the first launch of an
  installed `Dev` build. Turning it off on `Stable` resets the selected channel to `Stable`
  and discards pending `Dev` updates. Turning it off on an installed `Dev` build requires the
  confirmed return in §3 and the signed `developer-mode` capability. The mode stays on until
  the install succeeds. The confirmation, replay protections and other §3 safety gates still
  apply.*
- **User-configurable update policy (Principle 9):** Update check cadence and apply behaviour are
  explicitly configurable via `section.patch` on `general`:
  - `disabled`: no background checks and zero periodic update timers (preserving
    [ADR 0004](0004-tier-state-machine.md)'s `0` periodic wake-ups budget); manual "Check now" via
    `section.action` or tray remains available on installed release builds;
  - `notify_only`: checks for updates and surfaces available update status in tray / Settings;
  - `download_and_prompt` *(conservative default update policy)*: downloads, cryptographically
    verifies, stages the payload, and waits for explicit user confirmation ("Restart to update");
  - `auto_stage_and_apply` *(opt-in)*: applies only when all safety gates below pass.
- **Disabled on `local`, `pr`, and non-installed builds:** Automatic update checks and self-applies
  are **disabled** on `local` builds (`<version>-local`), `pr` builds (`*-pr.<n>.*`), and whenever
  `powertamer.exe` runs outside its installed per-user directory (`%LOCALAPPDATA%\PowerTamer\bin\`,
  for example `target\release\powertamer.exe`), surfacing `unavailable_reason: "non_release_build"`
  or `"not_installed"` so `cargo build --release` never attempts to self-update developer outputs.
- **ADR 0006 action eligibility boundary:** Exact `general` `section.patch` keys and `section.action`
  identifiers (`updates.check_now`, `updates.install_and_restart`, `updates.set_channel`, etc.) land
  with `#57` and `#50`–`#54`. In all cases, `allowed` and `unavailable_reason` are computed solely by
  the core, never client-side in `powertamer-ui` ([ADR 0006](0006-contracts-protocol-mock.md)).
- **Zero hidden network traffic:** When automatic update checks are disabled, `powertamer` makes
  zero background network requests and emits zero telemetry.

#### Zero browser network ([ADR 0001](0001-ui-stack.md)) and native Windows HTTP/crypto baseline

- **Core-only HTTPS over WinHTTP:** Only `powertamer` (the Rust core) performs HTTPS fetches to
  GitHub Releases using Windows native **WinHTTP** (`Win32_Networking_WinHttp`) over OS-verified TLS
  (`>= TLS 1.2`) and **BCrypt** (`Win32_Security_Cryptography`) for `SHA-256` hashing as zero-crate
  baselines before justifying any external crate in `#57` ([AGENTS.md](../../AGENTS.md)).
- **Permitted GitHub Releases CDN redirects:** HTTP `302` redirects from GitHub Releases to GitHub's
  release-asset CDN hosts (`objects.githubusercontent.com` and `release-assets.githubusercontent.com`)
  are permitted over OS-validated TLS (`>= TLS 1.2`) and remain gated strictly by the signed
  manifest's expected `size_bytes` and `SHA-256` digest; redirects to unexpected hosts or HTTP
  downgrades are rejected.
- **`powertamer-ui` remains strictly offline:** `powertamer-ui` keeps `default-src 'none'`, zero
  remote fetches, and zero external URLs in WebView2 ([ADR 0001](0001-ui-stack.md)). Update state
  (`idle`, `checking`, `up_to_date`, `available`, `downloading`, `verifying`, `staged`, `error`),
  target version/label, channel, and language-neutral `error_code` / status codes travel over the
  local named pipe in the `general` section snapshot ([ADR 0006](0006-contracts-protocol-mock.md))
  and render through [ADR 0003](0003-interface-language.md) message keys.

#### Cryptographic verification, key lifecycle, and fail-closed checks

1. **Pinned Ed25519 public key list (`[active_key, next_key]`):** A small trusted list of
   Minisign / Ed25519 public verification keys (up to two entries: `[active_key, next_key]`) is
   compiled directly into `powertamer` alongside `stable_base_floor` (the `main` release version
   from which the running build branched). Neither value is downloaded at runtime or read from
   user-writable config.
2. **Isolated CI signing key and offline encrypted custody:** The active Minisign / Ed25519 private
   signing key lives in the protected GitHub Actions secret `POWERTAMER_UPDATE_SIGNING_KEY`
   (accessible only to `main` and `dev` release workflows, never to pull-request builds). An
   offline encrypted backup copy of the signing private key is held outside GitHub Actions under
   owner custody for disaster recovery and planned key rotation.
3. **Threat model, planned key rotation (`[active_key, next_key]`), and emergency revocation:**
   - **Planned rotation (bridge release):** `[active_key, next_key]` supports **planned** key
     rotation across a signed bridge release, not autonomous out-of-band revocation of a
     compromised key:
     - *Before the bridge release:* installed binaries pin `[K1]` and accept only manifests signed
       by `K1`;
     - *During the bridge release:* CI signs the bridge release with `K1`, while the bridge binary
       already pins `[K1, K2]` and accepts manifests signed by either `K1` or `K2`;
     - *After the bridge release:* `POWERTAMER_UPDATE_SIGNING_KEY` switches to `K2` and subsequent
       releases pin `[K2]` (retiring `K1`), with `min_supported_upgrade_from` set to at least the
       bridge version so older builds are not offered a `K2`-only manifest they cannot verify.
       Clients that miss the bridge release cannot auto-update across the key-retirement boundary
       and must update manually from an independently verified GitHub Release.
   - **Emergency revocation (compromised signing key):** Because there is no online key-revocation
     server, an already-installed binary pinning a compromised key **cannot** automatically detect
     that the key was compromised or revoke that key on its own (`min_supported_upgrade_from` inside
     a manifest signed by a compromised key cannot revoke that key, because an attacker holding
     that key can sign a higher version). Emergency revocation therefore requires an explicit
     **manual recovery path**: users verify a clean release independently via GitHub Build
     Provenance Attestation (`gh attestation verify` against `actions/attest-build-provenance`),
     `SHA256SUMS.txt`, and the official release announcement, and manually install a new binary
     carrying a fresh pinned public key set (removing the compromised key).
4. **Signed manifest (`stable.json` + `stable.json.minisig` / `dev.json` + `dev.json.minisig`):**
   Each channel publishes a JSON manifest accompanied by a **detached Minisign signature**
   (`stable.json.minisig`, `dev.json.minisig`), verifiable both by standard `minisign` tooling and
   by `powertamer`'s compiled-in Ed25519 public keys, explicitly binding:
   - `schema_version` (`1`),
   - `channel` (`"stable" | "dev"`),
   - `arch` (`"x64"`),
   - `version` (SemVer) and `label`,
   - `published_at_utc` (UTC RFC 3339),
   - `capabilities` (array of capability identifiers, for example `["developer-mode"]`).
     Newly published signed manifests include the array for every build entry. An absent field
     declares no capabilities. [ADR 0027 §4](0027-developer-mode-gates-channel-switching.md#4-turning-it-off)
     added this field on 2026-12-13 for the developer-mode return to Stable. All verification and
     install guards below continue to apply.
     *Amended by [ADR 0036 §3](0036-updater-staged-build-and-capability-names.md#3-capability-identifiers-are-strict)
     (2026-12-18): each identifier is lowercase ASCII words joined by single hyphens, listed
     once; any other name makes the manifest `update_archive_invalid`.*
   - `archive` (`filename`, `url`, `size_bytes`, `sha256`),
   - `files[]` (complete executable/package file set, each entry binding relative `path`,
     `size_bytes`, and `sha256` — rejecting any missing, extra, or mixed-version core/UI/sidecar
     archive set),
   - `min_supported_upgrade_from` (explicit minimum SemVer eligible to upgrade directly),
   - `elevated_helper_protocol_version` (bound protocol compatibility version for `#47`),
   - `schema_ceilings` (`config`, `journal` — maximum supported config and
     [ADR 0005](0005-mutation-journal.md) journal `schema_version` integers).
5. **Verification sequence (fail-closed at every step):**
   - Fetch channel manifest (`stable.json` or `dev.json`) and its detached Minisign signature
     (`*.json.minisig`);
   - Verify the detached Minisign signature against the compiled-in trusted public key list
     (`[active_key, next_key]`) **before** acting on any manifest field or download URL;
   - Verify manifest `channel` equals the active requested channel (`stable` vs `dev`), verify
     `arch == "x64"` (matching the compiled target architecture), verify `running_version >=
     min_supported_upgrade_from`, and verify that the archive download URL resolves to GitHub
     Releases (allowing only verified `302` redirects to GitHub CDN hosts);
   - **Rollback / replay protection vs. freeze detection (remote manifests):**
     - *Rollback / replay protection:* Reject any manifest whose SemVer is older than the running
       build or older than the persisted per-channel high-water mark (`highest_accepted_version` for
       that channel), or whose `published_at_utc` regresses relative to the persisted per-channel
       monotonic `highest_published_at_utc`. When the user explicitly confirms a `Dev -> Stable`
       channel switch, waive **only** the `>= running_build` check — **never** waive the `stable`
       per-channel high-water mark, monotonic `stable` `published_at_utc`, compiled-in
       `stable_base_floor`, or `schema_ceilings` — and display the target `Stable` `version`,
       `label`, and `published_at_utc` in the confirmation prompt. *(This remote rollback/replay
       guard is strictly separate from the local known-good `.prev` startup rollback defined below,
       which restores only the immediately preceding healthy local install if a newly swapped build
       crashes before readiness.)*
     - *Freeze-detection boundary:* High-water marks and monotonic `published_at_utc` reject
       older or replayed manifests relative to locally observed state, **not** indefinite
       withholding of newer updates (freeze attacks) by a compromised mirror, CDN, or signing key.
       Detecting freeze attacks requires an external freshness policy or trusted out-of-band source
       (such as checking GitHub Releases directly or a future time-bounded metadata contract) and is
       explicitly not promised by high-water marks alone.
   - Download the archive into a controlled staging path under `%LOCALAPPDATA%\PowerTamer\updates\`,
     enforce `size_bytes`, verify the streaming `SHA-256` digest matches the signed manifest (and
     `SHA256SUMS.txt` when present; *amended by [ADR 0036 §4](0036-updater-staged-build-and-capability-names.md#4-local-file-errors-name-their-cause-and-the-published-checksum-file): the updater relies on the signed manifest alone and does not read `SHA256SUMS.txt`*), reject path-traversal entries (`..`, rooted paths, ADS) during
     zip extraction, and verify the extracted payload matches `files[]` (`path`, `size_bytes`,
     `sha256`) with zero missing, extra, or mixed-version files;
   - Any signature failure, network/TLS error, unexpected redirect, architecture/channel/floor
     mismatch, size/hash mismatch, malformed or mixed-version archive, or blocked anti-replay check
     fails closed with a language-neutral error code (`update_signature_invalid`,
     `update_checksum_mismatch`, `update_rollback_blocked`, `update_network_error`,
     `update_archive_invalid`) and leaves installed binaries and configuration untouched.
     *Amended by [ADR 0036 §4](0036-updater-staged-build-and-capability-names.md#4-local-file-errors-name-their-cause-and-the-published-checksum-file)
     (2026-12-19): a local file failure while downloading, extracting or staging is
     `update_disk_full` (no room left) or `update_file_error` (any other file failure), never
     `update_network_error`.*

#### Safe Windows binary swap and startup rollback ([ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md))

PowerTamer owns live OS power requests (`#12`), DDC/CI monitor power writes
([ADR 0005](0005-mutation-journal.md)), and remote-stream display yields
([ADR 0004](0004-tier-state-machine.md)). Swapping binaries blindly while those are active can trap
a monitor off, drop a streaming host's display yield, or collide across same-account sessions.

- **Per-user portable ZIP layout (`v0.1.0`) and packaging:** `v0.1.0` ships as a **per-user
  portable ZIP layout under `%LOCALAPPDATA%\PowerTamer\bin\`** (`powertamer.exe` and
  `powertamer-ui.exe`), strictly separated from the admin-protected install target of
  `powertamer-elevated.exe` (`#47`). Any per-user installer wrapper, Start Menu shortcuts, and
  `#56` `--restore-owned` uninstall integration are deferred to `#56` / `#57` on top of this same
  directory and lock contract. Executables prefer self-contained single-file packaging (embedded
  Fluent `.ftl` catalogs and statically linked WebView2 loader); the swapper backs up and rolls
  back the complete signed-manifest `files[]` set atomically under `.prev`.
- **Hard safety gates (never auto-restart when any hold):**
  1. Any live `Remote-stream lease` is active ([ADR 0004](0004-tier-state-machine.md));
  2. Any DDC/CI worker job is queued or in flight ([ADR 0005](0005-mutation-journal.md));
  3. `passive_yielded == true` (`Passive / Yielded` to another active unlocked local session);
  4. [ADR 0005](0005-mutation-journal.md)'s journal is `degraded` or holds any active non-restored
     or unverified entry (`intent`, `applied`, `verified`, `failed`, `recovery_only`, or
     `restore_unverified` — `restore_unverified` blocks `auto_stage_and_apply` until confirmed `On`
     or explicitly forgotten via `monitors.forget_record` / `--forget`; by contrast, `relinquished`
     carries no active PowerTamer hardware ownership and does **not** permanently block manual or
     safe updates);

     *Partially superseded by [ADR 0019](0019-monitor-loss-at-return.md#3-apply-the-updater-gate)
     (2026-12-07):* A durably retired `resolved_by_active_path` record following a recorded
     disappearance also clears that monitor's unresolved obligation for `auto_stage_and_apply`.
     All other updater gates, compatible handoff rules, retained `restore_unverified` or lost
     record holds, and the distinction between semantic VCP `verified_on` and topology resolution
     stand.
  5. Another same-account Windows session is running `powertamer` or `powertamer-ui` against the
     shared `%LOCALAPPDATA%\PowerTamer\bin\` directory (fail closed with
     `update_other_session_active` rather than colliding on `.prev` file locks or leaving stale
     in-memory code running).
- **Authorized swap triggers:**
  - **Explicit user confirmation ("Restart to update"):**
    - *Permitted* only when zero live leases exist, no peer same-account session holds the install,
      and clean shutdown restoration completes (`verified` restoration or a compatible
      [ADR 0005](0005-mutation-journal.md) journal handoff with zero active in-flight DDC workers
      and zero live leases).
    - *Refused* (leaving installed binaries untouched with a language-neutral reason code) when
      another same-account session holds the install (`update_other_session_active`) or peer session
      state is unknown, any `Remote-stream lease` is active (never breaking a stream yield), any
      native DDC worker remains in flight at the shutdown deadline, or restore failed or timed out
      leaving an unresolved in-flight mutation (`intent` / `failed`). PowerTamer MUST NEVER
      conflate `SetVCPFeature` / restore API return, verified restoration (`0xD6 == 1`), and
      timeout, and MUST NEVER discard [ADR 0005](0005-mutation-journal.md) evidence to force an
      update.
  - **Opt-in automatic apply:** Permitted **only** when in a clean `Active` baseline passing all five
    hard safety gates above (zero live leases, zero active DDC/CI jobs, `passive_yielded == false`,
    no `degraded` / owned-off / `restore_unverified` journal state, and no peer same-account
    session).
- **Global `update.lock` & lock ordering (`%LOCALAPPDATA%\PowerTamer\updates\update.lock`):**
  - **Honored by every launch touching `bin\`:** Every ordinary `powertamer`, `powertamer-ui`, CLI,
    and installer launch touching `%LOCALAPPDATA%\PowerTamer\bin\` MUST acquire a **shared read
    lock** on `%LOCALAPPDATA%\PowerTamer\updates\update.lock` before loading/executing or mutating
    installed files and hold it while active; update swaps, `.prev` rollbacks, `update-tx.json`
    recovery, and installer replacements require an **exclusive lock** on `update.lock` (failing
    closed when held or when peer session state is unknown, closing the check-then-act launch race
    after peer inspection).
  - **Deterministic lock ordering:** Processes acquiring multiple locks MUST acquire them strictly
    in the order `update.lock` -> `monitor.lock` -> `monitors.lock` / singleton
    (`Local\PowerTamer.Core`), never in reverse.
  - **Unprotected-gap-free handoff:** When spawning the known-good supervisor, the core MUST NOT
    release `update.lock` and let the supervisor re-acquire it later; instead it transfers the
    exclusive `update.lock` handle across process creation (via handle inheritance / duplication
    before closing the core's handle) so `update.lock` remains held without any unprotected gap.
- **Clean handoff, durable transaction record, post-swap validation, and known-good rollback
  supervisor:**
  1. **Exclusive lock & `updating_draining` gate:** Acquire the exclusive `update.lock` handle (and
     verify no peer same-account session holds `powertamer` or `powertamer-ui`, failing closed if
     session state is unknown). Enter **`updating_draining`**, rejecting new `lease.acquire`
     requests (`action_unavailable` / `update_in_progress`), blocking new automatic DDC/CI Off
     writes and new `powertamer-ui` launches, and draining only in-flight bounded restores.
  2. **Stage and verify (`staging`):** Verify detached Minisign signature + `SHA-256` + `files[]`
     completeness, validate `schema_ceilings` against local config and
     [ADR 0005](0005-mutation-journal.md) journal versions, and extract the new files into
     `%LOCALAPPDATA%\PowerTamer\updates\staged\<version>\`.
  3. **Keep-awake (`#12`) continuity & clean core shutdown:** Only if `#12` keep-awake is already
     enabled and authorized, hand off a bounded temporary `PowerRequestSystemRequired` hold to the
     known-good supervisor; that hold is strictly bounded to the swap/health deadline (released
     immediately on commit, rollback, or deadline expiry) and respects explicit user sleep/shutdown
     and existing `#12` authorization. Signal `WM_CLOSE` / bounded shutdown cleanup — restore
     eligible owned monitors (aborting the update if restoration fails/times out or any DDC worker
     remains in flight), remove the native tray icon (`Shell_NotifyIcon(NIM_DELETE)`), close
     named-pipe listeners (`\\.\pipe\PowerTamer.Core.v1.s<session_id>`), close `powertamer-ui`
     (awaiting `powertamer-ui.exe` exit via its tracked process handle or
     `GetNamedPipeClientProcessId` + `OpenProcess`), and release `monitor.lock` and
     `Local\PowerTamer.Core` while keeping `update.lock` held continuously across supervisor spawn.
  4. **Durable update transaction record (`update-tx.json`) & known-good swap (`backing_up` ->
     `swapping`):** **Never** execute an untested newly extracted/staged binary as the rollback
     supervisor. Preserve a copy of the **last known healthy supervisor** outside `bin\` under
     `%LOCALAPPDATA%\PowerTamer\updates\` until `phase == "committed"`. The supervisor owns
     `%LOCALAPPDATA%\PowerTamer\updates\update-tx.json` (written atomically via `FlushFileBuffers` +
     `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`), recording
     `schema_version`, `tx_id`, `channel`, `from_version`, `to_version`, `old_files[]` and
     `new_files[]` with verified `sha256` hashes, `supervisor_path`, `config_backup_path`,
     `phase` (`"staging"`, `"backing_up"`, `"swapping"`, `"verifying"`, `"rolling_back"`,
     `"committed"`), and `recovery_disposition`. The supervisor waits on the old `powertamer.exe`
     (and `powertamer-ui.exe`) process handle exit within a bounded timeout, snapshots any
     pre-migration config backup, moves the current install set to `.prev` backups (`backing_up`),
     and moves the verified staged files into `%LOCALAPPDATA%\PowerTamer\bin\` (`swapping`) with
     bounded retry for transient `ERROR_SHARING_VIOLATION`.
  5. **Post-swap validation startup phase & readiness commit point (`verifying` -> `committed` /
     `rolling_back`):** The supervisor transitions `update-tx.json` to `phase = "verifying"` and
     launches the new `powertamer.exe` with a post-update verification marker, monitoring startup up
     to a bounded health deadline:
     - *Validation phase restrictions:* When launched with the post-update verification marker, the
       new `powertamer.exe` **MUST NOT** issue any new persistent hardware mutations
       ([ADR 0005](0005-mutation-journal.md)) and **MUST NOT** commit irreversible config or journal
       schema migrations until startup readiness and compatibility are established.
     - *Readiness commit point:* Once the new `powertamer.exe` verifies helper/schema compatibility,
       initializes its hidden window, opens its named pipe, re-arms `#12` keep-awake if enabled,
       and confirms [ADR 0005](0005-mutation-journal.md) journal readability/compatibility, it
       signals healthy startup to the supervisor. The supervisor releases the temporary power request
       and durably writes `update-tx.json` `phase = "committed"` — the exact **readiness commit
       point** after which automatic `.prev` rollback stops permanently for that update. Only after
       `committed` does the new `powertamer.exe` commit any staged config migration, enter its
       normal event loop, and run [ADR 0005](0005-mutation-journal.md) startup reconciliation; `.prev`
       backups, the pre-migration config backup, and the preserved supervisor copy are cleaned up
       only post-commit.
     - *`.prev` rollback on failed readiness:* Distinct from the remote rollback/replay guard, if the
       newly swapped binary crashes or misses the health deadline before `committed`, the supervisor
       transitions `update-tx.json` to `phase = "rolling_back"`, restores `.prev` files and the
       pre-migration config backup (after checking target schema compatibility, and **never**
       overwriting a current [ADR 0005](0005-mutation-journal.md) journal), relaunches the previous
       healthy version, logs `update_rollback_triggered`, and records the failed target version so
       auto-apply does not crash-loop endlessly into the broken build.
  6. **Ordinary startup inspection of `update-tx.json`:** Every ordinary `powertamer.exe` launch
     MUST inspect `update-tx.json` (under `update.lock`) **before** initializing normal runtime,
     UI, or hardware policies. If `update-tx.json` records any incomplete phase (`backing_up`,
     `swapping`, `verifying`, or `rolling_back`), ordinary startup MUST NOT execute a potentially
     half-swapped binary set; it resumes or rolls back via the preserved known-good supervisor
     according to `recovery_disposition` and verified `sha256` sets.

#### Elevated helper trust boundary (`#47` / ADR 0007)

- `powertamer` runs unprivileged in `%LOCALAPPDATA%\PowerTamer\bin\`; `powertamer-elevated` (`#47`)
  lives in an admin-protected target and runs on demand with highest privileges through a scheduled
  task.
- **Never cross the privilege boundary silently:** An unprivileged self-update operating inside
  `%LOCALAPPDATA%\PowerTamer\` MUST NEVER silently overwrite or replace the admin-protected
  `powertamer-elevated.exe` binary. Doing so would either fail with `ERROR_ACCESS_DENIED` or create
  an elevation vector if a privileged scheduled task executed unprivileged user-writable binaries.
- Updating `powertamer-elevated` requires an explicit UAC-elevated installer step (or a separate
  cryptographically verified privileged update flow explicitly defined and audited in ADR 0007 /
  `#47`).
- **Mismatch handling (fail-closed):** When `powertamer` starts after an update (or connects to
  `powertamer-elevated`), it verifies version and `elevated_helper_protocol_version` compatibility.
  If the elevated helper is older or incompatible with the updated core, `powertamer` **disables
  elevated actions safely** (never falling back to unverified parameters) and surfaces a clear
  language-neutral status / `unavailable_reason` (`elevation_helper_version_mismatch` /
  `helper_update_required`) until the user completes the elevated update.

#### Policy preservation, staged schema transitions, and channel-switch safety

- **Never alter user-configured policies on update:** Updates and channel switches **never** silently
  alter, reset, or re-enable user-configured policies — including `#12` keep-awake state, monitor
  opt-ins and quirk overrides, schedules, [ADR 0004](0004-tier-state-machine.md) tier settings or
  `Paused`/`Disabled` states, and update policy/channel preferences. User configuration and
  [ADR 0005](0005-mutation-journal.md) journal files stay outside `%LOCALAPPDATA%\PowerTamer\bin\`
  and remain intact across binary swaps and `.prev` rollbacks.
- **Explicit schema versions & separated rollback rules:** Core configuration and
  [ADR 0005](0005-mutation-journal.md)'s recovery journal (`"schema_version": 1`) carry explicit
  schema versions:
  - *Configuration rollback:* Forward-only config migrations are either deferred until the readiness
    commit point (`update-tx.json` `phase == "committed"`) or paired with a pre-migration config
    backup snapshot retained until post-commit so a failed startup restores the prior config cleanly.
  - *ADR 0005 journal preservation:* PowerTamer **MUST NEVER** overwrite or replace a current
    [ADR 0005](0005-mutation-journal.md) recovery journal with an earlier pre-update snapshot after
    any real hardware mutation has occurred. Because new persistent hardware mutations and
    irreversible schema migrations are forbidden during the post-swap validation startup phase
    before `committed`, a `.prev` rollback preserves current [ADR 0005](0005-mutation-journal.md)
    recovery evidence intact.
- **Universal schema compatibility checks:** Config and [ADR 0005](0005-mutation-journal.md) journal
  schema compatibility checks (`schema_ceilings.config`, `schema_ceilings.journal`, and each
  binary's own startup schema ceiling per [ADR 0005](0005-mutation-journal.md) section 3's
  `.unsupported-v<N>-<utc_ts>` quarantine rule) MUST be enforced across **all** upgrade and
  rollback paths (`Stable -> Dev`, `Dev -> Dev`, `Dev -> Stable`, and `.prev` crash rollback), not
  only explicit `Dev -> Stable` channel switches.
- **Safe refusal on incompatible downgrade (`Dev -> Stable` or rollback boundary):**
  1. Before initiating an update, channel switch, or `.prev` rollback, `powertamer` (or the
     known-good supervisor) checks local configuration and journal schema versions against the target
     manifest/binary's `schema_ceilings.config` and `schema_ceilings.journal`;
  2. If local state carries a schema version higher than the target build supports, PowerTamer warns
     the user and **refuses automatic silent downgrade**;
  3. The user is offered explicit recovery choices (stay on `Dev`, export/back up local settings and
     recovery reports first, or explicitly reset incompatible state after any owned monitors are
     restored) — never silently discarding user configuration or misparsing newer schemas, and never
     discarding an unresolved [ADR 0005](0005-mutation-journal.md) journal.

## Rejected

- **Shipping a compiler or compiling updates on user machines:** Shipping Rust/MSVC/Windows SDK
  toolchains adds 3–6 GB of non-redistributable dependencies, fails on machines without build tools,
  slows updates, triggers Defender/SmartScreen heuristics on unsigned locally built binaries, and
  breaks reproducible provenance.
- **Three permanent branches (`main`, `dev`, `canary`) from day 1:** Introduces continuous merge and
  cherry-pick churn across three branches before any `N+2` release-stabilization overlap exists.
  Deferred cleanly until a real overlap justifies its own ADR.
- **Remote WebView loading via Cloudflare Pages (as in Flourprint):** Incompatible with a native
  Rust Windows core + local named-pipe architecture, breaks offline-first desktop autonomy, and is
  explicitly prohibited by [ADR 0001](0001-ui-stack.md)'s strict local CSP (`default-src 'none'`,
  zero remote content in `powertamer-ui`).
- **Unsigned HTTPS-only or `SHA-256`-only self-updates:** Transport TLS plus an archive `SHA-256`
  published in the same release bucket cannot detect tampered GitHub release assets, compromised
  CDN/release tokens, or silent version rollbacks. Ed25519 signing with a CI-secret key and a
  compiled-in public key separates artifact authenticity from transport.

## Consequences

- **`#57` (packaging, signing, auto-updater):** Implements deterministic build-identity embedding
  (`build.rs` + shared curated static adjective-noun wordlist crate, plus
  `tauri.conf.json`/`package.json` version sync), GitHub Release automation (`v<version>` portable
  ZIP under `%LOCALAPPDATA%\PowerTamer\bin\` on `main` + `actions/attest-build-provenance`, and
  fail-closed, recoverable rolling `dev-channel` promotion with `powertamer-<semver>-windows-x64.zip`
  on `dev`, without Authenticode signing during `0.x`), detached Minisign manifest signing
  (`stable.json.minisig`, `dev.json.minisig`) via `POWERTAMER_UPDATE_SIGNING_KEY` with offline
  encrypted key custody outside GitHub Actions, `[active_key, next_key]` planned bridge rotation,
  and the Rust-side native updater (`WinHTTP` + `BCrypt` baseline, `download_and_prompt` default,
  global `update.lock`, `updating_draining`, `update-tx.json`, post-swap validation, known-good
  supervisor, and `.prev` rollback).
- **`#14` and `#50`–`#54` (`general` section & tray):** Finalize exact `general` `section.patch`
  fields and `updates.*` `action_id`s on top of [ADR 0006](0006-contracts-protocol-mock.md),
  surface build identity, `Stable`/`Dev` channel switching, and update controls through
  [ADR 0003](0003-interface-language.md) Fluent keys with core-computed `allowed` /
  `unavailable_reason` and zero network access in `powertamer-ui`.
- **`#47` / ADR 0007 (elevated helper):** Defines the admin-protected `powertamer-elevated`
  location, UAC-gated installer/updater step, and core/helper `elevated_helper_protocol_version`
  handshake matching Section 3's mismatch-fail-closed rule.
- **`#56` (installer / uninstaller):** Defers any per-user installer wrapper, Start Menu shortcut
  registration, and `--restore-owned` uninstall integration beyond the `v0.1.0` portable ZIP layout
  to `#56` / `#57`, coordinating on `%LOCALAPPDATA%\PowerTamer\bin\`, `.prev`, and `update.lock`
  boundaries.
- **`#60` and [ADR 0006](0006-contracts-protocol-mock.md):** Extend `welcome` with `build` metadata
  (`label`, `channel`, `commit_sha7`, `merge_count`, `dirty`), emit flat build fields in v0.1
  `"schema": 1` `core.log`, and promote structured build metadata cleanly in `#60` (`schema_version: 2`).
- **Post-`v0.1.0` workflow transition:** Immediately after `v0.1.0` ships from `main`, `dev` is
  created from `main`, bumped to `0.2.0` in `Cargo.toml`, and a dedicated non-release PR on `main`
  updates [AGENTS.md](../../AGENTS.md) so routine PRs target `dev`.
- **`0.x` SmartScreen documentation:** Document expected Windows SmartScreen prompts on first manual
  download/execution during `0.x` alongside `actions/attest-build-provenance` verification steps.

## Claims to verify (at implementation in `#57`)

- **Deterministic first-parent commit count and code-name stability in CI:** Verify
  `git rev-list --first-parent --count HEAD` (counting all first-parent commits, not only merge
  commits) with `fetch-depth: 0` across `dev -> main` merge commits, `main -> dev` hotfix
  back-merges, and PR merge refs (`refs/pull/<n>/merge` vs head commit), highest-SemVer `v*` tag
  detection on `main`, and identical `<code-name>` derivation from the shared curated static
  wordlist across `powertamer` and `powertamer-ui`.
- **Native WinHTTP (`Win32_Networking_WinHttp`) & BCrypt (`Win32_Security_Cryptography`) baseline:**
  Verify HTTPS manifest/archive fetching (including `302` redirects to GitHub CDN hosts), TLS 1.2+
  validation, streaming `SHA-256` verification using Windows APIs first, and justify any minimal
  Minisign/Ed25519 or zip crate against [AGENTS.md](../../AGENTS.md).
- **`actions/attest-build-provenance` on `windows-latest` and Minisign verification:** Verify
  release artifact attestation generation, `gh attestation verify` against
  `powertamer-v<version>-windows-x64.zip`, and detached Minisign verification (`*.json.minisig`) via
  both `minisign` CLI and `powertamer`'s `[active_key, next_key]` verifier.
- **Required failure-test and rollback matrix:**
  1. **Failed signature / hash / manifest checks:** Invalid or wrong-key `.minisig`, wrong `arch` or
     `channel`, archive `size_bytes` / `sha256` mismatch, `files[]` missing/extra/mixed-version
     core+UI archive rejection, and Zip Slip / ADS path-traversal rejection — all failing closed with
     installed binaries untouched;
  2. **Rolling `dev-channel` promotion & race fixtures:**
     - interruption after each asset upload (`powertamer-<semver>-windows-x64.zip`, `SHA256SUMS.txt`,
       `dev.json`, `dev.json.minisig`), confirming the prior archive remains intact and promotion is
       recoverable;
     - transient old/new `dev.json` vs `dev.json.minisig` mismatch triggering bounded client retries
       and failing closed if the mismatch persists;
     - out-of-order concurrent `dev` builds, confirming serialized workflow `concurrency` plus the
       pre-promotion branch-tip and high-water checks prevent slower older workflows from overwriting
       newer metadata;
  3. **Interrupted download / swap & transaction boundaries (at every stage):** Crash or power/process
     interruption during download, during `staging`, after staging before swap, and at each
     `update-tx.json` / supervisor rename and commit boundary (`backing_up`, `swapping`,
     `verifying`, `rolling_back`, `committed`), plus ordinary `powertamer` startup encountering an
     incomplete `update-tx.json` — confirming recovery or `.prev` restoration via the preserved
     known-good supervisor without running half-swapped binaries;
  4. **Staged schema transitions & crash after migration before commit:** Config/journal schema
     upgrade followed by failed post-swap readiness, crash after staged config preparation/migration
     before `phase == "committed"`, and universal refusal when `schema_ceilings.config` or
     `schema_ceilings.journal` is incompatible on upgrade or rollback — preserving prior config
     snapshots, user policies, and any unresolved [ADR 0005](0005-mutation-journal.md) journal
     intact without issuing hardware mutations before commit;
  5. **Disk full:** Simulated `ERROR_DISK_FULL` during download, extraction, or `.prev` backup —
     failing closed, cleaning temporary partial staging files, and leaving installed binaries intact;
  6. **Locked binaries:** Transient `ERROR_SHARING_VIOLATION` retries during `.prev` backup/restore
     and bounded fail-closed handling when an external handle keeps a binary or sidecar locked;
  7. **Crash-loop / failed readiness rollback:** Newly swapped binary crashing, exiting early, or
     missing the startup health deadline — triggering known-good supervisor restoration of `.prev`,
     relaunch of the previous healthy version, `update_rollback_triggered` logging, and suppression
     of endless retry loops into the failed build;
  8. **Concurrent session, `update.lock` races, & manual gate refusals:**
     - `update_other_session_active` refusal when a second same-account Windows session holds
       `update.lock` or peer session state is unknown;
     - concurrent `powertamer`, `powertamer-ui`, CLI, or installer launch immediately after the peer
       check (blocked by exclusive `update.lock` with deterministic
       `update.lock -> monitor.lock -> monitors.lock / singleton` order and zero-gap handle handoff);
     - supervisor exiting or crashing while holding `update.lock` (OS releases lock cleanly, bounded
       `#12` keep-awake expires, and next launch recovers from `update-tx.json`);
     - manual `"Restart to update"` refusal when a `Remote-stream lease` is active, a native DDC
       worker remains in flight at the shutdown deadline, or restore fails/times out leaving an
       unresolved mutation;
  9. **`Dev -> Stable` channel switch:** Confirming explicit user confirmation waives only
     `>= running_build` while strictly enforcing `stable` high-water mark, monotonic
     `published_at_utc`, `stable_base_floor`, and `schema_ceilings`, and never altering
     user-configured policies (keep-awake, monitor opt-ins, schedules, tiers);
  10. **Rollback with unresolved ADR 0005 recovery evidence:** Confirming that after a failed update
      rolls back to `.prev`, the current [ADR 0005](0005-mutation-journal.md) journal was never
      overwritten by an older snapshot and the restored previous `powertamer.exe` cleanly reads and
      reconciles any unresolved [ADR 0005](0005-mutation-journal.md) recovery evidence while
      preserving `#12` keep-awake continuity without lost monitor recovery.

## Open questions (for the owner)

None.
