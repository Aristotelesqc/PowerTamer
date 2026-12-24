# ADR 0006: Section contracts, local protocol and mock boundary

- Status: accepted
- Date: 2026-12-02
- Builds on: [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md),
  [ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md)
- Issues: #46 (this ADR), #15 (pipe implementation), #14 (tray contract), #11 (parent); coordinates
  with #12, #29, #36, #38, #44, #45, #47, #49, #50-#54, #59, #60, #63

## Context

PowerTamer splits responsibilities across three executables (`docs/spec.md`):

- `powertamer` (core) runs continuously in the user session and owns all state, tier transitions,
  keep-awake requests, DDC/CI monitor control, power-plan switching, mutation journaling, and the
  native tray icon (`Shell_NotifyIcon`).
- `powertamer-ui` runs only while the settings window is open (ADR 0001). Its Rust side is the
  settings UI's sole client of the core's named pipe; it holds no business logic, no policy
  inference, and no localized status strings outside ADR 0003 catalogs.
- `powertamer-elevated` (#47, ADR 0007) runs on demand for optional admin-only hardware/plan writes
  and is invoked only by the core, never directly by the UI.

In addition, local same-session tools connect to the core over the same local channel: short-lived
CLI `do`/`undo` hooks manage ADR 0004 remote-stream leases using **unbound** TTL-bounded leases
(with `undo` calling `lease.release`), whereas long-lived streaming hosts may hold **bound**
process-handle leases.

Without one contract covering section payloads, action authorization, capability metadata,
named-pipe framing and hardening, tray glyphs/badges, structured diagnostic envelopes, and the
mock-core boundary, UI views (#50-#54), pipe transport (#15), tray rendering (#14, #63), composable
profiles (#59), structured logging (#60), and UI prototype mocks (#38) would diverge.

*Amended by [ADR 0011](0011-monitor-capabilities.md#supersedes) (accepted 2026-12-03; takes effect
when its replacement ships): its replacement changes section 1's monitor off command into a desired
mode, with separate evidence and authorization fields. Section 5 fixtures use the same result and
provenance fields and retain their simulated origin.*

*Amended on 2026-12-05 by [ADR 0008](0008-process-rules.md), [ADR 0013](0013-collection-layer.md),
[ADR 0014](0014-profiles.md), and [ADR 0015](0015-fans.md):*
- *[ADR 0013](0013-collection-layer.md) (§§1–5, Alignment): §§1 and 3 distinguish tier-sampling
  suspension from active live telemetry demand (read-only state does not itself imply sampling
  demand); §2 adds additive signal selection, accepted-rate negotiation, bounded history reads, and scoped process
  catalog reads; §4 excludes raw process identity/metadata from diagnostics; §5 adds collection
  lifecycle fixtures.*
- *[ADR 0008](0008-process-rules.md) (Alignment) and [ADR 0014](0014-profiles.md) (§§1, 3–5,
  Alignment): activate the `profiles` section contract, replace §1's temporary `"baseline"` patch
  target with explicit pinned-revision edits, define preview/activation/release actions, extend
  `desired_settings` provenance for merged/multi-contributor values, add process/profile read-only
  catalog/preview reads and coverage/capability codes, scope §2's pipe-peer basename allowance to
  pipe-peer checks, and extend §5 fixtures. (Persistent process writes await `#78`.)*
- *[ADR 0015](0015-fans.md) (Alignment): adds the `fans` section and profile type, capabilities,
  actions, sensor subscriptions, redacted diagnostics, and shared real/mock fixtures in §§1–5.*

*The versioned named-pipe framing, ACLs, language-neutral error/state model, core-computed action
eligibility, and mock provenance boundary stand.*

*Amended on 2026-12-18 by [ADR 0032](0032-openrgb-lighting-rules.md#7-contract-and-interface)
(Alignment): adds the active `lighting` section (integration state, reachability, protocol
version, profile list, active profile when known, rules, base profile, last outcomes; Retry and
Capture current lighting actions).*

*Extended on 2026-12-19 by [ADR 0037](0037-processor-graphics-observation.md#3-live-contract)
(§2): optional `signals` on `events.subscribe`, `accepted_interval_ms` and per-signal states in
its result, a `telemetry_signals` capability, a read-only `hardware.describe` method and the
`telemetry.sample` payload.*

*Extended on 2026-12-22 by [ADR 0040](0040-telemetry-subscriptions.md#decision) (§2): a
connection holds at most one state part, one `log.line` part and one telemetry part, each with its
own `subscription_id`; `events.subscribe` replaces only the parts it names and
`telemetry.subscribe` / `telemetry.unsubscribe` act on the telemetry part only; requests are
validated before any change; a replacement drops only its own part's queued events, not counted
as drops; the `telemetry.sample` payload carries its `subscription_id`.*

*Partially superseded by [ADR 0007](0007-elevated-helper.md) (2026-12-05): the separate
`powertamer-elevated` executable in Context becomes elevated roles of the same `powertamer.exe`,
a protected copy started by fixed Task Scheduler roles over its own private pipe, never through
the section 2 session-pipe check. The sole-journal statement in section 4 (item 3) holds for
v0.1 monitors; privileged records live in the helper's protected store (#78). The section
contracts, the session-pipe trust model and section 2's no-passthrough rule stand.*

*Partially superseded by [ADR 0016](0016-persistent-mutations.md) (2026-12-05), §2: the
sole-journal statement in section 4 (item 3) holds for v0.1 monitors; other persistent
mutations use ADR 0016's journal. Section contracts, the pipe and the mock boundary stand.*

*Partially superseded by [ADR 0018](0018-isolated-mock-instance.md) (2026-12-07): section 2's
pipe naming and session-ID fallback change for mock mode only. Mock targets use
`\\.\pipe\PowerTamer.Mock.v1.s<session_id>.<tag>` with canonical lowercase tags and require a
successful session-ID lookup. ADR 0018 extends section 2 with symmetric UI handshake mode
enforcement, section 3 with an opt-in mock tray and distinct visual identity, and section 5 with
isolated Settings activation and profiles, read-only presentation boundaries, and compile-time
exclusion from `stable` builds. The real pipe and its `s-unknown` fallback, the user SID DACL,
local-client checks, initial pipe ownership and peer executable verification, same-user trust
model, framing, queues, and section contracts stand. So do the mock provenance requirements and
the prohibitions on real hardware and journal writes.*

*Partially superseded by and extended by [ADR 0020](0020-real-core-contract-extensions.md)
(2026-12-08): §1 (and the matching `TrayState` fields in §3) adds `"unavailable"` to the closed
v1 `effective_tier` and `control_mode` sets, adds per-session keep-awake observations, and
allows `active: null` on passive `competing_keep_awake` detections. §2 adds typed
`error.details.write_outcome` outcomes for failed section writes. Versioned framing, ACLs,
the section structure, and mock provenance rules still apply.*

*Partially superseded by and extended by [ADR 0022](0022-mock-profiles.md) (2026-12-11): section
5's prohibition of UI-side mock bypasses and client-side state inference no longer covers unpromoted
exploratory content, which may use a mock-only exploration adapter on a verified exploratory
connection only. Section 2's mock handshake gains a mock-only profile field (conformance or
exploratory) that fails closed. Every integrated read, write and event keeps the shared named-pipe
path, contracts, codecs, validation, provenance and authorization, and the conformance fixture
suite is unchanged.*

*Extended by [ADR 0030](0030-monitor-layout-write.md#decision) (2026-12-16): the `monitors` section
adds a core-owned layout write action (`LayoutRequest` carrying `expected_topology_generation` and
stable live `adapter_luid + source_id` identities) with typed outcomes (`verified`, `mismatch`,
`unavailable`, `failed`), matching conformance mock validation/state updates (never touching real
displays), and strict recovery-priority fencing on the monitor gate.*


*Amended and extended by [ADR 0035](0035-command-line-client.md) (2026-12-19): §1 gains the `core.quit` result and its
optional `require_clean` and `installer_stop` parameters, the `core.open_ui` action in the `status` section, a `source: "saved"`
marker on snapshots answered without a core, and an optional `wake_at_lock` on
`monitors.set_opt_in`; §2 gains `pwrtmr` as a second same-session local client, the reasons
`quit_in_progress`, `restoration_not_clean`, `requires_core`, `core_not_answering`, `not_running`,
`job_no_breakaway`, `file_exists`, `path_limit` and `not_installed`, a "show page" signal to
`powertamer-ui`, the one-request internal channel `powertamer.exe --request`, `cli_output` and
`cli_timeout` in the `welcome` capabilities, and a droppable `log.line` event topic. §3's
second-launch rule applies only to a launch of `powertamer.exe` without arguments, and the user
setting `second_launch=nothing` applies only while the tray icon is visible. With it hidden,
a second launch without arguments always opens or focuses Settings (spec Principle 9).
Logon and maintenance starts use `--background`. Every other rule stands.*

## Decision

### 1. Section contracts

*Partially superseded by and extended by [ADR 0020](0020-real-core-contract-extensions.md#decision)
(2026-12-08):* `effective_tier` and `control_mode` add `"unavailable"` within v1;
`keepAwake.observed_context` reports per-session `session_enabled`, `active` (`Option<bool>`),
`apply_error`, `reason_error`, and `apply_pending`; passive `competing_keep_awake` entries
allow `active: null`. The four-layer separation, section registry, and write-role rules stand.

#### Section registry and uniform envelope

Every settings area corresponds to a named section matching ADR 0003 namespaces:

- **Active v1 sections:** `status`, `monitors`, `tiers`, `keepAwake`, `general`.
- **Reserved future sections:** `cpu`, `gpu`, `profiles`.

Unimplemented or hardware-unsupported sections still return a valid section snapshot with
`capability.write_role = "unsupported"` and a language-neutral `unavailable_reason` code (Principle
9: never omit availability or render a dead switch).

Each section snapshot (`section.get` / `section.list`) uses one uniform structure preserving the
four separately observable layers from ADR 0004 (section 1):

```json
{
  "section": "tiers",
  "revision": 42,
  "capability": {
    "scope": "machine",
    "write_role": "authorized_writer",
    "unavailable_reason": null,
    "owner_hint": null
  },
  "observed_context": {},
  "effective_tier_and_control": {},
  "desired_settings": {},
  "verified_applied_settings": [],
  "actions": []
}
```

#### Four-layer observable separation (ADR 0004)

1. **`observed_context`:** Raw and normalized OS/sensor evidence plus cause codes (`presence`,
   `input_origin`, `display_state`, `away_inhibitors`, `pdh_sampler_state`, `cpu_metrics`,
   `power_source`, `energy_saver`, `active_scheme`, `external_owners`, monitor EDID/capabilities,
   and `competing_keep_awake`). Unknown evidence never reports positive local presence. When load
   sampling is stopped (ADR 0004 section 5), `observed_context` explicitly reports
   `sampling_suspended: true` rather than a stale numeric reading. For `keepAwake` (#12),
   `observed_context.competing_keep_awake` reports read-only passive detections (`{ "tool_id":
   "powertoys_awake" | "process_lasso_keep_awake" | "caffeine" | ..., "detection_source":
   "process" | "config_file" | "process_and_config", "active": bool }`), refreshed on demand
   (startup, section read, and keep-awake toggle — zero polling); per Principle 2, PowerTamer warns
   and offers guided navigation rather than silently mutating third-party configuration files.
2. **`effective_tier_and_control`:**
   - `effective_tier`: `"active" | "away" | "drowsy"`;
   - `control_mode`: `"automatic" | "disabled" | "paused" | "manual_override" | "remote_stream_lease" | "shutdown"`;
   - `tiers_enabled`: `bool` (`control_mode != "disabled"`);
   - `passive_yielded`: `bool` (orthogonal ownership-yield flag per ADR 0004 sections 1 and 3:
     `Passive / Yielded` applies at every precedence level, including when `control_mode` is
     `"disabled"` or `"paused"`);
   - `cause_code`, active `manual_override` state (target tier, remaining TTL,
     `throttles_live_lease` warning flag), and active `remote_stream_leases` (`lease_id`,
     `owner_label`, `source`, `kind`, `age_sec`, `remaining_ttl_sec`).
   - Under a live remote-stream lease with `probable_local` input (ADR 0004 sections 2 and 3),
     `effective_tier` moves to `"active"` and remains `"active"` until the last live lease ends,
     while `control_mode` stays `"remote_stream_lease"` (keeping display yield active).
3. **`desired_settings`:** User configuration and resolved target values (including `#59` profile
   provenance), representing intent only.
4. **`verified_applied_settings`:** Per-resource verified/actual OS or hardware state (`resource_id`,
   `policy_layer`, `resource_state`, `confidence`, `command_sent`, `observed_value`,
   `updated_at_utc`, `yield_cause`, `error_code`). Neither `effective_tier_and_control` nor
   `desired_settings` may ever be presented as proof of applied hardware/OS state.

#### Section read, patch, and action RPC contracts

- **`section.get`:** `params: { "section": string }` (one of `status`, `monitors`, `tiers`,
  `keepAwake`, `general`, `cpu`, `gpu`, `profiles`). Active sections return live snapshots;
  reserved/unimplemented sections (`cpu`, `gpu`, `profiles`) return a valid snapshot with
  `capability.write_role: "unsupported"` and `unavailable_reason: "module_unimplemented"` (or
  `"unsupported_hardware"`). Unrecognized names fail with `unknown_section`.
- **`section.list`:** `params: { "sections"?: string[], "include_reserved"?: bool }` (default `{}`
  returns all active v1 sections; `include_reserved: true` appends `cpu`, `gpu`, `profiles`;
  unknown names in `sections` fail with `unknown_section`). Returns `{ "sections": [...] }`.
- **`section.patch` (declarative setting updates):**
  ```json
  {
    "section": "tiers",
    "expected_revision": 42,
    "profile_id": "baseline",
    "patches": {
      "drowsy_dwell_sec": { "op": "override", "value": 180 },
      "away_idle_override_sec": { "op": "inherit" }
    }
  }
  ```
  - `expected_revision` (optional `u64`, recommended for UI writes): if supplied and different from
    the section's current `revision`, the core rejects the entire call atomically with
    `error_code: "revision_conflict"` and `details: { "expected_revision": 42, "current_revision": 43 }`.
  - `profile_id` (optional, defaults to `"baseline"` until `#59` adds composable profiles).
  - `patches`: non-empty map of field keys (or keyed resource entries such as per-monitor
    `resource_id` settings) to `{ "op": "inherit" | "override" | "release", "value"?: any }` (`value`
    required for `"override"`, forbidden for `"inherit"` and `"release"`).
  - Out-of-bounds values or cross-field invariant violations fail atomically with `out_of_bounds` or
    `invariant_violation` and structured `details` (`field`, `constraint`, `min`, `max`,
    `allowed_values`); the core never silently clamps invalid writes. On success, returns the
    updated section snapshot with incremented `revision`.
- **`section.action` (imperative commands):** Distinct from `section.patch`; used for runtime
  commands rather than persistent setting updates (`tiers.pause`, `tiers.resume`,
  `tiers.override_away`, `tiers.override_drowsy`, `tiers.override_release`, `lease.release`,
  `lease.release_all`, `monitors.restore_now`, `monitors.forget_record`, `core.quit`, etc.):
  ```json
  {
    "section": "monitors",
    "action_id": "monitors.forget_record",
    "expected_revision": 7,
    "params": { "resource_id": "<device_interface_path>" }
  }
  ```
  `params` carries typed per-action arguments (for example `{ "lease_id": string }` for
  `lease.release`, `{ "resource_id": string }` for `monitors.restore_now` /
  `monitors.forget_record`, `{ "resource_id": string, "opt_in": bool }` for `monitors.set_opt_in`,
  or `{}` for `tiers.pause` / `tiers.override_release` / `core.quit`). The core re-validates
  authorization (`action_unavailable` + `unavailable_reason`), `expected_revision` (if provided),
  and parameter types before executing.

#### Typed partial settings (`inherit` / `override` / `release`) and `#59` hooks

Mutations to settings use typed partial patches (`section.patch`) rather than full-document
replacements. Every patchable field (or keyed resource entry, such as a monitor identified by
`EnumDisplayDevicesW` device-interface `resource_id`) carries an explicit operation:

- **`inherit`:** Remove this layer's or profile's explicit setting and fall back to the parent
  profile, base Windows power plan, or conservative default.
- **`override`:** Set an explicit typed value validated by the core against its documented
  min/max/enum bounds and cross-field invariants (for example, ADR 0004 section 4 bounds such as
  `away_idle_override_sec` `null` or `60..=7200`, `drowsy_dwell_sec` `30..=3600`, and
  `drowsy_exit_core_pct >= drowsy_enter_core_pct + 10`; monitor opt-in, off command `4 | 5`, and
  wake-at-lock flag; keep-awake toggle; locale tag or `"system"`; tray icon visibility).
- **`release`:** Explicitly release a transient control setting or field-level override without
  persisting a sticky preference (imperative runtime commands such as `tiers.override_release` and
  `monitors.forget_record` go through `section.action`).

To coordinate with `#59` (composable profiles) without premature coupling, `desired_settings` and
`section.patch` reserve minimal provenance hooks:

- `profile_id` (stable string identifier, e.g. `"baseline"`, `"tier.away"`, `"tier.drowsy"`, or a
  named profile) and monotonic `revision` (`u64`);
- per-resolved-value provenance metadata:
  - `source_profile_id`: stable ID of the winning profile;
  - `source_revision`: `u64` revision of that source profile;
  - `policy_layer`: `"hardware_baseline" | "per_process_policy" | "tier_policy"` (ADR 0004 section
    8, ADR 0005);
  - `conflict_or_skip_reason`: nullable language-neutral code explaining why a higher-priority or
    requested setting was skipped or overridden (e.g. `null`, `"yielded_external_owner"`,
    `"yielded_stream_lease"`, `"yielded_other_session"`, `"unsupported_capability"`,
    `"guardrail_blocked"`, `"apply_failed_breaker"`, `"elevation_required"`).

#### Core-authorized actions

The core computes action eligibility on the server and returns an explicit descriptor for every
action in `actions`:

```json
{
  "action_id": "monitors.restore_now",
  "allowed": false,
  "unavailable_reason": "stream_lease_active"
}
```

- `powertamer-ui` derives enabled/disabled states and explanatory labels exclusively from `allowed`
  and `unavailable_reason` (mapped via ADR 0003 keys). It never infers eligibility client-side
  from tier, session, or ownership fields.
- Standard `action_id` values in v1 include `tiers.pause`, `tiers.resume`, `tiers.set_enabled`,
  `tiers.override_away`, `tiers.override_drowsy`, `tiers.override_release`, `lease.release`,
  `lease.release_all`, `monitors.set_opt_in`, `monitors.restore_now`, `monitors.forget_record`,
  `keepAwake.set_enabled`, `general.set_locale`, `general.set_tray_enabled`, and `core.quit`.
- The core re-validates authorization on every `section.action` or `section.patch` call and rejects
  ineligible calls with `action_unavailable` plus `unavailable_reason`.

#### Capability metadata (`#45`, `#49`)

Every section and per-resource capability record declares:

- **`scope`:** `"session" | "machine"`. Session-scoped concerns (tray icon, local pipe, keep-awake,
  UI locale) remain active in this user's session even when another session holds the physical
  console; machine-scoped concerns (physical monitors over DDC/CI, active power scheme, CPU/GPU
  tuning) require console/machine ownership.
- **`write_role`:** `"authorized_writer" | "read_only_yielding" | "unsupported"`:
  - `"authorized_writer"`: this core instance holds write authority for the scope and no blocking
    external owner or degraded journal prevents writes;
  - `"read_only_yielding"`: supported on this machine, but writes are yielded (e.g.
    `Passive / Yielded` to another active unlocked local session, external owner such as Process
    Lasso, or live `stream_lease` display yield); reads and observations remain live;
  - `"unsupported"`: hardware, OS API, or module is unavailable or unimplemented on this machine.

#### Resource and mutation state mapping (ADR 0005 -> wire/UI)

The wire/UI `resource_state` enum exposes nine language-neutral states, explicitly mapping ADR 0005
journal `phase` values and runtime yield/health states (ADR 0003: codes and data only, never
sentences):

| Wire / UI `resource_state` | Source (ADR 0005 / runtime) | Meaning on the wire |
|---|---|---|
| `"pending"` | ADR 0005 `phase: "intent"` | Durable write-ahead intent persisted before or during an in-flight call; never reported as applied |
| `"applied"` | ADR 0005 `phase: "applied"` | Write succeeded, semantic read-back unavailable (`confidence: "presumed"`) |
| `"verified"` | ADR 0005 `phase: "verified"` | Write succeeded and semantic read-back matched (`confidence: "confirmed"`) |
| `"failed"` | ADR 0005 `phase: "failed"` | Write failed or read-back contradicted target (`confidence: "uncertain"`, carries `error_code`) |
| `"recovery_only"` | ADR 0005 `phase: "recovery_only"` | Opted-out / disabled / paused monitor retaining pending safe restore; no new automatic Off |
| `"restore_unverified"` | ADR 0005 `phase: "restore_unverified"` | Restore call succeeded without read-back confirmation; non-authorizing until reliable `On` or forget |
| `"relinquished"` | ADR 0005 `phase: "relinquished"` | Permanent ownership loss (`external_owner`, `user_action`, `other_session_active`) |
| `"stream_lease"` | Runtime temporary display yield | Live remote-stream lease suspends display writes without relinquishing ownership; reconciles after `lease_handoff_stabilize_sec` |
| `"degraded"` | Journal/subsystem health fault | Fail-closed journal error, outcome persistence failure, blocked native call, or PDH/subsystem fault |

**State precedence on `verified_applied_settings`:** A temporary `"stream_lease"` yield MUST NOT
mask an underlying `"failed"`, `"degraded"`, `"restore_unverified"`, or `"relinquished"` state.
When both apply, `resource_state` retains the underlying fault or unresolved ownership state while
`yield_cause: "stream_lease"` reports the active display yield alongside it; `"stream_lease"` is
used as `resource_state` when an otherwise healthy owned resource is yielded to a live lease.

---

### 2. Versioned named-pipe protocol & hardening (`#15`)

#### Pipe naming, creation flags and ACL

- **Pipe name:** `\\.\pipe\PowerTamer.Core.v1.s<session_id>`, where `<session_id>` is the decimal
  Windows session ID returned by `ProcessIdToSessionId(GetCurrentProcessId(), &session_id)`. If
  `ProcessIdToSessionId` fails, use `\\.\pipe\PowerTamer.Core.v1.s-unknown` (matching ADR 0005's
  `session-unknown.json` isolation so a failed lookup never collides with `s0`, `s1`, etc.).
- **Listener creation (`CreateNamedPipeW`) and client open (`CreateFileW`):**
  - The core creates the initial listener instance with `PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED |
    FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT |
    PIPE_REJECT_REMOTE_CLIENTS`, and `nMaxInstances = MAX_CONCURRENT_CLIENTS` (`8`). Passing
    `FILE_FLAG_FIRST_PIPE_INSTANCE` on the first instance causes `CreateNamedPipeW` to fail closed
    if another process already holds that pipe name.
  - Additional concurrent client instances (up to `MAX_CONCURRENT_CLIENTS = 8`) are created by the
    same owning core process without `FILE_FLAG_FIRST_PIPE_INSTANCE`. The core always keeps at
    least one server pipe handle open (creating/arming the next listening instance before closing a
    finished client handle) so the named pipe never disappears to zero instances and cannot be
    re-squatted via TOCTOU during reconnects.
  - Clients open the pipe with `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION` on `CreateFileW`
    so a server cannot escalate impersonation privileges over the client token.
  - Byte-stream mode with explicit length framing is used rather than Win32 message mode so partial
    overlapped reads/writes behave identically across chunks and never rely on message-buffer
    truncation semantics.
- **DACL:** Every pipe instance carries an explicit `SECURITY_ATTRIBUTES` descriptor whose DACL
  grants read/write access **only** to the current process token's user SID (`TokenUser` via
  `GetTokenInformation`), excluding Everyone, Anonymous, Network, and other local accounts.

#### Peer verification and explicit threat model

- On connect, the core calls `GetNamedPipeClientProcessId` and the client calls
  `GetNamedPipeServerProcessId`, then both open the peer with `PROCESS_QUERY_LIMITED_INFORMATION`
  to inspect its user SID (where accessible) and executable image path (`QueryFullProcessImageNameW`).
  Diagnostic logs record **only the executable basename** (never full local/user directory paths).
- **Defense-in-depth, not a security boundary:** On Windows, processes running under the same user
  account share the user's security boundary (same-user code can inject into or impersonate peer
  processes). Peer process/image inspection is therefore **defense-in-depth** to catch mismatched
  builds or unexpected local callers, **never** a security boundary against same-user malware.
- Because same-user callers are untrusted at the boundary, the core validates every frame, schema,
  enum, numeric bound, and authorization rule on every request.
- **Strict prohibition on elevated-helper command passthrough (`#47`):** The named pipe NEVER
  exposes raw `powertamer-elevated` invocation, command-line forwarding, arbitrary registry/WMI/power
  GUID writes, or unvalidated helper parameters. Any future privileged action (#47 / ADR 0007) may
  be initiated only internally by the core from validated, bounded section settings or actions.

#### Wire framing and size limits

- Every message on the pipe is framed as:
  - 4-byte little-endian `u32` payload length `N`;
  - `N` bytes of valid UTF-8 JSON (no BOM, no newline framing).
- **Hard limits:** `N == 0` and `N > 262_144` (`256 KiB`) are rejected immediately before allocating
  a full payload buffer, closing the client handle with no frame written. Invalid UTF-8 likewise
  closes the handle immediately. If a frame has valid length and valid UTF-8 but malformed JSON, the
  server sends a `response` error frame (`id: null`, `correlation_id: null`, `ok: false`,
  `error_code: "invalid_json"`) and closes that client instance cleanly without disrupting other
  connected clients or core state.

#### Handshake (`hello` / `welcome`)

The first frame sent by every client MUST be `hello`. If a valid JSON frame arrives before `hello`,
the server returns a `response` error (`id` if present else `null`, `correlation_id` if present else
`null`, `ok: false`, `error_code: "handshake_required"`) and disconnects.

- **Client `hello`:**
  ```json
  {
    "type": "hello",
    "protocol_version": 1,
    "supported_versions": [1],
    "client_name": "powertamer-ui",
    "client_version": "0.1.0",
    "client_instance_id": "uuid"
  }
  ```
- **Server `welcome`:**
  ```json
  {
    "type": "welcome",
    "protocol_version": 1,
    "supported_versions": [1],
    "core_version": "0.1.0",
    "mode": "real",
    "session_id": 1,
    "capabilities": {
      "max_frame_bytes": 262144,
      "sections": ["status", "monitors", "tiers", "keepAwake", "general"],
      "supports_leases": true,
      "supports_telemetry": true
    }
  }
  ```
  `mode` is `"real"` or `"mock"`, and `session_id` is `u32` or `null` when `s-unknown`.
- If `supported_versions` has no overlap with the core's supported versions, the server returns a
  structured `response` error (`id: null`, `correlation_id: null`, `ok: false`,
  `error_code: "version_mismatch"`, `details: { "supported_versions": [1], "requested_versions": [...] }`)
  and closes the pipe handle.

#### Request, response and event envelopes

After `welcome`, every frame carries an `"envelope"` discriminator (`"request"`, `"response"`, or
`"event"`):

- **`request`:**
  ```json
  {
    "envelope": "request",
    "id": "req-1",
    "correlation_id": "corr-1",
    "method": "section.get",
    "params": { "section": "tiers" }
  }
  ```
- **`response`:**
  `id` and `correlation_id` are `string | null` (`string` for normal request/response pairs, `null`
  for pre-handshake or unparseable-request error responses):
  ```json
  {
    "envelope": "response",
    "id": "req-1",
    "correlation_id": "corr-1",
    "ok": true,
    "result": {}
  }
  ```
  On failure, `ok` is `false` and `error` replaces `result`:
  ```json
  {
    "envelope": "response",
    "id": "req-1",
    "correlation_id": "corr-1",
    "ok": false,
    "error": {
      "error_code": "out_of_bounds",
      "details": { "field": "drowsy_dwell_sec", "min": 30, "max": 3600 }
    }
  }
  ```
  Reserved language-neutral `error_code` values: `invalid_frame`, `invalid_utf8`, `invalid_json`,
  `version_mismatch`, `handshake_required`, `unknown_method`, `invalid_params`, `out_of_bounds`,
  `invariant_violation`, `revision_conflict`, `unknown_section`, `action_unavailable`,
  `unauthorized_writer`, `lease_not_found`, `lease_conflict`, `queue_full`, `slow_client`,
  `timeout`, `cancelled`, `degraded`, `internal_error`.
- **`event`:**
  Matches section 4's canonical structured event schema (`schema_version`, `seq`, `ts`, `mono_ms`,
  `correlation_id`, `origin`, `source`, `topic`, `payload`):
  ```json
  {
    "envelope": "event",
    "schema_version": 1,
    "seq": 104,
    "ts": "2026-12-02T03:00:00.125Z",
    "mono_ms": 84210,
    "correlation_id": "corr-1",
    "origin": "real",
    "source": "core",
    "topic": "telemetry.sample",
    "payload": {}
  }
  ```

#### Bounded queues, opt-in subscriptions, overflow, timeouts, cancellation and reconnect

- **Bounded queues:** Each client connection enforces a bounded inbound request queue (capacity
  `32`; excess requests fail immediately with `queue_full`) and a bounded outbound event queue
  (capacity `64`). Pipe I/O uses overlapped operations off `WndProc` and never blocks the core
  message loop or violates ADR 0004's `Active` idle wake-up budget.
- **Strictly opt-in push events (`events.subscribe` / `events.unsubscribe`):**
  - By default, connected clients receive **only** `response` frames. Non-subscribing clients (such
    as short-lived CLI `lease.acquire` / `lease.release` callers) NEVER receive unsolicited
    `section.changed`, `tray.changed`, `leases.changed`, or `telemetry.sample` push events.
  - `events.subscribe` (`{ "topics": string[], "min_interval_ms"?: u64, "include_per_core"?: bool }`)
    opts into any subset of `["telemetry.sample", "section.changed", "tray.changed", "leases.changed"]`
    and returns `{ "subscription_id": string, "topics": string[] }`. (`telemetry.subscribe` /
    `telemetry.unsubscribe` are aliases scoped to `topics: ["telemetry.sample"]`.)
  - `events.unsubscribe` (`{ "subscription_id": string }`) stops delivery immediately.
- **Differentiated outbound queue overflow:**
  - **Droppable telemetry (`telemetry.sample`):** when the `64`-event outbound queue is full, the
    core drops the **oldest** queued `telemetry.sample` event (`drop-oldest`), increments per-client
    drop counters, and includes `dropped_events_since_last` and `dropped_events_total` in the next
    delivered `telemetry.sample` payload.
  - **Non-telemetry state notifications (`section.changed`, `tray.changed`, `leases.changed`):**
    never silently discarded behind telemetry. Under backpressure, the core coalesces by replacing
    any older queued notification for the same `(topic, section)` key with the latest revision
    snapshot (preserving monotonic `seq` and marking `coalesced: true` in `payload`). If the queue
    still cannot drain (for example, pending control responses or blocked pipe writes exceed the
    bounded write deadline), the core disconnects the stalled client cleanly (`error_code:
    "slow_client"` when writable, else immediate close), requiring reconnect and snapshot resync.
- **Timeouts and cancellation:** Every request runs under a core-side deadline (default `2000 ms`
  for control/state RPCs; bounded async completion for hardware actions). Clients may send
  `request.cancel` (`{ "target_id": string }`), which returns its own `response`
  (`{ "cancelled": bool }`); if the target request has not yet completed, the target request
  completes with `ok: false`, `error_code: "cancelled"`. If an ADR 0005 hardware/journal mutation
  was already committed, cancellation stops waiting for the target RPC while the core still
  reconciles the mutation safely through generation tracking.
- **Reconnect semantics:** Disconnection automatically drops per-connection `events.subscribe` state
  and cancels any UI-only sampling demand (Principle 9), without cancelling active `unbound` or
  long-lived `bound` stream leases. On reconnect, the client repeats `hello`/`welcome`, fetches
  `section.list` / `section.get` snapshots to resynchronize `revision`, and re-subscribes.

#### Remote-stream lease RPCs (`lease.*`)

Aligned with ADR 0004 (sections 2 and 4):

- **`lease.acquire`:** `{ "kind": "bound" | "unbound", "owner_label": string, "source": string, "ttl_sec"?: u64, "idempotency_key"?: string }`.
  - **Short-lived CLI `do`/`undo` hooks MUST use `"unbound"`** (with `do` awaiting the
    `lease.acquire` response before exiting and `undo` calling `lease.release`). `"bound"` is valid
    **only** when the connected pipe client itself is the long-lived stream host process (or a
    wrapper process whose lifetime spans the stream); otherwise the hook exiting would immediately
    drop the lease.
  - `"bound"`: while the client pipe handle is open and live, the core verifies the connected peer
    via `GetNamedPipeClientProcessId` and acquires a waitable process handle
    (`OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, FALSE, client_pid)`), never
    trusting a bare caller-supplied PID. Bound leases have no timer (`ttl_sec: null`) and release
    automatically when the handle signals on process exit. If `OpenProcess` fails (e.g. an elevated
    host), the core rejects with `unauthorized_writer` / `action_unavailable`
    (`bound_handle_unavailable`) so the caller falls back explicitly to `"unbound"`.
  - `"unbound"`: bounded renewable TTL, default `1800 s`, validated range `60 s – 14400 s` (`4 h`).
    Callers MUST await the `lease.acquire` `response` before closing the pipe or exiting.
  - Returns `{ lease_id, lease_token, kind, owner_label, source, acquired_at_utc, expires_at_utc,
    ttl_sec }`.
- **`lease.renew`:** `{ "lease_id": string, "lease_token"?: string, "ttl_sec"?: u64 }` (extends
  `"unbound"` TTL within `60..=14400 s`; idempotent no-op returning current metadata for `"bound"`).
- **`lease.release`:** `{ "lease_id": string, "lease_token": string }` (idempotent single-lease
  release for programmatic callers, requiring `lease_token` so one local caller cannot release
  another caller's lease via raw RPC; the tray and settings UI instead use `section.action` with
  `action_id: "lease.release"` and `{ "lease_id": string }`, or `lease.release_all`).
- **`lease.release_all`:** `{}` (releases all live leases; exposed in both tray and settings UI).
- **`lease.list`:** `{}` (also reflected in `tiers`/`status` `effective_tier_and_control`, exposing
  `lease_id`, `owner_label`, `source`, `kind`, `age_sec`, `remaining_ttl_sec`).

---

### 3. Tray status & badge contract (`#14`, `#63`)

*Partially superseded by [ADR 0019](0019-monitor-loss-at-return.md#decision) (2026-12-07):* In
badge precedence and the Consequences badge mapping, confirmed loss at recovery exhaustion
qualifies for `error`, while `restore_unverified` stays visible in status and diagnostics and loses
its standalone `warning` trigger. Tooltip and menu data support a named loss status and one
localized balloon per incident per core session, cleared on confirmed return. Both ordinary tray
menus drop “Turn monitors back on”. The other badge triggers, glyphs, single-badge order, Fluent
formatting, shared tray state and hide-tray fallback still apply.

*Partially superseded by [ADR 0020](0020-real-core-contract-extensions.md#1-report-unavailable-tier-state-in-v1)
(2026-12-08):* `TrayState.effective_tier` and `TrayState.control_mode` add `"unavailable"`
matching §1 when the tier engine is unimplemented or unavailable. Glyphs, badge precedence,
and the hide-tray fallback still apply.

#### Glyphs and single-most-severe badge precedence

The tray icon separates **base glyph** (tier engine enabled state) from a **single-most-severe badge
overlay** computed solely by the core:

- **Base glyphs (exact set of 2):**
  - `tray-enabled`: tier engine is enabled (`tiers_enabled == true`, i.e., `control_mode != "disabled"`).
    Remains `tray-enabled` across `Active`, `Away`, `Drowsy`, `Manual override`,
    `Remote-stream lease`, `Passive / Yielded` (`passive_yielded == true`), and `Paused` (ADR 0004
    section 7).
  - `tray-disabled`: tier engine is disabled (`tiers_enabled == false`, i.e.,
    `control_mode == "disabled"`). Switching to another active unlocked local session
    (`passive_yielded == true`) while disabled MUST keep `tray-disabled` (and surface `readonly`
    as the badge if no `error`/`warning` badge applies).
- **Single-most-severe badge precedence (strict order):**
  1. **`error`:** unresolved `failed` resource state, `degraded` journal/subsystem, `apply_failed`
     circuit breaker tripped, or PDH `failed`/`unavailable` while unattended.
  2. **`warning`:** `restore_unverified` or unverified `applied` needing attention, stale evidence,
     or `Manual override` forcing `Drowsy` during a live `Remote-stream lease` (ADR 0004 section 7).
  3. **`readonly`:** `passive_yielded == true` (another active unlocked local session holds the
     console) or active machine-scope yield (`relinquished` / external owner blocking writes).
  4. **`paused`:** `control_mode == "paused"` (pause-tiers intent; never implies keep-awake is
     paused).
  5. **`keepawake`:** optional keep-awake module is actively holding `PowerRequestSystemRequired`
     (when no higher-severity badge applies).
  6. **`none`:** no active error, warning, readonly yield, pause, or keep-awake badge.

Only one badge is active at a time. The core exposes `(glyph, badge)` both to its native tray
renderer (`Shell_NotifyIcon`) and to subscribed pipe clients (`tray.changed` / `status` section).

#### Language-neutral tooltip and menu data

The core formats its native tray tooltip and popup menu through ADR 0003 Fluent catalogs (`tray.*`
keys) from a single language-neutral `TrayState` structure:

- `glyph`: `"tray-enabled" | "tray-disabled"`
- `tiers_enabled`: `bool` (`control_mode != "disabled"`)
- `badge`: `"error" | "warning" | "readonly" | "paused" | "keepawake" | "none"`
- `effective_tier`: `"active" | "away" | "drowsy"`
- `control_mode`: `"automatic" | "disabled" | "paused" | "manual_override" | "remote_stream_lease" | "shutdown"`
- `passive_yielded`: `bool` (orthogonal ownership yield)
- `manual_override_active`: `bool` (with `manual_override_target` and `remaining_ttl_sec` when true)
- `keep_awake_active`: `bool`
- `active_lease_count`: `u32`
- `degraded_or_yield_causes`: list of language-neutral cause/error codes (e.g.
  `other_session_active`, `external_owner`, `journal_degraded`, `pdh_unavailable`, `apply_failed`,
  `lease_throttled_by_override`).

#### Principle 9 hide-tray fallback

When the user disables the tray icon (`general.tray_icon_enabled = false`), the core removes its
`Shell_NotifyIcon` without stopping core operation. To preserve Principle 9's guarantee of one way
to open settings and quit:

- Launching `powertamer` again while a core instance is already running in the session signals the
  running core to launch or focus `powertamer-ui` instead of starting a second core or failing
  silently.
- `powertamer-ui` always exposes the core-authorized `core.quit` action so the user can cleanly quit
  the core (including bounded restoration) even with the tray icon hidden.

---

### 4. Shared structured event & diagnostic schema (`#60`)

In `crates/powertamer/src/log.rs`, `format_json_line` emits JSON Lines with
`LOG_SCHEMA_VERSION = 1` and fixed top-level fields:

- `schema`: `1` (`LOG_SCHEMA_VERSION`)
- `ts`: UTC RFC 3339 millisecond timestamp (`format_utc_rfc3339_ms`)
- `level`: `"info" | "warn" | "error"`
- `event`: event identifier string
- `run`: `run_id` string
- `seq`: monotonic `u64`
- followed by typed key/value pairs from `fields` (`FieldValue` variants: `Str`, `Bool`, `U64`,
  `I64`; `log.rs` has no `Null` or nested map/object `FieldValue` variant at `"schema": 1`).

To align `core.log`, ADR 0004 (section 3), ADR 0006 pipe events, and `#60` diagnostic traces without
breaking existing log parsing or conflating diagnostics with recovery:

1. **Field alignment:** `#60` standardizes the shared diagnostic fields across `core.log` and
   exported/piped diagnostic streams:

   | Concept | `log.rs` (`schema: 1`) | Pipe `event` / `#60` canonical name | Notes |
   |---|---|---|---|
   | Schema version | `schema` (`1`) | `schema_version` (pipe/export) / `schema` (`log.rs`) | Normalized in `#60`; parsers accept both `schema` and `schema_version` |
   | Sequence number | `seq` (`u64`) | `seq` (`u64`) | Monotonic per run/stream |
   | UTC timestamp | `ts` (RFC 3339 ms) | `ts` (RFC 3339 ms) | Clock-derived UTC |
   | Monotonic timestamp | via `fields` (`mono_ms`) | `mono_ms` (`u64`) | Monotonic milliseconds since core start |
   | Correlation ID | via `fields` (`correlation_id`) | `correlation_id` (`string \| null`) | Links pipe request -> core transition -> log/event |
   | Execution origin | via `fields` (`origin`) | `origin` (`"real" \| "mock"`) | Distinguishes real core vs mock core |
   | Emitting source | `run` + `fields` (`source`) | `source` (`"core" \| "mock_core" \| "ui_bridge" \| "cli"`) | Component identifier (plus `run` in `core.log`) |
   | Context / state / cause | via `fields` | `detected_context`, `effective_state`, `cause`, `error_code` | Language-neutral codes only; never raw key data or machine-identifying paths |

2. **Schema evolution in `#60`:** `LOG_SCHEMA_VERSION` remains `1` in `crates/powertamer/src/log.rs`
   for v0.1 (`"schema": 1`), and bumps cleanly to `schema_version: 2` when `#60` promotes
   `mono_ms`, `correlation_id`, `origin`, and `source` (with `Null`/structured context fields) to
   fixed top-level JSON keys in its own pull request. Existing `"schema": 1` lines remain valid for
   v0.1 parsers.
3. **Strict separation from ADR 0005's journal:** `core.log` and pipe `event` streams are rotating,
   best-effort, non-authoritative observability streams that may degrade or drop samples under load.
   `%LOCALAPPDATA%\PowerTamer\journal\session-<id>.json` (`schema_version: 1`, ADR 0005) remains the
   sole authoritative, fail-closed crash-recovery store.

---

### 5. Mock core boundary & contract-conformance fixtures

*Partially superseded by [ADR 0022](0022-mock-profiles.md#3-isolated-exploration-adapter)
(2026-12-11), for unpromoted exploratory content only: the first bullet below still holds for every
integrated feature and for the conformance profile.*

#### Mock core boundary

The mock core sits **behind the exact same named-pipe server, codec, validation, and framing
boundary** as the real core:

- `powertamer-ui`'s Rust side uses one shared pipe client and codec against both real and mock cores;
  no UI-level mock bypasses the pipe or substitutes client-side state inference.
- **Provenance and safety guarantees:**
  - `welcome.mode` MUST equal `"mock"`.
  - Every `event` envelope and diagnostic record emitted by the mock core MUST carry
    `origin: "mock"`, and simulated hardware/OS observations and capabilities MUST carry
    `simulated: true`.
  - The mock core MUST NEVER present unverified Windows capabilities as verified hardware facts and
    MUST NEVER execute real hardware writes, power-plan mutations, DDC/CI calls, `PowerSetRequest`,
    or writes to the real `%LOCALAPPDATA%\PowerTamer\journal\` directory.

#### Shared contract-conformance fixture suite

A single deterministic JSON fixture suite runs identically against **both** the mock core and a
non-destructive / adapter-backed real core instance in `#15` and `#38`. Required fixture categories:

1. **Valid section read/write:** `hello`/`welcome`, `section.list`, `section.get` (including
   reserved `cpu`/`gpu`/`profiles` returning `write_role: "unsupported"` and unknown names returning
   `unknown_section`), valid `section.patch` (`inherit`/`override`/`release`) with
   `expected_revision` advancing `revision`, `revision_conflict` on stale revision, and
   `section.changed` delivered **only** to clients subscribed via `events.subscribe` (never to
   non-subscribing clients).
2. **Out-of-bounds rejection:** out-of-range numeric values, invalid enums, and cross-field
   invariant violations (e.g. `drowsy_exit_core_pct < drowsy_enter_core_pct + 10`) rejected
   atomically with `out_of_bounds` / `invariant_violation` and zero partial state change.
3. **Unauthorized / read-only-yielding action rejection:** attempting write actions while
   `write_role` is `"read_only_yielding"` (e.g. `Passive / Yielded` or external owner) or
   `"unsupported"`, verifying `allowed: false` in the snapshot and `action_unavailable` on
   `section.action` / `section.patch`.
4. **Live-lease display action denial:** `lease.acquire` (bound and unbound), `lease.renew`,
   `lease.release`, `lease.release_all`, and verification that conflicting display-policy actions
   are rejected/yielded while any lease is live.
5. **Malformed JSON:** valid frame length and valid UTF-8 with invalid JSON syntax returns a
   `response` (`id: null`, `correlation_id: null`, `error_code: "invalid_json"`) and disconnects
   cleanly without crashing or affecting other clients.
6. **Invalid UTF-8:** valid frame length containing invalid UTF-8 bytes disconnects immediately
   without crashing.
7. **Oversized frame (`> 256 KiB`) and zero-length frame:** header length `0` or `> 262_144` rejected
   before unbounded allocation and disconnected immediately.
8. **Version mismatch:** `hello` with unsupported `supported_versions` receives a `response` error
   (`id: null`, `correlation_id: null`, `error_code: "version_mismatch"`) and clean connection
   close.
9. **Unexpected disconnect and reconnect:** abrupt client pipe close drops per-client
   `events.subscribe` subscriptions and bounded queues while preserving valid non-connection state;
   reconnect succeeds with fresh `hello`/`welcome` and snapshot resync.
10. **Telemetry backpressure:** stalled client reading slowly while telemetry emits faster than the
    `64`-event outbound queue triggers `drop-oldest` on `telemetry.sample` without blocking the
    core, reports accurate `dropped_events_since_last` / `dropped_events_total` once reads resume,
    and coalesces non-telemetry state notifications (or disconnects with `slow_client` if still
    blocked).

## Rejected

- **Unversioned Tauri-only RPC or direct UI-to-core in-process coupling:** Ties the UI technology
  to the core, breaks CLI lease callers, and bypasses protocol conformance testing.
- **Localhost HTTP / WebSocket instead of named pipe:** Subject to port collisions, cross-user
  loopback probing, and browser attack surface instead of user-SID DACLs and
  `PIPE_REJECT_REMOTE_CLIENTS`.
- **Client-side action authorization or UI-side Svelte/TS mocks** *(ADR 0022, 2026-12-11, allows an
  isolated exploration adapter for unpromoted experiments only; this rejection stands for
  integrated features)*: Causes drift between core
  invariants and rendered controls, and leaves pipe framing, backpressure, and error handling
  untested.
- **Unbounded outbound event queues or synchronous pipe writes on `WndProc`:** A stalled UI could
  block `WndProc` power/session/display notifications and violate ADR 0004 latency/CPU budgets.
- **Elevated-helper command passthrough over the pipe:** Violates `#47` trust boundaries by turning
  a same-user session pipe into a raw privileged proxy.
- **Reusing `core.log` or pipe telemetry as the recovery journal:** Violates ADR 0005 fail-closed
  crash-recovery guarantees.

## Consequences

- `#15` implements `\\.\pipe\PowerTamer.Core.v1.s<session_id>`, ACLs, peer inspection, `256 KiB`
  framing, `hello`/`welcome`, bounded queues with `drop-oldest` telemetry, lease RPCs, and the
  10-category conformance fixture suite.
- `#14` and `#63` implement the 2-glyph + single-badge tray renderer, ADR 0003 tooltip/menu
  formatting, and Principle 9 hide-tray re-launch activation, and update
  `assets/icons/tray/README.md`'s summary line for `badge-warning` ("Conflict, yielded setting, or
  degraded mode") to match ADR 0006 (`degraded` -> `badge-error`, `Passive / Yielded` /
  `relinquished` / external owner -> `badge-readonly`, `restore_unverified` / unverified `applied`
  / stale evidence / override-throttled lease -> `badge-warning`).
- `#50-#54` implement settings views purely on section envelopes, `allowed`/`unavailable_reason`
  descriptors, 4-layer separation, and the 9 resource states.
- `#59` plugs composable profile provenance into `desired_settings` without changing the pipe
  envelope.
- `#60` aligns `crates/powertamer/src/log.rs` with the shared diagnostic schema while keeping ADR
  0005's journal separate.
- `#38` runs `powertamer-ui` and the conformance suite against the mock core (`mode: "mock"`,
  `origin: "mock"`, `simulated: true`).

## Claims to verify (at implementation in `#15` and `#14`)

- **`CreateNamedPipeW` multi-instance lifecycle:** Verify `FILE_FLAG_FIRST_PIPE_INSTANCE` on the
  initial listener plus bounded follow-on instances without that flag, `PIPE_REJECT_REMOTE_CLIENTS`,
  and user-SID-only DACL against concurrent `powertamer-ui` and CLI lease clients.
- **Peer identity checks:** Verify `GetNamedPipeClientProcessId`, `GetNamedPipeServerProcessId`, and
  `QueryFullProcessImageNameW` across normal user, elevated same-user, and packaged/unpackaged
  processes, including verifying that `OpenProcessToken` against an elevated same-user peer from the
  unprivileged core can return `ERROR_ACCESS_DENIED` (relying on `PROCESS_QUERY_LIMITED_INFORMATION`
  + pipe DACL enforcement).
- **Overlapped pipe I/O with core loop:** Verify zero `WndProc` blocking and zero extra `Active`
  idle wake-ups when no UI or telemetry subscriber is connected (ADR 0004 section 6).
- **Hide-tray re-launch path:** Verify single-instance detection and `powertamer-ui` activation when
  `powertamer` is launched again while the core is running with the tray icon hidden.
- **Bound lease `OpenProcess(SYNCHRONIZE, ...)`:** Cross-verify with ADR 0004 when a streaming host
  runs elevated or as a service, confirming clean fallback to `unbound` TTL leases.

## Open questions (for the owner)

None.
