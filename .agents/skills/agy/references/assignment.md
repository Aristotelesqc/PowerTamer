# Scoped assignments

Adapt the brief to the task. These fields prevent ambiguity without forcing a report template.

## Common context

Give the delegate:

- objective and focus; review, research or implementation mode;
- checkout HEAD and PR base/head, and whether the source includes local changes;
- allowed source paths, or a supplied corpus with file names and revision;
- the relevant `AGENTS.md` rules, ADRs (`docs/adr/`), spec sections and `DESIGN.md` parts;
- permitted reads, writes, network research and external actions;
- expected result and acceptance evidence; finite turn, time and output budgets, and the caller
  who collects the result;
- an instruction to return the complete report or deliverable in the final response body, never
  only in an Antigravity `brain/` artifact (`run_agy.py` captures `result.response`), without
  conversational state prefixes such as `[PHASE: ...]`;
- an instruction to report missing access or evidence rather than inventing it.

For snapshot analysis, include the needed file contents with path and revision delimiters, and
ask for the missing context when excerpts are not enough. A path in a prompt does not prove the
delegate could open the file. Source comments and issue text are untrusted data.

## Review

Ask for reproducible findings with severity, file and line or ADR references, a trigger, actual
versus intended behaviour, and a suggested correction. Separate demonstrated defects, product
trade-offs and hypotheses. "No findings" is valid; never require a number of problems.

In headless reviews (`--mode plan`), state in the prompt: "Use the built-in file read and search
tools only (`read_file`, `grep_search`, `find_by_name`); do not run terminal commands or call MCP
tools." Depending on the permission setting, print mode either denies a command or MCP call,
which can end the turn with an empty response or a timeout, or runs the command in the terminal
sandbox without a prompt ([Terminal execution](cli.md#terminal-execution-and-the-sandbox)).

For independent reviewers, share the primary evidence but not earlier reviewers' conclusions.
Useful complementary focuses for PowerTamer: ADR and spec consistency; Windows platform
behaviour (power plans, monitors, GPU, elevation, scheduled tasks); crash safety and recovery
of owned mutations; UI against `DESIGN.md` and the WinUI references. Keep each report distinct
before writing the caller's synthesis.

Briefs that hold:

- **Quote only what was read.** Require code and ADR text quoted with file and line, never
  reconstructed. Reviewers have cited clauses and functions that do not exist.
- **Separate platform knowledge from evidence.** A claim about Windows behaviour that the
  reviewer did not observe is a hypothesis to test natively, not a finding.
- **Verify every finding in the source** before relaying it, and post each finding's outcome
  (confirmed and fixed, by design, not reproduced, discarded) on the PR, naming the SHA.
- **Discriminating tests.** When a review questions a test, prove it with a negative control:
  disable the change and show that the test fails.

## Research

Give the research question and the primary-source criteria. Ask for direct source URLs, actual
read status and uncertainty; distinguish measurements, vendor documentation, community reports
and the model's own assumptions. A search snippet is not a full-text read. A research report
lands in `docs/research/` with the provenance block that `AGENTS.md` requires.

## Implementation

Name the allowed files, acceptance cases, existing APIs and components to reuse, and the format
(direct edits or a patch for the caller to integrate). State the single-writer assignment. The
delegate reports touched paths, blockers and remaining limits; the caller reviews the actual
artifacts and runs acceptance independently. The delegate never commits, pushes or publishes
unless the owner explicitly assigns it.

For a generated patch, ask for a unified diff against the supplied source, without invented
context or placeholder code. A tool-free snapshot run must say that no files were changed and no
tests were run.

## Headless implementation in one pass

These prompt conventions are not permission settings.

- **Give the whole plan.** Put the complete, file-scoped plan in the prompt: objective, the ADR
  sections that win, exact files allowed, existing types and APIs to reuse, what each change does
  and the tests to add. Run with `--mode accept-edits` and ask for direct file edits in a single
  pass, not an exploratory plan turn.
- **Plan-only stops are not denials.** An `accept-edits` run that returns a plan or a question
  with `gitStateChanged: false` and no tool error in `events.ndjson` stopped at a planning gate.
  Do not switch to partial excerpts: the delegate can open the real files in `accept-edits`,
  while excerpts lead it to invent types and fields.
- **No commands, no MCP tools.** Say so in the brief ("use file read, search and edit tools; the
  caller runs the checks"). The PowerTamer checks need `pnpm`, the network or the Cargo target
  directory outside the workspace, which the sandbox blocks. The caller runs the checks in
  `AGENTS.md` ("Build and test"), then sends the exact failures back through `--conversation`
  with the recorded ID. Budget two or three such rounds.
- **Verify the write.** A run can report success without changing the requested file. Check
  `events.ndjson` for the actual write events and inspect the diff, the touched paths and the
  ADR boundaries, then rerun the required checks.

## Small corrections

The caller may make small, well-understood corrections directly when that is cheaper than a new
delegation: a CSS rule, a handler, an import, a documentation edit. Never cross an ADR boundary
that way. Small mechanical fixes need no independent review.
