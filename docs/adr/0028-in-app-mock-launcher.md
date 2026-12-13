# ADR 0028: In-app isolated mock launcher in developer mode

- Status: proposed
- Date: 2026-12-13
- Extends: [ADR 0018](0018-isolated-mock-instance.md#decision) (§§2–3, isolated mock launch path),
  [ADR 0022](0022-mock-profiles.md#decision) (§§1–3, mock profile selection), and
  [ADR 0027 (PR #265)](https://github.com/Aristotelesqc/PowerTamer/pull/265) (developer mode gate)
- Builds on: [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md),
  [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0018](0018-isolated-mock-instance.md),
  [ADR 0021](0021-dev-before-first-release.md), [ADR 0022](0022-mock-profiles.md),
  [ADR 0023](0023-main-application-interface.md),
  [ADR 0027 (PR #265)](https://github.com/Aristotelesqc/PowerTamer/pull/265)
- Issues: #180, #226, #248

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
2. Even on mock-capable builds (`local`, `pr`, `dev`), an installation with `developer_mode` off —
   a valid state under
   [ADR 0027 (PR #265)](https://github.com/Aristotelesqc/PowerTamer/pull/265) — should not expose
   developer mock-launching controls.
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
- Turning `developer_mode` on in a `Stable` build never exposes a mock launcher because mock
  support does not exist in `stable` binaries. Switching to the `Dev` channel in developer mode
  ([ADR 0027 (PR #265)](https://github.com/Aristotelesqc/PowerTamer/pull/265)) and updating to a
  `Dev` build unlocks the built-in launcher once `developer_mode` is enabled.

### 2. Developer mode runtime gate

- On mock-capable builds (`local`, `pr`, `dev`), the in-app mock launcher is available **only** from
  a **real** core instance (`welcome.mode == "real"`) when `developer_mode` is `true`
  ([ADR 0027 (PR #265)](https://github.com/Aristotelesqc/PowerTamer/pull/265)).
- When `developer_mode` is `false`:
  - Both the real core's tray menu items and the UI launcher controls remain hidden.
  - The real core computes eligibility and refuses any mock-launch IPC request with
    `unavailable_reason: developer_mode_off` (matching
    [ADR 0027 (PR #265)](https://github.com/Aristotelesqc/PowerTamer/pull/265)). The window never
    decides eligibility on its own.
- Mock instances (`welcome.mode == "mock"`) do not expose the launcher; launching a mock from
  inside a mock is neither needed nor supported.
- Turning `developer_mode` off does not silently terminate an already-running user-launched mock
  instance; any running mock remains independent and stops only through its own Quit action or
  window/process exit. (On a `Dev` build, turning `developer_mode` off still follows the confirmed
  `Dev -> Stable` channel switch defined in ADR 0027; cancelling that confirmation leaves
  `developer_mode` on.)

### 3. Dual surface and explicit profile choice

- When both gates pass (mock-capable build and `developer_mode == true` on the real core), expose
  the launcher in **both**:
  - the **real core's tray menu**, and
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
  - If the selected profile's canonical mock core is not running in the current Windows session,
    the real core spawns the detached mock core (`--tray`) and sibling UI pair.
  - If that profile's canonical mock core is already running in the current session, invoking the
    same profile again does **not** spawn a duplicate mock core; instead, invoking sibling
    `powertamer-ui.exe --mock-pipe=<canonical-tag> --mock-profile=<profile>` focuses or activates
    the existing isolated mock window (or opens the sibling window if the mock tray core is running
    headless or with its window closed).
  - Because `dev-conformance` and `dev-exploratory` are distinct canonical tags, both mock profiles
    may be launched and run concurrently alongside the real core.
- Launching from an installed `Dev` directory reuses the installed binaries read-only without
  bypassing [ADR 0009](0009-releases-channels-updater.md) or
  [ADR 0018 §1](0018-isolated-mock-instance.md#1-isolated-mock-named-pipe-namespace) install and
  update protections.

### 5. Full isolation preserved

Every instance launched through the in-app launcher keeps all isolation guarantees of
[ADR 0018](0018-isolated-mock-instance.md#decision) and
[ADR 0022](0022-mock-profiles.md#decision):

- **Distinct visual identity:** purple filled-cube mock tray glyph and window/taskbar icon
  ([ADR 0018 §4](0018-isolated-mock-instance.md#4-distinct-visual-identity)), plus the localized
  “Simulated data” and profile identity banner
  ([ADR 0018 §4](0018-isolated-mock-instance.md#4-distinct-visual-identity),
  [ADR 0022 §2](0022-mock-profiles.md#2-launch-identity-and-fail-closed-profile-validation)).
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
- **Independent lifetime:** Quit in a mock instance stops only that mock instance; exiting or
  restarting the real core leaves any running mock instance independent unless that mock is shut
  down individually.

## Rejected alternatives

- **Spawning `powertamer.exe --mock` directly from `powertamer-ui.exe`.** Violates
  [ADR 0001](0001-ui-stack.md), [ADR 0006](0006-contracts-protocol-mock.md), and
  [ADR 0018 §2](0018-isolated-mock-instance.md#2-ui-client-targeting-and-handshake-enforcement) by
  breaking the thin-UI boundary and blurring process ownership.
- **Exposing the mock launcher in `Stable` builds when `developer_mode` is turned on.** Violates
  the compile-time exclusion of mock code, flags, banners, and assets from `stable` artifacts
  ([ADR 0018 §5](0018-isolated-mock-instance.md#5-build-channel-gate),
  [ADR 0022 §3](0022-mock-profiles.md#3-isolated-exploration-adapter)). Under
  [ADR 0027 (PR #265)](https://github.com/Aristotelesqc/PowerTamer/pull/265), turning on
  `developer_mode` in `Stable` enables switching to the `Dev` channel; updating to a `Dev` build
  unlocks the built-in launcher.
- **Tray-only or UI-only entry point, or launching a single default profile without choosing
  `conformance` vs `exploratory`.** A tray-only entry hides the launcher from users inside
  `powertamer-ui`, a UI-only entry forces opening the window when already at the tray, and a
  single untyped launch obscures the difference between contract parity (`conformance`) and
  unpromoted UX previews (`exploratory`) established in
  [ADR 0022 §1](0022-mock-profiles.md#1-two-mock-profiles).
- **Generating random tags on each launch.** Spawns duplicate mock cores and tray icons on
  repeated clicks instead of focusing or reopening the existing canonical per-profile instance.

## Consequences

- Upon acceptance (and once ADR 0027 / PR `#265` merges into `dev`), dated `Extended by` notes
  will be added to [ADR 0018](0018-isolated-mock-instance.md),
  [ADR 0022](0022-mock-profiles.md), and ADR 0027, the PR `#265` link in this ADR will be updated
  to the merged local ADR 0027 file, and `docs/adr/README.md` and `docs/adr/DECISIONS.md` will be
  aligned accordingly.
- While ADR 0028 remains `proposed`, [ADR 0018](0018-isolated-mock-instance.md) and
  [ADR 0022](0022-mock-profiles.md) are not marked `Amended by` or `Extended by`, and no normative
  digest rules change.
- Exact contract action/descriptor names and localized catalog keys (`tray.*` and UI
  Developer/Settings keys in English and French under [ADR 0003](0003-interface-language.md)) are
  defined in the implementing pull requests after acceptance.

## Claims to verify at implementation

- **Stable exclusion:** Inspect assembled `stable` core, Tauri host, and frontend bundles to verify
  zero launcher tray items, UI controls, IPC actions, catalog strings, mock CLI flags, or
  mock-spawning code exist, including when `developer_mode` is on.
- **`developer_mode_off` runtime gate:** On `local`, `pr`, and `dev` builds with
  `developer_mode == false`, verify both tray menu items and UI launcher controls are hidden, and
  verify the real core refuses direct mock-launch IPC requests with
  `unavailable_reason: developer_mode_off`. Verify toggling `developer_mode` off does not kill an
  already-running mock instance.
- **Dual surface and single-instance per profile:** Launch both `conformance` (`dev-conformance`)
  and `exploratory` (`dev-exploratory`) mocks from both the real core's tray menu and
  `powertamer-ui`. Verify both profiles run concurrently alongside the real core, and verify
  invoking an already-running profile focuses or reopens its existing window instead of spawning a
  duplicate core.
- **Thin-UI process ownership:** Verify `powertamer-ui.exe` never spawns a child
  `powertamer.exe --mock` process; all mock pair launches are initiated by the real
  `powertamer.exe` core.
- **Purple identity and side-effect isolation:** Verify each launched mock displays the purple
  filled-cube tray glyph and window icon plus the localized simulated/profile banner, uses its
  isolated named pipe and WebView2 profile directory, performs zero mutations on real hardware,
  config, registry, journals, or updater, and shuts down independently via its own Quit action.
