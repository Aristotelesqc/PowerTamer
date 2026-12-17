"""Unit tests for scripts/check-pr-metadata.py (run: python3 -m unittest scripts/test_check_pr_metadata.py)."""

import importlib.util
import unittest
from pathlib import Path

_spec = importlib.util.spec_from_file_location(
    "check_pr_metadata", Path(__file__).with_name("check-pr-metadata.py")
)
m = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(m)

GOOD_BODY = """## Summary

Adds a thing.

## Issues

Refs #12.

## Decisions

No decision change.

## Test plan

- [x] Checks

## Not done

Nothing.
"""


def pr(head="feat/thing", base="dev", body=GOOD_BODY, login="Aristotelesqc", number=1):
    repo = {"full_name": "o/r", "owner": {"login": "o"}}
    return {
        "number": number,
        "user": {"login": login},
        "body": body,
        "head": {"ref": head, "repo": repo},
        "base": {"ref": base, "repo": repo},
    }


class Sections(unittest.TestCase):
    def test_complete_body_passes(self):
        self.assertEqual(m.check(pr(), None), [])

    def test_missing_section_is_named(self):
        findings = m.check(pr(body=GOOD_BODY.replace("## Not done", "## Later")), None)
        self.assertEqual(len(findings), 1)
        self.assertIn("`## Not done`", findings[0])

    def test_sections_inside_html_comment_do_not_count(self):
        body = "<!--\n## Summary\n## Issues\n## Decisions\n## Test plan\n## Not done\n-->\nRefs #1"
        self.assertIn("`## Summary`", m.check(pr(body=body), None)[0])


class IssueReference(unittest.TestCase):
    def test_closes_and_no_issue_are_accepted(self):
        for line in ("Closes #3.", "Fixes: #4", "No issue: CI tooling only.", "Refs o/r#5"):
            with self.subTest(line=line):
                self.assertEqual(m.check(pr(body=GOOD_BODY.replace("Refs #12.", line)), None), [])

    def test_bare_mention_is_not_enough(self):
        findings = m.check(pr(body=GOOD_BODY.replace("Refs #12.", "About #12.")), None)
        self.assertEqual(len(findings), 1)
        self.assertIn("names no issue", findings[0])

    def test_no_issue_needs_a_reason(self):
        findings = m.check(pr(body=GOOD_BODY.replace("Refs #12.", "No issue:")), None)
        self.assertIn("names no issue", findings[0])


    def test_template_instruction_is_not_a_reason(self):
        line = "If it advances no issue, write `No issue:` and a one-line reason."
        findings = m.check(pr(body=GOOD_BODY.replace("Refs #12.", line)), None)
        self.assertIn("names no issue", findings[0])

    def test_reference_inside_code_block_does_not_count(self):
        body = GOOD_BODY.replace("Refs #12.", "```\nRefs #12.\n```")
        self.assertIn("names no issue", m.check(pr(body=body), None)[0])


class BranchNames(unittest.TestCase):
    def test_types_and_claude_prefix_pass(self):
        for head in ("feat/a", "ci/pr-metadata", "adr/0034-x", "claude/project-thread-x1"):
            with self.subTest(head=head):
                self.assertEqual(m.check(pr(head=head), None), [])

    def test_unknown_type_fails(self):
        for head in ("review-fix/pr-289", "feature/a", "fix-thing", "feat/"):
            with self.subTest(head=head):
                self.assertIn("does not follow", m.check(pr(head=head), None)[0])

    def test_dependabot_is_exempt(self):
        self.assertEqual(
            m.check(pr(head="dependabot/npm/x", body="", login="dependabot[bot]"), None), []
        )


class Targets(unittest.TestCase):
    def test_promotion_and_hotfix_target_main(self):
        self.assertEqual(m.check(pr(head="dev", base="main"), None), [])
        self.assertEqual(m.check(pr(head="fix/urgent", base="main"), None), [])
        self.assertEqual(m.check(pr(head="main", base="dev"), None), [])

    def test_fork_dev_into_main_fails(self):
        fork = pr(head="dev", base="main")
        fork["head"]["repo"] = {"full_name": "someone/r", "owner": {"login": "someone"}}
        self.assertTrue(any("targets `main`" in f for f in m.check(fork, None)))

    def test_feature_into_main_fails(self):
        self.assertIn("targets `main`", m.check(pr(head="feat/a", base="main"), None)[0])

    def test_permanent_branch_as_head_fails(self):
        self.assertIn("can only be the head", m.check(pr(head="ui-screenshots"), None)[0])

    def test_stacked_pr_must_name_its_base(self):
        stacked = GOOD_BODY.replace("Adds a thing.", "Stacked on #41.")
        self.assertEqual(m.check(pr(base="feat/base", body=stacked), [41]), [])
        self.assertIn("name its base pull request (#41)", m.check(pr(base="feat/base"), [41])[0])

    def test_pull_link_counts_as_naming_the_base(self):
        body = GOOD_BODY.replace("Adds a thing.", "On top of https://github.com/o/r/pull/41.")
        self.assertEqual(m.check(pr(base="feat/base", body=body), [41]), [])

    def test_unknown_base_fails(self):
        self.assertIn("no integration branch", m.check(pr(base="feat/gone"), [])[0])


if __name__ == "__main__":
    unittest.main()
