#!/usr/bin/env python3
"""Run one bounded Claude Code CLI worker from a prompt file and check what it changed.

The worker uses the OAuth account signed in on this machine unless `--auth api` is given.
Standard library only.
"""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys

READ_TOOLS = ("Read", "Glob", "Grep")
EDIT_TOOLS = ("Edit", "Write")
# On Windows, Claude Code can use its PowerShell tool instead of Bash; each has its own rules.
SHELL_TOOLS = ("Bash", "PowerShell") if os.name == "nt" else ("Bash",)

# Leaves out user and project hooks, plugins, skills, MCP servers and settings files, and keeps
# the OAuth sign-in. `--bare` would refuse that sign-in. A settings file can hold an API key,
# which would win over the sign-in without a message. `~/.claude.json` is not one of those files,
# and only --settings overrides an endpoint set there.
ENDPOINT = json.dumps({"env": {"ANTHROPIC_BASE_URL": "https://api.anthropic.com"}})
ISOLATION = ["--safe-mode", "--setting-sources", "", "--settings", ENDPOINT]

# Variables that would select another credential, provider, endpoint or model alias. The last one
# is the environment form of `--bare`. CLAUDE_CONFIG_DIR stays: it chooses the signed-in account.
CREDENTIAL_VARIABLES = re.compile(
    r"ANTHROPIC_.*|CLAUDE_CODE_USE_(?!POWERSHELL_TOOL$).*|CLAUDE_CODE_SIMPLE", re.IGNORECASE
)


def utc_now():
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def resolve_cli(value):
    """Return the command that starts the native CLI, never a shell wrapper."""
    missing = "Claude Code not found; supply --claude with its native executable"
    found = shutil.which(value)
    if os.path.dirname(value):
        path = Path(found or value).resolve()
    elif not found:
        raise ValueError(missing)
    else:
        path = Path(found).resolve()
        if path.parent == Path.cwd().resolve():
            # Windows looks in the current directory before PATH, and a checkout is not a trusted source.
            raise ValueError(f"{value} was found in the current directory; supply --claude with its full path")
    if path.suffix.lower() in (".cmd", ".bat", ".ps1"):
        path = path.parent / "node_modules" / "@anthropic-ai" / "claude-code" / "bin" / "claude.exe"
    if not path.is_file():
        raise ValueError(missing)
    return [str(path.resolve())]


def worker_environment(auth):
    """Copy the environment without the variables that select something else than `auth`."""
    env = {name: value for name, value in os.environ.items() if not CREDENTIAL_VARIABLES.fullmatch(name)}
    if auth == "api":
        key = os.environ.get("ANTHROPIC_API_KEY")
        if not key:
            raise ValueError("--auth api needs ANTHROPIC_API_KEY in the environment")
        env["ANTHROPIC_API_KEY"] = key
    return env


def check_sign_in(cli, env, auth, repo):
    """Ask the CLI which credential it would use, and stop unless it is the expected kind."""
    result = subprocess.run(
        [*cli, *ISOLATION, "auth", "status"], cwd=repo, env=env, stdin=subprocess.DEVNULL,
        capture_output=True, timeout=60,
    )
    try:
        status = json.loads(result.stdout.decode("utf-8", errors="replace"))
    except json.JSONDecodeError:
        status = {}
    if not isinstance(status, dict):
        status = {}
    method = status.get("authMethod")
    if auth == "api":
        expected = {"api_key"}
    elif env.get("CLAUDE_CODE_OAUTH_TOKEN"):
        expected = {"oauth_token"}
    else:
        expected = {"claude.ai"}
    if not status.get("loggedIn") or method not in expected or status.get("apiProvider") != "firstParty":
        raise ValueError(
            f"Claude Code reports the credential {method or 'unknown'!r}, not the expected "
            f"{' or '.join(sorted(expected))!r}. No model was called and there is no fallback. "
            "Sign in with `claude auth login`, or check that this host's sandbox lets the CLI "
            "read its sign-in."
        )
    # The status also names the account and its organization: they are never recorded.
    return {"requested": auth, "method": method}


