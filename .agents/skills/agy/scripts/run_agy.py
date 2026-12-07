#!/usr/bin/env python3
"""Run one bounded AGY turn from a UTF-8 prompt file, retaining verifiable local artifacts."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path, PureWindowsPath
import re
import shutil
import subprocess
import sys


def utc_now():
    return datetime.now(timezone.utc).isoformat()


def write_json(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def executable(value):
    candidate = shutil.which(value) or str(Path(value).resolve())
    path = Path(candidate)
    if path.suffix.lower() in (".cmd", ".bat", ".ps1"):
        native = path.with_suffix(".exe")
        if native.is_file():
            path = native
        else:
            raise ValueError("Use --agy with a native AGY executable, not a shell wrapper")
    if not path.is_file():
        raise ValueError("AGY not found; resolve it on PATH or supply --agy with its native executable")
    return str(path.resolve())


def git_state(repo):
    def read(*args):
        result = subprocess.run(
            ["git", "-C", str(repo), *args], check=True, capture_output=True,
            timeout=10,
        )
        return result.stdout
    return {
        "head": read("rev-parse", "HEAD").decode("utf-8").strip(),
        "status": read("status", "--porcelain").decode("utf-8").rstrip("\r\n"),
        "trackedDiffSha256": hashlib.sha256(read("diff", "--no-ext-diff", "--binary", "HEAD", "--")).hexdigest(),
    }


def extract_telemetry(path):
    """Parse stream-json events into final result and audit metadata without trusting partials."""
    result = None
    conversation = None
    ignored = 0
    permission_mode = None
    resolved_model = None
    resolved_agent = None
    tools_used = set()
    command_steps = set()
    fallback_commands = 0
    error_steps = set()
    fallback_errors = 0
    subagents = []
    seen_subagents = set()

    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        if not line.strip():
            continue
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            ignored += 1
            continue
        if not isinstance(event, dict):
            ignored += 1
            continue
        kind = event.get("event")
        if kind == "init":
            init = event.get("init") if isinstance(event.get("init"), dict) else {}
            conversation = event.get("conversation_id") or init.get("conversation_id") or conversation
            permission_mode = init.get("permission_mode") or permission_mode
            resolved_model = init.get("model") or resolved_model
            resolved_agent = init.get("agent") or resolved_agent
        elif kind == "step_update":
            step = event.get("step_update")
            if not isinstance(step, dict):
                continue
            step_index = step.get("step_index")
            tool_name = step.get("tool_name")
            tool_info = step.get("tool_info") if isinstance(step.get("tool_info"), dict) else None
            if not tool_name and tool_info:
                tool_name = tool_info.get("name")
            if isinstance(tool_name, str) and tool_name:
                tools_used.add(tool_name)
                if tool_name == "run_command":
                    if step_index is not None:
                        command_steps.add(step_index)
                    elif step.get("state") == "DONE":
                        fallback_commands += 1
            if tool_info and tool_info.get("error"):
                if step_index is not None:
                    error_steps.add(step_index)
                elif step.get("state") == "DONE":
                    fallback_errors += 1
            subagent_info = step.get("subagent_info")
            if isinstance(subagent_info, dict) and isinstance(subagent_info.get("subagents"), list):
                for entry in subagent_info["subagents"]:
                    if not isinstance(entry, dict):
                        continue
                    record = {
                        "type_name": entry.get("type_name"),
                        "role": entry.get("role"),
                        "conversation_id": entry.get("conversation_id"),
                    }
                    key = (record["type_name"], record["role"], record["conversation_id"])
                    if key not in seen_subagents:
                        seen_subagents.add(key)
                        subagents.append(record)
        elif kind == "result":
            # A malformed final event invalidates an earlier result instead of hiding it.
            result = event.get("result") if isinstance(event.get("result"), dict) else {}

    if isinstance(result, dict):
        conversation = result.get("conversation_id") or conversation
    return {
        "result": result,
        "conversation": conversation,
        "ignored": ignored,
        "permissionMode": permission_mode,
        "resolvedModel": resolved_model,
        "resolvedAgent": resolved_agent,
        "toolsUsed": sorted(tools_used),
        "commandCount": len(command_steps) + fallback_commands,
        "toolErrors": len(error_steps) + fallback_errors,
        "subagents": subagents,
    }


def extract_result(path):
    """Accept only a final result, never a streamed partial response or a successful exit alone."""
    telemetry = extract_telemetry(path)
    return telemetry["result"], telemetry["conversation"], telemetry["ignored"]


def _resolve_json_object(value, flag, validator=None):
    if value is None:
        return None
    text = value.strip()
    if not text:
        raise ValueError(f"{flag} must not be empty")
    if not text.startswith("{"):
        candidate = Path(text)
        if candidate.is_file():
            try:
                parsed = json.loads(candidate.read_text(encoding="utf-8-sig"))
            except json.JSONDecodeError as cause:
                raise ValueError(f"{flag} file must contain valid JSON") from cause
            if not isinstance(parsed, dict):
                raise ValueError(f"{flag} file must contain a JSON object")
            if validator:
                validator(parsed)
            return str(candidate.resolve(strict=True))
    try:
        parsed = json.loads(text)
    except json.JSONDecodeError as cause:
        raise ValueError(f"{flag} must be valid inline JSON or an existing JSON file") from cause
    if not isinstance(parsed, dict):
        raise ValueError(f"{flag} inline JSON must be a JSON object")
    if validator:
        validator(parsed)
    return text


def resolve_json_schema(value):
    return _resolve_json_object(value, "--json-schema")


# Allowlist for session-only --settings. A rule that does not match a known safe shape is refused:
# a blocklist of patterns cannot be complete (catch-all regexes, shells and interpreters have too
# many spellings). This guards against caller mistakes; it does not replace reviewing each rule.
_TOOL_PERMISSIONS = frozenset({"request-review", "proceed-in-sandbox", "strict"})
_PERMISSION_LISTS = ("allow", "ask", "deny")
_PATH_ACTIONS = frozenset({"read_file", "write_file"})
_OTHER_ACTIONS = frozenset({"read_url", "execute_url", "mcp"})
_SHELL_METACHARACTERS = frozenset("&|;<>`$%^\r\n")
_REGEX_MAX_EXPANSIONS = 64

# Programs a command rule may start with, the subcommands allowed for each, and the options refused
# because they run another program, write a file or read outside the workspace. Cargo builds and
# runs project code (build scripts, tests): allow it only for the project under review.
_COMMAND_PROGRAMS = {
    "git": {
        "subcommands": frozenset({"status", "diff", "show", "log", "grep", "rev-parse", "ls-files", "blame"}),
        "options": ("--output", "--ext-diff", "--textconv", "--no-index", "--open-files-in-pager", "-O"),
        "short_flags": "",
    },
    "rg": {
        "subcommands": None,
        "options": ("--pre", "--pre-glob", "--search-zip", "--hostname-bin"),
        "short_flags": "z",
    },
    "cargo": {
        "subcommands": frozenset({"test", "check", "clippy", "build", "fmt"}),
        "options": ("--config", "--target-dir", "--manifest-path", "-Z"),
        "short_flags": "Z",
    },
}


def _validate_exact_command(command):
    if not command or command != command.strip():
        raise ValueError("--settings command() rules must be a non-empty exact command in run_agy.py")
    if any(ch in _SHELL_METACHARACTERS for ch in command) or '"' in command or "'" in command:
        raise ValueError("--settings command() rules cannot contain quotes or shell metacharacters in run_agy.py")
    tokens = command.split()
    program = PureWindowsPath(tokens[0]).name.lower().removesuffix(".exe")
    if tokens[0] != PureWindowsPath(tokens[0]).name or program not in _COMMAND_PROGRAMS:
        allowed = ", ".join(sorted(_COMMAND_PROGRAMS))
        raise ValueError(f"--settings command() rules must start with one of: {allowed} (bare name) in run_agy.py")
    spec = _COMMAND_PROGRAMS[program]
    args = tokens[1:]
    if spec["subcommands"] is not None:
        if not args or args[0] not in spec["subcommands"]:
            allowed = ", ".join(sorted(spec["subcommands"]))
            raise ValueError(f"--settings {program} rules must name one of these subcommands first: {allowed}")
        args = args[1:]
    for arg in args:
        for option in spec["options"]:
            if arg == option or (option.startswith("--") and arg.startswith(option + "=")) or (
                not option.startswith("--") and arg.startswith(option)
            ):
                raise ValueError(f"--settings {program} rules cannot use {option} in run_agy.py")
        if spec["short_flags"] and arg.startswith("-") and not arg.startswith("--"):
            if any(flag in arg[1:] for flag in spec["short_flags"]):
                raise ValueError(f"--settings {program} rules cannot use -{spec['short_flags']} in run_agy.py")


class _RegexShapeError(ValueError):
    pass


def _expand_literal_regex(pattern):
    """Expand a regex made only of literals, groups, alternation and `?` into its finite strings."""
    pos = 0

    def parse_alternation():
        nonlocal pos
        branches = [parse_sequence()]
        while pos < len(pattern) and pattern[pos] == "|":
            pos += 1
            branches.append(parse_sequence())
        out = []
        for branch in branches:
            out.extend(branch)
        return out

    def parse_sequence():
        nonlocal pos
        results = [""]
        while pos < len(pattern) and pattern[pos] not in "|)":
            atom = parse_atom()
            if pos < len(pattern) and pattern[pos] == "?":
                pos += 1
                atom = atom + [""]
            results = [left + right for left in results for right in atom]
            if len(results) > _REGEX_MAX_EXPANSIONS:
                raise _RegexShapeError("expands to too many commands")
        return results

    def parse_atom():
        nonlocal pos
        ch = pattern[pos]
        if ch == "(":
            pos += 1
            if pattern.startswith("?:", pos):
                pos += 2
            elif pos < len(pattern) and pattern[pos] == "?":
                raise _RegexShapeError("uses a group modifier")
            inner = parse_alternation()
            if pos >= len(pattern) or pattern[pos] != ")":
                raise _RegexShapeError("has an unbalanced group")
            pos += 1
            return inner
        if ch == "\\":
            if pos + 1 >= len(pattern) or pattern[pos + 1].isalnum():
                raise _RegexShapeError("uses a character class or escape sequence")
            pos += 2
            return [pattern[pos - 1]]
        if ch in ".[]{}*+?^$":
            raise _RegexShapeError(f"uses {ch!r}")
        pos += 1
        return [ch]

    expanded = parse_alternation()
    if pos != len(pattern):
        raise _RegexShapeError("has an unbalanced group")
    if len(expanded) > _REGEX_MAX_EXPANSIONS:
        raise _RegexShapeError("expands to too many commands")
    return expanded


def _validate_command_regex(pattern):
    if not (pattern.startswith("^") and pattern.endswith("$") and not pattern.endswith("\\$")):
        raise ValueError("--settings command(regex:...) rules must be anchored with ^ and $ in run_agy.py")
    try:
        commands = _expand_literal_regex(pattern[1:-1])
    except _RegexShapeError as error:
        raise ValueError(
            f"--settings command(regex:...) rule {error}; run_agy.py accepts only literals, "
            "groups, | and ? so that every matching command can be checked"
        ) from None
    for command in commands:
        _validate_exact_command(command)


def _validate_path_rule(action, target):
    if not target.strip() or target != target.strip() or target == "*" or "**" in target:
        raise ValueError(f"--settings cannot allow {action}({target}) in run_agy.py; name a directory or file")
    segments = target.replace("\\", "/").rstrip("/").split("/")
    if any("*" in segment for segment in segments[:-1]):
        raise ValueError(f"--settings {action}() rules may use * only in the last path segment in run_agy.py")


def _validate_allow_rule(rule):
    match = re.fullmatch(r"([a-z_]+)\((.*)\)", rule, re.DOTALL)
    if not match:
        raise ValueError(f"--settings allow rule {rule!r} is not of the form action(target) in run_agy.py")
    action, target = match.group(1), match.group(2)
    if action == "command":
        if target.startswith("regex:"):
            _validate_command_regex(target[len("regex:"):])
        else:
            _validate_exact_command(target)
    elif action in _PATH_ACTIONS:
        _validate_path_rule(action, target)
    elif action in _OTHER_ACTIONS:
        if not target.strip() or target.strip() in ("*", "**"):
            raise ValueError(f"--settings cannot allow wildcard {action}({target}) rules in run_agy.py")
    else:
        raise ValueError(f"--settings cannot allow {action}(...) rules in run_agy.py")


def _validate_settings_object(parsed):
    if "dangerouslySkipPermissions" in parsed and parsed["dangerouslySkipPermissions"] is not False:
        raise ValueError("--settings cannot enable dangerouslySkipPermissions in run_agy.py")
    if "toolPermission" in parsed and parsed["toolPermission"] not in _TOOL_PERMISSIONS:
        allowed = ", ".join(sorted(_TOOL_PERMISSIONS))
        raise ValueError(f"--settings toolPermission must be one of: {allowed} in run_agy.py")
    if "enableTerminalSandbox" in parsed and parsed["enableTerminalSandbox"] is not True:
        raise ValueError("--settings cannot disable enableTerminalSandbox in run_agy.py")
    if "allowNonWorkspaceAccess" in parsed and parsed["allowNonWorkspaceAccess"] is not False:
        raise ValueError(
            "--settings cannot enable allowNonWorkspaceAccess in run_agy.py; "
            "use --add-dir or targeted path rules"
        )
    if "permissions" not in parsed:
        return
    permissions = parsed["permissions"]
    if not isinstance(permissions, dict):
        raise ValueError("--settings permissions must be an object in run_agy.py")
    for key in _PERMISSION_LISTS:
        if key in permissions and not (
            isinstance(permissions[key], list) and all(isinstance(entry, str) for entry in permissions[key])
        ):
            raise ValueError(f"--settings permissions.{key} must be a list of strings in run_agy.py")
    for entry in permissions.get("allow", []):
        _validate_allow_rule(entry)


def resolve_settings(value):
    return _resolve_json_object(value, "--settings", validator=_validate_settings_object)


def classify_status(exit_code, timed_out_by_python, telemetry, stderr_text, capture_error):
    if timed_out_by_python:
        return "timeout"
    if exit_code is None:
        return "launch_failed"
    result = telemetry["result"]
    finished_reason = result.get("finished_reason") if isinstance(result, dict) else None
    if finished_reason == "print_timeout":
        return "timeout"
    stderr_lower = stderr_text.lower()
    if exit_code == 3:
        # AGY exits 3 both for --print-timeout and for agent/model API failures (AGY_ERROR).
        if "[agy] print timeout after" in stderr_lower:
            return "timeout"
        if finished_reason == "interrupted":
            return "interrupted"
        if isinstance(result, dict) and (
            result.get("status") == "ERROR" or finished_reason == "error" or result.get("error")
        ):
            return "agent_failed"
        if "agy_error" in stderr_lower:
            return "agent_failed"
        return "cli_failed"
    if exit_code != 0:
        return "cli_failed"
    if capture_error:
        return "capture_failed"
    if result is None:
        return "missing_result"
    if result.get("status") != "SUCCESS":
        return "agent_failed"
    if finished_reason:
        return "interrupted" if finished_reason == "interrupted" else "incomplete_result"
    response = result.get("response")
    if not isinstance(response, str) or not response.strip():
        return "empty_response"
    return "success"


def run(args):
    repo = Path(args.repo).resolve(strict=True)
    if not repo.is_dir():
        raise ValueError("--repo must be a working directory")
    prompt_path = Path(args.prompt).resolve(strict=True)
    prompt = prompt_path.read_text(encoding="utf-8-sig")
    if not prompt.strip():
        raise ValueError("The prompt is empty")
    if prompt.lstrip().startswith("/"):
        raise ValueError(
            "Prompt starts with '/', which triggers AGY slash-command expansion "
            "(and fails with exit 2 in stream-json for CLI-handled commands); "
            "rephrase the first line or use a standalone agy subcommand"
        )
    output = Path(args.out).resolve()
    if output.exists():
        raise ValueError("--out must be a new directory; do not mix or overwrite earlier runs")
    agent = None
    if args.agent is not None:
        agent = args.agent.strip()
        if not agent:
            raise ValueError("--agent must not be empty")
    added_dirs = []
    for entry in args.add_dir:
        resolved_dir = Path(entry).resolve(strict=True)
        if not resolved_dir.is_dir():
            raise ValueError("--add-dir must be an existing directory")
        added_dirs.append(str(resolved_dir))
    json_schema = resolve_json_schema(args.json_schema)
    settings_arg = resolve_settings(args.settings)
    cli = executable(args.agy)
    before = None if args.snapshot else git_state(repo)
    command = [
        cli, "--model", args.model, "--mode", args.mode, "--sandbox",
        "--log-file", str(output / "agy.log"), "--print-timeout", f"{args.timeout}s",
        "--input-format", "stream-json", "--output-format", "stream-json",
    ]
    if args.effort:
        command.extend(["--effort", args.effort])
    if agent:
        command.extend(["--agent", agent])
    for directory in added_dirs:
        command.extend(["--add-dir", directory])
    if json_schema:
        command.extend(["--json-schema", json_schema])
    if settings_arg:
        command.extend(["--settings", settings_arg])
    if args.conversation:
        command.extend(["--conversation", args.conversation])
    metadata = {
        "model": args.model, "effort": args.effort, "agent": agent, "mode": args.mode,
        "inputMode": "snapshot" if args.snapshot else "checkout",
        "repo": str(repo), "addedDirs": added_dirs, "jsonSchema": json_schema,
        "settings": settings_arg, "before": before,
        "promptPath": str(prompt_path), "promptSha256": hashlib.sha256(prompt.encode("utf-8")).hexdigest(),
        "requestedConversation": args.conversation, "timeoutSeconds": args.timeout,
        "command": command,
    }
    if args.dry_run:
        print(json.dumps({**metadata, "status": "dry_run"}, indent=2))
        return 0
    output.mkdir(parents=True, exist_ok=False)
    input_path = output / "input.ndjson"
    event = {"event": "user", "message": {"role": "user", "content": prompt}}
    input_path.write_text(json.dumps(event, ensure_ascii=False) + "\n", encoding="utf-8")
    metadata.update({"startedAt": utc_now(), "status": "running"})
    write_json(output / "run.json", metadata)
    exit_code = None
    timed_out_by_python = False
    error = None
    try:
        with input_path.open("rb") as source, (output / "events.ndjson").open("wb") as stdout, (output / "stderr.log").open("wb") as stderr:
            process = subprocess.run(
                command, cwd=repo, stdin=source, stdout=stdout, stderr=stderr,
                timeout=args.timeout + 10,
                creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0,
            )
        exit_code = process.returncode
    except subprocess.TimeoutExpired:
        timed_out_by_python = True
    except OSError as cause:
        error = str(cause)

    capture_error = False
    try:
        telemetry = extract_telemetry(output / "events.ndjson")
    except OSError as cause:
        telemetry = {
            "result": None, "conversation": None, "ignored": 0,
            "permissionMode": None, "resolvedModel": None, "resolvedAgent": None,
            "toolsUsed": [], "commandCount": 0, "toolErrors": 0, "subagents": [],
        }
        error = error or str(cause)
        capture_error = True

    try:
        stderr_text = (output / "stderr.log").read_text(encoding="utf-8", errors="replace")
    except OSError:
        stderr_text = ""

    status = classify_status(exit_code, timed_out_by_python, telemetry, stderr_text, capture_error)
    result = telemetry["result"]
    conversation = telemetry["conversation"]
    finished_reason = result.get("finished_reason") if isinstance(result, dict) else None
    if status == "success":
        (output / "report.md").write_text(result["response"], encoding="utf-8")

    try:
        after = None if args.snapshot else git_state(repo)
    except (OSError, subprocess.SubprocessError) as cause:
        after = {"error": str(cause)}
    metadata.update({
        "completedAt": utc_now(), "status": status, "exitCode": exit_code,
        "conversationId": conversation,
        "permissionMode": telemetry["permissionMode"],
        "resolvedModel": telemetry["resolvedModel"],
        "resolvedAgent": telemetry["resolvedAgent"],
        "agentStatus": result.get("status") if result else None,
        "agentError": result.get("error") if result else None,
        "finishedReason": finished_reason,
        "structuredOutput": result.get("structured_output") if result else None,
        "toolsUsed": telemetry["toolsUsed"],
        "commandCount": telemetry["commandCount"],
        "toolErrors": telemetry["toolErrors"],
        "subagents": telemetry["subagents"],
        "usage": result.get("usage") if result else None,
        "nonJsonLines": telemetry["ignored"],
        "after": after, "gitStateChanged": None if args.snapshot else before != after,
    })
    if error:
        metadata["error"] = error
    write_json(output / "run.json", metadata)
    print(json.dumps({"status": status, "conversationId": conversation, "output": str(output)}, indent=2))
    return 0 if status == "success" else 1


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", required=True)
    parser.add_argument("--prompt", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--model", required=True, help="Explicit model ID verified with agy models")
    parser.add_argument("--effort", choices=("low", "medium", "high", "xhigh", "max"), help="Optional session-only reasoning effort")
    parser.add_argument("--agent", help="Optional custom agent name verified with agy agents")
    parser.add_argument("--mode", choices=("plan", "accept-edits"), default="plan")
    parser.add_argument("--add-dir", action="append", default=[], help="Additional readable workspace directory (repeatable)")
    parser.add_argument("--json-schema", help="Optional JSON schema object string or schema file path for the final result")
    parser.add_argument("--settings", help="Optional session-only settings JSON object string or file path (never persisted; only known safe rule shapes, see references/permissions.md)")
    parser.add_argument("--timeout", type=int, default=600, help="Bounded turn budget in seconds")
    parser.add_argument("--conversation", help="Exact session to resume; never inferred from most recent")
    parser.add_argument("--snapshot", action="store_true", help="Analyze supplied sources from a working directory without Git inspection")
    parser.add_argument("--agy", default="agy.exe" if os.name == "nt" else "agy")
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args(argv)
    if args.timeout <= 0:
        parser.error("--timeout must be positive")
    try:
        return run(args)
    except (OSError, ValueError, subprocess.SubprocessError) as cause:
        print(f"AGY launcher: {cause}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
