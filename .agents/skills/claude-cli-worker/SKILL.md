---
name: claude-cli-worker
description: Use when an external agent host (Codex, Antigravity, etc.) should hand a tightly scoped review, coding or debugging task to Claude through the Claude Code CLI (`claude -p`), or when the owner names Claude, Opus or Sonnet as the delegate. Do not trigger when already running inside Claude Code — use its native subagents instead unless the owner explicitly asks for the CLI harness.
---

# Claude CLI worker

Hand one bounded task to a headless Claude Code worker, then check the diff yourself. The worker's
report is evidence, not a decision: you own integration, acceptance and the final report. This
skill follows [AGENTS.md](../../../AGENTS.md); where they disagree, `AGENTS.md` wins.

Always start the worker through [run_claude.py](scripts/run_claude.py) (Python 3.10+, no
dependency). A bare `claude -p` can bill an API key without a message and has no limit per target.

## 1. Scope and ADR rules

1. Name the exact target files and the acceptance criteria. One writer per overlapping file.
2. Find the decisions that bear on the task in [DECISIONS.md](../../../docs/adr/DECISIONS.md), then
   read the ADR sections themselves with their amendments and supersessions. The digest alone
   authorizes nothing. Distill the non-negotiable `MUST` / `MUST NOT` rules, usually two to four,
   each with its source (`ADR 0012 §3`). If more bear on the task, keep them all or split the task.
3. Create a worktree for this worker alone. The worker reads the files on disk, so a review needs
   the reviewed commit checked out:

   ```text
   # implementation
   git worktree add ../PowerTamer-worktrees/<topic> -b <type>/<topic> origin/dev
   # review
   git worktree add --detach ../PowerTamer-worktrees/<topic> <reviewed commit>
   ```

4. Write the brief in English, saved as UTF-8, to `.claude-runs/<topic>.md` in the checkout you
   launch from, not in the worker's worktree, so that the run records outlive it. Git ignores that
   directory. Never put credentials, personal data or machine details in a brief.

```text
TASK: <objective, one or two sentences>
SOURCE: <branch and commit; for a review, the base commit to compare with>
TARGET FILES: <the same paths as --target; for a review, the files to read>
CONTEXT: <existing APIs to reuse, failing test or error, apps/ui/AGENTS.md for UI work>
NON-NEGOTIABLE ADR RULES:
- MUST: <rule> (ADR NNNN §N)
- MUST NOT: <rule> (ADR NNNN §N)
ACCEPTANCE: <observable result>
CONSTRAINTS: Change only the target files. Add no dependency, fallback or abstraction that was not
asked for. Do not commit, push or post. If something blocks the task, stop and say what.
REPORT: <implementation: files changed and why, what is unverified. Review: findings with severity,
file:line, trigger and suggested fix; "no findings" is a valid answer.>
```

The launcher adds the root `AGENTS.md`. The worker sees nothing else of your conversation.

## 2. Run

Review (default): reads, searches and runs read-only commands such as `git diff`; edits nothing.

```text
python .agents/skills/claude-cli-worker/scripts/run_claude.py --repo ../PowerTamer-worktrees/<topic> --prompt .claude-runs/<topic>.md --out .claude-runs/<topic>-01
```

Implementation: only the targets can be edited.

```text
python .agents/skills/claude-cli-worker/scripts/run_claude.py --repo ../PowerTamer-worktrees/<topic> --mode implement --target crates/<crate>/src/<file>.rs --target crates/<crate>/tests/ --allow-command "cargo test *" --prompt .claude-runs/<topic>.md --out .claude-runs/<topic>-01
```

- **Targets:** a file, or a directory ending in `/`. Pass `--target` once per path, no wildcards.
- **Commands:** none by default besides read-only ones. `--allow-command` lets the worker run a
  build or test and iterate on it. That runs project code, including what the worker just wrote,
  with your user's rights, so the target limit does not bind it. Allow only what the task needs.
- **Limits:** 15 turns, 3 USD (the CLI's own estimate) and 900 seconds. Raise them for a task that
  needs it, not to rescue one that drifts. Run it in the background if your host stops long commands.
- **Model:** `--model opus` by default; `sonnet` or a full ID also work. An alias means the newest
  model that the installed CLI knows, so an older CLI answers with an older model. `run.json`
  records the ID that answered.
- **Account:** the worker uses the OAuth account signed in on the machine, or the OAuth token in
  `CLAUDE_CODE_OAUTH_TOKEN` when that is set, and ignores API keys. If it stops for want of a
  sign-in, tell the owner, or let the CLI reach its sign-in and the network if your host's sandbox
  blocks them. Use `--auth api` only when the owner asks for API billing.
- **Host sandbox:** it can also hide Python itself, for example one installed in the user profile
  under Codex on Windows. Then ask your host to run this one command outside its sandbox.
- `--dry-run` checks the arguments and prints the command. `--help` lists the rest.

Exit code 0 means that the run finished with a report (`report.md` in the `--out` directory), HEAD
did not move and no file outside the targets changed. It says nothing about correctness. On any
other result, read `status`, `error`, `outOfScope` and `deniedCalls` in `run.json`, then
`stderr.log`. Files that git ignores are not compared, and a command you allowed can hide changes
from `git status`. Do not paste raw run records on GitHub: they hold local paths and whatever the
service answered.

## 3. Diff gate

Never accept the result on the report alone.

1. Read `git status --short`, `git diff` and every new file. `git diff` does not show new files.
2. Check the diff against each `MUST` / `MUST NOT` rule, one by one, and against the acceptance
   criteria. Look for scope creep: extra options, fallbacks, renames, weakened tests.
3. Run the checks in `AGENTS.md` and `apps/ui/AGENTS.md` for the touched area yourself. A report
   that says tests passed is not a test run. Verify each review finding in the source.
4. For a small, clear defect, fix it directly. If the worker drifted, look at what is in its
   worktree, remove that worktree and its branch, and start once more from a clean one with a
   corrected brief. Name the cause first. After a second failure, stop and report. Never clean up
   with `git checkout -- .`: it keeps new files and erases uncommitted work that may not be yours.
5. Commit, push and post yourself, under the [pull request rules](../../../AGENTS.md#pull-requests).
   State the model, the commit examined and what stays unverified. The worker's part as author does
   not replace the independent review. Remove a review worktree when you are done.
