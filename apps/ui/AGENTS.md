# Agent instructions for the shared interface (`apps/ui`)

These rules add to the [repository AGENTS.md](../../AGENTS.md), which still applies in full. They
govern the shared Svelte interface, tray and other visual changes wherever their files live.
Code paths in backticks are relative to the repository root, except `src/...`, which is under
`apps/ui/`.

## Design sources and promotion

| Source | What it governs |
| --- | --- |
| Accepted ADRs, section contracts and [product specification](../../docs/spec.md) | ADRs and contracts govern consequential software architecture, authority, protocols, persistence, safety, and the meaning of observed, saved and applied state. The specification governs functional requirements within those constraints. |
| [Historical settings mockup](https://github.com/Aristotelesqc/PowerTamer/blob/13334361b5769ee983b7d8a525fc2ed69242f7b0/prototypes/settings-mockup/index.html) | Complementary UX evidence for product intent, information architecture, tasks and mental models. Evaluate its ideas against current needs. Hardware claims and obsolete behavior require independent evidence. |
| Pinned Microsoft references | The WinUI 3 Gallery revision, the local reference subset in `docs/references/winui3/`, and Windows Settings govern conventional control patterns and inform the visual language, interaction and accessibility of original components. They are not an exhaustive catalogue of permitted designs. |
| [DESIGN.md](../../DESIGN.md) and linked design briefs | Information architecture, navigation, page patterns, accepted UX interactions, owner decisions and tokens. Explore alternatives in the isolated shared Svelte mock within its accepted boundary. |

**Promotion cycle.** Promotion happens only on the owner's explicit order. The owner chooses
which exploratory design is promoted, which variant of it, and when. An agent never selects,
schedules or starts a promotion on its own initiative; it may point out that a design looks ready
and ask. A design does not need to be finished to be promoted: once the owner judges a module good
enough as a base, it is integrated into `dev` so the owner can dogfood it with real data and keep
iterating there. The cycle is: abstract, simulated design in the exploratory mock, then dogfooding
of the integrated module on `dev`, then UI iterations, either directly on the integrated view or
back in the mock when an alternative needs exploring. A promoted view shows only data from the
real capability. A partial page (fewer widgets, fewer controls) is acceptable; illustrative data
in the integrated view is not. Promotion to `main` keeps its own acceptance rules.

Keep Svelte and Tauri shared across modes. Work within the accepted mock and isolation boundaries
([ADR 0006](../../docs/adr/0006-contracts-protocol-mock.md#5-mock-core-boundary--contract-conformance-fixtures),
[ADR 0018](../../docs/adr/0018-isolated-mock-instance.md)). The core owns authorization,
persistence and system actions. Changes to accepted architectural invariants require a separate accepted ADR
before dependent work. Update the design reference and review evidence for ordinary owner-approved
UX changes, including control placement, labels and navigation. A decision to change the shared
window's architectural role is separate from approval of its navigation tree (#198).

## Creative design from first principles

Agents have an affirmative mandate to design original modules, components, visual
representations and interaction patterns. Start from the user's tasks, domain objects,
relationships, information hierarchy and available space. Imagine the best composition
even from a blank canvas, before deciding which existing components to reuse. The
[creative design principles in DESIGN.md](../../DESIGN.md#design-from-first-principles) govern
this work. The existing component library, historical mockup and Microsoft Gallery are
resources, not limits on the design space.

Use familiar WinUI controls for familiar interactions (buttons, switches, menus, ordinary
expanders and fields). Reuse existing components when they solve the problem well.
Create purpose-built components when the domain warrants them; a lack of an existing
PowerTamer or Microsoft equivalent is not a reason to reject a design. Do not invent
novelty for its own sake or force a specialized workspace into generic settings rows.
Preserve the visual language, tokens, accessibility, accepted interactions and ADR
constraints. Substantial changes to settled UX still require the owner's direction;
original proposals and exploration within the isolated mock are encouraged.

Review the whole composition for usefulness, visual quality, density, hierarchy,
discoverability and expressive fit to the domain, not only control-level parity or
geometry. Explore meaningful alternatives when they help resolve a design question,
using the existing shared UI and RenderRail as appropriate. No prescribed number of
alternatives, new review gate or prerequisite tooling project. The library should grow
from successful designs, not dictate them.

## Human-first workflows and product-wide integration

**Why this rule exists (2026-12-14, #279).** Even after UI and tray integration, opening
PowerTamer required PowerShell. Terminal-based tests bypassed the missing graphical entry point;
reviews by multiple vendors' model families missed it. Narrow coding slices were appropriate,
but coordinators failed to verify the whole journey. Preserve this rationale when condensing:
local correctness, green checks and cross-model agreement do not establish product usability.

- **Think as a desktop user.** Consider how a human discovers, enters, uses, leaves and returns
  to a feature through the normal product surfaces, without a shell, development scripts,
  source checkout or knowledge of internal commands. A feature that works only when launched
  or invoked through development tooling is not fully integrated into the graphical product.
  Intentional developer-only tools and explicitly documented CLI features are different.
- **Keep the whole product in view.** Coding delegates should stay within their assigned
  slices and flag missing prerequisites or user-facing entry points rather than silently
  expand scope. Coordinators own the cross-slice journeys and their sequencing: consider
  what a human can actually accomplish with the combined installed product, not merely which
  issues, contracts or pull requests are complete. At meaningful integration points, check
  the affected end-to-end workflows and identify missing links even when no existing ticket
  or test covers them. Track consequential gaps in the existing backlog and address them
  proportionately; do not turn every local review into a whole-product audit.
- **Exercise the actual interaction path.** User-facing workflows must be tested at the
  appropriate integration level, including the normal entry point, relevant controls,
  resulting visible state and return path. Prefer reproducible programmatic interactions:
  Playwright through the shared window's actual controls, Windows UI Automation, or native
  input simulation for the tray and other desktop surfaces. Check observable outcomes,
  not just successful API calls. Directly launching an executable or injecting a state
  may be valid test setup, but cannot establish that the bypassed user interaction works.
  Use graphical computer-use tools or direct visual inspection when they add necessary
  evidence; screenshot-driven interaction at every step is not required. Reuse and extend
  existing test tooling rather than introduce a parallel harness. Respect mock/conformance
  boundaries and all real-operation safety requirements.
- **Keep dogfooding seamless.** The owner should normally use the installed application and
  its ordinary update and interaction paths to discover and exercise changes. Automate the
  relevant repeatable journeys where practical; combine manual checks at meaningful
  integration milestones and when changed behavior warrants them. Do not require a full
  UX acceptance checklist, reinstall, manual capture campaign or owner intervention for
  every build or routine PR. Record missing evidence and material deferred validation
  under the existing review and promotion rules. A development shortcut must not become
  a prerequisite for ordinary human use.

## Visual review evidence

For each UI slice or pull request with a user-visible visual or interaction change, obtain and
publish representative native Windows rendering of the revision under review (Tauri/WebView2 for
the shared UI, the actual native surface for tray changes). Link captures from the pull request
and relevant UX issue. Match the evidence to the scope: a small control change needs the affected
states, not a survey of the entire application. Refresh evidence after material changes and before
asking the owner for UX acceptance. Follow [the screenshot branch convention](https://github.com/Aristotelesqc/PowerTamer/blob/ui-screenshots/README.md)
for `ui-screenshots/pr-<number>/<commit>/`, scenario and file names, checks report, and README index.
Keep the image branch separate from product branches.

An independent reviewer must exercise design judgment in addition to technical review. Evaluate
the affected composition, hierarchy, proportions, density, consistency, interaction quality and
fidelity to the approved design; a green CI or geometry contract cannot establish visual quality.
A material visual or ergonomic defect can justify withholding a merge recommendation even when
no explicit design rule or automated test fails. Explain the objection in terms of its effect on
the user or the design, not merely personal preference.

Direct inspection of the actual rendering is the primary evidence of appearance. Reviewers who
cannot access it must still evaluate the implementation (component structure, styles, states and
expected behavior) and may raise or sustain objections based on that analysis. Distinguish observed
defects from inferred ones and state confidence and evidence limitations. Do not claim to have
seen captures from their existence, test counts or another agent's report. Use the harness to
support judgment, not replace it.

Push every functional change used in a composed preview to reviewable product branches before
capturing acceptance evidence. Record the actual source or integration commit, the constituent
pushed pull request heads, and the commands needed to assemble and rebuild it. Identify composed
captures as such. Purely nonvisual changes are exempt. If native capture or direct review is blocked, record the
blocker and keep visual acceptance pending. A routine change may still enter `dev` after the
coordinator's explicit risk-based decision under the
[pull request rules](../../AGENTS.md#pull-requests), but not when the missing evidence leaves a
material concern unresolved. Do not represent inferred quality as verified rendering. Native
visual evidence and owner acceptance remain required for promotion of the affected UX to `main`.
See [DESIGN.md](../../DESIGN.md#visual-evidence) for representative cases and labeling.

## Settings window (`powertamer-ui`)

See [ADR 0001](../../docs/adr/0001-ui-stack.md). `powertamer-ui` is the shared main application
interface, not a settings-only window ([ADR 0023](../../docs/adr/0023-main-application-interface.md)).

- Mock profiles ([ADR 0022](../../docs/adr/0022-mock-profiles.md)): the conformance profile mirrors only
  integrated features through the shared pipe, contracts and fixtures. The exploratory profile
  adds unpromoted experiments through a local-only adapter that cannot supply snapshots, action
  descriptors or applied-state observations, and its evidence is UX review only, never
  conformance or integration evidence. Both are excluded from `stable`. Promote a feature by
  switching its view to the integrated path, not by copying it.

- Browser support: evergreen WebView2 on Windows 11 only. Features shipped in current Chromium
  are used without fallbacks or polyfills. Exception: `<input type="checkbox" switch>` is not in
  Chromium; build switches on `<input type="checkbox" role="switch">`.
- Before writing HTML, CSS or client-side JS, consult Modern Web Guidance
  (`npx -y modern-web-guidance@1.0.2 search "<query>"`, then `retrieve`). The version is pinned;
  raise it only in a pull request after reviewing the new release.
- No Tailwind, no CSS-in-JS, no third-party component library. Plain CSS on the project's tokens.
  Grow the in-house component library when the design warrants it.
- Local WinUI 3 reference (mandatory): `docs/references/winui3/` holds a pinned, read-only subset
  of Microsoft's WinUI 3 theme resources and MenuFlyout C++ sources (`microsoft-ui-xaml/`), `SettingsCard`/`SettingsExpander`
  XAML (`community-toolkit/`), and Windows 11 design guidance (`windows-design-docs/`). Before
  creating or modifying any `.pt-*` component or token, consult `DESIGN.md` and relevant files
  in `docs/references/winui3/`. Never invent values and attribute them to WinUI. For standard
  controls, derive their appearance and interaction from the matching references. For original
  components, use the shared tokens and applicable Fluent principles; design their anatomy,
  composition and data geometry for the task without requiring a matching XAML control.
  Semantic tokens are mapped from WinUI 3 theme resources (ADR 0002). Original components
  use the shared tokens and must not introduce undocumented values. Follow ADR 0002 for token
  ownership and documentation. Extract only needed reference values into `DESIGN.md` and
  `tokens.css`; never hand-edit `docs/references/winui3/`
  or copy XAML into app code (update only via `tools/sync-winui-ref.ps1` in a dedicated pull request).
- Visual and behavioural reference for conventional controls: Microsoft's
  [WinUI 3 Gallery](https://github.com/microsoft/WinUI-Gallery) at commit
  [`6da9e3a`](https://github.com/microsoft/WinUI-Gallery/tree/6da9e3ab57e4bdfd00082d47b151ac96b5d7ce9a)
  (MIT), also available as an app from the Microsoft Store. Compare standard controls with their
  applicable Gallery pages in light, dark and high contrast. For original domain-specific
  components, assess the actual rendered design against DESIGN.md, user needs and applicable
  reference patterns; there is no requirement for a matching Gallery page. Our components stay
  plain HTML and CSS. Move the pinned commit only in a pull request.
- No remote content in the window; keep the CSP strict.
- No `{@html}` in Svelte templates (Trusted Types, ADR 0001).

### CSS ([ADR 0002](../../docs/adr/0002-css-architecture.md))

- One owner per rule: `.pt-*` primitives in `src/styles/components/*.css`; no `<style>` in
  `src/components/*.svelte`; view `<style>` blocks are for local layout only and land in
  `@layer views`.
- A primitive with several reviewed versions (`.pt-<name>` for `v1`, `.pt-<name>-v<N>` after) has
  one stylesheet per version; the build manifest selects one through an alias imported by
  `index.css` ([ADR 0026](../../docs/adr/0026-component-version-selection.md)). Find versioned parts in
  tests through `data-ui-component` and `data-ui-slot`, not version classes.
- `src/styles/index.css` holds the only `@layer` statement and `src/styles/properties.css` holds
  every `@property`. Never write `@layer`, `@property` or `:global()` anywhere else.
- No raw color or magic number outside `tokens.css`: elsewhere, use its tokens (which carry the
  light/dark pairs). Never `color-mix(in oklch, …)`.
- A new or changed token is changed in `tokens.css` and `DESIGN.md` together.
- Flat class names (`.pt-<component>[-<part>]`), `data-variant`/`data-tone`/`data-size` for
  variants, native pseudo-classes, ARIA attributes and `:has()` for state. No BEM, no state classes.
- Utilities are exactly the six listed in ADR 0002. Adding one needs the owner's approval, a new
  ADR that supersedes that part of ADR 0002, and a `DESIGN.md` update.
- No `*` reset, ID selector, `!important` (except `.u-sr-only`), `outline: none`,
  `transition: all` or `scrollbar-width: thin`.
- Logical properties only (no `left`/`right`/`top`/`bottom` margins, paddings or borders), `rem`
  sizes, unitless `line-height`, `min-block-size` rather than a fixed `height` on text containers;
  never set `font-size` on `html` or `:root`.
- Every interactive control styles hover, active, disabled, `:focus-visible` (outline, 3:1
  contrast) and `forced-colors`, and puts spatial motion under
  `@media (prefers-reduced-motion: no-preference)`.
- Before pushing UI work, run the CSS lint, `svelte-check`, the architecture and token-sync checks
  and `design.md lint`.

## Build and test

The settings window (`powertamer-ui`) uses the root Node and Rust pins and the pnpm version in
`apps/ui/package.json`. Node 26 does not bundle Corepack. Install the pinned pnpm with
`npm install --global pnpm@10.28.0`. Run the checks from the repository root on Windows 11. In deep
worktrees, set `CARGO_TARGET_DIR` to a short writable absolute path outside the worktree before
running Cargo or Tauri commands. See [the UI README](README.md).

```sh
pnpm --dir apps/ui install --frozen-lockfile
pnpm --dir apps/ui run lint
pnpm --dir apps/ui run check
pnpm --dir apps/ui run check:architecture
pnpm --dir apps/ui run check:tokens
pnpm --dir apps/ui run lint:design
pnpm --dir apps/ui run test:frontend
cargo fmt --manifest-path apps/ui/src-tauri/Cargo.toml --check
cargo clippy --manifest-path apps/ui/src-tauri/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path apps/ui/src-tauri/Cargo.toml --locked
pnpm --dir apps/ui exec tauri build --no-bundle '--' --locked
```

Run `pnpm --dir apps/ui exec tauri dev` to open the window with Vite running locally.
