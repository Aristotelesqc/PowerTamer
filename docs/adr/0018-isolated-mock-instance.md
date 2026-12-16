# ADR 0018: Isolated mock core and tray instance

- Status: accepted
- Date: 2026-12-07
- Partially supersedes: section 2 (pipe naming and session-ID fallback for mock mode) of
  [ADR 0006](0006-contracts-protocol-mock.md)
- Extends: sections 2 (UI handshake validation), 3 (tray), and 5 (mock boundary and fixtures) of
  [ADR 0006](0006-contracts-protocol-mock.md)
- Builds on: [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md),
  [ADR 0005](0005-mutation-journal.md), [ADR 0006](0006-contracts-protocol-mock.md),
  [ADR 0009](0009-releases-channels-updater.md)
- Issues: #180 (this ADR), #50, #14, #63, #133

*Amended by [ADR 0022](0022-mock-profiles.md) (2026-12-11), §§1–5: a mock instance also has a
profile, conformance or exploratory, selected at launch and verified in the handshake. The
profile is added to window activation and WebView2 storage identity and to the `stable`
exclusion, which also covers the exploration adapter, scenarios and experimental routes, actions,
catalogs and assets. The namespace, transport, peer, reconnect, side-effect, icon and channel
guarantees of §§1–6 stand for both profiles. The rejected in-process mock alternative stands for
integrated features; ADR 0022 allows a mock-only adapter for unpromoted experiments.*

*Extended by [ADR 0028](0028-in-app-mock-launcher.md) (2026-12-14), §§1–5: on mock-capable
builds (`local`, `pr`, `dev`) with effective `developer_mode` on, the real core may launch the
paired `dev-conformance` and `dev-exploratory` mock core (`--tray`) and UI from the real tray or
from a real-core IPC action while keeping `powertamer-ui.exe` thin and preserving all ADR 0018
isolation, `update.lock` and `stable` exclusion invariants.*

