#!/usr/bin/env python3
"""Unit tests for scripts/issue-status.py (offline, stdlib only)."""
from __future__ import annotations

import importlib.util
from pathlib import Path
import unittest
import urllib.parse

spec = importlib.util.spec_from_file_location("issue_status", Path(__file__).with_name("issue-status.py"))
status = importlib.util.module_from_spec(spec)
spec.loader.exec_module(status)

REPO = "Owner/Repo"


class FakeGitHub(status.GitHub):
    """In-memory repository: issues, pull requests, label events, sub-issues, comments."""

    def __init__(self):
        super().__init__("token", REPO)
        self.issues: dict[int, dict] = {}
        self.prs: list[dict] = []
        self.events: dict[int, list[dict]] = {}
        self.children: dict[int, list[dict]] = {}
        self.issue_comments: dict[int, list[dict]] = {}
        self.writes: list[tuple] = []

    def add_issue(self, number, labels=(), state="open", events=()):
        self.issues[number] = {"number": number, "state": state, "labels": [{"name": n} for n in labels]}
        self.events[number] = list(events)
        return self.issues[number]

    def add_pr(self, number, body, base="dev", head=None, state="open", draft=False, merged_at=None,
               association="OWNER", created_at="2026-12-10T00:00:00Z"):
        pr = {
            "number": number, "body": body, "state": state, "draft": draft, "merged_at": merged_at,
            "author_association": association, "created_at": created_at,
            "base": {"ref": base}, "head": {"ref": head or f"feat/topic-{number}"},
        }
        self.prs.append(pr)
        return pr

    def labels(self, number):
        return [label["name"] for label in self.issues[number]["labels"]]

    # Reads
    def default_branch(self):
        return "dev"

    def pull(self, number):
        return next(p for p in self.prs if p["number"] == number)

    def issue(self, number):
        return self.issues.get(number)

    def open_pulls(self):
        return [p for p in self.prs if p["state"] == "open"]

    def merged_into(self, branch, head=None):
        return [p for p in self.prs if p["base"]["ref"] == branch and p.get("merged_at")
                and (head is None or p["head"]["ref"] == head)]

    def issue_events(self, number):
        return self.events.get(number, [])

    def open_sub_issues(self, number):
        return [c for c in self.children.get(number, []) if c["state"] == "open"]

    def comments(self, number):
        return self.issue_comments.get(number, [])

    # Writes
    def write(self, method, path, body=None):
        self.writes.append((method, path, body))
        parts = path.split("/")
        if parts[0] == "issues" and parts[1] == "comments":
            for comments in self.issue_comments.values():
                for comment in comments:
                    if str(comment["id"]) == parts[2]:
                        comment["body"] = body["body"]
            return None
        number = int(parts[1])
        issue = self.issues[number]
        if method == "POST" and parts[2:] == ["labels"]:
            for name in body["labels"]:
                if name not in self.labels(number):
                    issue["labels"].append({"name": name})
        elif method == "DELETE" and parts[2] == "labels":
            name = urllib.parse.unquote(parts[3])
            issue["labels"] = [label for label in issue["labels"] if label["name"] != name]
        elif method == "PATCH" and len(parts) == 2:
            issue.update(body)
        elif method == "POST" and parts[2:] == ["comments"]:
            comments = self.issue_comments.setdefault(number, [])
            comments.append({"id": 1000 + len(comments), "body": body["body"]})
        return None


def labeled(name, at, kind="labeled"):
    return {"event": kind, "label": {"name": name}, "created_at": at}


