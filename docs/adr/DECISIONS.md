# Consolidated Architecture Decisions

A derived, non-normative digest of the accepted ADRs as they stand today, with superseded rules
removed. Use it to find the decisions that bear on a task without following supersession chains
across files.

> **Read before relying on it.** This digest is a navigation and context-compression aid. Before
> implementing or reviewing behavior governed by an ADR, read the linked original sections and
> their applicable amendments and supersessions. Never use the digest alone as authorization to
> implement behavior, relax a guard or resolve a disagreement. When the digest and an ADR
> disagree, the ADR governs and the digest is corrected.

- It summarizes accepted design, not implemented or verified behavior. Implementation status
  lives in issues and in the root `README.md`.
- Proposed ADRs are not in force. They are listed under [Proposed](#proposed) only.
- A pull request that adds, accepts, supersedes or amends an ADR updates this file in the same
  pull request, following the authoring and review rules in
  [AGENTS.md](../../AGENTS.md#sources-of-truth). CI fails otherwise.
- "First official release" replaces the older `v0.1.0` point-in-time wording; "v0.1" still names
  a technical baseline ([ADR 0021 §4](0021-dev-before-first-release.md#4-release-anchored-wording-in-earlier-decisions)).

Last aligned with ADR 0044, ADR 0045 (accepted 2026-12-24), ADR 0046 (accepted 2026-12-26) and
ADR 0047 (accepted 2026-12-27).

## ADR status and later changes

The [ADR index](README.md) gives dates, dependencies, what each ADR supersedes and its issues.
This table adds the reverse view: which later ADRs change each one, and how. "Conditionally"
marks a change that is accepted but not yet in effect.

| ADR | Status | Later changes (kind, sections) |
|---|---|---|
| [0001](0001-ui-stack.md) Settings window stack | accepted | Partially superseded by 0017 (Decision, Icons row); partially superseded by 0023 (Context, settings-window wording) |
| [0002](0002-css-architecture.md) CSS architecture | accepted | Partially superseded by 0017 (Decision, icon paragraph, for symbol glyphs only); amended by 0026 (Decision, versioned primitives only: one stylesheet per version, `index.css` imports the selected one) |
| [0003](0003-interface-language.md) Interface language | accepted | Open library and format question settled by 0010; partially superseded by 0043 (Languages and catalogs, first bullet: scope limited to left-to-right languages; Checks, first bullet: missing messages, for languages other than English and French); extended by 0043 (Runtime, locale resolution: script) |
| [0004](0004-tier-state-machine.md) Tier state machine | accepted | Amended by 0008, 0013, 0014, 0015 (alignment notes in Context); partially superseded by 0016 (§1 default `Active` baseline, through 0016 §7); conditionally amended by 0011 (§1 Away display policy and HPD, once 0011's replacement ships); amended by 0035 (startup resolution: `--start-paused` resolves the first tier as paused) |
| [0005](0005-mutation-journal.md) Mutation journal | accepted | Extended by 0016 (persistent mutations beyond monitors, including the Deferred section); amended by 0012 (§2, optional `connection` evidence); partially superseded by 0012 (§3, restore-only exception for a missing exact identity); partially superseded by 0016 (§6, uninstall deletion default); partially superseded by 0019 (§§3–4, recovery evidence); partially superseded by 0030 (scoped interactive exception: user-confirmed, position-only layout edits create no restore ownership while existing records, fences, and recovery priority remain in force); conditionally amended by 0011 (Context, §1 model exceptions, §3 quirk trigger, §7 model fields, once 0011's replacement ships); extended by 0035 (§4 shared quit routine with outcome and `require_clean`); partially superseded by 0035 (§§2, 3, 6 command names become `pwrtmr restore-owned` and `pwrtmr forget`) |
| [0006](0006-contracts-protocol-mock.md) Contracts, protocol, mock | accepted | Partially superseded by 0007 (Context, separate elevated executable; also scopes the §4 sole-journal statement to v0.1 monitors); amended by 0008, 0013, 0014, 0015 (alignment notes); partially superseded by 0016 (§4, sole-journal statement scoped to v0.1 monitors); partially superseded and extended by 0018 (§2 mock pipe naming and session-ID fallback; extends §§2, 3, 5); partially superseded by 0019 (§3 badge precedence and tray menu); partially superseded and extended by 0020 (§§1, 3 closed value sets; extends §1 keep-awake observations, §2 write outcomes); partially superseded and extended by 0022 (§5 UI-side mock prohibition, for unpromoted exploratory content only; extends §2 mock handshake); extended by 0030 (`monitors` layout write action, typed outcomes, conformance mock support, and monitor-gate fencing); amended by 0032 (alignment note: active `lighting` section); extended by 0037 (§2 `signals` on `events.subscribe`, `hardware.describe`, `telemetry.sample` payload, `telemetry_signals` capability); conditionally amended by 0011 (§1 monitor off command, §5 fixtures, once 0011's replacement ships); amended and extended by 0035 (§§1–2 `core.quit`, `core.open_ui`, saved snapshots, `pwrtmr` client, internal channel, new reasons, `log.line`; §3 second-launch rule only for a launch without arguments, `second_launch` setting); extended by 0040 (§2 three parts per connection, telemetry aliases act on the telemetry part only, per-part queue drops, `subscription_id` in samples) |
| [0007](0007-elevated-helper.md) Elevated helper | accepted | — |
| [0008](0008-process-rules.md) Process rules | accepted | Amended by 0014 and 0015 (§6) |
| [0009](0009-releases-channels-updater.md) Releases and updater | accepted | Partially superseded by 0007 (Context, §3 helper packaging and trust boundary); partially superseded by 0016 (§3 drain and schema ceilings cover every journal); partially superseded by 0019 (§3 hard safety gate 4); partially superseded and extended by 0021 (§2 activation staging and the tied §1 bump rules, until the first official release; extends §1 build identity and §2 promotions); amended by 0025 (§2 `dev-channel` keeps the latest 10 builds; §3 update modes and user-confirmed downgrade); amended by 0027 (§3 channel switching and signed manifest capabilities); narrowly amended by 0029 (§3 explicit `local` -> signed channel transition waives only `non_release_build` / running-version comparison); amended by 0034 (§3 install directory is the installer's recorded folder, swap limited to `files[]`, package stays the ZIP); amended by 0036 (§3 checks while a build is staged, a refused install keeps it staged, strict `capabilities` identifiers, `update_disk_full` and `update_file_error` for local file failures, `SHA256SUMS.txt` not read by the updater); amended by 0035 (§1 `pwrtmr --version`; §3 `pwrtmr` takes no `update.lock`, step 3 runs the shared quit routine in process, `update_stop=quit_anyway` level); amended by 0038 (§3 resident install: drain and quit routine before the exclusive `update.lock`, shared lease taken back within 5 s or `update_lock_lost`, UI and installed mocks hold a shared lease, non-blocking lock-order exception); partially superseded by 0044 (§3, for a source install only: signature, signed manifest, `local` refusal and running-version comparison; some refusals and gates once its clean stop has failed; `non_release_build` for one confirmed revert from a source build); amended by 0047 (§3 `tools\pt-build.exe` takes no `update.lock`; an active source build is ended before any file is replaced) |
| [0010](0010-message-catalogs.md) Message catalogs | accepted | Partially superseded by 0043 (Decision, Build-time checks: missing keys, for languages other than English and French; Win32 text, for right-to-left languages only); extended by 0043 (Decision, Catalog and formatting locales: script) |
| [0011](0011-monitor-capabilities.md) Monitor capabilities | accepted; its replacement and the amendments it makes take effect only once that replacement ships | Extended by 0030 (interactive position-only Windows layout writes via `SetDisplayConfig` under strict recovery admission/dispatch priority and coexistence qualification); partially superseded immediately by 0031 (§1 last bullet second paragraph and §2 storage sentence: Windows facts, read-only per-code VCP probes under separate `probe_consent` and §§3, 5 guards, and local storage; §1 capabilities-string ban widened to high-level calls and user requests; `0xD6`/`0x10` writes, §2 learning, §§3–5, and storage/privacy stand); conditionally partially superseded by 0039, in effect when #464 ships (§1 model table as a source; §2 forced-mode vetoes, v1 intent file meaning and failed evidence save for a forced mode; §3 session risk acceptance replaced by a persistent forced mode; §4 forced Hard off and explicitly enabled pre-timeout Off conditions; §5 timing and migration: before the first release, no build migrates) and by 0045, in effect when #464 ships (§4 yield to display requests and presentations, for the pre-timeout Off at lock and the Off after Windows' own display-off only) |
| [0012](0012-connector-scoped-monitor-recovery.md) Connector-scoped recovery | accepted | Amended by 0019 (Consequences and §2, hardware result and exact-identity follow-up timing) |
| [0013](0013-collection-layer.md) Collection layer | accepted | Amended by 0008, 0014, 0015 (alignment notes in Context); extended by 0037 (§1 CPU frequency, parking, topology, memory and vendor-neutral GPU sources; §2 signal selection, accepted rate, hardware description) |
| [0014](0014-profiles.md) Profiles | accepted | Extended by 0015 (registers the `fans` profile type under §§1–5) |
| [0015](0015-fans.md) Fans and sensors | accepted | — |
| [0016](0016-persistent-mutations.md) Persistent mutations | accepted | Partially superseded by 0030 (§§1–4, scoped interactive exception for user-confirmed, position-only Windows layout edits only); partially superseded by 0032 (§§1, 2, 4, OpenRGB profile loads only: base-profile restore target, unconfirmable loads, debt kept across session end and update; machine-scope gate replaced by console-only); partially superseded by 0044 (§4 update: drain and deferral, for a failed monitor restoration or a monitor command in flight only, once the clean stop of a source install has failed) |
| [0017](0017-icon-sources.md) Icon sources | accepted | — |
| [0018](0018-isolated-mock-instance.md) Isolated mock instance | accepted | Amended by 0022 (§§1–5, mock profile, identity and exclusion); extended by 0028 (§§2–3, core-owned in-app mock launcher in developer mode); extended by 0029 (§§1–6, Preview Manager, identity-derived comparison tags, full-digest handshake verification, and `bin\` / `update.lock` separation) |
| [0019](0019-monitor-loss-at-return.md) Monitor loss at return | accepted | — |
| [0020](0020-real-core-contract-extensions.md) Real core contract extensions | accepted | — |
| [0021](0021-dev-before-first-release.md) `dev` before the first release | accepted | Narrowly amended by 0029 (§2, explicit user-confirmed `local` -> signed channel transition once official channels are published under §3) |
| [0022](0022-mock-profiles.md) Mock profiles | accepted | Extended by 0028 (§§1–3, explicit in-app conformance/exploratory launcher in developer mode); extended by 0029 (§§1–3, manifest-constrained profile selection for multi-source preview comparisons) |
| [0023](0023-main-application-interface.md) Main application interface | accepted | — |
| [0024](0024-tray-menu-composition.md) Tray menu composition | accepted | — |
| [0025](0025-update-modes-pinning-downgrade.md) Update modes, pinning and downgrade | accepted | Amended by 0027 (§3 retained-list selection requires developer mode and the revert confirmation discloses a Stable target without the interface); amended by 0035 (§4 installer code 2 meaning; a manual install's hook restarts a core it ended); amended by 0038 (§4 no restart after a user quit that abandons the install; one residual lock case); amended by 0044 (§3 a revert from a source build to the signed build it replaced also waives `non_release_build`; §4 who starts the core again after a forced stop of a source install) |
| [0026](0026-component-version-selection.md) Build-time selection of component versions | accepted | — |
| [0027](0027-developer-mode-gates-channel-switching.md) Developer mode gates channel switching | accepted | Extended by 0028 (`developer_mode` on mock-capable real cores also gates the in-app mock launcher); extended by 0029 (`developer_mode` also gates the Preview Manager without granting silent approval, and gates `Dev` target selection in explicit `local` -> signed transitions); extended by 0044 (`developer_mode` also gates a source install over an installed core, on every channel) |
| [0028](0028-in-app-mock-launcher.md) In-app isolated mock launcher | accepted | Extended by 0029 (§§1–5, Preview Manager multi-source `pt-build` orchestration, two-stage approval, identity-derived comparison tags, and `update.lock` independence) |
| [0029](0029-pr-mock-preview-launcher.md) Build manager, multi-source mock preview launcher, and dual-mode installation | accepted | Amended by 0034 (§5 install directory, and how §§3–4 read `bin\`); amended by 0044 (§1 core updater gates and §5 `-FromSource` over an installed core: installed by the core, one approval for build and replacement, merged commits only, developer mode, ordered stop); partially superseded by 0047 (§3 "Never auto-compile" and draining on normal quit, §2 step 5 and §4 Gate 1, for opt-in background preparation of merged `dev` commits only); amended by 0047 (§§2, 4, 5 bundled `pt-build.exe`, managed Git mirror, source updates from `General -> Updates`) |
| [0030](0030-monitor-layout-write.md) Monitor layout write | accepted | — |
| [0031](0031-monitor-facts-and-vcp-probes.md) Monitor facts and VCP support probes | accepted | Conditionally partially superseded by 0039, in effect when #464 ships (§5 first bullet: the model table as a safe source) |
| [0032](0032-openrgb-lighting-rules.md) OpenRGB lighting rules | accepted | Amended by 0035 (§6 stop intent in the shared routine) |
| [0034](0034-update-in-installer-folder.md) Updates in the installer's folder | accepted | Amended by 0035 (Context installer hook ordered stop, restart and uninstall restore; §2 `files[]` may name `cli\pwrtmr.exe`); amended by 0044 (§§1–3 a source package as a second kind of update package); amended by 0047 (§2 `files[]` may name `tools\pt-build.exe` on `local` and `dev` builds; an active source build is ended first) |
| [0035](0035-command-line-client.md) Command-line interpreter `pwrtmr.exe` | accepted | Amended by 0038 (§5 which quits join an updater-owned stop, held quits during Phase 2); extended by 0042 (§8 `hardware` command and signal selection on `watch`); amended by 0044 (§3 two internal requests for a source install, one that takes the exclusive lock; §5 the ordered stop also serves `install.ps1 -FromSource`); amended by 0047 (§§5, 11 the installer hook also ends an active source build, following `install_stop`); extended by 0047 (§14 parity for source preparation) |
| [0036](0036-updater-staged-build-and-capability-names.md) Staged builds and capability names | accepted | Amended by 0038 (§1 checks refused while an install drains, swaps or rolls back); amended by 0044 (§§1–2 a source package is never the staged build) |
| [0037](0037-processor-graphics-observation.md) Processor and Graphics observation | accepted | Partially superseded and extended by 0040 (§3 telemetry without `signals` refused, `not_listed`, accepted interval per delivered signal, per-signal admission, telemetry stale bound); amended by 0041 (§1 GPU temperature of a hybrid laptop's dedicated adapter that drives no display is withheld per adapter) |
| [0038](0038-resident-update-lock-transition.md) Resident update lock transition | accepted | Amended by 0044 (§3 package checks in place of the signature and a second way into Phase 2, §5 the script's ordered stop, for a source install only); amended by 0047 (§1 `tools\pt-build.exe` without `update.lock`; §§3, 5 the core ends an active source build before an update, or refuses) |
| [0039](0039-per-instance-monitor-management.md) Per-instance monitor management and user override | accepted; takes effect when #464 ships | Partially superseded by 0045, in effect when #464 ships (§4 yields to display requests and presentations, pre-timeout Off at lock only); extended by 0045 (§2 one more setting per monitor and §6 the same setting in the interface and `pwrtmr`, with #536; §3 inhibitor rules for the pre-timeout Off at lock and the Off after Windows' own display-off) |
| [0040](0040-telemetry-subscriptions.md) Telemetry subscriptions next to a connection's other topics | accepted | — |
| [0041](0041-hybrid-gpu-temperature.md) GPU temperature on hybrid laptops | accepted | — |
| [0042](0042-pwrtmr-hardware-and-signals.md) `pwrtmr hardware` and signals on `watch` | accepted | — |
| [0043](0043-any-script-and-lagging-translations.md) Any script and direction, and translations that may lag | accepted | — |
| [0044](0044-source-install-through-core.md) Source build installed by the running core | accepted | Partially superseded by 0046 (Consequences, last item only: the two real-PC checks before #300 is written); extended by 0046 (§2 where installed version and commit are read; §4 entry point, probe timing, and outside-install-folder refusal); partially superseded by 0047 (§1 a prepared candidate is kept, §2 separate approvals to build and to replace, for builds prepared through the core only); amended by 0047 (§1 Limits, bundled `pt-build.exe`; §4 the script also ends an active source build) |
| [0045](0045-display-requests-at-lock.md) Display requests at lock | accepted; takes effect when #464 ships, its setting with #536 | — |
| [0046](0046-source-install-gates.md) Source-install entry point and Smart App Control gate timing | accepted | Amended by 0047 (§1 agents may ask the running core, probe scope, `expected_package_digest`, trials (a) and (b) split) |
| [0047](0047-background-source-preparation.md) Opt-in background source preparation, bundled build tool, and durable source candidate | accepted | — |

## Process and repository

- `dev` is the default branch and the target of every routine pull request. `main` is the trusted
  dogfood line, changed only by `dev -> main` promotions or hotfixes merged back to `dev`, with
  merge commits and owner approval. [ADR 0021 §1](0021-dev-before-first-release.md#1-activate-dev-before-the-first-official-release)
- Before the first official release: the workspace version stays `0.1.0`, no promotion carries a
  tag or bump, and nothing is published (no GitHub Release, `dev-channel` or manifest). The owner
  chooses the first release's number and activates publication explicitly.
  [ADR 0021 §§2–3](0021-dev-before-first-release.md#2-versions-and-build-identity-before-publication)
- From the first official release on, ADR 0009's version and branch rules apply in full: one
  SemVer in the root `Cargo.toml` synchronized with Tauri and `package.json`, `0.x` until the
  owner approves `1.0.0`, `dev` bumped to the next `MINOR` after each promotion, no permanent
  `canary` branch, no Authenticode during `0.x`.
  [ADR 0009 §§1–2](0009-releases-channels-updater.md#1-versioning-and-build-identity)
- The build channel comes from provenance, not the branch: `stable` for a `v*` tag, `dev` for CI
  builds of untagged `main` or `dev` commits, `pr`, and `local`. Every build records its commit and
  dirty state. [ADR 0021 §2](0021-dev-before-first-release.md#2-versions-and-build-identity-before-publication)
- `priority:p0` means safety, recovery or reliability work for the dogfood baseline. No milestone
  holds a release scope until the owner opens one.
  [ADR 0021 §5](0021-dev-before-first-release.md#5-priorities-and-milestones)

## Settings window and visual design

- Tauri 2 on evergreen WebView2, Windows 11 only; Svelte 5 runes with strict TypeScript and Vite;
  plain modern CSS with no Tailwind; about a dozen in-house components on native HTML; uPlot for
  charts; Mica, native title bar, runtime accent ramp and Segoe UI Variable; strict local CSP with
  Trusted Types, no `{@html}`, no remote content. The UI's Rust side is the only pipe client.
  [ADR 0001](0001-ui-stack.md#decision)
- `powertamer-ui` is the shared, on-demand main application interface, not a settings-only
  window; Windows Settings is a pattern for preferences, not a universal layout model.
  Navigation and page patterns live in DESIGN.md and design briefs, not in ADRs. Stack,
  thin-client and on-demand rules are unchanged.
  [ADR 0023](0023-main-application-interface.md#decision)
- Icons are monochrome, from Segoe Fluent Icons (system font, never bundled) first, then bundled
  Fluent UI System Icons SVGs, then custom monoline SVGs. Glyphs are `aria-hidden` characters
  styled by a `.pt-*` rule; SVGs use the `.pt-icon` mask. No `Game` glyph for GPU.
  [ADR 0017](0017-icon-sources.md#decision)
- CSS has one owner per kind of rule, a single `@layer` statement in `index.css`
  (`reset, tokens, base, components, views, utilities`), tokens from WinUI 3 theme resources in
  `tokens.css`, flat `.pt-*` classes with `data-*` variants and native or ARIA state, exactly six
  utilities, and lint, architecture and token-sync checks.
  [ADR 0002](0002-css-architecture.md#decision)
- A component may have several reviewed versions (`v1`, `v2`, …) with the same stable ID, props
  contract, behavior and accessibility. `v1` keeps `.pt-<name>`; later versions use
  `.pt-<name>-v<N>`, `src/components/<name>/v<N>.svelte` and one stylesheet each. The manifest
  `components.manifest.ts` selects one version per build through Vite aliases, and `index.css`
  stays the only entry point. A build contains only the selected version; the gallery imports the
  others directly. Tests and contracts find components through `data-ui-component`,
  `data-ui-version` and `data-ui-slot`. Switching versions at runtime is not covered and needs
  its own ADR. [ADR 0026](0026-component-version-selection.md#decision)

## Tray menu

Accepted decision, not yet implemented (#206). It changes only how the menu is presented: items
(with those that later ADRs add, such as [ADR 0028](0028-in-app-mock-launcher.md)), order, labels,
actions, keyboard, dismissal, UI Automation and at-most-once dispatch stay as #171 built them.

- The core renders the tray menu popup with Windows.UI.Composition in a
  `WS_EX_NOREDIRECTIONBITMAP` window with a desktop window target, `DWMWCP_DONOTROUND` and the host
  backdrop brush; it does not call `DwmExtendFrameIntoClientArea` or set a system backdrop type.
  No XAML, WinUI, Windows App SDK or WebView, and no extra process or thread: the popup stays on
  the core thread with #171's lifetime and modal loop. While the menu is closed, no compositor,
  dispatcher queue controller, device, surface or window exists; keeping any of them needs
  measurements on the implementing pull request and the owner's approval there.
  [ADR 0024 §1](0024-tray-menu-composition.md#1-composition-renderer)
- The look matches the Windows 11 XAML `MenuFlyout`: WinUI acrylic over the host backdrop (no
  noise), clipped 1 epx inside the menu; a solid fallback (colors to confirm at implementation) when
  transparency effects are off, on Battery Saver and in a remote session, re-read while open; the
  WinUI directional shadow drawn without its caster, in transparent insets that do not count for
  position, hit testing, dismissal or UI Automation bounds; a translucent 1 epx
  `SurfaceStrokeColorFlyout` stroke over the shadow and the desktop, never an opaque color derived
  from the menu surface; in high contrast, no backdrop and no shadow, system colors only and a solid
  `COLOR_WINDOWTEXT` stroke; the 250 ms slide from behind the taskbar, none when Windows animations
  are off. [ADR 0024 §2](0024-tray-menu-composition.md#2-look)
- Rows are drawn with Direct2D on a Direct3D 11 device (WARP when no hardware device exists) and
  DirectWrite, with #171's font, metrics, icon sources and WinUI brushes. Focus and pressed states
  follow the WinUI menu item, and the implementing pull request lists any divergence. The layout also
  has to work from right to left
  ([ADR 0043 §1](0043-any-script-and-lagging-translations.md#1-languages-in-scope), #491).
  [ADR 0024 §3](0024-tray-menu-composition.md#3-content)
- The core tries composition, then #171's GDI and DWM renderer, then the classic
  `TrackPopupMenu` menu, with the same items. A renderer may fail only before an action is
  committed, after retiring its popup cleanly, and the core logs the failure stage. A device loss
  while open dismisses the menu; the next opening starts from composition again.
  [ADR 0024 §4](0024-tray-menu-composition.md#4-fallback-chain) Tests cover the fallback order and
  at-most-once dispatch across all three. The ADR 0018 mock tray uses the same renderer.
  [ADR 0024](0024-tray-menu-composition.md#consequences)
- It uses features of `windows` and `windows-core` (including `Graphics_Effects` and
  `Win32_System_WinRT_Graphics_Direct2D`) and the `windows-numerics` companion already in the lock
  file, no other crate. The implementing pull request names the added features.
  [ADR 0024 §5](0024-tray-menu-composition.md#5-dependencies)
- The implementation is accepted only after the measurements and checks the ADR lists: 100
  consecutive openings without failure or growth, the four contrast themes, 100, 150 and 200 %,
  mixed DPI, transparency off, Battery Saver, Remote Desktop, WARP only, device loss, an Explorer
  restart while the menu is open and Narrator across the slide, plus latency, memory and binary size
  against #171. [ADR 0024](0024-tray-menu-composition.md#claims-to-verify-at-implementation)

## Language and messages

- English is the source and French the first translation; both catalogs change in the same pull
  request and stay complete. Keys are namespaced by section, plurals live inside one key. No
  user-facing text in code; the core sends codes and data, never sentences.
  [ADR 0003](0003-interface-language.md#decision)
- Catalogs are Project Fluent files in `locales/<locale>/<section>.ftl`, read by `fluent-bundle`
  in the core and `@fluent/bundle` in the window. CI checks syntax, key sets and message
  signatures; only a language other than English and French may lack messages. A missing message
  falls back to English, then to the key, without crashing. The user's language choice, else the
  Windows language list in order, selects the catalog by BCP 47 matching; the core applies a change
  without restart.
  [ADR 0010](0010-message-catalogs.md#decision)
- Every script and direction is in scope: no code, layout or check assumes left to right, the Latin
  alphabet, spaces between words or two plural forms. A right-to-left language is offered only once
  the window (#486), the core's texts (#490) and the tray menu (#491) handle it; `pwrtmr` help stays
  in English for it until its console output is checked.
  [ADR 0043 §1](0043-any-script-and-lagging-translations.md#1-languages-in-scope)
- A catalog other than English and French may lack messages: each is shown in English, CI reports
  the share and never fails for it. In the window, visible text shown in English for a missing
  message carries `lang="en"` and `dir="ltr"`. A syntax error, a message English does not have or a
  different signature still fails in every language. A pull request that removes an English message,
  or changes its arguments or its meaning, deletes that message from the lagging catalogs.
  [ADR 0043 §2](0043-any-script-and-lagging-translations.md#2-other-languages-may-lag)
- Stable builds list such a language once at least 90 % of the messages shipped in stable builds are
  translated; that the count excludes mock and development messages is still to be verified (#493).
  Following Windows considers listed languages only. A language the user chose stays in use below
  the threshold, so its catalog stays in the build. Dev-channel and local builds also list languages
  that are not ready (below the threshold, or right to left before the conditions above are met),
  marked as incomplete and used only when chosen.
  [ADR 0043 §2](0043-any-script-and-lagging-translations.md#2-other-languages-may-lag)
- Matching completes a tag with its likely script, then takes the exact tag, else a catalog with the
  same language and script. It never exchanges two scripts. When following Windows, the next
  language of the list is tried, then English. A choice without a catalog gives English. The window,
  the core and `pwrtmr` give the same answer.
  [ADR 0043 §3](0043-any-script-and-lagging-translations.md#3-matching-a-language)
- The direction comes from the script of the catalog in use, never from a list of languages in code.
  The interface mirrors as a whole, except drawings of physical space, gauges, plotted axes, icons
  that do not show a direction, identifiers, paths and commands. In the window, a name from the
  system or the user keeps its own direction. On a Win32 surface, isolation marks are used for
  right-to-left languages only, once proven invisible there; where they show, the name goes on its
  own line or is left out.
  [ADR 0043 §§4–5](0043-any-script-and-lagging-translations.md#4-direction)
- Pseudo-languages check the interface without translations. They are development tools that
  RenderRail supplies for any host project, never offered to users.
  [ADR 0043 §6](0043-any-script-and-lagging-translations.md#6-verification-without-translations)

## Tiers and observation

- Three tiers, `Active`, `Away` and `Drowsy`, plus control states. Observed context, effective
  tier and control, desired settings and verified applied settings stay four separate layers; a
  selected tier is never proof of application. Unknown evidence is never positive presence.
  [ADR 0004 §1](0004-tier-state-machine.md#1-tier-contract-and-separation-of-concerns)
- `Away` keeps normal compute and may apply the unattended display policy. `Drowsy` adds only
  transient, reversible low-load restrictions, and GPU restrictions only when relevant GPU load
  is known. Neither tier enters S3, S0ix or Away Mode, breaks network or remote reachability,
  alters per-process rules or validated hardware baselines, or disables safety mechanisms.
  Stale, missing or failed evidence falls back toward normal performance, which is an intent and
  never reported as achieved when rollback failed.
  [ADR 0004 §§1, 8](0004-tier-state-machine.md#8-safety-and-requirements-on-adr-0005)
- Control precedence: `Shutdown > Disabled > Pause > Manual override > Remote-stream lease >
  Automatic`. Ownership yields and live-lease display yield apply at every level. Automatic
  transitions never go straight from `Active` to `Drowsy`.
  [ADR 0004 §3](0004-tier-state-machine.md#3-transitions)
- Inputs are event-driven (WTS, power broadcasts, raw input armed only while unattended); idle
  uses one-shot deadlines; Windows timeouts are read at use time, never hardcoded.
  [ADR 0004 §§2, 4](0004-tier-state-machine.md#2-independent-inputs)
- Event-driven by default; bounded adaptive sampling only where Windows emits no notification
  (this replaces spec Principle 6). Tier load sampling runs only while unattended.
  [ADR 0004 §5](0004-tier-state-machine.md#5-principle-6-superseded-adaptive-observation)
- Remote-stream leases hold full compute and yield display policy; bound leases hold a process
  handle, unbound ones default to 30 minutes, renewable to 4 hours; none is persisted.
  [ADR 0004 §2](0004-tier-state-machine.md#remote-multi-session-and-stream-lease-rules)
- Manual tier override is a debugging aid, never persisted, and never bypasses reachability,
  yields or fallbacks. Explicit sleep and hibernation are never blocked.
  [ADR 0004 §§7–9](0004-tier-state-machine.md#7-manual-tier-override-debugging)
- While the power management module is enabled, tiers write their owned values into the
  PowerTamer power scheme (see [Persistent mutations](#persistent-mutations-and-recovery)), not
  into the user's active scheme as-is. [ADR 0016 §7](0016-persistent-mutations.md#7-powertamer-power-scheme-owner-decision-2026-12-05-132)
- One collection layer per user session serves tiers, telemetry, widgets and process rules: one
  acquisition path per source, merged demand, sampling only for active demand, visible telemetry
  up to 1 Hz. Only suspend and shutdown stop all collection. Quiet `Active` without extra demand
  keeps 0 periodic wake-ups. [ADR 0013](0013-collection-layer.md#decision)
- Processor and Graphics observation uses documented user-mode sources only: ADR 0004 §5's PDH
  query (plus `% Processor Performance` and `Processor Frequency`), `GetSystemCpuSetInformation`
  for parked state, `GetLogicalProcessorInformationEx` for topology, `GlobalMemoryStatusEx` and
  `GetPerformanceInfo`, DXGI plus the `GPU Engine` and `GPU Adapter Memory` counters, and
  `D3DKMTQueryAdapterInfo` adapter performance data for GPU temperature; never `ntdll`. CPU
  temperature comes only from Cooling's sensor sources; otherwise it is unavailable. Visible pages
  default to 1 s and never sample faster than 1 Hz. Subscriptions select listed `telemetry_signals`;
  every value carries a fresh, stale, unavailable or incomplete state, never a substituted zero.
  [ADR 0037](0037-processor-graphics-observation.md#decision)
- GPU temperature on hybrid laptops: the temperature of a hardware adapter that drives
  no display (active `QueryDisplayConfig` path) is not read when the driver reports
  `HybridDiscrete` and the power platform role is mobile, slate or unknown, or when, on a
  multi-adapter mobile or slate machine whose adapter-type query fails, it is not the internal
  panel's adapter or that adapter cannot be identified; an adapter that drives a display, or any
  adapter on another role, is read.
  Withholding is per adapter inside `gpu.temperature` (no `celsius`, reason
  `hybrid_adapter_withheld`); the signal stays accepted with its demand. The adapter type is read
  once per hardware generation; role and display are re-read on display, session and resume
  changes. An advanced setting (default off, planned under #380, #474) allows the read. Whether
  the reads wake the GPU is to be verified by a tester with such a laptop.
  [ADR 0041](0041-hybrid-gpu-temperature.md#decision)

## Monitors

- New Off requires an opted-in instance, exact instance identity, writes only from the
  console-holding session and every journal guard. Records carry causation confidence (`confirmed`, `presumed`, `uncertain`), not
  proof of ownership. [ADR 0005 §1](0005-mutation-journal.md#1-ownership-confidence-pre-write-checks-and-yield)
- Until ADR 0011's replacement ships, the v0.1 model-quirk guards of
  [ADR 0005 §1](0005-mutation-journal.md#1-ownership-confidence-pre-write-checks-and-yield) and
  [§7](0005-mutation-journal.md#7-semantic-0xd6-verification-and-status) apply. Once it ships, monitors
  are identified per instance and connection, capabilities are learned from complete off/wake
  cycles, the user picks a desired mode and the core computes an eligible one, and the model table
  is retired. [ADR 0011](0011-monitor-capabilities.md#decision)
- **Per-instance management and user override (in effect when #464 ships; until then the model-table bullet above applies):** no model table decides what PowerTamer may
  do with a monitor, before the first release; advertised support comes from user declarations,
  Windows facts (not as DDC/CI support) and probed support, none of which authorizes a write.
  Each instance, bound to its identity and connection, has one choice (Leave to Windows by
  default, Standby, Hard off); a connection change or confirmed replacement goes back to Leave to
  Windows. Unattended Hard off needs a current three-observation wake Yes for that instance and
  connection or a forced Hard off; Standby evidence never qualifies it and a supervised trial
  authorizes only itself. A forced mode is a separate confirmed action (power button or another
  display within reach); it persists across restarts once saved, survives a contradiction with a
  notice and skips the re-test cooldown (setting to keep it); forcing Standby never allows Hard
  off; a failed save of the force blocks forced writes, a failed evidence save does not. It never
  lifts the capabilities-request ban, the written-code limit, restore and recovery, an
  unresolved prior Off, identity and continuity, one Off per lock with 60 seconds between attempts
  and a new lock after a core restart, the lease, explicit sleep, console ownership, the inhibitor
  rules in force for the Off trigger (next bullet), the ADR 0005 journal guards, or the ADR 0031
  probe exclusion list and guards
  ([§3](0039-per-instance-monitor-management.md#3-a-forced-mode-overrides-what-was-learned-and-persists)).
  The pre-timeout Off at lock is a separate choice that the user can enable before its wake path
  is verified; the rest of ADR 0011 §4 holds, except its yield to display requests and presentations
  (next bullet): no deadline when Never, `probable_local` wake, no Off over an unowned DPMS state.
  No build migrates anything: a clean install leaves every
  monitor to Windows; the owner's installation is set up once by hand, keeping the working build
  if identity, persistence or equivalence cannot be shown, with identifiers off Git; the version 1
  file keeps `opted_in` only for a Hard off choice. [ADR 0039 §§1–7](0039-per-instance-monitor-management.md#decision)
- **Display requests at lock (in effect when #464 ships, its setting with #536):** on a monitor where
  the user enabled the pre-timeout Off at lock, that Off is sent even when an application asks to
  keep the displays on or a presentation runs. The Off that follows Windows' own display-off is not
  checked against either. Every other new Off still yields to both, and every other veto stays,
  forced mode or not. The core logs whether a request was seen, not seen or unknown, never the
  application. A setting per monitor, off by default, makes PowerTamer hold back its own pre-timeout
  Off while a display request is seen or the state is unknown (presentations are not covered),
  checking again every 60 seconds while the session is locked and the displays are on; Windows can
  still turn the displays off. It is offered only once a test on Windows passes, with and without
  keep-awake (#536); if the test fails, it does not ship and the owner decides again. The owner
  reopens the default if the capture of #109 contradicts it.
  [ADR 0045 §§1–6](0045-display-requests-at-lock.md#decision)
- Recovery first targets the exact instance. Only when it is missing, and only in the resident
  core, may a record that authorizes owned restore permit one connector-scoped On write to exactly
  one live same-model candidate on the recorded adapter and target ID. This is conditional on
  every eligibility rule and veto in ADR 0012 §2, including an unambiguous live mapping and handle,
  non-contradicting connection and EDID evidence, and no other known instance of the same model in
  configuration or the journal (opted-out ones included). A non-On pre-read and an On read-back on
  the same handle are necessary, not sufficient. A record without connection evidence recovers by
  exact identity only, and offline restore (`pwrtmr restore-owned` under ADR 0035, today
  `--restore-owned`) always requires exact identity.
  [ADR 0012 §2](0012-connector-scoped-monitor-recovery.md#2-restore-when-the-exact-instance-is-missing)
- After a recorded disappearance of the exact instance in the same unresolved Off lineage, its
  fresh return on an active display path may resolve recovery as `resolved_by_active_path`
  without a DDC write. This is subject to every authorization, ownership, freshness and DDC-veto
  condition in ADR 0019 §1 (authorized unlocked local console, no remote session, live lease or
  shutdown, commit-time generation and journal checks, no current non-On read). A connector-only
  match cannot use this path. Unknown or ambiguous evidence, or a failed guard, retains the record.
  [ADR 0019 §1](0019-monitor-loss-at-return.md#1-record-disappearance-and-recognize-return)
- Exhausted loss, confirmed by fresh discovery, shows the error badge, a status line and one
  balloon per incident per core session. A cleared alert is not durable recovery: it authorizes
  neither a new Off nor automatic update apply. A new Off for the instance is blocked while its
  prior record is unresolved. The tray no longer offers "Turn monitors back on".
  [ADR 0019 §§2, 4](0019-monitor-loss-at-return.md#2-report-exhausted-loss)
- **Interactive Windows layout edits (`monitors` page):** behind an off-by-default setting, the
  Monitors page supports user-confirmed, position-only desktop layout edits via an explicit
  **Draft + Apply** flow (with required keyboard arrow moves and Cancel/Escape discarding the
  draft; pointer drags and single arrow presses never call `SetDisplayConfig`). First-implementation
  editing operates **exclusively in Windows pixel coordinates** (`layout_scale = "windows"`,
  1:1 with `DISPLAYCONFIG_SOURCE_MODE.position`); the physical-size view (`realSize`) stays
  read-only, with anchor-based physical editing kept as a planned future extension. Requests carry
  `expected_topology_generation` and stable live source identity (`adapter_luid + source_id`, active
  extended sources only; clone groups and inactive outputs disabled), allow valid negative
  coordinates, normalize only relative to primary `(0, 0)` without positive-coordinate shifting,
  and enforce server-side checked `i32` arithmetic, pairwise non-overlap, and a single connected
  component of positive shared-edge contact (PowerTamer policy, not Windows guarantee). The core
  enforces strict recovery admission/dispatch priority on the monitor gate (refusing new edits when
  recovery is pending/in flight, journal degraded, topology unstable/stale, or session disallowed;
  rechecking before Apply; never assuming an in-flight synchronous native call is cancellable;
  preserving actual native-call ownership, fencing conflicting work, reporting residual contention
  honestly, keeping P0 shutdown/recovery budgets bounded, and enabling layout writes only on
  qualified configurations), and applies via fresh `QueryDisplayConfig`, `SDC_VALIDATE` (no
  `SDC_SAVE_TO_DATABASE` or `SDC_ALLOW_CHANGES`), pre-apply recheck,
  `SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_SAVE_TO_DATABASE` (without
  `SDC_ALLOW_CHANGES`), and fresh post-apply read-back publishing the observed Windows layout and
  typed outcome (`verified | mismatch | unavailable | failed`, noting the unavoidable cross-process
  race). **Scoped interactive exception** to ADR 0016 §§1–4 and ADR 0005: a user-confirmed,
  position-only layout edit creates no restore ownership or journal entry; no automatic, scheduled,
  profile-, or tier-driven operation and no non-position setting (resolution, refresh rate,
  rotation, scaling, HDR/colour, input source, display disable/detach) may use this exception, and
  all existing monitor recovery records and fences remain in force.
  [ADR 0030 §§1–6](0030-monitor-layout-write.md#decision)
- **Monitor facts and per-code VCP probes (`#296`, `#16`, `#244`):**
  - **Capabilities-string ban:** PowerTamer never calls `GetCapabilitiesStringLength`,
    `CapabilitiesRequestAndCapabilitiesReply`, or high-level functions that rely on it (such as
    `GetMonitorCapabilities`), even on explicit user request, developer mode, or setting, because the
    documented kernel bugcheck (`0x139`) cannot be contained in user mode. Revisit only via a new
    ADR backed by a Microsoft fix note/KB or PowerToys lifting its mitigations tied to a Windows
    fix. [ADR 0031 §§1, 7](0031-monitor-facts-and-vcp-probes.md#1-the-ban-on-the-capabilities-request-stays-and-also-covers-a-users-request)
  - **Non-DDC Windows monitor facts:** Published from EDID, `root\wmi` (`WmiMonitorID`,
    `WmiMonitorBasicDisplayParams`, `WmiMonitorConnectionParams`,
    `WmiMonitorListedSupportedSourceModes`), `IDXGIOutput6::GetDesc1` (re-read on display change,
    never cached across one), and CCD advanced colour (`AdvancedColorInfo`), only after validating
    the live identity mapping (`absent` on ambiguous/mismatched mappings). Reliability codes stay
    honest (`reported`, `default` for missing/invalid EDID or clone sets, `estimated`, `absent`);
    `WmiMonitorBrightness` is read only for internal panels (external treated as unconfirmed, never
    claiming DDC/CI support). Serials stay strictly in local memory/private store; raw EDID, serials,
    device interface paths, and install-local hashes are forbidden in exported diagnostics,
    snapshots, or logs. Windows facts never authorize writes.
    [ADR 0031 §2](0031-monitor-facts-and-vcp-probes.md#2-monitor-facts-come-from-what-windows-already-exposes)
  - **Read-only per-code VCP probes, separate consent, and qualification gate:** Listed
    Control-area codes only (`0x10`, `0x12`, `0x60`, `0x62`, `0x14`, `0xD6`; never table or
    unlisted codes) are probed one code at a time via `GetVCPFeatureAndVCPFeatureReply`, yielding
    `read_responded | not_confirmed | excluded | unknown` (never wire `supported` or `unsupported`),
    with write qualification strictly distinct (`read_responded` never authorizes a write).
    Requires separate per-instance discovery-only consent (`probe_consent`, distinct from ADR 0011
    §4 management opt-in — neither grants the other), an explicit user discovery request per
    operation, zero bulk startup probes, and zero automatic epoch re-probing in v1 (epoch
    invalidation resets to `unknown`). Probes never write (`SetVCPFeature`, save-settings, and
    vendor-specific codes forbidden); writes beyond existing `0xD6`/`0x10` stay out of scope and
    require their own decision under `#296`, preserving ADR 0011's conditional activation and
    `0xD6`/`0x10` recovery semantics. Uses an explicit `Idle | InFlight { epoch } |
    TimedOutStillInFlight { epoch } | Fenced` state machine (logical timeout never cancels
    synchronous Win32 calls or releases ownership/marker; late results on changed epoch/fenced
    domain are rejected as stale), candidate hybrid per-adapter probe serialization with strict
    recovery admission/dispatch priority (no assumption that separate physical outputs have
    independent driver/I2C/DDC resources; residual contention fenced and reported
    `degraded`/`unavailable` honestly), and a three-state transport/configuration qualification gate
    (`unqualified` refuses ordinary probes regardless of consent; `qualification_experiment` runs
    only under a separate controlled protocol; `qualified` scoped strictly to relevant
    transport/driver/configuration, failing closed on changed/unknown evidence). Preventive
    exclusion list (`LTM2C02`, `GSM7714`) reports `excluded` with zero DDC/CI calls; each native
    call persists a fail-closed durable crash marker `(instance_hash, model_id, vcp_code)` cleared
    only after native return (an orphaned startup marker is a clue, not proof, disabling probing
    without disabling the Monitors page or P0 recovery and surfacing the suspect monitor/code for
    user review rather than silently auto-blacklisting).
    [ADR 0031 §§3–6](0031-monitor-facts-and-vcp-probes.md#3-ddcci-feature-support-is-probed-one-vcp-code-at-a-time)

## Persistent mutations and recovery

- The v0.1 monitor journal is one fail-closed JSON file per session under
  `%LOCALAPPDATA%\PowerTamer\journal\` with a per-user mutation gate; a journal that cannot be
  read or written blocks all DDC writes. Writes follow intent, recheck, write, outcome.
  [ADR 0005 §2](0005-mutation-journal.md#2-the-journal-and-cross-session-gate-for-v01)
- Native calls run off the message loop, one in flight per resource, with a single journal
  writer; `WM_ENDSESSION(TRUE)` cleanup is bounded to 1500 ms.
  [ADR 0005 §§4–5](0005-mutation-journal.md#4-shutdown-sleep-resume-and-fast-startup)
- Every other persistent mutation (process policy, Windows power policy, fans, others) follows
  ADR 0016: exact prior state, one serialized writer per journal, preflighted transactions with
  required and optional groups, and machine-wide exclusion for machine resources. Restore only
  while still owned and unchanged since PowerTamer's last verified write; unreadable or
  conflicting state stays unresolved and fenced. A machine-wide scope stays read-only until its
  cross-account gate passes its tests. OpenRGB profile loads are a scoped exception,
  console-only in place of that gate ([ADR 0032 §5](0032-openrgb-lighting-rules.md#5-ownership-and-recovery)).
  [ADR 0016 §§1–6](0016-persistent-mutations.md#decision)
- Windows power policy goes through one PowerTamer scheme, a copy of the user's active scheme
  where modules write only the settings they own. The module is active exactly when that scheme
  is active; a switch away by another actor disables it with a notification.
  [ADR 0016 §7](0016-persistent-mutations.md#7-powertamer-power-scheme-owner-decision-2026-12-05-132)
- Uninstall runs bounded offline restore under the same gates and reports verified, unverified
  or incomplete outcomes. With unresolved recovery it keeps the minimum local recovery store by
  default; export or a permitted discard happens only by explicit choice. It never removes a
  driver or helper still needed for unresolved manual fan handback before automatic handback is
  verified. Protected records and privileged cleanup follow ADR 0007's administrator maintenance
  path. An explicit forget discards only permitted core evidence, is never reported as recovery,
  and cannot clear protected evidence or bypass a live-write fence.
  [ADR 0005 §6](0005-mutation-journal.md#6-uninstall-56),
  [ADR 0016 §4](0016-persistent-mutations.md#4-ownership-and-lifecycle-recovery)

## Privilege boundary

- The core and UI never run elevated. Elevated roles are a protected Program Files copy of the
  same `powertamer.exe`, started by fixed Task Scheduler tasks after explicit administrator
  consent for one enrolled account. Read-only inventory and telemetry never start a helper;
  data that ordinary access cannot read shows as unavailable. [ADR 0007 §§1–2](0007-elevated-helper.md#1-roles-and-lifetime)
- The helper accepts a closed, typed command surface bounded by administrator-approved policy and
  verifies each operation itself; it never trusts the core's decision. A recovery-only role can
  only hand fans back to automatic mode. [ADR 0007 §§3–6](0007-elevated-helper.md#3-closed-command-surface)

## Process rules, profiles and fans

- A process rule has one executable selector (full path preferred, basename by explicit choice)
  and typed settings, each with a verified setter, exact prior read and conditional restore. CPU
  Sets by default, hard affinity only by explicit choice. Rules apply from a qualified shared
  start event source with no polling fallback; process writes wait for the #78 journal contract
  (ADR 0016). Coexist with
  Process Lasso by default and yield when it, or another tool, owns a setting or ownership is
  unknown.
  [ADR 0008](0008-process-rules.md#decision)
- Policy has three layers: `hardware_baseline`, `per_process_policy` and transient `tier_policy`.
  Profiles are typed partial configurations with immutable pinned revisions; meta-profiles pin
  children. Triggers are one optional binding per tier plus one manual selection per core session, all off by
  default; a pure resolver produces a deterministic plan with a preview. Saving a profile or
  binding grants no module enablement, consent or write authority.
  [ADR 0014](0014-profiles.md#decision), [ADR 0008 §6](0008-process-rules.md#6-policy-layers-and-profiles)
- Fans are a `fans` profile type driven by a pure engine, with two backends: the user's Fan
  Control installation, or native adapters (such as NVML for NVIDIA GPUs), with privileged writes
  through the helper. One writer per physical fan, verified handback from any previous owner
  before claiming it, and qualified handback when the writer stops or stalls.
  [ADR 0015](0015-fans.md#decision)

## Lighting (OpenRGB)

- Every lighting behaviour is a user setting and the ADR sets only its default; the console-only
  rule (fixed, to confirm with the owner) and the client's safety bounds stay fixed.
  [ADR 0032 §11](0032-openrgb-lighting-rules.md#11-defaults-and-settings)
- The optional OpenRGB integration only loads and saves whole user-chosen OpenRGB profiles through
  the SDK server on loopback, on the configured port (6742 by default). No LED, colour or mode
  packets, no built-in profile names, no host name or remote address. Unreachable or too old
  OpenRGB never affects anything else.
  [ADR 0032 §1](0032-openrgb-lighting-rules.md#1-a-bounded-client-of-the-local-sdk-server),
  [§2](0032-openrgb-lighting-rules.md#2-configuration-with-no-built-in-profile-names)
- The client runs on its own worker (1 s connect, 2 s per reply, one attempt per event, no
  polling), never on the message loop, and never delays monitor off or restore. Its packet
  allowlist and the trigger set are closed; widening either needs an amendment.
  [ADR 0032 §§1, 3](0032-openrgb-lighting-rules.md#1-a-bounded-client-of-the-local-sdk-server)
- The core resolves one target profile and sends a load only when it changes. `display_off`
  outranks every other trigger, `Dimmed` changes nothing by default, display `On` recomputes the
  target, and nothing is sent until the first display state is known. Only the Windows console
  display signal triggers `display_off`; a DDC/CI-only power-off by PowerTamer leaves the lights
  on in the first slice (to measure, #70).
  [ADR 0032 §4](0032-openrgb-lighting-rules.md#4-resolution)
- Scoped exception to ADR 0016: the only restore target is the user's current base profile. A
  load is verified only when OpenRGB names the requested profile; a mismatch or a failure after
  the packet may have been sent keeps the restore owed and forces the next event to send. The
  owed base is written ahead in `lighting-state.json`; an unreadable record counts as a debt.
  Retries happen at the next event, at core start and on Retry, never on a timer.
  [ADR 0032 §5](0032-openrgb-lighting-rules.md#5-ownership-and-recovery)
- Only the session shown on the console drives the lighting; a background or remote session
  sends nothing, even at quit, and a stale display state is forgotten. By default, disabling and a user
  quit send at most one final base-profile load when a restore is owed; every other stop (Windows
  session end, installer, update, crash) sends nothing and keeps the debt for the next start, so
  the lights never come on at night by themselves. The uninstall cleanup does not pay a debt
  yet (#364). OpenRGB's own startup and suspend/resume settings are detected, shown and imported
  read-only, and cleared only by an explicit takeover with backup (not in the first slice).
  [ADR 0032 §6](0032-openrgb-lighting-rules.md#6-lifecycle),
  [§8](0032-openrgb-lighting-rules.md#8-coexistence-with-openrgbs-own-startup-and-profile-settings)
- PowerTamer never starts, stops or updates an OpenRGB process on its own (install and upgrade
  only on a user action) and does not drive Windows Dynamic Lighting devices.
  [ADR 0032 §§9–10](0032-openrgb-lighting-rules.md#10-finding-installing-and-updating-openrgb)

## Contracts, protocol and mock

- The core exposes named sections (`status`, `monitors`, `tiers`, `keepAwake`, `general`,
  `lighting`; reserved `cpu`, `gpu`, `profiles`, plus `fans`) with a uniform envelope and the four
  observable layers.
  Action eligibility is computed only by the core. Unsupported sections still return a snapshot
  with an `unavailable_reason`. [ADR 0006 §1](0006-contracts-protocol-mock.md#1-section-contracts),
  [ADR 0032 §7](0032-openrgb-lighting-rules.md#7-contract-and-interface)
- `effective_tier` and `control_mode` include `"unavailable"` with a cause code when the tier
  engine is unavailable. Failed writes report a typed `write_outcome`; clients never replay a
  write automatically. [ADR 0020 §§1–2](0020-real-core-contract-extensions.md#1-report-unavailable-tier-state-in-v1)
- Keep-awake: one saved preference per Windows account, one live request per session through
  `PowerSetRequest`; the section reports per-session state.
  [ADR 0020 §3](0020-real-core-contract-extensions.md#3-keep-awake-preference-and-session-requests)
- Transport is a versioned, per-session named pipe with a user-SID DACL, local clients only,
  first-instance ownership, peer executable checks, bounded framing and queues, and a
  `hello`/`welcome` handshake. [ADR 0006 §2](0006-contracts-protocol-mock.md#2-versioned-named-pipe-protocol--hardening-15)
- The tray shows a base glyph and a single most-severe badge computed by the core, with
  language-neutral tooltip and menu data. [ADR 0006 §3](0006-contracts-protocol-mock.md#3-tray-status--badge-contract-14-63)
- Diagnostics are JSON Lines with a fixed versioned schema.
  [ADR 0006 §4](0006-contracts-protocol-mock.md#4-shared-structured-event--diagnostic-schema-60)
- The mock core sits behind the same pipe, codec and validation as the real core, marks its output
  `origin: "mock"`/`simulated: true`, and never writes real hardware or journals. No UI-level mock
  bypasses the pipe for integrated features, except the exploration adapter below. [ADR 0006 §5](0006-contracts-protocol-mock.md#5-mock-core-boundary--contract-conformance-fixtures)
- Mock instances use their own pipe namespace `PowerTamer.Mock.v1.s<session>.<tag>`, a verified
  `mock` handshake, an opt-in tray, a purple filled-cube identity and a "Simulated data" banner.
  Mock mode has zero side effects on real state and is compiled out of `stable`.
  [ADR 0018](0018-isolated-mock-instance.md#decision)
- A mock instance has a profile chosen at launch and verified in the handshake, failing closed
  with no fallback: **conformance** (integrated features only, shared fixtures) or
  **exploratory** (conformance plus unpromoted experiments in a local-only, in-memory adapter that
  cannot supply snapshots, action descriptors or applied-state observations, and whose evidence
  is UX review only). The profile is part of window activation and WebView2 storage identity, and
  both profiles are compiled out of `stable`. Promotion switches a view to the integrated path.
  [ADR 0022](0022-mock-profiles.md#decision)
- In mock-capable builds (`local`, `pr`, `dev`) on a real core with effective `developer_mode` on,
  the core exposes explicit launchers for `conformance` (`dev-conformance`) and `exploratory`
  (`dev-exploratory`) in both the real tray's developer section (#133) and `powertamer-ui`;
  `powertamer-ui.exe` never spawns mock processes (UI triggers a core IPC action), and all
  launcher code, items, actions and keys are compiled out of `stable` (`developer_mode_off` refused
  at runtime; mode change alone leaves running mocks open). Launches serialize per `(session, tag)`,
  verify sibling `powertamer.exe` handshake before launching/focusing UI, hold `update.lock` for
  their lifetime (installs refuse launches and gate replacement on exit), and start detached with
  `CREATE_BREAKAWAY_FROM_JOB` (disclosing bounded lifetime if breakaway is refused).
  [ADR 0028 §§1–5](0028-in-app-mock-launcher.md#decision)
- **Build Manager (`tools/pt-build`, `#297`):** one-shot unelevated CLI (no permanent daemon),
  domain-agnostic, resolved strictly from the trusted installed binary/release or explicitly
  verified installer/repo path (never from an unapproved candidate checkout or its `PATH`/CWD).
  Converts branches, upstream PRs (`Aristotelesqc/PowerTamer` for remote PRs), exact `SHA-40`,
  registered local worktrees, and multi-PR compositions via `[profile.preview]` (deltas measured
  experimentally on Windows before claiming speedups) using anti-TOCTOU `prepare -> approve ->
  compile` sealed snapshots: `prepare` executes zero candidate code, excludes
  `target/`/`node_modules/`/`.git/` while passing trusted resolved build identity explicitly,
  requires actual generated assets or fails explicitly, rejects symlinks, junctions, reparse
  points, ADS, `..`, rooted paths, and case-folded duplicates, and computes a canonical `SHA-256`
  digest; `compile` runs only after explicit owner approval (or under the opt-in background consent
  of ADR 0047, see [Updates](#updates)) and revalidates the sealed digest under
  serialized locks (honest same-user boundary: per-user `%LOCALAPPDATA%\PowerTamer\` cannot block
  same-user malware without an OS sandbox/VM). Bounded cache under
  `%LOCALAPPDATA%\PowerTamer\build-cache\` (outside the installed program's files: ADR 0034 lets it sit inside the default install folder, but the swap never touches it and the installed program never loads code from it) keys runnable packages on a canonical
  core+UI build-input descriptor (never `SHA-40` or `sha7` alone; `manifest.json` records integrity
  hashes and all resolved inputs without claiming publisher authentication or bit-for-bit
  reproducibility), keeps lazy `repo.git` + Cargo/pnpm caches and serialized short
  `CARGO_TARGET_DIR`, and protects active builds/running previews via per-directory locks.
  [ADR 0029 §2](0029-pr-mock-preview-launcher.md#2-build-manager-toolspt-build-297)
- **Preview Manager (`#[cfg(powertamer_mock)]` + `developer_mode`, `#298`, `#299`):** compiled
  completely out of `stable` regardless of `developer_mode`, gated at runtime on mock-capable real
  cores (`welcome.mode == "real"` + `developer_mode == true`, failing with
  `unavailable_reason: developer_mode_off` when off without closing running previews), and keeps
  `powertamer-ui.exe` thin/offline (`default-src 'none'`, zero fetches/scans/spawns). Aggregates
  four sources (public HTTPS `git ls-remote` requiring no implicit auth or local mirror and listing
  `provenance: unknown` alongside optional conditional WinHTTP `>= TLS 1.2` metadata with explicit
  `rate_limited`/`offline` handling; local mirror when present; registered local worktrees; local
  build cache/`local-previews\<id>\`), separates four revision states (`Remote HEAD` with
  provenance, `Locally available`, `Last compiled`, `Currently running`), and allows offline
  compilation only when all required deps/tools are cached locally. Remote `HEAD` moves never
  auto-compile (except the opt-in source preparation of ADR 0047, see [Updates](#updates)) or
  auto-launch (retaining exact approved `SHA-40` or failing closed; pre-built PR CI
  binary downloads explicitly deferred). Runs strictly unelevated (never
  `powertamer-elevated.exe`) under honest cooperative isolation for conforming builds only; remote
  PR admission fails closed until BOTH `head.repo == "Aristotelesqc/PowerTamer"` AND exact `SHA-40`
  verify together (never reusing cached `upstream` provenance from an earlier SHA). Two-stage
  explicit owner consent (`Gate 1: approve` compile + `Gate 2: Owner Launch Approval` with
  per-directory lock and pre-spawn sibling/reparse/ADS/`SHA-256` revalidation; `developer_mode`
  never grants silent approval), mock-only spawn, same-parent-directory sibling invariant,
  identity-derived tags (`pr-<n>-<prefix>`, `pv-<prefix>`, `local-<id>` within `[a-z0-9_-]{1,32}`;
  prefix is routing/display only), explicit manifest-constrained profile, and serialized
  per-`(session, tag)` `Hello`/`Welcome` verification confirming full package/build digest +
  profile (failing closed without aliasing distinct digests on prefix collisions or falling back to
  real pipe/`dev-*`/the installed program). Previews never hold `update.lock`, fence on `updating_draining`/shutdown,
  and follow ADR 0028 §5 breakaway rules.
  [ADR 0029 §§1, 3–4](0029-pr-mock-preview-launcher.md#3-preview-manager-cfgpowertamer_mock--developer_mode-298-299)
- **Command line (`pwrtmr.exe`, #341).** Accepted, not implemented yet; claims 1–11 of ADR 0035
  are unverified. `pwrtmr.exe` is a console command-line interpreter with no engine logic: no
  validation, journal, monitor, tier or lock code, and no direct read or write of PowerTamer's
  configuration, journal or log files; it writes no file, takes no `update.lock` and inherits no
  handle into a core. `powertamer.exe` stays the only engine and the only process the settings
  window connects to; `pwrtmr` launches and peer-checks only the install folder's
  `powertamer.exe`, never one found through `PATH`. A command runs online over the session pipe as
  a same-session local client or, when no pipe answers, through `powertamer.exe --request`, a
  one-request internal channel that takes the shared `update.lock` first and never starts a core
  (a source install has two requests of its own there, one exclusive, ADR 0044 §4).
  That channel writes saved state only when no core of this user runs in any session: while this
  session's core holds the singleton it answers `core_not_answering` (writes retry, then exit 10),
  and while another session's core runs, writes answer `config_locked`. A write never falls back to
  standalone once a pipe has answered. Only `section.get`/`section.list` on saved settings,
  `logs path`/`show` and `core.status` answer from the files while a core does not answer, marked
  `source: "saved"`. `--mock-pipe` (non-stable builds only) never runs standalone and never posts
  `WM_CLOSE`. [ADR 0035 §§1–4, 8](0035-command-line-client.md#1-roles-pwrtmrexe-interprets-powertamerexe-decides)
- No `pwrtmr` command shows or focuses a window unless that is its stated purpose (`open`,
  `start --open`); an action whose purpose is a visible effect (`monitors.identify`) never takes
  focus. Machine output is language-neutral `key=value` (or `--json`) with one exit-code table for
  every command; codes, keys and grammar are a fixed contract.
  [ADR 0035 §§1, 8](0035-command-line-client.md#8-command-grammar-output-and-exit-codes)
- One quit routine serves the tray, `WM_CLOSE`, `core.quit` and the updater and reports its
  restoration outcome; with `require_clean` it refuses and keeps running when restoration is not
  clean, unless a joined request asked for a plain quit, which still exits and keeps unresolved
  records. The updater uses `require_clean`, or, for an automatic update under
  `update_stop=quit_anyway`, an in-process `require_swap_safe` level (never a pipe parameter) that
  still refuses on a DDC worker in flight or a settings window that did not exit; it never uses
  `WM_CLOSE` or termination. Under ADR 0032 §6, the initiating stop fixes lighting intent through joins.
  A committed user quit attempts one owed base load by default. Installer requests
  (`--installer-stop` on both attempts, `installer_stop: true` on the pipe), automatic update
  drains and unclassified `WM_CLOSE` keep the debt by default. A refused exit sends nothing.
  Console ownership, #383/#384, the quit budget and separate uninstall cleanup (#364) still apply.
  [ADR 0035 §5](0035-command-line-client.md#5-quit)
- The manual installer and uninstaller hook first aborts with code 2, having stopped nothing, if
  an automatic update holds `update.lock` or a `powertamer.exe` or `powertamer-ui.exe` of the
  install folder runs in another Windows session. It then stops this session's core before taking
  the exclusive `update.lock`, deciding by whether the process ended: clean quit; a plain quit only
  after `restoration_not_clean` (any other refusal, such as `update_in_progress` or
  `quit_in_progress`, aborts with code 2); `WM_CLOSE`; termination of the install folder's
  `powertamer.exe` and `powertamer-ui.exe` in its own session only. `install_stop` (default
  `escalate`, also when it cannot be read) stops after `WM_CLOSE` (`no_terminate`) or after the clean
  quit (`clean_only`), with code 2 if the core still runs. It waits 5 s for the install folder's
  `pwrtmr.exe` processes and terminates those left in its session only under `escalate` (otherwise
  code 2), does the same with an active source build, core running or not (ADR 0047 §1), then takes
  the exclusive lock and aborts with code 2 if it cannot. It starts again a core
  it ended (`pwrtmr start --no-wait`, after releasing the lock, after a completed install or any
  code-2 abort), except when an automatic update took the lock, which restarts it. At uninstall it
  runs `pwrtmr restore-owned` (ADR 0005 §6 outcomes) before taking the exclusive lock. Termination
  relies on atomic writes (claim 10) and the restarted core's token and job on claim 11, both
  unverified. `install.ps1 -FromSource` over an installed core follows the same steps with more
  limits (see [Updates](#updates)). [ADR 0035 §§5, 11](0035-command-line-client.md#5-quit)
- `pwrtmr` replaces the offline flags of `powertamer.exe` (`restore-owned`, `forget`, `uninstall`,
  `autostart`, monitor opt-in, keep-awake), which leave its user-facing surface in #358;
  `powertamer.exe` keeps no arguments (second launch opens the window, or does nothing only with a visible tray icon
  and `second_launch=nothing`), `--background`, `--request`, `--version`, the location and mock options,
  and the internal `--start-paused`. `pwrtmr.exe` ships in a `cli\` subfolder added to the user's
  `PATH` (`cli_on_path`, source of truth `HKCU\Environment`).
  [ADR 0035 §§6, 9, 11, 13](0035-command-line-client.md#9-what-powertamerexe-keeps-on-its-own-command-line)
- Every behavior the ADR decides is a user setting with the decision as default (`install_stop`,
  `update_stop`, `cli_output`, `cli_timeout` advanced without interface control; `cli_on_path`,
  `second_launch` in Settings), except those decision 6 keeps fixed: background by default, exit
  codes, keys and grammar, the safety limits, internal mechanisms and the agent-use rule.
  `cli_output` never changes redirected output. `cli_timeout` takes 5 to 300 s, never below 30 s
  for `quit`, and never changes the wait for a first answer. Decision 6 also keeps fixed the shell's
  grammar and batch format and the parity rule. A hidden tray icon always preserves the manual
  second-launch path to Settings. Current logon and maintenance starts use `--background`
  and never open a window. A legacy installer restart without `pwrtmr.exe` or an owned
  logon task awaiting migration still launches without arguments and can open Settings.
  Preserve disabled state and reject foreign tasks and unexpected arguments.
  [ADR 0035 §13](0035-command-line-client.md#13-settings-the-decisions-above-are-defaults)
- Parity: everything the settings window or the tray does that changes PowerTamer's state, starts
  an operation or reads its data goes through a contract field or action (or an offline method),
  so `pwrtmr` reaches it; exceptions are window presentation, development-only paths and listed
  desktop helpers. A deterministic CI check (#393, not yet written) is to enforce it; until #393
  lands, `identify_monitors` still runs in the settings window's process. Every new feature names its
  contract fields and actions. `pwrtmr shell` runs the same commands interactively or in batch
  (#394). Using the command line never replaces testing the interface by clicking it.
  [ADR 0035 §§10, 14–15](0035-command-line-client.md#14-parity-with-the-interface-the-command-line-grows-with-every-feature)
- Hardware and signals on the command line: `pwrtmr hardware` reads `hardware.describe`
  online only (`requires_core`, exit 10, without a core) and prints summary, core, cache and
  adapter records, model names included, to standard output only. `watch --signals` (with
  `--interval`, `--per-core`) is telemetry only without sections and mixed with them; usage errors
  exit 2; `pwrtmr` sends only listed signals and reports the others `unsupported`/`not_listed`;
  admission records come first; with nothing to watch it exits 13 (`unsupported`, `no_telemetry`)
  on a core without telemetry, or 5 (`no_signal_accepted`). One `kind=sample` line per event with
  per-signal keys; `--json` keeps one object per line; a new hardware generation re-reads the
  description before printing its values; Ctrl+C unsubscribes, waits at most 2 s and exits 0.
  [ADR 0042](0042-pwrtmr-hardware-and-signals.md#decision)
- **Telemetry subscriptions (ADR 0040):** a connection holds at most one state part, one
  `log.line` part and one telemetry part, each with its own `subscription_id`. `events.subscribe`
  replaces only the parts it names (one new id for all of them) and `telemetry.subscribe` is its
  telemetry-only alias; `telemetry.unsubscribe` ends the telemetry part only without an id or with
  its current id; a shared id stays valid for the parts still holding it; a request is validated
  before it changes anything. A replacement states the whole part: signals it leaves out are
  released and never appear again, and a replacement drops only its own part's queued events;
  samples carry their `subscription_id`. Telemetry without `signals` is refused
  (`signals_required`; the recommended default, taken under the owner's delegation on 2026-12-22
  and open to the owner's review). Admission is per signal with reasons (`capacity`, ...), one demand per
  (part, source), replacements counted net of the old part, at most 40 telemetry demands with 16
  registry places kept for core consumers. Every delivered signal carries its accepted interval;
  a faster request is accepted at the source's interval; a telemetry value is stale at twice its
  acquisition interval and the stale change is sent at once; a failure never turns stale; ADR
  0004's tier freshness, windows and confirmations are unchanged; telemetry ahead of the real core
  stays in isolated tests and the UI-side exploration adapter.
  [ADR 0040](0040-telemetry-subscriptions.md#decision)

## Updates

- The signed native updater offers `Stable` (default) and `Dev` channels and four policies
  (`disabled`, `notify_only`, `download_and_prompt` by default, opt-in `auto_stage_and_apply`).
  Only the core makes HTTPS requests, through WinHTTP; manifests are verified with Minisign and the
  swap is safe with `.prev` rollback. It is off on `local`, `pr` and non-installed builds; of
  these, only an installed `local` build still lets a person start the transition of ADR 0029 §5, or
  the source install or revert of ADR 0044, all below.
  [ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater)
- The install folder is the one the per-user installer records as `InstallLocation` under
  `HKCU\…\Uninstall\PowerTamer` (`%LOCALAPPDATA%\PowerTamer\` by default), not `bin\`; a core
  running elsewhere, such as a hand-extracted ZIP, reports `not_installed`; the user-writable
  value grants nothing and an elevated role never uses it. Every ADR 0009, 0025, 0027 and 0029 §5
  rule for `bin\` as the program folder applies to it; what those ADRs keep outside `bin\`
  (config, journals, `updates\`, the supervisor copy, `build-cache\`, previews) stays outside the
  installed program files and may sit in its subfolders, never swapped and never loaded as code
  (except the supervisor copy run from `updates\`). The swap, `.prev` backup and rollback cover only
  the signed `files[]` set, which names only files the installer installs (today `powertamer.exe`
  and `powertamer-ui.exe`); the only subfolder entries allowed are `cli\pwrtmr.exe` ([ADR
  0035](0035-command-line-client.md)
  decision 3D) and, on `local` and `dev` builds only, `tools\pt-build.exe` (ADR 0047 §1); any other
  subfolder or a path leaving the folder
  makes the package `update_archive_invalid`, and the uninstaller and data folders are never
  touched. `update.lock`, staging, `.prev` and the supervisor copy stay in
  `%LOCALAPPDATA%\PowerTamer\updates\`, which must share the install folder's volume (otherwise
  `install_location_unsupported`). The package of a signed update stays the ZIP (a source
  install uses a folder of files with its own manifest, ADR 0044 §1); the updater never runs the
  installer.
  After `committed` it writes the new `DisplayVersion` to the uninstall entry (a pre-commit `.prev`
  rollback leaves it unchanged; a failed write never undoes the update). [ADR 0034 §§1–4](0034-update-in-installer-folder.md#decision)
- Automatic apply happens only when every ADR 0009 §3 hard safety gate passes (no live lease, no
  queued or in-flight DDC/CI job, not yielded, no degraded journal or unresolved record, no other
  same-account session on the shared binaries) and every active claim is verifiably released.
  Retained lost or `restore_unverified` monitor records keep blocking it; a durably retired
  `resolved_by_active_path` record does not.
  [ADR 0009 §3](0009-releases-channels-updater.md#safe-windows-binary-swap-and-startup-rollback-adr-0004-adr-0005),
  [ADR 0019 §3](0019-monitor-loss-at-return.md#3-apply-the-updater-gate)
- Before any swap, both writers are fenced and every PowerTamer journal drains, under ADR 0009's
  locks and schema ceilings (after a forced stop, a source install gives up only the wait for the
  stopped core's monitor restoration and monitor commands, ADR 0044 §4, below); an owed OpenRGB
  restore is handed to the successor instead
  ([ADR 0032 §6](0032-openrgb-lighting-rules.md#6-lifecycle)). An explicit restart is a separate path: it may hand off quiescent
  recovery records only if the successor and rollback build can read them through a compatible
  authorized recovery path, and it defers on live or uncertain calls, journal faults or
  unverified manual fan handback. The per-user swap never touches the protected deployment, which
  ADR 0007 maintains. [ADR 0016 §§2, 4](0016-persistent-mutations.md#4-ownership-and-lifecycle-recovery),
  [ADR 0007 §2](0007-elevated-helper.md#2-protected-deployment-and-release-verification)
- The settings show three update modes: Automatic (`auto_stage_and_apply`), Ask me
  (`download_and_prompt`, default) and Manual (`disabled`, with a manual check). Manual keeps the
  installed build until the user acts, and there is no separate pin. `dev-channel` keeps the latest
  10 builds, each with its own signed manifest. The user may confirm one downgrade, through a
  single "revert to previous version" action or a pick from the retained builds, which waives only
  the running-build check and the high-water marks for that target (and `non_release_build` for a
  revert from a source build, ADR 0044 §5). Signature, channel,
  architecture, `files[]`, `stable_base_floor`, schema ceilings against the data on disk, the hard
  safety gates and the `.prev` swap are never waived, and after a downgrade the mode becomes
  Manual. The core restarts after any install result.
  [ADR 0025 §§1–4](0025-update-modes-pinning-downgrade.md#1-three-user-facing-update-modes)
- An installed or selected `Dev` channel requires `developer_mode` on, including from the first
  launch of a directly installed `Dev` build. `Stable` defaults to off. Turning the mode on
  needs one confirmation and keeps the installed build and selected channel. While off, the
  channel is `Stable` and the core denies channel choice and retained-list installs. The update
  modes and "Revert to previous version" remain available under their existing eligibility
  rules. Revert needs no network with an intact, verified `.prev` and discloses when its Stable
  target lacks the developer-mode interface. The mode gates access to these controls while the
  core retains the security checks and Stable retains its compile-time exclusions.
  [ADR 0027 §§1–3](0027-developer-mode-gates-channel-switching.md#1-the-setting)
- Turning developer mode off on installed `Stable` resets the selection to `Stable` and discards
  any pending `Dev` update. On installed `Dev`, even with `Stable` already selected, it requires
  a confirmed return under ADR 0009 §3. Only the newest eligible Stable can be offered, and it
  must declare `developer-mode` in the per-build signed manifest `capabilities` array. Missing
  `capabilities` means none are declared. The running-version comparison is the only waiver.
  The core persists the exit intent before installation, and the restarted Stable core selects
  `Stable` and turns the mode off after a successful commit. Cancellation, refusal, failure or
  `.prev` rollback preserve the prior mode and channel selection. The channel return preserves the
  update mode. The revert action remains independent of this exit capability.
  [ADR 0027 §4](0027-developer-mode-gates-channel-switching.md#4-turning-it-off),
  [ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater)
- By default (an advanced setting, on by default, can turn the replacement off: a newer build then waits
  until the staged one is installed or discarded), a check may start while a build is `available`
  or `staged`: manually in every mode, in the
  background only in modes that run background checks (not Manual). It is refused
  (`update_in_progress`) while another check, a download or a verification runs, and while an
  install holds the exclusive `update.lock`. A newer build replaces the staged one under the usual
  mode (in Manual, only once the user starts its download); while it downloads and verifies the
  section shows it and the staged build cannot be installed. The older staged files are deleted
  only once the newer build is verified and staged. A failed download or verification is
  reported, and once cleared the older staged build is offered again, still installable; finding
  nothing newer keeps it. The per-channel high-water marks rise only when a build is verified and
  staged. A build staged from another channel is discarded when the channel changes. All ADR 0009
  §3 verification, replay and fail-closed rules apply to the newer build.
  [ADR 0036 §1](0036-updater-staged-build-and-capability-names.md#1-a-check-may-run-while-a-build-is-staged)
- An install of a staged build refused by a hard safety gate, automatic or user-started, or
  stopped before the swap with the running build intact, keeps it `staged` (nothing discarded or
  downloaded again); the holding gates are reported beside it and the refused action says why
  (`update_other_session_active` for the other-session gate). Automatic mode may install it once
  no gate holds and every other ADR 0009 §3 condition for an automatic install is met; this adds
  no new permission.
  [ADR 0036 §2](0036-updater-staged-build-and-capability-names.md#2-a-refused-install-keeps-the-build-staged)
- Each signed manifest `capabilities` identifier is lowercase ASCII letters and digits in words
  joined by single hyphens, listed at most once; absent or empty declares none. Any other name
  makes the manifest `update_archive_invalid`, and the publication workflow refuses to sign it.
  [ADR 0036 §3](0036-updater-staged-build-and-capability-names.md#3-capability-identifiers-are-strict)
- A local file failure while downloading, extracting or staging a build is `update_disk_full`
  when the disk has no room left or the disk quota is used up, and `update_file_error` otherwise (access denied, a file held
  open, a refused rename); neither is used for a network failure. A failure after the marks are
  saved deletes every staged build. The marks are saved after verification and before the final
  folder rename. If that rename fails, the next check offers the same version under the usual
  update mode. The updater does not read the
  unsigned `SHA256SUMS.txt`, which is published for manual downloads; the signed manifest is the
  only source of hashes.
  [ADR 0036 §4](0036-updater-staged-build-and-capability-names.md#4-local-file-errors-name-their-cause-and-the-published-checksum-file)
- On installed `Dev`, the switch is disabled until the core reports `can_leave_dev`. The core
  supplies `checking`, `offline`, `no_stable` or `stable_lacks_developer_mode` when unavailable.
  The UI displays the result and an English or French explanation in an always-present area of
  reserved height associated with the switch via `aria-describedby`.
  [ADR 0027 §5](0027-developer-mode-gates-channel-switching.md#5-contract-and-tray)
- The updater and `dev-channel` publication stay inactive until the owner enables them.
  [ADR 0021 §3](0021-dev-before-first-release.md#3-no-publication-until-the-owner-activates-it)
- **Dual-mode `install.ps1` and `local` -> signed transition (`#300`, `#57`):**
  the install folder (ADR 0034) continues updating strictly via signed `Stable`/`Dev` manifests,
  keeping automatic background updates off on `local` and `pr`, with automatic source-compiled
  updates of the real resident core explicitly deferred/non-priority (ADR 0047, below, allows opt-in
  preparation, never an automatic install). `install.ps1` permanently
  supports both: (1) default signed-release install once `#57` publishes releases (Minisign +
  `SHA-256` + `files[]`, failing closed before `#57` publication pointing to `-FromSource`), and
  (2) permanent `-FromSource` via trusted `tools/pt-build` with ordinary user privileges, `SHA-256`
  integrity verification, `channel = local`, and auto-updates off (never promoting an arbitrary PR
  or passing off a source build as signed; replacing an existing real core additionally requires
  explicit confirmation, safe shutdown and owned restoration without bypassing `updating_draining`/ADR
  0005/ADR 0016, `update.lock`, `schema_ceilings`, and `.prev` rollback; ADR 0044, next entry, sets
  how, and what a failed clean stop gives up). Once `#57` publishes
  signed channels, an installed `local` build may make one explicit user-confirmed transition onto
  `Stable` or `Dev` (`Dev` gated on `developer_mode == true`): this narrow exception waives ONLY
  `non_release_build` / running-version comparison (displaying target channel, `version`, `label`,
  `published_at_utc`), grants no blanket migration authorization, and never waives Minisign
  against `[active_key, next_key]`, channel/`arch`, `size_bytes`/`SHA-256`/`files[]`,
  `schema_ceilings`, `update.lock`, `updating_draining`, peer-session checks, hard safety gates, or
  `.prev` backup and rollback.
  `install.ps1` installs into the ADR 0034 install folder with the same uninstall entry (and a
  working uninstaller), or its builds are not installed builds and cannot make the transition.
  [ADR 0034 §1](0034-update-in-installer-folder.md#1-the-install-folder-is-the-one-the-installer-recorded)
  [ADR 0029 §5](0029-pr-mock-preview-launcher.md#5-installation-manager--dual-mode-installps1-and-local---signed-transition-300-57)
- **Source install over an installed core (ADR 0044).** Accepted, not implemented yet (#300).
  `install.ps1 -FromSource` asks the running core to install the package through `pwrtmr` (ADR 0047,
  below, adds a preparation through the core); only a person's request starts it, never a mode, a
  check, a schedule or a network answer, and it never
  involves the elevated helper. For this path only, the core does not check the Minisign signature,
  the signed manifest and what only it carries, `non_release_build`, or the running version. In both
  phases of ADR 0038 it checks instead the package manifest (`local`, `x64`, full commit SHA and
  source digest equal to the request, size and SHA-256 of every file, none missing or added, ADR
  0034 path rules). Every other rule of a user-confirmed install holds, apart from what the forced
  stop below gives up. The commit is already merged into `dev` or `main` (no pull request, edited
  tree or composition), and the script and `pt-build` run from a separate checkout verified as such
  a commit. The build reports `local`, never passes for a signed one, moves no high-water mark, and
  automatic checks and installs stay off. Its package is never the staged build, leaves a staged
  signed build untouched and is deleted after any result (a prepared candidate is kept, ADR 0047). A
  digest proves integrity, not origin.
  [ADR 0044
  §1](0044-source-install-through-core.md#1-the-core-installs-a-source-package-and-only-that)
- For `install.ps1 -FromSource`, one approval covers its build and the replacement (ADR 0047, below,
  separates them for a build prepared through the core), shown after sealing and before any
  candidate
  code runs, with the commit, source digest, recipe and installed build (read from installed
  executables, never the uninstall registry; ADR 0046 §1 below); any change before the core
  stops asks again. An agent may pass on the person's answer to that message, never its own
  judgment, an earlier yes or a standing instruction (agent/policy boundary due to the same-user
  pipe limit; ADR 0046 §1 below). The two approvals of a preview stand.
  [ADR 0044 §2](0044-source-install-through-core.md#2-one-approval-bound-to-what-it-names) Over an
  installed core it needs `developer_mode` on (`developer_mode_off` otherwise; not for a first
  install), and it stops, forcing nothing, when the core answers that a `Remote-stream lease` or an
  open installed mock holds, or when another Windows session uses the install folder. These are fixed
  limits, not settings.
  [ADR 0044 §3](0044-source-install-through-core.md#3-developer-mode-a-live-stream-and-an-open-mock)
- When its clean stop fails, the script follows the installer's ordered stop, after a read-only
  check that stops nothing and ends the script if it fails (see also ADR 0046 §1 below for the
  entry-point hierarchy, fail-closed `LocalCache` probe, and outside-install-folder refusal; a core
  that is not running is started
  only after that check; if it cannot start or never answers, the script goes on from `WM_CLOSE`
  when a process is there, otherwise straight to the swap): plain quit only after `restoration_not_clean` or a monitor command still
  running after 30 s (any other refusal ends the script); `WM_CLOSE` when the core never answers;
  termination, only when a stop that has begun is not over 30 s later, when the core outlives the
  plain quit or `WM_CLOSE`, or when a program still holds `update.lock` 5 s after the core ended,
  and only of programs directly in the install folder and in this session (an active source build is
  also ended before the swap, ADR 0047 §1). It never acts during a
  swap or ends a supervisor, and `install_stop` applies. After a forced stop, the refusals for a
  failed restoration or a monitor command in flight no longer apply, the stream, monitor command and
  yielded-session gates cannot be read, and an open mock may be closed; when the core never
  answered, the result says that a live stream could not be ruled out; the recovery records are kept
  and the next core restores what is owed. The installed `powertamer.exe`, run once under
  `staging.lock` and the exclusive `update.lock`, then repeats the checks and starts the supervisor
  (an interrupted earlier swap is recovered and reported instead); the new build never supervises
  its own install. A signed update never uses these steps. [ADR 0044
  §4](0044-source-install-through-core.md#4-when-the-clean-stop-fails-the-steps-of-decision-5c)
- "Revert to previous version" works from a source build when the build it replaced was signed and
  its `.prev` set is intact or its signed archive is retained: `non_release_build` is waived for
  that one confirmed target, on top of the two waivers of ADR 0025 §3 (running version, high-water
  marks). The checks that section never waives still hold. Accepted, not implemented yet (#451). An
  unsigned previous build is not offered. The automatic return after a failed first start always
  applies. [ADR 0044 §5](0044-source-install-through-core.md#5-going-back-from-a-source-build)
- **Source-install entry point, trial timing, and Smart App Control gate (ADR 0046, accepted
  2026-12-26).** Partially supersedes [ADR 0044](0044-source-install-through-core.md#consequences)
  (Consequences, last item only: the two real-PC checks before `#300` is written) and extends ADR
  0044 §2 (where installed version and commit are read) and §4 (entry point, probe timing, and
  outside-install-folder refusal). `General -> Updates` (`#565`, invoking a trusted core operation)
  is the target primary daily path for an existing installed developer build, while
  `install-from-source.cmd` (Explorer double-click) and unpackaged terminal / `pwrtmr` stay
  permanently for bootstrap, repair, on-demand script installs, and human-requested agent runs.
  Clean installs default to `manual` (script path builds and installs on demand by default);
  background download/compilation (`#565`) is strictly opt-in under ADR 0047, next entry. Every
  source-update option, preparation trigger, status/cancellation
  control, and explicit installation confirmation exposed in the UI gets day-one `pwrtmr` CLI
  parity via the shared core contract
  ([ADR 0035 §14](0035-command-line-client.md#14-parity-with-the-interface-the-command-line-grows-with-every-feature)),
  preserving human-only approval bound to the exact message (never autonomous approval; from a
  packaged MSIX host, only by asking the running core, ADR 0047 §5; honest limit mirroring ADR 0044
  §1: this is an agent and policy boundary
  because the same-user pipe cannot cryptographically distinguish a human's relayed yes from another
  same-user caller). `install.ps1 -FromSource`, the builder, and the core before it accepts
  `updates.install_source` (ADR 0047 §5; not a `pwrtmr` command that only asks the running core)
  probe both `%APPDATA%` and `%LOCALAPPDATA%` for MSIX `LocalCache` virtualization before building or
  modifying anything, and stop immediately if either root is virtualized or the probe cannot tell
  (no bypass flag); `install.ps1 -FromSource` refuses administrator rights (ADR 0029 §5).
  `install-from-source.cmd` invokes full `System32` Windows PowerShell 5.1 with
  `-ExecutionPolicy RemoteSigned` for that run only (never `Bypass`; organization policy still wins),
  never resolves `powershell.exe` from the checkout, writes its outcome to a gitignored log outside
  `AppData`, and stays open. A person opens it; packaged-host agents never do, while
  unpackaged-terminal agents may run `install.ps1 -FromSource` with the same checks, or `pwrtmr`,
  and relay the person's explicit answer. For `install.ps1 -FromSource`, ADR 0044 §2's single
  approval stands verbatim including re-approval on identity change (ADR 0047 §2, next entry, for a
  build prepared through the core), reading installed version and commit from installed executables
  rather than the uninstall registry. A running core outside the install folder is named and refused
  without ever being closed or ended (re-checked before the swap after a forced stop and before any
  forced step; differs deliberately from ordinary NSIS maintenance under
  [ADR 0035 §5](0035-command-line-client.md#5-quit)). `#300` slices 3 (extensible source package
  verification with display metadata such as commit, date, subject, digests, and `schema_ceilings`)
  and 4 (`updates.install_source` accepting explicit package path, full `SHA-40` `expected_commit`,
  full canonical `SHA-256` `expected_source_digest` and `expected_package_digest` (added by ADR
  0047),
  `expected_installed_version`, and `expected_installed_commit`, with caller verification of
  recipe/tool versions and never deleting
  the caller's external package folder on success, temporary refusal, or permanent refusal — only
  the core's internal copy under `updates\source\` is deleted, ADR 0044 §1) must be caller-agnostic
  so `install.ps1`, `pwrtmr`, and
  `General -> Updates` (`#565`) share the exact same core contract with zero rework. Slices 3–4 may
  start upon acceptance; a harmless real-PC trial of (a) Explorer double-click `.cmd`
  (real `AppData`, build tools, child outliving window) and (b) independent worker survival across
  PowerTamer quit/relaunch and UI reconnection must run, (a) before slices 5–6 and (b) before
  `#565`'s independent build worker (ADR 0047; new ADR for what depends on it if either fails), and
  the integrated `install-from-source.cmd` with
  `pwrtmr start` is tried again at slice 6 acceptance. Smart App Control ON verification (not
  evaluation mode alone, never toggling the owner's setting) moves to before the first official
  release, tracked under `#57`, with distinct blocked-program errors owned by `install.ps1` (when
  `pt-build` cannot start) and `pt-build` (propagated by `install.ps1` for build
  scripts/proc-macros or built executables), never suggesting disabling or weakening Smart App
  Control. Replacement over an existing install (`#300` slices 3–6) may land and be dogfooded
  independently of slice 7 first-install packaging (ADR 0029 §5 and ADR 0034 §1 stay unchanged for
  slice 7). All unamended ADR 0044 §§1–5 rules stand.
  [ADR 0046](0046-source-install-gates.md#decision)
- **Opt-in background source preparation, bundled build tool, and durable source candidate
  (ADR 0047, accepted 2026-12-27).** Accepted, not implemented yet (#565).
  - **Bundled tool & Git mirror (§1):** `tools\pt-build.exe` ships on `local` and `dev` only
    (excluded from `pr` and `stable`, verified in CI; core accepts it optionally before `#300` slice
    5 raises `source_install` to `1`). Active builds are cancelled and their process tree ended
    before signed updates, **Update and restart**, manual installs, or uninstalls (build cache
    retained), and no build starts again before the end. If the tree does not end within 5 s, the
    core refuses the update (amends ADR 0038 §§3, 5); the installer hook, and
    `install.ps1 -FromSource` after a forced stop, follow `install_stop`, as for `pwrtmr.exe`
    (amends ADR 0035 §§5, 11 and ADR 0044 §4). `tools\pt-build.exe` takes no `update.lock` (amends
    ADR 0009 §3, ADR 0038 §1). Uses a bare internal Git mirror under `build-cache\` starting from an
    empty environment (`GIT_CONFIG_NOSYSTEM=1`, disabled user/global config,
    `GIT_ALLOW_PROTOCOL=https`, `http.followRedirects=false`, `core.symlinks=false`, empty hooks,
    `GIT_NO_REPLACE_OBJECTS=1`, pinned canonical remote, fresh merged-`dev` reachability check).
    `install.ps1 -FromSource` and `install-from-source.cmd` remain permanent fallback paths.
  - **Consent vs replacement (§2):** Clean installs default to `manual` (zero background network);
    `download_only` executes zero candidate code. Opt-in background prep covers verified merged
    `dev` commits while `developer_mode` is on (honest non-sandbox threat model). Revocation clears
    queue and cancels active builds while keeping any ready candidate until **Discard** or install;
    only upstream repo or target branch changes require renewed consent (new verified `pt-build.exe`
    and merged tool/lockfile changes are shown before **Update and restart**). That one consent
    covers every background build (replaces ADR 0029 §4 Gate 1 for them). Manual **Prepare** shows
    the values of ADR 0044 §2's message and approves only the build (Phase 1 bound to running core);
    only **Update and restart** installs a prepared build (never a quit, relaunch, reboot,
    countdown or notification dismissal); it is a separate approval binding `expected_commit`,
    `expected_source_digest`, `expected_package_digest`, installed executable version/commit, and
    recipe/tool provenance with ADR 0038 §3 both-phase revalidation (zero silent substitution).
  - **Candidate slot & worker (§3):** Immutable `updates\source-candidates\<package_digest>\` with
    atomic pointer swap, strictly separate from ADR 0036 `updates\staged\`; only the core verifies
    candidates, moves the pointer and deletes those installed, replaced, found invalid or discarded,
    under `staging.lock` and with no `update-tx.json`; the worker only adds complete ones. Phase 2's
    independent worker holds `build.lock` only (never `update.lock` or `staging.lock`) and survives
    ordinary quit/relaunch.
  - **Resource policy (§4):** Three policies with **Balanced** default (bounded parallelism, Job
    Object low CPU priority class and CPU cap across the child tree, paused on battery and UPS; low
    disk I/O priority measured during implementation; `PROCESS_MODE_BACKGROUND_BEGIN` is not assumed
    inherited). Zero implicit `keep-awake`; measure `Drowsy`/thrashing under PDH `max_core_util`.
  - **CLI parity, probes & agents (§5):** Day-one `pwrtmr` parity (ADR 0035 §14) and `#564`
    notification independence. Fail-closed `LocalCache` virtualization probe applies only to
    programs that build/write/replace for a source update (`install.ps1 -FromSource`, builder, and
    core before `updates.install_source`), not `pwrtmr` commands asking the running core nor `quit`,
    `forget`, or `restore-owned` (amends ADR 0046 §1). Any agent (packaged MSIX or not) may ask the
    running core via `pwrtmr` on the owner's request (packaged-host agents never start the scripts,
    the builder, an installer or PowerTamer itself, by any route, stop when no core answers, and
    report only core results; real-PC reachability check before first use). Trial (a) gates `#300`
    slices 5–6 alone; trial (b) gates only Phase 2's
    independent worker. [ADR 0047](0047-background-source-preparation.md)
- **Resident install (ADR 0038):** `updates\staging.lock` serializes updater work across sessions;
  `update.lock` keeps its role, and `powertamer-ui.exe` and installed mocks started from the install
  folder hold it shared (the UI exits without a window when it cannot). An install closes mock
  launches and is refused (`update_mock_running`) while a mock it launched runs, then drains,
  re-checks admission with live state and runs the ADR 0035 §5 quit routine under its shared lease;
  only then does the core take the exclusive lease without blocking. A tray Quit, a user
  `core.quit` or an unclassified `WM_CLOSE` before that point abandons the install and exits,
  keeping the staged build (a tray Quit or user `core.quit` restores the lighting; a `require_clean`
  one exits only on a clean outcome; a `WM_CLOSE` queued during the drain counts as before); one
  during it is held until the supervisor's ACK or recovery; an installer stop stays refused, and a
  directly started UI is refused at its handshake. A supervisor that does not ACK is ended through
  its own handle, and `update-tx.json` is removed only once its exit or the release of the lock is
  proven. When the lock cannot be taken back within 5 s, or the session ends, the core logs
  `update_lock_lost` with the holder and exits: the only case where it stays stopped without a
  user quit. Before an update replaces any file, the core also ends an active source build, or
  refuses the update if that build has not ended after 5 s (ADR 0047 §1).
  [ADR 0038 §§1–5](0038-resident-update-lock-transition.md#decision)

## Proposed

Not in force until accepted.

None.
