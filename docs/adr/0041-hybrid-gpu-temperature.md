# ADR 0041: GPU temperature on hybrid laptops

- Status: accepted
- Date: 2026-12-22
- Accepted: 2026-12-22
- Builds on: [ADR 0013](0013-collection-layer.md) §§2, 4 (demand, footprint),
  [ADR 0037](0037-processor-graphics-observation.md) §§1, 4 (GPU temperature source, budget),
  [ADR 0040](0040-telemetry-subscriptions.md) §3 (admission)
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

For each hardware adapter (software and remote adapters excluded), the core decides from three
inputs whether it may query `KMTQAITYPE_ADAPTERPERFDATA` for the temperature:

- **Role:** the machine's power platform role (`PowerDeterminePlatformRoleEx`,
  `POWER_PLATFORM_ROLE_V2`): mobile (`PlatformRoleMobile` or `PlatformRoleSlate`), other, or
  unknown (`PlatformRoleUnspecified`, or the call fails).
- **Type:** whether `KMTQAITYPE_ADAPTERTYPE` reports `HybridDiscrete`: yes, no, or unknown (the
  query fails).
- **Display:** whether the adapter drives a display: an active path of
  `QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS)` has a target whose `adapterId` is the adapter's LUID.
  When the paths cannot be read, the adapter counts as driving no display.

| Display | Role | Type | Temperature |
|---|---|---|---|
| drives a display | any | any | read |
| no display | other | any | read |
| no display | mobile or unknown | yes | withheld |
| no display | mobile or unknown | no | read |
| no display | mobile | unknown | withheld when the machine has more than one hardware adapter and either this one is not the panel adapter (below) or the panel adapter cannot be identified; otherwise read |
| no display | unknown | unknown | read |

The **panel adapter** is the adapter of the internal panel's target: a path of
`QueryDisplayConfig(QDC_ALL_PATHS)`, active or not (so a closed lid still counts), whose
`outputTechnology` is `DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL`, `_DISPLAYPORT_EMBEDDED` or
`_UDI_EMBEDDED`.

An unknown role withholds only when the driver itself reports `HybridDiscrete`, never on the
adapter-count fallback: a laptop with a firmware that does not report its role keeps the
protection, and a desktop with several adapters keeps its temperatures.

**On the wire.** Withholding is per adapter, inside the `gpu.temperature` signal (ADR 0037 §3):
the adapter's entry has no `celsius` and the reason `hybrid_adapter_withheld`, while the other
adapters keep their values or their own reasons (`not_reported`). The signal's state follows its
reading (`fresh`, `stale`), whatever its rows say; it is `unavailable` only when the source itself
fails. Admission never refuses `gpu.temperature` for this reason: the signal is accepted and keeps
its demand (ADR 0040 §3), so the read starts as soon as re-evaluation allows it, without a new
subscription.

The reason says that the read was withheld, not that the adapter is idle: an adapter that drives
no display may still render or compute, and the core does not query its activity to decide. The
rule only avoids touching an adapter that may be powered down.

Engine load and memory from the PDH counters (ADR 0037 §1) are unchanged unless the measurements
in Claims to verify show that they wake the adapter too; then the same rule covers them through an
amendment.

### 2. Re-evaluation

- The adapter type is read once per adapter per hardware description generation (ADR 0037 §3) and
  kept; the core keeps no handle open on a withheld adapter.
- The role and the display input are re-read on display configuration change, session change and
  resume, and the rule in §1 is applied again. A reading started before such a change is not
  delivered for an adapter that the change withholds.
- Known false positives, named in the interface's explanation of the reason: a convertible or
  small desktop that reports a mobile role, a dedicated GPU that drives only an external display
  through the integrated GPU, and a dedicated GPU that is busy rendering or computing for an
  application while the integrated GPU drives the panel.

### 3. Setting

The owner's rule (2026-12-18) makes every behaviour a setting with a default. An advanced
setting (no control in the interface; `pwrtmr set` and the settings file) allows the read on such
adapters; default off. It follows the planned advanced-settings ADR (#380), not yet written, and is
tracked in #474, which also settles whether it is one switch or per adapter. It is not needed for
the first GPU implementation (#400).

## Rejected

- **Skip every adapter but the first.** Hides a desktop's dedicated GPU temperature when the
  integrated GPU is enabled.
- **A system battery as the laptop signal.** A desktop on a USB UPS reports a battery.
- **Read everywhere, as ADR 0037 says now.** Risks keeping a dedicated GPU awake on battery for a
  value the user may not need.

## Consequences

- #400 applies §§1–2 and tests every row of the table in §1 with recorded role, adapter-type and
  display-path fixtures, including a desktop with an enabled integrated GPU, a desktop on a UPS,
  an unspecified role, a closed lid with an external display, a dock and undock, and a remote
  session. It takes the bit position of `HybridDiscrete` from the WDK's `d3dkmthk.h` (windows-sys
  exposes `D3DKMT_ADAPTERTYPE` as a raw bit field) and pins it in a test.
- #403 shows the reason's explanation and, when the setting exists, says how to allow the read.
- On acceptance, ADR 0037 carries a dated `Amended by` note on its §1 GPU temperature row; the
  index and the digest list this ADR as accepted.
- Merged alone, without code.

## Claims to verify

To be verified by a tester with a switchable-graphics laptop (the reference PC is a desktop):

- Whether `D3DKMTOpenAdapterFromLuid` plus `KMTQAITYPE_ADAPTERPERFDATA` at 1 s keeps an idle
  dedicated GPU powered (its runtime power state in Device Manager or the vendor's tools, and
  battery drain over 10 minutes), compared with no read.
- Whether the classification alone (`D3DKMTOpenAdapterFromLuid` plus `KMTQAITYPE_ADAPTERTYPE`,
  once), the `GPU Engine` and `GPU Adapter Memory` counters, and the temperature query wake it,
  each measured separately.
- Whether `D3DKMT_ADAPTERTYPE.RuntimePowerManagement` is set on such laptops' dedicated GPUs, and
  whether it would be a better type input than `HybridDiscrete`.
- That `HybridDiscrete` is set on such laptops and not on desktops with an enabled integrated GPU.
