# ADR 0018: Isolated mock core and tray instance

- Status: proposed
- Date: 2026-12-07
- Partially supersedes: section 2 (mock pipe name) and extends sections 3 and 5 of
  [ADR 0006](0006-contracts-protocol-mock.md)
- Builds on: [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md),
  [ADR 0005](0005-mutation-journal.md), [ADR 0006](0006-contracts-protocol-mock.md),
  [ADR 0009](0009-releases-channels-updater.md)
- Issues: #180 (this ADR), #50, #14, #63, #133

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
notification-area tray (#14, #63, #133). The two instances must be unambiguous, and simulated
controls must be isolated from real Windows settings and hardware.

## Decision

### 1. Isolated mock named-pipe namespace

- The real core has exclusive use of `\\.\pipe\PowerTamer.Core.v1.s<session_id>` and its
  `\\.\pipe\PowerTamer.Core.v1.s-unknown` fallback.
- Mock cores listen on `\\.\pipe\PowerTamer.Mock.v1.s<session_id>.<tag>`. The
  `--mock-pipe=<tag>` option defaults to `default` when omitted in mock mode. Reject tags that
  fail the full ASCII pattern `[a-zA-Z0-9_-]{1,32}`. Distinct pipe names allow parallel UI,
  Playwright and tray tests alongside a resident real core.
- Apply all [ADR 0006 section 2](0006-contracts-protocol-mock.md#2-versioned-named-pipe-protocol--hardening-15)
  transport hardening to mock pipes, including the user-SID-only DACL, `PIPE_REJECT_REMOTE_CLIENTS`,
  `FILE_FLAG_FIRST_PIPE_INSTANCE` on the initial listener, and peer executable path verification.
  A `powertamer-ui.exe` connects only to the sibling `powertamer.exe`.
- A mock instance must never acquire the canonical real-core single-instance lock
  (`singleton.rs`), access real hardware or power plans, call DDC/CI or `PowerSetRequest`, or
  access Windows autostart (`HKCU\...\Run`), `core.log`, or `%LOCALAPPDATA%\PowerTamer\journal\`.

### 2. UI client targeting and handshake enforcement

- `powertamer-ui --mock-pipe=<tag>` validates the same tag and selects that mock pipe. On every
  handshake, including reconnects, it requires `welcome.mode == "mock"`. It closes the connection
  if the peer reports real mode or fails to confirm mock mode. A mock-targeted UI never falls back
  to the canonical real-core pipe.
- The settings UI stays a thin client under [ADR 0001](0001-ui-stack.md) and
  [ADR 0006](0006-contracts-protocol-mock.md). `powertamer-ui.exe` must never spawn or manage a
  `powertamer.exe --mock` child process. A development helper script may start the paired mock
  core and UI together.

### 3. Opt-in mock tray

- `powertamer --mock` remains headless by default so CI and automated Playwright runs leave the
  notification area clear. Add `--tray` to enable the mock notification-area icon and popup menu.
- Each mock tray registers through `Shell_NotifyIconW` using its own hidden window and `ICON_ID`
  pair, without a colliding `NIF_GUID`. Windows displays and cleans up each icon independently
  of the resident core.
- All tray menu state and actions use in-memory state or mock targets. This includes tier pause
  and override, keep-awake, simulated autostart, locale, the log folder action, and Quit. Settings
  launches the sibling `powertamer-ui --mock-pipe=<tag>` for the same mock instance. Quit
  terminates only that mock process.
- The tooltip and menu header use localized `tray.*` keys under
  [ADR 0003](0003-interface-language.md), with labels such as “PowerTamer (Simulated)” in English
  and “PowerTamer (Simulé)” in French. Both surfaces include the tag when it differs from `default`.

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
- **Mock UI window and taskbar icon.** A UI launched with `--mock-pipe` uses the same filled purple
  cube and fixed yellow bolt for its window and taskbar icon, paired with the localized “Simulated
  data” banner (#133 SH4).
- **Layer composition.** `tray/render.rs` currently uses `saturating_add` in `compose` to sum
  disjoint layers. Placing the interior fill under `line` and `accent` requires masked cutout
  layers or `source-over` alpha compositing.

### 5. Build-channel gate

- Use `POWERTAMER_BUILD_CHANNEL` to gate mock support at compile time, following the channel
  definitions in [ADR 0009](0009-releases-channels-updater.md). Enable `--mock`, `--mock-pipe`,
  `--tray` in mock mode, UI mock pipe redirection, and mock visual assets in `local`, `pr` and
  `dev` builds.
- Compile mock support out of `stable` builds released from `main`. Their pipe connection always
  targets the canonical real-core namespace. Their binaries and bundles exclude mock tray and
  window icons and all paths that can surface the “Simulated data” banner (#133 SH4).

## Rejected

- **Auto-spawning `powertamer --mock` inside `powertamer-ui.exe`.** This blurs process ownership
  and couples Tauri startup to the mock server's lifecycle.
- **Bypassing named pipes with an in-process TypeScript or Rust UI mock.** This leaves pipe
  framing, reconnects, peer verification and tray behavior untested.
- **Enabling the tray by default under `--mock`.** This clutters the notification area during
  headless development and CI fixture runs.
- **Shipping `--mock-pipe` in `stable` behind a runtime flag.** This risks exposing the
  “Simulated data” banner to end users.
- **Adding a side-by-side `--observe-only` real-core mode.** Real OS sensor ownership and yield
  semantics (#45 and #131) require a separate decision if that mode is needed.

## Consequences & Claims to verify at implementation

- In both `local` and `dev` configurations, run `live-window.playwright.js` with a resident real
  `powertamer` core active in the same Windows 11 user session. Confirm the mock UI connects to
  its selected tag and rejects a real-mode handshake. Exercise the mock tray alongside the real
  tray, and verify Settings targets the selected mock, Quit leaves the real core running, and
  simulated actions leave Windows settings and hardware untouched.
- Check the tray glyph at 16 px on light and dark taskbars and under Windows Contrast Themes.
  Verify bolt contrast, separation from `Badge::Warning` and the filled-cube silhouette.
- Add a CI build test confirming `stable` release compilation excludes mock pipe redirection,
  mock CLI flags, mock icon assets, and code paths for the “Simulated data” banner.
