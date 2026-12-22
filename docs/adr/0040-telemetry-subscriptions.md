# ADR 0040: Telemetry subscriptions next to a connection's other topics

- Status: accepted
- Date: 2026-12-22
- Accepted: 2026-12-22
- Builds on: [ADR 0004](0004-tier-state-machine.md) (tier evidence freshness),
  [ADR 0006](0006-contracts-protocol-mock.md) §2 (subscriptions, bounded queues, reconnect),
  [ADR 0013](0013-collection-layer.md) §2 (demand and delivery),
  [ADR 0022](0022-mock-profiles.md) (conformance parity, exploration adapter),
  [ADR 0035](0035-command-line-client.md) §8 (`log.line` topic),
  [ADR 0037](0037-processor-graphics-observation.md) §3 (live contract)
- Extends: [ADR 0006](0006-contracts-protocol-mock.md) §2 (how `events.subscribe`,
  `events.unsubscribe`, `telemetry.subscribe` and `telemetry.unsubscribe` act on a connection
  that holds state topics, `log.line` and telemetry; a `subscription_id` in the
  `telemetry.sample` payload); [ADR 0037](0037-processor-graphics-observation.md) §3 (an accepted
  interval in every delivered signal, per-signal admission reasons, a freshness bound for
  telemetry)
- Partially supersedes: [ADR 0037](0037-processor-graphics-observation.md) §3, the sentence
  "Without it, behaviour is unchanged" about a subscription to `telemetry.sample` without
  `signals`. All other rules of ADR 0037 §3 stand.
- Issues: #471 (this ADR), #397, #469, #470, #473, #239

## Context

ADR 0037 §3 settles the telemetry capability, signal selection and payload. It leaves three
questions open, and the code at `dev` 97633e7 shows why they matter:

- The pipe keeps one subscription per connection. A second `events.subscribe` replaces the first
  and clears the whole outbound queue (`pipe.rs`, `events.subscribe` and `events.unsubscribe`).
  The settings window subscribes to `section.changed`; if it then subscribed to telemetry with the
  same rule, it would lose its state notifications. ADR 0006 §2 names `telemetry.subscribe` and
  `telemetry.unsubscribe` as aliases scoped to `telemetry.sample`, but does not say what they do
  to the connection's other topics. ADR 0035 §8 adds a droppable `log.line` topic for
  `pwrtmr logs follow`, not yet in the contract's topic list.
- `Event` carries no `subscription_id`. With several telemetry subscriptions on one connection, a
  client could not tell which one a sample belongs to, nor what happens to samples already queued
  when one ends.
- ADR 0037 §4 lets a source run slower than requested when it misses its budget. A single
  `accepted_interval_ms` in the subscription result cannot say that one signal slowed down while
  the others did not, and nothing tells the client afterwards.

ADR 0037 §3 also says that a subscription without `signals` behaves as before. Today,
`events.subscribe` naming `telemetry.sample` without `signals` succeeds and never delivers a
sample, because no core serves telemetry: both cores answer `supports_telemetry: false`, and the
conformance fixture expects it. `telemetry.subscribe` and `telemetry.unsubscribe` answer
`unknown_method`. No client depends on either answer.

The pipe accepts at most 8 clients (`MAX_CONCURRENT_CLIENTS`) and the collection registry at most
64 demands (`MAX_SUBSCRIPTIONS`), one source per demand. ADR 0037 has five periodic sources for the
first signal set (CPU counters, parked state, memory and system counts, GPU counters, GPU
temperature).

## Decision

### 1. Three parts per connection

A connection holds at most one of each **part**, and each part present has a `subscription_id`:

- the **state part**: any of `section.changed`, `tray.changed`, `leases.changed`;
- the **log part**: `log.line` with its parameters (ADR 0035 §8);
- the **telemetry part**: `telemetry.sample` with its signal set, `min_interval_ms` and
  `include_per_core`.

