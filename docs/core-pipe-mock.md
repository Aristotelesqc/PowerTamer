# Resident and mock section pipe

Launch `powertamer.exe` normally for real settings and observations. The resident core and
`powertamer.exe --mock` use the same v1 session pipe, peer checks, framing and RPCs. Run one
backend per session. The first listener owns the name. If the resident core cannot claim it,
it logs `section_pipe_failed` and continues its existing background duties. Shut down the
current backend before switching. `welcome.mode` identifies the connected backend.

## Resident data and settings

| Section | Configuration and observations |
| --- | --- |
| General | `locale` and `tray_icon_enabled` are persisted in `general.json`. Defaults are `system` and `true`, matching the existing Windows language selection and visible tray. The pipe records both preferences. The resident tray and keep-awake reason still follow Windows language, and the tray remains visible in this slice. |
| Keep-awake | `enabled` is the saved preference in the existing `keep-awake.json`. `observed_context.active` reports whether the resident runtime holds its request. A pipe edit saves the preference for the next core start and leaves the current request alone. The tray toggle still saves and applies its setting live. |
| Keep-awake detections | `competing_keep_awake` is `null` before the sampler publishes. Each entry carries a tool ID, observed detection source, process presence and any readable saved settings, with source, confidence, freshness and observation time. An entry's `active` is `null` because process presence and saved settings cannot attribute a live Windows request. Reads that include this section request a one-shot refresh on the existing sampler. |
| Status and Tiers observations | `presence`, `display_state` and `power_source` come from the core's Windows notifications and are `unknown` before evidence arrives. Session lock, console connection, remote connection, logon and suspend are nullable observations. `input_origin` is `unknown_origin`. `energy_saver`, `active_scheme`, `away_inhibitors`, `external_owners` and `cpu_metrics` are `null`. `pdh_sampler_state` is `unavailable` and `sampling_suspended` is `true`. |
| Tiers settings and control | `tiers.json` holds the enable preference and the user settings validated by the mock. On the Tiers snapshot, `tiers_enabled` reflects the saved enable preference. The effective tier and control mode are both `unavailable`, with cause `tier_engine_unimplemented`. The slice has no tier overrides, stream leases or verified applied settings. |
| Monitors, CPU, GPU and Profiles | The registered sections return `module_unimplemented`. The existing monitor and recovery paths continue to run independently of this pipe. |

The resident backend accepts baseline patches and the four configuration setter actions for
locale, tray visibility, keep-awake and tiers. It resolves inherited and released fields to
defaults. Unavailable runtime actions report `action_unavailable` with a reason. If the config
lease is missing or a settings file cannot be read, the affected section yields writes and
reports unavailable intent. The pipe does not repair or replace an unreadable settings file.

The pipe runs on its own current-thread executor. Reads use published in-memory snapshots.
One config operation at a time can enter the blocking worker. A competing pipe write receives
`queue_full`. The worker serializes edits with the existing config leases and atomically replaces
the affected file before publishing a new section revision. An edit rechecks the file under the
live lock. If another session changed it, a revision-checked edit publishes the refreshed value
and gets `revision_conflict`. Cross-session edits become visible on reconciliation or restart.
A local tray save requests reconciliation immediately. Observation events also advance section
revisions. A dispatched write can still commit after its connection closes, and other subscribers
receive the result. The bridge uses its existing uncertain-write and resync flow after a timeout.

## Mock backend

The Windows core's `--mock` mode serves the first-page section contracts from memory on the
session pipe specified in [ADR 0006](adr/0006-contracts-protocol-mock.md). It starts before the
normal core initializes its power, monitor, configuration or journal code. Stop the mock from its
launching terminal. A second pipe server in the session fails to start while the name is held.
The mode is compiled into every Windows build, release included, so a packaged settings window
can be exercised against it. `--help` does not list it, and it cannot be combined with any other
action or directory option.

```powershell
cargo run --offline --locked -p powertamer -- --mock
cargo run --offline --locked -p powertamer -- --mock --mock-state=tiers=conflict --mock-state=status=unknown
```

`--mock-state=<section>=<state>` may be repeated for distinct sections. States are `normal`,
`degraded`, `unsupported`, `conflict`, and `unknown`. The mock keeps section revisions and
overrides until process exit. The simulated normal tier, keep-awake and tray switches start off.
Status and the other sections are independent scenarios in this slice. Capability and observed
state carry `simulated: true`. The verified applied settings array remains empty. The mock issues
no device or OS claims that would require read-back.

## Settings window bridge

Pass a `params` object to the Tauri commands from the main window.

| Command | Parameters | Result |
| --- | --- | --- |
| `section_list` | Optional `sections` and `include_reserved` | `{ sections: SectionSnapshot[] }` |
| `section_get` | `section` | `SectionSnapshot` |
| `section_patch` | `section`, `patches`, `expected_revision`, `connection_epoch`, optional `profile_id` | Updated `SectionSnapshot` |

