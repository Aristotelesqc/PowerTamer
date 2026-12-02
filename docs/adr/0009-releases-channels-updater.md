# ADR 0009: Versions, branches, release channels and signed auto-updates

- Status: proposed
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
2. `<merges>`: first-parent merge count (`git rev-list --first-parent --count HEAD`), requiring full
   git history (`fetch-depth: 0` in CI so shallow clones never undercount); `<merges4>` is `<merges>`
   zero-padded to at least four digits (e.g. `0042`);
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
  (`semver`, `label`, `channel`, `commit_sha7`, `merge_count`, `dirty`) into both `powertamer` and
  `powertamer-ui` at compile time from CI environment inputs (falling back to `<version>-local` and
  local git dirty inspection when built locally without CI release metadata).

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
| `dev` | Rolling integration | Default PR target after `v0.1.0`; carries `<next-version>` in `Cargo.toml` and builds as `<next-version>-dev.<merges>+<sha7>` | Replaces rolling GitHub pre-release **`dev-channel`** containing `powertamer-dev-windows-x64.zip`, `SHA256SUMS.txt`, and `dev.json` + detached Minisign signature `dev.json.minisig` |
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
- **Atomic rolling `dev-channel` updates:** When a push to `dev` updates the rolling `dev-channel`
  pre-release, CI uploads `powertamer-dev-windows-x64.zip` and `SHA256SUMS.txt` **before** updating
  `dev.json` and `dev.json.minisig` so an updater polling `dev.json` never observes a manifest
  pointing to an unuploaded or mismatched archive or a mismatched signature.
