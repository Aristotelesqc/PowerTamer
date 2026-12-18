#!/usr/bin/env python3
"""Keep the `status:` label of issues in step with the pull requests that name them.

AGENTS.md ("Issues and labels") says opening a pull request sets `status:review`, a partial merge
puts the issue back to `status:in-progress`, and the last pull request says `Closes`. This script
applies those moves when a pull request changes, so the labels follow the work without a manual
pass. Deterministic, standard library only, no model calls.

A pull request names an issue with `Closes #N`, `Fixes #N`, `Resolves #N` (closing) or `Refs #N`,
`Part of #N` (advancing) in its body, outside HTML comments and code. Like GitHub, a closing
keyword covers the one issue after it (`Closes #1, closes #2`); `Refs #1, #2 and #3` covers all
three, but a list stops at anything else (`Refs #4 (parent), #5` covers only #4). The keywords are
the ones `check-pr-metadata.py` accepts.

Moves, for each open issue a pull request names:

- opened, reopened, ready for review, or body edited while open: `status:review`; a draft pull
  request gives `status:in-progress` instead.
- merged into `dev` (the default branch) with a closing keyword: GitHub closes the issue itself
  and the `Issue hygiene` workflow clears its status label. A parent with open sub-issues is
  reopened by that workflow; it gets `status:in-progress` here.
- merged into `dev` with `Refs`: `status:in-progress`.
- merged into `dev` after other pull requests were merged into its head branch (a stack), since
  that branch last reached `dev` or `main`: their issues move as if they had been merged into
  `dev` now. A closing keyword there closes the issue
  here, because GitHub only closes issues for pull requests that target the default branch.
- merged into another branch (a stacked pull request): `status:review` while a pull request from
  that branch is open (`status:in-progress` if it is a draft), else `status:in-progress`.
- merged into `main` (hotfix) with a closing keyword: the issue is closed here; `Refs` as for `dev`.
- closed without merging: the issue gets back the status it had when the pull request was
  opened, read from the issue's label history (the last of `status:backlog`, `status:ready` or
  `status:in-progress` in force at that time, else `status:backlog`). Only when the issue still
  shows the status this pull request gave it.

Whatever the event, an issue that another open pull request names stays `status:review` (or
`status:in-progress` if all of those are drafts). Closed issues, issues labelled
`status:blocked` or `status:verified`, priorities and every other label are never changed: those
are owner or reviewer decisions. Pull requests from `main` or `dev` (promotion, merge-back) are
ignored, and so are open pull requests whose author has no write access. The workflow skips
pull requests from forks entirely (their token is read-only), merged ones included.

When this script closes an issue it first checks for open sub-issues: a parent with an open
sub-issue stays open with a comment saying why. Changes made with the workflow token do not
trigger other workflows, so this check cannot be left to `Issue hygiene`.

Usage:
  issue-status.py sync                         # in Actions: reads GITHUB_EVENT_PATH
  issue-status.py sync --pr N --action closed [--dry-run]   # locally; needs GITHUB_TOKEN and
                                                            # GITHUB_REPOSITORY (owner/name)
"""
from __future__ import annotations

import argparse
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request

API = os.environ.get("GITHUB_API_URL", "https://api.github.com")

STATUS_PREFIX = "status:"
REVIEW = "status:review"
IN_PROGRESS = "status:in-progress"
FALLBACK = "status:backlog"
# Set only by people: an issue carrying one of these is left alone.
HUMAN_ONLY = frozenset({"status:blocked", "status:verified"})
# What a closed-unmerged pull request can give back.
RESTORABLE = ("status:backlog", "status:ready", "status:in-progress")
# Statuses that `Refs` may move: `status:backlog` (not planned) and no status are left alone.
REF_MOVABLE = frozenset({"status:ready", "status:in-progress", "status:review"})
# Pull requests with these heads move many issues at once (promotion, merge-back): ignored.
PERMANENT_HEADS = frozenset({"main", "dev", "ui-screenshots"})
HOTFIX_BASE = "main"
TRUSTED_ASSOCIATIONS = frozenset({"OWNER", "MEMBER", "COLLABORATOR"})
# `synchronize` too: GitHub runs no `pull_request` workflow while a pull request has a merge conflict,
# so the push that resolves it is the first event the workflow sees. Setting a status is idempotent.
OPEN_ACTIONS = frozenset(
    {"opened", "reopened", "synchronize", "edited", "ready_for_review", "converted_to_draft"}
)
MAX_STACK_DEPTH = 10
CLOSE_MARKER = "<!-- issue-status:close -->"

