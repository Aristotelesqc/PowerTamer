#!/usr/bin/env python3
"""Add captures taken by the "UI captures" workflow to the `ui-screenshots` branch (#509).

The captures come from a job that ran the code of a pull request, so nothing in them is trusted:
only PNG files that `captures.json` lists, with the names the capture script gives, are copied, and
the manifest is written here from checked values.

Usage:
  publish-ui-captures.py CAPTURES_DIR CHECKOUT --pull-request N --commit SHA --run-url URL [--request JSON]

The request holds the inputs of the workflow: the manifest says which ones changed what is shown.
CHECKOUT is a clone of `ui-screenshots`. The script changes files and commits nothing.
Standard library only.
"""

from __future__ import annotations

import argparse
import json
import re
import shutil
import sys
from pathlib import Path

FILE_RE = re.compile(
    r"chrome-(?P<state>[a-z0-9]+)-(?P<page>[a-zA-Z]+)"
    r"-(?P<language>[a-zA-Z]{2,3}(?:-[a-zA-Z0-9]{2,8})*)-(?P<scheme>light|dark)"
    r"-(?P<width>[0-9]{3,4})(?:-text(?P<text>[0-9]{3}))?\.png"
)
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
MAX_FILES = 40
MAX_BYTES = 10 * 1024 * 1024
RUNS_HEADING = "## Runs\n"
VIEW_INPUTS = ("click", "profile", "scenario")


class Refused(Exception):
    pass


def read_captures(directory: Path) -> tuple[str, list[str]]:
    """The browser version and the checked file names."""
    listed = json.loads((directory / "captures.json").read_text(encoding="utf-8"))
    browser = listed.get("browser")
    if listed.get("schema") != "ui-captures/1" or not re.fullmatch(r"[0-9.]{1,40}", str(browser)):
        raise Refused("captures.json is not one of the capture script")
    names = [shot.get("file") for shot in listed.get("shots", [])]
    if not 0 < len(names) <= MAX_FILES or len(set(names)) != len(names):
        raise Refused(f"captures.json lists {len(names)} captures")
    present = {path.relative_to(directory).as_posix() for path in directory.rglob("*") if not path.is_dir()}
    if present != {"captures.json", *names}:
        raise Refused("the files are not the ones captures.json lists")
    for name in names:
        path = directory / name
        if not FILE_RE.fullmatch(name) or path.is_symlink():
            raise Refused(f"unexpected file name {name!r}")
        if path.stat().st_size > MAX_BYTES:
            raise Refused(f"{name} is too large")
        with path.open("rb") as file:
            if file.read(len(PNG_SIGNATURE)) != PNG_SIGNATURE:
                raise Refused(f"{name} is not a PNG file")
    return browser, names


def view(request: dict) -> str:
    """What the captures show beyond the plain page, as text for a table cell."""
    parts = [f"{name} {request[name]}" for name in VIEW_INPUTS if request.get(name)]
    if request.get("expand") in (False, "false"):
        parts.append("expanders as they are")
    text = "".join(char if char.isprintable() else " " for char in "; ".join(parts))
    # A character reference shows the character and never starts markup or a link.
    return re.sub(r"[^\w ,;()-]|_", lambda found: f"&#{ord(found[0])};", text)


def manifest(pull_request: int, commit: str, runs: list[dict]) -> str:
    """The manifest of a folder. The latest run that took a file is the one that describes it."""
    latest = {name: run for run in runs for name in run["files"]}
    lines = [
        f"# Chrome captures of #{pull_request} at {commit[:7]}",
        "",
        "**Chrome, not the real window.** Taken by the `UI captures` workflow in headless Chrome on",
        "`windows-latest`, from the browser fixture with simulated data. Mica is replaced by a plain",
        "color, and fonts can differ from Windows 11. These images do not replace native captures.",
        "",
        "| Image | Page | State | Language | Scheme | Width | Text | View | Chrome |",
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- |",
    ]
    for name, run in sorted(latest.items()):
        shot = FILE_RE.fullmatch(name).groupdict()
        lines.append(
            f"| [{name}]({name}) | {shot['page']} | {shot['state']} | {shot['language']} | {shot['scheme']} "
            f"| {shot['width']} px | {shot['text'] or '100'} % | {run.get('view', 'not recorded')} | [{run['browser']}]({run['url']}) |"
        )
    return "\n".join([*lines, ""])


def publish(captures: Path, checkout: Path, pull_request: int, commit: str, url: str, request: dict) -> Path:
    browser, names = read_captures(captures)
    folder = checkout / f"pr-{pull_request}" / commit[:7] / "chrome"
    folder.mkdir(parents=True, exist_ok=True)
    record = folder / "runs.json"
    runs = json.loads(record.read_text(encoding="utf-8")) if record.exists() else []
    run = {"url": url, "browser": browser, "view": view(request), "files": names}
    runs = [earlier for earlier in runs if earlier["url"] != url] + [run]
    for name in names:
        shutil.copyfile(captures / name, folder / name)
    record.write_text(json.dumps(runs, indent=2) + "\n", encoding="utf-8", newline="\n")
    (folder / "MANIFEST.md").write_text(manifest(pull_request, commit, runs), encoding="utf-8", newline="\n")

    readme = checkout / "README.md"
    text = readme.read_text(encoding="utf-8")
    link = f"pr-{pull_request}/{commit[:7]}/chrome/"
    if f"]({link})" not in text:
        if RUNS_HEADING not in text:
            raise Refused(f"README.md has no {RUNS_HEADING.strip()!r} heading")
        line = f"- [{link[:-1]}]({link}) - Chrome captures from CI, not the real window. [Details]({link}MANIFEST.md).\n"
        text = text.replace(RUNS_HEADING, f"{RUNS_HEADING}\n{line}", 1)
        readme.write_text(text, encoding="utf-8", newline="\n")
    return folder


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("captures", type=Path)
    parser.add_argument("checkout", type=Path)
    parser.add_argument("--pull-request", type=int, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--run-url", required=True)
    parser.add_argument("--request", type=json.loads, default={})
    args = parser.parse_args(argv)
    try:
        if not re.fullmatch(r"[0-9a-f]{40}", args.commit) or args.pull_request < 1:
            raise Refused("the pull request or its commit is not valid")
        folder = publish(args.captures, args.checkout, args.pull_request, args.commit, args.run_url, args.request or {})
    except (Refused, OSError, ValueError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    print(folder.relative_to(args.checkout).as_posix())
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
