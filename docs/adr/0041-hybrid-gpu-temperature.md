# ADR 0041: GPU temperature on hybrid laptops

- Status: proposed
- Date: 2026-12-22
- Builds on: [ADR 0013](0013-collection-layer.md) §§2, 4 (demand, footprint),
  [ADR 0037](0037-processor-graphics-observation.md) §§1, 4 (GPU temperature source, budget)
- Amends: [ADR 0037](0037-processor-graphics-observation.md) §1, the GPU temperature row ("where
  the driver reports it"): on hybrid laptops, the temperature of a dedicated adapter that drives no
  display is not read by default. All other rules of ADR 0037 stand.
- Issues: #472 (this ADR), #400, #403, #474, #380, #239

## Context

ADR 0037 §1 reads GPU temperature through `D3DKMTQueryAdapterInfo` with
`KMTQAITYPE_ADAPTERPERFDATA` wherever the driver reports it, once per sample while a page shows
it (1 s by default). On a laptop with switchable graphics (an integrated GPU drives the panel and
a dedicated GPU powers down when idle), opening that adapter and querying it every second might
keep the dedicated GPU awake or wake it, which would cost battery life on the machines where
PowerTamer's purpose matters most. Nobody has measured it on such a laptop; the owner's reference
PC is a desktop and cannot show it.

A rule based on "not the first adapter" would also hide the temperature of a desktop's dedicated
GPU when the processor's integrated GPU is enabled. A rule based on a system battery would catch
desktops on a USB UPS, which Windows reports as a battery.

## Decision

### 1. When the temperature is withheld

The core does not query `KMTQAITYPE_ADAPTERPERFDATA` for an adapter, and reports its
`gpu.temperature` as `unavailable` with the reason `hybrid_adapter_withheld`, when all of these hold:

1. the machine's power platform role (`PowerDeterminePlatformRoleEx`, `POWER_PLATFORM_ROLE_V2`)
   is `PlatformRoleMobile` or `PlatformRoleSlate`;
2. the adapter is a hybrid dedicated adapter: `KMTQAITYPE_ADAPTERTYPE` reports `HybridDiscrete`,
   or, where that query fails, the machine has more than one hardware adapter (software adapters
   excluded) and this one is not the adapter that drives the internal panel;
3. the adapter drives no display output.

The reason says that the read was withheld, not that the adapter is idle: an adapter that drives
no display may still render or compute, and the core does not query its activity to decide. The
rule only avoids touching an adapter that may be powered down.

Engine load and memory from the PDH counters (ADR 0037 §1) are unchanged unless §3's claims show
that they wake the adapter too; then the same rule covers them through an amendment.

### 2. Re-evaluation and uncertainty

- The conditions are re-evaluated on display configuration change, session change and resume,
  and on each hardware description generation (ADR 0037 §3).
- When the role or the adapter type cannot be determined on a mobile or slate machine, the core
  does not read (cautious default) and reports the same reason.
- Known false positives, named in the interface's explanation of the reason: a convertible or
  small desktop that reports a mobile role, a dedicated GPU that drives only an external display
  through the integrated GPU, and a dedicated GPU that is busy rendering or computing for an
  application while the integrated GPU drives the panel.

### 3. Setting

The owner's rule (2026-12-18) makes every behaviour a setting with a default. An advanced
setting (no control in the interface; `pwrtmr set` and the settings file) allows the read on such
adapters; default off. It follows the advanced-settings ADR (#380) and is tracked in #474. It is
not needed for the first GPU implementation (#400).

## Rejected

- **Skip every adapter but the first.** Hides a desktop's dedicated GPU temperature when the
  integrated GPU is enabled.
- **A system battery as the laptop signal.** A desktop on a USB UPS reports a battery.
- **Read everywhere, as ADR 0037 says now.** Risks keeping a dedicated GPU awake on battery for a
  value the user may not need.

## Consequences

- #400 applies §§1–2 and tests the classification with recorded adapter-type and role fixtures,
  including a desktop with an enabled integrated GPU and a desktop on a UPS.
- #403 shows the reason's explanation and, when the setting exists, says how to allow the read.
- On acceptance, ADR 0037 carries a dated `Amended by` note on its §1 GPU temperature row; the
  index and the digest list this ADR as accepted.
- Merged alone, without code.

## Claims to verify

To be verified by a tester with a switchable-graphics laptop (the reference PC is a desktop):

- Whether `D3DKMTOpenAdapterFromLuid` plus `KMTQAITYPE_ADAPTERPERFDATA` at 1 s keeps an idle
  dedicated GPU powered (its runtime power state in Device Manager or the vendor's tools, and
  battery drain over 10 minutes), compared with no read.
- Whether `KMTQAITYPE_ADAPTERTYPE` itself and the `GPU Engine` and `GPU Adapter Memory` counters
  wake it.
- That `HybridDiscrete` is set on such laptops and not on desktops with an enabled integrated GPU.