CLOSING = "closes"
ADVANCING = "refs"


def _ref_pattern(named: bool) -> str:
    """One issue reference: `#N`, `owner/name#N` or an issue URL."""
    g = (lambda name: f"?P<{name}>") if named else (lambda name: "?:")
    return (
        rf"(?:({g('repo')}[\w.-]+/[\w.-]+)?#({g('num')}\d+)"
        rf"|https://github\.com/({g('urepo')}[\w.-]+/[\w.-]+)/issues/({g('unum')}\d+))"
    )


_REF_RE = re.compile(_ref_pattern(named=True))
KEYWORD_RE = re.compile(
    r"(?<![\w-])(?P<kw>close[sd]?|fix(?:e[sd])?|resolve[sd]?|refs|part of)"
    r"[ \t]*:?[ \t]+" + _ref_pattern(named=True)
    + r"(?P<more>(?:[ \t]*(?:,|\band\b)[ \t]*" + _ref_pattern(named=False) + r")*)",
    re.IGNORECASE,
)
HTML_COMMENT_RE = re.compile(r"<!--.*?-->", re.DOTALL)
FENCE_RE = re.compile(r"^[ \t]*(```|~~~).*?^[ \t]*\1[ \t]*$", re.DOTALL | re.MULTILINE)
INLINE_CODE_RE = re.compile(r"`[^`\n]*`")


def strip_non_prose(body: str | None) -> str:
    """Drop HTML comments and code: only the body's own prose names issues."""
    text = HTML_COMMENT_RE.sub("", body or "")
    text = FENCE_RE.sub("", text)
    return INLINE_CODE_RE.sub("", text)


def _ref_number(match: re.Match, repo: str) -> int | None:
    other = match.group("repo") or match.group("urepo")
    if other and other.lower() != repo.lower():
        return None
    return int(match.group("num") or match.group("unum"))


def issue_refs(body: str | None, repo: str) -> dict[int, str]:
    """Issue numbers this body names, each mapped to CLOSING or ADVANCING (closing wins)."""
    refs: dict[int, str] = {}

    def add(number: int | None, kind: str) -> None:
        if number is not None and refs.get(number) != CLOSING:
            refs[number] = kind

    for match in KEYWORD_RE.finditer(strip_non_prose(body)):
        keyword = match.group("kw").lower()
        closing = keyword not in ("refs", "part of")
        add(_ref_number(match, repo), CLOSING if closing else ADVANCING)
        if not closing:
            for extra in _REF_RE.finditer(match.group("more") or ""):
                add(_ref_number(extra, repo), ADVANCING)
    return refs


def label_names(item: dict) -> list[str]:
    return [label["name"] if isinstance(label, dict) else label for label in item.get("labels", [])]


def status_labels(item: dict) -> list[str]:
    return [name for name in label_names(item) if name.startswith(STATUS_PREFIX)]


def status_when(events: list[dict], moment: str) -> str:
    """The status to give back: what was in force at `moment` (ISO time), from label events.

    The last-labelled of RESTORABLE still in force at `moment`; else the last RESTORABLE label
    set before it; else FALLBACK.
    """
    in_force: dict[str, str] = {}
    last_set = None
    for event in sorted(events, key=lambda e: e.get("created_at", "")):
        if event.get("created_at", "") >= moment:
            break
        name = (event.get("label") or {}).get("name", "")
        if name not in RESTORABLE:
            continue
        if event.get("event") == "labeled":
            in_force[name] = event["created_at"]
            last_set = name
        elif event.get("event") == "unlabeled":
            in_force.pop(name, None)
    if in_force:
        return max(in_force, key=lambda name: in_force[name])
    return last_set or FALLBACK


def trusted(pr: dict) -> bool:
    return pr.get("author_association") in TRUSTED_ASSOCIATIONS or pr.get("merged_at") is not None


def status_from_prs(number: int, prs: list[dict], repo: str, exclude: int | None, count_refs: bool) -> str | None:
    """REVIEW if an open, trusted, non-draft pull request names the issue; IN_PROGRESS if only
    drafts do; None if none does. With `count_refs` False, only closing keywords count."""
    found = None
    for pr in prs:
        if pr["number"] == exclude or pr.get("state") != "open" or not trusted(pr):
            continue
        if pr["head"]["ref"] in PERMANENT_HEADS:
            continue
        kind = issue_refs(pr.get("body"), repo).get(number)
        if kind == CLOSING or (kind == ADVANCING and count_refs):
            if not pr.get("draft"):
                return REVIEW
            found = IN_PROGRESS
    return found


