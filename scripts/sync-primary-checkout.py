#!/usr/bin/env python3
"""Non-destructively sync the primary checkout and integration branches with origin.

Locates the repository's primary checkout dynamically via ``git worktree list
--porcelain`` so the script works identically whether invoked from the primary
checkout or from inside any linked worktree.

Safety guarantees:
- Never runs destructive commands (no ``reset --hard``, no ``clean``, no force
  branch updates).
- Refuses with a non-zero exit code if any target branch has diverged from
  the remote branch.
- Refuses to fast-forward a checked-out branch if its worktree has tracked
  changes (staged, unstaged, or unmerged).
- Preserves untracked files, including ignored files, and reports the count of
  non-ignored untracked files on the primary checkout.
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
from pathlib import Path
import subprocess
import sys
from typing import Sequence


class SyncError(RuntimeError):
    """Raised when repository discovery or git execution cannot continue."""


@dataclass(frozen=True)
class Worktree:
    path: Path
    head: str = ""
    branch: str | None = None
    is_detached: bool = False
    is_bare: bool = False
    is_prunable: bool = False


@dataclass(frozen=True)
class BranchSyncResult:
    branch: str
    action: str
    before_oid: str | None
    after_oid: str | None
    ok: bool
    detail: str = ""


@dataclass(frozen=True)
class HygieneReport:
    primary_path: Path
    root_branch: str
    tracked_dirty: int
    untracked_count: int


def run_git(repo_path: Path, args: Sequence[str]) -> subprocess.CompletedProcess[str]:
    """Run a git subcommand in ``repo_path`` without modifying its environment."""
    return subprocess.run(
        ["git", "-C", str(repo_path), *args],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )


def parse_worktrees(porcelain_output: str) -> list[Worktree]:
    """Parse ``git worktree list --porcelain`` output into ``Worktree`` entries."""
    entries: list[Worktree] = []
    current: dict[str, object] | None = None

    def flush() -> None:
        if current is None:
            return
        entries.append(
            Worktree(
                path=Path(str(current["path"])),
                head=str(current.get("head", "")),
                branch=current.get("branch") if isinstance(current.get("branch"), str) else None,
                is_detached=bool(current.get("is_detached", False)),
                is_bare=bool(current.get("is_bare", False)),
                is_prunable=bool(current.get("is_prunable", False)),
            )
        )

    for raw_line in porcelain_output.splitlines():
        line = raw_line.strip()
        if not line:
            flush()
            current = None
            continue
        if line.startswith("worktree "):
            flush()
            current = {"path": line[len("worktree ") :]}
            continue
        if current is None:
            continue
        if line.startswith("HEAD "):
            current["head"] = line[len("HEAD ") :]
        elif line.startswith("branch "):
            current["branch"] = line[len("branch ") :]
        elif line == "detached":
            current["is_detached"] = True
        elif line == "bare":
            current["is_bare"] = True
        elif line == "prunable" or line.startswith("prunable "):
            current["is_prunable"] = True

    flush()
    return entries


def resolve_primary_worktree(repo_path: Path) -> tuple[Worktree, list[Worktree]]:
    """Return ``(primary_worktree, all_worktrees)`` for the repository at ``repo_path``."""
    proc = run_git(repo_path, ["worktree", "list", "--porcelain"])
    if proc.returncode != 0:
        detail = proc.stderr.strip() or proc.stdout.strip() or "git worktree list failed"
        raise SyncError(f"Unable to locate git worktrees from '{repo_path}': {detail}")

    worktrees = parse_worktrees(proc.stdout)
    if not worktrees:
        raise SyncError(f"No worktrees reported for '{repo_path}'.")

    primary = worktrees[0]
    if primary.is_bare:
        raise SyncError(f"Primary repository '{primary.path.as_posix()}' is bare; expected a checkout.")
    return primary, worktrees


def resolve_commit_oid(repo_path: Path, ref: str) -> str | None:
    """Resolve ``ref`` to a full commit OID, or ``None`` if it does not exist."""
    proc = run_git(repo_path, ["rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}"])
    if proc.returncode != 0:
        return None
    oid = proc.stdout.strip()
    return oid or None


def is_ancestor(repo_path: Path, older_oid: str, newer_oid: str) -> bool:
    """Return ``True`` if ``older_oid`` is an ancestor of ``newer_oid``."""
    proc = run_git(repo_path, ["merge-base", "--is-ancestor", older_oid, newer_oid])
    if proc.returncode == 0:
        return True
    if proc.returncode == 1:
        return False
    detail = proc.stderr.strip() or proc.stdout.strip() or "merge-base failed"
    raise SyncError(f"Failed to check ancestry between {older_oid[:12]} and {newer_oid[:12]}: {detail}")


def worktree_tracked_dirty_count(wt_path: Path) -> int:
    """Count tracked dirty paths (staged, unstaged, or unmerged) in ``wt_path``."""
    proc = run_git(wt_path, ["status", "--porcelain=v1", "--untracked-files=no"])
    if proc.returncode != 0:
        detail = proc.stderr.strip() or proc.stdout.strip() or "git status failed"
        raise SyncError(f"Failed to inspect status of '{wt_path.as_posix()}': {detail}")
    return sum(1 for line in proc.stdout.splitlines() if line.strip())


def inspect_primary_hygiene(primary: Worktree) -> HygieneReport:
    """Inspect the primary checkout's current branch, tracked changes, and untracked files."""
    proc = run_git(primary.path, ["status", "--porcelain=v1", "--untracked-files=all"])
    if proc.returncode != 0:
        detail = proc.stderr.strip() or proc.stdout.strip() or "git status failed"
        raise SyncError(f"Failed to inspect primary checkout '{primary.path.as_posix()}': {detail}")

    tracked_dirty = 0
    untracked_count = 0
    for line in proc.stdout.splitlines():
        if not line:
            continue
        if line.startswith("?? "):
            untracked_count += 1
        else:
            tracked_dirty += 1

    if primary.branch and primary.branch.startswith("refs/heads/"):
        root_branch = primary.branch[len("refs/heads/") :]
    elif primary.is_detached:
        root_branch = "(detached)"
    else:
        root_branch = primary.branch or "(unknown)"

    return HygieneReport(
        primary_path=primary.path,
        root_branch=root_branch,
        tracked_dirty=tracked_dirty,
        untracked_count=untracked_count,
    )


