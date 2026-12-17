#!/usr/bin/env python3
"""Unit tests for scripts/issue-hygiene.py (offline, stdlib only)."""
from __future__ import annotations

import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location("issue_hygiene", Path(__file__).with_name("issue-hygiene.py"))
hygiene = importlib.util.module_from_spec(spec)
spec.loader.exec_module(hygiene)


def issue(labels, body="", parent=None):
    data = {"number": 9, "labels": [{"name": name} for name in labels], "body": body}
    if parent is not None:
        data["parent_issue_url"] = f"https://api.github.com/repos/o/r/issues/{parent}"
    return data


class LabelFindings(unittest.TestCase):
    def test_clean_issue_passes(self):
        self.assertEqual(hygiene.label_findings(issue(["status:backlog", "area:ui"])), [])

    def test_missing_and_duplicate_status(self):
        self.assertIn("none", hygiene.label_findings(issue(["area:ui"]))[0])
        findings = hygiene.label_findings(issue(["status:ready", "status:blocked", "area:ui"]))
        self.assertIn("status:ready, status:blocked", findings[0])

    def test_missing_area(self):
        self.assertEqual(hygiene.label_findings(issue(["status:ready"])), ["needs at least one area: label"])

    def test_sub_issue_names_its_parent(self):
        self.assertEqual(hygiene.label_findings(issue(["status:ready", "area:ui"], "Text\n\nParent #5\n", 5)), [])
        self.assertEqual(hygiene.label_findings(issue(["status:ready", "area:ui"], "**Parent:** #5", 5)), [])
        self.assertEqual(hygiene.label_findings(issue(["status:ready", "area:ui"], "The engine of #5.", 5)), [])
        findings = hygiene.label_findings(issue(["status:ready", "area:ui"], "Parent #50 and ##5", 5))
        self.assertEqual(len(findings), 1)
        self.assertIn("Parent #5", findings[0])

    def test_priority_labels_are_ignored(self):
        self.assertEqual(hygiene.label_findings(issue(["status:backlog", "area:core", "priority:p1"])), [])


class ClosedParent(unittest.TestCase):
    def test_closed_parent_with_open_children(self):
        finding = hygiene.closed_parent_finding({"state": "closed", "sub_issues_summary": {"total": 3, "completed": 1}})
        self.assertIn("2 open", finding)

    def test_open_or_finished_parents_pass(self):
        self.assertIsNone(hygiene.closed_parent_finding({"state": "open", "sub_issues_summary": {"total": 3, "completed": 1}}))
        self.assertIsNone(hygiene.closed_parent_finding({"state": "closed", "sub_issues_summary": {"total": 3, "completed": 3}}))
        self.assertIsNone(hygiene.closed_parent_finding({"state": "closed"}))


class BlockedSince(unittest.TestCase):
    def event(self, kind, name, at):
        return {"event": kind, "label": {"name": name}, "created_at": at}

    def test_latest_labeling_wins(self):
        events = [
            self.event("labeled", "status:blocked", "2026-12-01T00:00:00Z"),
            self.event("unlabeled", "status:blocked", "2026-12-02T00:00:00Z"),
            self.event("labeled", "area:ui", "2026-12-03T00:00:00Z"),
            self.event("labeled", "status:blocked", "2026-12-04T00:00:00Z"),
        ]
        self.assertEqual(hygiene.blocked_since(events), "2026-12-04T00:00:00Z")

    def test_unlabeled_clears(self):
        events = [
            self.event("labeled", "status:blocked", "2026-12-01T00:00:00Z"),
            self.event("unlabeled", "status:blocked", "2026-12-02T00:00:00Z"),
        ]
        self.assertIsNone(hygiene.blocked_since(events))


class ReopenComment(unittest.TestCase):
    def test_lists_every_open_sub_issue(self):
        text = hygiene.open_sub_issue_comment([{"number": 9, "title": "A"}, {"number": 10, "title": "B"}])
        self.assertTrue(text.startswith(hygiene.COMMENT_MARKER))
        self.assertIn("- #9 A", text)
        self.assertIn("- #10 B", text)



class FakeGitHub:
    def __init__(self, issue, children, comments=()):
        self.issue, self.children, self.comments, self.calls = issue, children, list(comments), []

    def request(self, method, path, body=None):
        self.calls.append((method, path, body))
        return self.issue if method == "GET" else None

    def paged(self, path):
        return self.comments if path.endswith("/comments") else self.children


class OnClosed(unittest.TestCase):
    def test_reopens_parent_with_open_children(self):
        gh = FakeGitHub(
            {"state": "closed", "labels": [{"name": "status:verified"}]},
            [{"number": 10, "title": "A", "state": "open"}, {"number": 11, "title": "B", "state": "closed"}],
        )
        hygiene.on_closed(gh, 9)
        self.assertIn(("PATCH", "issues/9", {"state": "open"}), gh.calls)
        posted = [c for c in gh.calls if c[0] == "POST"]
        self.assertEqual(len(posted), 1)
        self.assertIn("#10 A", posted[0][2]["body"])
        self.assertNotIn("#11", posted[0][2]["body"])
        self.assertFalse(any(method == "DELETE" for method, _, _ in gh.calls))

    def test_updates_its_earlier_comment(self):
        gh = FakeGitHub(
            {"state": "closed", "labels": []},
            [{"number": 10, "title": "A", "state": "open"}],
            comments=[{"id": 77, "body": hygiene.COMMENT_MARKER + " old"}],
        )
        hygiene.on_closed(gh, 9)
        self.assertTrue(any(c[:2] == ("PATCH", "issues/comments/77") for c in gh.calls))
        self.assertFalse(any(c[0] == "POST" for c in gh.calls))

    def test_removes_status_labels_otherwise(self):
        gh = FakeGitHub({"state": "closed", "labels": [{"name": "status:review"}, {"name": "area:ui"}]}, [])
        hygiene.on_closed(gh, 9)
        self.assertEqual(
            [c[:2] for c in gh.calls if c[0] == "DELETE"], [("DELETE", "issues/9/labels/status%3Areview")]
        )

    def test_issue_reopened_before_the_job_is_left_alone(self):
        gh = FakeGitHub({"state": "open", "labels": [{"name": "status:review"}]}, [])
        hygiene.on_closed(gh, 9)
        self.assertEqual([c[0] for c in gh.calls], ["GET"])


class BlockedReason(unittest.TestCase):
    LABELED = "2026-12-10T12:00:00Z"

    def test_comment_just_before_the_label_counts(self):
        comments = [{"created_at": "2026-12-10T11:55:00Z"}]
        self.assertFalse(hygiene.blocked_without_reason({"created_at": "2026-12-01T00:00:00Z"}, self.LABELED, comments))

    def test_old_comment_does_not_count(self):
        comments = [{"created_at": "2026-12-09T12:00:00Z"}]
        self.assertTrue(hygiene.blocked_without_reason({"created_at": "2026-12-01T00:00:00Z"}, self.LABELED, comments))

    def test_new_issue_opened_blocked_with_a_body(self):
        issue = {"created_at": "2026-12-10T11:59:00Z", "body": "Blocked on the driver update."}
        self.assertFalse(hygiene.blocked_without_reason(issue, self.LABELED, []))
        self.assertTrue(hygiene.blocked_without_reason({**issue, "body": ""}, self.LABELED, []))


if __name__ == "__main__":
    unittest.main()