class GitHub:
    """Thin REST client. `dry_run` prints the writes instead of making them."""

    def __init__(self, token: str, repo: str, dry_run: bool = False):
        self.token = token
        self.repo = repo
        self.dry_run = dry_run
        self._open_prs: list[dict] | None = None
        self.log: list[str] = []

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

    def write(self, method: str, path: str, body: dict | None = None):
        if self.dry_run:
            print(f"[dry run] {method} {path} {json.dumps(body) if body else ''}".rstrip())
            return None
        return self.request(method, path, body)

    def paged(self, path: str) -> list:
        items, page = [], 1
        separator = "&" if "?" in path else "?"
        while True:
            batch = self.request("GET", f"{path}{separator}per_page=100&page={page}")
            items.extend(batch)
            if len(batch) < 100:
                return items
            page += 1

    # Reads
    def default_branch(self) -> str:
        return self.request("GET", f"{API}/repos/{self.repo}")["default_branch"]

    def pull(self, number: int) -> dict:
        return self.request("GET", f"pulls/{number}")

    def issue(self, number: int) -> dict | None:
        try:
            return self.request("GET", f"issues/{number}")
        except urllib.error.HTTPError as error:
            if error.code in (404, 410):
                return None
            raise

    def open_pulls(self) -> list[dict]:
        if self._open_prs is None:
            self._open_prs = self.paged("pulls?state=open")
        return self._open_prs

    def merged_into(self, branch: str, head: str | None = None) -> list[dict]:
        query = f"pulls?state=closed&base={urllib.parse.quote(branch, safe='')}"
        if head:
            owner = self.repo.split("/")[0]
            query += f"&head={urllib.parse.quote(f'{owner}:{head}', safe='')}"
        pulls = [p for p in self.paged(query) if p.get("merged_at")]
        return [p for p in pulls if head is None or p["head"]["ref"] == head]

    def issue_events(self, number: int) -> list[dict]:
        return self.paged(f"issues/{number}/events")

    def open_sub_issues(self, number: int) -> list[dict]:
        return [c for c in self.paged(f"issues/{number}/sub_issues") if c.get("state") == "open"]

    def comments(self, number: int) -> list[dict]:
        return self.paged(f"issues/{number}/comments")

    # Writes
    def set_status(self, issue: dict, status: str) -> None:
        number = issue["number"]
        current = status_labels(issue)
        if current == [status]:
            return
        if status not in current:
            self.write("POST", f"issues/{number}/labels", {"labels": [status]})
        for name in current:
            if name != status:
                self.remove_label(number, name)
        shown = ", ".join(current) if current else "no status"
        self.log.append(f"#{number}: {shown} -> {status}")

    def remove_label(self, number: int, name: str) -> None:
        try:
            self.write("DELETE", f"issues/{number}/labels/{urllib.parse.quote(name, safe='')}")
        except urllib.error.HTTPError as error:
            if error.code != 404:
                raise

    def close(self, number: int) -> None:
        self.write("PATCH", f"issues/{number}", {"state": "closed", "state_reason": "completed"})

    def upsert_comment(self, number: int, marker: str, body: str) -> None:
        earlier = [c for c in self.comments(number) if marker in (c.get("body") or "")]
        if earlier:
            self.write("PATCH", f"issues/comments/{earlier[-1]['id']}", {"body": body})
        else:
            self.write("POST", f"issues/{number}/comments", {"body": body})


def close_comment(pr: dict, via: dict | None, base: str) -> str:
    route = f" through #{via['number']}" if via and via["number"] != pr["number"] else ""
    return (
        f"{CLOSE_MARKER}\n"
        f"Closed automatically: #{pr['number']} says it closes this issue and reached `{base}`"
        f"{route}. GitHub closes issues only for pull requests that target the default branch."
    )


def kept_open_comment(pr: dict, children: list[dict]) -> str:
    lines = "\n".join(f"- #{child['number']} {child['title']}" for child in children)
    return (
        f"{CLOSE_MARKER}\n"
        f"Not closed: #{pr['number']} says it closes this issue, but it still has open "
        "sub-issues, and a parent cannot be closed while a sub-issue is open (AGENTS.md, Issues "
        f"and labels).\n\nOpen sub-issues:\n{lines}"
    )