class IssueRefs(unittest.TestCase):
    def test_keywords(self):
        self.assertEqual(status.issue_refs("Closes #12", REPO), {12: "closes"})
        self.assertEqual(status.issue_refs("Fixes #1\nResolved #2.\nfix: #3", REPO),
                         {1: "closes", 2: "closes", 3: "closes"})
        self.assertEqual(status.issue_refs("Refs #4\nPart of #5", REPO), {4: "refs", 5: "refs"})
        # Same keywords as check-pr-metadata.py, which rejects `Ref` and `References`.
        self.assertEqual(status.issue_refs("Ref #6\nreferences #7", REPO), {})

    def test_lists(self):
        self.assertEqual(status.issue_refs("Refs #3, #4 and #5", REPO), {3: "refs", 4: "refs", 5: "refs"})
        # Like GitHub, a closing keyword covers only the issue right after it.
        self.assertEqual(status.issue_refs("Closes #1, #2", REPO), {1: "closes"})
        self.assertEqual(status.issue_refs("Refs #4 (parent), #5", REPO), {4: "refs"})

    def test_closing_wins_over_refs(self):
        self.assertEqual(status.issue_refs("Refs #3\n\nCloses #3", REPO), {3: "closes"})

    def test_other_repositories_are_ignored(self):
        body = "Closes owner/repo#7\nRefs other/repo#8\nRefs https://github.com/Owner/Repo/issues/9"
        self.assertEqual(status.issue_refs(body, REPO), {7: "closes", 9: "refs"})

    def test_comments_and_code_do_not_count(self):
        body = "<!-- Closes #1 -->\n`Closes #2`\n```\nCloses #3\n```\nsee #4, prefixes #5"
        self.assertEqual(status.issue_refs(body, REPO), {})

    def test_template_placeholder(self):
        self.assertEqual(status.issue_refs("`Refs #…`, `Closes #…` only when …", REPO), {})


class StatusWhen(unittest.TestCase):
    def test_status_in_force_at_the_moment(self):
        events = [
            labeled("status:ready", "2026-12-01T00:00:00Z"),
            labeled("status:in-progress", "2026-12-02T00:00:00Z"),
            labeled("status:ready", "2026-12-02T00:00:00Z", "unlabeled"),
            labeled("status:review", "2026-12-05T00:00:00Z"),
        ]
        self.assertEqual(status.status_when(events, "2026-12-04T00:00:00Z"), "status:in-progress")
        self.assertEqual(status.status_when(events, "2026-12-01T12:00:00Z"), "status:ready")

    def test_falls_back_to_last_restorable_then_backlog(self):
        events = [
            labeled("status:ready", "2026-12-01T00:00:00Z"),
            labeled("status:ready", "2026-12-02T00:00:00Z", "unlabeled"),
            labeled("status:review", "2026-12-02T00:00:00Z"),
        ]
        self.assertEqual(status.status_when(events, "2026-12-03T00:00:00Z"), "status:ready")
        self.assertEqual(status.status_when([], "2026-12-03T00:00:00Z"), "status:backlog")

    def test_blocked_and_verified_are_never_given_back(self):
        events = [labeled("status:blocked", "2026-12-01T00:00:00Z")]
        self.assertEqual(status.status_when(events, "2026-12-03T00:00:00Z"), "status:backlog")


