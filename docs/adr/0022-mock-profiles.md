# ADR 0022: Conformance and exploratory mock profiles

- Status: accepted
- Date: 2026-12-09
- Accepted: 2026-12-11
- Partially supersedes: the UI-side mock prohibition in
  [ADR 0006](0006-contracts-protocol-mock.md#5-mock-core-boundary--contract-conformance-fixtures)
  §5 and its matching rejected alternative, for unpromoted exploratory content only
- Extends: [ADR 0006](0006-contracts-protocol-mock.md) §2 (mock handshake) and
  [ADR 0018](0018-isolated-mock-instance.md) §§1–5 (profile selection, identity and exclusion)
- Builds on: [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md),
  [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0009](0009-releases-channels-updater.md),
  [ADR 0018](0018-isolated-mock-instance.md), [ADR 0020](0020-real-core-contract-extensions.md)
- Issues: #190 (this decision), #189, #180, #191, #133

*Extended by [ADR 0028](0028-in-app-mock-launcher.md) (2026-12-14), §§1–5: on mock-capable
builds (`local`, `pr`, `dev`) with effective `developer_mode` on, the real core exposes explicit
per-profile launchers for `conformance` (`dev-conformance`) and `exploratory` (`dev-exploratory`)
in the real tray and main UI without weakening profile gating, handshake validation or `stable`
exclusion.*

*Extended by [ADR 0029](0029-pr-mock-preview-launcher.md#decision) (2026-12-16), §§1–3: the
Preview Manager lets the owner select `conformance` or `exploratory` (constrained to profiles
declared in the staged package's manifest, with no silent fallback) for multi-source preview builds
and side-by-side comparisons while preserving profile handshake verification and `stable`
compile-time exclusion.*

## Context

Owner review of the future settings window needs realistic workflows before the team commits to
production contracts. The same Svelte and Tauri interface also needs a strict reference against
which to check existing behavior. ADR 0006 §5 keeps authoritativeness and evidence on the existing
named-pipe boundary. ADR 0018 isolates an instance from the resident real core. This decision
allows design experiments while preserving both guarantees for integrated features.

## Decision

### 1. Two mock profiles

| Profile | Purpose | Content |
| --- | --- | --- |
| Conformance | Verify the integrated application at the corresponding source revision | One-to-one functional and UX parity for integrated features, with shared contracts, codecs, validation and deterministic fixtures. The mock identity and simulated inputs and outcomes are visible. Experimental routes, fixtures and actions are excluded from this profile. |
| Exploratory | Review unpromoted UX with the owner | The same integrated views and conformance transport, plus gated design experiments with clearly marked illustrative data, inert controls or isolated interactions. This profile supplies UX review evidence only. |

Build conformance on both `main` and the planned integration branch, with each build matching
its own real core and UI. For a published release, build the matching conformance pair from the
exact released source using approved development or test build provenance under ADR 0009 and
ADR 0018. The distributed `stable` pair remains free of mock support. Develop experiments mainly
on `dev` once that branch is active. A branch identifies source, a channel identifies build
provenance, the runtime mode selects the real or mock target, and the mock profile identifies the
purpose of a mock instance. Each axis is explicit. This decision leaves branch activation and
release policy to their governing decisions.

### 2. Launch identity and fail-closed profile validation

- The paired launcher selects the runtime mode, canonical tag and mock profile before either
  executable starts. Both executables accept the same typed mock-only selection
  (`--mock-profile=conformance` or `--mock-profile=exploratory`). Existing mock launches that omit
  the profile request conformance in a profile-aware pair. This default selects the expected
  profile and still requires handshake verification. An unknown, repeated or real-mode profile
  argument fails startup. A window or scenario selector cannot change the launch target or profile.
- Keep ADR 0018's real pipe, exact mock pipe namespace and canonical tag rules. One server owns
  each mock session and tag regardless of mock profile. Use different tags for concurrent mock
  instances. A tag does not select or attest a profile.
- Add a mock-only profile field to the shared handshake. In a profile-aware pair, a mock
  `hello` declares the expected profile and `welcome` reports the server's fixed launch profile.
  The server rejects missing, unknown and mismatched mock profiles before accepting requests.
  The Rust bridge requires the expected mode, session and profile from its validated peer
  on initial connect and every reconnect. Real handshakes retain the real-mode requirements
  and carry no mock profile. Reject missing, invalid or mismatched identity. The process stays
  bound to its selected target with zero fallback across modes, profiles or tags. After
  disconnect, invalidate eligibility and runtime experiment state and require a fresh verified
  handshake and snapshot before re-enabling interactions. Interrupted writes are never replayed.
  Upgrade the two profile-aware development executables as a pair. A pre-profile client omits
  the required mock `hello` field, and a pre-profile server omits the required mock `welcome`
  field. The profile-aware endpoint rejects each mixed-version launch and closes the connection.
  The selected profile remains unavailable. An omitted CLI profile still requires the
  profile-aware client to send and verify conformance explicitly.
- Choose window activation and WebView2 storage identity before either is initialized. Both
  add mock profile to ADR 0018's session and canonical tag scope, so a mismatched launch cannot
  activate the other profile's window or reuse its cache. The optional mock tray launches
  Settings with its own profile and tag and Quit targets only that instance. Carry the localized
  profile identity alongside the simulated identity on the window and optional tray, including
  during disconnect. An exploratory label describes the launch. Verified eligibility to open an
  experiment comes from the Rust bridge for the current connection only.

### 3. Isolated exploration adapter

Use a mock-only exploration adapter in the shared Tauri/Svelte application. The Tauri host
enables that adapter only for the explicitly requested and verified exploratory connection.
It gates adapter commands on the current profile and connection and revokes eligibility on
disconnect. The adapter holds illustrative fixtures or interaction state in memory and provides
a separate interface for experiments. View routing uses the host's verified capability. Browser
state, route names and request arguments cannot enable adapter commands. Content without
authorized simulated behavior may show an explanatory preview or an inert control.

Bind verified admission and each adapter command to the current connection generation. Check
that generation at dispatch, before committing asynchronous adapter state, and before delivering
results or events to the view. A disconnect or replacement invalidates the generation and its
runtime state. A result from that generation cannot mutate or repopulate a fresh generation,
even after reconnecting with the same session, tag and profile. Local illustrative drafts may
survive for explicit review. Identify them as drafts and require a new user action after fresh
admission to submit them.

This is the full extent of the exception to ADR 0006 §5's UI-side mock prohibition. An experiment
has its own models and event handlers. It has no access to the real settings, hardware, system
command or persistence adapters, and it cannot supply a section snapshot, override an action
descriptor, substitute an applied-state observation, infer authority, issue production
`section.patch` or `section.action` calls, or forge conformance fixtures. All integrated reads,
writes and events keep the shared named-pipe path, contracts, codecs, validation, provenance and
authorization. Keep experimental labels distinct from hardware observations. Mock activity
retains `origin: "mock"` and simulated evidence retains `simulated: true` where ADR 0006 requires it.
The localized UI labels illustrative outcomes and does not claim a real operation succeeded.

Keep ADR 0018's peer executable verification, session lookup, pipe ACL and initial ownership
checks, reconnect rules, install separation and side-effect boundary for both profiles. Never
open real product state, logs, journals, configuration, hardware or policy adapters, autostart
stores, updater, elevated helper or recovery. Read Windows rendering settings only as permitted
by ADR 0018. Persist WebView2 runtime and cache data only within the isolated target profile.
The development helper owns paired launches. The Tauri UI does not spawn or manage the core.

Use the same validated build channel across core, Tauri and frontend asset production. Compile
out both profiles in `stable`, including launch parsing, redirection, adapter commands, scenarios,
experimental routes, actions, catalogs, UI identity and assets. Apply the exclusion to assembled
artifacts. In permitted mock-capable builds, real and conformance launches cannot activate or
reach unpromoted content or mutations. Disabling a navigation item alone does not enforce this
restriction.

### 4. Scenarios and promotion

A mock-only scenario selector may load named, deterministic fixtures for the selected profile
and instance. Scope any reset to that instance. Conformance scenarios exercise the shared contract
fixture suite. Exploratory scenarios provide illustrative equipment, topology, competing tools,
roles, stale evidence and state transitions. Use fixture data and keep the two fixture sets
isolated. Scenario changes cannot change the profile, transport or write authority.

Start with an owner scenario and reuse the shared route structure, components, styles and
catalogs. Record owner UX acceptance, open feasibility questions and the evidence needed for
promotion. Define or refine production contracts after the design justifies them. Add conformance
coverage and verify the implemented feature against the real core, with core-owned authorization,
persistence and system effects. Promote the existing view or control by switching it to the
integrated path and removing its exploratory data and action handlers. The resulting view
renders hardware, permission and degraded states from the authoritative capability. Those
states describe an integrated feature. Experimental availability describes a design awaiting
promotion. Keep UX acceptance, conformance, real integration and release acceptance distinct.

The first Pass 3 preview may use the existing isolated conformance mock. Pass 3 has no
dependency on implementing the exploratory profile. The proposed exception takes effect on
acceptance of this ADR and after the required documentation alignment.

## Alternative considered

**Extend the isolated mock core with an experimental namespace.** This would keep experimental
traffic behind a process boundary and make it practical to exercise multi-client exploratory
state. It would also require versioning trial envelopes and routing new messages through Rust
for each design iteration. The selected adapter changes fewer contracts and keeps trial data
outside production protocol types. Revisit a mock-only core namespace through a separate review
if multiple clients need to share experimental state. An experimental namespace would still
require explicit profile gating and exclusion from conformance, real and `stable` builds.

## Alignment on acceptance

- Update ADR 0006 with dated, scoped notes for §2's mock handshake and §5's exploratory-only
  exception, including the matching rejected alternative. Keep the existing real handshake,
  transport, provenance, authorization and shared conformance fixture rules.
- Update ADR 0018 with a dated amendment to §§1–5 and its rejected in-process mock alternative.
  Record the additional profile check and activation/cache scope. Preserve §§1–6's namespace,
  transport, peer, reconnect, side-effect, icon and channel guarantees. Record which additional
  experimental paths and assets the same `stable` exclusion covers.
- Align the UI architecture in [the specification](../spec.md#architecture) with the local-only
  adapter and shared integrated paths. Add the approved boundary to the Settings window
  instructions in [AGENTS.md](../../apps/ui/AGENTS.md#settings-window-powertamer-ui). Update the index from
  under review to accepted. Keep the original dates and historical rationale. Land this
  alignment with acceptance, or in an explicitly scheduled, bounded documentation follow-up
  before any implementation that depends on it.

## Claims to verify at implementation

- Run shared contract fixtures against corresponding mock and non-destructive real adapters at
  each integrated source revision. Compare the shared views for matching snapshots and action
  capabilities. Exercise an integrated view in both modes through paired native WebView2 IPC.
- Prove a real core and both mock profiles can coexist using distinct isolated targets. Verify
  same-tag collisions, unknown/missing/wrong profiles, peer and session mismatches, reconnect,
  scope of WebView2 data, and Settings and Quit routing when the mock tray is enabled. Demonstrate
  fresh state after reconnect and zero automatic replay. Exercise both mixed-version directions
  and absent, invalid and mismatched fields at initial connect and reconnect, including the
  omitted CLI default. Delay an exploratory command and result across disconnect and reconnect.
  Verify the new generation's state and view remain unchanged and the user must explicitly
  resubmit any retained local draft.
- Exercise one unpromoted workflow in exploratory mode before introducing its production contract.
  Verify direct navigation and adapter calls cannot activate it in conformance, real mode or a
  disconnected window. Use keyboard and Narrator checks along with English and French layouts
  under light, dark and Contrast Themes, narrow widths and increased text scale.
- Inspect the assembled `stable` artifacts for absence of both profiles and their routes,
  commands, scenarios, catalogs and assets. Verify that mock activities only touch their
  in-memory adapters, permitted rendering settings and isolated WebView2 storage.
