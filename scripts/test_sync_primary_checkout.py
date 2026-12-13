#!/usr/bin/env python3
"""Unit tests for scripts/sync-primary-checkout.py (offline, stdlib only)."""

from __future__ import annotations

import contextlib
import importlib.util
import io
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch


def load_sync_module():
    script_path = Path(__file__).resolve().with_name("sync-primary-checkout.py")
    spec = importlib.util.spec_from_file_location("sync_primary_checkout", script_path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


SYNC = load_sync_module()


def _handle_remove_readonly(func, path, _exc_info) -> None:
    os.chmod(path, stat.S_IWRITE)
    func(path)


def rmtree_force(path: Path) -> None:
    if not path.exists():
        return
    shutil.rmtree(path, onerror=_handle_remove_readonly)


def git(cwd: Path, *args: str) -> str:
    proc = subprocess.run(
        ["git", "-C", str(cwd), *args],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"git {' '.join(args)} failed in {cwd} (rc={proc.returncode}):\n"
            f"stdout: {proc.stdout}\nstderr: {proc.stderr}"
        )
    return proc.stdout.strip()


def git_commit_file(repo: Path, rel_path: str, content: str, message: str) -> str:
    target = repo / rel_path
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(content, encoding="utf-8")
    git(repo, "add", rel_path)
    git(repo, "commit", "-m", message)
    return git(repo, "rev-parse", "HEAD")


class SyncPrimaryCheckoutTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp_root = Path(tempfile.mkdtemp(prefix="pt-sync-test-"))
        self.addCleanup(rmtree_force, self.temp_root)

        self.remote_bare = self.temp_root / "remote.git"
        self.publisher = self.temp_root / "publisher"
        self.primary = self.temp_root / "primary"
        self.worktrees_dir = self.temp_root / "worktrees"
        self.worktrees_dir.mkdir(parents=True, exist_ok=True)

        # Create bare remote with initial main and dev branches.
        subprocess.run(
            ["git", "init", "--bare", "--initial-branch=main", str(self.remote_bare)],
            check=True,
            capture_output=True,
            text=True,
        )
        subprocess.run(
            ["git", "clone", str(self.remote_bare), str(self.publisher)],
            check=True,
            capture_output=True,
            text=True,
        )
        self._configure_identity(self.publisher)

        self.initial_main_oid = git_commit_file(
            self.publisher, "README.md", "initial\n", "chore: initial commit"
        )
        git(self.publisher, "push", "-u", "origin", "main")

        git(self.publisher, "checkout", "-b", "dev")
        self.initial_dev_oid = git_commit_file(
            self.publisher, "AGENTS.md", "rules v1\n", "docs: initial rules"
        )
        git(self.publisher, "push", "-u", "origin", "dev")

        # Clone primary checkout on dev, plus a local main tracking branch.
        subprocess.run(
            ["git", "clone", "--branch", "dev", str(self.remote_bare), str(self.primary)],
            check=True,
            capture_output=True,
            text=True,
        )
        self._configure_identity(self.primary)
        git(self.primary, "branch", "main", "origin/main")

        # Create a linked worktree on a feature branch.
        self.linked_wt = self.worktrees_dir / "feature-a"
        git(self.primary, "worktree", "add", "-b", "feat/sample", str(self.linked_wt), "origin/dev")
        self._configure_identity(self.linked_wt)

    @staticmethod
    def _configure_identity(repo: Path) -> None:
        git(repo, "config", "user.name", "PowerTamer Test")
        git(repo, "config", "user.email", "test@example.invalid")

    def _run_sync(self, *args: str, cwd: Path | None = None) -> tuple[int, str, str]:
        stdout = io.StringIO()
        stderr = io.StringIO()
        target_cwd = cwd or self.primary
        with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            rc = SYNC.main(["--repo", str(target_cwd), *args])
        return rc, stdout.getvalue(), stderr.getvalue()

    def _advance_remote_branches(self) -> tuple[str, str]:
        git(self.publisher, "checkout", "main")
        new_main = git_commit_file(self.publisher, "README.md", "v2\n", "docs: advance main")
        git(self.publisher, "push", "origin", "main")

        git(self.publisher, "checkout", "dev")
        new_dev = git_commit_file(self.publisher, "AGENTS.md", "rules v2\n", "docs: advance dev")
        git(self.publisher, "push", "origin", "dev")
        return new_dev, new_main

    def test_fast_forwards_checked_out_dev_and_non_checked_out_main_from_linked_worktree(self) -> None:
        new_dev, new_main = self._advance_remote_branches()

        # Run from inside the linked worktree; primary checkout should still be discovered & synced.
        rc, out, err = self._run_sync(cwd=self.linked_wt)

        self.assertEqual(rc, 0, msg=f"stdout:\n{out}\nstderr:\n{err}")
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/dev"), new_dev)
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/main"), new_main)
        self.assertEqual(
            (self.primary / "AGENTS.md").read_text(encoding="utf-8"),
            "rules v2\n",
        )
        # Linked worktree stays untouched on its own branch and earlier commit.
        self.assertEqual(git(self.linked_wt, "rev-parse", "--abbrev-ref", "HEAD"), "feat/sample")
        self.assertEqual(git(self.linked_wt, "rev-parse", "HEAD"), self.initial_dev_oid)
        self.assertIn("SYNC_BRANCH dev:", out)
        self.assertIn("fast-forwarded", out)
        self.assertIn("SYNC_BRANCH main:", out)
        self.assertIn("updated-ref", out)
        self.assertIn("PRIMARY_CHECKOUT:", out)
        self.assertIn("branch=dev tracked_dirty=0 untracked=0", out)

    def test_creates_missing_local_integration_branch_safely(self) -> None:
        git(self.primary, "branch", "-D", "main")
        new_dev, new_main = self._advance_remote_branches()

        rc, out, err = self._run_sync(cwd=self.linked_wt)

        self.assertEqual(rc, 0, msg=f"stdout:\n{out}\nstderr:\n{err}")
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/main"), new_main)
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/dev"), new_dev)
        self.assertIn("SYNC_BRANCH main: (missing) ->", out)
        self.assertIn("(created)", out)

    def test_refuses_branch_checked_out_after_discovery(self) -> None:
        self._advance_remote_branches()
        git(self.primary, "fetch", "origin")
        primary, worktrees = SYNC.resolve_primary_worktree(self.primary)
        main_worktree = self.worktrees_dir / "main"
        git(self.primary, "worktree", "add", str(main_worktree), "main")

        result = SYNC.sync_branch(primary.path, worktrees, "origin", "main", check_only=False)

        self.assertFalse(result.ok, result)
        self.assertEqual(git(main_worktree, "rev-parse", "HEAD"), self.initial_main_oid)
        self.assertEqual(git(main_worktree, "status", "--porcelain"), "")

    def test_refuses_worktree_that_switched_branches_after_discovery(self) -> None:
        self._advance_remote_branches()
        git(self.primary, "fetch", "origin")
        primary, worktrees = SYNC.resolve_primary_worktree(self.primary)
        git(self.primary, "switch", "-c", "feat/other")

        result = SYNC.sync_branch(primary.path, worktrees, "origin", "dev", check_only=False)

        self.assertFalse(result.ok, result)
        self.assertEqual(result.action, "refused-checkout-changed", result)
        self.assertEqual(git(self.primary, "symbolic-ref", "HEAD"), "refs/heads/feat/other")
        self.assertEqual(git(self.primary, "rev-parse", "HEAD"), self.initial_dev_oid)
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/dev"), self.initial_dev_oid)
        self.assertEqual((self.primary / "AGENTS.md").read_text(encoding="utf-8"), "rules v1\n")

    def test_refuses_worktree_that_detached_after_discovery(self) -> None:
        self._advance_remote_branches()
        git(self.primary, "fetch", "origin")
        primary, worktrees = SYNC.resolve_primary_worktree(self.primary)
        git(self.primary, "switch", "--detach")

        result = SYNC.sync_branch(primary.path, worktrees, "origin", "dev", check_only=False)

        self.assertFalse(result.ok, result)
        self.assertEqual(result.action, "refused-checkout-changed", result)
        self.assertEqual(git(self.primary, "rev-parse", "HEAD"), self.initial_dev_oid)
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/dev"), self.initial_dev_oid)

    def test_merges_pinned_commit_when_remote_tracking_ref_moves(self) -> None:
        pinned_dev, _ = self._advance_remote_branches()
        git(self.primary, "fetch", "origin")
        newer_dev = git_commit_file(
            self.publisher, "AGENTS.md", "rules v3\n", "docs: advance dev again"
        )
        git(self.publisher, "push", "origin", "dev")
        run_git = SYNC.run_git

        def fetch_before_merge(repo_path, args):
            if args[0] == "merge":
                git(self.primary, "fetch", "origin")
            return run_git(repo_path, args)

        with patch.object(SYNC, "run_git", side_effect=fetch_before_merge):
            rc, out, err = self._run_sync("--no-fetch", "--branches", "dev")

        self.assertEqual(rc, 0, msg=f"stdout:\n{out}\nstderr:\n{err}")
        self.assertEqual(git(self.primary, "rev-parse", "refs/remotes/origin/dev"), newer_dev)
        self.assertEqual(git(self.primary, "rev-parse", "HEAD"), pinned_dev)
        self.assertEqual((self.primary / "AGENTS.md").read_text(encoding="utf-8"), "rules v2\n")

    def test_fetches_pinned_commit_when_remote_tracking_ref_moves(self) -> None:
        _, pinned_main = self._advance_remote_branches()
        git(self.primary, "fetch", "origin")
        git(self.publisher, "switch", "main")
        newer_main = git_commit_file(
            self.publisher, "AGENTS.md", "rules v3\n", "docs: advance main again"
        )
        git(self.publisher, "push", "origin", "main")
        run_git = SYNC.run_git

        def move_ref_before_local_fetch(repo_path, args):
            if args[0] == "fetch" and "." in args:
                git(self.primary, "fetch", "origin")
            return run_git(repo_path, args)

        with patch.object(SYNC, "run_git", side_effect=move_ref_before_local_fetch):
            rc, out, err = self._run_sync("--no-fetch", "--branches", "main")

        self.assertEqual(rc, 0, msg=f"stdout:\n{out}\nstderr:\n{err}")
        self.assertEqual(git(self.primary, "rev-parse", "refs/remotes/origin/main"), newer_main)
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/main"), pinned_main)

    def test_refuses_cleanly_when_primary_checkout_has_tracked_dirty_changes(self) -> None:
        self._advance_remote_branches()
        (self.primary / "AGENTS.md").write_text("local uncommitted edit\n", encoding="utf-8")

        rc, out, err = self._run_sync(cwd=self.linked_wt)

        self.assertNotEqual(rc, 0)
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/dev"), self.initial_dev_oid)
        self.assertEqual(
            (self.primary / "AGENTS.md").read_text(encoding="utf-8"),
            "local uncommitted edit\n",
        )
        self.assertIn("refused-dirty", out)
        self.assertIn("tracked_dirty=1", out)

    def test_refuses_cleanly_when_local_branch_diverged(self) -> None:
        new_dev, new_main = self._advance_remote_branches()
        # Create a local-only commit on main so local main diverges from origin/main.
        detached_work = self.worktrees_dir / "main-diverge"
        git(self.primary, "worktree", "add", str(detached_work), "main")
        self._configure_identity(detached_work)
        diverged_oid = git_commit_file(
            detached_work, "LOCAL_ONLY.txt", "diverged\n", "chore: local diverged commit"
        )
        git(self.primary, "worktree", "remove", str(detached_work))

        rc, out, err = self._run_sync(cwd=self.linked_wt)

        self.assertNotEqual(rc, 0)
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/main"), diverged_oid)
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/dev"), new_dev)
        self.assertNotEqual(diverged_oid, new_main)
        self.assertIn("SYNC_BRANCH main:", out)
        self.assertIn("refused-diverged", out)

    def test_preserves_untracked_files_and_reports_count(self) -> None:
        new_dev, new_main = self._advance_remote_branches()
        untracked_one = self.primary / "notes-local.txt"
        untracked_two = self.primary / "scratch" / "draft.md"
        untracked_one.write_text("keep me\n", encoding="utf-8")
        untracked_two.parent.mkdir(parents=True, exist_ok=True)
        untracked_two.write_text("keep me too\n", encoding="utf-8")

        rc, out, err = self._run_sync(cwd=self.linked_wt)

        self.assertEqual(rc, 0, msg=f"stdout:\n{out}\nstderr:\n{err}")
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/dev"), new_dev)
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/main"), new_main)
        self.assertEqual(untracked_one.read_text(encoding="utf-8"), "keep me\n")
        self.assertEqual(untracked_two.read_text(encoding="utf-8"), "keep me too\n")
        self.assertIn("tracked_dirty=0 untracked=2", out)

    def test_refuses_to_overwrite_ignored_file(self) -> None:
        git_commit_file(self.publisher, "local.txt", "upstream\n", "docs: add local path")
        git(self.publisher, "push", "origin", "dev")
        (self.primary / ".git" / "info" / "exclude").write_text("/local.txt\n", encoding="utf-8")
        ignored = self.primary / "local.txt"
        ignored.write_text("local data\n", encoding="utf-8")
        self.assertEqual(git(self.primary, "check-ignore", "local.txt"), "local.txt")

        rc, out, _ = self._run_sync("--branches", "dev", cwd=self.linked_wt)

        self.assertNotEqual(rc, 0, out)
        self.assertEqual(git(self.primary, "rev-parse", "HEAD"), self.initial_dev_oid)
        self.assertEqual(ignored.read_text(encoding="utf-8"), "local data\n")

    def test_check_mode_fetches_without_advancing_local_branches(self) -> None:
        new_dev, new_main = self._advance_remote_branches()

        rc_before, out_before, _ = self._run_sync("--check", cwd=self.linked_wt)
        self.assertNotEqual(rc_before, 0)
        self.assertIn("needs-ff", out_before)
        self.assertEqual(git(self.primary, "rev-parse", "refs/remotes/origin/dev"), new_dev)
        self.assertEqual(git(self.primary, "rev-parse", "refs/remotes/origin/main"), new_main)
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/dev"), self.initial_dev_oid)
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/main"), self.initial_main_oid)

        # Now actually sync, then --check should pass with 0.
        rc_sync, _, _ = self._run_sync("--no-fetch", cwd=self.linked_wt)
        self.assertEqual(rc_sync, 0)
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/dev"), new_dev)
        self.assertEqual(git(self.primary, "rev-parse", "refs/heads/main"), new_main)

        rc_after, out_after, _ = self._run_sync("--check", "--no-fetch", cwd=self.linked_wt)
        self.assertEqual(rc_after, 0)
        self.assertIn("up-to-date", out_after)

    def test_require_branch_and_require_clean_flags(self) -> None:
        rc_wrong_branch, _, err_wrong_branch = self._run_sync(
            "--no-fetch", "--require-branch", "main", cwd=self.linked_wt
        )
        self.assertNotEqual(rc_wrong_branch, 0)
        self.assertIn("expected 'main'", err_wrong_branch)

        (self.primary / "AGENTS.md").write_text("dirty\n", encoding="utf-8")
        rc_dirty, _, err_dirty = self._run_sync(
            "--no-fetch", "--require-branch", "dev", "--require-clean", cwd=self.linked_wt
        )
        self.assertNotEqual(rc_dirty, 0)
        self.assertIn("tracked dirty", err_dirty)


if __name__ == "__main__":
    unittest.main()
