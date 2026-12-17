#!/usr/bin/env python3
"""Find machine-specific data before it reaches the repository.

AGENTS.md: "Keep machine-specific data out of the repository: no user names, local paths,
serial numbers, monitor instance IDs or raw machine logs." Model hardware IDs (`AUS2700`)
stay allowed. This scanner looks for the forms that data takes in practice:

- a Windows profile path with a real user name (`C:\\Users\\<name>\\...`);
- a monitor or device instance ID (`DISPLAY#<model>#<n>&<8 hex digits>&<n>&UID<n>`);
- a default Windows computer name (`DESKTOP-` or `LAPTOP-` and 7 or 8 random characters);
- a machine or user SID (`S-1-5-21-` and three 9-10 digit numbers);
- a serial number given as a value (`serial_number: "<value>"`).

Obvious placeholders pass: user names such as `example`, `user` or `<name>`, environment
variables, instance IDs such as `5&00000001&0&UID0001`, and SIDs with short sub-authorities.
A line that must keep a match can carry the marker `machine-data: allow` with a reason.

Text chunks of PNG files (`tEXt`, `iTXt`, `zTXt`) are scanned too, because screenshot tools
write paths and host names there.

Usage:
  check-machine-data.py range BASE HEAD   # every non-merge commit in BASE..HEAD, and the net diff
  check-machine-data.py tree REF          # every file of a tree, e.g. origin/ui-screenshots
  check-machine-data.py pre-push          # git pre-push hook (reads the refs on stdin)

Standard library only. Exits 1 when it finds something.
"""

from __future__ import annotations

import os
import re
import struct
import subprocess
import sys
import zlib
from dataclasses import dataclass

ALLOW_MARKER = "machine-data: allow"

PLACEHOLDER_USERS = {
    "example", "user", "username", "user-name", "you", "yourname", "your-name", "me",
    "name", "someone", "alice", "bob", "public", "default", "default user", "all users",
    "runneradmin", "runner", "xxx", "foo", "test", "owner", "admin",
}

USER_PATH_RE = re.compile(
    r"(?i)\b[A-Z]:(?:\\\\|\\|/)+(?:Users|Documents and Settings)(?:\\\\|\\|/)+"
    r"(?P<user>[^\\/\s\"'`<>|:*?%$]{1,64})(?=\\|/|[\s\"'`)\],;]|$)"
)
INSTANCE_RE = re.compile(
    r"(?i)\b(?:DISPLAY|MONITOR)(?:#|\\\\|\\)[A-Z]{3}[0-9A-F]{4}(?:#|\\\\|\\)"
    r"(?P<uid>[0-9A-F]{1,2}&(?P<hex>[0-9A-F]{6,8})&[0-9A-F]{1,2}&UID(?P<n>\d+))"
)
HOSTNAME_RE = re.compile(r"\b(?:DESKTOP|LAPTOP)-(?P<id>[A-Z0-9]{7,8})\b")
SID_RE = re.compile(r"\bS-1-5-21-(?P<a>\d+)-(?P<b>\d+)-(?P<c>\d+)(?:-\d+)?\b")
SERIAL_RE = re.compile(
    r"(?i)\bserial(?:[ _-]?(?:number|no|num))?\b[\"']?\s*[:=]\s*[\"']?"
    r"(?P<value>[A-Z0-9][A-Z0-9-]{5,})"
)
PLACEHOLDER_HEX_RE = re.compile(r"(?i)^0*[0-9]{0,4}$|^[0-9A-F]0+$|^([0-9A-F])\1*$")


@dataclass(frozen=True)
class Finding:
    where: str
    kind: str
    text: str

    def render(self) -> str:
        return f"{self.where}: {self.kind}: {self.text}"


def _placeholder_user(user: str) -> bool:
    u = user.strip().lower()
    return u in PLACEHOLDER_USERS or u.startswith("<") or u.startswith("{") or u.startswith("${")


