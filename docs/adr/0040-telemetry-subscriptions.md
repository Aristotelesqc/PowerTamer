# ADR 0040: Telemetry subscriptions next to a connection's other topics

- Status: proposed
- Date: 2026-12-22
- Builds on: [ADR 0004](0004-tier-state-machine.md) (tier evidence freshness),
  [ADR 0006](0006-contracts-protocol-mock.md) §2 (subscriptions, bounded queues, reconnect),
  [ADR 0013](0013-collection-layer.md) §2 (demand and delivery),
  [ADR 0022](0022-mock-profiles.md) (conformance parity),
  [ADR 0037](0037-processor-graphics-observation.md) §3 (live contract)
- Extends: [ADR 0006](0006-contracts-protocol-mock.md) §2 (how `events.subscribe`,
  `events.unsubscribe`, `telemetry.subscribe` and `telemetry.unsubscribe` act on a connection
  that holds both state topics and telemetry; a `subscription_id` in the `telemetry.sample`
  payload); [ADR 0037](0037-processor-graphics-observation.md) §3 (an accepted interval in every
  delivered signal, per-signal admission reasons, a freshness bound for telemetry)
- Partially supersedes: [ADR 0037](0037-processor-graphics-observation.md) §3, the sentence
  "Without it, behaviour is unchanged" about a subscription to `telemetry.sample` without
  `signals`. All other rules of ADR 0037 §3 stand.
- Issues: #471 (this ADR), #397, #469, #470, #473, #239

## Context

ADR 0037 §3 settles the telemetry capability, signal selection and payload. It leaves three
questions open, and the code at `dev` 97633e7 shows why they matter:

- The pipe keeps one subscription per connection. A second `events.subscribe` replaces the first.
  The settings window subscribes to `section.changed`; if it then subscribed to telemetry with the
  same rule, it would lose its state notifications. ADR 0006 §2 names `telemetry.subscribe` and
  `telemetry.unsubscribe` as aliases scoped to `telemetry.sample`, but does not say what they do
  to the connection's other topics.
- `Event` carries no `subscription_id`. With several telemetry subscriptions on one connection, a
  client could not tell which one a sample belongs to, nor what happens to samples already queued
  when one ends.
- ADR 0037 §4 lets a source run slower than requested when it misses its budget. A single
  `accepted_interval_ms` in the subscription result cannot say that one signal slowed down while
  the others did not, and nothing tells the client afterwards.

ADR 0037 §3 also says that a subscription without `signals` behaves as before. No core has ever
served telemetry: both cores answer `supports_telemetry: false`, and the conformance fixture
expects it. There is no earlier behaviour for a client to rely on.

The pipe accepts at most 8 clients (`MAX_CONCURRENT_CLIENTS`) and the collection registry at most
64 demands (`MAX_SUBSCRIPTIONS`), one source per demand. ADR 0037 has five periodic sources for the
first signal set (CPU counters, parked state, memory and system counts, GPU counters, GPU
temperature).

## Decision

### 1. Two parts per connection

A connection holds at most one **state part** (any of `section.changed`, `tray.changed`,
`leases.changed`) and at most one **telemetry part** (`telemetry.sample` with its signal set,
`min_interval_ms` and `include_per_core`). Each part present has a `subscription_id`.

| Request | State part | Telemetry part | Result |
|---|---|---|---|
| `events.subscribe` without `telemetry.sample` | replaced by the listed topics | unchanged | new id for the state part |
| `telemetry.subscribe` | unchanged | replaced | new id for the telemetry part |
| `events.subscribe` naming `telemetry.sample` and other topics (mixed) | replaced by the other topics | replaced | one new id naming both parts |
| `events.subscribe` naming only `telemetry.sample` | removed | replaced | new id for the telemetry part |
| `telemetry.unsubscribe` (with or without an id) | unchanged | ended | `{}` |
| `events.unsubscribe` with an id | each part that holds this id ends | each part that holds this id ends | `{}` |
| any unsubscribe with an unknown or old id | unchanged | unchanged | `{}` |

After `telemetry.unsubscribe` ends the telemetry part of a mixed subscription, the shared id
names the state part only. A replacement never merges with the part it replaces: the request
states the whole new part.

### 2. Supersession of signals

- A replaced or ended telemetry part releases the demand of every signal it no longer names
  (ADR 0013 §2). Signals left out of a replacement are superseded: no later sample carries them.
- Before the core writes the response to a replacing or ending request, it drops every
  `telemetry.sample` still queued for that connection. The first sample after the response
  belongs to the new part.
