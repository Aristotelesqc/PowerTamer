# ADR 0029: In-app pull request and local preview launcher in isolated mock mode

- Status: proposed
- Date: 2026-12-14
- Extends: [ADR 0018](0018-isolated-mock-instance.md#decision) (§§1–6, isolated mock namespace,
  handshake, visual identity, build gate, and side-effect boundary),
  [ADR 0022](0022-mock-profiles.md#decision) (§§1–3, mock profiles and fail-closed validation),
  [ADR 0027](0027-developer-mode-gates-channel-switching.md) (developer mode gate), and
  [ADR 0028](0028-in-app-mock-launcher.md#decision) (§§1–5, in-app mock launcher)
- Builds on: [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md),
  [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0009](0009-releases-channels-updater.md),
  [ADR 0010](0010-message-catalogs.md), [ADR 0021](0021-dev-before-first-release.md),
  [ADR 0023](0023-main-application-interface.md), [ADR 0025](0025-update-modes-pinning-downgrade.md)
- Issues: #180, #226

## Context

[ADR 0028](0028-in-app-mock-launcher.md) lets developers and the owner launch isolated
`dev-conformance` and `dev-exploratory` mock instances from the running real application's tray or
`powertamer-ui`, using the installed build's sibling executables. While that removes manual
PowerShell scripts for testing the currently installed build, reviewing an open pull request or
testing a local worktree build still requires leaving the application, finding CI artifacts or
target outputs, and launching paired mock processes from a shell.

Under [ADR 0009](0009-releases-channels-updater.md) and
[ADR 0025](0025-update-modes-pinning-downgrade.md), the **real** resident core installed under
`%LOCALAPPDATA%\PowerTamer\bin\` updates strictly through signed `Stable` or `Dev` releases (and
explicit user-confirmed downgrades or reverts among retained signed builds). Because PowerTamer
writes to monitors, power plans, and system settings, switching the resident real core to arbitrary
branches or unmerged pull requests would compromise the trusted dogfood baseline and its hardware
and journal safety guarantees.

At the same time, reviewing UI workflows, contract behavior, and exploratory prototypes in an
isolated mock instance carries zero hardware or persistence risk under
[ADR 0018 §6](0018-isolated-mock-instance.md#6-mock-side-effect-boundary) and
[ADR 0022 §3](0022-mock-profiles.md#3-isolated-exploration-adapter). A developer-mode preview
launcher inside the real application can let the owner and contributors preview both upstream
pull-request CI builds and staged local worktree builds side by side with the resident real core,
provided that:

1. The real installed binary's update rules ([ADR 0009](0009-releases-channels-updater.md),
   [ADR 0025](0025-update-modes-pinning-downgrade.md)) remain completely unchanged.
2. Ordinary `Stable` builds compile the preview launcher completely out.
3. `powertamer-ui.exe` remains strictly offline and thin
   ([ADR 0001](0001-ui-stack.md), [ADR 0006](0006-contracts-protocol-mock.md),
   [ADR 0028 §4](0028-in-app-mock-launcher.md#4-core-owned-launch-and-thin-ui-boundary)).
4. Remote pull-request previews are restricted to trusted upstream commits with fail-closed
   integrity and provenance checks, and all previews run strictly in isolated mock mode.

## Decision

### 1. Build-channel and compile-time exclusion (`stable`)

- The entire pull-request and local preview subsystem — preview discovery, HTTP fetching,
  provenance and integrity verification, archive extraction, cache management, typed IPC actions and
  state fields, UI selector controls, and localized catalog keys — is gated behind
  `#[cfg(powertamer_mock)]` (channels `local`, `pr`, and `dev` under
  [ADR 0018 §5](0018-isolated-mock-instance.md#5-build-channel-gate) and
  [ADR 0021 §2](0021-dev-before-first-release.md#2-versions-and-build-identity-before-publication)).
- Compile the entire preview launcher completely out of `stable` builds: zero preview HTTP endpoints
  or cache paths, zero preview IPC actions or descriptors, zero preview UI controls, and zero
  preview catalog keys exist in assembled `stable` artifacts, regardless of `developer_mode`.

### 2. Runtime gate (`developer_mode`) and preservation of real-core updates

- On mock-capable builds (`local`, `pr`, `dev`), the preview launcher is available **only** on a
  **real** core instance (`welcome.mode == "real"`) when `developer_mode == true` under
  [ADR 0027](0027-developer-mode-gates-channel-switching.md).
- When `developer_mode == false`:
  - Preview selector controls remain hidden in `powertamer-ui` (and any real-tray affordance).
  - The real core computes eligibility and refuses any preview discovery, download, cache cleanup,
    or launch IPC request with `unavailable_reason: developer_mode_off`.
- Mock instances (`welcome.mode == "mock"`) never expose or execute the preview launcher; previews
  are launched only from the real core.
- Turning `developer_mode` off leaves already-running isolated preview mocks running while blocking
  new preview operations.
- **Preservation of [ADR 0009](0009-releases-channels-updater.md) and
  [ADR 0025](0025-update-modes-pinning-downgrade.md) for the real core:** The resident real core in
  `%LOCALAPPDATA%\PowerTamer\bin\` continues to update strictly through signed `Stable` and `Dev`
  channel manifests (and explicit confirmed downgrades or `.prev` reverts among retained signed
  builds). It never switches to, downloads, stages, or runs unmerged pull requests or arbitrary
  branches as the real core.

### 3. Core-owned thin-UI boundary

- Preserve [ADR 0001](0001-ui-stack.md), [ADR 0006](0006-contracts-protocol-mock.md),
  [ADR 0018 §2](0018-isolated-mock-instance.md#2-ui-client-targeting-and-handshake-enforcement),
  and [ADR 0028 §4](0028-in-app-mock-launcher.md#4-core-owned-launch-and-thin-ui-boundary):
  **`powertamer-ui.exe` NEVER queries GitHub APIs or local preview directories directly, downloads
  archives, verifies integrity or provenance, extracts files, manages preview caches, or spawns
  preview processes.**
- `powertamer-ui` keeps `default-src 'none'`, zero remote fetches, and zero external URLs in
  WebView2. It invokes typed core IPC actions and renders core-computed preview lists, progress
  states, and `allowed` / `unavailable_reason` values using localized English and French catalog
  keys ([ADR 0003](0003-interface-language.md), [ADR 0010](0010-message-catalogs.md)).
- The real `powertamer.exe` owns all HTTPS fetches (via Windows native **WinHTTP** over
  OS-verified `>= TLS 1.2` with bounded host and redirect allowlisting, consistent with
  [ADR 0009 §3](0009-releases-channels-updater.md#zero-browser-network-adr-0001-and-native-windows-httpcrypto-baseline)),
  local preview discovery, **BCrypt** `SHA-256` and provenance verification, safe ZIP extraction,
  cache retention/cleanup, and isolated mock process spawning.
- Exact IPC action names, section fields, and localized catalog keys are defined in the
  implementing pull requests.

### 4. Two preview sources behind one developer-mode selector

Under `developer_mode == true` on a real mock-capable core, `powertamer-ui` presents a single
developer-mode preview selector unified across two core-curated sources:

1. **Upstream pull request CI previews:**
   - **Upstream-only trust gate:** A pull request is eligible **only** when its head commit belongs
     to the upstream repository (`Aristotelesqc/PowerTamer`). Untrusted external fork pull requests
     (`head.repo != "Aristotelesqc/PowerTamer"` or fork-sourced artifacts) are never listed as
     downloadable remote previews, fetched, or executed automatically. *(Fork contributions can
     still be tested locally after checkout and review via the local preview path below.)*
   - **Fail-closed integrity and provenance verification:** Before extraction or execution, the
     real core MUST verify both provenance and cryptographic integrity of the preview package:
     - Provenance binds the package to a CI workflow run on `Aristotelesqc/PowerTamer` for the
       specific PR number and head commit SHA (via GitHub Build Provenance Attestation or
       CI-verified provenance metadata matching the repository, workflow, PR, and commit; arbitrary
       or unsigned URLs are rejected).
     - Archive download enforces bounded `size_bytes` and streaming `SHA-256` verification.
     - Extraction rejects path-traversal entries (`..`, rooted paths, alternate data streams,
       symlinks/reparse points) and verifies every entry against a per-file `files[]` manifest
       (`path`, `size_bytes`, `sha256`), rejecting missing, extra, or mixed-version files.
   - **Matched pair packaging:** Every upstream PR preview package MUST include **both** sibling
     `powertamer.exe` and `powertamer-ui.exe` built from the exact same PR commit so Rust core
     contracts and Svelte/Tauri UI assets stay matched.
   - **Immutable commit-scoped cache:** Verified packages are staged and atomically promoted
     (stage-then-rename after full verification, writing a completeness marker last) into an
     immutable commit-scoped directory:
     `%LOCALAPPDATA%\PowerTamer\pr-previews\pr-<number>-<sha7>\`. Incomplete or unverified staging
     directories are never launchable.

2. **Local developer previews:**
   - **Dedicated staging directory:** Local developer and agent worktree builds staged under
     `%LOCALAPPDATA%\PowerTamer\local-previews\<id>\` (with `<id>` matching `[a-z0-9_-]{1,26}` so
     `local-<id>` stays within the 32-character tag bound) appear in the same preview selector
     alongside upstream PR previews, eliminating the need for PowerShell launch scripts.
   - **Typed local manifest:** Each local preview directory carries a typed local manifest naming
     relative sibling `powertamer.exe` and `powertamer-ui.exe` paths inside that exact preview
     directory (rejecting `..`, rooted paths, or external executable paths), their `sha256`
     digests, commit/build label metadata, and declared mock capabilities. The core validates the
     manifest and executable digests before admitting the preview as launchable.

### 5. Strict mock-only execution and full isolation

Every preview launched through this subsystem preserves all isolation guarantees of
[ADR 0018](0018-isolated-mock-instance.md#decision),
[ADR 0022](0022-mock-profiles.md#decision), and
[ADR 0028 §5](0028-in-app-mock-launcher.md#5-full-isolation-preserved):

- **Mock-only spawn arguments:** The real core starts **only** isolated mock pairs — never a real
  core (`welcome.mode == "real"`):
  - `<preview-dir>\powertamer.exe --mock --mock-pipe=<preview-tag> --mock-profile=<profile> --tray`
  - `<preview-dir>\powertamer-ui.exe --mock-pipe=<preview-tag> --mock-profile=<profile>`
- **Deterministic tags and explicit profile selection:**
  - Use deterministic lowercase ASCII tags matching `[a-z0-9_-]{1,32}`
    ([ADR 0018 §1](0018-isolated-mock-instance.md#1-isolated-mock-named-pipe-namespace)):
    `pr-<number>` for upstream PR previews and `local-<id>` for local previews.
  - The user explicitly selects `conformance` or `exploratory`
    ([ADR 0022 §1](0022-mock-profiles.md#1-two-mock-profiles)), constrained to profiles declared
    supported by the preview's verified manifest; there is no silent fallback between profiles.
- **Exact-directory peer verification and collision handling:**
  - Serialize launch admission per **(Windows session, preview-tag)** across discovery, startup
    verification, and window activation.
  - A target on `\\.\pipe\PowerTamer.Mock.v1.s<session_id>.<preview-tag>` is treated as matching
    only after a verified `Hello`/`Welcome` handshake confirms the current session,
    `welcome.mode == "mock"`, the requested `mock_profile`, and that the server process resolves
    strictly to `<preview-dir>\powertamer.exe` inside that specific preview's directory.
  - Never fall back to the real pipe (`PowerTamer.Core.v1.s<session_id>`), `default`,
    `dev-conformance` / `dev-exploratory`, or installed binaries in `%LOCALAPPDATA%\PowerTamer\bin\`.
  - If an instance on `pr-<number>` or `local-<id>` is already running from the **same** preview
    directory and profile, focus or reopen its window. If the tag is held by a **different** commit
    directory (for example, an older PR commit before a new push) or a different profile, fail
    closed with a localized busy/mismatch notice (or require explicit user-confirmed closure of the
    older instance first) rather than silently focusing a mismatched build.
- **Zero real side effects and distinct visual identity:**
  - Preview instances keep the purple filled-cube mock icon and "Simulated data" banner
    ([ADR 0018 §4](0018-isolated-mock-instance.md#4-distinct-visual-identity)), localized profile
    identity ([ADR 0022 §2](0022-mock-profiles.md#2-launch-identity-and-fail-closed-profile-validation)),
    isolated WebView2 user-data storage scoped to `(session, preview-tag, profile)`, and zero
    access to real hardware, Windows power plans, DDC/CI, journals, real config, logs, registry,
    autostart, updater, or elevated helper
    ([ADR 0018 §6](0018-isolated-mock-instance.md#6-mock-side-effect-boundary)).

### 6. Cache hygiene, retention, and updater/shutdown coordination

- **Separation from `bin\` and `update.lock`:** Preview caches (`pr-previews\` and
  `local-previews\`) reside strictly outside `%LOCALAPPDATA%\PowerTamer\bin\`. Because preview
  binaries execute from their own isolated cache directory and never load executables from `bin\`,
  preview processes do **not** acquire or hold `update.lock`
  ([ADR 0009 §3](0009-releases-channels-updater.md#safe-windows-binary-swap-and-startup-rollback-adr-0004-adr-0005)),
  and a running preview never blocks real-core `Stable`/`Dev` updates or `.prev` swaps.
- **Real-core shutdown and install admission coordination:** When the real core enters
  `updating_draining` or shutdown, it closes preview launch and download admission so new spawns or
  extractions cannot race core teardown.
- **Breakaway lifetime consistency ([ADR 0028 §5](0028-in-app-mock-launcher.md#5-full-isolation-preserved)):**
  The real core starts each preview process with
  `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB` when breakaway is
  permitted so an active preview can survive a real-core restart or update. When Windows denies
  breakaway, retain the detached console and process-group flags, bound the preview lifetime to
  the launching real core, and disclose that limit in localized launcher feedback.
- **Bounded retention and explicit cleanup:** The real core enforces bounded retention on
  `pr-previews\` (for example, keeping the newest `K` cached entries or pruning stale/incomplete
  staging directories) and exposes an explicit user-triggered cleanup action in the UI. Retention
  and cleanup MUST skip any preview directory whose sibling executables are currently running
  (verifying or respecting active process handles/locks rather than deleting in-use previews).

## Rejected alternatives

- **Hot-swapping the real resident core (`bin\`) to a PR branch or arbitrary commit.** Violates
  [ADR 0009](0009-releases-channels-updater.md) and
  [ADR 0025](0025-update-modes-pinning-downgrade.md), exposes hardware, DDC/CI, and journals to
  unreviewed PR code, and risks leaving the resident baseline broken.
- **Listing, downloading, and spawning external fork PRs without owner action.** Exposes the
  developer's machine to untrusted code execution from arbitrary GitHub PRs targeting the public
  repository. Restricting remote previews to `Aristotelesqc/PowerTamer` commits with verified
  provenance and keeping fork builds behind explicit local checkout/staging mitigates this risk.
- **Fetching PR metadata, downloading archives, or spawning preview binaries from
  `powertamer-ui.exe`.** Violates [ADR 0001](0001-ui-stack.md) (strict offline CSP),
  [ADR 0006](0006-contracts-protocol-mock.md), and
  [ADR 0028 §4](0028-in-app-mock-launcher.md#4-core-owned-launch-and-thin-ui-boundary).
- **Executing previews out of `bin\` or holding `update.lock` for preview caches.** Would
  unnecessarily block real-core `Dev`/`Stable` updates whenever a PR preview is open, even though
  preview binaries live in separate directories.

## Consequences

- Because this ADR is `proposed`, dated `Extended by` alignment notes in
  [ADR 0018](0018-isolated-mock-instance.md), [ADR 0022](0022-mock-profiles.md),
  [ADR 0027](0027-developer-mode-gates-channel-switching.md), and
  [ADR 0028](0028-in-app-mock-launcher.md) are deferred until acceptance per
  [AGENTS.md](../../AGENTS.md#sources-of-truth).
- Implementing PRs will define:
  - the CI workflow step that packages matched `powertamer.exe` + `powertamer-ui.exe` preview
    archives with `files[]` digests and provenance metadata for upstream PRs,
  - the typed core IPC contract and section fields for preview discovery, download/extraction
    status, local manifest validation, launch, and cache cleanup, and
  - matched English and French Fluent catalog keys (`general.*` / developer tools) under
    [ADR 0003](0003-interface-language.md) and [ADR 0010](0010-message-catalogs.md), all gated
    behind `#[cfg(powertamer_mock)]`.
- Local agent and developer workflows can stage worktree mock builds into `local-previews\` and
  exercise them interactively from the installed real app without PowerShell launch scripts.

## Claims to verify at implementation

- **Compile-time `stable` exclusion:** Inspect assembled `stable` core, Tauri host, and frontend
  bundles to verify zero preview discovery, HTTP, cache, IPC, UI selector, or catalog artifacts
  exist, including when `developer_mode` is on.
- **`developer_mode_off` runtime gate:** On mock-capable real builds (`local`, `pr`, `dev`), verify
  preview controls stay hidden when `developer_mode == false` and direct preview IPC requests fail
  with `unavailable_reason: developer_mode_off`. Verify mock instances (`welcome.mode == "mock"`)
  never expose the launcher.
- **Thin-UI and offline boundary:** Verify `powertamer-ui.exe` performs zero GitHub/HTTPS network
  requests, zero archive reads/extractions, and zero child `powertamer.exe` spawns; all preview
  operations flow through the real `powertamer.exe` over the named pipe.
- **Upstream-only & fail-closed verification:** Submit an external-fork PR metadata fixture, an
  unverified/tampered archive digest, a mismatched provenance attestation, a mixed-version
  `files[]` archive, and a path-traversal ZIP (`../` and ADS) — verify each fails closed before
  promotion into `pr-previews\`. Verify local preview manifests referencing executables outside
  their own `local-previews\<id>\` directory or failing `sha256` checks are rejected.
- **Exact-directory peer verification & stale-commit collision:** Launch `pr-<n>` at commit A, then
  attempt to launch `pr-<n>` at commit B (or with a different profile) while commit A is still
  running; verify the launcher does not silently focus commit A or fall back to the real pipe or
  `bin\`. Launch matching commit A again and verify window focus/reopen.
- **Mock side-effect isolation:** Verify running PR and local previews perform zero mutations on
  real hardware, power plans, DDC/CI, journals, real config, registry, autostart, or elevated
  helper, and persist WebView2 storage strictly within `(session, preview-tag, profile)`.
- **Cache retention & updater independence:** Verify `update.lock` on `bin\` is not held by
  running PR/local previews, a real-core `Dev`/`Stable` update succeeds while a breakaway-capable
  preview remains running, denied-breakaway environments bound and disclose preview lifetime, and
  retention/cleanup skips in-use preview directories while pruning stale ones.
