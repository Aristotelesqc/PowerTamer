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

**Status:** early development, no official release yet. Day-to-day work lands on the `dev` integration branch ([ADR 0021](docs/adr/0021-dev-before-first-release.md)); `main` is the trusted dogfood line, updated by owner-approved promotions from `dev`. The owner chooses when the first official release happens and which version it carries. CI builds of `dev` are available only as workflow artifacts, not as published releases. You can build the source yourself.

For a closer look at PowerTamer's long-term goals and how its modules can work together,
read the [product vision](docs/product-vision.md).

The [provisional product roadmap](docs/roadmap.md) describes the current first-release ambition
and how the intended scope may evolve.

## What works today

These features are on `dev`. They have not shipped in an official release.

- **Keep-awake, built in.** Holds a Windows power request so the PC does not go to sleep on its
  own, with a readable reason in `powercfg /requests`. It is off by default and can be turned on
  from the tray or the main window. PowerTamer also detects PowerToys Awake, Process Lasso and
  Caffeine and reports what it finds, without changing their settings.
- **Monitor protection over DDC/CI.** For an opted-in monitor whose model is in PowerTamer's
  quirks table (today, only the ASUS PA278QV), the core turns the monitor off over DDC/CI before
  Windows does at the lock screen, and turns it back on when you return. A recovery journal
  restores it after a crash. Opting in is a command-line step for now
  (`powertamer --list-monitors`, then `powertamer --opt-in <resource_id>` with the core stopped;
  see the [core README](crates/powertamer/README.md#cli-options)).
  Windows' own handling is enough for most monitors. This model table is temporary: an accepted
  decision, not yet implemented, replaces it before the first release with per-monitor learning
  and a user override
  ([#459](https://github.com/Aristotelesqc/PowerTamer/issues/459), see Planned).
- **Notification-area icon.** Shows PowerTamer's status, warns when a monitor needs attention, and
  has a menu to open PowerTamer, keep the PC awake, open the log folder, start with Windows and
  quit.
- **Main window (`powertamer-ui`).** Home shows what the core observes; Tiers and Keep-awake hold
  their settings; Settings chooses the language and theme. Tier settings are saved, but no tier is
  applied yet (see Planned).
- **Start with Windows and clean uninstall.** A per-user scheduled task starts PowerTamer at
  sign-in. `powertamer --uninstall` turns back on the monitors PowerTamer turned off, then removes
  the task.
- **English and French** everywhere: window, tray, command line and the keep-awake reason.
- **Source replacement script (clean stop only, in progress).** `install-from-source.cmd` and
  `install.ps1 -FromSource` check prerequisites, seal a merged commit with `pt-build`, ask one
  bound approval, and replace an existing developer-mode installation through the core's clean
  stop path (see [`docs/cli.md`](docs/cli.md)). Forced-stop recovery and first install from
  source are not implemented yet.

## Planned

Proposed in the [issue backlog](https://github.com/Aristotelesqc/PowerTamer/issues), not built
yet. The issue holds the details and current status.

- **Tiers between awake and asleep:** the event-driven tier engine
  ([#13](https://github.com/Aristotelesqc/PowerTamer/issues/13)) that moves the PC between
  Active, Away and Drowsy from idle time, session lock, input, sustained load and remote
  connections.
- **Processor:** CPU drowsy profile ([#20](https://github.com/Aristotelesqc/PowerTamer/issues/20)),
  Process Lasso power-plan detection and coexistence ([#22](https://github.com/Aristotelesqc/PowerTamer/issues/22)), persistent per-app
  process rules ([#40](https://github.com/Aristotelesqc/PowerTamer/issues/40)).
- **Graphics (optional module):** GPU module ([#23](https://github.com/Aristotelesqc/PowerTamer/issues/23))
  with NVML telemetry ([#25](https://github.com/Aristotelesqc/PowerTamer/issues/25)), lower
  refresh rate in Away and Drowsy ([#26](https://github.com/Aristotelesqc/PowerTamer/issues/26)),
  elevated helper through a scheduled task ([#24](https://github.com/Aristotelesqc/PowerTamer/issues/24)),
  GPUs beyond NVIDIA ([#174](https://github.com/Aristotelesqc/PowerTamer/issues/174)).
- **Monitors:** every monitor handled on its own, with no model list: PowerTamer recognizes each
  monitor, learns from its Off and wake cycles, lets you choose Leave to Windows, Standby or Hard
  off per monitor, and lets you force a mode it has not learned yet
  ([#459](https://github.com/Aristotelesqc/PowerTamer/issues/459),
  [ADR 0011](docs/adr/0011-monitor-capabilities.md),
  [ADR 0039](docs/adr/0039-per-instance-monitor-management.md)); a guided wake test on the
  Monitors page ([#467](https://github.com/Aristotelesqc/PowerTamer/issues/467)); Monitors module
  phase 2 ([#295](https://github.com/Aristotelesqc/PowerTamer/issues/295)), per-monitor timeouts
  ([#19](https://github.com/Aristotelesqc/PowerTamer/issues/19)), a safer command after a monitor
  is lost after Off ([#178](https://github.com/Aristotelesqc/PowerTamer/issues/178)), per-code VCP probes and general DDC/CI
  controls ([#296](https://github.com/Aristotelesqc/PowerTamer/issues/296)), screens that stay on
  while the session is locked ([#294](https://github.com/Aristotelesqc/PowerTamer/issues/294)),
  USB devices on a monitor's hub ([#80](https://github.com/Aristotelesqc/PowerTamer/issues/80)),
  remote streaming with the monitors off ([#75](https://github.com/Aristotelesqc/PowerTamer/issues/75)).
- **Keep-awake schedules:** awake on a timetable, Windows sleep otherwise
  ([#76](https://github.com/Aristotelesqc/PowerTamer/issues/76)).
- **Fans, sensors and lighting (optional):** fans and sensors
  ([#119](https://github.com/Aristotelesqc/PowerTamer/issues/119)), OpenRGB lighting profiles and
  rules ([#70](https://github.com/Aristotelesqc/PowerTamer/issues/70),
  [#308](https://github.com/Aristotelesqc/PowerTamer/issues/308)).
- **Profiles and explanations:** composable profiles ([#59](https://github.com/Aristotelesqc/PowerTamer/issues/59)),
  observation mode that records what PowerTamer would do
  ([#135](https://github.com/Aristotelesqc/PowerTamer/issues/135)), a "Who controls what" view
  ([#136](https://github.com/Aristotelesqc/PowerTamer/issues/136)), a process catalog
  ([#68](https://github.com/Aristotelesqc/PowerTamer/issues/68)), a startup audit
  ([#65](https://github.com/Aristotelesqc/PowerTamer/issues/65)), optional alert rules
  ([#175](https://github.com/Aristotelesqc/PowerTamer/issues/175)).
- **Tray:** composition rendering of the menu
  ([#206](https://github.com/Aristotelesqc/PowerTamer/issues/206), [ADR 0024](docs/adr/0024-tray-menu-composition.md)), a minimal flyout on single click ([#280](https://github.com/Aristotelesqc/PowerTamer/issues/280)),
  optional sensor icons ([#173](https://github.com/Aristotelesqc/PowerTamer/issues/173)) and mini
  widgets ([#172](https://github.com/Aristotelesqc/PowerTamer/issues/172)).
- **Installation:** installer packaging, code signing and updates
  ([#57](https://github.com/Aristotelesqc/PowerTamer/issues/57)).
- **Android companion app** for push notifications ([#176](https://github.com/Aristotelesqc/PowerTamer/issues/176)).

Each setting has a single owner, so PowerTamer can run next to Process Lasso and Windows' own
power settings; see [the spec](docs/spec.md).

## Repository layout

| Path | Content |
|---|---|
| [`AGENTS.md`](AGENTS.md) | Rules for contributors and agents: sources of truth, pull requests, issues |
| [`crates/powertamer/`](crates/powertamer/README.md) | Rust core (`powertamer.exe`): always-on background process with the tray icon, keep-awake, monitor protection, recovery journal, command line and the local pipe the window connects to |
| [`crates/powertamer-contracts/`](crates/powertamer-contracts/) | Rust types for the section contracts and pipe protocol shared by the core and the window ([ADR 0006](docs/adr/0006-contracts-protocol-mock.md)) |
| [`apps/ui/`](apps/ui/README.md) | Main window (`powertamer-ui.exe`, Tauri and Svelte), its exploratory mock profile and the RenderRail development harness |
| [`locales/`](locales/) | English and French Fluent message catalogs used by the core and the window |
| [`assets/`](assets/icons/README.md) | Icon and brand sources, the icon builder crate and the generated images |
| [`docs/spec.md`](docs/spec.md) | Product design: tiers, modules, coexistence rules |
| [`docs/adr/`](docs/adr/README.md) | Architecture decisions, with a [digest of the decisions in force](docs/adr/DECISIONS.md) |
| [`docs/design/`](docs/design/) | UX design briefs: information architecture, fan pages, component notes |
| [`docs/core-pipe-mock.md`](docs/core-pipe-mock.md) | What the core's pipe serves to the window, and the `--mock` development backend |
| [`docs/releasing.md`](docs/releasing.md) | Release procedure, to be used once the owner schedules the first official release |
| [`docs/research/`](docs/research/) | Research inputs with their prompts; they inform decisions but are not decisions |
| [`docs/references/winui3/`](docs/references/winui3/README.md) | Read-only copy of Microsoft WinUI 3 and Windows design references |
| [`scripts/`](scripts/) | Repository checks (ADR digest, release README), the primary checkout sync and the update signing key generator |
| [`tools/`](tools/) | Development tools: [icon tuner](tools/icon-tuner/README.md), [source build](tools/pt-build/README.md), WinUI reference sync |
| [`prototypes/`](prototypes/) | Exploratory or frozen prototypes, not product code: [PA278QV guard](prototypes/pa278qv-guard/README.md) (the project's origin), [settings mockup](prototypes/settings-mockup/README.md), [UI stack check](prototypes/ui-stack-check/README.md), [tray menu composition](prototypes/tray-composition/README.md) |

## Origin

On the owner's reference PC, one ASUS PA278QV on DisplayPort hot-plugged about every 8.7 seconds
when Windows turned the displays off. The loop also started when a display configuration change
made the output go dark. In the prototype, powering that monitor off over DDC/CI before Windows
did stopped the loop. That test was the start of PowerTamer.

## License

PowerTamer's source code is licensed under the [GNU Affero General Public License, version 3](LICENSE)
(`AGPL-3.0-only`).
