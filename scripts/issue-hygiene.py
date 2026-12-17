#!/usr/bin/env python3
"""Deterministic checks and fixes for the issue rules in AGENTS.md ("Issues and labels").

Subcommands:

  on-closed <number>  Run when an issue closes. If it still has open sub-issues, reopen it and
                      comment with the list: a parent is not done while a slice is open. Otherwise
                      remove its `status:` labels, as AGENTS.md asks on closing.
  audit               Check every open issue: exactly one `status:` label, at least one `area:`
                      label, a comment around the time `status:blocked` was set, and the parent
                      named in the body of a sub-issue; and every closed issue for open
                      sub-issues. Prints GitHub annotations and a summary; exits 1 on findings.

Needs GITHUB_TOKEN and GITHUB_REPOSITORY. Standard library only.
"""
from __future__ import annotations

import json
import os
import re
import sys
import urllib.error
import urllib.request
from datetime import datetime, timedelta

API = os.environ.get("GITHUB_API_URL", "https://api.github.com")
COMMENT_MARKER = "<!-- issue-hygiene:open-sub-issues -->"
# A reason given just before the label (comment first, or in the body of a new issue) counts.
BLOCKED_GRACE = timedelta(minutes=15)


def label_names(issue: dict) -> list[str]:
    return [label["name"] if isinstance(label, dict) else label for label in issue.get("labels", [])]


def status_labels(issue: dict) -> list[str]:
    return [name for name in label_names(issue) if name.startswith("status:")]


def parent_number(issue: dict) -> int | None:
    url = issue.get("parent_issue_url") or ""
    match = re.search(r"/issues/(\d+)$", url)
    return int(match.group(1)) if match else None


def names_parent(body: str | None, parent: int) -> bool:
    """AGENTS.md asks a sub-issue's body to name its parent; any `#N` mention of it counts."""
    return re.search(rf"(?<![\w#])#{parent}(?!\d)", body or "") is not None


def label_findings(issue: dict) -> list[str]:
    findings = []
    statuses = status_labels(issue)
    if len(statuses) != 1:
        shown = ", ".join(statuses) if statuses else "none"
        findings.append(f"needs exactly one status: label (has {shown})")
    if not any(name.startswith("area:") for name in label_names(issue)):
        findings.append("needs at least one area: label")
    parent = parent_number(issue)
    if parent is not None and not names_parent(issue.get("body"), parent):
        findings.append(f"is a sub-issue of #{parent} but its body does not name it (`Parent #{parent}`)")
    return findings


def closed_parent_finding(issue: dict) -> str | None:
    summary = issue.get("sub_issues_summary") or {}
    still_open = summary.get("total", 0) - summary.get("completed", 0)
    if issue.get("state") == "closed" and still_open > 0:
        return f"is closed but still has {still_open} open sub-issue(s)"
    return None


def blocked_since(events: list[dict]) -> str | None:
    """Time of the latest `status:blocked` labeling still in force, or None."""
    since = None
    for event in events:
        if event.get("label", {}).get("name") != "status:blocked":
            continue
        if event.get("event") == "labeled":
            since = event["created_at"]
        elif event.get("event") == "unlabeled":
            since = None
    return since


def parse_time(value: str) -> datetime:
    return datetime.fromisoformat(value.replace("Z", "+00:00"))


def blocked_without_reason(issue: dict, since: str, comments: list[dict]) -> bool:
    """True when nothing explains a `status:blocked` label set at `since`."""
    window = parse_time(since) - BLOCKED_GRACE
    if any(parse_time(c["created_at"]) >= window for c in comments):
        return False
    created = issue.get("created_at")
    opened_blocked = created and parse_time(created) >= window and (issue.get("body") or "").strip()
    return not opened_blocked


def open_sub_issue_comment(children: list[dict]) -> str:
    lines = "\n".join(f"- #{child['number']} {child['title']}" for child in children)
    return (
        f"{COMMENT_MARKER}\n"
        "Reopened automatically: this issue still has open sub-issues, and a parent is done only "
        "when its own acceptance is shown and no slice remains open (AGENTS.md, Issues and "
        "labels).\n\n"
        f"Open sub-issues:\n{lines}\n\n"
        "Close or move them first, then close this issue again."
    )


