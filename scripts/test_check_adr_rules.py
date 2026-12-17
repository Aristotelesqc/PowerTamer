"""Unit tests for scripts/check-adr-rules.py, on throwaway git repositories.

Run: python3 -m unittest scripts/test_check_adr_rules.py
"""

import importlib.util
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

_spec = importlib.util.spec_from_file_location(
    "check_adr_rules", Path(__file__).with_name("check-adr-rules.py")
)
m = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = m
_spec.loader.exec_module(m)


def adr(number, title, status="accepted", date="2026-12-01", fields=""):
    return f"# ADR {number}: {title}\n\n- Status: {status}\n- Date: {date}\n{fields}\n## Context\n\nText.\n"


def readme(*rows, review=()):
    lines = ["# ADR index", "", "| ADR | Title | Status | Date |", "|---|---|---|---|"]
    lines += [f"| {n} | [{t}]({f}) | {s} | {d} |" for n, t, f, s, d in rows]
    lines += ["", "## Under review", ""]
    lines += [f"- [ADR {n}: {t}]({f}) ({s}, {d}, #1)" for n, t, f, s, d in review]
    return "\n".join(lines) + "\n"


BASE_FILES = {
    "docs/adr/0001-first.md": adr("0001", "First"),
    "docs/adr/README.md": readme(("0001", "First", "0001-first.md", "accepted", "2026-12-01")),
    "docs/research/2026-12-01-topic.md": "> **Provenance.** Model, 2026-12-01.\n\nBody.\n",
    "docs/research/2026-12-01-topic-prompt.md": "Prompt.\n",
    "src/main.rs": "fn main() {}\n",
}


