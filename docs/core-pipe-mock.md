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
| `section_patch` | `section`, `patches`, optional `expected_revision` and `profile_id` | Updated `SectionSnapshot` |

The first command opens the connection and starts the `section.changed` subscription. The main
window receives `section-changed` with the original event envelope and `sections-resynced` with a
fresh section list when a connection is established. Register listeners before the first command
to receive the initial resync. The next command after a disconnect creates a fresh connection,
negotiates the version, re-subscribes and reads a fresh list. Subscription precedes the resync
read so concurrent changes can be delivered. Changes already covered by the fresh list are
suppressed. A disconnected command returns a structured code. A patch interrupted in transit can
have committed in the core. The bridge leaves retries to the caller after reconciliation.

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
- The pipe server retains its eight handles for its lifetime. A terminal error frame can drain
  on a worker up to the write deadline, then the server disconnects and rearms the same handle.
  Both sides check the connected peer's session and inspect its image and user SID. The bridge
  additionally requires the server basename `powertamer.exe` and a readable matching SID. The
  server accepts same-session CLI and host names and relies on its DACL if token inspection is
  denied after session and image checks.

## Conformance

The JSON fixture file under `crates/powertamer/tests/fixtures/` describes pipe sessions, frame
exchange and assertions. The Windows unit-test harness runs the same server and codec as
`--mock` on an isolated pipe name. Categories 1–3 and 5–9 run against the mock. The suite also
checks handshake-first behavior and simulated provenance. Additional tests exercise the client
limit, the user-SID-only DACL, name retention, bounded terminal writes, request queue overflow
and cancellation, and non-telemetry coalescing.

Category 4 needs lease RPCs and display-policy actions. The telemetry drop counters in category
10 need a telemetry producer. A real adapter-backed fixture run, live Tauri window exercise and
cross-account, elevated and packaged-peer checks remain open.