class GitHub:
    def __init__(self, token: str, repo: str):
        self.token = token
        self.repo = repo

    def request(self, method: str, path: str, body: dict | None = None):
        url = path if path.startswith("http") else f"{API}/repos/{self.repo}/{path}"
        data = json.dumps(body).encode() if body is not None else None
        req = urllib.request.Request(url, data=data, method=method)
        req.add_header("Authorization", f"Bearer {self.token}")
        req.add_header("Accept", "application/vnd.github+json")
        req.add_header("X-GitHub-Api-Version", "2022-11-28")
        if data is not None:
            req.add_header("Content-Type", "application/json")
        with urllib.request.urlopen(req) as response:
            raw = response.read()
            return json.loads(raw) if raw else None

    def paged(self, path: str) -> list:
        items, page = [], 1
        separator = "&" if "?" in path else "?"
        while True:
            batch = self.request("GET", f"{path}{separator}per_page=100&page={page}")
            items.extend(batch)
            if len(batch) < 100:
                return items
            page += 1


def open_children(gh: GitHub, number: int) -> list[dict]:
    return [c for c in gh.paged(f"issues/{number}/sub_issues") if c["state"] == "open"]


def on_closed(gh: GitHub, number: int) -> int:
    issue = gh.request("GET", f"issues/{number}")
    if issue.get("state") != "closed":
        print(f"#{number} is open again; nothing to do.")
        return 0
    children = open_children(gh, number)
    if children:
        gh.request("PATCH", f"issues/{number}", {"state": "open"})
        body = {"body": open_sub_issue_comment(children)}
        earlier = [c for c in gh.paged(f"issues/{number}/comments") if COMMENT_MARKER in (c.get("body") or "")]
        if earlier:
            gh.request("PATCH", f"issues/comments/{earlier[-1]['id']}", body)
        else:
            gh.request("POST", f"issues/{number}/comments", body)
        listed = ", ".join(f"#{c['number']}" for c in children)
        print(f"::warning::Reopened #{number}: open sub-issues {listed}.")
        return 0
    for name in status_labels(issue):
        try:
            gh.request("DELETE", f"issues/{number}/labels/{urllib.request.quote(name, safe='')}")
        except urllib.error.HTTPError as error:
            if error.code != 404:
                raise
        print(f"Removed {name} from #{number}.")
    return 0


def annotate(number: int, findings: list[str]) -> list[str]:
    for finding in findings:
        print(f"::error title=Issue #{number}::#{number} {finding}.")
    return [f"- #{number} {finding}." for finding in findings]


def audit(gh: GitHub) -> int:
    issues = [i for i in gh.paged("issues?state=open") if "pull_request" not in i]
    report = []
    for issue in issues:
        findings = label_findings(issue)
        if "status:blocked" in label_names(issue):
            since = blocked_since(gh.paged(f"issues/{issue['number']}/events"))
            if since:
                window = (parse_time(since) - BLOCKED_GRACE).strftime("%Y-%m-%dT%H:%M:%SZ")
                comments = gh.paged(f"issues/{issue['number']}/comments?since={window}")
                if blocked_without_reason(issue, since, comments):
                    findings.append("is status:blocked without a comment saying why")
        report.extend(annotate(issue["number"], findings))
    for issue in gh.paged("issues?state=closed"):
        finding = None if "pull_request" in issue else closed_parent_finding(issue)
        # The summary may count a child closed as not planned as open; confirm with the children.
        if finding and open_children(gh, issue["number"]):
            report.extend(annotate(issue["number"], [finding]))
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    text = "## Issue hygiene\n\n" + (
        "\n".join(report) if report else f"All {len(issues)} open issues pass."
    ) + "\n"
    if summary:
        with open(summary, "a", encoding="utf-8") as handle:
            handle.write(text)
    print(text)
    return 1 if report else 0


def main(argv: list[str]) -> int:
    if not argv or argv[0] not in {"on-closed", "audit"}:
        print(__doc__)
        return 2
    gh = GitHub(os.environ["GITHUB_TOKEN"], os.environ["GITHUB_REPOSITORY"])
    if argv[0] == "on-closed":
        return on_closed(gh, int(argv[1]))
    return audit(gh)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
