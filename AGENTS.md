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

**Product vision and direction:** [docs/product-vision.md](docs/product-vision.md) describes
PowerTamer's intended audience, purpose, guiding philosophy, broad architectural direction and
long-term ambitions. Consult it when evaluating ideas, making product decisions or designing
capabilities across modules; use [docs/roadmap.md](docs/roadmap.md) for the provisional delivery
direction. Exercise judgment in light of the vision without treating exploratory ideas as
accepted decisions, superseding ADRs or independently authorizing implementation. Preserve the
vision's editorial purpose and ensure proposed capabilities and research directions are represented
in the backlog without assigning priorities or release commitments without the owner's direction.

**Documentation alignment rule:** On accepting an ADR, the same pull request — or an explicitly
scheduled bounded documentation follow-up before dependent code lands — must: (a) update directly
contradicted normative text (such as `docs/spec.md` or `AGENTS.md`); (b) add dated, scoped
`Partially superseded by` or `Amended by` notes in affected earlier ADRs naming the exact sections
and surviving rules, without changing original dates or historical rationale; (c) update
`docs/adr/README.md`; and (d) update the [consolidated decisions digest](docs/adr/DECISIONS.md).
A proposed ADR adds no such note to an earlier ADR; the notes come with its acceptance.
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
  digest is missing, and checks its status table and links mechanically, with
  `scripts/check-adr-rules.py` for the rules of this section. A pull request whose ADR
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
date, revision examined; it says so when there is no prompt file) and the coordinator's
verification notes. The report body stays as the
model wrote it, except for links.

## UI-first product design

