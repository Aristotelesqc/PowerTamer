# ADR 0028: In-app isolated mock launcher in developer mode

- Status: accepted
- Date: 2026-12-13
- Accepted: 2026-12-14
- Extends: [ADR 0018](0018-isolated-mock-instance.md#decision) (§§2–3, isolated mock launch path),
  [ADR 0022](0022-mock-profiles.md#decision) (§§1–3, mock profile selection), and
  [ADR 0027](0027-developer-mode-gates-channel-switching.md) (developer mode gate)
- Builds on: [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md),
  [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0018](0018-isolated-mock-instance.md),
  [ADR 0021](0021-dev-before-first-release.md), [ADR 0022](0022-mock-profiles.md),
  [ADR 0023](0023-main-application-interface.md),
  [ADR 0027](0027-developer-mode-gates-channel-switching.md)
- Issues: #180, #226, #248

*Extended by [ADR 0029](0029-pr-mock-preview-launcher.md#decision) (2026-12-16), §§1–5: extends the
in-app mock launcher on mock-capable real cores (`developer_mode == true`) with a Preview Manager
for multi-source builds via `tools/pt-build`, two-stage explicit owner approval, identity-derived
comparison tags, full-digest handshake verification, and `bin\` / `update.lock` separation, while
preserving `stable` compile-time exclusion, thin-UI boundaries, and breakaway behavior.*

## Context

Under [ADR 0018](0018-isolated-mock-instance.md) and [ADR 0022](0022-mock-profiles.md), isolated
mock instances (`conformance` and `exploratory`) run side by side with a resident real core using
`--mock`, `--mock-pipe=<tag>`, `--mock-profile=<profile>`, and `--tray`. Today, launching a paired
mock core and window requires running a development PowerShell helper script or passing CLI flags
by hand.

When developers and the owner dogfood installed `Dev` builds
([ADR 0009](0009-releases-channels-updater.md), [ADR 0021](0021-dev-before-first-release.md)),
manual scripts are inconvenient outside a repository checkout and interrupt interactive testing of
new views and contract behavior. They need a built-in way to launch isolated mock instances
directly from the running real application.

At the same time, three constraints must hold together:

1. Ordinary `Stable` users must remain completely isolated from mock code, mock assets, and mock
   entry points ([ADR 0018 §5](0018-isolated-mock-instance.md#5-build-channel-gate),
   [ADR 0022 §3](0022-mock-profiles.md#3-isolated-exploration-adapter)).
2. On mock-capable builds (`local`, `pr`, `dev`), the launcher needs the real core's effective
   developer mode so both entry points apply the same gate.
3. The main application window (`powertamer-ui`) must stay a thin client under
   [ADR 0001](0001-ui-stack.md), [ADR 0006](0006-contracts-protocol-mock.md),
   [ADR 0018 §2](0018-isolated-mock-instance.md#2-ui-client-targeting-and-handshake-enforcement),
   and [ADR 0023](0023-main-application-interface.md): `powertamer-ui.exe` must never spawn or
   manage `powertamer.exe --mock` child processes.

## Decision

### 1. Build-channel and compile-time gate

- The in-app mock launcher is available **only** when mock support is compiled into the build
  (`#[cfg(powertamer_mock)]` — channels `local`, `pr`, and `dev` under
  [ADR 0018 §5](0018-isolated-mock-instance.md#5-build-channel-gate) and
  [ADR 0021 §2](0021-dev-before-first-release.md#2-versions-and-build-identity-before-publication)).
- Compile the launcher completely out of `stable` release builds: zero launcher tray menu items,
  zero UI launcher controls, zero launcher IPC actions or descriptors, zero launcher catalog keys,
  and zero mock-spawning code exist in assembled `stable` artifacts.

### 2. Developer mode runtime gate

- On mock-capable builds (`local`, `pr`, `dev`), the in-app mock launcher is available **only** from
  a **real** core instance (`welcome.mode == "real"`) when `developer_mode` is `true`
  under [ADR 0027](0027-developer-mode-gates-channel-switching.md).
- When `developer_mode` is `false`:
  - Both the real core's tray menu items and the UI launcher controls remain hidden.
  - The real core computes eligibility and refuses any mock-launch IPC request with
    `unavailable_reason: developer_mode_off`. The window uses the eligibility reported by the core.
- Mock instances (`welcome.mode == "mock"`) do not expose the launcher; launching a mock from
  inside a mock is neither needed nor supported.
- A change in developer mode alone leaves running mocks alone. An actual channel change that
  installs a different build must pass the installation gate in §4.

### 3. Dual surface and explicit profile choice

- When both gates pass (mock-capable build and `developer_mode == true` on the real core), expose
  the launcher in **both**:
  - the **real core's tray menu**, where both entries belong in the developer section of the
    tray structure tracked by [#133](https://github.com/Aristotelesqc/PowerTamer/issues/133), and
  - the **main application UI** (`powertamer-ui`, e.g., Developer tools / Settings).
- Both surfaces always let the user explicitly pick between the two
  [ADR 0022 §1](0022-mock-profiles.md#1-two-mock-profiles) profiles:
  - **Conformance mock** (`--mock-profile=conformance`)
  - **Exploratory mock** (`--mock-profile=exploratory`)
- Neither surface hides the profile distinction behind a single implicit default action.
- Every user-facing label, tooltip, and status message uses localized keys in both the English and
  French catalogs under [ADR 0003](0003-interface-language.md) and
  [ADR 0010](0010-message-catalogs.md), compiled out of `stable` alongside the launcher.

### 4. Core-owned launch and thin-UI boundary

- Preserve
  [ADR 0018 §2](0018-isolated-mock-instance.md#2-ui-client-targeting-and-handshake-enforcement)
  and [ADR 0022 §3](0022-mock-profiles.md#3-isolated-exploration-adapter): **`powertamer-ui.exe`
  NEVER spawns or manages `powertamer.exe --mock` child processes**.
- When triggered from the UI, `powertamer-ui` invokes a typed core IPC action carrying the
  requested mock profile (`conformance` or `exploratory`). The **real core `powertamer.exe`**
  validates compile-time mock support, real-mode context, and `developer_mode == true`, and owns
  the launch.
- When triggered from either the tray menu or the core IPC action, the real core `powertamer.exe`
  launches the isolated mock pair from its sibling executables in the same binary directory
  (preserving peer executable path verification under
  [ADR 0006 §2](0006-contracts-protocol-mock.md#2-versioned-named-pipe-protocol--hardening-15) and
  [ADR 0018 §1](0018-isolated-mock-instance.md#1-isolated-mock-named-pipe-namespace)):
  - `powertamer.exe --mock --mock-pipe=<canonical-tag> --mock-profile=<profile> --tray`
  - sibling `powertamer-ui.exe --mock-pipe=<canonical-tag> --mock-profile=<profile>`
- Use deterministic canonical per-profile tags matching `[a-z0-9_-]{1,32}`
  ([ADR 0018 §1](0018-isolated-mock-instance.md#1-isolated-mock-named-pipe-namespace)):
  `dev-conformance` for `conformance` and `dev-exploratory` for `exploratory`.
- Serialize tray and IPC launches by **(Windows session, canonical tag)** through discovery,
  startup verification and window activation. Treat a mock core as running only after a verified
  handshake on the canonical pipe confirms the expected session, mock mode and requested profile,
  and the server process resolves to the sibling `powertamer.exe` in the launch directory. Pipe
  existence and process names alone cannot establish identity.
  - If the canonical target is absent, start the mock core (`--tray`) and wait for that handshake
    before starting the sibling UI. A repeated launch that finds a verified mock core focuses its
    existing isolated window or opens the window if it is closed.
  - Bound the wait for a target that is still starting. Report a localized failure for a stale or
    colliding target that cannot be verified, a partial launch failure, or a startup timeout.
    Release the launch claim after failure so a retry can check the target again. Never displace an
    unverified peer or fall back to the real pipe, another tag, or another profile.
  - The two canonical tags allow both profiles to run concurrently alongside the real core.
- Each mock core and UI using the installed binaries acquires and holds the same shared
  `update.lock` for its executable lifetime under
  [ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater) and
  [ADR 0018 §1](0018-isolated-mock-instance.md#1-isolated-mock-named-pipe-namespace). Hold the
  existing install protection across admission and startup, with no gap before the launched
  process holds its shared lock. Refuse new mock launches, including reopening a mock window,
  while an install, drain or rollback is underway.
- When an install is requested, close launch admission before checking for running or in-flight
  installed mocks. If a mock holds the installation in use, report a specific localized busy
  reason or request explicit graceful closure of verified launcher-owned participants and wait
  for their verified process exits within a bounded time. Refuse the install if closure is
  refused, times out, or exit cannot be verified. An install refused at this gate or cancelled
  leaves the installed build, channel and effective developer mode unchanged. The updater never
  kills a process by name, bypasses the exclusive lock and other ADR 0009 safety gates for
  replacement, or migrates a mock to real state.

### 5. Full isolation preserved

Every instance launched through the in-app launcher keeps all isolation guarantees of
[ADR 0018](0018-isolated-mock-instance.md#decision) and
[ADR 0022](0022-mock-profiles.md#decision):

- **Distinct visual identity:** the mock tray and window use the identity defined by
  [ADR 0018 §4](0018-isolated-mock-instance.md#4-distinct-visual-identity), with the localized
  profile identity required by
  [ADR 0022 §2](0022-mock-profiles.md#2-launch-identity-and-fail-closed-profile-validation).
- **Namespace and storage isolation:** separate mock named pipe
  `\\.\pipe\PowerTamer.Mock.v1.s<session_id>.<canonical-tag>`, separate UI single-instance
  activation identity, and separate WebView2 user-data directory scoped to
  `(session, canonical-tag, profile)`
  ([ADR 0018 §§1–2](0018-isolated-mock-instance.md#1-isolated-mock-named-pipe-namespace),
  [ADR 0022 §2](0022-mock-profiles.md#2-launch-identity-and-fail-closed-profile-validation)).
- **Zero side effects on real state:** no access to real hardware, Windows settings, registry or
  autostart, real configuration, logs, journals, updater, elevated helper, or recovery
  ([ADR 0018 §6](0018-isolated-mock-instance.md#6-mock-side-effect-boundary),
  [ADR 0022 §3](0022-mock-profiles.md#3-isolated-exploration-adapter)).
- **Process lifetime:** Quit in a mock instance stops only that instance. The real core starts
  each mock process with `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB`
  when breakaway is permitted so the mock can outlive the real core. If Windows refuses
  breakaway, retain the detached console and process-group flags, bound the mock lifetime to the
  launching real core's lifetime, and disclose that limit through localized launcher feedback.

## Rejected alternatives

- **Spawning `powertamer.exe --mock` directly from `powertamer-ui.exe`.** Violates
  [ADR 0001](0001-ui-stack.md), [ADR 0006](0006-contracts-protocol-mock.md), and
  [ADR 0018 §2](0018-isolated-mock-instance.md#2-ui-client-targeting-and-handshake-enforcement) by
  breaking the thin-UI boundary and blurring process ownership.
- **Exposing the mock launcher in `Stable` builds when `developer_mode` is turned on.** Violates
  the compile-time exclusion of mock code, flags, banners, and assets from `stable` artifacts
  ([ADR 0018 §5](0018-isolated-mock-instance.md#5-build-channel-gate),
  [ADR 0022 §3](0022-mock-profiles.md#3-isolated-exploration-adapter)).
- **Tray-only or UI-only entry point, or launching a single default profile without choosing
  `conformance` vs `exploratory`.** A tray-only entry hides the launcher from users inside
  `powertamer-ui`, a UI-only entry forces opening the window when already at the tray, and a
  single untyped launch obscures the difference between contract parity (`conformance`) and
  unpromoted UX previews (`exploratory`) established in
  [ADR 0022 §1](0022-mock-profiles.md#1-two-mock-profiles).
- **Generating random tags on each launch.** Spawns duplicate mock cores and tray icons on
  repeated clicks instead of focusing or reopening the existing canonical per-profile instance.

## Consequences

- Dated `Extended by` notes are recorded in [ADR 0018](0018-isolated-mock-instance.md),
  [ADR 0022](0022-mock-profiles.md), and [ADR 0027](0027-developer-mode-gates-channel-switching.md),
  with `docs/adr/README.md` and `docs/adr/DECISIONS.md` aligned.
- Exact contract action/descriptor names and localized catalog keys (`tray.*` and UI
  Developer/Settings keys in English and French under [ADR 0003](0003-interface-language.md)) are
  defined in the implementing pull requests.

## Claims to verify at implementation

- **Stable exclusion:** Inspect assembled `stable` core, Tauri host, and frontend bundles to verify
  zero launcher tray items, UI controls, IPC actions, catalog strings, mock CLI flags, or
  mock-spawning code exist, including when `developer_mode` is on.
- **`developer_mode_off` runtime gate:** Where ADR 0027 permits developer mode to be off on a
  mock-capable build, verify both surfaces hide the launcher and the real core refuses direct
  mock-launch IPC requests with `unavailable_reason: developer_mode_off`. Verify a change to
  developer mode alone leaves an already-running mock running.
- **Dual surface and single-instance per profile:** Launch both `conformance` (`dev-conformance`)
  and `exploratory` (`dev-exploratory`) mocks from both the real core's tray menu and
  `powertamer-ui`. Verify both profiles run concurrently alongside the real core. Repeat launches
  and race tray and IPC requests for the same tag. Verify a single core for that tag and that the
  window is focused or reopened. Exercise delayed startup, a stale or colliding tag, partial
  launch failure and timeout. Verify a window opens only for a verified peer, a failed launch can
  be retried, and every attempt stays in its requested namespace and profile.
- **Installed mock update gate:** With both installed mocks open, test an install request,
  including a `Dev -> Stable` change. Verify continuous shared `update.lock` protection from
  launch admission through each participant's exit and refusal of new launches during install,
  drain and rollback. Verify refusal, cancellation and graceful-close timeout preserve the
  existing build, channel and developer mode. Verify a retry after graceful closure or manual
  Quit waits for all applicable process exits and requires the exclusive `update.lock` before
  replacement.
- **Task Scheduler lifetime on Windows:** Start the real core from its logon task, launch a mock
  with breakaway, end the task and verify the mock remains running. Exercise denied breakaway and
  verify that the launcher explains the bounded lifetime and the mock exits when its launching
  real core ends.
- **Thin-UI process ownership:** Verify `powertamer-ui.exe` never spawns a child
  `powertamer.exe --mock` process; all mock pair launches are initiated by the real
  `powertamer.exe` core.
- **Visual identity and side-effect isolation:** Verify the mock's identity against
  [ADR 0018 §4](0018-isolated-mock-instance.md#4-distinct-visual-identity) and the localized profile
  identity against ADR 0022 §2. Verify the mock uses its isolated named pipe and WebView2 directory,
  performs zero mutations on real hardware, config, registry, journals or updater, and shuts down
  independently via its own Quit action.