| Request | Parts it names | Parts it does not name | Result |
|---|---|---|---|
| `events.subscribe` | each replaced by its topics in the request | unchanged | one new id for every part it replaced |
| `telemetry.subscribe` (alias of `events.subscribe` naming only `telemetry.sample`, ADR 0006 §2) | telemetry replaced | unchanged | new id for the telemetry part |
| `telemetry.unsubscribe` without an id, or with the telemetry part's current id | telemetry ended | unchanged | `{}` |
| `telemetry.unsubscribe` with any other id (unknown, old, or held only by another part) | — | unchanged | `{}` |
| `events.unsubscribe` with an id | each part that holds this id ends | unchanged | `{}` |
| `events.unsubscribe` with an id no part holds | — | unchanged | `{}` |

- A request is validated in full before it changes anything: an empty `topics` array, a
  duplicate or unknown topic, a malformed `signals` array and the refusal in §2 answer
  `invalid_params` and leave every part as it was.
- An id shared by several parts stays valid for the parts that still hold it. After
  `telemetry.unsubscribe` ends the telemetry part of a mixed subscription, the shared id names
  the remaining parts only.
- A replacement never merges with the part it replaces: the request states the whole new part.

### 2. Supersession of signals

- A replaced or ended telemetry part releases the demand of every signal it no longer names
  (ADR 0013 §2). Signals left out of a replacement are superseded: no later sample carries them.
- Before the core writes the response to a request that replaces or ends the telemetry part, it
  drops every `telemetry.sample` still queued for that connection, and only those: queued state
  notifications and `log.line` events stay queued. Samples dropped this way are not counted in
  `dropped_events_since_last` or `dropped_events_total` (ADR 0006 §2). The first sample after the
  response belongs to the new part. Likewise, replacing or ending the state part drops only queued
  events of topics the new state part does not name, and replacing or ending the log part drops
  only queued `log.line` events. No request clears the whole queue, as the pipe does today.
- The `telemetry.sample` payload carries the `subscription_id` of the telemetry part it serves;
  the `Event` envelope is unchanged. A client discards a sample whose id is not its current
  telemetry part's id.
- A subscription that names `telemetry.sample` without a non-empty `signals` array is refused
  with `invalid_params` and `details: {"reason": "signals_required"}`. This replaces ADR 0037 §3's
  "Without it, behaviour is unchanged". This is the recommended default that the owner was shown
  (refuse rather than accept an empty part); it was taken on 2026-12-22 under the owner's
  delegation to move the reviewed pull requests forward, and stays open to the owner's later
  review. A `signals` entry that is not in `telemetry_signals` is
  `unsupported` with the reason `not_listed`, as ADR 0037 §3 says.

### 3. Admission per signal

