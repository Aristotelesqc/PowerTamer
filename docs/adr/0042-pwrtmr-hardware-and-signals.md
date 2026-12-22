# ADR 0042: `pwrtmr hardware` and signal selection on `watch`

- Status: accepted
- Date: 2026-12-22
- Accepted: 2026-12-22
- Builds on: [ADR 0035](0035-command-line-client.md) §8 (grammar, output, exit codes),
  [ADR 0037](0037-processor-graphics-observation.md) §3 (`hardware.describe`, signals, payload),
  [ADR 0040](0040-telemetry-subscriptions.md) (telemetry part of a connection),
  [ADR 0003](0003-interface-language.md) and [ADR 0010](0010-message-catalogs.md) (help catalogs)
- Extends: [ADR 0035](0035-command-line-client.md) §8 (a `hardware` row in the command table,
  `--signals`, `--interval` and `--per-core` on `watch`, the reason `no_signal_accepted`)
- Supersedes: nothing.
- Issues: #473 (this ADR), #345, #340, #397, #239

## Context

The owner wants every function of the interface reachable from `pwrtmr`, so an agent or a script
can drive PowerTamer headless (2026-12-18). The Processor and Graphics pages (#401, #402) will read
`hardware.describe` and `telemetry.sample` (ADR 0037 §3). ADR 0035 §8 fixes the command table:
`watch [<section>...]` will subscribe to state topics (#345), and no command will read the
hardware description or select telemetry signals. A new command needs this ADR. Today `pwrtmr`
implements `help`, `version`, `status` and `quit`; everything here is to be built.

## Decision

### 1. `pwrtmr hardware`

| Command | Online (pipe) | Standalone (`--request`) | Slice |
|---|---|---|---|
| `hardware` | `hardware.describe`: topology and adapters with their `generation` | `requires_core`, exit 10 | #345 |

- `--json` prints the method's result unchanged in `result`.
- The default output is one record per line, with the fields of `hardware.describe`:
  - one `kind=summary` record: generation, processor groups, packages, cores, caches, logical
    processors, adapters;
  - one `kind=core` record per core: package, core index, efficiency class, `smt`, and its logical
    processors as `group:number` pairs;
  - one `kind=cache` record per cache: level, type, size, and the logical processors it serves;
  - one `kind=adapter` record per adapter: LUID, description (the model name), software,
    `remote` (`yes`, `no` or `unknown`, always printed), memory totals.

  `docs/cli.md` lists every key.
- Standard output is the local user's own: `pwrtmr` prints what the core answers, including model
  names, and writes nothing to a file or log. ADR 0037 §5's redaction applies to the product's
  logs, diagnostics and exports, which this command does not produce; a redirection is the user's
  own act.
- A core that answers `unknown_method` gives `status=unsupported reason=unknown_method`, exit 13
  (ADR 0035 §8).

### 2. Signals on `watch`

```text
pwrtmr watch [<section>...] [--signals <signal>[,<signal>...]] [--interval <ms>] [--per-core]
```

- **What is subscribed.** Without `--signals`, `watch` keeps ADR 0035 §8's meaning: no section
  named means every state topic. With `--signals`, the state part holds only the sections named:
  `watch --signals ...` with no section is a telemetry-only subscription (`telemetry.subscribe`),
  and `watch <section>... --signals ...` is one mixed `events.subscribe` (ADR 0040 §1).
  `--interval` sets `min_interval_ms` (default: none, the core's accepted interval) and
  `--per-core` sets `include_per_core`.
- **Usage errors (exit 2, ADR 0035 §8).** `--interval` or `--per-core` without `--signals` is
  `missing_arg`; an empty `--signals` list, an empty name, a duplicate name, more than 16 names,
  or an `--interval` that is not a positive integer is `invalid_arg`. An interval below the core's
  limit is not an error: the admission record shows the accepted interval (ADR 0040 §4).
- **Which names go on the wire.** `pwrtmr` reads `telemetry_signals` from `welcome` and sends only
  listed signals, in request order (ADR 0037 §3). Each other requested name gets an admission
  record with `state=unsupported reason=not_listed`, written by `pwrtmr` without a request. A
  name that is not listed is never a usage error, because the list depends on the machine. When
  no requested name is listed, `pwrtmr` does not name `telemetry.sample` at all: with sections
  named it subscribes to them only, and with none it applies "Nothing to watch" below. It never
  sends an empty `signals` array (ADR 0040 §2).
- **Admission records.** Before the first event, one `kind=signal` record per requested signal,
  in request order, gives its admission state, reason and `accepted_interval_ms`.
- **Nothing to watch.** When no section is named and nothing can be subscribed:
  - the core does not serve telemetry (`supports_telemetry: false`, or `unknown_method`):
    `status=unsupported reason=no_telemetry`, exit 13 (ADR 0035 §8), after the admission records;
  - the core serves telemetry but no requested signal is listed or accepted:
    `status=refused reason=no_signal_accepted`, exit 5, after the admission records.

  With sections named, `watch` goes on with them. When signals were sent but none is accepted, it
  ends the empty telemetry part with `telemetry.unsubscribe` (ADR 0040 §1).
- **Samples, one line per event.** Each `telemetry.sample` prints one `kind=sample` record, as
  ADR 0035 §8 prints one line per event. It carries `seq`, `subscription_id`,
  `hardware_generation`, the drop counters when not zero, and for each delivered signal keys named
  after the signal: `<signal>.state`, `<signal>.reason` when not fresh,
  `<signal>.interval_ms`, `<signal>.mono_ms`, and its values in the fixed units of ADR 0037 §3,
  one key per field (for example `memory.physical_in_use_bytes`). Per-logical-processor values use
  `<field>.<group>:<number>` keys, per-adapter values use `<field>.<luid>` keys, and an adapter's
  own reason uses `<signal>.reason.<luid>` (for example
  `gpu.temperature.reason.<luid>=hybrid_adapter_withheld`).
  `docs/cli.md` lists every key and a golden transcript.
- **`--json`.** One object per line (ADR 0035 §8): first `{"status": "subscribed", "result": ...}`
  with the subscribe result and `pwrtmr`'s own `not_listed` entries added in request order (or the
  refusal or `unsupported` object with the same `result`), then each event envelope unchanged, and each
  `hardware_changed` object (below).
- **Hardware generation.** The first sample sets the baseline and never prints a change. When a
  sample carries a newer `hardware_generation`, `watch` re-reads `hardware.describe` before
  printing values of that generation (ADR 0037 §3). It reads again while the description's
  generation is older than the sample's; when it is newer (the hardware changed again), it does
  not print that sample's values, since a sample of the newer generation follows. It then prints a
  `kind=hardware_changed` record followed by the records of §1 (with `--json`,
  `{"status": "hardware_changed", "result": <description>}`).
- **Stopping.** When the core closes the pipe, `watch` prints `status=stopped` and exits 0 without
  reconnecting (ADR 0035 §8). Ctrl+C sends `events.unsubscribe` with the subscription's id, which
  ends every part it holds (ADR 0040 §1), waits at most 2 s for the answer, closes the pipe,
  prints `status=stopped` and exits 0. In `shell`, Ctrl+C returns to the prompt on the same
  connection, and `watch` in `shell --batch` answers `invalid_arg`, exit 2 (ADR 0035 §15).
  `--mock-pipe` and `--mock-profile` work as for every online command (ADR 0035 §8).
- `--signals` without a running core answers `requires_core`, exit 10, as `watch` does.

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
- **One `kind=sample` line per signal or per processor.** ADR 0035 §8 prints one line per event;
  one line per event keeps `seq` and the subscription on the same line as the values they belong
  to.
- **`watch` printing values without re-reading the description.** A group and index, or a LUID,
  could then name different hardware after a change, against ADR 0037 §3.

## Consequences

- #345 implements `watch` with these options and `hardware`, after the real core serves
  telemetry (#397) and after ADR 0040 and this ADR are accepted; `docs/cli.md` documents the keys.
- On acceptance, ADR 0035 carries a dated `Extended by` note on §8; the index and the digest list
  this ADR as accepted. It depends on ADR 0040 being accepted first or together.
- Merged alone, without code.
