#!/usr/bin/env python3
"""Check a pull request's metadata against the AGENTS.md "Pull requests" rules.

Checks, all deterministic:
- the body keeps every section of `.github/pull_request_template.md`;
- the body names an issue (`Refs #N`, `Closes #N`, ...) or says `No issue:` with a reason;
- the head branch is `<type>/<short-topic>` (Claude Code's `claude/*` branches are admitted);
- only `dev` (promotion) or a `fix/*` branch (hotfix) targets `main`, and only `main`
  (hotfix merged back) may use a permanent branch as head;
- a pull request stacked on another branch names the pull request it is stacked on.

Dependabot pull requests are exempt.

Usage:
  check-pr-metadata.py                  # in Actions: reads GITHUB_EVENT_PATH
  check-pr-metadata.py --pr N [--repo owner/name]   # locally, needs GH_TOKEN or GITHUB_TOKEN

Standard library only. Exits 1 when a rule fails.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import urllib.parse
import urllib.request
from pathlib import Path

TEMPLATE_SECTIONS = ("Summary", "Issues", "Decisions", "Test plan", "Not done")
BRANCH_TYPES = ("feat", "fix", "docs", "adr", "chore", "proto", "ci")
# Claude Code imposes `claude/<topic>` on the branches it creates; admitted by default.
EXTRA_BRANCH_PREFIXES = ("claude",)
PERMANENT_BRANCHES = ("main", "dev", "ui-screenshots")
INTEGRATION_BASES = ("main", "dev")

TOPIC = r"[A-Za-z0-9][A-Za-z0-9._-]*"
BRANCH_RE = re.compile(
    rf"^(?:{'|'.join(BRANCH_TYPES + EXTRA_BRANCH_PREFIXES)})/{TOPIC}$"
)
ISSUE_REF_RE = re.compile(
    r"\b(?:refs|closes|closed|close|fixes|fixed|fix|resolves|resolved|resolve|part of)"
    r"\s*:?\s+(?:[\w.-]+/[\w.-]+)?#\d+"
    r"|\b(?:refs|closes|fixes|resolves|part of)\s*:?\s+https://github\.com/[\w.-]+/[\w.-]+/issues/\d+",
    re.IGNORECASE,
)
# At the start of a line or list item, with a reason that is not the template's own backtick.
NO_ISSUE_RE = re.compile(
    r"^[ \t]*(?:[-*][ \t]+)?No issue[ \t]*:[ \t]*[^\s`]", re.IGNORECASE | re.MULTILINE
)
HTML_COMMENT_RE = re.compile(r"<!--.*?-->", re.DOTALL)
FENCE_RE = re.compile(r"^(```|~~~).*?^\1[ \t]*$", re.DOTALL | re.MULTILINE)


def strip_comments(body: str) -> str:
    """Drop HTML comments and fenced code blocks: only the body's own prose counts."""
    return FENCE_RE.sub("", HTML_COMMENT_RE.sub("", body or ""))


def missing_sections(body: str) -> list[str]:
    headings = {
        m.group(1).strip().lower()
        for m in re.finditer(r"^#{2,3}\s+(.+?)\s*#*\s*$", body, re.MULTILINE)
    }
    return [s for s in TEMPLATE_SECTIONS if s.lower() not in headings]


def names_issue(body: str) -> bool:
    return bool(ISSUE_REF_RE.search(body) or NO_ISSUE_RE.search(body))


def mentions_pr(body: str, number: int) -> bool:
    return bool(
        re.search(rf"(?<![\w#])#{number}(?!\d)", body)
        or re.search(rf"/pull/{number}(?!\d)", body)
    )


def is_exempt(pr: dict) -> bool:
    login = (pr.get("user") or {}).get("login", "")
    return login == "dependabot[bot]" or pr["head"]["ref"].startswith("dependabot/")


