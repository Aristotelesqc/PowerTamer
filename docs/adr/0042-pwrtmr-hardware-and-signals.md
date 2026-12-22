# ADR 0042: `pwrtmr hardware` and signal selection on `watch`

- Status: proposed
- Date: 2026-12-22
- Builds on: [ADR 0035](0035-command-line-client.md) §8 (grammar, output, exit codes),
  [ADR 0037](0037-processor-graphics-observation.md) §3 (`hardware.describe`, signals, payload),
  [ADR 0040](0040-telemetry-subscriptions.md) (telemetry part of a connection; proposed),
  [ADR 0003](0003-interface-language.md) and [ADR 0010](0010-message-catalogs.md) (help catalogs)
- Extends: [ADR 0035](0035-command-line-client.md) §8 (a `hardware` row in the command table,
  `--signals`, `--interval` and `--per-core` on `watch`, the reason `no_signal_accepted`)
- Supersedes: nothing.
- Issues: #473 (this ADR), #345, #340, #397, #239

## Context

The owner wants every function of the interface reachable from `pwrtmr`, so an agent or a script
can drive PowerTamer headless (2026-12-18). The Processor and Graphics pages (#401, #402) read
`hardware.describe` and `telemetry.sample` (ADR 0037 §3). ADR 0035 §8 fixes the command table:
`watch [<section>...]` subscribes to state topics (#345), and no command reads the hardware
description or selects telemetry signals. A new command needs this ADR.

## Decision

### 1. `pwrtmr hardware`

| Command | Online (pipe) | Standalone (`--request`) | Slice |
|---|---|---|---|
| `hardware` | `hardware.describe`: topology and adapters with their `generation` | `requires_core`, exit 10 | #345 |

- `--json` prints the method's result unchanged in `result`.
- The default output is one record per line: a `kind=summary` record (generation, processor
  groups, packages, cores, logical processors, adapters), then one `kind=core` record per core
  (group, package, core index, efficiency class, logical processors) and one `kind=adapter` record
  per adapter (LUID, software, remote when known, memory totals). `docs/cli.md` lists every key.
- Model names travel only on the local pipe (ADR 0037 §5): `pwrtmr` prints what the core answers
  and writes nothing to a file or log.

### 2. Signals on `watch`

```text
pwrtmr watch [<section>...] [--signals <signal>[,<signal>...]] [--interval <ms>] [--per-core]
```

- `--signals` adds a telemetry part (ADR 0040) with those signals; `--interval` sets
  `min_interval_ms` (default: none, the core's accepted interval) and `--per-core` sets
  `include_per_core`. Sections and signals together make one mixed subscription.
- Before the first event, one `kind=signal` record per requested signal gives its admission state,
  reason and `accepted_interval_ms`. When no signal is accepted and no section is named, `watch`
  answers `status=refused reason=no_signal_accepted`, exit 5.
- Each `telemetry.sample` prints one `kind=sample` record per delivered signal: signal, state,
  reason when not fresh, `accepted_interval_ms`, the core's monotonic time and its values in the
  fixed units of ADR 0037 §3; per-logical-processor values print as one record each with the
  processor's group and index. `--json` prints the event envelope, one object per line, as for
  other events.
- A new `hardware_generation` in a sample prints a `kind=hardware_changed` record; `watch` does not
  re-read the description itself.
- `--signals` without a running core answers `requires_core`, exit 10, as `watch` does. An unknown
  signal name is `unsupported` in its `kind=signal` record, not a usage error, because the list
  depends on the machine (`telemetry_signals`).
- Ctrl+C ends the telemetry part and the subscription before `pwrtmr` exits.

### 3. Help and catalogs

The help text of `hardware` and of the new `watch` options is in the en and fr catalogs (ADR 0003,
ADR 0010). Machine output is never localized.

## Rejected

- **A separate `pwrtmr telemetry` command.** `watch` already owns event subscriptions (#345); a
  second streaming command would duplicate its stop, output and exit rules.
- **A standalone `hardware` read through `powertamer.exe --request`.** It would add a second path
  to the topology and adapter readers outside the collection layer; the core is the only owner of
  hardware reads (ADR 0013).
- **Usage error for an unknown signal.** The valid list is machine-specific; a refusal per signal
  keeps scripts portable.

## Consequences

- #345 implements `watch` with these options and `hardware`, after the real core serves
  telemetry (#397) and after ADR 0040 and this ADR are accepted; `docs/cli.md` documents the keys.
- On acceptance, ADR 0035 carries a dated `Extended by` note on §8; the index and the digest list
  this ADR as accepted. It depends on ADR 0040 being accepted first or together.
- Merged alone, without code.
