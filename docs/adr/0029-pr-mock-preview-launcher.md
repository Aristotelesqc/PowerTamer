# ADR 0029: Build manager, multi-source mock preview launcher, and dual-mode installation

- Status: proposed
- Date: 2026-12-16
- Extends (on acceptance): [ADR 0018](0018-isolated-mock-instance.md#decision) (§§1–6, isolated mock
  namespace, handshake, visual identity, build gate, and side-effect boundary),
  [ADR 0022](0022-mock-profiles.md#decision) (§§1–3, mock profiles and fail-closed validation),
  [ADR 0027](0027-developer-mode-gates-channel-switching.md) (developer mode gate), and
  [ADR 0028](0028-in-app-mock-launcher.md#decision) (§§1–5, in-app mock launcher)
- Amends (on acceptance, narrow): [ADR 0009](0009-releases-channels-updater.md#3-signed-native-auto-updater)
  §3 and [ADR 0021](0021-dev-before-first-release.md#2-versions-and-build-identity-before-publication)
  §2 solely to permit an explicit, user-confirmed transition of an installed `local` build onto an
  official signed `Stable` or `Dev` channel under full ADR 0009 §3 verification and safety gates
- Builds on: [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md),
  [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0007](0007-elevated-helper.md),
  [ADR 0009](0009-releases-channels-updater.md), [ADR 0010](0010-message-catalogs.md),
  [ADR 0021](0021-dev-before-first-release.md), [ADR 0023](0023-main-application-interface.md),
  [ADR 0025](0025-update-modes-pinning-downgrade.md)
- Issues: #180, #226, #57, #297, #298, #299, #300

## Context

[ADR 0028](0028-in-app-mock-launcher.md) lets developers and the owner launch isolated
`dev-conformance` and `dev-exploratory` mock instances from the running real application's tray or
`powertamer-ui`, using the installed build's sibling executables. However, previewing an unmerged
pull request, comparing branches or multi-PR compositions, testing dirty local worktrees, or
installing from source still requires manual PowerShell scripts, ad-hoc Cargo/Vite builds, and
manual cache management.

At the same time, under [ADR 0009](0009-releases-channels-updater.md) and
[ADR 0025](0025-update-modes-pinning-downgrade.md), the **real** resident core installed under
`%LOCALAPPDATA%\PowerTamer\bin\` updates strictly through signed `Stable` or `Dev` releases (and
explicit user-confirmed downgrades or reverts among retained signed builds). Switching the resident
real core to arbitrary branches or unmerged pull requests would compromise the trusted dogfood
baseline and its hardware and journal safety guarantees.

Three distinct concerns need a coherent architecture rather than a single monolithic downloader:

1. **Build Manager (`tools/pt-build`, `#297`):** turning verified source inputs (branches, upstream
   PRs, commit SHAs, dirty worktrees, and multi-PR compositions) into staged, manifest-described
   binary pairs using a fast preview Cargo profile and a bounded multi-key cache, reusable by
   developers, agents, `install.ps1 -FromSource`, and the in-app Preview Manager.
2. **Preview Manager (`#298`, `#299`):** discovering previews across remote and local sources without
   requiring a pre-existing local git mirror, orchestrating explicit user-approved local
   compilation via `pt-build`, and launching/comparing isolated mock instances from the real core
   while keeping `stable` compiled out and `powertamer-ui.exe` thin and offline.
3. **Installation Manager (`install.ps1` + updater, `#300`, `#57`):** providing a permanent
   dual-mode `install.ps1` (default signed-release install once `#57` publishes releases, plus
   permanent `-FromSource` delegation to `pt-build`) and an explicit user-confirmed migration path
   from a `local` source installation onto official `Stable` or `Dev` signed channels.

Crucially, both compiling source code and executing mock binaries happen with the interactive user's
ordinary privileges: [ADR 0018](0018-isolated-mock-instance.md) and
[ADR 0022](0022-mock-profiles.md) provide **cooperative isolation for conforming builds**, not an
OS-enforced security sandbox. The architecture must state that boundary honestly and pair it with
explicit source trust boundaries, anti-TOCTOU snapshot sealing, and per-build owner confirmation.

## Decision

### 1. Three distinct architectural responsibilities and global gates

PowerTamer separates build, preview, and installation responsibilities cleanly:

| Component | Role | Runtime / Privilege | Compile-time gate |
|---|---|---|---|
| **Build Manager (`tools/pt-build`)** | Domain-agnostic CLI that seals source snapshots, compiles matched `powertamer.exe` + `powertamer-ui.exe` pairs, manages bounded caches, and emits typed manifests | On-demand child process or standalone CLI; **no permanent daemon**; strictly unelevated | Developer / build tool (not shipped inside `stable` runtime binary) |
| **Preview Manager (inside real `powertamer.exe`)** | Multi-source catalog discovery, explicit user approval, `pt-build` invocation, progress/log streaming, and isolated mock launch/comparison | Core-owned under `welcome.mode == "real"` + `developer_mode == true`; strictly unelevated | `#[cfg(powertamer_mock)]` (compiled completely out of `stable`) |
| **Installation Manager (`install.ps1` + core updater)** | Dual-mode setup of `%LOCALAPPDATA%\PowerTamer\bin\` (`#57` signed default + permanent `-FromSource`) and explicit `local` -> signed channel transition | User-session install script + core updater under ADR 0009 / ADR 0025 locks | Core updater gates unchanged (`local` keeps auto-updates off) |

#### Compile-time `stable` exclusion and `developer_mode` runtime gate

- **Compile-time exclusion (`stable`):** The entire Preview Manager — source discovery, `pt-build`
  orchestration, preview cache management, typed IPC actions and section fields, UI selector/build
  controls, and EN/FR Fluent catalog keys — is gated behind `#[cfg(powertamer_mock)]` (channels
  `local`, `pr`, and `dev` under [ADR 0018 §5](0018-isolated-mock-instance.md#5-build-channel-gate)
  and [ADR 0021 §2](0021-dev-before-first-release.md#2-versions-and-build-identity-before-publication)).
  Assembled `stable` artifacts contain zero preview code, endpoints, IPC descriptors, UI controls,
  or catalog keys, regardless of `developer_mode`.
- **Runtime gate (`developer_mode`):** On mock-capable builds (`local`, `pr`, `dev`), the Preview
  Manager is available **only** on a real core instance (`welcome.mode == "real"`) when
  `developer_mode == true` under [ADR 0027](0027-developer-mode-gates-channel-switching.md).
  - When `developer_mode == false`, preview controls remain hidden and direct preview IPC requests
    fail with `unavailable_reason: developer_mode_off`.
  - Mock instances (`welcome.mode == "mock"`) never expose or execute the Preview Manager.
  - Turning `developer_mode` off blocks new preview discovery, builds, and launches while leaving
    already-running isolated preview mocks open.
- **Core-owned thin-UI boundary:** Preserving [ADR 0001](0001-ui-stack.md),
  [ADR 0006](0006-contracts-protocol-mock.md),
  [ADR 0018 §2](0018-isolated-mock-instance.md#2-ui-client-targeting-and-handshake-enforcement), and
  [ADR 0028 §4](0028-in-app-mock-launcher.md#4-core-owned-launch-and-thin-ui-boundary),
  **`powertamer-ui.exe` NEVER queries remote APIs, scans git repos or preview caches, invokes
  `pt-build`, validates manifests, or spawns preview processes.** `powertamer-ui` keeps
  `default-src 'none'`, zero remote fetches, and zero external URLs in WebView2, interacting solely
  through typed core IPC actions and localized EN/FR Fluent catalog keys
  ([ADR 0003](0003-interface-language.md), [ADR 0010](0010-message-catalogs.md)).

---

### 2. Build Manager (`tools/pt-build`, `#297`)

- **Autonomous on-demand CLI (no permanent daemon):** `tools/pt-build` runs strictly on demand as a
  one-shot CLI process invoked by developers, coding agents, `install.ps1 -FromSource`, or as a
  child process of the real core's Preview Manager. There is no permanent `pt-build` background
  service or daemon.
- **Domain-agnostic scope:** `pt-build` has zero knowledge of monitors, fans, sensors, power plans,
  tiers, or mutation journals. Its sole responsibility is converting verified source inputs into
  staged, manifest-described binary packages (`powertamer.exe` + `powertamer-ui.exe` + typed
  manifest + `SHA-256` digests).
- **Supported source inputs:**
  - Branch refs, upstream pull request numbers (restricted to `Aristotelesqc/PowerTamer` when
    discovered or fetched as remote PRs), and exact full commit SHAs (`SHA-40`);
  - Registered local repositories and dirty local worktrees (capturing tracked modifications and
    non-ignored edits deterministically);
  - Explicit multi-PR compositions (an ordered set of upstream PRs/refs composed onto a base commit).
- **Dedicated `[profile.preview]` Cargo profile:** Add a dedicated `[profile.preview]` tailored for
  faster compile and link turnaround during visual and functional validation. Any compile-time and
  artifact-size delta relative to `[profile.release]` MUST be measured experimentally on Windows
  during `#297` rather than assumed or claimed ahead of measurement.
- **Anti-TOCTOU snapshot sealing:**
  1. Before asking for interactive build approval or invoking Cargo/Node/Vite, `pt-build`
     materializes a **sealed source snapshot** of the exact resolved tree (including dirty edits or
     composed PR patches) inside a controlled build staging directory.
  2. Snapshot materialization strictly excludes `target/`, `node_modules/`, `.git/`, and build
     caches, rejects symlinks, junctions, Windows reparse points, Alternate Data Streams (ADS),
     rooted/`..` paths, and case-folded duplicate paths, and verifies bounded file count and total
     byte limits.
  3. `pt-build` computes a deterministic **canonical content digest** (`SHA-256` over sorted
     normalized relative paths, entry metadata, and file contents) of that sealed snapshot.
  4. Compilation runs **strictly from the sealed snapshot** after re-verifying its canonical content
     digest immediately before invoking Cargo/pnpm/Vite — never directly against a live mutable
     developer worktree that could change mid-build.
  5. *Honest same-user threat note:* Because snapshot and cache directories reside in per-user
     writable storage under `%LOCALAPPDATA%\PowerTamer\`, another process running under the **same**
     Windows user account can technically tamper with files on disk. Revalidating the sealed
     snapshot before compile and revalidating staged executables immediately before spawn under
     serialized per-directory locks closes ordinary race windows and detects tampering, without
     claiming kernel-enforced Mandatory Access Control against same-user malware.
- **Multi-key bounded cache (never `SHA-40` alone):**
  - Cache keys MUST NOT rely on commit `SHA-40` alone, which cannot distinguish dirty worktrees,
    multi-PR compositions, Cargo profiles, Rust toolchains, or feature flags.
  - Runnable package cache identity uses the multi-key tuple:
    `(canonical_source_or_composition_digest, cargo_profile, rust_toolchain, cargo_features, dirty_digest)`.
    Short hashes (`sha7`) are used **only** for human display labels, never as cache keys or
    security identities.
  - Storage under `%LOCALAPPDATA%\PowerTamer\build-cache\` (strictly outside
    `%LOCALAPPDATA%\PowerTamer\bin\`) separates three independent layers:
    1. **Source & dependency caches:** a dedicated bare mirror
       (`%LOCALAPPDATA%\PowerTamer\build-cache\repo.git`, created and synced **lazily only when a
       build needs it**) plus shared Cargo registry/git and pnpm caches;
    2. **Intermediate target cache:** short serialized `CARGO_TARGET_DIR` paths avoiding Windows
       path-length issues and accelerating incremental rebuilds under an exclusive per-target-dir
       build lock;
    3. **Runnable staged packages:** immutable-intended output directories containing sibling
       `powertamer.exe` + `powertamer-ui.exe` in the **same parent directory**, plus a typed
       package manifest (`manifest.json`) binding relative sibling paths (rejecting `..`, rooted
       paths, or external paths), `size_bytes`, `sha256` digests, full commit/composition identity,
       canonical snapshot digest, build profile/channel, and declared supported mock profiles.
  - Bounded retention enforces maximum package count, archive/expanded size, and total disk budget,
    and acquires/respects per-directory locks so active builds, staging directories, and running
    preview executables are never pruned mid-flight.

---

### 3. Preview Manager (`#[cfg(powertamer_mock)]` + `developer_mode`, `#298`, `#299`)

#### Decoupled responsibilities and multi-source catalog (`#298`)

- **Clean architectural separation:** Source discovery, source retrieval/mirroring, and compilation
  are separate boundaries. GitHub is the initial remote provider behind a provider-agnostic
  discovery interface rather than hardcoded into Preview Manager state contracts or UI components.
- **No dependence on a pre-existing or fresh local git mirror:** Catalog discovery MUST function
  out of the box even when no local repository clone or `build-cache\repo.git` bare mirror exists.
- **Four unified catalog sources:** Under `developer_mode == true` on a real mock-capable core, the
  Preview Manager exposes one catalog aggregating:
  1. **Public remote repository over HTTPS (no mandatory auth):** Enumerates branches and PR refs
     and their remote `HEAD` commit SHAs via `git ls-remote` over HTTPS, avoiding GitHub's 60
     requests/hour unauthenticated REST API quota. Optional on-demand PR metadata enrichment (title,
     head repository check, status) uses **WinHTTP** over OS-verified `>= TLS 1.2` with
     conditional requests (`ETag` / `If-None-Match`). *Rate-limit reality:* GitHub only guarantees
     that `304 Not Modified` responses are exempt from rate limits on **authenticated** requests;
     unauthenticated discovery MUST handle `403`/`429` limits gracefully with cached metadata and
     clear localized status rather than requiring stored tokens or blocking local sources.
  2. **Build Manager's local bare mirror** (when present from prior builds, never required for
     discovery).
  3. **Registered local repositories and worktrees** (user-registered workspace paths, supporting
     branches and dirty states).
  4. **Local build cache and externally staged `local-previews\<id>\` packages** (including
     worktree outputs staged by agents or external `pt-build` invocations).
- **Explicit four-state revision separation:** Every catalog item and UI view clearly separates:
  1. **Remote `HEAD`** (latest remote SHA if online discovery succeeded),
  2. **Locally available revision** (commit/dirty state present in local mirror or registered
     worktree),
  3. **Last compiled revision** (matching multi-key staged package available for launch), and
  4. **Currently running mock instance(s)** (live pipe tag, profile, directory, and running build
     commit/digest).
- **Offline mode:** When offline or remote-rate-limited, already-available local repositories,
  local mirror commits, and cached/externally staged packages remain discoverable, buildable (where
  sources exist locally), and launchable.

#### Explicit human trigger, deferred CI artifacts, and build orchestration (`#299`)

- **Never auto-compile or auto-launch:** Remote `HEAD` updates are surfaced in the catalog UI so
  the owner sees that a PR or branch moved ahead of the last compiled build, and NEVER trigger
  automatic compilation or automatic process launch.
- **Local compilation as primary preview mechanism; CI binary artifact download deferred:** On-demand
  local compilation via `tools/pt-build` is the primary preview mechanism. Downloading pre-built
  GitHub Actions PR CI artifacts is **explicitly deferred** to a separate future decision (avoiding
  GitHub Actions API auth requirements, non-`release-assets` CDN redirects, and PR workflow
  attestation constraints under [ADR 0009 §2](0009-releases-channels-updater.md#branch-and-release-rules)
  where `id-token: write`, `attestations: write`, and signing keys are never granted to PR
  workflows).
- **In-app compilation orchestration:**
  - The real core spawns `tools/pt-build` strictly **unelevated** on demand (never through
    [ADR 0007](0007-elevated-helper.md)'s elevated helper).
  - Structured build phases (`snapshotting`, `awaiting_approval`, `fetching`, `compiling_core`,
    `compiling_ui`, `staging`, `ready`, `cancelled`, `failed`), bounded log output, and typed error
    codes stream over the named pipe to `powertamer-ui`.
  - Users can cancel an active build cleanly (terminating the `pt-build` process tree and releasing
    build locks).
  - **Lifecycle coordination with resident core:** Entering `updating_draining` or shutdown closes
    new build/launch admission and cancels or drains active preview builds within teardown bounds so
    preview compilation never delays real-core P0 recovery or resident updater transitions.
  - **Side-by-side comparison:** Users may run and switch between multiple distinct isolated mock
    previews simultaneously (for example, comparing two PRs or a PR against a local baseline), each
    bound to its own deterministic mock pipe tag and WebView2 user-data profile.

---

### 4. Honest cooperative trust model, anti-TOCTOU admission, and mock-only execution

#### Honest cooperative trust boundary

- **Ordinary user privileges & cooperative isolation:** Both compilation (`build.rs`, Cargo
  proc-macros, `pnpm` lifecycle scripts, `vite.config.ts`) and preview execution run with the
  interactive user's ordinary privileges — **never** through `powertamer-elevated.exe`.
  **Mock isolation ([ADR 0018](0018-isolated-mock-instance.md),
  [ADR 0022](0022-mock-profiles.md)) prevents real hardware, power-plan, DDC/CI, journal, and
  config side effects only for conforming builds. Unreviewed executables or build scripts can ignore
  `--mock`, invoke Win32 APIs directly, read or modify user files, or spawn arbitrary processes.**
  Stronger containment for untrusted code, if ever required, needs a separately qualified OS
  sandbox or VM.
- **Upstream-only gate & untrusted code refusal:** Do not execute untrusted binaries or
  unreviewed code. Remote PR discovery and in-app remote compilation refuse external fork PRs
  (`head.repo != "Aristotelesqc/PowerTamer"`). External contributions can still be checked out,
  manually reviewed, and built locally with explicit per-build owner approval.
- **Smart App Control / SmartScreen reality:** Locally compiled unsigned binaries remain subject
  to Windows 11 Smart App Control / SmartScreen policies on the host machine; if blocked by OS
  policy, the core surfaces an actionable localized error rather than bypassing OS checks.

#### Two-stage explicit owner consent & anti-TOCTOU admission sequence

Every build and preview launch passes through a fail-closed, two-stage approval and revalidation
pipeline:

```text
select source (branch / upstream PR / SHA / worktree / composition) + profile
  -> enforce upstream-only filter for remote PRs (reject head.repo != Aristotelesqc/PowerTamer)
  -> materialize sealed snapshot (exclude build/deps, reject symlinks/reparse/ADS/traversal/case-folds)
  -> compute canonical content digest over sealed snapshot
  -> [Gate 1: Owner Build Approval] show exact source, full SHA(s)/composition, & canonical digest
  -> revalidate sealed snapshot digest immediately before compile -> run unelevated pt-build
  -> stage sibling powertamer.exe + powertamer-ui.exe + typed manifest (bounded sizes & digests)
  -> [Gate 2: Owner Launch Approval] show exact source/commit/digest + explicit profile
  -> acquire per-directory launch/cleanup exclusion lock -> revalidate sibling path, reparse/ADS, & SHA-256
  -> spawn unelevated isolated mock pair -> verify Hello/Welcome handshake & build identity -> fail closed
```

- **No silent approval inheritance:** `developer_mode == true` unlocks the Preview Manager UI, not
  blanket automatic approval. Both compiling new/updated sources and launching a staged package
  require explicit user action referencing the exact source, full commit/composition identity,
  canonical digest, and mock profile.

#### Strict mock-only execution, sibling invariant, and collision handling

Preserving [ADR 0018](0018-isolated-mock-instance.md#decision),
[ADR 0022](0022-mock-profiles.md#decision), and
[ADR 0028 §5](0028-in-app-mock-launcher.md#5-full-isolation-preserved):

- **Mock-only spawn arguments:** The real core spawns **only** isolated mock pairs — never a real
  core (`welcome.mode == "real"`):
  - `<preview-dir>\powertamer.exe --mock --mock-pipe=<preview-tag> --mock-profile=<profile> --tray`
  - `<preview-dir>\powertamer-ui.exe --mock-pipe=<preview-tag> --mock-profile=<profile>`
- **Same-parent-directory sibling invariant & path hygiene:** Both `pt-build` cache packages and
  externally staged `%LOCALAPPDATA%\PowerTamer\local-previews\<id>\` packages MUST place
  `powertamer.exe` and `powertamer-ui.exe` as direct siblings inside the **same parent directory**
  (preserving [ADR 0018 §1](0018-isolated-mock-instance.md#1-isolated-mock-named-pipe-namespace)'s
  sibling peer check). Manifests referencing `..`, rooted paths, external paths, ADS, or
  symlinks/reparse points resolving outside `<preview-dir>` are rejected before spawn.
- **Deterministic tags and explicit profile:**
  - Tags match `[a-z0-9_-]{1,32}`: e.g., `pr-<number>` (or `preview-<short_key>` for branch/SHA/
    multi-PR comparisons) and `local-<id>` (`<id>` matching `[a-z0-9_-]{1,26}`).
  - The user selects `conformance` or `exploratory` explicitly, constrained to profiles declared in
    the package's verified manifest with no silent fallback.
- **Serialized per-(session, tag) peer verification and collision handling:**
  - Launch admission serializes per `(Windows session, preview-tag)`.
  - An active target on `\\.\pipe\PowerTamer.Mock.v1.s<session_id>.<preview-tag>` counts as
    matching **only** after a verified `Hello`/`Welcome` handshake confirms the current session,
    `welcome.mode == "mock"`, the requested `mock_profile`, that the server process resolves to
    `<preview-dir>\powertamer.exe`, **and** that the running server's build commit / manifest
    digest matches the staged package (preventing stale-hit collisions when `local-previews\<id>\`
    is restaged in place).
  - Never fall back to `PowerTamer.Core.v1.s<session_id>`, `dev-conformance`/`dev-exploratory`, or
    `%LOCALAPPDATA%\PowerTamer\bin\`.
  - Matching directory + profile + commit/digest focuses or reopens the existing window; mismatched
    commit/digest or profile fails closed with a localized busy/mismatch notice (requiring explicit
    closure of the older instance before relaunching).
- **Zero real side effects (for conforming builds) & visual identity:** Keeps the purple filled-cube
  icon and "Simulated data" banner ([ADR 0018 §4](0018-isolated-mock-instance.md#4-distinct-visual-identity)),
  localized profile identity ([ADR 0022 §2](0022-mock-profiles.md#2-launch-identity-and-fail-closed-profile-validation)),
  and WebView2 storage scoped strictly to `(session, preview-tag, profile)`.
- **Separation from `bin\`, `update.lock`, and breakaway lifetime:** Preview packages and
  `build-cache\` live strictly outside `%LOCALAPPDATA%\PowerTamer\bin\`. Running previews do **not**
  acquire or hold `update.lock` ([ADR 0009 §3](0009-releases-channels-updater.md#safe-windows-binary-swap-and-startup-rollback-adr-0004-adr-0005)),
  so active previews never block real-core updates or `.prev` swaps. Breakaway process flags
  (`DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB`) and denied-breakaway
  fallback/disclosure follow [ADR 0028 §5](0028-in-app-mock-launcher.md#5-full-isolation-preserved).

---

### 5. Installation Manager — Dual-mode `install.ps1` and `local` -> signed transition (`#300`, `#57`)

- **Preservation of [ADR 0009](0009-releases-channels-updater.md) and
  [ADR 0025](0025-update-modes-pinning-downgrade.md) for the real resident core:**
  `%LOCALAPPDATA%\PowerTamer\bin\` continues to update strictly through signed `Stable` and `Dev`
  manifests (and explicit confirmed downgrades or `.prev` reverts among retained signed builds).
  Automatic background updates remain **off** on `local` and `pr` builds.
- **Permanent dual-mode `install.ps1` (no duplication with `#57`):**
  1. **Default mode (official signed release install):** Once `#57` activates signed official
     releases, `install.ps1` fetches and verifies official Minisign-signed packages (`stable.json` /
     `dev.json` + `.minisig` + `SHA-256` + `files[]`) without requiring MSVC, Rust, Node, or admin
     elevation, installs into `%LOCALAPPDATA%\PowerTamer\bin\`, sets up per-user autostart/shortcuts
     if requested, and runs smoke verification. *(Until official releases are published under
     [ADR 0021 §3](0021-dev-before-first-release.md#3-no-publication-until-the-owner-activates-it),
     default mode fails closed with a clear message pointing to `-FromSource`.)*
  2. **Permanent `-FromSource` mode:** Detects and guides build prerequisites (Git, Rust, Node.js,
     pnpm, MSVC/Windows SDK), delegates compilation to `tools/pt-build`, verifies the resulting
     manifest and digests, and installs the matched real-capable build into
     `%LOCALAPPDATA%\PowerTamer\bin\` (`channel = local`, matching
     [ADR 0021 §2](0021-dev-before-first-release.md#2-versions-and-build-identity-before-publication)).
     `-FromSource` remains **permanently supported** even after a future Authenticode installer
     ships.
- **Explicit user-confirmed transition from `local` to an official signed channel (`Stable` / `Dev`):**
  - While automatic update checks and automatic applies stay disabled on `local` builds, once
    official signed channels exist (`#57`), a user running an installed `local` build in
    `%LOCALAPPDATA%\PowerTamer\bin\` may initiate an **explicit, user-confirmed transition** onto
    the official `Stable` or `Dev` channel (with `Dev` still gated on `developer_mode == true` per
    [ADR 0027](0027-developer-mode-gates-channel-switching.md)).
  - This narrow exception waives only the `non_release_build` / running-version comparison for that
    user-confirmed migration, displaying the target channel, `version`, `label`, and
    `published_at_utc`. It NEVER waives Minisign signature verification against compiled-in
    `[active_key, next_key]`, channel/`arch` checks, `size_bytes` + `SHA-256` + `files[]`
    completeness, `schema_ceilings` against local config/journals, exclusive `update.lock`,
    `updating_draining`, peer-session checks, hard safety gates, or `.prev` backup and startup
    rollback.
- **Deferred / non-priority:** Automatic source-compiled updates of the real resident core remain
  explicitly deferred and non-priority.

## Rejected alternatives

- **Hot-swapping the real resident core (`bin\`) to a PR branch or arbitrary commit.** Violates
  [ADR 0009](0009-releases-channels-updater.md) and
  [ADR 0025](0025-update-modes-pinning-downgrade.md), exposes hardware, DDC/CI, and journals to
  unreviewed code, and risks breaking the resident recovery baseline.
- **Treating `--mock` or GitHub commit provenance as an OS security sandbox, or auto-building/running
  external fork PRs.** Runs unreviewed code with the interactive user's privileges; cooperative mock
  isolation protects real state only for conforming code.
- **Keying the build cache by commit `SHA-40` alone.** Fails to distinguish dirty worktree edits,
  multi-PR compositions, Cargo profiles, Rust toolchains, or feature flags.
- **Running `pt-build` as a permanent background daemon or via `powertamer-elevated.exe`.** Adds
  unnecessary background resource overhead and violates the principle of least privilege
  ([ADR 0007](0007-elevated-helper.md)).
- **Requiring a pre-existing local git clone/mirror for catalog discovery, or auto-compiling remote
  HEAD updates.** Breaks out-of-the-box discovery in installed builds and wastes CPU/disk or
  compiles unreviewed upstream pushes without explicit user consent.
- **Making GitHub Actions PR CI binary downloads the primary preview path now.** Deferred due to
  PR workflow attestation limits ([ADR 0009 §2](0009-releases-channels-updater.md#branch-and-release-rules)),
  Actions artifact API authentication, and non-release CDN redirects.
- **Fetching, building, or spawning previews from `powertamer-ui.exe`, or holding `update.lock` on
  preview caches.** Violates [ADR 0001](0001-ui-stack.md),
  [ADR 0006](0006-contracts-protocol-mock.md), and
  [ADR 0028 §4](0028-in-app-mock-launcher.md#4-core-owned-launch-and-thin-ui-boundary), and would
  needlessly block real-core updates.

## Consequences

- **Alignment on acceptance:** Because this ADR is `proposed`, alignment edits to earlier accepted
  ADRs are deferred until acceptance per [AGENTS.md](../../AGENTS.md#sources-of-truth). Upon
  acceptance, add dated `Extended by` notes to
  [ADR 0018](0018-isolated-mock-instance.md), [ADR 0022](0022-mock-profiles.md),
  [ADR 0027](0027-developer-mode-gates-channel-switching.md), and
  [ADR 0028](0028-in-app-mock-launcher.md), and narrow `Amended by` notes to
  [ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater) and
  [ADR 0021 §2](0021-dev-before-first-release.md#2-versions-and-build-identity-before-publication)
  covering only the explicit `local` -> signed channel transition.
- **Implementation slices:**
  - `#297`: `tools/pt-build` CLI, `[profile.preview]` + experimental compile-time/disk benchmark vs
    `[profile.release]`, sealed anti-TOCTOU snapshots, lazy `repo.git` mirror, short serialized
    `CARGO_TARGET_DIR`, multi-key bounded cache, and typed package manifests.
  - `#298`: `#[cfg(powertamer_mock)]` Preview Manager multi-source discovery (`git ls-remote`,
    conditional WinHTTP PR metadata, local mirror, registered worktrees, cached/`local-previews\`),
    four-state revision contract, offline mode, and isolated mock launcher/comparison.
  - `#299`: In-app `pt-build` orchestration, two-stage explicit owner approval gates, progress/log
    streaming, cancellation, `updating_draining`/shutdown fencing, and matched EN/FR Fluent keys.
  - `#300`: Permanent dual-mode `install.ps1` (`#57` signed default + `-FromSource`) and explicit
    `local` -> signed channel migration preserving all ADR 0009 §3 / ADR 0025 safety gates.

## Claims to verify at implementation

- **Compile-time `stable` exclusion:** Inspect assembled `stable` core, Tauri host, and frontend
  bundles to confirm zero preview discovery, `pt-build` invocation, cache paths, IPC descriptors,
  UI controls, or catalog keys exist, even when `developer_mode == true`.
- **`developer_mode_off` & mock-mode gates:** On mock-capable real builds (`local`, `pr`, `dev`),
  verify preview controls stay hidden when `developer_mode == false` and direct preview IPC
  requests return `unavailable_reason: developer_mode_off`. Verify `welcome.mode == "mock"` never
  exposes or executes the Preview Manager.
- **Thin-UI boundary:** Verify `powertamer-ui.exe` performs zero network requests, zero git/cache
  filesystem scans, and zero child spawns (`pt-build` or `powertamer.exe`).
- **Anti-TOCTOU snapshot sealing & multi-key cache (`#297`):** Verify canonical digest invariance;
  verify exclusion of `target/`/`node_modules/`/`.git/`; verify rejection of symlinks, junctions,
  reparse points, ADS, `..`, rooted paths, and case-folded duplicate paths; verify pre-build and
  pre-spawn revalidation detects post-approval tampering; and verify multi-key cache misses on
  dirty edits, profile changes, toolchain changes, feature flag changes, and multi-PR compositions.
- **Experimental `[profile.preview]` measurements (`#297`):** Record measured Windows compile time
  and disk footprint comparing `[profile.preview]` vs `[profile.release]` before claiming speedups.
- **Multi-source catalog, offline mode & explicit triggers (`#298`, `#299`):** Verify discovery
  functions with zero pre-existing local mirror (`git ls-remote` outside REST 60 req/hr quota);
  verify graceful handling of unauthenticated REST rate limits (`403`/`429`) and conditional
  requests; verify offline catalog operation for local worktrees and cached packages; and verify
  remote `HEAD` changes never trigger automatic compilation or launch.
- **Honest trust & approval gates (`#299`):** Verify unapproved builds/launches fail closed; verify
  external fork PRs (`head.repo != "Aristotelesqc/PowerTamer"`) are rejected from remote build and
  launch; and verify neither `pt-build` nor previews ever invoke `powertamer-elevated.exe`.
  Verify conforming previews mutate zero real hardware, power plans, DDC/CI, journals, config,
  registry, or autostart (without claiming containment of malicious non-conforming binaries).
- **Build lifecycle & bounded caches:** Verify clean build cancellation releases locks; verify
  `updating_draining` and core shutdown fence new builds; verify archive/expanded/file-count/disk
  limits fail closed; and verify retention/cleanup never deletes actively building or running
  directories.
- **Sibling invariant, peer verification & collision handling:** Verify manifests pointing outside
  `<preview-dir>` or lacking direct sibling `powertamer.exe` + `powertamer-ui.exe` fail closed;
  verify `pr-<n>` / `local-<id>` collision checks reject stale-commit or different-profile running
  instances (including in-place `local-previews\<id>\` restages) with zero fallback to the real
  pipe or `bin\`.
- **`update.lock` independence & breakaway behavior:** Verify running previews do not hold
  `update.lock`, real-core updates succeed while breakaway-capable previews remain open, and
  denied-breakaway environments bound and disclose preview lifetime.
- **Dual-mode `install.ps1` & `local` -> signed transition (`#300`):** Verify `-FromSource`
  delegates to `pt-build` and installs `channel = local` with auto-updates off; verify default mode
  enforces Minisign once `#57` ships (and fails closed before publication); and verify explicit
  `local` -> `Stable`/`Dev` migration enforces full ADR 0009 §3 signatures, `schema_ceilings`,
  `update.lock`, hard safety gates, and `.prev` rollback.