def sync_branch(
    primary_path: Path,
    worktrees: Sequence[Worktree],
    remote: str,
    branch: str,
    check_only: bool,
) -> BranchSyncResult:
    """Non-destructively align ``refs/heads/<branch>`` with ``refs/remotes/<remote>/<branch>``."""
    local_ref = f"refs/heads/{branch}"
    remote_ref = f"refs/remotes/{remote}/{branch}"

    local_oid = resolve_commit_oid(primary_path, local_ref)
    remote_oid = resolve_commit_oid(primary_path, remote_ref)
    if remote_oid is None:
        return BranchSyncResult(
            branch=branch,
            action="error",
            before_oid=local_oid,
            after_oid=None,
            ok=False,
            detail=f"missing remote ref {remote}/{branch}",
        )

    checked_out = [wt for wt in worktrees if wt.branch == local_ref]
    if len(checked_out) > 1:
        return BranchSyncResult(
            branch=branch,
            action="error",
            before_oid=local_oid,
            after_oid=remote_oid,
            ok=False,
            detail=f"branch {branch} is checked out in multiple worktrees",
        )

    if local_oid is None and check_only:
        return BranchSyncResult(
            branch=branch,
            action="would-create",
            before_oid=None,
            after_oid=remote_oid,
            ok=False,
            detail=f"local branch {branch} does not exist",
        )

    if local_oid == remote_oid:
        return BranchSyncResult(
            branch=branch,
            action="up-to-date",
            before_oid=local_oid,
            after_oid=remote_oid,
            ok=True,
        )

    if local_oid is not None and not is_ancestor(primary_path, local_oid, remote_oid):
        return BranchSyncResult(
            branch=branch,
            action="refused-diverged",
            before_oid=local_oid,
            after_oid=remote_oid,
            ok=False,
            detail=(
                f"local {local_oid[:12]} has commits not in {remote}/{branch} ({remote_oid[:12]})"
            ),
        )

    if local_oid is not None and checked_out:
        wt = checked_out[0]
        if wt.is_prunable or not wt.path.exists():
            return BranchSyncResult(
                branch=branch,
                action="error",
                before_oid=local_oid,
                after_oid=remote_oid,
                ok=False,
                detail=f"checked-out worktree missing: {wt.path.as_posix()}",
            )
        dirty_count = worktree_tracked_dirty_count(wt.path)
        if dirty_count > 0:
            return BranchSyncResult(
                branch=branch,
                action="refused-dirty",
                before_oid=local_oid,
                after_oid=remote_oid,
                ok=False,
                detail=f"worktree {wt.path.as_posix()} has {dirty_count} tracked change(s)",
            )
        if check_only:
            return BranchSyncResult(
                branch=branch,
                action="needs-ff",
                before_oid=local_oid,
                after_oid=remote_oid,
                ok=False,
                detail=f"worktree {wt.path.as_posix()} behind {remote}/{branch}",
            )
        head = run_git(wt.path, ["symbolic-ref", "--quiet", "HEAD"])
        if (
            head.returncode != 0
            or head.stdout.strip() != local_ref
            or resolve_commit_oid(wt.path, "HEAD") != local_oid
        ):
            return BranchSyncResult(
                branch=branch,
                action="refused-checkout-changed",
                before_oid=local_oid,
                after_oid=remote_oid,
                ok=False,
                detail=f"worktree {wt.path.as_posix()} changed while preparing to sync {branch}",
            )
        proc = run_git(wt.path, ["merge", "--ff-only", "--no-overwrite-ignore", remote_oid])
        if proc.returncode != 0:
            return BranchSyncResult(
                branch=branch,
                action="error",
                before_oid=local_oid,
                after_oid=remote_oid,
                ok=False,
                detail=proc.stderr.strip() or proc.stdout.strip() or "git merge --ff-only failed",
            )
        verified = resolve_commit_oid(primary_path, local_ref)
        if verified != remote_oid:
            return BranchSyncResult(
                branch=branch,
                action="error",
                before_oid=local_oid,
                after_oid=verified,
                ok=False,
                detail=f"verification mismatch after fast-forwarding {branch}",
            )
        return BranchSyncResult(
            branch=branch,
            action="fast-forwarded",
            before_oid=local_oid,
            after_oid=verified,
            ok=True,
            detail=f"worktree {wt.path.as_posix()}",
        )

    if check_only:
        return BranchSyncResult(
            branch=branch,
            action="needs-ff",
            before_oid=local_oid,
            after_oid=remote_oid,
            ok=False,
            detail=f"behind {remote}/{branch}",
        )

    # Let Git refuse a destination branch that became checked out after discovery.
    proc = run_git(primary_path, ["fetch", "--no-write-fetch-head", ".", f"{remote_oid}:{local_ref}"])
    if proc.returncode != 0:
        return BranchSyncResult(
            branch=branch,
            action="error",
            before_oid=local_oid,
            after_oid=remote_oid,
            ok=False,
            detail=proc.stderr.strip() or proc.stdout.strip() or "git fetch from local repository failed",
        )
    verified = resolve_commit_oid(primary_path, local_ref)
    if verified != remote_oid:
        return BranchSyncResult(
            branch=branch,
            action="error",
            before_oid=local_oid,
            after_oid=verified,
            ok=False,
            detail=f"verification mismatch after fetching {remote}/{branch} into {branch}",
        )
    return BranchSyncResult(
        branch=branch,
        action="created" if local_oid is None else "updated-ref",
        before_oid=local_oid,
        after_oid=verified,
        ok=True,
    )