def stacked_refs(gh: GitHub, head: str, before: str, after: str = "",
                 seen: set[str] | None = None, depth: int = 0):
    """Issues named by pull requests merged into `head` between `after` and `before`, recursively.

    Yields (number, kind, pr) for each named issue. Only trusted authors' pull requests are read:
    the body of a merged pull request can still be edited by its author."""
    seen = seen if seen is not None else set()
    if depth >= MAX_STACK_DEPTH or head in seen or head in PERMANENT_HEADS:
        return
    seen.add(head)
    for pr in gh.merged_into(head):
        if not (after < pr["merged_at"] <= before) or pr["head"]["ref"] in PERMANENT_HEADS:
            continue
        if pr.get("author_association") not in TRUSTED_ASSOCIATIONS:
            continue
        for number, kind in issue_refs(pr.get("body"), gh.repo).items():
            yield number, kind, pr
        yield from stacked_refs(gh, pr["head"]["ref"], pr["merged_at"], "", seen, depth + 1)


def is_parent(issue: dict) -> bool:
    return (issue.get("sub_issues_summary") or {}).get("total", 0) > 0


def refs_would_move(issue: dict, current: list[str] | None = None) -> bool:
    """Whether `Refs` moves this issue, given its status (default: its status now)."""
    current = status_labels(issue) if current is None else current
    return not is_parent(issue) and bool(current) and set(current) <= REF_MOVABLE


def movable(issue: dict | None, kind: str) -> bool:
    """Whether a pull request naming `issue` with `kind` may change its status."""
    if issue is None or "pull_request" in issue or issue.get("state") != "open":
        return False
    current = status_labels(issue)
    if HUMAN_ONLY.intersection(current):
        return False
    # `Refs` also names parents and related issues: it moves only a slice already under way.
    return kind == CLOSING or refs_would_move(issue, current)


def on_open(gh: GitHub, pr: dict) -> None:
    if not trusted(pr):
        print(f"#{pr['number']} is from an author without write access; issues are left as they are.")
        return
    for number, kind in issue_refs(pr.get("body"), gh.repo).items():
        issue = gh.issue(number)
        if not movable(issue, kind):
            continue
        wanted = IN_PROGRESS if pr.get("draft") else REVIEW
        others = status_from_prs(number, gh.open_pulls(), gh.repo, pr["number"], refs_would_move(issue))
        if wanted == IN_PROGRESS and others == REVIEW:
            wanted = REVIEW
        gh.set_status(issue, wanted)


def after_merge_status(gh: GitHub, issue: dict, pr: dict) -> str:
    others = status_from_prs(issue["number"], gh.open_pulls(), gh.repo, pr["number"], refs_would_move(issue))
    return others or IN_PROGRESS


def close_here(gh: GitHub, issue: dict, pr: dict, via: dict | None, base: str) -> None:
    number = issue["number"]
    children = gh.open_sub_issues(number)
    if children:
        gh.upsert_comment(number, CLOSE_MARKER, kept_open_comment(pr, children))
        if not HUMAN_ONLY.intersection(status_labels(issue)):
            gh.set_status(issue, after_merge_status(gh, issue, via or pr))
        gh.log.append(f"#{number}: kept open, {len(children)} open sub-issue(s)")
        return
    for name in status_labels(issue):
        gh.remove_label(number, name)
    gh.close(number)
    gh.upsert_comment(number, CLOSE_MARKER, close_comment(pr, via, base))
    gh.log.append(f"#{number}: closed")


