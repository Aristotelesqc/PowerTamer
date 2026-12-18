# Agent instructions (Claude, Codex, Gemini, others)

## Sources of truth

1. The [ADR index](docs/adr/README.md) lists architecture decisions in `docs/adr/`. A decision
   changes only through a new ADR that supersedes the old one, in its own pull request (with no
   code in the ADR pull request). Distinguish **`Extends`** (adds scope without altering existing
   rules) from **`Supersedes`** or partial supersession (replaces or alters an earlier rule).
2. `docs/spec.md`: current design of the product (tiers, modules, architecture, coexistence rules).
   It follows the ADRs; when they disagree, the ADR wins and the spec is fixed.
3. `DESIGN.md`: visual language and tokens of the main application window. For RenderRail's own development-tooling interface, see [its scoped design direction](apps/ui/harness/DESIGN.md) and [vision](apps/ui/harness/VISION.md). Host components rendered or inspected by the harness remain governed by the root `DESIGN.md`; accepted ADRs and shared engineering/security rules govern both. The vision is not an ADR or a new implementation mandate.
4. GitHub issues: needs and backlog. Issues describe needs, not decisions.

**Documentation alignment rule:** On accepting an ADR, the same pull request — or an explicitly
scheduled bounded documentation follow-up before dependent code lands — must: (a) update directly
contradicted normative text (such as `docs/spec.md` or `AGENTS.md`); (b) add dated, scoped
`Partially superseded by` or `Amended by` notes in affected earlier ADRs naming the exact sections
and surviving rules, without changing original dates or historical rationale; (c) update
`docs/adr/README.md`; and (d) update the [consolidated decisions digest](docs/adr/DECISIONS.md).
Dependent implementation must not proceed against contradictory normative text. `README.md`
updates only to reflect actual product status (distinguishing implemented behavior, accepted
decisions not yet implemented, and proposed features).

**Decisions digest:** [docs/adr/DECISIONS.md](docs/adr/DECISIONS.md) is a derived,
non-normative digest of the decisions in force. Read it to find the decisions that bear on a
task, then read the relevant original ADR sections and their applicable amendments and
supersessions before implementing or reviewing governed behavior. Never use the digest alone as
authorization to implement behavior, relax a guard or resolve a disagreement; the ADR governs and
the digest is corrected.

- **Keeping it current.** Any pull request that adds, changes or deletes an ADR updates the digest
  in the same pull request; the `ADR digest` job of the CI gate enforces it and fails if the
  digest is missing, and checks its status table and links mechanically. A pull request whose ADR
  edits are all strictly non-semantic (typo, link, formatting) may instead leave the digest
  untouched if every commit changing an ADR carries the trailer `ADR-Digest-Exempt: <reason>`;
  an ADR change made in a merge commit cannot be exempted. The exemption never covers a change to
  a decision, status, applicability, amendment or supersession.
- **Writing it.** Rationale, rejected alternatives, examples and low-level details may be
  compressed or omitted. Obligations, prohibitions, authorization prerequisites, vetoes,
  exceptions, activation conditions, safety boundaries and unresolved validation status may not
  be dropped or relaxed: keep the qualifier and link to the complete guard. Keep proposed,
  accepted, implemented and verified states distinct, and add no decision through paraphrase.
- **Reviewing it.** Review the changed digest blocks against the new and surviving source
  sections, preferably by an agent other than the author, and name the source sections and the
  commit SHA reviewed. Check whether the digest permits something the source prohibits, turns a
  necessary condition into a sufficient one, loses an obligation or applicability condition,
  confuses statuses, reintroduces a superseded rule or drops a surviving one, and whether its
  links recover the complete rule.

`docs/research/` holds research inputs. They inform decisions; they are not decisions. Cite the
ADR, not the research report. A new report goes to `docs/research/YYYY-MM-DD-<topic>.md`, its
prompt to `YYYY-MM-DD-<topic>-prompt.md`, and the report starts with a provenance block (model,
date, revision examined) and the coordinator's verification notes. The report body stays as the
model wrote it, except for links.

## UI-first product design

