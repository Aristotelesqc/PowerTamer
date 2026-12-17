#!/usr/bin/env python3
"""Mechanical checks of the ADR and research-report rules in AGENTS.md (not their meaning).

`tree REF` checks every ADR at REF:
- the title is `# ADR NNNN: ...` and matches the file number;
- `- Status:` starts with a known status and `- Date:` is `YYYY-MM-DD`;
- `docs/adr/README.md` indexes each ADR once (table row, or the "Under review" list), with
  the same status and its date (or acceptance date);
- an accepted ADR that supersedes or amends another ADR is named back in that ADR
  (the `Partially superseded by` / `Amended by` notes of the documentation alignment rule).

`pr BASE HEAD` checks what a pull request changes (BASE...HEAD):
- a pull request that adds an ADR or changes a status line changes documentation only;
- an existing ADR keeps its title and its `- Date:` line;
- a pull request that adds a proposed ADR changes no other ADR (back-notes come with acceptance);
- an added research report is named `YYYY-MM-DD-<topic>.md`, starts with a provenance block, and
  has its prompt (`...-prompt.md`) beside it or linked from that block.

Usage: check-adr-rules.py tree REF
       check-adr-rules.py pr BASE HEAD
Standard library only. Exits 1 when a rule fails.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys

ADR_DIR = "docs/adr"
RESEARCH_DIR = "docs/research"
ADR_RE = re.compile(r"^docs/adr/(\d{4})-[^/]+\.md$")
STATUSES = ("proposed", "accepted", "rejected", "deprecated", "superseded")
TITLE_RE = re.compile(r"^# ADR (\d{4}): \S", re.MULTILINE)
STATUS_RE = re.compile(r"^- Status: *(.*)$", re.MULTILINE)
DATE_RE = re.compile(r"^- Date: *(.*)$", re.MULTILINE)
ACCEPTED_RE = re.compile(r"^- Accepted: *(\d{4}-\d{2}-\d{2})", re.MULTILINE)
# Header fields after which the targets must carry a back-note once the ADR is accepted.
FORWARD_FIELDS = re.compile(
    r"^- (?:Supersedes|Partially supersedes|Supersedes in part|Supersedes, in part|Amends)\b"
)
REPORT_NAME_RE = re.compile(r"^\d{4}-\d{2}-\d{2}-[a-z0-9][a-z0-9.-]*\.md$")
# Research files that are inputs or reviews rather than a model's report.
NOT_A_REPORT = re.compile(
    r"-(?:prompt|context|review|verification|reconciliation)(?:-rev[0-9.]+)?\.md$"
)
# Supersede and amend notes; a plain cross-reference is not a back-note.
NOTE_WORDS = re.compile(r"(?i)supersed|amend")
DOC_ONLY = re.compile(r"\.md$|^docs/")


def git(*args: str) -> str:
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout


def show(ref: str, path: str) -> str | None:
    try:
        return subprocess.run(
            ["git", "show", f"{ref}:{path}"], check=True, capture_output=True, text=True
        ).stdout
    except subprocess.CalledProcessError:
        return None


def list_dir(ref: str, directory: str) -> list[str]:
    out = git("ls-tree", "--name-only", f"{ref}:{directory}")
    return [f"{directory}/{name}" for name in out.splitlines()]


def header(text: str) -> str:
    """The front matter of an ADR: everything before the first `## ` heading."""
    m = re.search(r"^## ", text, re.MULTILINE)
    return text[: m.start()] if m else text


def field_blocks(head: str) -> list[str]:
    """Split the `- Field:` list of an ADR header into one string per field."""
    blocks: list[str] = []
    for line in head.splitlines():
        if line.startswith("- "):
            blocks.append(line)
        elif blocks and line.startswith("  "):
            blocks[-1] += "\n" + line
    return blocks


def first(regex: re.Pattern, text: str) -> str | None:
    m = regex.search(text)
    return m.group(1).strip() if m else None


def check_tree(ref: str) -> list[tuple[str, str]]:
    errors: list[tuple[str, str]] = []
    adrs = {p: show(ref, p) or "" for p in list_dir(ref, ADR_DIR) if ADR_RE.match(p)}
    readme = show(ref, f"{ADR_DIR}/README.md") or ""
    rows = {
        m.group(2): (m.group(1), m.group(3).strip(), m.group(4).strip())
        for m in re.finditer(
            r"^\| *(\d{4}) *\| *\[[^\]]*\]\((\d{4}-[^)]+\.md)\) *\| *([^|]*)\| *([^|]*)\|",
            readme,
            re.MULTILINE,
        )
    }
    readme_files = re.findall(r"^\| *\d{4} *\| *\[[^\]]*\]\((\d{4}-[^)]+\.md)\)", readme, re.MULTILINE)
    # ADRs under review are listed below the table: `- [ADR NNNN: title](file) (proposed, date, ...)`.
    for m in re.finditer(
        r"^- \[ADR \d{4}:[^\]]*\]\((\d{4}-[^)]+\.md)\) \(([a-z]+), (\d{4}-\d{2}-\d{2})",
        readme,
        re.MULTILINE,
    ):
        readme_files.append(m.group(1))
        rows[m.group(1)] = ("", m.group(2), m.group(3))

    for path, text in sorted(adrs.items()):
        number = ADR_RE.match(path).group(1)
        name = os.path.basename(path)
        title = TITLE_RE.search(text)
        if not title:
            errors.append((path, "the first heading is not `# ADR NNNN: <title>`"))
        elif title.group(1) != number:
            errors.append((path, f"the title says ADR {title.group(1)}, the file name {number}"))
        status = first(STATUS_RE, text)
        date = first(DATE_RE, text)
        if status is None:
            errors.append((path, "no `- Status:` line"))
        elif not status.lower().startswith(STATUSES):
            errors.append((path, f"status `{status}` is not one of {', '.join(STATUSES)}"))
        if date is None:
            errors.append((path, "no `- Date:` line"))
        elif not re.fullmatch(r"\d{4}-\d{2}-\d{2}", date):
            errors.append((path, f"date `{date}` is not YYYY-MM-DD"))

        count = readme_files.count(name)
        if count != 1:
            errors.append((f"{ADR_DIR}/README.md", f"{count} index rows for {name}, expected 1"))
        elif name in rows:
            _num, row_status, row_date = rows[name]
            if status and not row_status.lower().startswith(status.split()[0].lower()):
                errors.append(
                    (f"{ADR_DIR}/README.md", f"{name}: index status `{row_status}`, ADR says `{status}`")
                )
            accepted = first(ACCEPTED_RE, text)
            if date and row_date not in (date, accepted):
                errors.append(
                    (f"{ADR_DIR}/README.md", f"{name}: index date `{row_date}`, ADR says `{date}`")
                )

        if status and status.lower().startswith("accepted"):
            for block in field_blocks(header(text)):
                if not FORWARD_FIELDS.match(block):
                    continue
                for target in sorted(set(re.findall(r"\]\((\d{4}-[^)#\s]+\.md)", block))):
                    target_path = f"{ADR_DIR}/{target}"
                    if target == name or target_path not in adrs:
                        continue
                    back = adrs[target_path]
                    named = [
                        l for l in back.splitlines() if name in l or re.search(rf"\bADR {number}\b", l)
                    ]
                    if not any(NOTE_WORDS.search(l) for l in named):
                        field = block.split(":", 1)[0][2:]
                        errors.append(
                            (
                                target_path,
                                f"ADR {number} ({field}) changes this ADR, but it does not name "
                                f"ADR {number} back (add a dated `Partially superseded by` or "
                                "`Amended by` note)",
                            )
                        )
    for name in readme_files:
        if f"{ADR_DIR}/{name}" not in adrs:
            errors.append((f"{ADR_DIR}/README.md", f"the index names a missing file {name}"))
    return errors


def changed(base: str, head: str) -> list[tuple[str, str]]:
    out = git("diff", "--no-renames", "--name-status", f"{base}...{head}")
    pairs = []
    for line in out.splitlines():
        status, path = line.split("\t", 1)
        pairs.append((status[0], path))
    return pairs


def check_pr(base: str, head: str) -> list[tuple[str, str]]:
    errors: list[tuple[str, str]] = []
    merge_base = git("merge-base", base, head).strip()
    files = changed(base, head)
    adr_changes = [(s, p) for s, p in files if ADR_RE.match(p)]

    added_adrs = [p for s, p in adr_changes if s == "A"]
    status_changed = []
    for s, p in adr_changes:
        if s != "M":
            continue
        old, new = show(merge_base, p) or "", show(head, p) or ""
        old_status = first(STATUS_RE, old) or ""
        if old_status != (first(STATUS_RE, new) or ""):
            status_changed.append(p)
        if old_status.lower().startswith("proposed"):
            continue  # a proposed ADR is still a draft: its title and date may change
        old_date, new_date = first(DATE_RE, old), first(DATE_RE, new)
        if old_date != new_date:
            errors.append((p, f"`- Date:` changed from `{old_date}` to `{new_date}`; it stays the original date"))
        old_title = next((l for l in old.splitlines() if l.startswith("# ")), None)
        new_title = next((l for l in new.splitlines() if l.startswith("# ")), None)
        if old_title != new_title:
            errors.append((p, f"the title changed from `{old_title}` to `{new_title}`; a new decision needs a new ADR"))

    if added_adrs or status_changed:
        code = [p for s, p in files if s != "D" and not DOC_ONLY.search(p)]
        if code:
            why = ", ".join(added_adrs + status_changed)
            errors.append(
                (
                    code[0],
                    f"this pull request adds an ADR or changes a status ({why}), so it carries no "
                    f"code; move these to their own pull request: {', '.join(code[:8])}"
                    + (" ..." if len(code) > 8 else ""),
                )
            )

    proposed_added = [
        p for p in added_adrs if (first(STATUS_RE, show(head, p) or "") or "").lower().startswith("proposed")
    ]
    if proposed_added:
        numbers = "|".join(ADR_RE.match(p).group(1) for p in proposed_added)
        mention = re.compile(rf"\bADR (?:{numbers})\b|\b(?:{numbers})-[^)\s]+\.md")
        for s, p in adr_changes:
            if p in proposed_added or s != "M":
                continue
            diff = git("diff", "--no-color", "--no-ext-diff", merge_base, head, "--", p)
            added = [l for l in diff.splitlines() if l.startswith("+") and not l.startswith("+++")]
            if not any(mention.search(l) for l in added):
                continue  # an unrelated edit, such as a link or typo fix
            errors.append(
                (
                    p,
                    f"a pull request that proposes {', '.join(proposed_added)} changes no other ADR; "
                    "back-notes in earlier ADRs come with the acceptance",
                )
            )

    research = {os.path.basename(p) for p in list_dir(head, RESEARCH_DIR)} if show(head, RESEARCH_DIR) is not None else set()
    for s, p in files:
        if s != "A" or not p.startswith(f"{RESEARCH_DIR}/") or not p.endswith(".md"):
            continue
        name = os.path.basename(p)
        if not REPORT_NAME_RE.match(name):
            errors.append((p, "a research file is named `YYYY-MM-DD-<topic>.md` (lower case)"))
            continue
        if NOT_A_REPORT.search(name):
            continue
        text = show(head, p) or ""
        opening = "\n".join(text.splitlines()[:15])
        if not re.search(r"provenance", opening, re.IGNORECASE):
            errors.append((p, "a research report starts with a provenance block (model, date, revision examined)"))
        stem = name[: -len(".md")]
        twin = any(other.startswith(stem + "-prompt") for other in research)
        linked = re.search(r"\]\(([^)]*-prompt[^)]*\.md)\)", opening)
        stated = re.search(r"no (?:separate )?(?:research )?prompt", opening, re.IGNORECASE)
        if not twin and not linked and not stated:
            errors.append(
                (
                    p,
                    f"no prompt beside it: add `{stem}-prompt.md`, link the prompt from the "
                    "provenance block, or say there that the report has no separate prompt",
                )
            )
    return errors


def report(errors: list[tuple[str, str]], what: str) -> int:
    for path, message in errors:
        print(f"::error file={path}::{message}")
    if errors:
        return 1
    print(f"ADR rules OK ({what}).")
    return 0


def main(argv: list[str]) -> int:
    if len(argv) == 2 and argv[0] == "tree":
        return report(check_tree(argv[1]), f"tree {argv[1]}")
    if len(argv) == 3 and argv[0] == "pr":
        return report(check_pr(argv[1], argv[2]), f"{argv[1][:10]}...{argv[2][:10]}")
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
