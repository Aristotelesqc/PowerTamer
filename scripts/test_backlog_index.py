#!/usr/bin/env python3
"""Unit tests for scripts/backlog-index.py (offline, stdlib only)."""

from __future__ import annotations

import base64
import contextlib
import importlib.util
import io
from pathlib import Path
import random
import re
import sys
import unittest
from unittest.mock import patch


def load_module():
    script_path = Path(__file__).resolve().with_name("backlog-index.py")
    spec = importlib.util.spec_from_file_location("backlog_index", script_path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


INDEX = load_module()
API_ROOT = f"https://api.github.com/repos/{INDEX.REPOSITORY}/issues/"


def issue(number, title="Title", labels=(), parent=None, sub=None, **extra):
    data = {
        "number": number,
        "title": title,
        "state": "open",
        "labels": [{"name": name} for name in labels],
    }
    if parent is not None:
        data["parent_issue_url"] = f"{API_ROOT}{parent}"
    if sub is not None:
        data["sub_issues_summary"] = {"total": sub[1], "completed": sub[0]}
    data.update(extra)
    return data


def pull(number, body="", title="PR", draft=False):
    return {"number": number, "title": title, "body": body, "draft": draft, "state": "open"}


ISSUES = [
    issue(1, "Workstream", ["status:in-progress", "area:core", "priority:p0"], sub=(1, 3)),
    issue(2, "Slice one", ["status:backlog", "area:core", "priority:p1"], parent=1),
    issue(3, "Slice two", ["status:blocked", "area:core", "area:ui", "priority:p2"], parent=1),
    issue(4, "No labels"),
    issue(5, "Two statuses", ["status:ready", "status:review", "area:docs", "bug"]),
    issue(6, "Unknown area", ["status:backlog", "area:kitchen"]),
    issue(7, "A pull request", ["status:review"], pull_request={}),
    issue(8, "Closed", ["status:backlog", "area:core"], state="closed"),
]
PULLS = [
    pull(20, "## Issues\n\nCloses #2. Refs #3 and #1"),
    pull(21, "## Issues\n\nNo issue: a typo fix."),
    pull(22, "Stacked on #20.", draft=True),
    pull(23, "Refs #99"),
    pull(24, None),
]


class EscapeTests(unittest.TestCase):
    def test_titles_cannot_break_the_table_or_inject_markup(self):
        title = "a | b <script>x</script> [link](http://e) `code` *x* #9 $x$\n![img](u)"
        out = INDEX.escape(title)
        self.assertIsNone(re.search(r"(?<!\\)\|", out))
        self.assertIn("a \\| b", out)
        self.assertNotIn("&\\#124;", out)
        self.assertIn("\\$x\\$", out)
        self.assertNotIn("<", out)
        self.assertNotIn("\n", out)
        self.assertIn("\\[link\\]", out)
        self.assertIn("\\`code\\`", out)
        self.assertIn("\\#9", out)

    def test_control_characters_become_spaces(self):
        self.assertEqual(INDEX.escape("a\x00b\x1bc"), "a b c")


class RenderTests(unittest.TestCase):
    def render(self, issues=ISSUES, pulls=PULLS):
        return INDEX.render(list(issues), list(pulls))

    def test_output_is_deterministic(self):
        expected = self.render()
        for seed in range(5):
            issues, pulls = list(ISSUES), list(PULLS)
            random.Random(seed).shuffle(issues)
            random.Random(seed).shuffle(pulls)
            for item in issues:
                item["labels"] = list(reversed(item["labels"]))
            self.assertEqual(self.render(issues, pulls), expected)

    def test_counts_exclude_pull_requests_and_closed_issues(self):
        out = self.render()
        self.assertIn("**6 open issues, 5 open pull requests.**", out)
        self.assertNotIn("issues/7)", out)
        self.assertNotIn("issues/8)", out)

    def test_every_area_has_a_stable_section(self):
        out = self.render()
        for area in INDEX.AREAS:
            self.assertIn(f"\n## Area: {area}\n", out)
            self.assertIn(f"](#area-{area})", out)
        self.assertIn("\n## Area: none\n", out)

    def test_an_issue_in_two_areas_appears_in_both(self):
        out = self.render()
        core = out.split("## Area: core")[1].split("## Area: monitors")[0]
        ui = out.split("## Area: ui")[1].split("## Area: platform")[0]
        self.assertIn("issues/3) Slice two", core)
        self.assertIn("issues/3) Slice two", ui)

    def test_area_rows_sort_by_status_then_priority_then_number(self):
        core = self.render().split("## Area: core")[1].split("## Area: monitors")[0]
        order = [core.index(f"issues/{n}) ") for n in (3, 1, 2)]
        self.assertEqual(order, sorted(order))

    def test_workstreams_nest_open_sub_issues(self):
        ws = self.render().split("## Workstreams")[1].split("## Area: core")[0]
        self.assertIn("issues/1) Workstream · in-progress · p0 · 1/3 sub-issues closed", ws)
        self.assertIn("  - [#3](", ws)
        self.assertIn("  - [#2](", ws)

    def test_closed_parent_is_named(self):
        out = self.render([issue(9, "Orphan", ["status:backlog", "area:ui"], parent=50)], [])
        self.assertIn("[#50](https://github.com/Aristotelesqc/PowerTamer/issues/50) (closed parent)", out)

    def test_parent_in_another_repository_is_an_anomaly(self):
        item = issue(9, "Elsewhere", ["status:backlog", "area:ui"])
        item["parent_issue_url"] = "https://api.github.com/repos/other/repo/issues/1"
        out = self.render([item], [])
        self.assertIn("issues/9): parent issue in another repository.", out)

    def test_pull_requests_are_linked_to_the_issues_they_name(self):
        out = self.render()
        row = next(line for line in out.splitlines() if "issues/2) Slice one" in line and line.startswith("|"))
        self.assertIn("[#20](https://github.com/Aristotelesqc/PowerTamer/pull/20)", row)
        row1 = next(line for line in out.splitlines() if "issues/1) Workstream" in line and line.startswith("|"))
        self.assertIn("pull/20", row1)

    def test_pull_request_sections(self):
        prs = self.render().split("## Pull requests")[1].split("## Anomalies")[0]
        missing, declared = prs.split("say `No issue:`")
        self.assertIn("pull/22) PR (draft)", missing)
        self.assertIn("pull/24) PR", missing)
        self.assertIn("pull/21) PR", declared)
        self.assertIn("- #99, named by [#23]", prs)

    def test_anomalies(self):
        anomalies = self.render().split("## Anomalies")[1]
        self.assertIn("issues/4): no status label; no area label.", anomalies)
        self.assertIn("issues/5): more than one status label.", anomalies)
        self.assertIn("issues/6): unknown label area:kitchen; no area label.", anomalies)
        self.assertNotIn("issues/1)", anomalies)

    def test_parent_line_must_match_the_github_link(self):
        items = [
            issue(10, "Linked, no line", ["status:backlog", "area:ui"], parent=1, body="Text."),
            issue(11, "Linked with line", ["status:backlog", "area:ui"], parent=1, body="Parent #1\n\nText"),
            issue(12, "Line, no link", ["status:backlog", "area:ui"], body="**Parent:** #5"),
        ]
        anomalies = self.render(items, []).split("## Anomalies")[1]
        self.assertIn("issues/10): sub-issue of \\#1 but its body has no", anomalies)
        self.assertNotIn("issues/11)", anomalies)
        self.assertIn("issues/12): body names a parent (\\#5) but GitHub has no sub-issue link.", anomalies)

    def test_status_and_pull_requests_disagree(self):
        items = [
            issue(13, "Review, no PR", ["status:review", "area:ui"]),
            issue(14, "Backlog with PR", ["status:backlog", "area:ui"]),
            issue(15, "Review with PR", ["status:review", "area:ui"]),
        ]
        prs = [pull(30, "Refs #14"), pull(31, "Closes #15")]
        items.append(issue(16, "Parent with PR", ["status:backlog", "area:ui"], sub=(0, 1)))
        prs.append(pull(32, "Refs #16"))
        anomalies = self.render(items, prs).split("## Anomalies")[1]
        self.assertIn("issues/13): status:review but no open pull request names it.", anomalies)
        self.assertIn("issues/14): status:backlog but an open pull request names it.", anomalies)
        self.assertNotIn("issues/15)", anomalies)
        self.assertNotIn("issues/16)", anomalies)

    def test_anomaly_text_keeps_its_code_span(self):
        items = [issue(10, "Linked", ["status:backlog", "area:ui"], parent=1, body="")]
        self.assertIn("`Parent #1` line", self.render(items, []))

    def test_prose_and_stacked_pull_requests_do_not_link_issues(self):
        items = [issue(2, "Issue", ["status:in-progress", "area:ui"])]
        prs = [
            pull(40, "Stacked on #41. The owner may close #2 once this lands."),
            pull(41, "## Issues\n\nRefs #40"),
            pull(42, "Summary.\n\n- Refs #2"),
        ]
        out = self.render(items, prs)
        row = next(line for line in out.splitlines() if "issues/2) Issue" in line and line.startswith("|"))
        self.assertIn("pull/42", row)
        self.assertNotIn("pull/40", row)
        missing = out.split("## Pull requests")[1].split("say `No issue:`")[0]
        self.assertIn("pull/40)", missing)
        self.assertIn("pull/41)", missing)

    def test_repeated_items_from_a_shifting_page_are_counted_once(self):
        items = [issue(2, "Issue", ["status:backlog", "area:ui"])] * 2
        self.assertIn("**1 open issues, 0 open pull requests.**", self.render(items, []))

    def test_unclassified_and_other_labels(self):
        out = self.render()
        row = next(line for line in out.splitlines() if "issues/5) Two statuses" in line and line.startswith("|"))
        self.assertIn("| unclassified |", row)
        self.assertTrue(row.endswith("| bug |"))

    def test_refuses_an_empty_backlog(self):
        with self.assertRaises(ValueError):
            INDEX.render([], PULLS)

    def test_rejects_invalid_numbers(self):
        with self.assertRaises(ValueError):
            INDEX.render([issue("1; rm -rf /")], [])


class FakeApi:
    def __init__(self, branch_exists=True, current=None, issues=ISSUES, pulls=PULLS):
        self.branch_exists = branch_exists
        self.current = current
        self.issues = issues
        self.pulls = pulls
        self.calls = []

    def __call__(self, method, path, body=None):
        self.calls.append((method, path.split("?")[0], body))
        root = f"/repos/{INDEX.REPOSITORY}"
        if method == "GET" and path.startswith(f"{root}/issues?"):
            return self.issues if "page=1&" in path or path.endswith("page=1") else []
        if method == "GET" and path.startswith(f"{root}/pulls?"):
            return self.pulls if path.endswith("page=1") else []
        if method == "GET" and path == f"{root}/git/ref/heads/{INDEX.BRANCH}":
            if not self.branch_exists:
                raise INDEX.ApiError(method, path, 404)
            return {"object": {"sha": "abc"}}
        if method == "GET" and path.startswith(f"{root}/contents/{INDEX.INDEX_PATH}"):
            if self.current is None:
                raise INDEX.ApiError(method, path, 404)
            encoded = base64.encodebytes(self.current.encode()).decode()
            return {"content": encoded, "sha": "file-sha"}
        if method == "POST" and path == f"{root}/git/trees":
            return {"sha": "tree-sha"}
        if method == "POST" and path == f"{root}/git/commits":
            return {"sha": "commit-sha"}
        if method in ("POST", "PUT"):
            return {}
        raise AssertionError(f"unexpected call {method} {path}")

    def writes(self):
        return [c for c in self.calls if c[0] != "GET"]


class PublishTests(unittest.TestCase):
    def test_first_run_creates_an_orphan_branch(self):
        api = FakeApi(branch_exists=False)
        self.assertEqual(INDEX.publish(api, "content\n"), "created")
        methods = [(m, p.rsplit("/", 2)[-2:]) for m, p, _ in api.writes()]
        self.assertEqual(len(methods), 3)
        commit = api.writes()[1][2]
        self.assertEqual(commit["parents"], [])
        self.assertEqual(api.writes()[2][2]["ref"], "refs/heads/backlog")

    def test_unchanged_content_writes_nothing(self):
        api = FakeApi(current="content\n")
        self.assertEqual(INDEX.publish(api, "content\n"), "unchanged")
        self.assertEqual(api.writes(), [])

    def test_changed_content_updates_the_file_on_the_backlog_branch_only(self):
        api = FakeApi(current="old\n")
        self.assertEqual(INDEX.publish(api, "new\n"), "updated")
        [(method, path, body)] = api.writes()
        self.assertEqual(method, "PUT")
        self.assertEqual(body["branch"], "backlog")
        self.assertEqual(body["sha"], "file-sha")
        self.assertEqual(base64.b64decode(body["content"]).decode(), "new\n")

    def test_never_targets_a_protected_branch(self):
        with patch.object(INDEX, "BRANCH", "dev"):
            with self.assertRaises(ValueError):
                INDEX.publish(FakeApi(), "x\n")

    def test_other_api_errors_propagate(self):
        def api(method, path, body=None):
            raise INDEX.ApiError(method, path, 500)
        with self.assertRaises(INDEX.ApiError):
            INDEX.publish(api, "x\n")

    def test_build_reads_all_pages(self):
        many = [issue(n, f"Issue {n}", ["status:backlog", "area:core"]) for n in range(1, 151)]
        pages = {1: many[:100], 2: many[100:]}

        def api(method, path, body=None):
            page = int(re.search(r"[?&]page=(\d+)", path).group(1))
            if "/issues?" in path:
                self.assertIn("direction=asc", path)
                return pages.get(page, [])
            return []

        self.assertIn("**150 open issues, 0 open pull requests.**", INDEX.build(api))


class MainTests(unittest.TestCase):
    def run_main(self, argv, env):
        err = io.StringIO()
        with patch.dict("os.environ", env, clear=True), contextlib.redirect_stderr(err):
            return INDEX.main(argv), err.getvalue()

    def test_publish_is_refused_outside_actions(self):
        code, err = self.run_main(["--publish"], {"GITHUB_TOKEN": "t"})
        self.assertEqual(code, 1)
        self.assertIn("Publish only through", err)

    def test_publish_is_refused_in_another_repository(self):
        env = {"GITHUB_TOKEN": "t", "GITHUB_ACTIONS": "true", "GITHUB_REPOSITORY": "fork/PowerTamer"}
        code, err = self.run_main(["--publish"], env)
        self.assertEqual(code, 1)
        self.assertIn("scoped to", err)

    def test_publish_retries_once_on_a_conflict(self):
        env = {"GITHUB_TOKEN": "t", "GITHUB_ACTIONS": "true", "GITHUB_REPOSITORY": INDEX.REPOSITORY}
        outcomes = [INDEX.ApiError("PUT", "x", 409), "updated"]

        def flaky(api, content):
            outcome = outcomes.pop(0)
            if isinstance(outcome, Exception):
                raise outcome
            return outcome

        out = io.StringIO()
        with patch.object(INDEX, "build", lambda api: "x\n"), patch.object(INDEX, "publish", flaky), \
                contextlib.redirect_stdout(out):
            code, _ = self.run_main(["--publish"], env)
        self.assertEqual(code, 0)
        self.assertIn("updated:", out.getvalue())

    def test_bad_arguments(self):
        code, err = self.run_main(["--nope"], {})
        self.assertEqual(code, 1)
        self.assertIn("Usage", err)


if __name__ == "__main__":
    unittest.main()