- A telemetry part holds at most one registry demand per source: its accepted signals of a source
  are coalesced into that source's demand. Admission is decided per source, and each requested
  signal reports its own state in the result: `accepted`, `unavailable` or `unsupported`, with a
  language-neutral reason when not accepted (`capacity`, `source_unavailable`, `budget` and the
  source's own codes). One refused signal does not refuse the others; a signal that is not
  accepted holds no demand.
- A replacement keeps the demand of each source it still names (its signal set is updated, the
  source is not restarted), releases the sources it no longer names, and only then admits new
  sources. Capacity is therefore counted net of the connection's own previous part, and other
  connections and core consumers keep what they hold.
- A valid request whose every signal is refused still replaces the telemetry part: the part exists
  with no accepted signal, delivers nothing and holds no demand, and the result has no top-level
  `accepted_interval_ms`.
- A signal refused at admission stays refused for the life of the part; the client subscribes
  again to retry, for example when `hardware_generation` changes. An accepted signal keeps its
  demand when its source later fails, and its samples report `unavailable` with a reason.
- Bound: one telemetry part per connection, eight connections and five periodic sources give at
  most 40 telemetry demands. The core keeps at least 16 of the registry's places for its own
  consumers (the tier engine, ADR 0004; fans, ADR 0015). Saturation answers `capacity` for the
  signals of the sources concerned and changes nothing other owners hold.

### 4. Accepted interval and freshness

- The core acquires a source at the fastest interval its admitted demand needs and its budget
  allows (ADR 0013 §2, ADR 0037 §4). Each subscriber receives a signal at
  `max(min_interval_ms, the source's accepted acquisition interval)`, its **accepted interval**.
  A `min_interval_ms` shorter than the source allows is accepted at the source's interval, never
  refused.
- The subscription result gives `accepted_interval_ms` for each accepted signal. ADR 0037's
  top-level `accepted_interval_ms` is the shortest of them: the interval at which samples can
  arrive.
- **Every delivered signal** in a `telemetry.sample` carries its current `accepted_interval_ms`,
  whatever its state. When a source slows down for its budget past the subscriber's
  `min_interval_ms`, the next sample shows the new accepted interval; no other notification is
  sent.
- A sample carries each accepted signal that has a reading newer than the one last delivered to
  this subscriber, or whose state changed since then. New values are paced by the accepted
  interval; a change of state (to `stale` or `unavailable`, or back to a value) is sent at once.
- A telemetry value is `stale` once its age reaches twice the signal's accepted acquisition
  interval. When an accepted signal turns stale with no newer reading, the core sends a sample
  that carries it as `stale` at that moment. A failure never turns stale: it stays `unavailable`
  until a newer reading. This bound applies to telemetry only.
- Example: a source acquired every second serves a subscriber that asked for 5 s. The subscriber's
  accepted interval is 5 s, so it gets at most one sample every 5 s, with the newest reading
  (at most about a second old); that reading is stale for it after 2 s without a newer one. If the
  source slows to 3 s for its budget, the accepted interval stays 5 s, so the samples look the
  same, and the stale bound becomes 6 s; had it slowed to 10 s, the next sample would carry
  `accepted_interval_ms: 10000`.
- ADR 0004's tier evidence keeps its own freshness, measurement windows, staleness and 1 s exit
  confirmation (ADR 0004 §§2–5, ADR 0013 §2). Telemetry demand, intervals and freshness never
  change them, and an extra telemetry sample never counts as a tier confirmation.

### 5. Mock and fixtures

- The conformance mock follows the real core at the same revision (ADR 0022): it answers
  `supports_telemetry: false` until the real core serves telemetry, then the same signals.
  Telemetry scenarios that run ahead of the real core belong to isolated tests and to the UI-side
  exploration adapter (ADR 0022 §3); no mock core pipe serves them before the real core does.
- Fixtures cover every row of the table in §1, superseded signals and the queue drop in §2 (with a
  state notification and a `log.line` event queued at the time), partial admission, saturation and
  a replacement at capacity in §3, a per-signal slowdown, a stale transition and the accepted
  interval in every delivered signal in §4, reconnect (ADR 0006 §2), and `section.changed` still
  delivered after a telemetry subscribe, replace and unsubscribe.

## Rejected

- **Independent telemetry subscriptions on one connection.** Each sample would need its
  subscription, overlapping signal sets would need a rule, and demand per connection would grow
  with the number of subscriptions. One part, restated in full, covers the window (the union of
  the pages it shows) and `pwrtmr watch`.
- **Keeping the single replaced subscription.** A telemetry subscribe would cut the window's
  `section.changed` notifications.
- **`events.subscribe` naming only telemetry removes the state part.** It would make
  `events.subscribe` and its `telemetry.subscribe` alias behave differently, against ADR 0006 §2.
- **`log.line` in the state part.** Replacing the state topics would end a `logs follow` stream on
  the same connection.
- **One `accepted_interval_ms` for the whole subscription.** It cannot report one source slowing
  down while the others keep their rate.
- **A separate `telemetry.rate_changed` event.** The interval in every delivered signal says the
  same without another topic to order against samples.

## Consequences

- #397 implements §§1–4 in the contract types, the real pipe and the mock; #469 implements the
  registry side (per-signal admission and reasons, reserve, accepted interval per source,
  telemetry freshness, the stale notice); #470 relays the telemetry part to the window without
  touching its state part; #473 and #345 use it in `pwrtmr watch`; the `log.line` topic of
  ADR 0035 §8 joins the contract as its own part when `logs follow` is built.
- On acceptance, ADR 0006 and ADR 0037 carry dated notes (`Extended by` in ADR 0006;
  `Partially superseded by` and `Extended by` in ADR 0037); the index and the digest list this
  ADR as accepted.
- Merged alone, without code.

## Claims to verify

- **Queue drop (#397).** Dropping queued samples before the response leaves no sample of a
  superseded part on the wire, including under drop-oldest pressure from a slow client, and keeps
  every queued state notification and `log.line` event.
- **Reserve (#469).** Forty telemetry demands and the core consumers fit in the registry at the
  same time, measured with eight connections and every source.