A read opens the pipe, negotiates the version, subscribes to `section.changed`, and reads a fresh
section list before dispatching the read. Register listeners before the first read. The main
window receives `sections-resynced` with the fresh list and `section-changed` with the core event
envelope. The bridge suppresses changes already covered by the fresh list.

The bridge adds `connection_epoch` to every snapshot it delivers, including event snapshots.
Send that epoch and the snapshot's `revision` as `expected_revision` when the user confirms a
patch. The bridge checks both against its current section evidence before sending the patch.
The epoch belongs to the Tauri bridge. The core wire format and its atomic revision check stay
as specified by ADR 0006.

On disconnect, the bridge emits `sections-resynced` with `null`. An interrupted patch returns
`degraded` with `details.write_outcome` of `not_dispatched` for a queued or old-epoch write, or
`uncertain` once sending started and no definitive response arrived. An uncertain write may have
committed. The window clears its editable snapshots, re-reads to establish a new connection, and
requires the user to reconfirm against fresh state. A restarted core can reuse the same numeric
revision. The bridge never replays a patch.

Launch `powertamer-ui.exe` and `powertamer.exe` from the same directory. For local builds, a
shared `CARGO_TARGET_DIR` and build profile put the two executables together. Build both against
the shared contracts that include the `unavailable` tier and control codes.

## Shared protocol and mock behavior

- The default list has ADR 0006's five active names. Monitors and the three reserved names
  return unsupported snapshots with `module_unimplemented`. Explicit list selection takes
  precedence over `include_reserved` and preserves the caller's order.
- Status is read-only. Only the baseline profile is writable. A revision starts at 1 and advances
  once per successful patch. In the mock, inherit and release remove an override in memory and expose the
  conservative default. Resolved values identify their source profile, revision and policy layer.
  The `conflict` scenario yields writes to an external owner. A stale write revision is tested
  independently on a writable section.
- The tier settings use the user-setting bounds and exit/enter gaps in
  [ADR 0004](adr/0004-tier-state-machine.md). Derived sampler settings remain out of scope.
  `general.locale` accepts `system` and common BCP 47 language, optional script, and optional
  region forms. The mock stores the locale as intent.
- An allowed action can set the tier or keep-awake switch, locale, or tray switch in memory.
  Runtime actions such as tier overrides, lease release, monitor recovery and core quit report
  unavailable. The Tauri bridge exposes the requested read and patch commands.
- Control requests use nonempty identifiers of up to 128 bytes. Duplicate JSON keys are rejected
  as an invalid wire payload. Known section lists with duplicate entries are invalid parameters.
- A connection has one replaceable event subscription. The mock emits section changes with
  `{ section, revision, snapshot }` and marks snapshots coalesced under pressure. Telemetry
  subscription options have no effect on section notifications. Welcome advertises lease and
  telemetry support as false. The telemetry-only RPC aliases are deferred with telemetry.
- The pipe server normally rearms the same eight handles. A terminal error frame can drain on a
  worker up to the write deadline. A failed slot gets up to three paced replacement attempts
  while other slots keep their connections and retain the pipe name. An exhausted slot is
  dropped. Startup fails if the first listener cannot claim the name. The service stops if it
  loses its final listener.

## Peer checks and threat boundary

The pipe DACL restricts access to the current user SID. Both sides verify the connected peer's
session and inspect its process image. The core accepts same-session CLI and host executable
names. It relies on the DACL for the account check if Windows denies access to the peer token.
The bridge requires a readable matching SID and compares the server image with the resolved path
of `powertamer.exe` beside the UI executable. The UI derives this path from its own executable
location.

The account and session checks protect against other users and sessions. A basename alone
cannot authenticate a server. When the genuine listener is absent, same-user code running as
`powertamer.exe` can impersonate it to a client that checks only the basename. The location check
rejects a same-name executable at a different location. Arbitrary same-user code can still
tamper with a user-writable portable installation or its processes. Never reuse these peer
checks for the elevated helper (#47).

## Conformance

The JSON fixture file under `crates/powertamer/tests/fixtures/` describes pipe sessions, frame
exchange and assertions. Run `cargo test --offline --workspace` on Windows. The harness runs
the same server and codec on isolated pipe names. Shared scenarios run against both backends,
with a temporary config directory and a fake clock for the real backend. Mock scenario and
simulated-provenance checks run against the mock. Resident checks inject observations, exercise
config persistence and tray reconciliation, and verify a slow write cannot stall other clients'
reads and events. Additional tests exercise the client
limit, the user-SID-only DACL, name retention, bounded terminal writes, slot failure and recovery,
request queue overflow and cancellation, and non-telemetry coalescing. In-process checks cover
mismatched sessions, different SIDs and a same-name executable at a different location. The
bridge's framed reconnect fixture starts each connection at the same revision and verifies
that queued and uncertain writes never reach the new connection.

Category 4 needs lease RPCs and display-policy actions. The telemetry drop counters in category
10 need a telemetry producer. Live Tauri window exercise, resident footprint measurements (#37)
and cross-account, elevated and packaged-peer checks remain open.