def scan_text(text: str) -> list[tuple[str, str]]:
    """Return (kind, matched text) pairs found in one line or chunk of text."""
    if ALLOW_MARKER in text:
        return []
    found: list[tuple[str, str]] = []
    for m in USER_PATH_RE.finditer(text):
        if not _placeholder_user(m.group("user")):
            found.append(("Windows profile path with a user name", m.group(0)))
    for m in INSTANCE_RE.finditer(text):
        if not PLACEHOLDER_HEX_RE.match(m.group("hex")):
            found.append(("monitor instance ID", m.group(0)))
    for m in HOSTNAME_RE.finditer(text):
        ident = m.group("id")
        if ident not in {"EXAMPLE", "XXXXXXX", "XXXXXXXX"} and len(set(ident)) > 1:
            found.append(("default Windows computer name", m.group(0)))
    for m in SID_RE.finditer(text):
        if all(len(m.group(k)) >= 8 for k in ("a", "b", "c")):
            found.append(("machine or user SID", m.group(0)))
    for m in SERIAL_RE.finditer(text):
        value = m.group("value")
        if any(c.isdigit() for c in value) and len(set(value.upper())) > 2 and not re.fullmatch(
            r"(?i)(?:x+|0+|1234567890?|123456789|abc\w*)", value
        ):
            found.append(("serial number", m.group(0)))
    return found


def png_text_chunks(data: bytes) -> list[str]:
    """Decode the textual chunks of a PNG file; [] when it is not a PNG."""
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        return []
    texts: list[str] = []
    pos = 8
    while pos + 8 <= len(data):
        (length,) = struct.unpack(">I", data[pos : pos + 4])
        ctype = data[pos + 4 : pos + 8]
        body = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        try:
            if ctype == b"tEXt":
                key, _, value = body.partition(b"\0")
                texts.append(f"{key.decode('latin-1')}={value.decode('latin-1')}")
            elif ctype == b"zTXt":
                key, _, rest = body.partition(b"\0")
                texts.append(f"{key.decode('latin-1')}={zlib.decompress(rest[1:]).decode('latin-1')}")
            elif ctype == b"iTXt":
                key, _, rest = body.partition(b"\0")
                compressed, rest = rest[0], rest[2:]
                _lang, _, rest = rest.partition(b"\0")
                _tkey, _, value = rest.partition(b"\0")
                if compressed:
                    value = zlib.decompress(value)
                texts.append(f"{key.decode('latin-1')}={value.decode('utf-8', 'replace')}")
            elif ctype == b"IEND":
                break
        except (zlib.error, IndexError, UnicodeDecodeError):
            texts.append(f"{ctype.decode('latin-1')}=<undecodable chunk>")
    return texts


def scan_blob(path: str, data: bytes, where: str) -> list[Finding]:
    findings: list[Finding] = []
    if path.lower().endswith(".png"):
        for chunk in png_text_chunks(data):
            for kind, text in scan_text(chunk):
                findings.append(Finding(f"{where} (PNG text chunk)", kind, text))
        return findings
    if b"\0" in data[:8000]:
        return findings
    for number, line in enumerate(data.decode("utf-8", "replace").splitlines(), 1):
        for kind, text in scan_text(line):
            findings.append(Finding(f"{where}:{number}", kind, text))
    return findings


def git(*args: str) -> bytes:
    return subprocess.run(["git", *args], check=True, capture_output=True).stdout


def scan_patch(patch: str, label: str) -> list[Finding]:
    """Scan the added lines of a unified diff produced with -U0."""
    findings: list[Finding] = []
    path, line_no = "?", 0
    for raw in patch.splitlines():
        if raw.startswith("+++ "):
            path = raw[6:] if raw.startswith("+++ b/") else raw[4:]
        elif raw.startswith("@@"):
            m = re.search(r"\+(\d+)", raw)
            line_no = int(m.group(1)) if m else 0
        elif raw.startswith("+") and not raw.startswith("+++"):
            for kind, text in scan_text(raw[1:]):
                findings.append(Finding(f"{path}:{line_no} ({label})", kind, text))
            line_no += 1
    return findings


