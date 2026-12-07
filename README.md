<a id="powertamer"></a>
<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/icons/generated/brand/banner-dark.png 1x, assets/icons/generated/brand/banner-dark@2x.png 2x">
    <source media="(prefers-color-scheme: light)" srcset="assets/icons/generated/brand/banner-light.png 1x, assets/icons/generated/brand/banner-light@2x.png 2x">
    <img src="assets/icons/generated/brand/banner-light.png" alt="PowerTamer: Power management with a brain. Deterministic control of power, heat, displays, CPU and GPU for Windows PCs." width="100%">
  </picture>
</h1>

PowerTamer intelligently manages the power consumption and heat output of Windows PCs, including those that stay on around the clock. It is designed to adapt display, CPU and GPU policies to local presence, system activity and remote workloads, preserving performance and availability when needed.

Its engine follows explicit, deterministic rules, with traceable causes, reversible changes and respect for settings managed by Windows or other tools.

**Status:** early implementation stage (core lifecycle skeleton, icon pipeline, and architecture decisions on `main`; nothing packaged to install yet).

## What it will do

- **Keep-awake, built in.** Replaces PowerToys Awake, with readable reasons (`powercfg /requests`).
- **Tiers between awake and asleep.** Active → away → drowsy, driven by idle time, session lock,
  input, sustained load and remote connections. Drowsy stays reachable but draws as little as
  possible, and wakes fast when load or input returns.
- **Per-monitor handling.** PowerTamer started when the owner's DisplayPort monitor entered a
  hot-plug loop whenever the output went dark. Explorer, DWM and the GPU container leaked memory
  until the PC crashed. Opt-in DDC/CI control helps prevent that kind of failure and offers finer
  per-monitor power choices. [Proposed ADR 0011](docs/adr/0011-monitor-capabilities.md) describes
  how PowerTamer would learn each monitor's behaviour on its connection. Windows' own handling
  is enough for most users.
- **CPU limits when idle.** A drowsy processor profile (boost off, EPP towards efficiency, E-core
  preference) that still lets cores wake on demand.
- **Optional GPU module.** NVIDIA idle limits and refresh-rate lowering, through an elevated helper
  set up once, so there is no UAC prompt at every use.
- **Plays well with Process Lasso.** Each setting has a single owner; see [the spec](docs/spec.md).

## Repository layout

| Path | Content |
|---|---|
| [`AGENTS.md`](AGENTS.md) | Rules for contributors and agents: sources of truth, pull requests, issues |
| [`crates/powertamer/`](crates/powertamer/) | Rust core executable: lifecycle skeleton, Win32 event loop, rotating JSONL logger |
| [`assets/icons/`](assets/icons/) | App and tray SVG sources, icon builder crate, and generated assets |
| [`tools/icon-tuner/`](tools/icon-tuner/) | Browser-based geometry explorer for tuning icon sources |
| [`docs/spec.md`](docs/spec.md) | Design notes: tiers, modules, coexistence rules |
| [`docs/adr/`](docs/adr/) | Architecture decisions (UI stack, CSS architecture, interface language, tier state machine, mutation journal) |
| [`docs/research/`](docs/research/) | Research inputs with their prompts: market, UI stack, CSS architecture (in French), Windows platform behaviour and displays in a locked session (in English) |
| [`prototypes/pa278qv-guard/`](prototypes/pa278qv-guard/) | The frozen prototype that started the project |

## Origin

On the owner's reference PC, one ASUS PA278QV on DisplayPort hot-plugged about every 8.7 seconds
when Windows turned the displays off. The loop also started when a display configuration change
made the output go dark. In the prototype, powering that monitor off over DDC/CI before Windows
did stopped the loop. That test was the start of PowerTamer.

## License

PowerTamer's source code is licensed under the [GNU Affero General Public License, version 3](LICENSE)
(`AGPL-3.0-only`).