The design sources, promotion cycle, creative design mandate,
[rules for justifying controls and reviewing the task](apps/ui/AGENTS.md#justify-the-controls-then-review-the-task),
visual review evidence, settings-window and CSS rules and UI checks are in
[apps/ui/AGENTS.md](apps/ui/AGENTS.md). Read it before any UI, tray or other visual change,
before work that adds, changes or should expose a capability a user reaches, and before
reviewing either, wherever the files live. The core owns authorization, persistence and system
actions. The [human-first rules](#human-first-workflows-and-product-wide-integration) below
stay here because they bind every slice, core and coordination included. Native builds and
captures follow the [native validation skill](.agents/skills/powertamer-native-validation/SKILL.md).

Start with the owner's needs and representative scenarios. Explore them in the shared Svelte
interface, review the workflow with the owner, then refine feasibility and contracts, implement
and verify the real capability, and explicitly promote each slice
([promotion cycle](apps/ui/AGENTS.md#design-sources-and-promotion)). Run focused feasibility
research earlier when it can resolve a design question. Use the historical mockup to identify
intent and compare alternatives. Record deliberate departures and owner decisions in the review.
Avoid exposing contract fields merely because they exist. Design navigation and cross-module
tasks early, independently of engineering implementation order.

**When two or more behaviors are good, offer them as a setting.** If different people or
situations genuinely need different behaviors, do not pick one for everyone: make the most
conservative one the default (the one that acts least, loses nothing and is easiest to undo) and
offer the others in the settings. Hesitation between designs is not enough: name the situation
each option serves, and drop any option that has none.

Put each setting at the simplest level that fits:

- **Normal, then advanced** (fine adjustment): available in the settings, whatever the mode.
- **Developer:** visible in the app only while developer mode is on
  ([ADR 0027](docs/adr/0027-developer-mode-gates-channel-switching.md)), like the developer options
  of Android. These settings help someone who works on PowerTamer or looks for a bug; neither an
  ordinary nor an advanced user would use them otherwise.
- **File only:** no control in the app. The most technical settings, changed with `pwrtmr set` or in
  the configuration file and validated by the core
  ([ADR 0035 §13](docs/adr/0035-command-line-client.md#13-settings-the-decisions-above-are-defaults)).

ADRs 0032, 0035, 0036 and 0041, and the ADR planned in #380, call the file-only settings
"advanced". Those stay file only; they do not move to the advanced level above.

Never place in developer mode a setting that an ordinary user may need. When developer mode is
turned off
([ADR 0027 §4](docs/adr/0027-developer-mode-gates-channel-switching.md#4-turning-it-off)), its
settings are hidden and return to their defaults, so none keeps acting unseen.

This never makes a safety, recovery or security mechanism optional, and does not replace an ADR
or the owner's direction where one is required.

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
  French catalog with the same keys and placeholders, both changed in the same pull request. Any
  other catalog may lack messages: when an English message is removed, or its arguments or meaning
  change, delete it there instead of waiting for a translation. No code, layout or check
  assumes left to right, the Latin alphabet, spaces between words or two plural forms
  ([ADR 0043](docs/adr/0043-any-script-and-lagging-translations.md)).
  The core sends codes and data to the window, never sentences.
- No new dependency without a demonstrated need, named in the pull request.
- Event-driven by default; bounded adaptive sampling only where Windows emits no notification ([ADR 0004](docs/adr/0004-tier-state-machine.md), spec principle 6).
- Read settings from Windows at the moment they matter; never hardcode a timeout or a device.
- The core runs without admin rights. Anything that needs elevation lives in the optional
  elevated helper.
- Keep machine-specific data out of the repository: no user names, local paths, serial numbers,
  monitor instance IDs or raw machine logs. Model hardware IDs are fine for discovery and redacted
  evidence, and in the v0.1 quirks table until #464 removes it
  ([ADR 0039](docs/adr/0039-per-instance-monitor-management.md)); no setting, default or setup
  step may target a particular machine or monitor. Diagnostic exports for a public issue follow the
  redaction in [ADR 0011](docs/adr/0011-monitor-capabilities.md#storage-and-privacy).
  `scripts/check-machine-data.py` checks this in CI and in the `.githooks/pre-push` hook (setup in
  its header); a deliberate match carries `machine-data: allow` and a reason.
- The owner's reference PC (its CPU, GPU, monitors and tools such as Process Lasso or Afterburner)
  appears only as an example or as measured evidence, labelled as such. It is never a default, a
  constant or an assumption in code, mockups or acceptance criteria: detect topology, devices,
  vendors and capabilities at runtime. Until #464 ships, model quirks help determine eligibility
  for protective Off on opted-in instances; after it, no model list does
  ([ADR 0039](docs/adr/0039-per-instance-monitor-management.md)), and the owner's own protection
  lives only in local settings, never in the repository or a build. When the exact instance is missing, owned recovery follows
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
  containment from inside the session. One exception: when the owner asks for it, the session may
  ask the running core to update PowerTamer through `pwrtmr` (ADR 0047 §5), and reports only the
  result that the core gives.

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
  `feat`, `fix`, `docs`, `adr`, `chore`, `proto`, `ci`, or Claude Code's `claude/<topic>`.
- Keep the primary checkout clean on `dev` or `main`. Worktree placement, syncing the primary
  checkout and post-merge or close cleanup are in
  [docs/agents/pr-workflow.md](docs/agents/pr-workflow.md). Read it at session start, before
  creating a worktree, and before merging or closing a pull request: a merge or close is not
  complete until that cleanup is done.
- Pull requests follow `.github/pull_request_template.md` and name the issues they advance
  (`Refs #N`) or close (`Closes #N`, only when every acceptance criterion is met), or say
  `No issue:` with a one-line reason; `scripts/check-pr-metadata.py` checks this in CI.
- A pull request may be stacked on another when it extends it: say so in its summary and never
  merge it before its base. Merge with a merge commit (no squash, no rebase-merge) so the stack
  stays valid. Merge the base without deleting its branch (no `gh pr merge --delete-branch`; the
  repository's automatic deletion of head branches stays off). Then retarget the pull request
  stacked directly on it to the merged pull request's base (usually `dev`), and only then delete
  the merged branch. Deleting a base branch through the CLI or the API makes GitHub close the
  pull requests that target it instead of retargeting them.
- Merging into `main` needs the owner's explicit approval for that pull request. With it, an agent
  may merge; without it, nobody does. Approval for one pull request does not extend to another, and
  auto-merge is never enabled without the owner asking. Never force-push, rewrite or reset `main`.
- A green CI is necessary, not sufficient, for merging into `dev`. The coordinator must make
  an explicit merge decision after independent critical review by an agent other than the author,
  considering the intended outcome, findings, available evidence, dependencies and the combined
  product. For visual or interaction changes, apply the
  [visual review rule](apps/ui/AGENTS.md#visual-review-evidence) and the
  [control and task review rule](apps/ui/AGENTS.md#justify-the-controls-then-review-the-task).
  Do not merge automatically because checks pass, and do not treat an author's self-review as
  independent.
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
- Windows, PowerShell, worktree and stacked-branch pitfalls met in this repository are collected
  in the [PR operations skill](.agents/skills/powertamer-pr-ops/SKILL.md).

## Issues and labels

GitHub issues are the only tracking system. Status, area and priority labels, milestones, the
"Ready" checklist, workstreams and sub-issues, and how an issue moves while its pull requests
merge are in [docs/agents/issues-and-labels.md](docs/agents/issues-and-labels.md). Read it
before you open, label, move or close an issue, and before you open or merge a pull request
that names one.
The whole open backlog is on one generated page, described in
[docs/backlog-index.md](docs/backlog-index.md).

## Delegation to other agents

- One writer at a time for overlapping files.
- A delegate's report is evidence, not a decision: the coordinator verifies its claims before
  anything enters an ADR or the spec.
- External hosts (Claude Code, Codex, etc.) delegating to Gemini through the Antigravity CLI
  (`agy`) follow [the agy skill](.agents/skills/agy/SKILL.md). Sessions already running inside
  Antigravity (Antigravity IDE or `agy` CLI, including orchestrator models) use Antigravity's
  native subagent capabilities instead of invoking `agy` recursively, unless the owner
  explicitly asks for the CLI harness.
- External hosts (Codex, Antigravity, etc.) delegating to Claude through the Claude Code CLI
  follow [the claude-cli-worker skill](.agents/skills/claude-cli-worker/SKILL.md). Sessions already
  running inside Claude Code use its native subagents, with the same exception.

## Build and test

The core (`powertamer`) is Windows-only at runtime; pure modules (event mapping, state tracking,
logging) test on any platform.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

UI checks, Node and pnpm pins and the deep-worktree `CARGO_TARGET_DIR` note: see
[apps/ui/AGENTS.md](apps/ui/AGENTS.md#build-and-test).

Mermaid diagrams are committed with the pictures drawn from them, because GitHub Mobile does not draw
Mermaid. After adding or editing one, run the two commands in
[tools/mermaid-render/README.md](tools/mermaid-render/README.md#after-editing-a-diagram); the `diagrams`
job of the CI gate checks the result. Research reports are left out.
