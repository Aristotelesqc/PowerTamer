---
name: powertamer-pr-ops
description: Windows, PowerShell, git worktree and stacked-branch pitfalls met while preparing, testing, merging and cleaning up PowerTamer pull requests. Use before creating or removing worktrees, running UI geometry contracts locally, quoting commands in PowerShell, or cleaning up a merged stacked branch.
---

# PowerTamer pull request operations

The pull request rules are in [AGENTS.md](../../../AGENTS.md#pull-requests), and the worktree,
sync and cleanup rules in [docs/agents/pr-workflow.md](../../../docs/agents/pr-workflow.md);
where this skill and those files disagree, those files win. This skill only lists traps that
broke those steps in practice on the owner's Windows machine. Items marked *reported* come from
an agent session's own account and have not been reproduced from the repository history.

## Worktrees

- Run `git worktree list` and `git worktree prune` with full file system access, never inside a
  sandbox that cannot see the sibling `../PowerTamer-worktrees/` directory or tool-managed
  worktree directories. A worktree the sandbox cannot see looks deleted, and `prune` then removes
  its metadata from `.git/worktrees/`. *Reported.*
- On Windows, `git worktree remove` can leave a directory behind, typically an
  `apps/ui/node_modules` skeleton (locked files, pnpm links). Before removing a worktree, run
  `git status --untracked-files=all` in it and move any user or research file out. Delete a
  leftover directory only once `git worktree list` no longer shows it and you have looked inside
  it. *Reported.*

## PowerShell quoting

- Quote a bare `--` separator that must reach the program as `'--'`, as `apps/ui/AGENTS.md` and
  CI already do: `pnpm --dir apps/ui exec tauri build --no-bundle '--' --locked`. PowerShell and
  npm's `.ps1` shims can consume an unquoted `--`.
- Avoid `python -c "..."` with embedded double quotes: PowerShell's native argument passing can
  strip or split them. Put the code in a script file, or pipe a here-string to `python -`.
- Prefer directory flags (`git -C <path>`, `pnpm --dir`, `cargo --manifest-path`) to
  `Set-Location ...; ...` chains. Some agent hosts approve commands by their leading program, and a
  chain that starts with `Set-Location` is not matched. *Reported; depends on the host.*

## UI geometry contracts

- Locally, run only the contracts you need, one at a time:
  `pnpm --dir apps/ui run test:geometry -- --only <name|tag>` (see
  [the UI README](../../../apps/ui/README.md); the runner ignores a literal `--`, so either form
  works). A full local run has stalled on Windows; CI runs the
  full suite on `windows-latest`. *Stall reported, not reproduced.*
- Locate pages and controls through a stable attribute, not position (`nth()`): navigation order
  changes between profiles. #289 adds `data-route-id` to navigation items for this; until it
  lands, use the existing `data-ui-component`/`data-ui-slot` attributes or accessible names.

## Stacked branch cleanup

After a stacked pull request merges into its base feature branch (not `dev`), `git branch -d`
refuses the local branch because it is not merged into `dev` or `HEAD`. Do not reach for `-D`
blindly. Check that the local tip is contained in the merged head, which is the merge commit's
second parent:

```powershell
git merge-base --is-ancestor <local-branch> <merge-commit>^2
if ($LASTEXITCODE -eq 0) { git branch -D <local-branch> }
```

The stacked-merge order (merge the base, retarget, then delete) stays as in `AGENTS.md`.
