# ADR 0029: Build manager, multi-source mock preview launcher, and dual-mode installation

- Status: accepted
- Date: 2026-12-16
- Accepted: 2026-12-16
- Extends: [ADR 0018](0018-isolated-mock-instance.md#decision) (§§1–6, isolated mock
  namespace, handshake, visual identity, build gate, and side-effect boundary),
  [ADR 0022](0022-mock-profiles.md#decision) (§§1–3, mock profiles and fail-closed validation),
  [ADR 0027](0027-developer-mode-gates-channel-switching.md) (developer mode gate), and
  [ADR 0028](0028-in-app-mock-launcher.md#decision) (§§1–5, in-app mock launcher)
- Amends (narrow): [ADR 0009](0009-releases-channels-updater.md#3-signed-native-auto-updater)
  §3 and [ADR 0021](0021-dev-before-first-release.md#2-versions-and-build-identity-before-publication)
  §2 solely to permit an explicit, user-confirmed transition of an installed `local` build onto an
  official signed `Stable` or `Dev` channel under full ADR 0009 §3 verification and safety gates
- Builds on: [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md),
  [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0007](0007-elevated-helper.md),
  [ADR 0009](0009-releases-channels-updater.md), [ADR 0010](0010-message-catalogs.md),
  [ADR 0021](0021-dev-before-first-release.md), [ADR 0023](0023-main-application-interface.md),
  [ADR 0025](0025-update-modes-pinning-downgrade.md)
- Issues: #180, #226, #57, #297, #298, #299, #300

*Amended by [ADR 0034](0034-update-in-installer-folder.md) (2026-12-18): wherever this ADR names
`%LOCALAPPDATA%\PowerTamer\bin\` as the installed real core's folder (§5, and §§3–4 where they
keep previews and `build-cache\` outside it), it means the folder the per-user installer records as
`InstallLocation` (`%LOCALAPPDATA%\PowerTamer\` by default). `install.ps1` installs there with the
same uninstall entry and a working uninstaller, or its builds are not installed builds for the
updater.
`build-cache\` and preview packages may be subfolders of that folder; the swap never touches them
and the installed program never loads code from them. Every other rule stands.*

*Amended by [ADR 0044](0044-source-install-through-core.md#decision) (2026-12-24), for `-FromSource`
over an installed core only. In §1, the core updater gates are no longer unchanged: the core itself
installs the source package, on a person's request. In §5, that install is the replacement path; the
commit must already be merged into `dev` or `main`, which also bars an edited tree and a
composition; `developer_mode` must be on; a live `Remote-stream lease` or an open installed mock
stops it when the core answers. One approval, shown after sealing and before any candidate code
runs, covers both the build (§4, Gate 1) and the replacement (§5), bound to the commit, the source
digest, the recipe and the installed build. When the clean stop fails, the installer's ordered steps
apply (ADR 0035 §5), which can end the core before its monitors are restored; the recovery records
are kept. The trusted `pt-build`, the exclusive `update.lock`, the `schema_ceilings` checks, `.prev`
and the startup rollback of §5 stand. The two approvals of a preview, the first `-FromSource`
install, the default signed mode and the `local` to signed transition do not change, and automatic
updates stay off on `local`.*

*Partially superseded by [ADR 0047](0047-background-source-preparation.md#2-revocable-preparation-consent-vs-explicit-installation-confirmation) §§2–3
(2026-12-27), for opt-in background preparation of merged upstream `dev` commits only: §3's "Never
auto-compile" and its draining of builds on a normal quit, §2 step 5 and §4 (Gate 1 and "No silent
approval inheritance"), the approval of each build. One revocable consent, off by default, covers
those builds. Nothing is ever installed without a separate explicit approval. Previews keep their
two approvals, their mock-only launch and their fencing.*

*Amended by [ADR 0047](0047-background-source-preparation.md#1-bundled-pt-buildexe-and-windows-safe-managed-internal-git-mirror) §§1–2
(2026-12-27): in §§2, 4 and 5, `pt-build.exe` may also come bundled in the install folder of a
`local` or `dev` build. It then uses a bare Git mirror that PowerTamer manages under `build-cache\`,
with the Git isolation of ADR 0047 §1, and `General -> Updates` may prepare a source update in
advance or by hand. The sealed snapshot with zero candidate code executed, the trusted origin of
`pt-build`, ordinary user privileges, the refusal of arbitrary pull requests in the real core,
`install.ps1 -FromSource`, and automatic updates off on `local` all stand.*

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
- **Trusted `pt-build` / bootstrap provisioning and selection:** Both `install.ps1 -FromSource` and
  the real core's Preview Manager MUST resolve and invoke `pt-build` / bootstrap strictly from the
  **trusted installed binary/release** (alongside the trusted host/installer) or an **explicitly
  verified installer/repository path** — **NEVER** an executable, wrapper, or build script supplied
  by an unapproved candidate checkout or resolved from its `PATH` or relative working directory.
- **Anti-TOCTOU snapshot sealing (`prepare -> approve -> compile`):**
  1. **`prepare` (strictly without executing candidate code):** Before asking for interactive build
     approval or invoking Cargo/Node/Vite, trusted `pt-build` materializes a **sealed source
     snapshot** of the exact resolved tree (including dirty edits or composed PR patches) inside a
     controlled build staging directory. Snapshot preparation runs **zero candidate code** (no
     `build.rs`, Cargo proc-macros, `pnpm` scripts, `vite.config.ts`, or candidate scripts).
  2. Snapshot materialization strictly excludes `target/`, `node_modules/`, `.git/`, and build
     caches, rejects symlinks, junctions, Windows reparse points, Alternate Data Streams (ADS),
     rooted/`..` paths, and case-folded duplicate paths, and verifies bounded file count and total
     byte limits. Dirty and multi-PR composed snapshots MUST include all actual required inputs,
     including any required generated assets, or fail explicitly rather than silently omitting
     inputs.
  3. **Reconciling `.git/` exclusion with embedded build identity:** Because `.git/` is excluded from
     the sealed snapshot, the build MUST NOT read `.git/` inside the snapshot (which would silently
     lose or misreport commit/dirty metadata). Instead, trusted `pt-build` resolves the build
     identity (commit `SHA-40`, channel, dirty/composition metadata) during input resolution and
     passes that **trusted resolved identity explicitly into the build** (and records it in the
     build-input descriptor and manifest), failing closed if required identity inputs are absent.
  4. `pt-build` computes a deterministic **canonical content digest** (`SHA-256` over sorted
     normalized relative paths, entry metadata, and file contents) of that sealed snapshot.
  5. **`approve` -> `compile`:** Only after explicit owner approval covering the exact source,
     sealed snapshot digest, and build recipe/inputs does `pt-build` revalidate the sealed snapshot
     digest immediately before invoking Cargo/pnpm/Vite — never compiling directly against a live
     mutable developer worktree that could change mid-build.
  6. *Honest same-user threat note:* Because snapshot and cache directories reside in per-user
     writable storage under `%LOCALAPPDATA%\PowerTamer\`, another process running under the **same**
     Windows user account can technically tamper with files on disk. Revalidating the sealed
     snapshot before compile and revalidating staged executables immediately before spawn under
     serialized per-directory locks closes ordinary race windows and detects tampering, without
     claiming kernel-enforced Mandatory Access Control against same-user malware.
- **Multi-key bounded cache covering core + UI (never `SHA-40` alone):**
  - Cache keys MUST NOT rely on commit `SHA-40` alone, which cannot distinguish dirty worktrees,
    multi-PR compositions, Cargo profiles, toolchains, UI build inputs, or feature flags.
  - Runnable package cache identity uses a **canonical build-input descriptor** covering both core
    and UI effective inputs:
    - `canonical_source_or_composition_digest` and `dirty_digest`;
    - `target_triple` / architecture;
    - `cargo_profile`, `rust_toolchain` (Rust/Cargo version), and `cargo_features`;
    - `node_pnpm_versions` (Node.js and pnpm versions);
    - `msvc_windows_sdk_toolchain` (MSVC and Windows SDK versions);
    - `build_recipe_version` (explicit build recipe / `pt-build` recipe version);
    - `relevant_build_flags_env` (effective build flags, explicit trusted build identity inputs,
      and relevant environment variables);
    - `lockfiles` (`Cargo.lock`, `pnpm-lock.yaml`, and any other effective build inputs not already
      covered by the sealed source digest).
    Short hashes (`sha7`) are used **only** for human display labels, never as cache keys or
    security identities.
  - **No bit-for-bit reproducibility claim:** Recording and keying on the canonical build-input
    descriptor avoids false cache hits across mismatched toolchains or flags, without claiming
    bit-for-bit deterministic binary outputs; **cached output integrity** (`SHA-256` verification of
    staged binaries) is a separate property from input identity.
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
       canonical snapshot digest, **all resolved canonical build inputs** (target triple, Rust/Node/
       pnpm/MSVC/Windows SDK versions, recipe version, profile, features, flags, lockfile digests),
       build profile/channel, and declared supported mock profiles. Local `manifest.json` hashes
       establish **file integrity only, never publisher authentication**.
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
  1. **Public remote repository over HTTPS (no implicit/mandatory auth):** Enumerates branches and
     PR refs and their remote `HEAD` commit SHAs via `git ls-remote` over HTTPS, avoiding GitHub's
     60 requests/hour unauthenticated REST API quota and working even when local mirrors are
     missing or stale. Because `git ls-remote` does **not** establish `head.repo` ownership,
     discovery may surface a PR ref with `provenance: unknown`; remote build admission still fails
     closed until **both** upstream `head.repo == "Aristotelesqc/PowerTamer"` **AND** the exact
     selected `SHA-40` are verified together (§4). Optional on-demand PR metadata enrichment (title,
     `head.repo` + `head.sha` ownership check, status) uses **WinHTTP** over OS-verified `>= TLS 1.2`
     with conditional requests (`ETag` / `If-None-Match`). *Rate-limit reality:* GitHub only
     guarantees that `304 Not Modified` responses are exempt from rate limits on **authenticated**
     requests; unauthenticated discovery MUST handle `403`/`429` limits gracefully with explicit
     `rate_limited` / `offline` states and cached metadata rather than requiring stored tokens or
     blocking local sources.
  2. **Build Manager's local bare mirror** (when present from prior builds, never required for
     discovery).
  3. **Registered local repositories and worktrees** (user-registered workspace paths, supporting
     branches and dirty states).
  4. **Local build cache and externally staged `local-previews\<id>\` packages** (including
     worktree outputs staged by agents or external `pt-build` invocations).
- **Explicit four-state revision separation:** Every catalog item and UI view clearly separates:
  1. **Remote `HEAD`** (latest remote SHA if online discovery succeeded, with explicit provenance
     state such as `upstream`, `external_fork`, or `unknown`),
  2. **Locally available revision** (commit/dirty state present in local mirror or registered
     worktree),
  3. **Last compiled revision** (matching multi-key staged package available for launch), and
  4. **Currently running mock instance(s)** (live pipe tag, profile, directory, and running build
     commit/digest).
- **Offline and rate-limited mode:** When `offline` or `rate_limited`, already-available local
  repositories, local mirror commits, and cached/externally staged packages remain discoverable and
  launchable. **Offline compilation remains strictly conditional on all required dependencies and
  tools (Cargo crates, pnpm packages, Rust/Node/MSVC/Windows SDK toolchains) already being cached
  and available locally**, failing closed with an actionable localized error when any required input
  is unavailable offline.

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
- **In-app compilation orchestration (`prepare -> approve -> compile`):**
  - The real core invokes trusted `tools/pt-build` strictly **unelevated** on demand (never
    through [ADR 0007](0007-elevated-helper.md)'s elevated helper, and never executing a `pt-build`
    binary or build script supplied by an unapproved candidate checkout or its `PATH`).
  - Discovery and snapshot preparation (`prepare`) may precede Gate 1 consent strictly without
    executing any candidate code; compilation (`compile`) runs only after explicit owner approval of
    the exact snapshot, `SHA-40`/composition, and build recipe (`approve`).
  - If a PR's remote `HEAD` moves after metadata verification or after user approval, the core
    retains the **exact approved `SHA-40`** (or fails closed if unavailable) and NEVER silently
    fetches or builds the moved new `HEAD`.
  - Structured build phases (`snapshotting`, `awaiting_approval`, `fetching`, `compiling_core`,
    `compiling_ui`, `staging`, `ready`, `cancelled`, `failed`), bounded log output, and typed error
    codes stream over the named pipe to `powertamer-ui`.
  - Users can cancel an active build cleanly (terminating the `pt-build` process tree and releasing
    build locks).
  - **Lifecycle coordination with resident core:** Entering `updating_draining` or shutdown closes
    new build/launch admission and cancels or drains active preview builds within teardown bounds so
    preview compilation never delays real-core P0 recovery or resident updater transitions.
  - **Side-by-side comparison:** Users may run and switch between multiple distinct isolated mock
    previews simultaneously (including comparing two revisions or profiles of the **same PR**
    side-by-side for RenderRail before/after workflows, two PRs, or a PR against a local baseline),
    each bound to its own identity-derived mock pipe tag and WebView2 user-data profile.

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
  unreviewed code. Although public `git ls-remote` discovery may list PR refs with
  `provenance: unknown`, remote PR build admission **fails closed** until **both** upstream
  `head.repo == "Aristotelesqc/PowerTamer"` **AND** the exact selected `SHA-40` are verified
  together in the same check (rejecting `unknown`, external forks, and any `head` movement between
  metadata check and fetch). A cached `upstream` provenance flag from an earlier `SHA-40` is NEVER
  reused to authorize a newer `SHA-40`. External contributions can still be checked out, manually
  reviewed, and built locally with explicit per-build owner approval.
- **Smart App Control / SmartScreen reality:** Locally compiled unsigned binaries remain subject
  to Windows 11 Smart App Control / SmartScreen policies on the host machine; if blocked by OS
  policy, the core surfaces an actionable localized error rather than bypassing OS checks.

#### Two-stage explicit owner consent & anti-TOCTOU admission sequence

Every build and preview launch passes through a fail-closed, two-stage approval and revalidation
pipeline (`prepare -> approve -> compile` followed by `approve -> revalidate -> launch`):

```text
select source (branch / upstream PR / SHA / worktree / composition) + profile
  -> for remote PRs: verify BOTH head.repo == "Aristotelesqc/PowerTamer" AND exact selected SHA-40 together (fail closed on unknown/fork/HEAD drift; never reuse cached provenance from an earlier SHA)
  -> [prepare] trusted pt-build seals snapshot (zero candidate code executed; exclude build/deps/.git; pass trusted build identity explicitly; require actual generated inputs/assets or fail; reject symlinks/reparse/ADS/traversal/case-folds)
  -> compute canonical content digest & canonical build-input descriptor (core + UI)
  -> [Gate 1: approve] show exact source, full SHA(s)/composition, canonical digest, & resolved build recipe/inputs
  -> [compile] revalidate sealed snapshot digest immediately before compile -> run trusted unelevated pt-build
  -> stage sibling powertamer.exe + powertamer-ui.exe + typed manifest (bounded sizes, SHA-256 integrity [not publisher auth], & full resolved inputs)
  -> [Gate 2: Owner Launch Approval] show exact source/commit/digest + explicit profile
  -> acquire per-directory launch/cleanup exclusion lock -> revalidate sibling path, reparse/ADS, & SHA-256
  -> spawn unelevated isolated mock pair -> verify Hello/Welcome handshake & build identity -> fail closed
```

- **No silent approval inheritance:** `developer_mode == true` unlocks the Preview Manager UI, not
  blanket automatic approval. Both compiling new/updated sources and launching a staged package
  require explicit user action referencing the exact source, full commit/composition identity,
  canonical digest, build recipe/inputs, and mock profile. Exact approved `SHA-40` values are
  retained without silently advancing to newer remote `HEAD` commits.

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
- **Identity-derived tags within existing grammar and explicit profile:**
  - The [ADR 0018](0018-isolated-mock-instance.md#1-isolated-mock-named-pipe-namespace) pipe
    namespace grammar (`\\.\pipe\PowerTamer.Mock.v1.s<session_id>.<preview-tag>`, with
    `<preview-tag>` matching `[a-z0-9_-]{1,32}`) remains **unchanged**.
  - Rather than a single-slot `pr-<number>` tag that blocks comparing two revisions or profiles of
    the same PR, preview tags are derived from the **full package/build identity and profile** within
    the 32-character `[a-z0-9_-]{1,32}` limit: e.g., `pr-<number>-<digest_prefix>` (or
    `pv-<identity_prefix>` for branch/SHA/composition builds, and `local-<id>` for externally staged
    `local-previews\<id>\` packages with `<id>` matching `[a-z0-9_-]{1,26}`).
  - **Truncated prefix is display/routing only, never a trusted hash:** `<digest_prefix>` is a
    slot selector, never a security or equality proof. Distinct revisions or distinct profiles of the
    same PR receive distinct tags and can run side-by-side (supporting RenderRail before/after
    comparisons).
  - The user selects `conformance` or `exploratory` explicitly, constrained to profiles declared in
    the package's verified manifest with no silent fallback.
- **Serialized per-(session, tag) peer verification and collision handling:**
  - Launch admission serializes per `(Windows session, preview-tag)`.
  - An active target on `\\.\pipe\PowerTamer.Mock.v1.s<session_id>.<preview-tag>` counts as
    matching **only** after a verified `Hello`/`Welcome` handshake confirms the current session,
    `welcome.mode == "mock"`, the requested `mock_profile`, that the server process resolves to
    `<preview-dir>\powertamer.exe`, **and** that the running server's **full** package/build digest
    and profile match the staged package (both preventing stale-hit collisions on in-place
    `local-previews\<id>\` restages and preventing tag-prefix collisions from aliasing two distinct
    full digests).
  - Never fall back to `PowerTamer.Core.v1.s<session_id>`, `dev-conformance`/`dev-exploratory`, or
    `%LOCALAPPDATA%\PowerTamer\bin\`.
  - Matching directory + profile + full package/build digest focuses or reopens the existing window;
    any mismatch (different full digest on a prefix collision, restaged `local-<id>`, or different
    profile) **fails closed** with a localized busy/collision notice and **never aliases** a
    different full digest onto an existing running instance.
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
  2. **Permanent `-FromSource` mode (first install vs replacing an existing real core):** Detects
     and guides prerequisites (Git, Rust, Node.js, pnpm, MSVC/Windows SDK), delegates compilation
     to a **trusted** `tools/pt-build` (never from an unapproved candidate checkout or untrusted
     `PATH`), verifies the resulting manifest and SHA-256 digests (integrity only), and installs the
     matched real-capable build into `%LOCALAPPDATA%\PowerTamer\bin\` (`channel = local`,
     [ADR 0021 §2](0021-dev-before-first-release.md#2-versions-and-build-identity-before-publication),
     with automatic updates off). `-FromSource` remains **permanently supported** even after a
     future Authenticode installer ships.
     - **Common admission rules:** Both first install and replacement require **ordinary user
       privileges** (never elevation for builds), **trusted source selection**, and **explicit
       real-install admission** — an arbitrary PR is **never** promoted to the real resident core. A
       source build is **never** passed off as a signed release.
     - **First `-FromSource` install** (empty/uninstalled `bin\`): installs the verified `local`
       pair, configures optional per-user autostart/shortcuts if requested, and runs smoke
       verification.
     - **Replacing an existing real core via `-FromSource`** (`bin\` already holds an installed
       core): additionally requires **explicit user confirmation to replace the existing real core**,
       **safe shutdown and owned restoration** (no bypass of `updating_draining`,
       [ADR 0005](0005-mutation-journal.md), or [ADR 0016](0016-persistent-mutations.md) recovery),
       **exclusive install/swap coordination (`update.lock`)**, **`schema_ceilings` compatibility
       checks** against existing local config/journals, and **`.prev` backup and startup rollback
       preservation**.
- **Explicit user-confirmed transition from `local` to an official signed channel (`Stable` / `Dev`):**
  - While automatic update checks and automatic applies stay disabled on `local` builds, once
    official signed channels exist (`#57`), a user running an installed `local` build in
    `%LOCALAPPDATA%\PowerTamer\bin\` may initiate an **explicit, user-confirmed transition** onto
    the official `Stable` or `Dev` channel (with `Dev` still gated on `developer_mode == true` per
    [ADR 0027](0027-developer-mode-gates-channel-switching.md)).
  - There is **no blanket migration authorization** and **zero weakening** of
    [ADR 0009](0009-releases-channels-updater.md) or
    [ADR 0025](0025-update-modes-pinning-downgrade.md): this narrow exception waives only the
    `non_release_build` / running-version comparison for that single user-confirmed migration,
    displaying the target channel, `version`, `label`, and `published_at_utc`. It NEVER waives
    Minisign signature verification against compiled-in `[active_key, next_key]`, channel/`arch`
    checks, `size_bytes` + `SHA-256` + `files[]` completeness, `schema_ceilings` against local
    config/journals, exclusive `update.lock`, `updating_draining`, peer-session checks, hard safety
    gates, or `.prev` backup and startup rollback.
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

- **Alignment on acceptance (2026-12-16):** Dated `Extended by` notes were added to
  [ADR 0018](0018-isolated-mock-instance.md), [ADR 0022](0022-mock-profiles.md),
  [ADR 0027](0027-developer-mode-gates-channel-switching.md), and
  [ADR 0028](0028-in-app-mock-launcher.md), narrow `Amended by` notes were added to
  [ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater) and
  [ADR 0021 §2](0021-dev-before-first-release.md#2-versions-and-build-identity-before-publication)
  covering only the explicit `local` -> signed channel transition, and the
  [ADR index](README.md) and [decisions digest](DECISIONS.md) were updated.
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
- **Anti-TOCTOU snapshot sealing, `prepare -> approve -> compile` & complete core+UI cache (`#297`):**
  Verify canonical digest invariance; verify `prepare` executes zero candidate code (and `pt-build`
  cannot be resolved from an unapproved candidate checkout or its `PATH`); verify exclusion of
  `target/`/`node_modules/`/`.git/` with trusted build identity passed explicitly into the build
  (never silently lost); verify missing required generated assets in dirty/composed snapshots fail
  explicitly; verify rejection of symlinks, junctions, reparse points, ADS, `..`, rooted paths, and
  case-folded duplicate paths; verify pre-build and pre-spawn revalidation detects post-approval
  tampering; and verify canonical build-input cache misses on dirty edits, target triple, Cargo
  profile, Rust toolchain, Cargo features, Node/pnpm versions, MSVC/Windows SDK toolchain, build
  recipe version, relevant flags/env, lockfiles, and multi-PR compositions (recording all resolved
  inputs in `manifest.json` without claiming bit-for-bit reproducibility).
- **Experimental `[profile.preview]` measurements (`#297`):** Record measured Windows compile time
  and disk footprint comparing `[profile.preview]` vs `[profile.release]` before claiming speedups.
- **Multi-source catalog, offline mode, provenance & explicit triggers (`#298`, `#299`):** Verify
  discovery functions with zero pre-existing or stale local mirror (`git ls-remote` outside REST 60
  req/hr quota, with no implicit auth requirement); verify `unknown head.repo` refs may be listed
  with `provenance: unknown` while remote build admission fails closed until **both**
  `head.repo == "Aristotelesqc/PowerTamer"` and the exact selected `SHA-40` are verified together
  (never reusing a cached upstream flag from an earlier SHA); verify graceful handling of
  unauthenticated REST rate limits (`403`/`429`, explicit `rate_limited` state) and conditional
  requests; verify `head movement between metadata and fetch` fails closed; verify `exact old approved
  SHA retained without silently building new HEAD`; verify offline catalog operation and that offline
  compilation succeeds only when all required dependencies/tools are cached locally (failing closed
  otherwise); and verify remote `HEAD` changes never trigger automatic compilation or launch.
- **Honest trust & approval gates (`#299`):** Verify unapproved builds/launches fail closed; verify
  external fork PRs (`head.repo != "Aristotelesqc/PowerTamer"`) and `unknown` provenance PRs are
  rejected from remote build and launch; and verify neither `pt-build` nor previews ever invoke
  `powertamer-elevated.exe`. Verify conforming previews mutate zero real hardware, power plans,
  DDC/CI, journals, config, registry, or autostart (without claiming containment of malicious
  non-conforming binaries).
- **Build lifecycle & bounded caches:** Verify clean build cancellation releases locks; verify
  `updating_draining` and core shutdown fence new builds; verify archive/expanded/file-count/disk
  limits fail closed; and verify retention/cleanup never deletes actively building or running
  directories.
- **Sibling invariant, same-PR side-by-side comparison & collision handling:** Verify manifests
  pointing outside `<preview-dir>` or lacking direct sibling `powertamer.exe` + `powertamer-ui.exe`
  fail closed; verify distinct revisions or profiles of the same PR receive distinct identity-derived
  tags within `[a-z0-9_-]{1,32}` and coexist side-by-side; verify matching full package/build digest
  + profile focuses/reopens; and verify truncated `<digest-prefix>` collisions, stale-commit
  in-place `local-previews\<id>\` restages, and different-profile collisions fail closed without
  aliasing a different full digest or falling back to the real pipe or `bin\`.
- **`update.lock` independence & breakaway behavior:** Verify running previews do not hold
  `update.lock`, real-core updates succeed while breakaway-capable previews remain open, and
  denied-breakaway environments bound and disclose preview lifetime.
- **Dual-mode `install.ps1`, first vs replacement `-FromSource`, & `local` -> signed transition (`#300`):**
  Verify first `-FromSource` clean install delegates to trusted `pt-build` with ordinary privileges,
  never promotes an arbitrary PR to the real core, never passes off a source build as a signed
  release, and installs `channel = local` with auto-updates off; verify replacing an existing real
  core via `-FromSource` enforces explicit replacement confirmation, safe shutdown and owned
  restoration, exclusive `update.lock`, `schema_ceilings`, and `.prev` rollback; verify default mode
  enforces Minisign once `#57` ships (and fails closed before publication); and verify explicit
  `local` -> `Stable`/`Dev` migration enforces full ADR 0009 §3 / ADR 0025 signatures,
  `schema_ceilings`, `update.lock`, hard safety gates, and `.prev` rollback with zero blanket
  migration authorization.
