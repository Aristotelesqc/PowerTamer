# Application information architecture

Design brief for #198 (refs #189, #190). **Proposal, not accepted.** The owner has not approved
the tree or the answers to the open questions below. It is meant to be revised after hands-on
exploration in the shared Svelte mock. It encodes no architecture: the window stays one on-demand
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

Group headings use the WinUI navigation-header pattern. Settings is pinned in the footer. Names
are working names (open question 1).

| Item | Content | Sources | Today |
|---|---|---|---|
| **Home** | Current tier with cause and since when; alerts and recovery notices; quick actions (keep awake, pause tiers, manual profile); live tiles; recent events | #27, #32, #69, #136 | Status |
| *Automation* | | | |
| **Tiers** | The three tiers explained; presets and thresholds; what each tier does (profile bound per tier, [ADR 0014](../adr/0014-profiles.md) §2); manual override; "why this tier" signals | #13, #133, #177, ADR 0004 | Tiers |
| **Profiles** | Module profiles, meta-profiles, templates; preview and provenance; manual activation | #59, ADR 0014 | none |
| **Keep awake** | Switch and Windows request; schedules | #12, #76 | Keep awake |
| **Processes** | Per-app rules (list → editor with match preview); live processes with categories; Process Lasso coexistence and migration; startup audit | #40, #68, #22, #65, ADR 0008 | none |
| *Hardware* | | | |
| **Monitors** | Monitor list → per-monitor page (power, timeouts, off mode, lock-screen wake, learned behaviour, recovery); stream leases | #16–#19, #52, #75, #80, #178, #179, ADR 0011/0012/0019 | core only |
| **Processor** | Drowsy CPU profile; topology; Process Lasso ownership; hardware baseline (advanced, off) | #20, #21, #53, #43 | none |
| **Graphics** | Per-GPU telemetry; refresh-rate lowering; limits; unsupported vendors shown as such | #23, #25, #26, #54, #174 | none |
| **Cooling** | Module switch → Sensors, Fans and controls, Curves, Custom sensors, Profiles and tiers | #119, #127, ADR 0015, [fan-pages.md](fan-pages.md) | none |
| *Insight* | | | |
| **Activity** | Tier changes, applied/restored/failed changes, observation-mode decisions, developer trace behind an advanced switch | #135, #36, #60, #49 | none |
| **Who controls what** | Resource → owner → PowerTamer state → reason | #136, ADR 0016 §6 | none |
| **Alerts** | Alert rules on measured state; delivery channels | #175, #176 | none |
| **Settings** (footer) | Language, appearance, start with Windows, tray and widgets, notifications, elevated component, updates, diagnostics, about, quit | #33, #56, #14, #170, #172, #173, #69, #24, #57, #49 | General |

Principles behind the tree:
- **Tiers first.** It is the product's core and the one place where the user sees what each tier
  does. Profiles are authored in Profiles; their binding to a tier is chosen in Tiers.
- **Home gives the answer, not the mechanism** (DESIGN.md Page Organization rule 7). Detailed
  signals move to Tiers ("why this tier") and Activity.
- **Every module has its own switch** at the top of its space (spec principle 9). A module that is
  off stays in the navigation and opens on its description. Unsupported hardware shows an
  unsupported state, not a missing item.
- **Telemetry lives where it is used**: tiles on Home, charts (#32) in the relevant space. No
  separate Telemetry page. Window-side sampling exists only while a page shows it
  ([ADR 0013](../adr/0013-collection-layer.md)).
- **Stable route IDs** (`home`, `tiers`, `monitors/<instance>`, `cooling/curves`...) so the tray,
  notifications, Why? and Activity entries can deep-link.
- The narrow drawer keeps the same tree (DESIGN.md: never a tab strip).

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

The exploratory profile depends on [ADR 0022](../adr/0022-mock-profiles.md), still proposed. Until
it is accepted, this brief can be reviewed as a document but not explored in the mock. Promotion
follows #190.

## Mapping from today

| Today | Becomes | Note |
|---|---|---|
| Status | Home | Most affected; its Pass 3 version is a reasonable first Home |
| Tiers | Tiers | Gains per-tier "what it does" rows once profiles exist |
| Keep awake | Keep awake | Unchanged; also a Home and tray quick action |
| General | Settings (footer) | Mostly a move |

## Open questions for the owner

1. Group names (FR: Automatisation / Matériel / Observation?), or no headings.
2. Tier bindings chosen in Tiers (proposed) or in Profiles.
3. Sensors: shared page under Hardware, or inside Cooling as in fan-pages.md.
4. Startup audit: child of Processes (proposed) or its own item.
5. Real-mode navigation with few spaces: headings from the start, or a flat list until a group
   has two integrated items.
6. Observation mode switch: Home, Activity or Settings.
7. Home: fixed layout first, or user-chosen tiles from the start.

## Document follow-ups

- ADR 0001's Context calls the window a settings window. The only decision needed is a minimal
  clarification that `powertamer-ui` is the shared, on-demand main interface. Its own small ADR.
- spec.md (Architecture table, principle 9) and DESIGN.md (title and Page Organization) use
  "settings window" wording; align after the above and once the owner accepts a tree.
