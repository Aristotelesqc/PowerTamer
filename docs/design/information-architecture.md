# Application information architecture

Design brief for #198 (refs #189, #190). **Provisional.** On 2026-12-11 the owner retained the
recommendations marked *Retained* below for now, to be revised after hands-on exploration in the
mock; the tree has not had a visual review yet. It encodes no architecture: the window stays one on-demand
Tauri/Svelte process with a thin client ([ADR 0001](../adr/0001-ui-stack.md), core authority and
mock boundary unchanged). Layout and navigation changes here need no ADR. Anything that would
change a runtime boundary still does.

## Why

`powertamer-ui` started as a settings window and has become the main interface. Its four pages sit
on one plane although they do different jobs: Status supervises, Tiers designs policy (the
product's core), Keep awake is an operational feature, General holds the application's own
settings. Profiles, process rules, monitors, CPU, GPU, cooling, telemetry, alerts and diagnostics
each already have an issue or ADR describing their own pages, but nothing says how they fit
together. This brief places them up front.

Fluent 2 / WinUI 3 stays the visual language. Windows Settings stays the pattern for application
preferences only, not the layout model for a dashboard, a curve editor or a rule manager.

## Levels

| Level | Question | Visited | Page pattern |
|---|---|---|---|
| 0. Tray (native, core-owned) | What tier, is keep-awake on? | Constantly, without the window | Native menu; optional mini widgets (#172) and sensor icons (#173) |
| 1. Home | What is PowerTamer doing now, is anything wrong, what can I do in one click? | Often | Summary tiles, alerts first, quick actions; not a stack of settings rows |
| 2. Functional spaces | How does this module behave and what is it doing? | When working on a module | State header with the module switch, then the module's objects (monitors, rules, profiles, fans), then its settings; list → detail for objects; editors where needed |
| 3. Application settings | How does PowerTamer itself behave? | Rarely | Windows Settings pattern, as today (`SettingsCard`, groups) |

Tray actions mirror Home's quick actions. Tray notifications deep-link into the right page (the
lost-monitor notice of [ADR 0019](../adr/0019-monitor-loss-at-return.md) opens Monitors).

## Proposed navigation

Sized for the whole backlog, not for today's four pages. Group headings use the WinUI
navigation-header pattern. Settings is pinned in the footer. Group names are *Retained* (provisional, see
Owner direction).

| Item | Content | Sources | Today |
|---|---|---|---|
| **Home** | Fixed status strip (tier with cause and since when, alerts and recovery notices, observation state) plus default widgets; see Home | #27, #32, #69, #136 | Status |
| *Automation* | | | |
| **Tiers** | The three tiers explained; presets and thresholds; **what each tier does**: the profile or meta-profile bound to it, with a resolved-effect preview; manual override; "why this tier" signals | #13, #133, #177, ADR 0004, ADR 0014 | Tiers |
| **Profiles** | Library of module profiles, meta-profiles and templates; **bindings** (tiers, manual, future schedules and app conditions); preview and provenance; manual activation | #59, #38, ADR 0014 | none |
| **Keep awake** | Switch and Windows request; schedules | #12, #76 | Keep awake |
| **Processes** | Per-app rules (list → editor with match preview); live processes with categories; Process Lasso coexistence and migration; **Startup audit** (child page) | #40, #68, #22, #65, ADR 0008 | none |
| *Hardware* | | | |
| **Monitors** | Monitor list → per-monitor page (power, timeouts, off mode, USB hub behaviour, lock-screen wake, learned behaviour, recovery); stream leases | #16–#19, #52, #75, #80, #178, #179, ADR 0011/0012/0019 | core only |
| **Processor** | Drowsy CPU profile; topology; Process Lasso ownership; optional temperatures; hardware baseline (advanced, off) | #20, #21, #53, #41, #43 | none |
| **Graphics** | Per-GPU telemetry; refresh-rate lowering (linked from Monitors); optional temperatures; limits; unsupported vendors shown as such | #23, #25, #26, #54, #42, #174 | none |
| **Cooling** | Module switch → Sensors (temperatures and other sensors), Fans and controls, Curves, Custom sensors, Profiles and tiers; PSU and backend enrolment | #119, #122–#127, ADR 0015, [fan-pages.md](fan-pages.md) | none |
| **Lighting** | OpenRGB integration: lighting profiles tied to profiles and tiers | #70 | none |
| *Insight* | | | |
| **Activity** | Tier changes, applied/restored/failed changes, observation timeline, developer trace behind an advanced switch | #135, #36, #60, #49 | none |
| **Who controls what** | Resource → owner → PowerTamer state → reason | #136, ADR 0016 §6 | none |
| **Alerts** | Alert rules on measured state; delivery channels, including the Android companion | #175, #176 | none |
| **Settings** (footer) | The application's own module, always on: Application, Modules, Updates, Elevated component, Data, About (see Settings module) | #33, #56, #14, #170, #172, #173, #69, #24, #126, #57, #38, #49, #149, #151 | General |

That is 13 destinations plus Settings, in three groups of at most five: comparable to Windows
Settings and enough for every open issue. Everything else in the backlog is a section or child
page of one of these (list above). Rule for growth: a new top-level item needs a distinct job and a
group with fewer than five items; otherwise it becomes a child page.

Principles behind the tree:
- **Tiers first.** It is the product's core and the one place where the user sees what each tier
  does. Profiles are authored in Profiles; bindings are visible and editable from both pages (see
  Bindings).
- **Home gives the answer, not the mechanism** (DESIGN.md Page Organization rule 7). Detailed
  signals move to Tiers ("why this tier") and Activity.
- **Every module has its own switch** at the top of its space (spec principle 9). A module that is
  off stays in the navigation and opens on its description. Unsupported hardware shows an
  unsupported state, not a missing item. In real mode, only integrated modules appear; a group
  with no integrated item hides its heading.
- **Settings is a module like the others, except that it cannot be turned off** (spec principle 9:
  the core, the on-demand window and one way to open settings and quit are the only parts that
  cannot be removed). PowerTamer is an application of modules plus a Settings module, not one large
  control panel (see Settings module).
- **Telemetry lives where it is used**: widgets on Home, charts (#32) in the relevant space. No
  separate Telemetry page. Window-side sampling exists only while a page shows it
  ([ADR 0013](../adr/0013-collection-layer.md)).
- **Sensors belong to Cooling.** Temperatures are shown in Processor and Graphics, in widgets and
  in alerts as *optional* readings drawn from Cooling's sensor sources. When the sensor backend is
  off or unavailable, those rows say so and link to Cooling; they never show zero. CPU
  temperatures need the elevated helper and a sensor backend (#125), NVIDIA GPU temperature does
  not (#123).
- **Stable route IDs** (`home`, `tiers`, `monitors/<instance>`, `cooling/curves`...) so the tray,
  notifications, Why? and Activity entries can deep-link.
- The narrow drawer keeps the same tree (DESIGN.md: never a tab strip).

### Bindings: profiles and meta-profiles on tiers *(Retained, provisional)*

[ADR 0014](../adr/0014-profiles.md) §2 stores trigger bindings separately from profiles: at most
one per `Active`, `Away` and `Drowsy`, plus a live manual selection, and each can point to a module
profile or a **meta-profile** (#59; "Quiet Idle" = CPU baseline + GPU baseline + low-load policy +
display policy). Future schedules and app conditions use the same boundary. The UI shows one
binding model in two places, never two copies:

| Place | Role |
|---|---|
| Tiers | One row per tier: "When Away, apply: *Quiet Idle*". Pick, clear, and see the resolved effect (ADR 0014 §3 preview, with skipped or shadowed fields and provenance). This answers "what does Away do?" |
| Profiles → Bindings | All bindings together: the three tiers, the manual selection, and later schedules and app conditions, with conflicts and precedence visible. Each profile's page lists "used by". |

Both views read and write the same binding, so changing it in one shows in the other. Activation
and automatic bindings start off, saving a binding grants no module enablement or write
authority, and observation mode (below) is the recommended way to preview a first activation.

## Settings module *(Owner direction 2026-12-12, provisional)*

Settings holds what concerns the application itself and the choice of which modules exist. It is
the one module that cannot be disabled. Pages, not a long scroll; the Windows Settings pattern
applies here and only here.

| Page | Content | Already decided in |
|---|---|---|
| Application | Language, appearance, start with Windows, tray icon, mini widgets and sensor icons, permanent widget, notifications | #33, #56, #14, #170, #172, #173, #69 |
| Modules | One list of every module with its switch, state (on, off, unavailable and why) and a link to its space. The switch is the same setting as the one at the top of the module's own space, never a second one. A disabled module stays in the navigation and opens on its description; disabling offers the module's handback or restore step first | spec principle 9; ADR 0008 and ADR 0016 (handback), ADR 0004 (independent switches) |
| Updates | Update mode, release channel, pinning, previous builds (below) | ADR 0009 §3 |
| Elevated component | Install, status and update of the elevated roles and drivers | ADR 0007, #24, #126 |
| Data | Settings export and import, diagnostics | #38, #49 |
| About | Version and build, licences, security | #149, #151, #57 |

Updates, as the owner asked: the app must never be forced to follow `dev`.
- **Update mode**, one choice with three values. *Automatic* applies updates when every safety gate
  of ADR 0009 passes (`auto_stage_and_apply`). *Ask me* downloads and verifies, then waits for
  confirmation (`download_and_prompt`, the ADR's conservative default). *Manual* makes no background
  check and no network request, and "Check now" remains (`disabled`). ADR 0009's fourth value,
  `notify_only`, stays in the core contract and has no row in the UI.
- **Channel**: Stable (default) or Dev (opt-in), chosen here or from the tray (ADR 0009).
- **Staying on a build**: *Manual* keeps the installed build until the user acts. There is no
  separate pinning setting.
- **Going back to an earlier build** when `dev` breaks is not covered by ADR 0009 as accepted: its
  remote rollback guard rejects any manifest older than the running build (§3), `.prev` rollback
  only recovers a failed startup, and the rolling `dev-channel` release publishes only the latest
  build. The updater thread proposes the amendment as ADR 0025 (PR #235, proposed, amending ADR 0009
  §§2–3). As proposed, the page shows the ten most recent Dev builds with an "Install this build"
  action and a confirmation (version, label, publication date); after a rollback the mode becomes
  *Manual*; the core restarts itself after an install; actions `updates.set_mode`,
  `updates.list_builds`, `updates.install_build`. The control appears only once the owner accepts
  that ADR.

## Observation mode (#135) *(Retained, provisional)*

A mode of the whole core, not a module setting, so its indicator is everywhere and its controls
are where the evidence is:

- **Control:** top of Activity, with the timeline it produces. Scope is global, or per module for
  users who want to observe only one. Not buried in Settings: it is used while working, and
  Settings is for things set once.
- **Always visible while on:** an InfoBar at the top of Home ("Observation: nothing is being
  applied") with *Stop observing* and *View decisions*, a chip on each affected module header, and
  a tray indicator. Turning it off never replays recorded decisions.
- **Natural entry point:** activating a profile or binding for the first time offers "Observe
  first" next to "Activate", so most users meet it where it helps.
- **Home** carries only the indicator and a shortcut, not the switch.

Retained for now; revisit once the timeline and its first-activation prompt can be tried in the mock.

## Home *(Retained: variant A, provisional)*

Two kinds of content, so that safety stays predictable and the rest is personal:

- **Fixed status strip** (not removable): current tier with cause and since when, alerts and
  recovery notices (never only visible deep in a module), keep-awake and pause quick actions,
  observation state when on.
- **Widgets** (default set, user can hide, reorder and add): CPU, GPU, memory, temperatures,
  measured power, tier timeline. The catalogue is the same one used by the permanent widget (#69)
  and the tray mini widgets (#172), limited to enabled modules with available readings. Sampling
  runs only while Home is visible.

Variants to explore in the exploratory mock (all share the same strip and widget catalogue; they
differ in what leads):

```text
A. Strip + widget grid            B. Timeline first               C. Adaptive cards
[ Away · since 22:14 · why? ]     [ Away · since 22:14 · why? ]   [ alerts / recovery   ]
[ keep awake ] [ pause ]          [ keep awake ] [ pause ]        [ suggestions         ]
[CPU ][GPU ][Mem ][Temp]          [ tier timeline, last 24 h  ]   [ today: tier + usage ]
[Power][Timeline ][....]          [CPU ][GPU ][Mem ][Temp]        [ widgets, collapsed  ]
```

Retained: **A**, with the timeline as one default widget (so B is a rearrangement, not a
different page). C reacts to context ("a DDC/CI monitor was detected", "Process Lasso manages
plans") and is attractive, but it makes the page unpredictable; its suggestions are better as a
single optional card inside A. An edit mode (reorder, hide, add from the catalogue) can come after
the fixed layout.

## Cross-module patterns

- **Why?** ([#136](https://github.com/Aristotelesqc/PowerTamer/issues/136)): any state, tier or
  value can open its cause.
- **Ownership banner**: a space whose resource another tool owns opens with that fact and links
  to Who controls what.
- **Saved vs applied** ([DESIGN.md](../../DESIGN.md), Core State Presentation) holds in every
  space. Home aggregates failures and unverified restores.

## Present and future modules

| Mode | Navigation shows |
|---|---|
| Real app | Only integrated, verified spaces. No teasers. |
| Conformance mock | Exactly what the matching real revision shows. |
| Exploratory mock | The full tree. Unintegrated pages carry an "Exploration" label with illustrative data. |

The exploratory profile depends on [ADR 0022](../adr/0022-mock-profiles.md), proposed when this
brief was written and up for acceptance in #222. Until it is accepted, this brief can be reviewed
as a document but not explored in the mock. Promotion follows #190.

## Mapping from today

| Today | Becomes | Note |
|---|---|---|
| Status | Home | Most affected; its Pass 3 version is a reasonable first Home |
| Tiers | Tiers | Gains per-tier "what it does" rows once profiles exist |
| Keep awake | Keep awake | Unchanged; also a Home and tray quick action |
| General | Settings (footer), Application page | Mostly a move; Modules, Updates and the other pages are added |

## Owner direction (2026-12-11)

| # | Question | Status |
|---|---|---|
| 1 | Group names | *Retained*: **Automatisation / Matériel / Suivi** (EN Automation / Hardware / Insight). "Observation" is avoided because it names the observation mode. Headings stay: with this backlog every group fills. |
| 2 | Tier bindings | *Retained*: both places, one binding, meta-profiles included (see Bindings). "Meta-tiers" in the owner's wording means meta-profiles (#59). |
| 3 | Sensors | Temperature sensors belong to Cooling; optional temperatures in Processor, Graphics, widgets and alerts. |
| 4 | Startup audit | Under Processes. The owner will validate it visually once a mockup exists. |
| 5 | Navigation size | Sized for the whole backlog now (table above). |
| 6 | Observation switch | *Retained*: top of Activity, with indicators elsewhere. |
| 7 | Home | *Retained*: variant A, with the timeline as a default widget. |
| 8 | Settings module | Settings is a real module (modules plus Settings), the only one that cannot be disabled; Modules and Updates pages with update mode, channel and pinning (2026-12-12). Going back to an earlier build is proposed in ADR 0025 (#235), pending acceptance. |

All *Retained* items are provisional: the owner's visual review of the exploratory mock decides.

## Document follow-ups

- ADR 0001's Context calls the window a settings window. The only decision needed is a minimal
  clarification that `powertamer-ui` is the shared, on-demand main interface; it is proposed
  separately as ADR 0023.
- spec.md (Architecture table, principle 9) and DESIGN.md (title and Page Organization) use
  "settings window" wording; align after the above and once the owner accepts a tree.