| Source | What it governs |
| --- | --- |
| Accepted ADRs, section contracts and [product specification](docs/spec.md) | ADRs and contracts govern consequential software architecture, authority, protocols, persistence, safety, and the meaning of observed, saved and applied state. The specification governs functional requirements within those constraints. |
| [Historical settings mockup](https://github.com/Aristotelesqc/PowerTamer/blob/13334361b5769ee983b7d8a525fc2ed69242f7b0/prototypes/settings-mockup/index.html) | Complementary UX evidence for product intent, information architecture, tasks and mental models. Evaluate its ideas against current needs. Hardware claims and obsolete behavior require independent evidence. |
| Pinned Microsoft references | The WinUI 3 Gallery revision, the local reference subset in `docs/references/winui3/`, and Windows Settings govern conventional control patterns and inform the visual language, interaction and accessibility of original components. They are not an exhaustive catalogue of permitted designs. |
| [DESIGN.md](DESIGN.md) and linked design briefs | Information architecture, navigation, page patterns, accepted UX interactions, owner decisions and tokens. Explore alternatives in the isolated shared Svelte mock within its accepted boundary. |

Start with the owner's needs and representative scenarios. Explore them in the shared Svelte
interface, review the workflow with the owner, then refine feasibility and contracts, implement
and verify the real capability, and explicitly promote each slice. Run focused feasibility
research earlier when it can resolve a design question. Use the historical mockup to identify
intent and compare alternatives. Record deliberate departures and owner decisions in the review.
Avoid exposing contract fields merely because they exist. Design navigation and cross-module
tasks early, independently of engineering implementation order.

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
([ADR 0006](docs/adr/0006-contracts-protocol-mock.md#5-mock-core-boundary-38),
[ADR 0018](docs/adr/0018-isolated-mock-instance.md)). The core owns authorization, persistence and
system actions. Changes to accepted architectural invariants require a separate accepted ADR
before dependent work. Update the design reference and review evidence for ordinary owner-approved
UX changes, including control placement, labels and navigation. A decision to change the shared
window's architectural role is separate from approval of its navigation tree (#198).

Distinguish four kinds of acceptance in tickets and reviews:

- **UX acceptance** requires the owner's review of the tasks, wording, interactions and state
  explanations in the shared UI. This can precede real feature implementation. Seek the owner's
  direction on new workflows, substantial redesigns and changes to settled UX before committing
  to them; routine implementation and refinement of that direction may receive owner acceptance
  in the integrated dev build rather than in each individual pull request.
- **Mock conformance** requires evidence that shared contracts, codecs, fixtures, states and
  isolated transport match the corresponding real implementation at the reviewed revision.
- **Real integration acceptance** requires evidence that the integrated operation works, including
  applicable authorization, system effects, recovery, accessibility and hardware checks.
- **Release acceptance** requires the applicable distribution and release gates in
  [ADR 0009](docs/adr/0009-releases-channels-updater.md) and the owner's approval.

### Creative design from first principles

Agents have an affirmative mandate to design original modules, components, visual
representations and interaction patterns. Start from the user's tasks, domain objects,
relationships, information hierarchy and available space. Imagine the best composition
even from a blank canvas, before deciding which existing components to reuse. The
[creative design principles in DESIGN.md](DESIGN.md#design-from-first-principles) govern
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

### Justify the controls, then review the task

**Designers and implementers** must describe a representative situation and the outcome
the person wants in everyday language before mapping it to the engine. For each proposed
control, identify who would use it, when, what change they can predict before acting and
how they will recognize success. Consider removing the choice, deriving a safe default
or showing it only where it changes the result. A contract field, enum, diagnostic or
available command alone never justifies a visible control. Preserve required consent,
safety explanations, recovery and access to meaningful choices. Follow the
[design guidance](DESIGN.md#decide-what-the-user-should-control).

**Independent reviewers** must challenge the need for the controls themselves. Walk the
affected task from the normal entry point with the implementation vocabulary set aside.
Can a person find the next action, predict its scope, recognize its effect and resume
after leaving? Try the common case and a relevant case where a choice might do nothing.
Call out unnecessary decisions, unexplained terms, ambiguity about system effects and
missing feedback even when the implementation, accessibility, WinUI fidelity and tests
are exemplary. Explain the user consequence and distinguish merge blockers from optional
refinements. Record material tradeoffs and evidence limits in the existing PR discussion.
No separate checklist, artifact or approval stage is required.

### Human-first workflows and product-wide integration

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

### Visual review evidence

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
coordinator's explicit risk-based decision under the pull request rules below, but not when the
missing evidence leaves a material concern unresolved. Do not represent inferred quality as
verified rendering. Native visual evidence and owner acceptance remain required for promotion
of the affected UX to `main`. See [DESIGN.md](DESIGN.md#visual-evidence) for representative cases
and labeling.

## Rules

- English everywhere in the repository and on GitHub: code, comments, docs, commit messages,
  issues, pull requests. Exceptions: translation catalogs (ADR 0003) hold their locale's text, and a
  research report in `docs/research/` may be in the language its prompt asked for; its provenance
  block and notes are in English.
- Dates written in the repository or on GitHub are in **UTC**, ISO form (`2026-11-27`,
  `2026-11-27T19:46Z`). Take them from the clock, never from memory. No relative time words
  ("yesterday", "recently") in the repository.
- No user-facing text in code ([ADR 0003](docs/adr/0003-interface-language.md)), including
  accessibility attributes, window titles, the tray menu, notifications and the keep-awake reason:
  message keys namespaced by section, plurals inside one key, an English source catalog and a
  French catalog with the same keys and placeholders, both changed in the same pull request. The
  core sends codes and data to the window, never sentences.
- No new dependency without a demonstrated need, named in the pull request.
- Event-driven by default; bounded adaptive sampling only where Windows emits no notification ([ADR 0004](docs/adr/0004-tier-state-machine.md), spec principle 6).
- Read settings from Windows at the moment they matter; never hardcode a timeout or a device.
- The core runs without admin rights. Anything that needs elevation lives in the optional
  elevated helper.
- Keep machine-specific data out of the repository: no user names, local paths, serial numbers,
  monitor instance IDs or raw machine logs. Model hardware IDs are fine in the v0.1 quirks table
  and for discovery and redacted evidence. Diagnostic exports for a public issue follow the
  redaction in [ADR 0011](docs/adr/0011-monitor-capabilities.md#storage-and-privacy).
- The owner's reference PC (its CPU, GPU, monitors and tools such as Process Lasso or Afterburner)
  appears only as an example or as measured evidence, labelled as such. It is never a default, a
  constant or an assumption in code, mockups or acceptance criteria: detect topology, devices,
  vendors and capabilities at runtime. In v0.1, model quirks help determine eligibility for
  protective Off on opted-in instances. When the exact instance is missing, owned recovery follows
  [ADR 0012](docs/adr/0012-connector-scoped-monitor-recovery.md) (restore only, scoped to the
  original connector). Once the replacement of [ADR 0011](docs/adr/0011-monitor-capabilities.md)
  ships, its instance-scoped rules apply to new management writes and a model ID alone cannot
  authorize them.
- An agent whose shell was started by a packaged (MSIX) host app, as some desktop agent apps
  are, may run inside that package's virtualization layer, even when the shell itself reports no
  package identity. Its writes under `HKCU` and `AppData` then go to per-package storage that
  Explorer and other unpackaged processes never read, while its own reads return a merged view,
  so a change looks applied when it is not. To detect it, write a probe file to `%APPDATA%` and
  look for it under `%LOCALAPPDATA%\Packages\*\LocalCache\Roaming\`. In such a session, never
  report an `HKCU` or `AppData` change as applied and never take a read from them as the
  machine's state: give the owner the command to run in an unpackaged shell and confirm the result
  from outside the package, for example in the Windows event log. Do not work around the host's
  containment from inside the session.

## Pull requests

- Never push to `main` or `dev`. Every change lands through a focused pull request into `dev`,
  the default integration branch ([ADR 0021](docs/adr/0021-dev-before-first-release.md); into
  `main` until `dev` exists): one per decision (ADR), reviewed slice of implementation, or
  documentation change. Don't mix an ADR with the code that depends on it: the ADR comes first, in
  its own pull request.
- `main` is the trusted dogfood line. It changes only through a `dev -> main` promotion pull
  request or a hotfix pull request merged back `main -> dev`, both with a merge commit and the
  owner's approval. Before the first official release, a promotion carries no tag and no version
  bump, and no merge publishes a release or update manifest.
- Every commit is pushed to its branch. Branch names: `<type>/<short-topic>` with `type` one of
  `feat`, `fix`, `docs`, `adr`, `chore`, `proto`, `ci`.
- Keep the primary checkout clean (on `dev` or `main`) and place every additional git worktree
  strictly under a single sibling directory `../PowerTamer-worktrees/<short-topic>` (rather than
  directly beside the primary checkout or in tool-managed directories elsewhere). Remove temporary
  review, capture, build, or preview worktrees as soon as their task finishes.
- **Sync the primary checkout.** At session start and before branching a new worktree, run
  `python scripts/sync-primary-checkout.py` so the primary checkout (expected on `dev`) and local
  `dev` and `main` refs fast-forward non-destructively to `origin` and tools read current
  `AGENTS.md` and ADRs on disk. The script refuses on diverged history, tracked changes, or
  detected concurrent checkout changes, and preserves untracked files, including ignored files.
  Other Git operations can still change worktrees or refs during a sync.
- Pull requests follow `.github/pull_request_template.md` and name the issues they advance
  (`Refs #N`) or close (`Closes #N`, only when every acceptance criterion is met), or say
  `No issue:` with a one-line reason.
- A pull request may be stacked on another when it extends it: say so in its summary and never
  merge it before its base. Merge with a merge commit (no squash, no rebase-merge) so the stack
  stays valid. Merge the base without deleting its branch (no `gh pr merge --delete-branch`; the
  repository's automatic deletion of head branches stays off). Then retarget the pull request
  stacked directly on it to the merged pull request's base (usually `dev`), and only then delete
  the merged branch. Deleting a base branch through the CLI or the API makes GitHub close the
  pull requests that target it instead of retargeting them.
- **Post-merge and close cleanup.** Merging a pull request (or closing an abandoned one) is not
  complete until the merging agent or coordinator cleans up both remote and local state in this
  order:
  1. **Stacked pull requests first:** keep `gh pr merge --delete-branch` unused and repository
     auto-deletion off. Check whether any open pull request targets the merged branch; if so,
     retarget those pull requests to the merged pull request's base (usually `dev`) before
     deleting the remote branch.
  2. **Remote branch:** delete the merged or abandoned head branch on `origin` once no open pull
     request targets it. Never delete permanent branches (`main`, `dev`, `ui-screenshots`).
  3. **Local worktree and branch:** check `git status` in the associated local worktree first —
     never force-delete untracked user or research files blindly; move or confirm them with the
     owner first. Then remove the worktree (`git worktree remove <path>`), prune stale metadata
     (`git worktree prune`), and delete the local branch (`git branch -d <branch>`, or `-D` only
     for an explicitly abandoned branch).
  4. **Primary checkout sync:** after merging a pull request into `dev` or `main`, run
     `python scripts/sync-primary-checkout.py` to fast-forward local `dev`, `main`, and the primary
     checkout non-destructively to `origin`.
- Merging into `main` needs the owner's explicit approval for that pull request. With it, an agent
  may merge; without it, nobody does. Approval for one pull request does not extend to another, and
  auto-merge is never enabled without the owner asking. Never force-push, rewrite or reset `main`.
- A green CI is necessary, not sufficient, for merging into `dev`. The coordinator must make
  an explicit merge decision after independent critical review by an agent other than the author,
  considering the intended outcome, findings, available evidence, dependencies and the combined
  product. For visual or interaction changes, apply the visual review rule above. Do not merge
  automatically because checks pass, and do not treat an author's self-review as independent.
  The coordinator may also be the independent reviewer if not the author; no extra approval layer
  is required. Record the decision and any material deferred validation in the PR discussion.
- Integrate sufficiently sound, coherent changes into `dev` without waiting for the owner's
  individual acceptance of every routine PR. The owner reviews the harmonized installed dev build
  (using the update path once enabled under ADR 0021 and ADR 0009), and subsequent focused fixes
  address the integrated product. This defers acceptance, not independent review, required ADR
  approval, meaningful safety checks or resolution of material defects. Do not expose unverified
  hazardous hardware, recovery, persistence or privilege behavior merely to obtain integration
  feedback; require the relevant evidence or an already approved safe containment before merging.
  Record outstanding checks in existing PRs/issues and keep their acceptance pending; do not
  close an issue whose criteria are unmet. Promotion to `main` still requires the applicable
  integrated evidence, owner UX acceptance and explicit owner approval.
- **Review scope and proportionality.** Review the proposed change, its intended outcome and
  reasonably foreseeable consequences, including indirect regressions. Do not turn a local change
  into an unsolicited redesign or audit of unrelated features. Distinguish material defects,
  regressions, optional improvements and subjective preferences. Unrelated pre-existing problems
  do not block a PR; raise significant ones separately where useful, and flag serious safety or
  security concerns immediately. Respect settled owner decisions unless new material evidence
  warrants reconsideration. Prefer focused evidence and corrections to more process.
- **Review convergence.** Subsequent rounds focus on outstanding findings, the corrections and
  resulting regressions. Raise newly discovered material defects when warranted, but do not reopen
  settled questions without new evidence or seek additional requirements just to prolong review.
  State which findings block the target-branch merge and which can wait. Recommend merging when
  the change is sufficiently sound; perfection and a minimum number of findings are not criteria.
  A concise confirmation that prior findings are resolved is a valid final review.
- Review reports (code review, audit, verification of a pull request) are posted as comments on
  the pull request or issue concerned, naming the commit SHA they examined. They are not committed.
- Run the checks that exist for the touched area before every push; a red push is fixed first.

## Issues and labels

GitHub issues are the only tracking system.

- Status, exactly one per open issue:
  - `status:backlog`: accepted, not planned;
  - `status:ready`: acceptance and evidence are clear, work can start (see "Ready" below);
  - `status:in-progress`: someone works on it;
  - `status:review`: its pull request awaits review;
  - `status:blocked`: say why in a comment;
  - `status:verified`: acceptance shown in a comment, waiting for the owner to close it.

  Closing an issue removes its status label.
- Area, at least one per issue: `area:core`, `area:monitors`, `area:cpu`, `area:gpu`, `area:ui`,
  `area:platform` (build, CI, dependencies, packaging), `area:docs`, `area:governance`.
- `priority:p0` to `priority:p3`: set by the owner only; an agent may propose one in a comment.
  - `priority:p0`: safety, recovery or reliability work the trusted dogfood baseline needs;
  - `priority:p1`: needed before public distribution, or unblocks several other workstreams;
  - `priority:p2`: later;
  - `priority:p3`: someday.
- **Milestones:** Set by the owner as a delivery dimension alongside priorities. No milestone
  holds a release scope until the owner opens one for a planned release
  ([ADR 0021](docs/adr/0021-dev-before-first-release.md)); the owner re-triages the existing
  `v0.1.0` milestone. Milestones are never assigned for arbitrary dates or promised features. When
  an issue spans releases, split its acceptance rather than widening a release milestone. Parent
  and child priorities or milestones may differ when stated explicitly.
- Ready: before an issue moves to `status:ready`, align its acceptance criteria with the accepted
  ADRs that cover it (name them), list its dependencies, and state the evidence each criterion
  needs (test, real-hardware measurement, screenshots, owner check). Thin or outdated issues are
  completed when they are picked up, not in bulk.
- Workstreams are parent issues; a slice that one pull request can deliver is a GitHub sub-issue
  of its parent, one level deep. A sub-issue's body names its parent (`Parent #N`). A parent is
  done when its own acceptance is shown, not because its sub-issues are closed.
- Starting work sets `status:in-progress`; opening its pull request sets `status:review`. When a
  slice needs more than one pull request, the issue goes back to `status:in-progress` after each
  partial merge and only the last pull request says `Closes`. A merged pull request does not close
  an issue unless its acceptance is fully met.

## Settings window (`powertamer-ui`)

See [ADR 0001](docs/adr/0001-ui-stack.md). `powertamer-ui` is the shared main application
interface, not a settings-only window ([ADR 0023](docs/adr/0023-main-application-interface.md)).

- Mock profiles ([ADR 0022](docs/adr/0022-mock-profiles.md)): the conformance profile mirrors only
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

### CSS ([ADR 0002](docs/adr/0002-css-architecture.md))

- One owner per rule: `.pt-*` primitives in `src/styles/components/*.css`; no `<style>` in
  `src/components/*.svelte`; view `<style>` blocks are for local layout only and land in
  `@layer views`.
- A primitive with several reviewed versions (`.pt-<name>` for `v1`, `.pt-<name>-v<N>` after) has
  one stylesheet per version; the build manifest selects one through an alias imported by
  `index.css` ([ADR 0026](docs/adr/0026-component-version-selection.md)). Find versioned parts in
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

## Delegation to other agents

- One writer at a time for overlapping files.
- A delegate's report is evidence, not a decision: the coordinator verifies its claims before
  anything enters an ADR or the spec.
- External hosts (Claude Code, Codex, etc.) delegating to Gemini through the Antigravity CLI
  (`agy`) follow [the agy skill](.agents/skills/agy/SKILL.md). Sessions already running inside
  Antigravity (Antigravity IDE or `agy` CLI, including orchestrator models) use Antigravity's
  native subagent capabilities instead of invoking `agy` recursively, unless the owner
  explicitly asks for the CLI harness.

## Build and test

The core (`powertamer`) is Windows-only at runtime; pure modules (event mapping, state tracking,
logging) test on any platform.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

The settings window (`powertamer-ui`) uses the root Node and Rust pins and the pnpm version in
`apps/ui/package.json`. Node 26 does not bundle Corepack. Install the pinned pnpm with
`npm install --global pnpm@10.28.0`. Run the checks from the repository root on Windows 11. In deep
worktrees, set `CARGO_TARGET_DIR` to a short writable absolute path outside the worktree before
running Cargo or Tauri commands. See [the UI README](apps/ui/README.md).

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