- The `telemetry.sample` payload carries the `subscription_id` of the telemetry part it serves.
  A client discards a sample whose id is not its current telemetry part's id.
- A subscription that names `telemetry.sample` without a non-empty `signals` array is refused
  with `invalid_params` and the reason `signals_required`. This replaces ADR 0037 §3's "Without
  it, behaviour is unchanged". A `signals` entry that is not in `telemetry_signals` is
  `unsupported`, as ADR 0037 §3 says.

### 3. Admission per signal

- Each requested signal gets its own state in the result: `accepted`, `unavailable` or
  `unsupported`, with a language-neutral reason when not accepted (`capacity`,
  `source_unavailable`, `budget` and the source's own codes). One refused signal does not refuse
  the others. A signal that is not accepted holds no demand.
- A request whose every signal is refused still replaces the telemetry part: the part exists with
  no accepted signal, delivers nothing and holds no demand.
- Bound: one telemetry part per connection, eight connections and five periodic sources give at
  most 40 telemetry demands. The core keeps at least 16 of the registry's places for its own
  consumers (the tier engine, ADR 0004; fans, ADR 0015). Saturation answers `capacity` for the
  signals concerned and changes nothing already admitted.

### 4. Accepted interval and freshness

- The core acquires a source at the fastest interval its admitted demand needs and its budget
  allows (ADR 0013 §2, ADR 0037 §4). Each subscriber receives a signal at
  `max(min_interval_ms, the source's accepted acquisition interval)`, its **accepted interval**.
- The subscription result gives `accepted_interval_ms` for each accepted signal. ADR 0037's
  top-level `accepted_interval_ms` is the shortest of them: the interval at which samples can
  arrive.
- **Every delivered signal** in a `telemetry.sample` carries its current `accepted_interval_ms`,
  whatever its state. When a source slows down for its budget, the next sample shows the new
  value; no other notification is sent.
- A sample carries each accepted signal that has a reading newer than the one last delivered to
  this subscriber, or whose state changed since then.
- A telemetry reading is `stale` once its age reaches twice the signal's accepted acquisition
  interval. This bound applies to telemetry only.
- ADR 0004's tier evidence keeps its own freshness, measurement windows, staleness and 1 s exit
  confirmation (ADR 0004 §§2–5, ADR 0013 §2). Telemetry demand, intervals and freshness never
  change them, and an extra telemetry sample never counts as a tier confirmation.

### 5. Mock and fixtures

- The conformance mock follows the real core at the same revision (ADR 0022): it answers
  `supports_telemetry: false` until the real core serves telemetry, then the same signals.
  Telemetry scenarios that run ahead of the real core belong to the exploratory profile and to
  isolated tests.
- Fixtures cover every row of the table in §1, superseded signals and the queue drop in §2,
  partial admission and saturation in §3, a per-signal slowdown and the accepted interval in
  every delivered signal in §4, reconnect (ADR 0006 §2), and `section.changed` still delivered
  after a telemetry subscribe, replace and unsubscribe.

## Rejected

- **Independent telemetry subscriptions on one connection.** Each sample would need its
  subscription, overlapping signal sets would need a rule, and demand per connection would grow
  with the number of subscriptions. One part, restated in full, covers the window (the union of
  the pages it shows) and `pwrtmr watch`.
- **Keeping the single replaced subscription.** A telemetry subscribe would cut the window's
  `section.changed` notifications.
- **One `accepted_interval_ms` for the whole subscription.** It cannot report one source slowing
  down while the others keep their rate.
- **A separate `telemetry.rate_changed` event.** The interval in every delivered signal says the
  same without another topic to order against samples.

## Consequences

- #397 implements §§1–4 in the contract types, the real pipe and the mock; #469 implements the
  registry side (per-signal admission and reasons, reserve, accepted interval per source,
  telemetry freshness); #470 relays the telemetry part to the window without touching its state
  part; #473 and #345 use it in `pwrtmr watch`.
- On acceptance, ADR 0006 and ADR 0037 carry dated notes (`Extended by` in ADR 0006;
  `Partially superseded by` and `Extended by` in ADR 0037); the index and the digest list this
  ADR as accepted.
- Merged alone, without code.

## Claims to verify

- **Queue drop (#397).** Dropping queued samples before the response leaves no sample of a
  superseded part on the wire, including under drop-oldest pressure from a slow client.
- **Reserve (#469).** Forty telemetry demands and the core consumers fit in the registry at the
  same time, measured with eight connections and every source.
