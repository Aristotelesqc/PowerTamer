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


if __name__ == "__main__":
    unittest.main()