- **CI release prerequisites:** Release jobs run with `fetch-depth: 0` (exact first-parent merge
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
3. **Key rotation and revocation:**
   - **Planned rotation:** Ships cleanly in two releases using `[active_key, next_key]` — first a
     bridge release signed with `active_key` whose binary already trusts both `active_key` and
     `next_key`, followed by switching `POWERTAMER_UPDATE_SIGNING_KEY` to `next_key` and retiring
     the old key in a subsequent release once clients have passed the bridge version (enforced via
     `min_supported_upgrade_from`).
   - **Compromise / revocation:** Because there is no remote key-revocation server, any key that
     must be revoked out-of-band **fails closed**: automatic updates signed by the revoked key are
     blocked, and users recover by verifying and manually installing a fresh signed release
     (`actions/attest-build-provenance` + `SHA256SUMS.txt` + updated public key set).
4. **Signed manifest (`stable.json` + `stable.json.minisig` / `dev.json` + `dev.json.minisig`):**
   Each channel publishes a JSON manifest accompanied by a **detached Minisign signature**
   (`stable.json.minisig`, `dev.json.minisig`), verifiable both by standard `minisign` tooling and
   by `powertamer`'s compiled-in Ed25519 public keys, explicitly binding:
   - `schema_version` (`1`),
   - `channel` (`"stable" | "dev"`),
   - `arch` (`"x64"`),
   - `version` (SemVer) and `label`,
   - `published_at_utc` (UTC RFC 3339),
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
   - **Anti-replay / freeze policy (remote manifests):** Reject any manifest whose SemVer is older
     than the running build or older than the persisted per-channel high-water mark
     (`highest_accepted_version` for that channel), or whose `published_at_utc` regresses relative
     to the persisted per-channel monotonic `highest_published_at_utc`. When the user explicitly
     confirms a `Dev -> Stable` channel switch, waive **only** the `>= running_build` check —
     **never** waive the `stable` per-channel high-water mark, monotonic `stable`
     `published_at_utc`, compiled-in `stable_base_floor`, or `schema_ceilings` — and display the
     target `Stable` `version`, `label`, and `published_at_utc` in the confirmation prompt. *(This
     anti-replay/freeze policy is strictly separate from the local known-good `.prev` startup
     rollback defined below, which restores only the immediately preceding healthy local install if
     a newly swapped build crashes before readiness.)*
   - Download the archive into a controlled staging path under `%LOCALAPPDATA%\PowerTamer\updates\`,
     enforce `size_bytes`, verify the streaming `SHA-256` digest matches the signed manifest (and
     `SHA256SUMS.txt` when present), reject path-traversal entries (`..`, rooted paths, ADS) during
     zip extraction, and verify the extracted payload matches `files[]` (`path`, `size_bytes`,
     `sha256`) with zero missing, extra, or mixed-version files;
   - Any signature failure, network/TLS error, unexpected redirect, architecture/channel/floor
     mismatch, size/hash mismatch, malformed or mixed-version archive, or blocked anti-replay check
     fails closed with a language-neutral error code (`update_signature_invalid`,
     `update_checksum_mismatch`, `update_rollback_blocked`, `update_network_error`,
     `update_archive_invalid`) and leaves installed binaries and configuration untouched.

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
  5. Another same-account Windows session is running `powertamer` or `powertamer-ui` against the
     shared `%LOCALAPPDATA%\PowerTamer\bin\` directory (fail closed with
     `update_other_session_active` rather than colliding on `.prev` file locks or leaving stale
     in-memory code running).
- **Authorized swap triggers:**
  - **Explicit user confirmation ("Restart to update"):** Refuses with `update_other_session_active`
    if another same-account session holds the install directory, and warns/refuses if a live
    `Remote-stream lease` is active rather than breaking the stream yield. Otherwise runs normal
    clean shutdown restoration (same bounded restore semantics as `core.quit` / `WM_CLOSE` in
    [ADR 0005](0005-mutation-journal.md) section 4).
  - **Opt-in automatic apply:** Permitted **only** when in a clean `Active` baseline passing all five
    hard safety gates above (zero live leases, zero active DDC/CI jobs, `passive_yielded == false`,
    no `degraded` / owned-off / `restore_unverified` journal state, and no peer same-account
    session).
- **Clean handoff, pre-swap draining, keep-awake continuity, and known-good rollback supervisor:**
  1. **Staging lock & `updating_draining` gate:** Acquire an exclusive
     `%LOCALAPPDATA%\PowerTamer\updates\update.lock` handle (separate from `monitor.lock`) and verify
     no peer same-account session holds `powertamer` or `powertamer-ui`. Enter an explicit
     **`updating_draining`** state that rejects new `lease.acquire` requests
     (`action_unavailable` / `update_in_progress`), blocks new automatic DDC/CI Off writes and new
     `powertamer-ui` launches, and drains only in-flight bounded restores.
  2. **Stage and verify:** Verify detached Minisign signature + `SHA-256` + `files[]` completeness
     and extract the new files into `%LOCALAPPDATA%\PowerTamer\updates\staged\<version>\`.
  3. **Keep-awake (`#12`) continuity & clean core shutdown:** If keep-awake (`#12`) is enabled, hand
     off keep-awake continuity to the known-good supervisor (which holds a bounded temporary
     `PowerRequestSystemRequired` across the brief swap window until the new core signals healthy
     startup and re-arms its own request), preventing an unintended idle-sleep drop during swap.
     Signal `WM_CLOSE` / bounded shutdown cleanup — restore eligible owned monitors, remove the
     native tray icon (`Shell_NotifyIcon(NIM_DELETE)`), close named-pipe listeners
     (`\\.\pipe\PowerTamer.Core.v1.s<session_id>`), close `powertamer-ui` (awaiting
     `powertamer-ui.exe` exit via its tracked process handle or `GetNamedPipeClientProcessId` +
     `OpenProcess`), and release `monitor.lock` and `Local\PowerTamer.Core`.
  4. **Known-good rollback supervisor & atomic swap:** **Never** execute an untested newly
     extracted/staged binary as the rollback supervisor. Instead, the **known-good old binary** (via
     a renamed `.prev` self-copy or separate already-verified swapper from the known-good install)
     waits on the old `powertamer.exe` (and `powertamer-ui.exe`) process handle exit within a
     bounded timeout (confirming `Local\PowerTamer.Core` is released), moves the current install set
     to `.prev` backups (`powertamer.exe.prev`, `powertamer-ui.exe.prev`, plus every manifest-listed
     `files[]` entry) with bounded retry for transient `ERROR_SHARING_VIOLATION`, and moves the
     verified staged files into `%LOCALAPPDATA%\PowerTamer\bin\`.
  5. **Relaunch and health-checked commit / explicitly authorized `.prev` rollback:** The known-good
     supervisor launches the new `powertamer.exe` with a post-update verification marker and monitors
     startup up to a bounded health deadline. Once the new `powertamer.exe` initializes its hidden
     window, completes [ADR 0005](0005-mutation-journal.md) startup reconciliation, opens its named
     pipe, re-arms `#12` keep-awake if enabled, and enters its healthy event loop, it signals
     healthy startup, releases the supervisor's temporary power request, commits the update state,
     and removes `.prev` backups (after confirmation). Distinct from the anti-replay / freeze policy
     for remote manifests, the supervisor is **explicitly authorized** to roll back locally to the
     immediately preceding healthy `.prev` installation if the newly swapped binary crashes or fails
     to reach healthy startup within the deadline: it restores the `.prev` backup files, relaunches
     the previous healthy version, logs `update_rollback_triggered`, and records the failed target
     version so auto-apply does not crash-loop endlessly into the broken build.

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

#### Policy preservation, channel-switch data, and schema safety (`Dev -> Stable`)

- **Never alter user-configured policies on update:** Updates and channel switches **never** silently
  alter, reset, or re-enable user-configured policies — including `#12` keep-awake state, monitor
  opt-ins and quirk overrides, schedules, [ADR 0004](0004-tier-state-machine.md) tier settings or
  `Paused`/`Disabled` states, and update policy/channel preferences. User configuration and
  [ADR 0005](0005-mutation-journal.md) journal files stay outside `%LOCALAPPDATA%\PowerTamer\bin\`
  and remain intact across binary swaps and `.prev` rollbacks.
- Core configuration and [ADR 0005](0005-mutation-journal.md)'s recovery journal
  (`"schema_version": 1`) carry explicit schema versions.
- `Stable -> Dev` upgrades run forward-only migrations cleanly.
- Switching `Dev -> Stable` can cross a schema boundary where `Dev` already wrote a higher config or
  journal `schema_version` than the older `Stable` release supports.
- **Safe refusal on incompatible downgrade:**
  1. Before initiating a `Dev -> Stable` downgrade, `powertamer` checks local configuration and
     journal schema versions against the target `Stable` manifest's `schema_ceilings.config` and
     `schema_ceilings.journal` (and `Stable` enforces its own startup ceiling per
     [ADR 0005](0005-mutation-journal.md) section 3's `.unsupported-v<N>-<utc_ts>` quarantine rule);
  2. If local state carries a schema version higher than `Stable` supports, PowerTamer warns the
     user and **refuses automatic silent downgrade**;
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
  ZIP under `%LOCALAPPDATA%\PowerTamer\bin\` on `main` + `actions/attest-build-provenance`, rolling
  `dev-channel` pre-release on `dev`, without Authenticode signing during `0.x`), detached Minisign
  manifest signing (`stable.json.minisig`, `dev.json.minisig`) via `POWERTAMER_UPDATE_SIGNING_KEY`
  with offline encrypted key custody outside GitHub Actions, `[active_key, next_key]` key-rotation
  support, and the Rust-side native updater (`WinHTTP` + `BCrypt` baseline, `download_and_prompt`
  default, `update.lock`, `updating_draining`, known-good supervisor, and `.prev` rollback).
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

- **Deterministic first-parent merge count and code-name stability in CI:** Verify
  `git rev-list --first-parent --count HEAD` with `fetch-depth: 0` across `dev -> main` merge
  commits, `main -> dev` hotfix back-merges, and PR merge refs (`refs/pull/<n>/merge` vs head
  commit), highest-SemVer `v*` tag detection on `main`, and identical `<code-name>` derivation from
  the shared curated static wordlist across `powertamer` and `powertamer-ui`.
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
  2. **Interrupted download / swap (at every stage):** Crash or power/process interruption during
     download, during extraction/staging, after staging before swap, mid-swap while moving files to
     `.prev` or into `bin\`, and after swap before health commit — confirming clean recovery or
     `.prev` restoration without half-swapped binaries;
  3. **Incompatible schema (`Dev -> Stable`):** Refusal when `schema_ceilings.config` or
     `schema_ceilings.journal` is lower than local state, preserving user config, policies, and any
     unresolved [ADR 0005](0005-mutation-journal.md) journal intact;
  4. **Disk full:** Simulated `ERROR_DISK_FULL` during download, extraction, or `.prev` backup —
     failing closed, cleaning temporary partial staging files, and leaving installed binaries intact;
  5. **Locked binaries:** Transient `ERROR_SHARING_VIOLATION` retries during `.prev` backup/restore
     and bounded fail-closed handling when an external handle keeps a binary or sidecar locked;
  6. **Crash-loop / failed readiness rollback:** Newly swapped binary crashing, exiting early, or
     missing the startup health deadline — triggering known-good supervisor restoration of `.prev`,
     relaunch of the previous healthy version, `update_rollback_triggered` logging, and suppression
     of endless retry loops into the failed build;
  7. **Concurrent session refusal:** `update_other_session_active` refusal when a second
     same-account Windows session runs `powertamer` or `powertamer-ui` against
     `%LOCALAPPDATA%\PowerTamer\bin\`;
  8. **`Dev -> Stable` channel switch:** Confirming explicit user confirmation waives only
     `>= running_build` while strictly enforcing `stable` high-water mark, monotonic
     `published_at_utc`, `stable_base_floor`, and `schema_ceilings`, and never altering
     user-configured policies (keep-awake, monitor opt-ins, schedules, tiers);
  9. **ADR 0005 recovery under the previous version after rollback:** Confirming that after a
     failed update rolls back to `.prev`, the restored previous `powertamer.exe` cleanly reads and
     reconciles any existing [ADR 0005](0005-mutation-journal.md) journal and preserves `#12`
     keep-awake continuity without lost monitor recovery.

## Open questions (for the owner)

None.