class Repo:
    def __init__(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.path = self.tmp.name
        self.git("init", "-q", "-b", "dev")
        self.git("config", "user.email", "t@example.invalid")
        self.git("config", "user.name", "t")

    def git(self, *args):
        return subprocess.run(
            ["git", *args], cwd=self.path, check=True, capture_output=True, text=True
        ).stdout.strip()

    def commit(self, files, message="c"):
        for name, text in files.items():
            target = Path(self.path, name)
            if text is None:
                target.unlink()
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(text, encoding="utf-8")
        self.git("add", "-A")
        self.git("commit", "-q", "-m", message)
        return self.git("rev-parse", "HEAD")

    def run(self, fn, *args):
        cwd = os.getcwd()
        os.chdir(self.path)
        try:
            return fn(*args)
        finally:
            os.chdir(cwd)


class TreeChecks(unittest.TestCase):
    def setUp(self):
        self.repo = Repo()
        self.addCleanup(self.repo.tmp.cleanup)
        self.base = self.repo.commit(BASE_FILES)

    def tree(self, files):
        head = self.repo.commit(files)
        return [msg for _, msg in self.repo.run(m.check_tree, head)]

    def test_clean_tree(self):
        self.assertEqual(self.repo.run(m.check_tree, self.base), [])

    def test_status_date_and_title(self):
        errors = self.tree({"docs/adr/0001-first.md": "# ADR 0002: First\n\n- Status: done\n- Date: 1 Dec\n"})
        self.assertTrue(any("title says ADR 0002" in e for e in errors))
        self.assertTrue(any("status `done`" in e for e in errors))
        self.assertTrue(any("not YYYY-MM-DD" in e for e in errors))

    def test_index_row_missing_and_mismatched(self):
        errors = self.tree({"docs/adr/0002-second.md": adr("0002", "Second", date="2026-12-02")})
        self.assertIn("0 index rows for 0002-second.md, expected 1", errors)
        errors = self.tree(
            {
                "docs/adr/README.md": readme(
                    ("0001", "First", "0001-first.md", "proposed", "2026-12-09"),
                    ("0002", "Second", "0002-second.md", "accepted", "2026-12-02"),
                )
            }
        )
        self.assertTrue(any("index status `proposed`" in e for e in errors))
        self.assertTrue(any("index date `2026-12-09`" in e for e in errors))

    def test_under_review_list_counts_as_index(self):
        errors = self.tree(
            {
                "docs/adr/0002-second.md": adr("0002", "Second", status="proposed", date="2026-12-02"),
                "docs/adr/README.md": readme(
                    ("0001", "First", "0001-first.md", "accepted", "2026-12-01"),
                    review=[("0002", "Second", "0002-second.md", "proposed", "2026-12-02")],
                ),
            }
        )
        self.assertEqual(errors, [])

    def test_back_note_required_for_accepted_supersession(self):
        fields = "- Partially supersedes: [ADR 0001](0001-first.md) §2\n  (continued)\n"
        index = readme(
            ("0001", "First", "0001-first.md", "accepted", "2026-12-01"),
            ("0002", "Second", "0002-second.md", "accepted", "2026-12-02"),
        )
        errors = self.tree(
            {
                "docs/adr/0002-second.md": adr("0002", "Second", date="2026-12-02", fields=fields),
                "docs/adr/README.md": index,
            }
        )
        self.assertTrue(any("does not name ADR 0002 back" in e for e in errors))
        mentioned = adr("0001", "First") + "\nSee also [ADR 0002](0002-second.md).\n"
        errors = self.tree({"docs/adr/0001-first.md": mentioned})
        self.assertTrue(any("does not name ADR 0002 back" in e for e in errors))
        noted = adr("0001", "First") + "\n*Partially superseded by [ADR 0002](0002-second.md).*\n"
        self.assertEqual(self.tree({"docs/adr/0001-first.md": noted}), [])

    def test_extends_needs_no_back_note(self):
        fields = "- Extends: [ADR 0001](0001-first.md)\n"
        errors = self.tree(
            {
                "docs/adr/0002-second.md": adr("0002", "Second", date="2026-12-02", fields=fields),
                "docs/adr/README.md": readme(
                    ("0001", "First", "0001-first.md", "accepted", "2026-12-01"),
                    ("0002", "Second", "0002-second.md", "accepted", "2026-12-02"),
                ),
            }
        )
        self.assertEqual(errors, [])


class PullRequestChecks(unittest.TestCase):
    def setUp(self):
        self.repo = Repo()
        self.addCleanup(self.repo.tmp.cleanup)
        self.base = self.repo.commit(BASE_FILES)

    def pr(self, files):
        self.repo.git("checkout", "-q", "-B", "topic", self.base)
        head = self.repo.commit(files)
        return [msg for _, msg in self.repo.run(m.check_pr, self.base, head)]

    def test_adr_pull_request_carries_no_code(self):
        errors = self.pr(
            {"docs/adr/0002-second.md": adr("0002", "Second"), "src/main.rs": "fn main() { }\n"}
        )
        self.assertTrue(any("carries no code" in e and "src/main.rs" in e for e in errors))

    def test_status_change_with_code_fails_and_doc_only_passes(self):
        accepted = adr("0001", "First").replace("accepted", "deprecated")
        self.assertTrue(any("carries no code" in e for e in self.pr({"docs/adr/0001-first.md": accepted, "src/a.rs": "x\n"})))
        self.assertEqual(self.pr({"docs/adr/0001-first.md": accepted, "AGENTS.md": "x\n"}), [])

    def test_date_and_title_stay(self):
        errors = self.pr({"docs/adr/0001-first.md": adr("0001", "Renamed", date="2026-12-05")})
        self.assertTrue(any("`- Date:` changed" in e for e in errors))
        self.assertTrue(any("title changed" in e for e in errors))

    def test_proposed_adr_may_be_revised(self):
        self.base = self.repo.commit(
            {
                "docs/adr/0002-second.md": adr("0002", "Second", status="proposed"),
                "docs/adr/README.md": readme(
                    ("0001", "First", "0001-first.md", "accepted", "2026-12-01"),
                    ("0002", "Second", "0002-second.md", "proposed", "2026-12-01"),
                ),
            }
        )
        revised = adr("0002", "Second, revised", status="proposed", date="2026-12-09")
        self.assertEqual(self.pr({"docs/adr/0002-second.md": revised}), [])

    def test_code_pull_request_may_edit_an_adr_note(self):
        noted = adr("0001", "First") + "\nA clarified link.\n"
        self.assertEqual(self.pr({"docs/adr/0001-first.md": noted, "src/main.rs": "fn main() { }\n"}), [])

    def test_proposed_adr_changes_no_other_adr(self):
        errors = self.pr(
            {
                "docs/adr/0002-second.md": adr("0002", "Second", status="proposed"),
                "docs/adr/0001-first.md": adr("0001", "First") + "\n*Partially superseded by ADR 0002.*\n",
            }
        )
        self.assertTrue(any("back-notes in earlier ADRs come with the acceptance" in e for e in errors))

    def test_proposed_adr_beside_an_unrelated_adr_edit(self):
        errors = self.pr(
            {
                "docs/adr/0002-second.md": adr("0002", "Second", status="proposed"),
                "docs/adr/0001-first.md": adr("0001", "First") + "\nA fixed link.\n",
            }
        )
        self.assertEqual(errors, [])

    def test_new_research_report(self):
        ok = "> **Provenance.** Model, 2026-12-17.\n\nBody.\n"
        self.assertEqual(
            self.pr({"docs/research/2026-12-17-new.md": ok, "docs/research/2026-12-17-new-prompt.md": "P\n"}),
            [],
        )
        linked = "> **Provenance.** Model. Prompt: [here](2026-12-01-topic-prompt.md).\n"
        self.assertEqual(self.pr({"docs/research/2026-12-17-other.md": linked}), [])
        stated = "> **Provenance.** Model. No separate research prompt file: the brief came in session.\n"
        self.assertEqual(self.pr({"docs/research/2026-12-17-stated.md": stated}), [])
        errors = self.pr({"docs/research/2026-12-17-tray-context-menu.md": "Body.\n"})
        self.assertTrue(any("provenance block" in e for e in errors))
        self.assertEqual(self.pr({"docs/research/2026-12-17-topic-review-rev1.md": "Body.\n"}), [])
        errors = self.pr({"docs/research/2026-12-17-bare.md": "Body.\n", "docs/research/Notes.md": "x\n"})
        self.assertTrue(any("provenance block" in e for e in errors))
        self.assertTrue(any("no prompt beside it" in e for e in errors))
        self.assertTrue(any("is named `YYYY-MM-DD-<topic>.md`" in e for e in errors))


if __name__ == "__main__":
    unittest.main()
