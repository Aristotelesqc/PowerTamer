# Worktrees, sync and post-merge or close cleanup

These rules belong to the [repository AGENTS.md](../../AGENTS.md#pull-requests), which still
applies in full and links here. They were moved out of it unchanged to keep it short.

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
- **Post-merge and close cleanup.** Merging a pull request (or closing an abandoned one) is not
  complete until the merging agent or coordinator cleans up both remote and local state in this
  order:
  1. **Stacked pull requests first:** keep `gh pr merge --delete-branch` unused and repository
     auto-deletion off. Check whether any open pull request targets the merged branch; if so,
     retarget those pull requests to the merged pull request's base (usually `dev`) before
     deleting the remote branch.
  2. **Remote branch:** delete the merged or abandoned head branch on `origin` once no open pull
     request targets it. Never delete permanent branches (`main`, `dev`, `ui-screenshots`,
     `backlog`).
  3. **Local worktree and branch:** check `git status` in the associated local worktree first —
     never force-delete untracked user or research files blindly; move or confirm them with the
     owner first. Then remove the worktree (`git worktree remove <path>`), prune stale metadata
     (`git worktree prune`), and delete the local branch (`git branch -d <branch>`, or `-D` only
     for an explicitly abandoned branch).
  4. **Primary checkout sync:** after merging a pull request into `dev` or `main`, run
     `python scripts/sync-primary-checkout.py` to fast-forward local `dev`, `main`, and the primary
     checkout non-destructively to `origin`.
