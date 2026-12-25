# RenderRail: vision and development direction

**Status:** long-term product vision and development direction recorded at the owner's request. The [workflow needs](#why-this-infrastructure-is-needed-design-work-in-an-agentic-development-loop) motivate the target capabilities; technical proposals remain open to review. This is not an ADR, a release gate, a claim of implementation, or a blocking dependency for #198. The [parent workstream](https://github.com/Aristotelesqc/PowerTamer/issues/202) is the live issue tracker. [README.md](README.md) maps the current tooling and [DESIGN.md](DESIGN.md) defines the initial, scoped tooling design direction. Accepted ADRs and product contracts govern all implementation.

**Provenance:** migrated by ChatGPT at the owner's request from the body of #202 (2026-12-12T18:15:27Z), following the documentation audit discussed on #202 and reviewed in [PR #259](https://github.com/Aristotelesqc/PowerTamer/pull/259), including [Claude's governance review](https://github.com/Aristotelesqc/PowerTamer/pull/259#pullrequestreview-6314737441) and [Gemini's architectural review](https://github.com/Aristotelesqc/PowerTamer/pull/259#pullrequestreview-6314756988). All six Mermaid diagrams, text mockups, operation examples, schemas, constraints, design principles and future slices are preserved. Historical first-slice planning is explicitly labeled; the live status, sub-issues and parent acceptance belong to #202. Implementation baseline: [`feedc7ff`](https://github.com/Aristotelesqc/PowerTamer/tree/feedc7ff4f743cd1a098177daebd60129638ebb4). The owner-approved triage in [the parent comment](https://github.com/Aristotelesqc/PowerTamer/issues/202#issuecomment-7641744211) remains in force: build useful slices from real host needs; no standalone framework or native scenario expansion without a concrete need. Later owner discussions extended the long-term direction, not the current release or implementation scope.

## Owner decisions and scope of proposals

The following are explicit owner directions recorded from the discussions and the linked triage. They do not amend accepted ADRs or approve particular implementations. The remainder of this document is ChatGPT's record and elaboration of those discussions, including candidate interfaces, examples, architecture hypotheses, sequencing and design suggestions. Those details remain open to critical review, feasibility evidence and the normal decision process.

- The [2026-12-12 owner-authorized triage](https://github.com/Aristotelesqc/PowerTamer/issues/202#issuecomment-7641744211) remains in force: keep the workstream open, use the existing harness on product work, and avoid premature framework extraction or native scenario infrastructure expansion. Confirmed by the owner on 2026-12-13: keep the existing harness and evolve it step by step toward the RenderRail vision.
- 2026-12-12: the harness is named **RenderRail**. Develop it inside PowerTamer for now, as repository-native, bottom-up, LLM-first design infrastructure that evolves with the real project. No extraction or migration is authorized. A `RenderRail` repository exists on the owner's account with only a basic README: it holds no code, issues or documentation and is not an extraction decision. Confirmed by the owner on 2026-12-13.
- 2026-12-12: the owner wants visual exploration on actual components, including a reversible sandbox, named and annotated versions, tags, and agent access to the same capabilities. The detailed operations and storage/transport designs below are proposals, not settled implementation decisions. Confirmed as a direction by the owner on 2026-12-13.
- 2026-12-12: the harness must have its own visual identity and its own DESIGN.md in the harness directory, distinct from the host's design authority. Reuse the host-compatible stack to avoid multiplying dependencies. 2026-12-13: **Material 3 is the chosen visual direction** for the harness's own interface: minimalist, elegant and sober, adapted to large PC screens and desktop only, never mobile-first. Standard motion, without excess ornament. This is not an approved Material component library, and the concrete palette, typography and components remain to be defined in reviewed slices. The harness tokens stay sealed from the host's tokens in both directions.
- 2026-12-12: preserve the findings of the architectural discussions, diagrams and rationale in versioned documentation; study Vision-as-a-Tool in the independent research issue #258. Confirmed by the owner on 2026-12-13.
- 2026-12-21: **one web code base, several hosts.** RenderRail stays web-based and platform-agnostic, and must support the host application's native rendering 1:1 ([decision on #202](https://github.com/Aristotelesqc/PowerTamer/issues/202#issuecomment-7928742617)). The hosts are: a published **browser preview** for quick looks, marked as such ([#455](https://github.com/Aristotelesqc/PowerTamer/issues/455)); a **cloud Linux** host so cloud agents can run almost the whole interface without Windows, with a measured Linux/Windows gap, fonts first ([#457](https://github.com/Aristotelesqc/PowerTamer/issues/457)); and the same overlay loaded in the application's own webview in a development build, which is the **1:1 reference** ([#333](https://github.com/Aristotelesqc/PowerTamer/issues/333)). Each platform declares its webview and rendering parameters (WebView2 today; nothing is coded for macOS or Linux desktops yet). The final judgement of the application stays in its native environment. What is not HTML, such as the tray menu drawn by Windows (ADR 0024), stays verified by native captures.

## Need and recorded direction

**RenderRail** is the name of PowerTamer's evolving graphical development harness, a durable UI development and verification infrastructure that grows alongside the interface, including the functional spaces proposed in #198. The owner wants to consolidate the existing component library using proven versioning patterns, add a graphical inspection harness inspired by prior internal experiments, and keep the harness project-agnostic enough that it could eventually become its own repository.

The immediate motivation is concrete: during native review of #197, controls and card layouts moved when their state or selected option changed (#199, #200). Repeated visual reviews, screenshots and page-specific CSS corrections are expensive for humans and agents. We want component-level contracts, reproducible scenarios and objective diagnostics that let agents locate and verify layout defects with less trial and error. Geometry tests catch known anomalies; a graphical harness helps discover unknown ones. Both are wanted.

This is deliberate preventive investment in tooling, not purely reactive tooling built after a problem recurs, but delivered in thin, useful slices. It is a workstream, not an accepted architectural decision or a dependency approval. #199 and #200 stay independently actionable.

## Why this infrastructure is needed: design work in an agentic development loop

RenderRail's product problem is broader than detecting layout defects. **The owner wants to shorten and improve the visual design loop itself, for both humans and coding agents.** A geometry harness answers whether an existing implementation satisfies measured invariants. It does not, by itself, let either party develop, communicate, compare and retain an alternative design before investing in its implementation. That is the reason for the expanded vision, not an attempt to turn a regression-test tool into an arbitrary collection of features.

The owner has encountered the costs of iterative graphical work and of communicating visual intent to coding agents in actual application development. The problem is that the owner can see a desired change more easily than describe it exhaustively in text, while an agent can modify code more easily than it can establish that its visual interpretation matches the owner's intention. A screenshot of the current state is useful but does not express a proposed change, its target identity, what should remain unchanged, or the reason a particular alternative was rejected. Even when an agent has browser automation and can see screenshots, it must reconstruct this context and often implement a hypothesis before it can evaluate its appearance. Repeated prompt/code/render/review cycles consume human attention, review time, build effort and model context. These costs motivate the work; their magnitude and any savings from RenderRail remain to be measured.

### The gap in the current workflow

PowerTamer provides concrete starting points. The native review of #197 and the subsequent ToggleSwitch and SettingsCard stability issues (#199 and #200) show the value of actual rendered geometry over visual guesswork. The correction in #213 reserves space to prevent movement from validation feedback, but the issue explicitly identifies a visual trade-off: the reserved space can become substantial in French at enlarged text size. Deterministic stability checks alone do not choose the most appropriate composition. The owner wants to compare and direct such choices in context, not merely inspect the implementation after each attempt. The draft component-version experiment #253 is another example of the need to retain and compare genuine alternatives; it is not evidence that the full future workflow is already implemented.

The table distinguishes documented project evidence from owner-expressed workflow needs and candidate solutions. An example of a proposed workflow is not a claim that the proposed tool has been built or that its benefit has been measured.

| Pillar | Need and practical reason | What RenderRail is intended to change |
| --- | --- | --- |
| 4. Versioned components | A new visual proposal for a component should not overwrite the accepted one. The owner needs to compare genuine alternatives on identical examples and return to the accepted version; #253 is the first experiment. | Keep selectable implementations behind one component identity, compared in the gallery and the exploratory render, with only the reviewed default shipped in stable builds. |
| 5. Workbench and overlays | A component preview is not the whole application. During integrated UI review, the owner needs to inspect the actual page, including the surrounding composition, grids, spacing, provenance and component identity, and then return to an unobstructed product view. The initial geometry issues and existing gallery/inspector establish the usefulness of these observations. | Make the existing instrumentation accessible in context, with independently switchable overlays and a detachable or collapsible chrome. The human should not need to run a separate script or ask an agent to identify every visible element. The actual viewport must remain representative. |
| 6. Reversible WYSIWYG sandbox | Text such as "move this", "make this narrower" or "give that region more space" is often less precise than demonstrating the intended composition. A static capture records what is, not what the owner wants to try. Agents face the same problem when comparing unimplemented layout hypotheses. The owner explicitly requested temporary movement and resizing on the actual rendered interface. | Let a human or agent try, inspect and undo presentation changes without editing production source or opening a PR for every idea. Direct manipulation is a meaningful way to express intent, even when an illustrative pixel offset is not the correct eventual implementation. Begin with useful bounded operations and expand their expressiveness as needed. |
| 7. Named history, tags and annotations | Design exploration is rarely linear. A promising alternative can contain an element worth keeping and another worth rejecting. In a multi-agent workflow, relying on conversation history or successive screenshots alone makes it difficult for the next participant to recover these distinctions or return to a prior alternative. The owner explicitly requested named versions, annotations and reversible exploration history. | Preserve alternatives as named, inspectable and comparable intent snapshots, with element-level comments and positive/negative decisions. Retain the owner's selected intent independently of Git implementation history. |
| 8. Shared operations for humans and agents | An exclusively graphical tool would make agents depend on GUI automation and screenshots; an exclusively command-line tool would make the owner depend on an agent even for simple visual experiments. The owner wants agents themselves to inspect and manipulate the renderer, compare ideas and obtain evidence before writing the production implementation. | Build one operation model with first-class human and programmatic access. A local CLI and, if useful, an MCP adapter are ways to expose it, not ends in themselves. Agents can exercise design judgment using the same observations and experiments as the owner. |
| 9. Portable handoff | A marked-up screenshot can communicate appearance, but a new agent also needs the exact baseline, target, relevant component version, fixture, proposed modifications, what to retain and what to reconsider. Reconstructing this from long conversations creates unnecessary ambiguity. | Hand off a compact, reproducible design-intent artifact containing structured changes, visual evidence, annotations and provenance. Let the implementing agent choose clean source changes that preserve the intent rather than mechanically reproduce disposable overrides. |
| 10. Reusable infrastructure | The need to inspect a render, explore alternatives, communicate intent and verify the final implementation arises from graphical software development, not PowerTamer's power-management domain. The owner wants future projects to inherit useful tooling rather than repeatedly rebuild it. | Prove the abstractions through real PowerTamer work, keep host dependencies explicit and retain the option of extraction. Reuse is a design constraint from the start, not authorization to build a standalone platform now. |

### One illustrative end-to-end design task

Consider the documented #213 trade-off as an example, not a report of a completed RenderRail experiment or a prescription for changing the Tiers editor. The owner could open the actual page with its French, enlarged-text and validation scenarios, use the workbench to inspect the reserved space, and temporarily compare a more compact arrangement with the existing one. They could name the alternatives, tag the parts that should stay and annotate the intended behavior when an error appears. An agent could restore those alternatives, inspect the actual rendering across widths, check whether stable geometry and accessibility are preserved, propose a third alternative if warranted and return the comparison. Once a direction is selected, the implementing agent would make clean component/layout changes and rebuild without overrides. Native review and deterministic contracts would evaluate the actual implementation.

The same sequence applies to a new page or dashboard when there is no defect to fix: explore a composition, compare real alternatives, communicate the preferred intent and verify the eventual implementation. RenderRail should improve creative design as well as defect diagnosis. A temporary experiment is deliberately cheaper to discard than an implementation. Its value is not conditional on being a valid production layout or on every experiment having an existing bug ticket.

### Product intent, evidence and implementation order

The owner has explicitly chosen this direction; the detailed technical mechanisms remain open to review. Do not confuse a future capability with an implementation claim, or treat a proposed solution as an accepted ADR. Equally, the absence of an issue documenting a prior occurrence of every workflow problem is not evidence that the need does not exist. A vision may address anticipated needs, especially when they follow directly from the owner's described development and collaboration workflow. Bottom-up means grounding abstractions in the real host and improving the tools through use, not limiting product design to remediation of already filed bugs.

The right question for a slice is whether it delivers a useful part of this loop at reasonable cost, preserves the existing architectural boundaries, and can be exercised in real work. Evaluate benefits, limitations and priorities using representative tasks; do not assert a quantified scope mismatch, productivity improvement or token saving without evidence. An agent should challenge concrete proposals, propose simpler alternatives and report genuine feasibility concerns. It should not silently reduce the agreed product intent to the currently implemented regression harness. Keep product work independent, use existing tools where sufficient, and develop useful new capabilities incrementally. This reconciles the owner's preventive investment in tooling with the owner-approved triage and normal review process.

## Founding principles: native design infrastructure for agentic software development

> **Recorded by ChatGPT from discussions with the owner on 2026-12-12.** Details are proposals unless explicitly recorded under [Owner decisions and scope of proposals](#owner-decisions-and-scope-of-proposals). The harness is a software abstraction and design layer integrated into the host project's own repository and development lifecycle. It is not a separate design application into which the project is imported. Even if the reusable tooling is eventually extracted into a separately maintained package or repository, each host should consume it as native development infrastructure.

The direction is **bottom-up, repository-native, LLM-first and design-in-the-loop**.

| Principle | Practical consequence |
| --- | --- |
| Bottom-up | Build the harness alongside the application, from observed design, engineering and coordination needs. Dogfood each useful slice before generalizing it. Extract proven abstractions rather than imposing a predetermined design platform on the host. |
| Repository-native | The actual components, tokens, contracts, fixtures, responsive behavior, runtime and source revision are the reference. The design layer lives in synergy with the host's architecture and workflow, not in a parallel visual document that must be synchronized with the application. |
| LLM-first, human-friendly | Design semantic identities, inspectable state, structured commands, reproducible results and portable intent artifacts from the beginning. Humans and agents are first-class users of the same operations; the graphical workbench is a rich human interface to that model, not a prerequisite that agents must automate through pixels. |
| Design-in-the-loop | Explore the real renderer, record the intent, implement clean source changes, rebuild, measure, review and retain the accepted reference. The design layer evolves with the product, its tests and its engineering constraints. |

### Why the direction is different

Many established design workflows start with an independent design document and later connect it to implementation through component mappings, plugins, code export, or agent integrations. Those approaches can be useful, but they may require maintaining two representations and translating between them. Here the starting point is the application's own rendering and its real engineering constraints. Agent access is a founding property of the operation model, not an integration retrofitted to a graphical editor. This is a design direction, not a claim that no existing tool supports any of these capabilities.

The idea emerged from concrete PowerTamer work: controls shifting during state changes motivated geometry contracts; repeated CSS corrections motivated shared components; design alternatives motivated versioned implementations; reproduction difficulties motivated named scenarios; agent review and coordination motivated structured diagnostics; communicating visual intent motivated interactive inspection, the sandbox, annotations and named explorations. Some of those capabilities are already being built and others remain proposed. Let actual usage determine their next boundaries.

<!-- mermaid-render:start -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../../docs/.mermaid/d021fd191b99-dark.svg">
  <img alt="Conventional separate-environment workflow compared with the design layer inside the host repository" src="../../../docs/.mermaid/d021fd191b99-light.svg">
</picture>

<details>
<summary>Mermaid source</summary>

```mermaid
flowchart TD
    accTitle: Conventional separate-environment workflow compared with the design layer inside the host repository
    subgraph External["Conventional separate-environment workflow (illustrative)"]
        D["Design document / prototype"] <-->|"mapping, handoff, synchronization"| I["Application implementation"]
        X["Agent integration"] --> D
        X --> I
    end
    subgraph Native["Host project repository and development environment"]
        H["Human workbench"] <--> O["Shared semantic operations"]
        A["LLM / CLI / optional MCP"] <--> O
        O <--> W["Native design layer: catalogue, contracts, sandbox, history"]
        W <--> R["Actual application renderer and components"]
        R <--> B["Application contracts and authorized adapters"]
        W --> E["Reproducible intent and review evidence"]
        E --> Q["Implementation PRs, CI and owner review"]
        Q --> R
    end
```

</details>

<!-- mermaid-render:end -->

The design layer is analogous to test infrastructure in the sense that it belongs to the project, executes against its implementation, and grows with it. It does not replace design judgment with assertions, and a sandbox render does not become production code or acceptance evidence by itself.

### Organizational integration is part of the design

This is infrastructure shaped by actual multi-agent development, not just a visual editor with an automation endpoint. It should preserve context across concurrent work, independent reviews, accepted design decisions, source revisions and CI runs:

- Git remains the history of implementation; named exploration artifacts preserve the history of design intent. Link them through exact revisions and, where useful, issue/PR references, without making every brainstorm a Git commit or every experiment a new issue.
- Keep the owner's retained/rejected alternatives and element-level positive and negative annotations discoverable to subsequent agents. An agent may propose competing experiments without overwriting the owner's exploration. A retained intent remains distinct from approval of its eventual implementation.
- The same component definitions, scenario metadata, inspection results and evidence are available to the human workbench and agent tools. Prefer semantic, typed, local operations over agents reconstructing context from screenshots alone or automating the GUI.
- The harness supports existing governance: architecture decisions, independent critical review, reproducible native captures, CI, integration and explicit owner acceptance. It does not acquire merge authority, replace the coordinator, silently mutate accepted design decisions, or create a competing issue tracker. Export evidence and intent for the existing workflow.
- Keep evidence and authority separate: sandbox modifications are temporary; a mock scenario cannot authorize real system effects; an accepted graphical intention cannot bypass component, accessibility, isolation or release requirements.

### Independent visual identity, shared host stack

**RenderRail** is the name of the graphical development harness and design-in-the-loop infrastructure. The name refers to the actual 2D application rendering and to the guardrails that support human and agent iteration. Use RenderRail in documentation and user-facing tooling; use a conventional lowercase identifier such as `renderrail` where a technical namespace is needed. Naming alone does not require renaming or relocating existing files during the current implementation round.

RenderRail has its own visual language. It is an application-agnostic development layer around the host's real viewport, not a collection of controls that must inherit the inspected application's design system. The owner should find familiar tooling across hosts, while each host keeps its own visual identity.

Material 3 is the owner's chosen visual reference (2026-12-13) for RenderRail's chrome, inspector, history, gallery controls, sandbox controls and diagnostics. Adapt its semantic colors, typography, state treatments, shapes and interaction principles to dense desktop development tooling. Prefer readable, compact surfaces and restrained accent colors; keep it minimalist, elegant and sober, with standard motion and no excess ornament. Design for large PC screens only: do not reproduce mobile spacing, prominent rounded surfaces or large controls. The inspected application remains the visual focus. This is the direction for the harness's own design work, reviewed by the owner slice by slice. It is not a requirement for the host and not an approval of a Material component package. The harness tokens and the host's tokens must not leak into each other in either direction.

| Concern | Host application (PowerTamer example) | RenderRail |
| --- | --- | --- |
| Design authority | Root `DESIGN.md`, Fluent/WinUI and applicable host decisions | Dedicated `DESIGN.md` at the harness root, independent visual conventions |
| Components and tokens | Actual host components, tokens and design contracts | Tooling primitives, namespaced tokens and styles; no dependency on host-specific design choices |
| Theme and appearance | Host theme, locale, scale and rendering conditions | Independently controllable tooling theme; clear/dark/system where appropriate, without altering the inspected viewport |
| Runtime and framework | Svelte 5, TypeScript, CSS, Vite build tooling and Tauri/WebView2 in PowerTamer | Reuse the compatible host stack and existing dependencies; no second frontend framework or runtime merely to implement the workbench |
| Validation | Host-specific geometric, interaction, accessibility and design rules | Common inspection/validation engine, plus RenderRail's own tooling contracts |

The harness must be able to inspect a Fluent, Material or entirely custom application without imposing its own tokens, styles or conventions on that application. The rules displayed or evaluated for an inspected component come from the host's declared contracts; the rules governing the inspector itself come from RenderRail.

#### Separate design authority

Create a dedicated `DESIGN.md` **inside the harness directory** when developing its own workbench UI. It should travel with the tooling if extracted in the future. The root application design reference continues to govern the inspected product. Update the root agent instructions to clearly identify the applicable design document by scope, including the distinction between the harness chrome/overlays and the host content shown within the viewport. Shared architectural, security, localization and review rules remain in force.

The RenderRail design document should define its own visual foundations, namespaced tokens, typography, iconography, spacing, density, tooling components, panel and toolbar patterns, interaction and focus conventions, inspection/selection/manipulation affordances, annotations, diagnostic and overlay semantics, accessibility, reduced motion, theme behavior, and isolation from host styles. Define actual rules progressively as the workbench matures; do not create an exhaustive speculative design system upfront. Examples in the gallery must still faithfully render the host's actual components and tokens, not restyle those components to match RenderRail.

Illustrative ownership boundaries (not a mandated directory migration):

```text
Host repository/
  AGENTS.md                  # scope and shared engineering rules
  DESIGN.md                  # application design authority
  apps/ui/                   # actual host interface
  <existing harness root>/   # RenderRail
    README.md
    DESIGN.md                # RenderRail design authority
    core/                    # generic contracts and operations
    adapters/                # host and renderer integrations
    workbench/               # tooling UI
    components/              # tooling primitives
    tokens/                  # tooling visual foundations
    sandbox/
    history/
    tests/
```

<!-- mermaid-render:start -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../../docs/.mermaid/7b5451bf6806-dark.svg">
  <img alt="RenderRail core, host adapters, workbench and the two separate DESIGN.md files" src="../../../docs/.mermaid/7b5451bf6806-light.svg">
</picture>

<details>
<summary>Mermaid source</summary>

```mermaid
flowchart TD
    accTitle: RenderRail core, host adapters, workbench and the two separate DESIGN.md files
    O["Shared RenderRail operations"] --> K["Framework-independent core"]
    K --> A["Host/render adapters"]
    K --> W["RenderRail workbench: host-compatible stack"]
    A --> R["Actual host renderer and components"]
    W --> HD["RenderRail DESIGN.md: own tooling tokens and rules"]
    R --> PD["Host DESIGN.md: own product tokens and rules"]
    A --> V["Geometry and contract evidence"]
    V --> W
    W -. "self-inspection and tooling contracts" .-> V
```

</details>

<!-- mermaid-render:end -->

#### Technical reuse and visual isolation

- Keep generic operations, schemas, geometry and diagnostic logic independent of a particular UI framework. Implement the workbench in the host's existing compatible stack; reuse current build tools, runtime, utilities and suitable dependencies. For PowerTamer this means Svelte 5, TypeScript and CSS in the existing Tauri/WebView2 environment, with the existing browser and native harness paths. Do not introduce React, Lit, another styling framework, another renderer or a full Material UI kit merely to reproduce a visual language. New dependencies require demonstrated need and the existing review process.
- A future reusable distribution can keep a proven framework-specific workbench adapter and an independent core. Add another framework or runtime adapter only when actual host usage justifies it. Reusing a compatible stack does not mean the generic core imports the host's application code.
- Keep the tooling's styles, tokens, font choices, resets and theme state isolated from the host viewport. Prevent cascade, global selectors, custom-property inheritance, event interception and focus changes from unintentionally affecting the inspected render. Equally, host styling must not destabilize the tooling. Select appropriate isolation mechanisms based on real rendering constraints and prove them rather than assuming a namespace alone is sufficient.
- Verify unchanged host geometry, appearance, theme, responsive breakpoints and interaction behavior when the workbench or overlays are shown, hidden or themed independently, except during explicit sandbox manipulation. Diagnostic marks must not silently affect the layout under inspection. Maintain clean evidence captures and all existing mock admission and production exclusion requirements.
- **Dogfood RenderRail itself:** apply the same geometry contracts, representative interaction states, inspection and regression workflows to its own chrome and reusable tooling components. This should not require recursively embedding an inspector inside itself; use the existing measurement engine and isolated tooling fixtures or a suitable inspection target.
- Use the existing harness as the starting point. Introduce its separate design reference and tooling styles as practical UI work requires them, not through a wholesale rewrite, duplicated dependency tree or premature extraction. The current UI workstream remains independent.

### Portability without losing native integration

An eventual standalone repository is a distribution and maintenance boundary, not a separate design environment. A reusable core and narrow adapters should make the tooling straightforward to embed in a new project from its first component, while that project owns its design vocabulary, actual components, contracts, fixtures and acceptance process. Allow project-specific extensions to grow from real needs. Interoperability with other development infrastructure should follow small documented interfaces, explicit ownership and portable schemas where justified; no external integration or particular dependency is required now.

Do not use this philosophy to justify speculative platform work. Continue building PowerTamer and its design layer together. Extract only after the reusable boundaries have been proven in concrete hosts. Keep the current implementation round and #198 independent of the long-term roadmap below.

## Historical first-slice plan and progressive direction

The table below records the original first-slice plan, not the current implementation status. The first slice (#205) has been completed; see [README.md](README.md) for the implemented baseline and #202 for live tracking.

| Track | Original first slice (#205) | Progressive direction |
| --- | --- | --- |
| Component library | Consolidate the components involved in #199 and #200 | Extend contracts to new components |
| Geometry tests | Pure geometry/report core + thin Playwright/CDP adapter | Catalogue of reusable invariants |
| Graphical harness | Minimal diagnostic overlay | Advanced inspection and instrumentation |
| Gallery | Reuse `PrimitivePreview.svelte` | Time-boxed Histoire comparison; enrich the gallery as needed |
| Agnosticism | Separation of concerns; no domain dependency in generic code | Extraction and validation in other projects |
| Agent tooling | Structured failure reports | Dedicated CLI, MCP, annotations |
| Architecture | Respect existing ADRs | New ADR only if a real architecture decision warrants it |

Original progression (the first step is delivered): **minimal harness** (#205) → **continuous dogfooding** while #198 is built, each new page enriching the library, scenarios and contracts from real needs → **maturation** (gallery, advanced inspection, automation, agent integrations, cross-project reuse) → possibly a **separate repository**, once boundaries and interfaces are proven.

Agnosticism is a design constraint, not a framework to build now: a function that measures an element's displacement takes an element and measurement parameters; it has no reason to know PowerTamer's tiers, components or tokens. Keeping that separation from the start costs almost nothing; untangling it later is expensive.

## Vision: three complementary pillars

### 1. Consolidate PowerTamer's existing component library

- Preserve a single production source of truth: foundations/design tokens → primitives → composite components → application pages.
- Evolve the existing plain HTML/CSS/Svelte components rather than creating a second component library, introducing an external production UI kit, or maintaining duplicated mock markup.
- Define the public API, supported variants, interactive states, composition rules, accessibility and layout guarantees of each component. Pages should own local composition, not override the internals of primitives.
- Examples: SettingsCard, SettingsExpander, SettingRow, RadioGroup, ToggleSwitch, Select, NumberInput; later shared page patterns, telemetry cards, tables, widgets and editors as the product requires.
- Respect DESIGN.md, ADR 0002 and the pinned WinUI 3 Gallery/resources. Maintain the existing token and CSS ownership checks; do not invent a parallel design-token system.
- Contracts distinguish intended responsive reflow, text growth and animation from unintended shifts. For example, a toggle's switch track should not move merely because its translated On/Off label changes length; a select should not change a card's inset because a different option is selected. These are candidate reproductions, not proven root causes.
- Cover English/French, long labels, keyboard/focus states, busy/disabled/checked/hover/pressed, light/dark and forced-colors, reduced motion, OS text scale and representative container widths.

### 2. Build a project-agnostic graphical development harness

PowerTamer is the first host and dogfooding environment, not the architectural limit. Keep the harness in this repository, with explicit internal package/module boundaries and no dependency from its generic core on PowerTamer application code, domain types or tokens. Extract it only when mature and exercised against a second concrete host. Do not move implementation work out of PowerTamer, publish packages, or implement speculative React/Vue/native-renderer support now. Extraction remains an explicit future owner decision.

Proposed boundaries (a direction, to be refined by use; an ADR only if a real architecture decision appears):

| Layer | Responsibility |
| --- | --- |
| Generic core | Geometry, assertions/invariants, measurement and diagnostic schemas, scenario execution abstractions, report generation; no PowerTamer, Svelte, Tauri or Vite dependency |
| DOM/CSS instrumentation and adapters | Measurements, computed styles, bounds, layout/interaction observation, overlay rendering; browser/WebView2/CDP and automation adapters where appropriate |
| Framework/tool adapters | Svelte component identity and source mappings, Histoire or another gallery, Playwright, optional MCP/CLI integration; replaceable integrations |
| PowerTamer host | Actual Svelte components, tokens, configurable spacing grid (4 px where specified by DESIGN.md), WinUI rules, fixtures, exploratory/conformance profiles, hardware scenarios, application-specific contracts and evidence workflow |

A DOM-oriented first implementation is sufficient. Framework-agnostic does not imply renderer-agnostic support for every future graphics engine; preserve interfaces without inventing abstractions for untested hosts. A small, separate test fixture with no PowerTamer imports can prove the dependency direction now.

The native runtime is **Rust/Tauri 2 + WebView2**, with Svelte 5 and TypeScript. Vite 8 is the frontend build/dev tool, not the runtime or a requirement of the generic core. Support two complementary environments:
- Isolated browser/fixture/gallery execution for rapid, deterministic component work.
- The real Windows Tauri/WebView2 window using the isolated mock core for native validation and interactive inspection (DPI, text scaling, window sizes/decorations, transparency, OS themes, native composition, IPC integration and runtime differences).

The same real Svelte components and compatible contracts must underpin both paths. Browser-only evidence cannot substitute for required native visual acceptance. Preserve conformance/exploratory distinctions from accepted ADR 0022; speculative mock states are not evidence of real capabilities.

### 3. Geometry, visual regression and agent-facing observability

The harness should support a GUI for humans, a deterministic CLI/CI path and, if the feasibility study demonstrates value, a thin MCP interface to the same measurement/diagnostic model. Do not build three separate implementations.

Long-term capabilities, prioritized by actual use:
- Component gallery: discover components, variants, states, property matrices and composition examples; exercise widths, themes, text scales and locales with real components.
- Design-token and layout lab: effective tokens, configurable grids/spacing, alignment rulers, box model (margin/border/padding/content), flex/grid and container-query breakpoints, overflow and sizing constraints; distinguish computed values from reliably traced token provenance.
- In-app overlays: selectable component boundaries, semantic identity and source location where available, hit regions and keyboard focus order, before/after bounds and layout shifts. Enable/disable without changing the layout under test or intercepting normal input except explicit inspection mode. Instrumentation must not become the source of measured shifts.
- Scenario lab: deterministic fixtures for normal/error/unsupported/busy states, differing hardware and topology, tier transitions, conflicting ownership (e.g. Process Lasso), disconnect/reconnect, narrow windows, long translations. No real hardware mutation is required.
- Regression lab: geometric assertions independent of pixel comparisons; accessibility checks; visual baselines/diffs with reviewed updates, stable animation/font/viewport setup and provenance. Measure deliberate transitions at defined settled states, not arbitrary frames; the Layout Instability API is supplemental and does not replace explicit before/after bounding rectangles (including user-input-triggered shifts).
- Structured agent diagnostics: stable component/scenario identifiers, invariant ID, expected/observed values and units, bounds before/after, displacement, tolerance, viewport/scale/theme/locale, source attribution when verified, reproduction command, revision and links to optional evidence. Distinguish measured facts from inferred causes; report missing instrumentation as unavailable, not a guessed answer. Prefer concise machine-readable output with opt-in detailed traces and screenshots.
- Optional visual annotations that can be exported to agents (selected element, component, annotation, repro state and screenshot reference). Avoid dependence on a particular AI provider, agent host or proprietary workflow.

Illustrative contract (not a mandated API):
```ts
defineComponentContract({
  component: "ToggleSwitch",
  invariants: [
    stablePosition({ target: "track", across: ["checked", "unchecked"] }),
    stableDimensions({ target: "track" }),
    noUnintendedOverflow()
  ]
});
```

Contracts, tolerances, coordinate spaces (CSS vs physical pixels), interaction targets and exceptions must be explicit and configurable. Do not impose absolute invariance on a component designed to reflow, expand or animate. Diagnostics must be reproducible and assertions non-vacuous.


## Expanded vision: a shared visual development workbench for humans and agents

> **Recorded by ChatGPT from discussions with the owner on 2026-12-12.** Details are proposals unless explicitly recorded under [Owner decisions and scope of proposals](#owner-decisions-and-scope-of-proposals). The following extends the three pillars above. It is a long-term product direction for the tooling, not an instruction to implement everything now, not a new release requirement, and not a prerequisite for #198. The current UI exploration round should continue uninterrupted. Scope and validate individual slices after that round; make architectural decisions separately where required.

### 4. Versioned components as durable design assets

The objective is reversible visual iteration. A page asks for a component by a stable identity and a typed public contract; a small manifest selects its implementation. The previous accepted appearance is not lost when another agent proposes a new one.

- Keep multiple meaningful implementations of a component side by side (v1, v2, etc.), with a shared typed props/slots/events contract and behavioral/accessibility guarantees. Use a stable facade or typed selection mechanism suitable for Svelte rather than adding an unnecessary framework. Pages should not need editing to switch versions.
- Keep implementation-specific styles isolated. Shared tokens and intentionally shared primitives still follow the existing ownership rules. Distinguish a historical component implementation from a full, reproducible historical render: shared token changes may affect both; record the source revision and token baseline for exact comparison.
- The selected manifest is the reviewed default. The gallery and admitted exploratory workbench can select an alternative temporarily, compare versions on identical examples, and reset to the manifest. A temporary comparison is not a product setting and is never a promotion of an experimental feature.
- Retain accepted visual baselines; create a new version for a material design alternative rather than overwriting the baseline. Iterate freely on unaccepted drafts and make common correctness/security fixes across selectable versions when needed. Do not create a new immutable version for every trivial change or keep broken historical versions selectable indefinitely.
- Every version has representative scenarios, notes on the design changes, and applicable contracts. Every component identity has a concise guide: purpose, appropriate and inappropriate uses, public interface, states, accessibility, related components and owner decisions. Keep these discoverable to agents and humans from the same catalogue, without maintaining conflicting duplicate documentation.
- Verify the manifest and catalogue agree, a version change does not require editing its consumers or hard-coded test expectations, and unselected alternatives (including their styles) and development overrides are excluded from stable artifacts. Native comparisons of materially different compositions still matter.
- Evaluate the SettingsCard experiment (draft PR #253 at the recorded baseline; not part of `dev`) through the existing review process. At the recorded head `e0920cd`, the manifest-driven Vite aliases and multiple version-specific stylesheets change ADR 0002's one-file-per-primitive ownership and stylesheet entry-point rules. If retaining that design, settle the scoped change in a separate accepted ADR extending or partially superseding the affected rules before dependent code merges; otherwise demonstrate a conforming design. Verify version-independent public semantic anchors, actual manifest selection, both implementations' applicable host contracts and stable bundle exclusion. Then grow the mechanism as real components need it. Avoid a wholesale migration or a generic registry framework before the first few real uses justify it.

<!-- mermaid-render:start -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../../docs/.mermaid/69d0ec5d4ee4-dark.svg">
  <img alt="Reviewed versions of a component behind one stable identity" src="../../../docs/.mermaid/69d0ec5d4ee4-light.svg">
</picture>

<details>
<summary>Mermaid source</summary>

```mermaid
flowchart TD
    accTitle: Reviewed versions of a component behind one stable identity
    P["Application page: stable component identity and typed props"] --> M["Reviewed version manifest"]
    M --> F["Selected implementation"]
    V1["v1: accepted reference"] --> F
    V2["v2: design alternative"] --> F
    V3["Future versions"] --> F
    C["Shared contract, tokens and behavioral rules"] --> V1
    C --> V2
    C --> V3
    L["Gallery / exploratory inspector"] -. "temporary selection and comparison" .-> F
    F --> R["Actual application render"]
```

</details>

<!-- mermaid-render:end -->

Widgets are a useful dogfooding case: separate graphical primitives and versioned widget implementations, the semantic widget catalogue (identity, required data, availability and supported sizes), and the user's dashboard layout (instances, visibility, order and size). A new visual implementation must not erase the user's layout or change the authority or acquisition of its observations. The bento grid and responsive container behavior are PowerTamer host concerns; generic instrumentation can inspect the cells, spans, constraints, overflow and order. Do not make the dashboard depend on a completed workbench.

### 5. A detachable development chrome around the actual application

The workbench should make the existing graphical harness usable hands-on, on the actual rendered interface. The owner should be able to open the application in its admitted development environment, turn on the tooling, inspect and manipulate the design, then hide the tools and look at a representative product viewport.

Conceptual layout, not a mandated platform implementation:

```text
 Development workbench (optional, collapsible or detachable)
 +---------------------------------------------------------------------+
 | Scenario | Viewport / scale | Theme / locale | Inspect | Sandbox    |
 | Provenance | Bounds | Grid | Focus | Contracts | Annotations         |
 +---------------------------------------------------+-----------------+
 | Application viewport (actual shared renderer)      | Inspector       |
 | +-----------------------------------------------+ | Component ID    |
 | | Navigation | Home                             | | Version: v1/v2 |
 | |            | Fixed status strip               | | Props / bounds  |
 | |            | +----------------+ +----------+  | | Box model       |
 | |            | | CPU widget     | | GPU      |  | | Token/source    |
 | |            | |                | +----------+  | | Provenance      |
 | |            | |                | | Memory   |  | | Contracts       |
 | |            | +----------------+ +----------+  | | Add annotation  |
 | |            | +----------------+ +----------+  | | Copy context    |
 | |            | | Monitors       | | Cooling  |  | | Open in gallery |
 | |            | +----------------+ +----------+  | | Reset overrides |
 | +-----------------------------------------------+ |                 |
 +---------------------------------------------------+-----------------+
 | Exploration history | named variants | compare | snapshot | export  |
 +---------------------------------------------------------------------+
```

- The chrome is outside the viewport being evaluated (or in a separate/detachable panel). Opening, resizing or hiding the tooling must not silently resize the inspected application or change the responsive breakpoint, DPI or scale. Provide explicit viewport controls for deliberate changes. Prove this in the actual host; choose a lightweight implementation rather than committing now to a particular Tauri window or webview topology.
- Overlays are opt-in, individually toggleable and non-layout-affecting. Normal app interaction remains possible; inspection/manipulation mode may deliberately intercept only the necessary input, with an obvious way to exit. Overlay visibility must not change the measurements or the underlying DOM order, focus behavior or accessible names.
- The workbench should orchestrate the existing gallery, scenario lab, inspector, geometry contracts and overlays, not create another set of measurements or a second component catalogue.
- **One logical scenario catalogue:** RenderRail extends the existing scenario laboratory (#237) and its hardware/machine-scenario extensions (#254), rather than creating a parallel scenario system. Maintain shared scenario identities, definitions of applicable states, metadata and discoverability in one authoritative catalogue, with execution adapters or explicitly checked mappings for browser fixtures and the verified native exploratory profile where their contracts differ. Preserve browser-only contract cases and native-only capabilities without pretending that all scenarios are executable everywhere. A scenario selection must never change the transport, profile, connection generation or write authority, and exploratory fixtures must not forge conformance evidence. Reconcile the overlapping catalogues incrementally in the existing tooling; a common serialized payload, a new native scenario engine or a particular file layout is not required by this direction.
- Select a rendered element, identify its component/instance/version and source where verified, show its box model and computed styles, view its public properties and available states, open the same identity in the gallery, try an alternative implementation and return to the selected manifest. Report ambiguous source attribution as such.
- Make the existing named fixtures selectable from the workbench within the verified profile, with locale, theme, viewport and text-scale controls. No scenario selection may change the launch identity, transport, profile or authority.
- Provide a clean preview and evidence capture without tooling overlays, plus an optional annotated capture for communication. Development chrome, sandbox alterations and annotated evidence must never be confused with an unmodified native product capture.

| Independent overlay | Information / interaction |
| --- | --- |
| Provenance | Integrated feature vs unpromoted experiment; real/conformance/exploratory data origin and simulated status, derived from actual available metadata rather than appearance or route-name guesses |
| Geometry | Bounds, padding, margins, gaps, dimensions, alignment, measured displacement, CSS and physical coordinate spaces |
| Layout | Flex/grid/container-query boundaries, bento cells and spans, overflow, unused space and sizing constraints |
| Components | Stable identity, instance, version, supported props/variants, source and catalogue link |
| Accessibility | Interactive regions, focus order, available semantic information and relevant contrast checks |
| Contracts | Measured invariant results, failure details, tolerance and scope; no invented pass for unmeasured properties |
| Data / scenarios | Named fixture, state, freshness, simulated observations and relevant events; not access to actual private system state |
| Annotations | Anchored tags, comments, decisions and selected elements, independently hidden or shown |

**PowerTamer-specific mock labeling:** a permanent localized window/profile identity must remain visible even when all tooling is hidden, including during disconnect. The application must still clearly mark illustrative data/actions/outcomes and never imply a real operation succeeded. The navigation need not repeat an Exploration badge on every experimental destination if a revised owner-reviewed design maintains the required distinctions in context (ADR 0022). A provenance overlay can make these distinctions inspectable in more detail; it cannot be the sole safety or honesty indication. Treat any change to existing route markings as an ordinary UX decision subject to those boundaries.

### 6. Layout sandbox: experiment visually before changing production source

The sandbox is a WYSIWYG **design-intent editor**, not initially a WYSIWYG code generator. It starts from the existing rendered interface and lets a human or agent try alternatives without writing component code, modifying source files, introducing throwaway production CSS or opening a separate Git branch for every hypothesis. A traditional interface builder might become useful later, but is not a prerequisite or part of the initial scope.

The implementation may use deliberately disposable, reversible presentation overrides in an isolated development render. For example, a temporary translation or inline sizing override can illustrate the desired position even if the final solution should use a different grid, token or component structure. Prefer simple operations that can be measured and restored over a universal visual programming language.

Potential operations, progressively:
- Select individual elements and containers, inspect their actual layout context, and add temporary position/size overrides.
- Adjust width/height, padding/margins/gaps, alignment and relevant flex/grid properties; move and resize directly with handles where appropriate.
- Reorder siblings or widgets, adjust grid spans and visibility, and swap compatible component versions or presentation variants. Preserve the distinction between a temporary experiment and a change to the real user layout preference.
- Preview alternative composition at multiple widths, themes, locales and text scales using the same deterministic fixture, comparing the actual resulting render.
- Undo/redo, reset one element, reset all overrides, cancel a manipulation, and branch an experiment from a saved snapshot.
- Allow an experiment to violate a visual or geometric contract while brainstorming; report the violation rather than imposing every production rule as an editing restriction. Security, isolation and authorization rules are never optional.
- Keep snapshots/exported edits declarative and bounded, with validated operations and selectors. No arbitrary executable scripts, HTML injection, production source patches, real IPC calls or persistent application configuration changes. An unsupported manipulation can remain a note or screenshot annotation instead of triggering speculative complexity.

<!-- mermaid-render:start -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../../docs/.mermaid/d0c785fd1ac8-dark.svg">
  <img alt="Loop from the rendered baseline through sandbox, intent, implementation and review to a new baseline" src="../../../docs/.mermaid/d0c785fd1ac8-light.svg">
</picture>

<details>
<summary>Mermaid source</summary>

```mermaid
flowchart TB
    accTitle: Loop from the rendered baseline through sandbox, intent, implementation and review to a new baseline
    B["Current rendered baseline"] --> S["Temporary sandbox overrides"]
    S --> R["Actual experimental render"]
    R --> I["Inspect, measure and compare"]
    I --> S
    I --> N["Named intent snapshot"]
    N --> A["Agent implements clean source changes"]
    A --> T["Rebuild without sandbox overrides"]
    T --> Q["Contracts + native review"]
    Q --> D["Reviewed new baseline"]
    D --> B
```

</details>

<!-- mermaid-render:end -->

The final implementation may differ mechanically from the sandbox operation while preserving its visual intent. A displacement override is not a mandate to introduce absolute positioning into production. The implementing agent must respect the shared components, tokens, responsive and accessibility constraints, and explain meaningful deviations. A successful experiment is evidence about an idea, not evidence that the clean implementation works; rebuild and verify the actual implementation with the sandbox disabled.

### 7. Named, annotated, branching exploration history

Explorations are first-class design artifacts rather than ad hoc screenshots or Git commits. A human can save a layout brainstorm, give it a meaningful name, comment on it, tag individual elements in an overlay, restore it, and branch from it. Agents can do the same through the shared operations interface.

Each snapshot should eventually record:
- Stable exploration ID, human-readable name, optional description, author/provenance (human or agent, without inventing attribution), creation time, parent/base exploration ID, and status such as draft, alternative, preferred, rejected or implemented. A preferred sandbox version is not automatically an accepted product decision.
- Base source revision, host/build identity, route, profile, scenario and available fixture revision, component-version selection and token baseline, theme, locale, CSS viewport, physical scale/DPI, text scale and relevant rendering settings. Do not include machine-specific identifying data.
- A compact ordered set of temporary overrides or resolved declarative state, stable target references, and an optional history of operations. Keep full Git history separate.
- Before/after screenshots and optional annotated screenshots, measurement results and contract failures with their actual context.
- Free-form comments on the exploration and annotations attached to particular rendered elements or component instances; tags such as keep, change, explore, alternative, alignment, density and owner decision. Preserve positive feedback and explicitly protected design elements as well as defects.
- A human-readable summary of intent and constraints, including why the changes were made, open questions and any accepted deviations.

<!-- mermaid-render:start -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../../docs/.mermaid/201cc5f8cb39-dark.svg">
  <img alt="Tree of explorations, from one baseline to a preferred intent and its implementation" src="../../../docs/.mermaid/201cc5f8cb39-light.svg">
</picture>

<details>
<summary>Mermaid source</summary>

```mermaid
flowchart TD
    accTitle: Tree of explorations, from one baseline to a preferred intent and its implementation
    B["Baseline: source revision + component selections"] --> E1["Exploration A: compact navigation"]
    B --> E2["Exploration B: denser dashboard"]
    E1 --> E3["Agent alternative: wider CPU map"]
    E1 --> E4["Human alternative: balanced widgets"]
    E2 --> E5["Another independent variant"]
    E3 -. "compare and annotate" .-> E4
    E4 --> K["Preferred intent"]
    K --> P["Implementation PR"]
    P --> R["New verified baseline"]
```

</details>

<!-- mermaid-render:end -->

The visual history should display thumbnails and names, not just opaque IDs. Restore or branch a saved exploration without overwriting the original or requiring a commit. Support comparing several alternatives and handing them off together. Comments and overlay tags attach to stable semantic identity plus instance/route context, not only coordinates or fragile generated selectors; coordinates and a screenshot are useful fallback evidence. Repeated component instances must be disambiguated. When a later revision makes a target missing or ambiguous, mark the override/annotation unresolved, preserve the original artifact and never silently retarget to the wrong element.

The following illustrates annotations in a dashboard. The marks are part of the tooling overlay, not the product composition.

```text
 +---------------------+----------------------------------------------+
 | Navigation [1]      | Home                                         |
 |                     | +------------------------------------------+ |
 | Home                | | Status strip                             | |
 | Processor           | +------------------------------------------+ |
 | Graphics            | +------------------------------------------+ |
 | Cooling             | | CPU widget [2]                           | |
 | Settings            | | Per-core topology                        | |
 |                     | +---------------------+--------------------+ |
 |                     | | GPU widget [3]      | Memory             | |
 |                     | +---------------------+--------------------+ |
 +---------------------+----------------------------------------------+
 [1] CHANGE: reduce navigation width without losing readability.
 [2] EXPLORE: give the core map more room; compare compact and wide.
 [3] KEEP: preserve this information density and hierarchy.
```

### 8. Humans and LLMs are equal users of the workbench

Do not build a graphical editor whose state and behavior live exclusively in UI event handlers and then bolt on an unrelated automation implementation. The GUI, structured CLI and any later local MCP adapter should invoke the same typed operations, share the same schema, and receive consistent results. CI can use the deterministic inspection/validation subset without an LLM or an interactive desktop.

Agents should be able to inspect a running development render, try layout hypotheses, run measurements and see screenshots **before changing source code**. For example, an agent could compare a small matrix of navigation widths, widget sizes and gaps, identify overflow/focus issues, inspect the most promising renders, save named proposals with comments and hand them back to the owner. Human and agent alternatives remain inspectable and reversible in the same history. Avoid unbounded search or meaningless screenshot generation; the agent exercises design judgment rather than optimizing a single metric.

Illustrative operation surface (names and transport not mandated):

| Operation | Purpose |
| --- | --- |
| inspect / find | Locate semantic targets and read the actual geometry, identity, available props, source and context |
| override / move / resize / reorder | Apply validated temporary presentation changes within the sandbox |
| select-version / reset | Compare compatible component implementations and restore the reviewed selection |
| annotate / tag | Attach comments, decisions or tags to the current exploration or a selected element |
| capture | Obtain a clean or annotated screenshot with exact rendering provenance |
| validate | Run relevant contracts and return structured evidence, including unsupported or failed checks |
| snapshot / restore / branch | Save a named exploration, restore compatible state, or derive an alternative without overwriting its parent |
| compare / list | Discover history and compare changes, measurements, thumbnails and full-resolution evidence |
| export / import | Package or open a bounded, validated design-intent artifact for handoff and reproduction |

<!-- mermaid-render:start -->
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../../docs/.mermaid/6f1a83bc0d9a-dark.svg">
  <img alt="One set of typed operations shared by the human workbench, agents and CI" src="../../../docs/.mermaid/6f1a83bc0d9a-light.svg">
</picture>

<details>
<summary>Mermaid source</summary>

```mermaid
flowchart TD
    accTitle: One set of typed operations shared by the human workbench, agents and CI
    H["Human: WYSIWYG chrome"] --> O["Shared typed operations and structured results"]
    L["Agent: CLI / optional MCP"] --> O
    CI["CI: deterministic commands"] --> O
    O --> K["Generic workbench state and harness"]
    K --> G["Geometry, invariants and reports"]
    K --> C["Component identity and version selection"]
    K --> S["Sandbox operations and exploration history"]
    K --> N["Annotations and evidence export"]
    K --> AD["Host adapters: DOM / CDP / framework integration"]
    AD --> PT["PowerTamer shared renderer"]
    AD -. "future proven adapters" .-> NH["Other project renderers"]
```

</details>

<!-- mermaid-render:end -->

Use the existing inspection and automation paths first. Keep the operation model independent of GUI widgets and vendor-specific agent APIs. A thin MCP transport is worth considering only after demonstrating the same commands via a local structured interface. Expose discovery, capabilities, errors and results explicitly. An agent should be able to query the state, execute a scoped batch, inspect the result and reproduce it without guessing UI details. Concurrent human/agent edits should not silently overwrite each other: start with separate sessions or explicit snapshots and add coordination only when needed. Keep local tools restricted to the admitted isolated target and avoid expanding privileges to satisfy automation convenience.

### 9. Portable design-intent handoff

A snapshot should remain useful to an agent even when the original interactive workbench is not running. Export an ordinary folder or archive with a versioned, documented, machine-readable schema and a human-readable summary. For example:

```text
 exploration/
   manifest.json             # base revision, profile, route, render context, lineage
   overrides.json            # bounded presentation changes and targets
   annotations.json          # comments, tags and semantic anchors
   component-versions.json   # selected and temporary component versions
   geometry-report.json      # measured results, failures and limitations
   before.png
   after.png
   annotated.png             # optional
   notes.md                  # intent, constraints and open questions
```

Illustrative intent data (not a final schema):

```json
{
  "name": "Compact navigation, wider CPU",
  "baseRevision": "<source SHA>",
  "route": "home",
  "profile": "exploratory",
  "viewportCssPx": [1280, 800],
  "theme": "dark",
  "scenario": "hybrid-cpu",
  "overrides": [
    {"target": "navigation", "widthCssPx": 220},
    {"target": "widget.cpu", "columns": 4, "rows": 2},
    {"target": "widget.gpu", "moveAfter": "widget.memory"}
  ],
  "notes": "Reduce the navigation footprint and give the CPU topology more room."
}
```

Provide a concise context-copy action on the selected element: route, component and instance ID, version, scenario, source revision, locale/theme/scale, bounds, relevant diagnostics and screenshot reference. Add annotations or a complete export when the issue cannot be described adequately in one sentence. The capture and the structured data are complementary. No production code generation or automatic commits; the agent receives the intent and chooses the maintainable implementation.

Saved experiments and annotations belong to a development-only workspace, separate from product state, config, journal, updater and WebView2 profile data. Persist locally only through an explicitly scoped tooling storage/export path consistent with the accepted architecture; until that is designed and approved if needed, keep active sandbox state in memory and use allowed explicit artifact exports. The exploratory adapter's generation-scoped state and admission rules remain unchanged: a saved artifact is a design document, not live authority, not a reconnect replay queue and not a stored production setting. Reopening an artifact requires explicit action, revalidation against the current isolated host and current eligibility; partial incompatibility is reported. Never automatically apply or upload private data, screenshots or reference project material. Limit file sizes, selectors, operation counts, history and access; validate imported artifacts as untrusted data and redact before any public handoff.

### 10. A reusable starter toolkit, after dogfooding

The long-term goal is that a new project can start with the visual development infrastructure already available, rather than spending its first weeks building a gallery, instrumentation, layout diagnostics and agent tools from scratch. A standalone toolkit could provide:

| Generic layer | Responsibility |
| --- | --- |
| Harness core | Pure geometry, contracts, measurement schemas, reports |
| DOM/render adapter | Inspection, measurements, overlays, native browser integration where supported |
| Component catalogue / version interface | Identity and version metadata, comparison and discovery; host owns actual component implementations |
| Development workbench | Optional external chrome, inspection and interactive controls |
| Layout sandbox | Temporary presentation overrides and reversible manipulation |
| Exploration history | Named snapshots, annotations, tags, comparison and handoff artifacts |
| Agent interface | Shared commands, CLI, optional MCP adapter and deterministic automation |
| Host integration | Own framework, tokens, components, fixtures, policies, build gating and evidence workflow |

A reusable starter should eventually make an empty application's first component, scenario and contract easy to add. It should not impose PowerTamer's product semantics, Fluent design choices, or a particular app framework. Do not copy private reference-project code, nomenclature, metadata or internal links into public deliverables. Learn generic patterns and implement them in the host's context.

Keep the generic dependency direction testable now; defer publication, broad renderer support and extraction until a second concrete project proves the boundary. A DOM-oriented first implementation is enough. A full visual composition builder may be considered separately if real use demonstrates that it is needed; a useful intent sandbox need not solve arbitrary code generation, routing, business logic or production app authoring.

### Incremental delivery and evidence

The vision is intentionally larger than any single PR. Potential slices, in order of practical usefulness rather than a mandatory dependency chain:

| Slice | Useful outcome / representative evidence |
| --- | --- |
| Existing foundation | Use the existing harness, gallery, scenario lab, geometry contracts and first versioned component on actual UI work; do not duplicate them |
| Workbench chrome | Toggle overlays and select a scenario; demonstrate same measured application viewport with tools shown/hidden, native evidence and isolation |
| Interactive inspection | Select real component instances, inspect version and contract results, copy a structured context and link to the existing lab |
| Version comparison in context | Temporarily swap a compatible implementation in the exploratory render and reset; prove unchanged stable/conformance behavior and nonselected bundle exclusion |
| Minimal sandbox | Reversible bounded presentation overrides for one real layout problem; measured before/after and clean reset without a source change |
| Direct manipulation | Move, resize, reorder and change spacing in the actual layout; test cancellation, keyboard alternative where relevant, reduced motion and responsive constraints |
| Named history and annotations | Save, name, comment, tag, branch, restore and compare representative snapshots; unresolved-target handling and no auto-replay |
| Shared agent operations / handoff | Same operations through GUI and structured CLI, reproducible portable export, agent tests a layout before source edits; optional MCP only if useful |
| Extraction | Second host validates dependency boundaries and portability; owner decides whether to extract and publish |

For each delivered slice demonstrate a concrete use case rather than merely adding abstractions. Separate sandbox evidence, integrated mock conformance, actual native UX evidence, and real feature/release acceptance. Test incorrect targets, stale generations, disabled tooling, invalid artifact inputs, and stable-artifact exclusion as applicable. Measure overhead with instrumentation off and on. Compare the human/agent workflow before and after; any claim of faster iteration or token savings needs evidence, not a speculative percentage.

**Do not treat this roadmap as a new blocking PR stack.** Continue #198 and the current exploration work independently. Open one-level sub-issues when the coordinator scopes useful slices, preserve existing status/priority decisions, and record material deferred work. Use a separate ADR for changes to runtime, security, storage or authority boundaries; ordinary visual exploration and design refinements do not require an ADR per adjustment.


## Architectural questions to resolve as the next slices mature

The [architectural audit of PR #259](https://github.com/Aristotelesqc/PowerTamer/pull/259#pullrequestreview-6314756988) raises six useful tensions. The following records review inputs and candidate responses, **not** accepted architecture, a blocking stack, or new work assigned to current implementation PRs. Revalidate findings at the revision of the affected slice.

| Question | Candidate direction and guard |
| --- | --- |
| Shared operation model and current composition | The current Playwright CLI composition serializes factory functions; the runner evaluates the composed function and the gallery uses iframe evaluation. Before scaling shared GUI/CLI operations, evaluate normal modules, an existing-build-tool bundled injection entry or a typed message bridge. Avoid broad eval or unsafe CSP exceptions; validate message origins, target identity, operation schemas and lifecycle. Do not replace a working small tool merely for architectural tidiness. |
| Browser and native scenario drift | Browser fixtures and Rust native mock scenarios currently use different execution paths. Where a real native workflow needs matching scenario semantics, evaluate shared declarative data or a checked mapping with parity tests, rather than duplicate fixtures indefinitely. A common payload is a hypothesis, not a decision; respect the conformance/exploratory authority split, generation checks and owner triage against speculative native expansion. |
| Version-specific selectors | Prefer stable semantic component and slot anchors for shared behavior/layout contracts, with version-specific assertions where visual differences are intentional. Candidate names include data-ui-component, data-ui-version and data-ui-slot. The draft #253 selection test assumes v1 as the manifest default and existing contracts use v1-specific classes; address the actual selected build, both variants and applicable full-page contracts in its review. |
| Version switching | Keep reviewed default selection static where required for shipping and reproducible conformance. Evaluate a separate development-only runtime resolver with verified exploratory admission, generation revocation and actual stable artifact exclusion. A compile-time flag alone is not runtime authorization; ADR 0022 permits both mock profiles within compatible development builds, so do not infer a separate conformance build or rely only on a route flag. |
| Workbench isolation | Retain the current browser iframe where it serves fast iteration. A separate native companion surface controlling an isolated WebView2 target via narrowly scoped operations is a promising candidate, not a selected topology. Compare it with other host-compatible approaches against CSP, trusted target admission, viewport/DPI invariance, focus and lifecycle; do not add a network-facing debug or command server. |
| Sandbox representation and tooling cost | Start with a small set of validated semantic/parametric overrides (spacing, width, spans, order, compatible version) and anchored annotations. Retain direct manipulation as a longer-term user-facing goal, translating handles to semantic operations when practical and explicitly labeling exploratory pixel offsets as provisional intent. Keep the initial tooling token set and primitives lean, expanding through dogfooding; the owner wants an independent design language, not an exhaustive Material library or a requirement to wait for a second host. |

Native validation remains a separate obligation. Improve reproducible capture and pairing through existing #210 and #213, and review the integrated product under AGENTS.md. Browser evidence, native geometry, visual acceptance and accessibility are distinct; none of these questions alone requires freezing unrelated product work.

## Reuse before implementation

At the original first-slice planning stage, infrastructure on the integration branch included `apps/ui/src/views/PrimitivePreview.svelte`, `apps/ui/scripts/fixtures/`, Playwright scripts (including controlled radio, settings pages and live window), `Capture-MockWindow.ps1`, `tokens.css`, CSS architecture/token-sync checks, DESIGN.md, ADR 0022 and the separate `ui-screenshots` evidence branch. Audit these before adding anything; consolidate rather than duplicate.

Review authorized component/dev tooling and graphical-harness references where access permits. Record only reusable generic ideas and limitations in public deliverables; do not disclose private project identities, paths, revisions, code or internal terminology. Do not require resuming those projects.

Previous research identified the following candidates. These are **leads, not approved or currently verified integrations**:

| Candidate | Potential role |
| --- | --- |
| Histoire 1.0 (reported beta/new generation) | Historical candidate evaluated according to #217/#225; variants, property matrices, measurements, plugin overlays, visual tests, agent integration. The in-tree gallery was retained; original evaluation not yet recovered. |
| Storybook | Mature alternative if Histoire fails the fit/maintenance/security checks |
| Svelte DevTools / Vite integration | Component identity, reactivity, source inspection, optional agent tools |
| Chrome DevTools Protocol / Chrome DevTools MCP | DOM/CSS/layout inspection and optional agent access to the isolated WebView2 target |
| dev-overlay | Small grid/ruler/measurement implementation to evaluate or learn from |
| VisBug | Interaction/design inspiration; reported archived, not a preferred dependency |
| Svelte Agentation / Agentation MCP | Optional annotation and handoff; verify compatibility and actual need |
| Playwright / axe-core | Existing automation foundation and possible accessibility extension |

Check upstream versions, maintenance, licenses (including transitive obligations and AGPL compatibility), actual feature availability, resource overhead and reproducibility. Test with the repository's pinned frontend stack, Tauri/WebView2 and security policy. A successful browser demo alone is insufficient. The recorded outcome of #217 and #225 is retention of the in-tree gallery rather than adopting Histoire. Recover the original evaluation and re-check in a research PR; if unavailable, record that evidence gap and do not invent the report. Reopen the choice only for a concrete unmet need; compare incremental extension of the existing gallery and fixtures against an alternative if justified. Avoid overlapping visual-test frameworks and MCP servers unless a demonstrated gap warrants them. No dependency should be introduced merely because it is listed here.

## Security, privacy and production isolation

- Follow the accepted ADRs 0001, 0002, 0003, 0006, 0018, 0021, accepted ADRs 0022 (mock profiles) and 0023 (main application interface), and AGENTS.md; use the accepted ADR process for any consequential change. Keep the core responsible for authorization and real system actions.
- Strict production CSP/Trusted Types, no remote content, no unsafe HTML, no debug listeners, tool servers, overlay assets or development-only capabilities in the release runtime. Existing Vite HMR error overlay is disabled because of Trusted Types; do not relax production policy to accommodate tooling.
- Any CDP/MCP/debug access must target a separately launched, explicitly enabled development/isolated mock instance, not the live dogfood window or a normal browser profile. Use least privilege, restricted local transport, lifecycle cleanup, target verification and fail closed on mismatch. Assess whether the debug endpoint grants arbitrary script execution or broad machine access; never expose it to the network or bridge it to real/elevated IPC.
- No real system actions, privilege escalation, real configuration writes or collision with the resident PowerTamer instance from a harness scenario. Preserve mock isolation and native release capabilities.
- Sanitize exported diagnostics and screenshots; avoid machine identifiers, personal paths, sensitive logs and private source/state leakage. No automatic external uploads or telemetry.
- Show build/package and runtime evidence that production excludes development tools; keep instrumentation off by default in the isolated development environment and measure its overhead. Security tests must cover negative cases.


## Long-term target (source for future sub-issue acceptance)

These are the original workstream-level targets, retained for traceability and as input to future scoped acceptance. Several foundational targets are delivered; others remain pending. They are neither a checklist of all outstanding work nor new release gates. See [README.md](README.md) for the recorded baseline and #202 for live status. Move and refine concrete requirements into sub-issues.

- Inventory/feasibility notes with tested revision, candidate matrix, upstream/version/license evidence and keep/reuse/build/reject decisions.
- Shared component inventory and representative documented contracts; production and gallery consume the same source; existing CSS/token/design checks remain green.
- Deterministic repro of real layout defects with before/after measurements and regression tests that fail on a broken fixture and pass after repair.
- Browser fixture and isolated Tauri/WebView2 validation with comparable invariant reports; native screenshots under the ui-screenshots convention.
- Opt-in overlay (bounds, grid/spacing, component identity) shown not to disturb measurements; structured report and CI execution reproducible without an LLM.
- Locale, theme/contrast, text scale, responsive width, keyboard and accessibility checks; explicit reflow exceptions and stable tolerances.
- Deterministic exploratory application scenarios; conformance vs exploratory evidence stays distinct.
- Security and build isolation evidence (wrong-target connection refused, no debug tooling in production, redacted exports).
- Generic core dependency check and a minimal non-PowerTamer consumer; real second-project integration and extraction remain owner decisions.
- A before/after workflow comparison showing an agent or human can reproduce, locate and verify a UI fix from a structured report and a command. No claimed token savings without evidence.
- Optional features (MCP, annotations, visual matrices) delivered with evidence or explicitly deferred.

## Related work and research

[#27](https://github.com/Aristotelesqc/PowerTamer/issues/27), [#30](https://github.com/Aristotelesqc/PowerTamer/issues/30), [#31](https://github.com/Aristotelesqc/PowerTamer/issues/31), [#55](https://github.com/Aristotelesqc/PowerTamer/issues/55), [#133](https://github.com/Aristotelesqc/PowerTamer/issues/133), [#189](https://github.com/Aristotelesqc/PowerTamer/issues/189), [#190](https://github.com/Aristotelesqc/PowerTamer/issues/190), [#197](https://github.com/Aristotelesqc/PowerTamer/issues/197), [#198](https://github.com/Aristotelesqc/PowerTamer/issues/198), [#199](https://github.com/Aristotelesqc/PowerTamer/issues/199), [#200](https://github.com/Aristotelesqc/PowerTamer/issues/200), [#202](https://github.com/Aristotelesqc/PowerTamer/issues/202), [#205](https://github.com/Aristotelesqc/PowerTamer/issues/205), [#210](https://github.com/Aristotelesqc/PowerTamer/issues/210), [#213](https://github.com/Aristotelesqc/PowerTamer/issues/213), [#217](https://github.com/Aristotelesqc/PowerTamer/issues/217), [#225](https://github.com/Aristotelesqc/PowerTamer/issues/225), [#226](https://github.com/Aristotelesqc/PowerTamer/issues/226), [#237](https://github.com/Aristotelesqc/PowerTamer/issues/237), [#258](https://github.com/Aristotelesqc/PowerTamer/issues/258). [#253](https://github.com/Aristotelesqc/PowerTamer/pull/253) is the draft versioning experiment at the recorded baseline. [#258](https://github.com/Aristotelesqc/PowerTamer/issues/258) is an independent research/feasibility slice on Vision-as-a-Tool and optional hybrid structural, pixel and perceptual inspection. See the issue for the paper, code, three diagrams, proposed controlled comparison and acceptance criteria. No AI dependency or new authority is implied.

Relevant accepted ADRs: [0001](../../../docs/adr/0001-ui-stack.md), [0002](../../../docs/adr/0002-css-architecture.md), [0003](../../../docs/adr/0003-interface-language.md), [0006](../../../docs/adr/0006-contracts-protocol-mock.md), [0018](../../../docs/adr/0018-isolated-mock-instance.md), [0021](../../../docs/adr/0021-dev-before-first-release.md), [0022](../../../docs/adr/0022-mock-profiles.md), [0023](../../../docs/adr/0023-main-application-interface.md). Consult the [ADR index](../../../docs/adr/README.md) for current applicability and supersessions.