def git(repo, *args):
    return subprocess.run(
        ["git", "-C", str(repo), *args], check=True, capture_output=True, timeout=60
    ).stdout


def checkout_state(repo):
    """Map each changed or new file to a fingerprint, with HEAD. Ignored files are not covered."""
    files = {}
    entries = git(repo, "status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=all")
    for entry in entries.decode("utf-8", errors="surrogateescape").split("\0"):
        if entry:
            path = repo / entry[3:]
            content = path.read_bytes() if path.is_file() and not path.is_symlink() else b""
            files[entry[3:]] = entry[:2] + hashlib.sha256(content).hexdigest()
    return {"head": git(repo, "rev-parse", "HEAD").decode().strip(), "files": files}


def normalize_target(repo, value):
    """Return a repository path, ending in `/` for a directory, safe to put in a permission rule."""
    target = value.strip().replace("\\", "/")
    parts = target.rstrip("/").split("/")
    if (
        not target.strip("/") or target.startswith("/") or re.search(r"[*?\[\]!(),:\s]", target)
        or any(part in ("", ".", "..") for part in parts) or parts[0].lower() in (".git", ".claude")
    ):
        raise ValueError(
            f"--target {value!r} must be a file, or a directory ending in '/', relative to the "
            "repository, without wildcards, spaces or parentheses. The CLI never lets a worker "
            "edit .git/ or .claude/"
        )
    path = repo.joinpath(*parts)
    if not path.resolve().is_relative_to(repo):
        raise ValueError(f"--target {value!r} leads out of the repository")
    return "/".join(parts) + ("/" if target.endswith("/") or path.is_dir() else "")


def in_scope(name, targets):
    name = os.path.normcase(name)  # Windows ignores letter case
    return any(
        name.startswith(os.path.normcase(target)) if target.endswith("/") else name == os.path.normcase(target)
        for target in targets
    )


def check_command(value):
    """Accept `program subcommand ...`, with an optional final ` *`. Catches slips, not a bad choice."""
    words = value.split()
    fixed = words[:-1] if words and words[-1] == "*" else words
    if len(fixed) < 2 or not all(re.fullmatch(r"[\w./:=@+-]+", word) for word in fixed):
        raise ValueError(
            f"--allow-command {value!r} must name a program and its subcommand, such as "
            "'cargo test *', without shell operators, quotes or another wildcard"
        )
    if Path(fixed[0]).stem.lower() == "git":
        raise ValueError("--allow-command cannot allow git: reading needs no rule, and the caller commits")
    return " ".join(words)


def stop_tree(process):
    """Stop the worker started here with the commands it started."""
    if os.name == "nt":
        # taskkill has taken more than 10 seconds on a machine with many processes.
        try:
            stopped = subprocess.run(
                ["taskkill", "/T", "/F", "/PID", str(process.pid)], capture_output=True, timeout=60
            ).returncode == 0
        except (OSError, subprocess.TimeoutExpired):
            stopped = False
        if not stopped:
            process.kill()
            process.wait(timeout=30)
            raise OSError("taskkill failed; commands started by the worker may still be running")
    else:
        for step in (signal.SIGTERM, signal.SIGKILL):
            try:
                os.killpg(process.pid, step)
                process.wait(timeout=5)
            except ProcessLookupError:
                break
            except subprocess.TimeoutExpired:
                continue
    process.wait(timeout=30)


def run_worker(command, repo, env, prompt, output, timeout):
    """Return the exit code, or None after a timeout."""
    with (
        prompt.open("rb") as source, (output / "result.json").open("wb") as stdout,
        (output / "stderr.log").open("wb") as stderr,
    ):
        process = subprocess.Popen(
            command, cwd=repo, env=env, stdin=source, stdout=stdout, stderr=stderr,
            start_new_session=os.name != "nt",
            creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0,
        )
        try:
            return process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            stop_tree(process)
            return None
        except BaseException:
            stop_tree(process)
            raise


def read_result(path):
    try:
        result = json.loads(path.read_text(encoding="utf-8", errors="replace"))
    except json.JSONDecodeError:
        return None
    return result if isinstance(result, dict) and result.get("type") == "result" else None