*Extended by [ADR 0029](0029-pr-mock-preview-launcher.md#decision) (2026-12-16), §§1–6: on
mock-capable builds (`local`, `pr`, `dev`) with effective `developer_mode` on, the real core's
Preview Manager may orchestrate `tools/pt-build` and launch side-by-side isolated preview mocks
using identity-derived `<preview-tag>` names within `[a-z0-9_-]{1,32}`, full package/build
digest verification on `Hello`/`Welcome` (never aliasing distinct digests on prefix collisions),
same-parent-directory sibling checks, and storage outside `bin\` and `update.lock`, while
preserving `stable` compile-time exclusion, thin-UI boundaries, and cooperative isolation limits.*

## Context

Running `powertamer --mock` with `powertamer-ui` in a Windows session that already has a resident
real `powertamer` core collides on the single per-session pipe
`\\.\pipe\PowerTamer.Core.v1.s<session_id>` defined in [ADR 0006 section 2](0006-contracts-protocol-mock.md#pipe-naming-creation-flags-and-acl).
The mock core fails to claim the occupied pipe with `ACCESS_DENIED`, or peer executable
verification rejects the UI connection when the development UI and the resident core are from
different directories.

The owner needs to keep dogfooding a resident real core from `main` or, when the integration
branch defined in [ADR 0009](0009-releases-channels-updater.md) is active, from `dev`. In the same
Windows user session, the owner must be able to develop, debug and test the settings window and
notification-area tray (#14, #63, #133). Real and mock instances must be unambiguous, and simulated
controls must be isolated from real Windows settings and hardware.

The [UI pipe bridge](../../apps/ui/src-tauri/src/core_pipe.rs) checks peer identity, protocol
version, frame size, and session during the handshake. It currently decodes `welcome.mode`
without enforcing the expected mode.

The [core build script](../../crates/powertamer/build.rs) derives the channel from build identity
and emits `POWERTAMER_BUILD_CHANNEL` for the core to read at compile time. The
[Tauri build script](../../apps/ui/src-tauri/build.rs) has no channel check, and the
[Vite asset build](../../apps/ui/vite.config.ts) is a third build boundary.

## Decision

### 1. Isolated mock named-pipe namespace

- The real core has exclusive use of `\\.\pipe\PowerTamer.Core.v1.s<session_id>` and its
  `\\.\pipe\PowerTamer.Core.v1.s-unknown` fallback.
- Mock cores listen on `\\.\pipe\PowerTamer.Mock.v1.s<session_id>.<tag>`. The core accepts
  `--mock-pipe=<tag>` only with `--mock` and uses `default` when the tag option is omitted.
  Validate the entire tag against the ASCII pattern `[a-zA-Z0-9_-]{1,32}` and convert it to
  ASCII lowercase. Windows pipe names are case-insensitive, so `TAG-A` and `tag-a` identify the
  same target. The core, UI, and helper scripts must use that canonical tag for pipe names,
  `\\.\pipe\PowerTamer.Mock.v1.s<session_id>.<tag>` with canonical lowercase tags, UI instance
  keys, and WebView2 profile selection. A second mock core for the same session and canonical tag
  fails without displacing the first core or claiming the real-core single-instance lock.
- Side-by-side development mocks must run from development binaries outside the installed real
  program directory, or retain [ADR 0009's](0009-releases-channels-updater.md) shared
  install/update lock wherever applicable. Mock isolation must never bypass installation
  protection.
- If Windows session-ID lookup fails, the mock core and mock-targeted UI fail startup with an
  error before claiming or opening a pipe, registering a tray icon, or activating a window.
  Mock targets have no `s-unknown` fallback in either namespace.
- Retain [ADR 0006's transport controls](0006-contracts-protocol-mock.md#2-versioned-named-pipe-protocol--hardening-15),
  including the user-SID-only DACL, local-client validation (`PIPE_REJECT_REMOTE_CLIENTS` and
  client peer checks), initial pipe ownership verification (`FILE_FLAG_FIRST_PIPE_INSTANCE`),
  and peer executable path checks. The UI verifies that the server is the sibling
  `powertamer.exe`. These controls support routing and defense in depth without creating a new
  security boundary between processes running under the same user.

### 2. UI client targeting and handshake enforcement

- `powertamer-ui --mock-pipe=<tag>` targets the pipe for the current session and canonical tag
  and requires `welcome.mode == "mock"`. A canonical Settings launch targets the real pipe and
  requires `welcome.mode == "real"`. Verify the expected mode on initial connection and every
  reconnect, before exposing or dispatching writes. Close the connection and leave writes
  unavailable if the mode is missing, invalid, or mismatched. Each launch stays bound to its
  selected target, with no fallback across namespaces or tags. After a disconnect, require a
  valid handshake and a fresh snapshot and write revisions before re-enabling writes. Never
  replay interrupted writes automatically.
- Scope UI single-instance activation and persistent WebView2 user-data directories to the mock
  session and canonical tag in the current user's storage. Choose the target before looking for an
  existing window or initializing WebView2. A mock launch may activate only its own target's window
  and may use only that target's profile. The real Settings window and other mock targets each use
  their own activation and profile identities.
- The settings UI stays a thin client under [ADR 0001](0001-ui-stack.md) and
  [ADR 0006](0006-contracts-protocol-mock.md). `powertamer-ui.exe` must never spawn or manage a
  `powertamer.exe --mock` child process. A development helper script may start the paired mock
  core and UI together using the same canonical tag.

### 3. Opt-in mock tray

- `powertamer --mock` remains headless by default so CI and automated Playwright runs leave the
  notification area clear. Add `--tray` to enable the mock notification-area icon and popup menu.
- Each mock tray registers through `Shell_NotifyIconW` using its own hidden window and `ICON_ID`
  pair, without a colliding `NIF_GUID`. Windows displays and cleans up each icon independently
  of the resident core.
- All tray menu state and actions use in-memory state or mock targets. This includes tier pause
  and override, keep-awake, simulated autostart, locale, and Quit. Settings launches the sibling
  `powertamer-ui --mock-pipe=<tag>` for the same mock instance. Quit terminates only that mock
  process.
- The tooltip and menu header use localized `tray.*` keys under
  [ADR 0003](0003-interface-language.md), with an English source label such as “PowerTamer
  (Simulated)”. Both surfaces include the canonical tag when it differs from `default`.

### 4. Distinct visual identity

- **Mock tray glyph.** At 16, 20, 24 and 32 px, use a filled cube from the Fluent purple family
  that stays legible on light and dark taskbars. The fixed yellow lightning bolt (`#FCE100`)
  must contrast with the purple fill by at least `4.5:1`. Preserve the `tray-disabled` diagonal
  slash and the `badge-ring` cutout for all five badges (`Error`, `Warning`, `Readonly`, `Paused`,
  `KeepAwake`) under the [tray glyph composition rules](../../assets/icons/tray/README.md#composition-rule).
  At 16 px, the bolt and yellow `Badge::Warning` must be legible as separate shapes.
- **High Contrast.** Preserve the mock filled-cube and real wireframe-cube silhouettes under
  Windows Contrast Themes, including `hc-white`, `hc-black` and the runtime high-contrast palette.
  The silhouettes identify the two instances independently of hue.
- **Mock Settings shell.** A UI launched with `--mock-pipe` uses the same filled purple cube and
  fixed yellow bolt for its window and taskbar icon. The Settings shell displays a localized
  “Simulated data” banner across its views, including while the selected mock is disconnected.
- **Layer composition.** `tray/render.rs` currently uses `saturating_add` in `compose` to sum
  disjoint layers. Placing the interior fill under `line` and `accent` requires masked cutout
  layers or `source-over` alpha compositing.

### 5. Build-channel gate

- Use one shared, validated `POWERTAMER_BUILD_CHANNEL` input matching the channels defined in
  [ADR 0009](0009-releases-channels-updater.md). The core build script derives
  `POWERTAMER_BUILD_CHANNEL` from `VersionIdentity` and the release tag. The shared channel
  input across `powertamer`, `apps/ui/src-tauri`, and the Vite frontend asset and icon pipeline
  must agree with that resolved identity rather than acting as an independent override of release
  provenance. Release builds fail on missing or unknown channel metadata or on inconsistent
  channel, tag, or version metadata across core, Tauri host, and Vite outputs.
- Mock support is enabled in `local`, `pr`, and `dev`. Local development entry points supply
  `local` for debug builds and Vite development runs. An optimized local build is distinct from a
  published release and can opt into `local` explicitly without changing release provenance. Mock
  support is determined by the selected channel independently of Git branch names. Pure frontend
  unit and browser suites retain fast offline, test-only fixtures. Live Settings integration tests
  use the named-pipe boundary.
- Compile mock support out of `stable`. The assembled bundle contains no `--mock`, `--mock-pipe`,
  `--mock-state`, or mock `--tray` support, mock UI redirection, mock tray or window icon assets,
  or frontend code, assets, or catalog entries for the “Simulated data” banner. Stable Settings
  targets only the canonical real-core pipe.

### 6. Mock side-effect boundary

- Select the mock capabilities before initializing the core or Settings shell. Supply fake
  adapters and in-memory state at their boundaries so the mock core, tray, and Settings window
  never initialize or call real product adapters. Apply this rule throughout startup, operation,
  reconnect, and shutdown.
- Mock mode produces zero side effects on real PowerTamer configuration, logs, journals,
  registry state, autostart, hardware, power plans, updater, elevated helper, or recovery. It
  never opens the real configuration, log, or journal stores, changes Windows settings, calls
  DDC/CI or `PowerSetRequest`, starts the updater or elevated helper, or runs real recovery.
  Mock autostart controls use simulated state without querying or modifying the real Run key
  or scheduled tasks. The mock “Open log folder” action is unavailable and has no access to
  real logs.
- Mock mode may read Windows presentation settings required for UI rendering (such as system theme,
  Contrast Themes, text scale, and system fonts), without opening real PowerTamer stores or
  product mutation adapters.
- WebView2 may persist its runtime and cache data inside the mock target's isolated profile.
  Mock configuration and simulated product state stay in memory.

## Rejected

- **Auto-spawning `powertamer --mock` inside `powertamer-ui.exe`.** This blurs process ownership
  and couples Tauri startup to the mock server's lifecycle.
- **Bypassing named pipes with an in-process TypeScript or Rust UI mock** *(ADR 0022, 2026-12-11,
  allows a mock-only exploration adapter for unpromoted experiments only; this rejection stands for
  integrated features)*. This leaves pipe framing, reconnects, peer verification and tray behavior
  untested in live integration runs.
- **Enabling the tray by default under `--mock`.** This clutters the notification area during
  headless development and CI fixture runs.
- **Shipping `--mock-pipe` in `stable` behind a runtime flag.** This risks exposing the
  “Simulated data” banner to end users.
- **Adding a side-by-side `--observe-only` real-core mode.** Real OS sensor ownership and yield
  semantics (#45 and #131) require a separate decision if that mode is needed.

## Consequences & Claims to verify at implementation

- **Coexistence, Settings, and Quit.** Run live-window Playwright coverage in `local` and `dev`
  configurations on Windows 11 with a resident real core and mock cores tagged `tag-a` and `tag-b`
  in the same user session. Enable both mock trays and open Settings from all three trays.
  Confirm each launch opens or focuses only the matching window, each mock uses its own WebView2
  profile, writes change only the selected mock, and Quit stops only the selected mock core.
  Verify a headless mock never registers a tray icon.
- **Target validation.** Start a second `tag-a` core and repeat with `TAG-A`. Both launches must
  fail without disturbing the existing targets. Launch Settings with `TAG-A` and verify it uses
  the `tag-a` pipe, window, and profile. Reject empty, overlong, non-ASCII, and separator-containing
  tags on both the core and UI. Inject a failed Windows session-ID lookup on both mock startup
  paths and confirm no pipe fallback, tray registration, or window activation.
- **Handshake and reconnect.** Test both expected modes against matching, missing, invalid, and
  mismatched `welcome.mode` values on initial connection and on reconnect. Verify rejection leaves
  writes unavailable and tries no other namespace or tag. Drop each valid connection, reject writes
  carrying pre-disconnect evidence, and verify writes resume only after matching mode validation and
  a fresh snapshot. Confirm interrupted writes are never replayed.
- **Side effects.** Check process-attributed access and adapter calls through startup, Settings and
  tray actions, failed connection, reconnect, and shutdown. Verify real config, logs, and journals
  stay unopened by mock processes. Verify zero real registry, autostart, Windows settings, or
  hardware mutations and zero updater, helper, or recovery calls. Exercise autostart and “Open log
  folder” and verify zero access to the real Run key, tasks, or logs. Check that any WebView2
  runtime and cache writes stay in the selected mock profile.
- **Tray lifecycle and accessibility.** Reopen a tray menu after closing it and after restarting
  Explorer. Verify stale Windows UI Automation (UIA) provider tokens cannot invoke Settings, Quit,
  or other commands. Verify Explorer restart re-registers each live tray icon exactly once with
  the correct identity and routing, and leaves headless mocks without an icon.
- **Rendered icons.** Inspect actual 16 px tray icons on light and dark taskbars and under Windows
  Contrast Themes, including `hc-white`, `hc-black`, and the runtime palette. Measure at least
  `4.5:1` contrast between the rendered purple fill and `#FCE100` bolt in light and dark. Check
  contrast with the theme colors when remapped, and verify the mock filled cube stays distinct
  from the real wireframe, the bolt stays distinct from `Badge::Warning`, and the disabled slash
  and badge cutout remain legible.
- **Assembled stable bundle.** In CI, verify missing and unknown channel metadata fail release
  builds and mismatched outputs fail bundle assembly. Inspect the assembled `stable` bundle's
  executables, resources, and packaged frontend assets for exclusion of the mock CLI flags,
  redirection, icons, and banner. Smoke-test that mock flags cannot select a mock target and that
  normal Settings launches use the real pipe.
