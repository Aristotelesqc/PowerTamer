#!/usr/bin/env python3
"""Mechanical checks on docs/adr/DECISIONS.md (not its meaning).

- Every numbered ADR file has exactly one row in the status table, and no row names a missing file.
- Each row's status cell starts with the ADR's own `- Status:` value.
- Every relative link and section anchor in the digest resolves.

Usage: check-adr-digest-facts.py <adr-directory>
"""
import os
import re
import sys

adr_dir = sys.argv[1]
digest_path = os.path.join(adr_dir, "DECISIONS.md")
digest = open(digest_path, encoding="utf-8").read()
errors = []

adr_files = sorted(f for f in os.listdir(adr_dir) if re.fullmatch(r"\d{4}-.+\.md", f))
rows = re.findall(r"^\| \[(\d{4})\]\(([^)]+)\)[^|]*\| ([^|]+) \|", digest, re.MULTILINE)
row_files = [f for _, f, _ in rows]
for f in adr_files:
    if row_files.count(f) != 1:
        errors.append(f"{f}: {row_files.count(f)} status table rows, expected 1")
for number, f, status in rows:
    if not f.startswith(number + "-"):
        errors.append(f"row {number} links to {f}")
    if f not in adr_files:
        errors.append(f"row {number} names a missing file {f}")
        continue
    m = re.search(r"^- Status: (\S+)", open(os.path.join(adr_dir, f), encoding="utf-8").read(), re.MULTILINE)
    if not m:
        errors.append(f"{f}: no '- Status:' line")
    elif not status.strip().startswith(m.group(1)):
        errors.append(f"{f}: table status '{status.strip()}' does not start with '{m.group(1)}'")


def slug(heading):
    heading = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", heading).strip().lower()
    return re.sub(r"[^\w\- ]", "", heading).replace(" ", "-")


def anchors(path):
    found = set()
    in_code = False
    for line in open(path, encoding="utf-8"):
        if line.startswith("```"):
            in_code = not in_code
        elif not in_code and line.startswith("#"):
            found.add(slug(re.sub(r"^#+ ", "", line)))
    return found


for target, anchor in re.findall(r"\]\(([^)#\s]*)(#[^)\s]*)?\)", digest):
    if re.match(r"[a-z]+:", target):
        continue
    path = os.path.normpath(os.path.join(adr_dir, target)) if target else digest_path
    if not os.path.exists(path):
        errors.append(f"broken link {target}")
    elif anchor and path.endswith(".md") and anchor[1:] not in anchors(path):
        errors.append(f"broken anchor {target}{anchor}")

for e in errors:
    print(f"::error file={digest_path}::{e}")
if errors:
    sys.exit(1)
print(f"Digest facts OK: {len(adr_files)} ADRs, {len(rows)} rows.")