class Opened(unittest.TestCase):
    def test_ready_pull_request_sets_review(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:ready", "area:ui", "priority:p1"])
        pr = gh.add_pr(10, "Closes #1")
        status.sync(gh, "opened", pr, "dev")
        self.assertEqual(gh.labels(1), ["area:ui", "priority:p1", "status:review"])

    def test_push_after_a_conflict_sets_review(self):
        # GitHub runs no pull_request workflow while a pull request has a merge conflict, so the
        # push that resolves it is the first event the workflow sees.
        gh = FakeGitHub()
        gh.add_issue(1, ["status:ready"])
        pr = gh.add_pr(10, "Closes #1")
        status.sync(gh, "synchronize", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:review"])

    def test_draft_sets_in_progress_unless_another_pr_awaits_review(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:ready"])
        draft = gh.add_pr(10, "Refs #1", draft=True)
        status.sync(gh, "opened", draft, "dev")
        self.assertEqual(gh.labels(1), ["status:in-progress"])
        gh.add_pr(11, "Refs #1")
        status.sync(gh, "converted_to_draft", draft, "dev")
        self.assertEqual(gh.labels(1), ["status:review"])

    def test_human_decisions_and_closed_issues_are_left_alone(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:blocked"])
        gh.add_issue(2, ["status:verified"])
        gh.add_issue(3, ["status:ready"], state="closed")
        pr = gh.add_pr(10, "Refs #1, #2, #3")
        status.sync(gh, "opened", pr, "dev")
        self.assertEqual(gh.writes, [])

    def test_outsider_pull_request_changes_nothing(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:ready"])
        pr = gh.add_pr(10, "Closes #1", association="CONTRIBUTOR")
        status.sync(gh, "opened", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:ready"])

    def test_promotion_is_ignored(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:in-progress"])
        pr = gh.add_pr(10, "Refs #1", base="main", head="dev")
        status.sync(gh, "opened", pr, "dev")
        self.assertEqual(gh.writes, [])

    def test_pull_request_number_is_not_an_issue(self):
        gh = FakeGitHub()
        gh.issues[5] = {"number": 5, "state": "open", "labels": [], "pull_request": {}}
        pr = gh.add_pr(10, "Refs #5")
        status.sync(gh, "opened", pr, "dev")
        self.assertEqual(gh.writes, [])

    def test_same_status_writes_nothing(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"])
        pr = gh.add_pr(10, "Refs #1")
        status.sync(gh, "edited", pr, "dev")
        self.assertEqual(gh.writes, [])


class RefsScope(unittest.TestCase):
    def test_refs_leaves_backlog_unplanned_and_parents_alone(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:backlog"])
        gh.add_issue(2, [])
        parent = gh.add_issue(3, ["status:in-progress"])
        parent["sub_issues_summary"] = {"total": 4, "completed": 1}
        pr = gh.add_pr(10, "Refs #1, #2, #3")
        status.sync(gh, "opened", pr, "dev")
        self.assertEqual(gh.writes, [])

    def test_closing_moves_backlog_and_parents(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:backlog"])
        parent = gh.add_issue(3, ["status:in-progress"])
        parent["sub_issues_summary"] = {"total": 4, "completed": 4}
        pr = gh.add_pr(10, "Closes #1\nCloses #3")
        status.sync(gh, "opened", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:review"])
        self.assertEqual(gh.labels(3), ["status:review"])

    def test_a_refs_pull_request_does_not_hold_review_it_did_not_give(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"], events=[labeled("status:backlog", "2026-12-01T00:00:00Z")])
        gh.add_pr(11, "Refs #1")
        pr = gh.add_pr(10, "Closes #1", state="closed", created_at="2026-12-10T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:backlog"])


class MergedIntoDev(unittest.TestCase):
    def test_refs_goes_back_to_in_progress(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"])
        pr = gh.add_pr(10, "Refs #1", state="closed", merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:in-progress"])

    def test_refs_stays_review_while_another_pr_is_open(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"])
        gh.add_pr(11, "Refs #1")
        pr = gh.add_pr(10, "Refs #1", state="closed", merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:review"])

    def test_closes_is_left_to_github(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"])
        pr = gh.add_pr(10, "Closes #1", state="closed", merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.writes, [])

    def test_stack_reaching_dev_closes_and_moves_its_issues(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"])
        gh.add_issue(2, ["status:review"])
        gh.add_issue(3, ["status:blocked"])
        # #12 was merged into #11's branch, which was merged into #10's branch.
        gh.add_pr(12, "Closes #1", base="feat/middle", head="feat/top", state="closed",
                  merged_at="2026-12-10T00:00:00Z")
        gh.add_pr(11, "Refs #2\nCloses #3", base="feat/bottom", head="feat/middle", state="closed",
                  merged_at="2026-12-11T00:00:00Z")
        pr = gh.add_pr(10, "Refs #99", base="dev", head="feat/bottom", state="closed",
                       merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.issues[1]["state"], "closed")
        self.assertEqual(gh.labels(1), [])
        self.assertIn("through #10", gh.issue_comments[1][0]["body"])
        self.assertEqual(gh.labels(2), ["status:in-progress"])
        # A closing keyword closes even a blocked issue, as GitHub would on `dev`.
        self.assertEqual(gh.issues[3]["state"], "closed")

    def test_pull_requests_merged_after_the_base_are_not_part_of_the_stack(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"])
        gh.add_pr(12, "Closes #1", base="feat/bottom", head="feat/late", state="closed",
                  merged_at="2026-12-13T00:00:00Z")
        pr = gh.add_pr(10, "Refs #99", base="dev", head="feat/bottom", state="closed",
                       merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.issues[1]["state"], "open")

    def test_parent_with_open_sub_issues_stays_open(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"])
        gh.children[1] = [{"number": 4, "title": "Slice", "state": "open"}]
        gh.add_pr(12, "Closes #1", base="feat/bottom", head="feat/top", state="closed",
                  merged_at="2026-12-10T00:00:00Z")
        pr = gh.add_pr(10, "No issue: stack base", base="dev", head="feat/bottom", state="closed",
                       merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.issues[1]["state"], "open")
        self.assertEqual(gh.labels(1), ["status:in-progress"])
        self.assertIn("#4 Slice", gh.issue_comments[1][0]["body"])
        # A second run edits the same comment instead of adding one.
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(len(gh.issue_comments[1]), 1)

    def test_hotfix_into_main_closes(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"])
        pr = gh.add_pr(10, "Closes #1", base="main", head="fix/crash", state="closed",
                       merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.issues[1]["state"], "closed")


    def test_kept_open_parent_keeps_a_human_status(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:blocked"])
        gh.children[1] = [{"number": 4, "title": "Slice", "state": "open"}]
        gh.add_pr(12, "Closes #1", base="feat/bottom", head="feat/top", state="closed",
                  merged_at="2026-12-10T00:00:00Z")
        pr = gh.add_pr(10, "No issue: stack base", base="dev", head="feat/bottom", state="closed",
                       merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:blocked"])
        self.assertEqual(gh.issues[1]["state"], "open")

    def test_parent_closed_by_github_with_open_sub_issues_leaves_review(self):
        gh = FakeGitHub()
        parent = gh.add_issue(1, ["status:review"])
        parent["sub_issues_summary"] = {"total": 2, "completed": 1}
        gh.children[1] = [{"number": 4, "title": "Slice", "state": "open"}]
        pr = gh.add_pr(10, "Closes #1", state="closed", merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:in-progress"])
        self.assertNotIn("closed", [w[2].get("state") for w in gh.writes if w[2]])

    def test_a_head_that_reaches_dev_twice_handles_only_the_new_merges(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:ready"])  # reopened by the owner after the first merge
        gh.add_issue(2, ["status:review"])
        gh.add_pr(12, "Closes #1", base="feat/bottom", head="feat/old", state="closed",
                  merged_at="2026-12-01T00:00:00Z")
        gh.add_pr(9, "Refs #50", base="dev", head="feat/bottom", state="closed",
                  merged_at="2026-12-02T00:00:00Z")
        gh.add_pr(13, "Refs #2", base="feat/bottom", head="feat/new", state="closed",
                  merged_at="2026-12-05T00:00:00Z")
        # Bringing the branch up to date from dev names nothing.
        gh.add_pr(14, "Closes #1", base="feat/bottom", head="dev", state="closed",
                  merged_at="2026-12-06T00:00:00Z")
        pr = gh.add_pr(10, "Refs #50", base="dev", head="feat/bottom", state="closed",
                       merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.issues[1]["state"], "open")
        self.assertEqual(gh.labels(1), ["status:ready"])
        self.assertEqual(gh.labels(2), ["status:in-progress"])

    def test_stack_reads_only_trusted_authors(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"])
        gh.add_pr(12, "Closes #1", base="feat/bottom", head="feat/top", state="closed",
                  merged_at="2026-12-10T00:00:00Z", association="CONTRIBUTOR")
        pr = gh.add_pr(10, "Refs #50", base="dev", head="feat/bottom", state="closed",
                       merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.issues[1]["state"], "open")

    def test_refs_in_a_hotfix(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"])
        pr = gh.add_pr(10, "Refs #1", base="main", head="fix/crash", state="closed",
                       merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:in-progress"])


class MergedIntoStack(unittest.TestCase):
    def test_in_progress_while_the_base_pull_request_is_a_draft(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"])
        gh.add_pr(20, "Refs #50", base="dev", head="feat/bottom", draft=True)
        pr = gh.add_pr(21, "Refs #1", base="feat/bottom", head="feat/top", state="closed",
                       merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:in-progress"])

    def test_review_while_the_base_pull_request_is_open(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"])
        gh.add_issue(2, ["status:review"])
        gh.add_pr(20, "Refs #50", base="dev", head="feat/bottom")
        pr = gh.add_pr(21, "Closes #1\nRefs #2", base="feat/bottom", head="feat/top", state="closed",
                       merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:review"])
        self.assertEqual(gh.labels(2), ["status:review"])
        self.assertEqual(gh.issues[1]["state"], "open")

    def test_in_progress_when_no_pull_request_carries_the_base(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"])
        pr = gh.add_pr(21, "Closes #1", base="feat/bottom", head="feat/top", state="closed",
                       merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:in-progress"])
        self.assertEqual(gh.issues[1]["state"], "open")


class OtherActions(unittest.TestCase):
    def test_reopened_and_ready_for_review_set_review(self):
        for action in ("reopened", "ready_for_review"):
            gh = FakeGitHub()
            gh.add_issue(1, ["status:in-progress"])
            pr = gh.add_pr(10, "Refs #1")
            status.sync(gh, action, pr, "dev")
            self.assertEqual(gh.labels(1), ["status:review"], action)

    def test_edited_on_a_closed_pull_request_does_nothing(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:ready"])
        pr = gh.add_pr(10, "Closes #1", state="closed", merged_at="2026-12-12T00:00:00Z")
        status.sync(gh, "edited", pr, "dev")
        self.assertEqual(gh.writes, [])


class ClosedUnmerged(unittest.TestCase):
    def test_gives_back_the_status_from_before_the_pull_request(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"], events=[
            labeled("status:ready", "2026-12-01T00:00:00Z"),
            labeled("status:review", "2026-12-10T00:00:05Z"),
            labeled("status:ready", "2026-12-10T00:00:05Z", "unlabeled"),
        ])
        pr = gh.add_pr(10, "Closes #1", state="closed", created_at="2026-12-10T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:ready"])

    def test_after_a_partial_merge_goes_back_to_in_progress(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"], events=[
            labeled("status:ready", "2026-12-01T00:00:00Z"),
            labeled("status:review", "2026-12-02T00:00:00Z"),
            labeled("status:in-progress", "2026-12-03T00:00:00Z"),
            labeled("status:review", "2026-12-10T00:00:05Z"),
            labeled("status:in-progress", "2026-12-10T00:00:05Z", "unlabeled"),
        ])
        pr = gh.add_pr(10, "Refs #1", state="closed", created_at="2026-12-10T00:00:00Z")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:in-progress"])

    def test_no_history_gives_backlog(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"])
        pr = gh.add_pr(10, "Refs #1", state="closed")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:backlog"])

    def test_a_status_changed_by_hand_is_kept(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:ready"])
        pr = gh.add_pr(10, "Refs #1", state="closed")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.writes, [])

    def test_another_open_pull_request_keeps_review(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"], events=[labeled("status:ready", "2026-12-01T00:00:00Z")])
        gh.add_pr(11, "Closes #1")
        pr = gh.add_pr(10, "Refs #1", state="closed")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:review"])

    def test_closed_draft_gives_back_its_in_progress(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:in-progress"], events=[labeled("status:ready", "2026-12-01T00:00:00Z")])
        pr = gh.add_pr(10, "Refs #1", state="closed", draft=True)
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.labels(1), ["status:ready"])

    def test_outsider_closed_changes_nothing(self):
        gh = FakeGitHub()
        gh.add_issue(1, ["status:review"])
        pr = gh.add_pr(10, "Refs #1", state="closed", association="NONE")
        status.sync(gh, "closed", pr, "dev")
        self.assertEqual(gh.writes, [])


class Main(unittest.TestCase):
    def test_reads_the_event_file_and_the_pull_request_again(self):
        import json, os, tempfile
        from unittest import mock
        gh = FakeGitHub()
        gh.add_issue(1, ["status:ready"])
        gh.add_pr(10, "Closes #1")  # current body; the event still has the old one
        event = {"action": "edited", "pull_request": {"number": 10, "body": "nothing"},
                 "repository": {"default_branch": "dev"}}
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as handle:
            json.dump(event, handle)
        env = {"GITHUB_EVENT_PATH": handle.name, "GITHUB_TOKEN": "t", "GITHUB_REPOSITORY": REPO}
        try:
            with mock.patch.dict(os.environ, env), mock.patch.object(status, "GitHub", lambda *a, **k: gh):
                self.assertEqual(status.main(["sync"]), 0)
        finally:
            os.unlink(handle.name)
        self.assertEqual(gh.labels(1), ["status:review"])


class DryRun(unittest.TestCase):
    def test_dry_run_prints_instead_of_writing(self):
        gh = status.GitHub("token", REPO, dry_run=True)
        gh.request = lambda *args, **kwargs: self.fail("dry run must not call the API for writes")
        self.assertIsNone(gh.write("POST", "issues/1/labels", {"labels": ["status:review"]}))


if __name__ == "__main__":
    unittest.main()
