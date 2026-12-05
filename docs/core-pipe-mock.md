# Mock core and section pipe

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
shared `CARGO_TARGET_DIR` and build profile put the two executables together.

## Slice choices

- The default list has ADR 0006's five active names. Monitors and the three reserved names
  return unsupported snapshots with `module_unimplemented`. Explicit list selection takes
  precedence over `include_reserved` and preserves the caller's order.
- Status is read-only. Only the baseline profile is writable. A revision starts at 1 and advances
  once per successful patch. Inherit and release both remove an override in memory and expose the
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
exchange and assertions. The Windows unit-test harness runs the same server and codec as
`--mock` on an isolated pipe name. Categories 1–3 and 5–9 run against the mock. The suite also
checks handshake-first behavior and simulated provenance. Additional tests exercise the client
limit, the user-SID-only DACL, name retention, bounded terminal writes, slot failure and recovery,
request queue overflow and cancellation, and non-telemetry coalescing. In-process checks cover
mismatched sessions, different SIDs and a same-name executable at a different location. The
bridge's framed reconnect fixture starts each connection at the same revision and verifies
that queued and uncertain writes never reach the new connection.

Category 4 needs lease RPCs and display-policy actions. The telemetry drop counters in category
10 need a telemetry producer. A real adapter-backed fixture run, live Tauri window exercise and
cross-account, elevated and packaged-peer checks remain open.
