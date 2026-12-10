# Decisions in force

This is a derived summary of the accepted ADRs as they stand today, with superseded rules
removed. It tells a reader what is decided without following supersession chains across files.

- **The ADRs stay authoritative.** Each rule links to its source section. When this summary and
  an ADR disagree, the ADR wins and this summary is fixed.
- **Proposed ADRs are not in force.** They are listed under [Proposed](#proposed) only.
- **Keep it current.** A pull request that adds, accepts, supersedes or amends an ADR updates
  this file in the same pull request ([AGENTS.md](../../AGENTS.md#sources-of-truth)). CI fails
  otherwise.
- "First official release" replaces the older `v0.1.0` point-in-time wording; "v0.1" still names
  a technical baseline ([ADR 0021 §4](0021-dev-before-first-release.md#4-release-anchored-wording-in-earlier-decisions)).

Last aligned with ADR 0021 (accepted 2026-12-10).

## ADR status and later changes

The [ADR index](README.md) gives dates, dependencies, what each ADR supersedes and its issues.
This table adds the reverse view: which later ADRs change each one.

| ADR | Status | Later changed by |
|---|---|---|
| [0001](0001-ui-stack.md) Settings window stack | accepted | 0017 (Icons row) |
| [0002](0002-css-architecture.md) CSS architecture | accepted | 0017 (symbol glyphs) |
| [0003](0003-interface-language.md) Interface language | accepted | 0010 (settles the open format question) |
| [0004](0004-tier-state-machine.md) Tier state machine | accepted | amended by 0008, 0013, 0014, 0015; 0016 (§7 Active baseline); 0011 (Away display policy, when its replacement ships) |
| [0005](0005-mutation-journal.md) Mutation journal | accepted | 0012 (§2 connection evidence, §3 restore-only exception); 0016 (§6 uninstall default); 0019 (§§3–4 recovery evidence); 0011 (model quirks, when its replacement ships) |
| [0006](0006-contracts-protocol-mock.md) Contracts, protocol, mock | accepted | 0007 (helper executable); amended by 0008, 0013, 0014, 0015; 0016 (§4 sole journal); 0018 (§2 mock pipe naming); 0019 (§3 badges); 0020 (§1 `unavailable`, keep-awake fields, §2 write outcomes); 0011 (monitor off command, when its replacement ships) |
| [0007](0007-elevated-helper.md) Elevated helper | accepted | — |
| [0008](0008-process-rules.md) Process rules | accepted | amended by 0014, 0015 (§6) |
| [0009](0009-releases-channels-updater.md) Releases and updater | accepted | 0007 (helper packaging); 0016 (§3 drain and schema ceilings); 0019 (§3 gate 4); 0021 (§2 activation staging, §1 bump rules before the first official release) |
| [0010](0010-message-catalogs.md) Message catalogs | accepted | — |
| [0011](0011-monitor-capabilities.md) Monitor capabilities | accepted, takes effect when its replacement ships | — |
| [0012](0012-connector-scoped-monitor-recovery.md) Connector-scoped recovery | accepted | 0019 (Consequences) |
| [0013](0013-collection-layer.md) Collection layer | accepted | amended by 0008, 0014, 0015 |
| [0014](0014-profiles.md) Profiles | accepted | — |
| [0015](0015-fans.md) Fans and sensors | accepted | — |
| [0016](0016-persistent-mutations.md) Persistent mutations | accepted | — |
| [0017](0017-icon-sources.md) Icon sources | accepted | — |
| [0018](0018-isolated-mock-instance.md) Isolated mock instance | accepted | — |
| [0019](0019-monitor-loss-at-return.md) Monitor loss at return | accepted | — |
| [0020](0020-real-core-contract-extensions.md) Real core contract extensions | accepted | — |
| [0021](0021-dev-before-first-release.md) `dev` before the first release | accepted | — |
| [0022](0022-mock-profiles.md) Mock profiles | proposed | — |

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
- Icons are monochrome, from Segoe Fluent Icons (system font, never bundled) first, then bundled
  Fluent UI System Icons SVGs, then custom monoline SVGs. Glyphs are `aria-hidden` characters
  styled by a `.pt-*` rule; SVGs use the `.pt-icon` mask. No `Game` glyph for GPU.
  [ADR 0017](0017-icon-sources.md#decision)
- CSS has one owner per kind of rule, a single `@layer` statement in `index.css`
  (`reset, tokens, base, components, views, utilities`), tokens from WinUI 3 theme resources in
  `tokens.css`, flat `.pt-*` classes with `data-*` variants and native or ARIA state, exactly six
  utilities, and lint, architecture and token-sync checks.
  [ADR 0002](0002-css-architecture.md#decision)

## Language and messages

- English is the source and French the first translation; both catalogs change in the same pull
  request. Keys are namespaced by section, plurals live inside one key. No user-facing text in
  code; the core sends codes and data, never sentences.
  [ADR 0003](0003-interface-language.md#decision)
- Catalogs are Project Fluent files in `locales/<locale>/<section>.ftl`, read by `fluent-bundle`
  in the core and `@fluent/bundle` in the window. CI checks syntax, key sets and message
  signatures. A missing message falls back to English, then to the key, without crashing. The
  user's language choice, else the Windows UI language, selects the catalog by BCP 47 matching;
  the core applies a change without restart.
  [ADR 0010](0010-message-catalogs.md#decision)

## Tiers and observation

- Three tiers, `Active`, `Away` and `Drowsy`, plus control states. Observed context, effective
  tier and control, desired settings and verified applied settings stay four separate layers; a
  selected tier is never proof of application. Unknown evidence is never positive presence.
  [ADR 0004 §1](0004-tier-state-machine.md#1-tier-contract-and-separation-of-concerns)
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
  up to 1 Hz. Only suspend and shutdown stop all collection. Quiet `Active` keeps 0 periodic
  wake-ups. [ADR 0013](0013-collection-layer.md#decision)

## Monitors

- New Off requires per-instance opt-in, exact instance identity, the local console and every
  journal guard. Records carry causation confidence (`confirmed`, `presumed`, `uncertain`), not
  proof of ownership. [ADR 0005 §1](0005-mutation-journal.md#1-ownership-confidence-pre-write-checks-and-yield)
- Until ADR 0011's replacement ships, the v0.1 model-quirk guards apply. Once it ships, monitors
  are identified per instance and connection, capabilities are learned from complete off/wake
  cycles, the user picks a desired mode and the core computes an eligible one, and the model table
  is retired. [ADR 0011](0011-monitor-capabilities.md#decision)
- Recovery first targets the exact instance. If it is missing, ADR 0012 allows one connector-scoped
  On write to a single live same-model candidate on the recorded adapter and target, with a
  non-On pre-read and an On read-back on the same handle. Offline `--restore-owned` requires exact
  identity. [ADR 0012 §2](0012-connector-scoped-monitor-recovery.md#2-restore-when-the-exact-instance-is-missing)
- After a recorded disappearance, the exact instance's return on an active display path retires
  the record as `resolved_by_active_path` without a DDC write. Exhausted loss shows the error badge,
  a status line and one balloon per incident per core session. Retained lost or
  `restore_unverified` records block automatic update apply. The tray no longer offers "Turn
  monitors back on". [ADR 0019](0019-monitor-loss-at-return.md#decision)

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
  required and optional groups, machine-wide exclusion for machine resources, and read-only
  recovery projections. [ADR 0016 §§1–6](0016-persistent-mutations.md#decision)
- Windows power policy goes through one PowerTamer scheme, a copy of the user's active scheme
  where modules write only the settings they own. The module is active exactly when that scheme
  is active; a switch away by another actor disables it with a notification.
  [ADR 0016 §7](0016-persistent-mutations.md#7-powertamer-power-scheme-owner-decision-2026-12-05-132)
- Uninstall runs `--restore-owned` and distinguishes verified, unverified and incomplete
  outcomes; with unresolved recovery it keeps the minimum recovery store by default, with explicit
  discard available. [ADR 0005 §6](0005-mutation-journal.md#6-uninstall-56),
  [ADR 0016 §4](0016-persistent-mutations.md#4-ownership-and-lifecycle-recovery)

## Privilege boundary

- The core and UI never run elevated. Elevated roles are a protected Program Files copy of the
  same `powertamer.exe`, started by fixed Task Scheduler tasks after explicit administrator
  consent for one enrolled account. [ADR 0007 §§1–2](0007-elevated-helper.md#1-roles-and-lifetime)
- The helper accepts a closed, typed command surface bounded by administrator-approved policy and
  verifies each operation itself; it never trusts the core's decision. A recovery-only role can
  only hand fans back to automatic mode. [ADR 0007 §§3–6](0007-elevated-helper.md#3-closed-command-surface)

## Process rules, profiles and fans

- A process rule has one executable selector (full path preferred, basename by explicit choice)
  and typed settings, each with a verified setter, exact prior read and conditional restore. CPU
  Sets by default, hard affinity only by explicit choice. Rules apply from the shared start event
  source with no polling fallback; process writes wait for the ADR 0016 contract. Coexist with
  Process Lasso by default and yield when it owns a setting.
  [ADR 0008](0008-process-rules.md#decision)
- Policy has three layers: `hardware_baseline`, `per_process_policy` and transient `tier_policy`.
  Profiles are typed partial configurations with immutable pinned revisions; meta-profiles pin
  children. Triggers are one optional binding per tier plus one manual selection; a pure resolver
  produces a deterministic plan with a preview. Saving a profile grants no write authority.
  [ADR 0014](0014-profiles.md#decision), [ADR 0008 §6](0008-process-rules.md#6-policy-layers-and-profiles)
- Fans are a `fans` profile type driven by a pure engine, with two backends: the user's Fan
  Control installation, or native adapters (NVML first). One writer per physical fan, verified
  handback from any previous owner, and qualified fail-safe handback when the writer stops.
  [ADR 0015](0015-fans.md#decision)

## Contracts, protocol and mock

- The core exposes named sections (`status`, `monitors`, `tiers`, `keepAwake`, `general`; reserved
  `cpu`, `gpu`, `profiles`, plus `fans`) with a uniform envelope and the four observable layers.
  Action eligibility is computed only by the core. Unsupported sections still return a snapshot
  with an `unavailable_reason`. [ADR 0006 §1](0006-contracts-protocol-mock.md#1-section-contracts)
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
  bypasses the pipe. [ADR 0006 §5](0006-contracts-protocol-mock.md#5-mock-core-boundary--contract-conformance-fixtures)
- Mock instances use their own pipe namespace `PowerTamer.Mock.v1.s<session>.<tag>`, a verified
  `mock` handshake, an opt-in tray, a purple filled-cube identity and a "Simulated data" banner.
  Mock mode has zero side effects on real state and is compiled out of `stable`.
  [ADR 0018](0018-isolated-mock-instance.md#decision)

## Updates

- The signed native updater offers `Stable` (default) and `Dev` channels and four policies
  (`disabled`, `notify_only`, `download_and_prompt` by default, opt-in `auto_stage_and_apply`).
  Only the core makes HTTPS requests, through WinHTTP; manifests are verified with Minisign and the
  swap is safe with `.prev` rollback. It is off on `local`, `pr` and non-installed builds.
  [ADR 0009 §3](0009-releases-channels-updater.md#3-signed-native-auto-updater)
- Before a swap, every PowerTamer journal must drain and the helper's fan handback conditions must
  hold; unresolved monitor records (except `resolved_by_active_path`) block automatic apply.
  [ADR 0016 §2](0016-persistent-mutations.md#2-journal-and-writers-36-47),
  [ADR 0019 §3](0019-monitor-loss-at-return.md#3-apply-the-updater-gate)
- The updater and `dev-channel` publication stay inactive until the owner enables them.
  [ADR 0021 §3](0021-dev-before-first-release.md#3-no-publication-until-the-owner-activates-it)

## Proposed

Not in force until accepted.

- [ADR 0022](0022-mock-profiles.md): conformance and exploratory mock profiles, with an isolated
  exploration adapter for unpromoted UX experiments (#190).