def classify(exit_code, result, mode, head_moved, changed, out_of_scope):
    if exit_code is None:
        return "timeout"
    if result is None:
        return "missing_result"
    subtype = str(result.get("subtype"))
    if subtype.startswith("error_max_"):
        return "limit_reached"
    # `subtype` stays "success" when the API call itself failed, so it is never enough.
    if exit_code != 0 or result.get("is_error") is not False or subtype != "success":
        return "agent_failed"
    if head_moved:
        return "head_moved"
    if mode == "review" and changed:
        return "checkout_changed"
    if out_of_scope:
        return "out_of_scope"
    if not isinstance(result.get("result"), str) or not result["result"].strip():
        return "empty_report"
    return "success"


def denied_calls(result):
    calls = []
    for call in result.get("permission_denials") or []:
        tool_input = call.get("tool_input") or {}
        subject = tool_input.get("command") or tool_input.get("file_path") or tool_input.get("path") or ""
        calls.append(f"{call.get('tool_name')} {subject}".strip())
    return calls


def judge(repo, before, exit_code, targets, mode, output):
    """Compare the checkout with its earlier state, and return what the run record says of the run."""
    result = read_result(output / "result.json")
    after = checkout_state(repo)
    changed = sorted(
        name for name in before["files"].keys() | after["files"].keys()
        if before["files"].get(name) != after["files"].get(name)
    )
    out_of_scope = [name for name in changed if not in_scope(name, targets)]
    status = classify(exit_code, result, mode, before["head"] != after["head"], changed, out_of_scope)
    result = result or {}
    report = result.get("result")
    if isinstance(report, str) and report.strip() and status not in ("agent_failed", "limit_reached", "timeout"):
        (output / "report.md").write_text(report, encoding="utf-8", errors="replace")
    return {
        "status": status, "exitCode": exit_code, "completedAt": utc_now(),
        "error": (result.get("errors") or report) if status in ("agent_failed", "limit_reached") else None,
        "resolvedModels": sorted(result.get("modelUsage") or {}),
        "turns": result.get("num_turns"), "estimatedCostUsd": result.get("total_cost_usd"),
        "sessionId": result.get("session_id"), "deniedCalls": denied_calls(result),
        "headAfter": after["head"], "changedFiles": changed, "outOfScope": out_of_scope,
    }


