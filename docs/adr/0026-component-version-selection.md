# ADR 0026: Build-time selection of component versions

- Status: accepted
- Date: 2026-12-13
- Accepted: 2026-12-13
- Amends: [ADR 0002](0002-css-architecture.md#decision) (the "One owner per kind of rule" table, the
  rule that `src/styles/index.css` imports one file per primitive, and the primitive class naming
  in "Classes and state"), for primitives that have more than one reviewed version only
- Builds on: [ADR 0001](0001-ui-stack.md), [ADR 0002](0002-css-architecture.md),
  [ADR 0022](0022-mock-profiles.md)
- Issues: #202 (RenderRail), #253 (first versioned component)

## Context

RenderRail's first slice (#253) lets one component, the settings card, exist in two reviewed
versions: `v1`, the accepted WinUI-inspired row, and `v2`, a header with a separate action
footer. The goal is to compare real alternatives on identical examples and to adopt one by
changing a single reviewed line, without rewriting the pages that use the component.

ADR 0002 gives each primitive exactly one stylesheet and one import in `index.css`. A second
stylesheet for the same primitive, picked by the build, does not fit those rules. The owner
decided on 2026-12-13 to settle this now with a decision record instead of keeping the versions
in the development gallery only.

## Decision

### 1. What a version is

A component may have several **versions** (`v1`, `v2`, …) when a design alternative is
materially different in structure or composition. A version keeps the component's stable ID, its
typed props contract, its behavior and its accessibility guarantees. `v1` is the accepted
baseline and keeps the unversioned class names (`.pt-card`). A later version suffixes its classes
with its number (`.pt-card-v2`, `.pt-card-v2-footer`). A change inside one composition (a state,
tone or size) stays a `data-variant`, `data-tone` or `data-size`, as in ADR 0002; it is not a
version. Do not create a version for a trivial change: edit the existing one.

### 2. Files

- The public import stays `src/components/<Name>.svelte`, a thin facade over the selected
  version. Versions live in `src/components/<name>/v<N>.svelte` next to a shared
  `contract.ts` (typed props, snippets and events). No `<style>` block in any of them.
- `src/styles/components/<name>.css` is the `v1` stylesheet. A later version has
  `src/styles/components/<name>-v<N>.css`. Rules every version needs (for example an icon
  glyph rule that the pages feed to whichever version ships) live in one shared
  `<name>-<part>.css`.
- Every version root carries `data-ui-component="<id>"` and `data-ui-version="v<N>"`. Every part
  that a shared contract or test must find carries `data-ui-slot="<slot>"`, with the same slot
  names in every version.

### 3. Selection

`apps/ui/components.manifest.ts` lists the reviewed default version of each versioned component.
The Vite configuration resolves two aliases per component from it, `pt-selected-<name>` for the
Svelte version and `pt-selected-<name>-style` for its stylesheet. `src/styles/index.css` stays the
only entry point and the only place with the `@layer` statement: it imports the selected
stylesheet through the alias into the `components` layer. Changing the selection is a reviewed
edit of the manifest, after design review. It is not a user setting and not a runtime switch.

The same alias mechanism may select a stylesheet that is compiled out of `stable` under
[ADR 0022](0022-mock-profiles.md) §3 (exploratory-only primitives). The alias resolves to an empty
module in `stable` builds, and the stable bundle test checks its absence.

### 4. Exclusion and tests

- Every build contains exactly one version of each versioned component, both its script and its
  stylesheet. The unselected versions exist only in the development gallery and lab, which sit
  outside `src/`, import versions directly and load an alias for the unselected stylesheet. A
  test builds the application with the manifest selection and with each version forced in turn,
  and checks that the other versions' markup and CSS are absent.
- Geometry contracts and other tests locate the component through `data-ui-component` and
  `data-ui-slot`, never through version-specific classes. Before the manifest selects a new
  version, every applicable contract runs against it. Differences that are intended to vary by
  version are asserted per version.
- The ADR 0002 checks (stylelint, architecture check, token sync) apply to every version file
  unchanged.

### 5. Documentation

`DESIGN.md` describes the anatomy of every version that can be selected and says which one is
selected. A short guide per versioned component (stable ID, props, versions and their checks)
lives in `docs/design/components/<name>.md`. Keep a rejected or superseded version only while it
is under review; Git history keeps the accepted baselines.

When a later version is adopted and the earlier one is removed, the adopted version keeps its
`-v<N>` classes, file names and `data-ui-version`; it is not renamed to the unversioned names. The
next alternative takes the next free number.

## Not decided here

Switching a version at runtime, including a comparison in the exploratory window, is a different
decision. It would need verified admission and connection-generation checks under
[ADR 0022](0022-mock-profiles.md) §3, and a compile-time flag alone does not authorize it. Use a
separate ADR when that is needed.

## Rejected

- **Versions only in the gallery, one implementation in the application.** It conforms to ADR 0002
  without change, but adopting a version means moving files and imports, and the contracts run on
  the real application build only after that move. The owner chose the manifest so that adoption is
  one reviewed line.
- **One component with a `version` prop that renders both compositions.** The unselected
  composition would ship in every build.
- **Versions as `data-variant` of one stylesheet.** `data-variant` is for a state or a small
  variation inside one composition, not for a different structure.

## Consequences

- Wording is aligned with this acceptance: a dated amendment note in ADR 0002, the index, the
  decisions digest, the CSS rule in [AGENTS.md](../../apps/ui/AGENTS.md#css-adr-0002) and the Components
  introduction in [DESIGN.md](../../DESIGN.md#components).
- #253 implements this decision for the settings card. Its PR text refers to this ADR instead of
  "no decision change".
- A second versioned component needs no new decision, only a manifest entry and the files above.

## Claims to verify at implementation

- The stable bundle test passes for the manifest selection and for each forced version.
- All geometry contracts pass with `v1` selected and with the manifest set to `v2`.
- The selected-build test and the full applicable host geometry tests are distinct checks;
  passing one does not replace the other. Contracts locate parts through `data-ui-component`,
  `data-ui-version` and `data-ui-slot`, never through version-specific class names.
- The CSS architecture check accepts the `-v<N>` class names and the per-version stylesheets.