def format_branch_result(result: BranchSyncResult) -> str:
    before = result.before_oid[:12] if result.before_oid else "(missing)"
    after = result.after_oid[:12] if result.after_oid else "(missing)"
    line = f"SYNC_BRANCH {result.branch}: {before} -> {after} ({result.action})"
    if result.detail:
        line = f"{line} - {result.detail}"
    return line


def sync_repository(
    repo_path: Path,
    remote: str = "origin",
    branches: Sequence[str] = ("dev", "main"),
    fetch: bool = True,
    check_only: bool = False,
    require_branch: str | None = None,
    require_clean: bool = False,
) -> int:
    """Sync integration branches and report primary checkout hygiene.

    Returns 0 on success, or 1 if any branch refused/failed or a requested
    hygiene assertion failed.
    """
    primary, worktrees = resolve_primary_worktree(repo_path)

    if fetch:
        proc = run_git(primary.path, ["fetch", "--prune", remote])
        if proc.returncode != 0:
            detail = proc.stderr.strip() or proc.stdout.strip() or "git fetch failed"
            raise SyncError(f"Failed to fetch from '{remote}': {detail}")

    results = [
        sync_branch(
            primary_path=primary.path,
            worktrees=worktrees,
            remote=remote,
            branch=branch,
            check_only=check_only,
        )
        for branch in branches
    ]

    hygiene = inspect_primary_hygiene(primary)

    for result in results:
        print(format_branch_result(result))

    print(
        f"PRIMARY_CHECKOUT: path={hygiene.primary_path.as_posix()} "
        f"branch={hygiene.root_branch} tracked_dirty={hygiene.tracked_dirty} "
        f"untracked={hygiene.untracked_count}"
    )

    errors: list[str] = [r.detail or r.action for r in results if not r.ok]
    if require_branch is not None and hygiene.root_branch != require_branch:
        msg = (
            f"primary checkout is on '{hygiene.root_branch}', "
            f"expected '{require_branch}'"
        )
        errors.append(msg)
        print(f"ERROR: {msg}", file=sys.stderr)
    if require_clean and hygiene.tracked_dirty > 0:
        msg = f"primary checkout has {hygiene.tracked_dirty} tracked dirty path(s)"
        errors.append(msg)
        print(f"ERROR: {msg}", file=sys.stderr)

    return 1 if errors else 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description=(
            "Non-destructively fast-forward local integration branches and the "
            "primary checkout to match the remote."
        )
    )
    parser.add_argument(
        "--repo",
        type=Path,
        default=Path("."),
        help="Path inside the primary checkout or any linked worktree (default: current directory).",
    )
    parser.add_argument(
        "--remote",
        default="origin",
        help="Remote name to sync against (default: origin).",
    )
    parser.add_argument(
        "--branches",
        nargs="+",
        default=["dev", "main"],
        help="Local branch names to align with <remote>/<branch> (default: dev main).",
    )
    parser.add_argument(
        "--no-fetch",
        action="store_true",
        help="Skip 'git fetch --prune <remote>' and sync against existing remote-tracking refs.",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help=(
            "Inspect sync status without advancing local branches or updating worktree files. "
            "May fetch and prune remote-tracking refs unless --no-fetch is also given. "
            "Exits non-zero if any branch is missing, out of sync or diverged. "
            "Add --require-clean to also fail on tracked changes in an up-to-date primary checkout."
        ),
    )
    parser.add_argument(
        "--require-branch",
        default=None,
        help="Fail with non-zero exit if the primary checkout is not currently on this branch.",
    )
    parser.add_argument(
        "--require-clean",
        action="store_true",
        help="Fail with non-zero exit if the primary checkout has any tracked dirty paths.",
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        return sync_repository(
            repo_path=args.repo,
            remote=args.remote,
            branches=args.branches,
            fetch=not args.no_fetch,
            check_only=args.check,
            require_branch=args.require_branch,
            require_clean=args.require_clean,
        )
    except SyncError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