def on_merged(gh: GitHub, pr: dict, default_branch: str) -> None:
    base = pr["base"]["ref"]
    if base in (default_branch, HOTFIX_BASE):
        # (number) -> (kind, pr that named it); this pull request first, closing wins.
        named: dict[int, tuple[str, dict]] = {}
        for number, kind in issue_refs(pr.get("body"), gh.repo).items():
            named[number] = (kind, pr)
        # A head branch can reach `dev` more than once (merged branches are kept): what was merged
        # into it before its previous merge was handled then.
        head = pr["head"]["ref"]
        earlier = [p["merged_at"] for b in (default_branch, HOTFIX_BASE) for p in gh.merged_into(b, head)
                   if p["merged_at"] < pr["merged_at"]]
        for number, kind, source in stacked_refs(gh, head, pr["merged_at"], max(earlier, default="")):
            if number not in named or (kind == CLOSING and named[number][0] != CLOSING):
                named[number] = (kind, source)
        for number, (kind, source) in sorted(named.items()):
            issue = gh.issue(number)
            if kind == CLOSING and source is pr and base == default_branch:
                # GitHub closes it. Issue hygiene then reopens a parent with open sub-issues and
                # keeps its labels, so that parent gets its after-merge status here.
                if (issue and "pull_request" not in issue
                        and not HUMAN_ONLY.intersection(status_labels(issue))
                        and is_parent(issue) and gh.open_sub_issues(number)):
                    gh.set_status(issue, after_merge_status(gh, issue, pr))
                continue
            if issue is None or "pull_request" in issue or issue.get("state") != "open":
                continue
            if kind == CLOSING:
                close_here(gh, issue, source, pr, base)
            elif movable(issue, kind):
                gh.set_status(issue, after_merge_status(gh, issue, pr))
        return
    # Stacked: the work now waits in the pull request from `base`, if there is one.
    from_base = [p for p in gh.open_pulls() if p["head"]["ref"] == base and p["number"] != pr["number"]]
    for number, kind in issue_refs(pr.get("body"), gh.repo).items():
        issue = gh.issue(number)
        if not movable(issue, kind):
            continue
        wanted = status_from_prs(number, gh.open_pulls(), gh.repo, pr["number"], refs_would_move(issue))
        if wanted != REVIEW and from_base:
            wanted = IN_PROGRESS if all(p.get("draft") for p in from_base) else REVIEW
        gh.set_status(issue, wanted or IN_PROGRESS)


def on_closed_unmerged(gh: GitHub, pr: dict) -> None:
    if not trusted(pr):
        print(f"#{pr['number']} is from an author without write access; issues are left as they are.")
        return
    given = IN_PROGRESS if pr.get("draft") else REVIEW
    for number, kind in issue_refs(pr.get("body"), gh.repo).items():
        issue = gh.issue(number)
        if not movable(issue, kind):
            continue
        before = status_when(gh.issue_events(number), pr["created_at"])
        other = status_from_prs(number, gh.open_pulls(), gh.repo, pr["number"], refs_would_move(issue, [before]))
        if other:
            gh.set_status(issue, other)
        elif status_labels(issue) == [given]:
            gh.set_status(issue, before)


def sync(gh: GitHub, action: str, pr: dict, default_branch: str) -> int:
    if pr["head"]["ref"] in PERMANENT_HEADS:
        print(f"#{pr['number']} comes from `{pr['head']['ref']}`; promotion and merge-back are ignored.")
        return 0
    if action == "closed":
        if pr.get("merged_at"):
            on_merged(gh, pr, default_branch)
        else:
            on_closed_unmerged(gh, pr)
    elif action in OPEN_ACTIONS and pr.get("state") == "open":
        on_open(gh, pr)
    text = "## Issue status\n\n" + (
        "\n".join(f"- {line}" for line in gh.log) if gh.log else "No issue status changed."
    ) + "\n"
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary and not gh.dry_run:
        with open(summary, "a", encoding="utf-8") as handle:
            handle.write(text)
    print(text)
    return 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=["sync"])
    parser.add_argument("--pr", type=int, help="pull request number (default: from the event)")
    parser.add_argument("--action", help="event action (default: from the event)")
    parser.add_argument("--dry-run", action="store_true", help="print the writes instead of making them")
    args = parser.parse_args(argv)

    event: dict = {}
    if os.environ.get("GITHUB_EVENT_PATH") and args.pr is None:
        with open(os.environ["GITHUB_EVENT_PATH"], encoding="utf-8") as handle:
            event = json.load(handle)
    number = args.pr or (event.get("pull_request") or {}).get("number")
    action = args.action or event.get("action")
    if not number or not action:
        parser.error("needs --pr and --action outside a pull_request event")
    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")
    if not token:
        parser.error("needs GITHUB_TOKEN")
    gh = GitHub(token, os.environ["GITHUB_REPOSITORY"], dry_run=args.dry_run)
    # The pull request is read again rather than taken from the event, so a run that waited in
    # the queue acts on its current body, draft state and merge state.
    pr = gh.pull(int(number))
    default_branch = (event.get("repository") or {}).get("default_branch") or gh.default_branch()
    return sync(gh, action, pr, default_branch)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