def run(args):
    repo = Path(args.repo).resolve(strict=True)
    repo = Path(git(repo, "rev-parse", "--show-toplevel").decode("utf-8").strip()).resolve()
    try:
        prompt = Path(args.prompt).read_text(encoding="utf-8-sig")
    except UnicodeDecodeError as cause:
        raise ValueError(f"The brief {args.prompt} is not UTF-8; save it as UTF-8") from cause
    if not prompt.strip() or prompt.lstrip().startswith("/"):
        raise ValueError("The prompt is empty or starts with '/', which runs a slash command")
    if args.mode == "implement" and not args.target:
        raise ValueError("--mode implement needs at least one --target")
    if args.mode == "review" and (args.target or args.allow_command):
        raise ValueError("--target and --allow-command need --mode implement")
    targets = [normalize_target(repo, target) for target in args.target]
    commands = [check_command(command) for command in args.allow_command]

    output = Path(args.out).resolve()
    if output.exists():
        raise ValueError("--out must be a new directory")
    if output.is_relative_to(repo):
        ignored = subprocess.run(
            ["git", "-C", str(repo), "check-ignore", "-q", str(output / "run.json")], timeout=60
        )
        if ignored.returncode != 0:
            raise ValueError("--out inside the repository must be ignored by git; use .claude-runs/")

    tools = [*READ_TOOLS, *(EDIT_TOOLS if args.mode == "implement" else ()), *SHELL_TOOLS]
    rules = [f"Edit(/{target}{'**' if target.endswith('/') else ''})" for target in targets]
    rules += [f"{shell}({command})" for command in commands for shell in SHELL_TOOLS]
    cli = resolve_cli(args.claude)
    command = [
        *cli, "-p", *ISOLATION, "--strict-mcp-config", "--output-format", "json",
        "--permission-mode", "dontAsk", "--tools", ",".join(tools),
        "--model", args.model, "--max-turns", str(args.max_turns),
        "--max-budget-usd", str(args.max_budget_usd),
    ]
    if args.effort:
        command += ["--effort", args.effort]
    if (repo / "AGENTS.md").is_file():
        command += ["--append-system-prompt-file", str(repo / "AGENTS.md")]
    if rules:
        command += ["--allowedTools", *rules]

    before = checkout_state(repo)
    if args.mode == "implement" and before["files"]:
        raise ValueError(
            "--mode implement needs a clean worktree of its own; found: " + ", ".join(sorted(before["files"]))
        )
    if args.dry_run:
        print(json.dumps({"status": "dry_run", "auth": args.auth, "command": command}, indent=2))
        return 0

    env = worker_environment(args.auth)
    auth = check_sign_in(cli, env, args.auth, repo)
    version = subprocess.run(
        [*cli, "--version"], env=env, stdin=subprocess.DEVNULL, capture_output=True, timeout=60
    ).stdout.decode("utf-8", errors="replace").strip()

    output.mkdir(parents=True)
    (output / "prompt.md").write_text(prompt, encoding="utf-8", newline="\n")
    record = {
        "status": "running", "mode": args.mode, "auth": auth, "cliVersion": version,
        "requestedModel": args.model, "targets": targets, "allowedCommands": commands,
        "timeoutSeconds": args.timeout, "command": command, "head": before["head"],
        "startedAt": utc_now(),
    }
    write_json(output / "run.json", record)

    try:
        exit_code = run_worker(command, repo, env, output / "prompt.md", output, args.timeout)
        record.update(judge(repo, before, exit_code, targets, args.mode, output))
    except (OSError, ValueError, subprocess.SubprocessError) as cause:
        record.update({"status": "launcher_failed", "error": str(cause), "completedAt": utc_now()})
        write_json(output / "run.json", record)
        raise
    write_json(output / "run.json", record)
    summary = ("status", "error", "resolvedModels", "changedFiles", "outOfScope", "deniedCalls")
    print(json.dumps({**{key: record[key] for key in summary}, "output": str(output)}, indent=2))
    return 0 if record["status"] == "success" else 1


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--repo", default=".", help="Checkout or worktree the worker runs in")
    parser.add_argument("--prompt", required=True, help="UTF-8 brief, sent through stdin")
    parser.add_argument("--out", required=True, help="New directory for the run record, under .claude-runs/")
    parser.add_argument("--mode", choices=("review", "implement"), default="review")
    parser.add_argument("--target", action="append", default=[], help="File, or directory ending in '/', the worker may edit (repeatable)")
    parser.add_argument("--allow-command", action="append", default=[], help="Command the worker may run, such as 'cargo test *' (repeatable); it runs project code")
    parser.add_argument("--model", default="opus", help="Alias or full model ID (default: opus)")
    parser.add_argument("--effort", choices=("low", "medium", "high", "xhigh", "max"))
    parser.add_argument("--max-turns", type=int, default=15)
    parser.add_argument("--max-budget-usd", type=float, default=3.0, help="Client-side estimate; a run can pass it slightly")
    parser.add_argument("--timeout", type=int, default=900, help="Seconds before the worker is stopped")
    parser.add_argument("--auth", choices=("oauth", "api"), default="oauth", help="'api' bills ANTHROPIC_API_KEY instead of using the signed-in account")
    parser.add_argument("--claude", default="claude", help="Native Claude Code executable")
    parser.add_argument("--dry-run", action="store_true", help="Check the arguments and print the command")
    args = parser.parse_args(argv)
    if min(args.max_turns, args.max_budget_usd, args.timeout) <= 0:
        parser.error("--max-turns, --max-budget-usd and --timeout must be positive")
    try:
        return run(args)
    except (OSError, ValueError, subprocess.SubprocessError) as cause:
        print(f"Claude launcher: {cause}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
