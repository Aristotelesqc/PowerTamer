# PowerTamer: turn the consolidated audit into concrete repository changes

You are drafting changes for PowerTamer, a public Windows 11 power manager (Rust core, Tauri 2 /
Svelte 5 settings window). Everything you need is in this workspace, under `corpus/`. Read it
fully before writing. You cannot run commands, edit GitHub or open pull requests: the coordinator
applies your drafts after review. Write in English. Follow `corpus/main/AGENTS.md` (and the
pending version `corpus/branches/pr142-AGENTS.md`) for style, wrapping and rules.

## Sources

- `corpus/audit/`: the consolidated ChatGPT (GPT-6.2) + Gemini 4 Neon audit, as comments posted on
  issues and pull requests. `5.md` is the central synthesis, including withdrawn findings.
- `corpus/issues/`: current bodies, labels and milestones of the affected issues;
  `_open-issues.txt` lists every open issue with labels. The milestone `v0.1.0` holds the P0
  issues. Priority definitions are in `corpus/branches/pr142-AGENTS.md`.
- `corpus/adr/`: all ADRs on main, plus proposed 0007 (PR #130), 0016 (PR #132), 0017 (PR #145).
- `corpus/main/`: AGENTS.md, DESIGN.md, README, spec, releasing guide, LICENSE, manifests.
- `corpus/branches/`: pending versions of files in open PRs and PR bodies (#134 DESIGN.md, #140
  ADR index, #142 AGENTS.md).
- `corpus/workflows-main/` and `corpus/workflows-pr139/`: CI workflows on main and in PR #139.

## Owner-approved tasks

The owner approved all of the following. Ground every change in the audit comment it comes from
and in the ADRs; do not invent requirements the audit or ADRs do not support, and do not widen the
v0.1.0 scope. Where the audit and an ADR disagree, the ADR wins; say so.

**A. Issue acceptance updates.** For #135, #109, #37, #17 (with #13) and #38, draft a markdown
section to APPEND to each issue body, titled `## Acceptance update from the consolidated audit
(2026-12-05)`. Never rewrite existing text; where an existing criterion becomes wrong (for example
#135 "no mutation adapter is called"), state the replacement explicitly and quote the old line.
- #135: block new mutations but keep journal-authorized recovery/handback; states (entering/
  draining, observing, degraded recovery); whether keep-awake is in scope (leave as an explicit
  open question for the owner); the test list from the audit.
- #109: the physical capture protocol from the audit (what to record at each step, which
  distinctions to make, what conclusion to write if no usable handle exists).
- #37: split P0 headless baseline from later P1 statistical tier qualification.
- #17 and #13: the inhibitor-between-selection-and-Off case. Note the current fact: in v0.1 the
  DDC Off only follows a session lock, through PowerTamer's own timer
  (`build_lock_timer_command` in `crates/powertamer/src/core.rs`), and does not read other
  applications' display-required requests. Write the decision the owner must make and the tests.
- #38: align with the config implementation of PR #131 (the audit comment on #38 and #131).

**B. PR #134 (DESIGN.md Page Organization).** Draft exact edits to `corpus/branches/pr134-DESIGN.md`:
limits become defaults with documented exceptions (complex controls, accessibility scaling,
translations, safety notices); immediate commit for ordinary preferences only, with preview/
confirmation for hazardous hardware, calibration, coupled values and profile activation under
their ADRs; "quiet when normal" never hides degraded or unverified recovery. Give each edit as
an exact `old` text (copied verbatim, unique in the file) and `new` text.

**C. PR #142 (AGENTS.md).** Draft exact old/new edits to `corpus/branches/pr142-AGENTS.md`:
add `ci` to the branch types; add a documentation alignment rule (on accepting an ADR, the same
pull request or an explicitly scheduled follow-up updates directly contradicted normative text,
adds dated scoped "Partially superseded by" / "Amended by" notes in earlier ADRs naming the exact
sections and surviving rules, and updates the ADR index; distinguish "extends" from
"supersedes"; no code in the ADR pull request; README follows actual product status). Mention
milestones as a delivery dimension next to priorities (milestone `v0.1.0` = P0).

**D. ADR alignment pass.** List every place in the ADRs on main where a later accepted ADR
amends or supersedes an earlier one without a note in the earlier record, or where a note is
stale (the audit names ADR 0005 vs 0012, ADR 0004 vs 0013/0014, stale "proposed ADR 0011"
references in 0005/0006; verify them and find any others). For each, give the exact note text
and where it goes (exact `old` anchor text). Only for accepted ADRs; list what must wait for
#130/#132/#145 separately. Never change dates or historical rationale.

**E. Audit record.** Draft `docs/research/2026-12-05-consolidated-audit.md`: who audited, the
baseline commits, the consolidated findings with links to each issue/PR comment
(`https://github.com/Aristotelesqc/PowerTamer/issues/<n>#issuecomment-<id>`, ids are in the
corpus file headers), and above all the withdrawn findings with the ADR sections that answer
them, so a future agent does not raise them again. Concise; not normative.

**F. Required-check gate.** Branch protection on main will require status checks (#9), but the UI
and icon workflows are path-filtered, so a required job that does not run stays pending. Propose
the smallest robust design, as complete YAML based on the PR #139 workflows (keep their pinned
action SHAs; avoid new third-party actions if a `git diff`-based step works; least-privilege
`permissions`, `persist-credentials: false`). Name the single check the owner should mark
required, and explain how skipped workflows are handled.

**G. P0/P1 split.** For #11, #14, #16, #33, #37, #49, #56 and #57, classify each existing
acceptance criterion as P0 (needed for headless v0.1.0 per ADR 0009 and the milestone) or later
(P1+), quoting it. Draft the section to append to each body, titled `## Release split
(v0.1.0 vs later)`. Flag criteria you cannot classify.

**H. New issues.** Draft four issues (title, body with Context, Scope, Acceptance, Dependencies,
Expected evidence, suggested parent issue and labels; never set a priority, the owner does):
1. `SECURITY.md` and a derived threat-model guide (#47, #130).
2. A derived precedence and ownership guide with fixture references (#59, #132, #137).
3. Third-party licenses: inventory, `THIRD_PARTY_NOTICES.md`, release SBOM, license review of
   the components named in the audit comment on #57, against the project's license in
   `corpus/main/LICENSE`.
4. A reproducible hardware and performance validation guide (#37, #109).
Derived guides must link exact ADR sections and must not become competing normative specs.
Check `_open-issues.txt` first: if an existing issue already covers one, say so instead.

## Final response

Put the COMPLETE result in your final response, not in a brain/ artifact or any file. Use one
section per task, A to H, in order. For every edit give exact text the coordinator can apply
without guessing. End with a list of anything you could not ground in the sources, and every
point where you disagree with the audit, with the reason.