def check(pr: dict, base_pr_numbers: list[int] | None) -> list[str]:
    """Return the failed rules for a pull request object (REST API shape).

    `base_pr_numbers` lists the pull requests whose head is this pull request's base
    branch; it is only consulted when the base is not an integration branch.
    """
    if is_exempt(pr):
        return []
    findings: list[str] = []
    body = strip_comments(pr.get("body") or "")
    head = pr["head"]["ref"]
    base = pr["base"]["ref"]
    cross_repo = (pr["head"].get("repo") or {}).get("full_name") != (
        pr["base"].get("repo") or {}
    ).get("full_name")

    missing = missing_sections(body)
    if missing:
        findings.append(
            "The body is missing template sections: "
            + ", ".join(f"`## {s}`" for s in missing)
            + " (see `.github/pull_request_template.md`)."
        )
    if not names_issue(body):
        findings.append(
            "The body names no issue: add `Refs #N` or `Closes #N`, or `No issue:` with a "
            "one-line reason."
        )

    if head in PERMANENT_BRANCHES:
        if not (head == "main" and base == "dev") and not (head == "dev" and base == "main"):
            findings.append(
                f"`{head}` can only be the head of a `dev -> main` promotion or a "
                "`main -> dev` hotfix merge-back."
            )
    elif not cross_repo and not BRANCH_RE.match(head):
        findings.append(
            f"Branch `{head}` does not follow `<type>/<short-topic>` with type one of "
            + ", ".join(f"`{t}`" for t in BRANCH_TYPES + EXTRA_BRANCH_PREFIXES)
            + "."
        )

    if base == "main" and (cross_repo or (head != "dev" and not head.startswith("fix/"))):
        findings.append(
            "Only a `dev -> main` promotion or a hotfix from a `fix/*` branch targets `main`; "
            "target `dev`."
        )
    elif base not in INTEGRATION_BASES:
        candidates = base_pr_numbers or []
        if not candidates:
            findings.append(
                f"The base `{base}` is no integration branch and no pull request has it as "
                "head: target `dev`, or stack on an open pull request."
            )
        elif not any(mentions_pr(body, n) for n in candidates):
            names = " or ".join(f"#{n}" for n in candidates)
            findings.append(
                f"This pull request is stacked on `{base}`: name its base pull request "
                f"({names}) in the summary, e.g. `Stacked on #{candidates[0]}`."
            )
    return findings


class GitHub:
    def __init__(self, repo: str, token: str | None):
        self.repo = repo
        self.token = token

    def get(self, path: str):
        req = urllib.request.Request(
            f"https://api.github.com/repos/{self.repo}/{path}",
            headers={
                "Accept": "application/vnd.github+json",
                "X-GitHub-Api-Version": "2022-11-28",
                **({"Authorization": f"Bearer {self.token}"} if self.token else {}),
            },
        )
        with urllib.request.urlopen(req, timeout=30) as resp:
            return json.load(resp)

    def pull(self, number: int) -> dict:
        return self.get(f"pulls/{number}")

    def pulls_with_head(self, owner: str, branch: str) -> list[int]:
        query = urllib.parse.urlencode(
            {"head": f"{owner}:{branch}", "state": "all", "per_page": 100}
        )
        pulls = self.get(f"pulls?{query}")
        # Open pull requests first, so the hint names the live base rather than an abandoned one.
        return [p["number"] for p in sorted(pulls, key=lambda p: p["state"] != "open")]


def report(pr: dict, findings: list[str]) -> None:
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    lines = [f"### Pull request metadata for #{pr['number']}", ""]
    if findings:
        for f in findings:
            print(f"::error title=Pull request metadata::{f}")
        lines += [f"- {f}" for f in findings]
    else:
        print(f"#{pr['number']}: metadata follows AGENTS.md.")
        lines.append("All checks pass.")
    if summary:
        with open(summary, "a", encoding="utf-8") as fh:
            fh.write("\n".join(lines) + "\n")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--pr", type=int, help="pull request number to fetch")
    parser.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY"))
    args = parser.parse_args(argv)
    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")

    if args.pr is not None:
        if not args.repo:
            parser.error("--repo is required outside GitHub Actions")
        gh = GitHub(args.repo, token)
        pr = gh.pull(args.pr)
    else:
        event_path = os.environ.get("GITHUB_EVENT_PATH")
        if not event_path:
            parser.error("pass --pr N, or run inside GitHub Actions")
        pr = json.loads(Path(event_path).read_text(encoding="utf-8"))["pull_request"]
        gh = GitHub(args.repo or pr["base"]["repo"]["full_name"], token)

    base = pr["base"]["ref"]
    base_prs = None
    if base not in INTEGRATION_BASES and not is_exempt(pr):
        owner = pr["base"]["repo"]["owner"]["login"]
        base_prs = gh.pulls_with_head(owner, base)
    findings = check(pr, base_prs)
    report(pr, findings)
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main())