def changed_pngs(*diff_args: str) -> list[str]:
    out = git("diff", "--no-renames", "--name-only", "--diff-filter=AM", "-z", *diff_args)
    return [p for p in out.decode("utf-8", "replace").split("\0") if p.lower().endswith(".png")]


def scan_commit(commit: str) -> list[Finding]:
    short = commit[:10]
    parents = git("rev-list", "--parents", "-n", "1", commit).decode().split()[1:]
    base = parents[0] if parents else git("hash-object", "-t", "tree", "/dev/null").decode().strip()
    patch = git("diff", "--no-renames", "--no-color", "--no-ext-diff", "-U0", base, commit)
    findings = scan_patch(patch.decode("utf-8", "replace"), short)
    for png in changed_pngs(base, commit):
        findings += scan_blob(png, git("cat-file", "blob", f"{commit}:{png}"), f"{png} ({short})")
    return findings


def scan_range(base: str, head: str) -> list[Finding]:
    commits = git("rev-list", "--no-merges", "--reverse", f"{base}..{head}").decode().split()
    findings: list[Finding] = []
    for commit in commits:
        findings += scan_commit(commit)
    # The net diff also covers conflict resolutions made in merge commits.
    patch = git("diff", "--no-renames", "--no-color", "--no-ext-diff", "-U0", f"{base}...{head}")
    findings += scan_patch(patch.decode("utf-8", "replace"), "net diff")
    for png in changed_pngs(f"{base}...{head}"):
        findings += scan_blob(png, git("cat-file", "blob", f"{head}:{png}"), f"{png} (net diff)")
    return dedupe(findings)


def scan_tree(ref: str) -> list[Finding]:
    findings: list[Finding] = []
    listing = git("ls-tree", "-r", "-z", "--full-tree", ref).decode("utf-8", "replace")
    for entry in filter(None, listing.split("\0")):
        meta, path = entry.split("\t", 1)
        _mode, kind, sha = meta.split()
        if kind == "blob":
            findings += scan_blob(path, git("cat-file", "blob", sha), path)
    return findings


def scan_pre_push(stdin) -> list[Finding]:
    zero = "0" * 40
    findings: list[Finding] = []
    for line in stdin:
        parts = line.split()
        if len(parts) != 4 or parts[1] == zero:
            continue  # malformed or a branch deletion
        local_sha = parts[1]
        commits = git("rev-list", "--no-merges", local_sha, "--not", "--remotes").decode().split()
        for commit in commits:
            findings += scan_commit(commit)
    return dedupe(findings)


def dedupe(findings: list[Finding]) -> list[Finding]:
    seen: set[tuple[str, str]] = set()
    unique: list[Finding] = []
    for f in findings:
        key = (f.where.split(" (")[0].rsplit(":", 1)[0], f.text)
        if key not in seen:
            seen.add(key)
            unique.append(f)
    return unique


def report(findings: list[Finding]) -> int:
    in_actions = os.environ.get("GITHUB_ACTIONS") == "true"
    for f in findings:
        if in_actions:
            print(f"::error title=Machine-specific data::{f.render()}")
        else:
            print(f.render(), file=sys.stderr)
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as fh:
            fh.write("### Machine-specific data scan\n\n")
            fh.write("\n".join(f"- `{f.render()}`" for f in findings) or "Nothing found.")
            fh.write("\n")
    if findings:
        print(
            "\nMachine-specific data found (AGENTS.md: keep it out of the repository). Replace it "
            "with a placeholder, or mark a deliberate line with `machine-data: allow` and a reason.",
            file=sys.stderr,
        )
        return 1
    return 0


def main(argv: list[str]) -> int:
    if len(argv) == 3 and argv[0] == "range":
        return report(scan_range(argv[1], argv[2]))
    if len(argv) == 2 and argv[0] == "tree":
        return report(scan_tree(argv[1]))
    if argv == ["pre-push"]:
        return report(scan_pre_push(sys.stdin))
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
