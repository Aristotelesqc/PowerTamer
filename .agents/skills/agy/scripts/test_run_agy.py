"""Offline checks of the AGY stdin/result boundary; no external calls or credentials."""

from contextlib import redirect_stdout, redirect_stderr
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import run_agy


class LauncherTests(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.addCleanup(self.scratch.cleanup)
        self.root = Path(self.scratch.name)
        self.prompt = self.root / "prompt.md"
        # Larger than Windows command arguments, with characters vulnerable to shell expansion.
        self.text = ("PowerTamer café résumé — 🔋 $HOME `whoami` $(hostname) ; & %PATH%\n" * 900)
        self.prompt.write_text(self.text, encoding="utf-8")
        self.cli = self.root / "agy.exe"
        self.cli.touch()
        self.output = self.root / "run-01"
        self.options = [
            "--repo", str(self.root), "--prompt", str(self.prompt), "--out", str(self.output),
            "--model", "gemini-4-hydrogen-high", "--agy", str(self.cli), "--timeout", "20",
        ]
        self.before = {"head": "fixture-revision", "status": ""}

    def invoke(
        self, options=(), event=None, events=None, stderr_text="",
        returncode=0, timeout=False, launch_error=False, input_denied=False,
    ):
        received = {}
        stream = list(events) if events is not None else ([event] if event is not None else [])

        def backend(command, **kwargs):
            received["command"] = command
            received["input"] = json.loads(kwargs["stdin"].read().decode("utf-8"))
            received["cwd"] = kwargs["cwd"]
            received["timeout"] = kwargs["timeout"]
            for item in stream:
                kwargs["stdout"].write((json.dumps(item) + "\n").encode("utf-8"))
            if stderr_text:
                kwargs["stderr"].write(stderr_text.encode("utf-8"))
            if timeout:
                raise subprocess.TimeoutExpired(command, kwargs["timeout"])
            if launch_error:
                raise OSError("Execution unavailable")
            return subprocess.CompletedProcess(command, returncode)

        original_open = Path.open

        def open_file(path, *args, **kwargs):
            if input_denied and path.name == "input.ndjson" and args and args[0] == "rb":
                raise PermissionError("Input capture access denied")
            return original_open(path, *args, **kwargs)

        with (
            patch.object(run_agy, "git_state", return_value=self.before),
            patch.object(run_agy.subprocess, "run", side_effect=backend) as call,
            patch.object(Path, "open", new=open_file),
            redirect_stdout(io.StringIO()),
            redirect_stderr(io.StringIO()),
        ):
            code = run_agy.main([*self.options, *options])
        return code, received, call.call_count

    def result(self, status="SUCCESS", response="Completed review", finished_reason=None, error=None, structured_output=None):
        payload = {"status": status, "response": response, "conversation_id": "owned-session"}
        if finished_reason is not None:
            payload["finished_reason"] = finished_reason
        if error is not None:
            payload["error"] = error
        if structured_output is not None:
            payload["structured_output"] = structured_output
        return {"event": "result", "result": payload}

    def metadata(self):
        return json.loads((self.output / "run.json").read_text(encoding="utf-8"))

    def test_large_unicode_prompt_is_stdin_data_and_report_is_only_final_result(self):
        code, received, calls = self.invoke(event=self.result())
        self.assertEqual(code, 0)
        self.assertEqual(calls, 1)
        self.assertEqual(received["input"], {"event": "user", "message": {"role": "user", "content": self.text}})
        self.assertNotIn(self.text, received["command"])
        self.assertEqual(received["cwd"], self.root)
        self.assertEqual((self.output / "report.md").read_text(encoding="utf-8"), "Completed review")
        self.assertEqual(self.metadata()["conversationId"], "owned-session")
        self.assertFalse(self.metadata()["gitStateChanged"])

    def test_dry_run_starts_nothing_and_does_not_create_artifacts(self):
        code, _, calls = self.invoke(options=["--dry-run"])
        self.assertEqual(code, 0)
        self.assertEqual(calls, 0)
        self.assertFalse(self.output.exists())

    def test_resume_is_explicit_and_never_global_continue(self):
        code, received, _ = self.invoke(options=["--conversation", "explicit-session"], event=self.result())
        self.assertEqual(code, 0)
        command = received["command"]
        self.assertEqual(command[command.index("--conversation") + 1], "explicit-session")
        self.assertNotIn("--continue", command)
        self.assertNotIn("--dangerously-skip-permissions", command)
        self.assertNotIn("--disable-slash-commands", command)

    def test_zero_exit_without_result_is_not_success(self):
        code, _, _ = self.invoke(event={"event": "step_update", "step_update": {"text_delta": "Partial answer"}})
        self.assertEqual(code, 1)
        self.assertEqual(self.metadata()["status"], "missing_result")
        self.assertFalse((self.output / "report.md").exists())

    def test_failed_result_is_not_success(self):
        code, _, _ = self.invoke(event=self.result(status="ERROR", error="model error"))
        self.assertEqual(code, 1)
        meta = self.metadata()
        self.assertEqual(meta["status"], "agent_failed")
        self.assertEqual(meta["agentError"], "model error")

    def test_empty_response_is_not_success(self):
        code, _, _ = self.invoke(event=self.result(response="  "))
        self.assertEqual(code, 1)
        self.assertEqual(self.metadata()["status"], "empty_response")

    def test_nonzero_exit_cannot_be_overridden_by_success_payload(self):
        code, _, _ = self.invoke(event=self.result(), returncode=1)
        self.assertEqual(code, 1)
        self.assertEqual(self.metadata()["status"], "cli_failed")
        self.assertFalse((self.output / "report.md").exists())

    def test_timeout_keeps_partial_artifacts_without_retry_or_report(self):
        code, _, calls = self.invoke(event=self.result(), timeout=True)
        self.assertEqual(code, 1)
        self.assertEqual(calls, 1)
        self.assertEqual(self.metadata()["status"], "timeout")
        self.assertTrue((self.output / "input.ndjson").exists())
        self.assertFalse((self.output / "report.md").exists())

    def test_cli_print_timeout_exit_code_is_timeout_not_generic_cli_failure(self):
        code, _, calls = self.invoke(
            event=self.result(response="Partial answer", finished_reason="print_timeout"),
            returncode=3,
        )
        self.assertEqual(code, 1)
        self.assertEqual(calls, 1)
        meta = self.metadata()
        self.assertEqual(meta["status"], "timeout")
        self.assertEqual(meta["exitCode"], 3)
        self.assertEqual(meta["finishedReason"], "print_timeout")
        self.assertEqual(meta["conversationId"], "owned-session")
        self.assertFalse((self.output / "report.md").exists())

    def test_cli_print_timeout_stderr_marker_without_result_is_timeout(self):
        code, _, _ = self.invoke(
            stderr_text="[agy] print timeout after 20s\n",
            returncode=3,
        )
        self.assertEqual(code, 1)
        meta = self.metadata()
        self.assertEqual(meta["status"], "timeout")
        self.assertEqual(meta["exitCode"], 3)

    def test_exit_code_three_api_error_is_agent_failed_not_timeout(self):
        code, _, _ = self.invoke(
            event=self.result(status="ERROR", response="Partial text", finished_reason="error", error="quota exceeded"),
            stderr_text='AGY_ERROR: {"status":"RESOURCE_EXHAUSTED","code":429}\n',
            returncode=3,
        )
        self.assertEqual(code, 1)
        meta = self.metadata()
        self.assertEqual(meta["status"], "agent_failed")
        self.assertEqual(meta["exitCode"], 3)
        self.assertEqual(meta["finishedReason"], "error")
        self.assertEqual(meta["agentError"], "quota exceeded")
        self.assertFalse((self.output / "report.md").exists())

    def test_early_finished_reason_rejects_partial_response_even_on_zero_exit(self):
        for reason, expected_status in (
            ("print_timeout", "timeout"),
            ("interrupted", "interrupted"),
            ("max_tokens", "incomplete_result"),
        ):
            with self.subTest(reason=reason):
                out = self.root / f"run-{reason}"
                code, _, _ = self.invoke(
                    options=["--out", str(out)],
                    event=self.result(response="Cut-off answer", finished_reason=reason),
                )
                self.assertEqual(code, 1)
                meta = json.loads((out / "run.json").read_text(encoding="utf-8"))
                self.assertEqual(meta["status"], expected_status)
                self.assertEqual(meta["finishedReason"], reason)
                self.assertFalse((out / "report.md").exists())

    def test_optional_effort_add_dir_and_json_schema_flags_are_forwarded(self):
        extra_one = self.root / "captures"
        extra_two = self.root / "fixtures"
        extra_one.mkdir()
        extra_two.mkdir()
        schema_file = self.root / "schema.json"
        schema_file.write_text('{"type":"object"}', encoding="utf-8")
        code, received, _ = self.invoke(
            options=[
                "--effort", "high",
                "--add-dir", str(extra_one),
                "--add-dir", str(extra_two),
                "--json-schema", str(schema_file),
            ],
            event=self.result(response='{"ok":true}', structured_output={"ok": True}),
        )
        self.assertEqual(code, 0)
        command = received["command"]
        self.assertEqual(command[command.index("--effort") + 1], "high")
        add_dir_values = [command[i + 1] for i, token in enumerate(command) if token == "--add-dir"]
        self.assertEqual(add_dir_values, [str(extra_one.resolve()), str(extra_two.resolve())])
        self.assertEqual(command[command.index("--json-schema") + 1], str(schema_file.resolve()))
        self.assertNotIn("--settings", command)
        self.assertEqual(self.metadata()["structuredOutput"], {"ok": True})

    def test_inline_json_schema_accepted_and_invalid_schema_file_rejected(self):
        code, received, _ = self.invoke(
            options=["--json-schema", '{"type":"object"}'],
            event=self.result(response='{}'),
        )
        self.assertEqual(code, 0)
        command = received["command"]
        self.assertEqual(command[command.index("--json-schema") + 1], '{"type":"object"}')

        bad_schema = self.root / "bad-schema.json"
        bad_schema.write_text("{not-json", encoding="utf-8")
        bad_out = self.root / "run-bad-schema"
        code, _, calls = self.invoke(
            options=["--out", str(bad_out), "--json-schema", str(bad_schema)],
            event=self.result(),
        )
        self.assertEqual(code, 1)
        self.assertEqual(calls, 0)
        self.assertFalse(bad_out.exists())

    def test_invalid_json_schema_fails_before_launching_cli(self):
        code, _, calls = self.invoke(options=["--json-schema", "not-json-or-file"], event=self.result())
        self.assertEqual(code, 1)
        self.assertEqual(calls, 0)
        self.assertFalse(self.output.exists())

    def test_agent_and_settings_flags_are_forwarded_and_always_proceed_is_blocked(self):
        settings_file = self.root / "session.json"
        settings_file.write_text(
            json.dumps({"toolPermission": "proceed-in-sandbox", "permissions": {"allow": ["command(git diff)"]}}),
            encoding="utf-8",
        )
        code, received, _ = self.invoke(
            options=["--agent", "readonly-reviewer", "--settings", str(settings_file)],
            event=self.result(),
        )
        self.assertEqual(code, 0)
        command = received["command"]
        self.assertEqual(command[command.index("--agent") + 1], "readonly-reviewer")
        self.assertEqual(command[command.index("--settings") + 1], str(settings_file.resolve()))
        self.assertEqual(self.metadata()["agent"], "readonly-reviewer")
        self.assertEqual(self.metadata()["settings"], str(settings_file.resolve()))

        inline_out = self.root / "run-inline-settings"
        inline_json = '{"toolPermission":"request-review"}'
        code, received_inline, _ = self.invoke(
            options=["--out", str(inline_out), "--settings", inline_json],
            event=self.result(),
        )
        self.assertEqual(code, 0)
        self.assertEqual(received_inline["command"][received_inline["command"].index("--settings") + 1], inline_json)

        blocked_out = self.root / "run-blocked-settings"
        code, _, calls = self.invoke(
            options=["--out", str(blocked_out), "--settings", '{"toolPermission":"always-proceed"}'],
            event=self.result(),
        )
        self.assertEqual(code, 1)
        self.assertEqual(calls, 0)
        self.assertFalse(blocked_out.exists())

    def test_settings_blocks_blanket_escapes_and_allows_targeted_rules(self):
        blocked_payloads = [
            {"enableTerminalSandbox": False},
            {"allowNonWorkspaceAccess": True},
            {"permissions": {"allow": ["command(*)"]}},
            {"permissions": {"allow": ["write_file(*)"]}},
            {"permissions": {"allow": ["unsandboxed(git push)"]}},
            {"permissions": {"allow": ["command(regex:.*)"]}},
            {"permissions": {"allow": ["command(regex:^.*$)"]}},
            {"permissions": {"allow": ["command(regex:(cmd|powershell|pwsh).*)"]}},
            {"permissions": {"allow": ["command(pwsh)"]}},
            {"permissions": {"allow": ["command(cmd.exe /c echo)"]}},
        ]
        for idx, payload in enumerate(blocked_payloads):
            with self.subTest(payload=payload):
                out = self.root / f"run-blocked-{idx}"
                code, _, calls = self.invoke(
                    options=["--out", str(out), "--settings", json.dumps(payload)],
                    event=self.result(),
                )
                self.assertEqual(code, 1)
                self.assertEqual(calls, 0)
                self.assertFalse(out.exists())

        allowed_payload = {
            "toolPermission": "request-review",
            "enableTerminalSandbox": True,
            "allowNonWorkspaceAccess": False,
            "permissions": {
                "allow": [
                    "command(git status)",
                    "command(git diff --stat)",
                    "read_file(C:\\allowed\\dir)",
                    "write_file(C:\\allowed\\out)",
                    "command(regex:^cargo test --lib$)",
                ]
            },
        }
        allowed_out = self.root / "run-allowed-targeted"
        code, received, calls = self.invoke(
            options=["--out", str(allowed_out), "--settings", json.dumps(allowed_payload)],
            event=self.result(),
        )
        self.assertEqual(code, 0)
        self.assertEqual(calls, 1)
        self.assertIn("--settings", received["command"])

    def test_settings_guard_accepts_only_known_safe_rule_shapes(self):
        accepted = [
            "command(git status)",
            "command(git diff --stat)",
            "command(git rev-parse HEAD)",
            "command(git.exe log --oneline -5)",
            "command(rg TODO src)",
            "command(cargo test --lib)",
            "command(regex:^git status$)",
            "command(regex:^git (status|diff --stat)$)",
            "command(regex:^cargo test( --lib)?$)",
            "command(regex:^(?:git status|rg -n TODO src)$)",
            r"read_file(C:\allowed\dir)",
            r"write_file(C:\allowed\out\*.md)",
            "read_url(https://learn.microsoft.com/en-us/windows/win32/power/)",
            "mcp(server/tool)",
        ]
        for rule in accepted:
            with self.subTest(rule=rule):
                run_agy._validate_settings_object({"permissions": {"allow": [rule]}})

        rejected = [
            # Catch-all regexes in other spellings, and unanchored or alternated anchors.
            "command(regex:.*?)",
            r"command(regex:[\s\S]*)",
            "command(regex:.{0,})",
            "command(regex:(?s).*)",
            "command(regex:^git status$|.*)",
            "command(regex:.*git.*)",
            "command(regex:git status)",
            "command(regex:^cargo test( .*)?$)",
            r"command(regex:^git status\s$)",
            "command(regex:^git (status|push)$)",
            # Shells, interpreters and programs outside the list, however spelled.
            "command(regex:[p]wsh.*)",
            "command(regex:p.?wsh .*)",
            r'command("C:\Program Files\PowerShell\7\pwsh.exe" -c x)',
            "command(pwsh)",
            "command(cmd.exe /c echo)",
            "command(python -c x)",
            "command(node -e x)",
            "command(cscript x.js)",
            r"command(C:\tools\git.exe status)",
            # Options that run a program, write a file or read outside the workspace.
            "command(git -c core.pager=x log)",
            "command(git diff --output=x)",
            "command(git diff --no-index a b)",
            "command(git grep -Ofoo bar)",
            "command(git push)",
            "command(rg --pre x foo)",
            "command(rg -uz foo)",
            "command(cargo test --config x)",
            "command(cargo +nightly test)",
            "command(git status && del x)",
            "command()",
            # Path and other wildcards, unknown actions and malformed rules.
            "read_file()",
            "read_file(   )",
            "write_file( out )",
            "write_file(*)",
            "write_file(**)",
            r"write_file(C:\**)",
            r"write_file(C:\*\out)",
            "read_file(*)",
            "read_url(*)",
            "unsandboxed(git status)",
            "Command(git status)",
            "run(git status)",
            "git status",
        ]
        for rule in rejected:
            with self.subTest(rule=rule):
                with self.assertRaises(ValueError):
                    run_agy._validate_settings_object({"permissions": {"allow": [rule]}})

    def test_settings_guard_rejects_non_canonical_values(self):
        for payload in [
            {"toolPermission": "always-proceed"},
            {"toolPermission": "ALWAYS-PROCEED"},
            {"dangerouslySkipPermissions": True},
            {"dangerouslySkipPermissions": "true"},
            {"enableTerminalSandbox": "false"},
            {"allowNonWorkspaceAccess": 1},
            {"permissions": []},
            {"permissions": {"allow": "command(*)"}},
            {"permissions": {"allow": [["command(*)"]]}},
            {"permissions": {"deny": "command(git push)"}},
        ]:
            with self.subTest(payload=payload):
                with self.assertRaises(ValueError):
                    run_agy._validate_settings_object(payload)
        run_agy._validate_settings_object({
            "toolPermission": "proceed-in-sandbox",
            "dangerouslySkipPermissions": False,
            "enableTerminalSandbox": True,
            "allowNonWorkspaceAccess": False,
            "permissions": {"allow": [], "deny": ["command(regex:^git (push|commit)( .*)?$)"]},
        })

    def test_leading_slash_prompt_fails_before_launching_cli(self):
        slash_prompt = self.root / "slash-prompt.md"
        slash_prompt.write_text("\n  /usage\n", encoding="utf-8")
        code, _, calls = self.invoke(options=["--prompt", str(slash_prompt)], event=self.result())
        self.assertEqual(code, 1)
        self.assertEqual(calls, 0)
        self.assertFalse(self.output.exists())

    def test_stream_telemetry_records_init_tools_commands_errors_and_subagents(self):
        events = [
            {
                "event": "init",
                "conversation_id": "owned-session",
                "init": {
                    "permission_mode": "proceed-in-sandbox",
                    "model": "gemini-4-hydrogen-high",
                    "agent": "readonly-reviewer",
                },
            },
            {
                "event": "step_update",
                "step_update": {
                    "step_index": 1,
                    "state": "ACTIVE",
                    "step_type": "tool",
                    "tool_name": "run_command",
                    "tool_info": {"name": "run_command", "parameters": {"CommandLine": "git diff"}},
                },
            },
            {
                "event": "step_update",
                "step_update": {
                    "step_index": 1,
                    "state": "DONE",
                    "step_type": "tool",
                    "tool_name": "run_command",
                    "tool_info": {"name": "run_command", "error": {"type": "sandbox", "message": "denied"}},
                },
            },
            {
                "event": "step_update",
                "step_update": {
                    "step_index": 2,
                    "state": "DONE",
                    "step_type": "tool",
                    "tool_name": "read_file",
                },
            },
            {
                "event": "step_update",
                "step_update": {
                    "step_index": 3,
                    "state": "DONE",
                    "step_type": "tool",
                    "tool_name": "invoke_subagent",
                    "subagent_info": {
                        "subagents": [
                            {"type_name": "research", "role": "ADR Reviewer", "conversation_id": "sub-1"}
                        ]
                    },
                },
            },
            self.result(),
        ]
        code, _, _ = self.invoke(events=events)
        self.assertEqual(code, 0)
        meta = self.metadata()
        self.assertEqual(meta["permissionMode"], "proceed-in-sandbox")
        self.assertEqual(meta["resolvedModel"], "gemini-4-hydrogen-high")
        self.assertEqual(meta["resolvedAgent"], "readonly-reviewer")
        self.assertEqual(meta["toolsUsed"], ["invoke_subagent", "read_file", "run_command"])
        self.assertEqual(meta["commandCount"], 1)
        self.assertEqual(meta["toolErrors"], 1)
        self.assertEqual(meta["subagents"], [{"type_name": "research", "role": "ADR Reviewer", "conversation_id": "sub-1"}])

    def test_executable_rejects_unbacked_wrapper_and_resolves_sibling_exe(self):
        wrapper_only = self.root / "agy.cmd"
        wrapper_only.touch()
        other_wrapper = self.root / "other.cmd"
        other_wrapper.touch()
        with patch.object(run_agy.shutil, "which", return_value=str(other_wrapper)):
            with self.assertRaises(ValueError):
                run_agy.executable("other")
        with patch.object(run_agy.shutil, "which", return_value=str(wrapper_only)):
            self.assertEqual(run_agy.executable("agy"), str(self.cli.resolve()))

    def test_non_git_checkout_without_snapshot_fails_without_downgrade(self):
        with redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
            code = run_agy.main(self.options)
        self.assertEqual(code, 1)
        self.assertFalse(self.output.exists())

    def test_launch_failure_has_a_terminal_record(self):
        code, _, _ = self.invoke(launch_error=True)
        self.assertEqual(code, 1)
        self.assertEqual(self.metadata()["status"], "launch_failed")

    def test_capture_open_failure_has_a_terminal_record_without_launch(self):
        code, _, calls = self.invoke(input_denied=True)
        self.assertEqual(code, 1)
        self.assertEqual(calls, 0)
        self.assertEqual(self.metadata()["status"], "launch_failed")
        self.assertIn("access denied", self.metadata()["error"])

    def test_snapshot_does_not_require_or_claim_a_git_checkout(self):
        with patch.object(run_agy, "git_state", side_effect=AssertionError("Snapshot must not inspect Git")):
            # invoke patches Git itself; make the assertion directly over a snapshot dry run.
            with redirect_stdout(io.StringIO()):
                code = run_agy.main([*self.options, "--snapshot", "--dry-run"])
        self.assertEqual(code, 0)
        self.assertFalse(self.output.exists())
        code, _, _ = self.invoke(options=["--snapshot"], event=self.result())
        self.assertEqual(code, 0)
        self.assertIsNone(self.metadata()["before"])
        self.assertIsNone(self.metadata()["gitStateChanged"])

    def test_existing_output_is_preserved_without_starting_a_turn(self):
        self.output.mkdir()
        preserved = self.output / "report.md"
        preserved.write_text("Earlier report", encoding="utf-8")
        code, _, calls = self.invoke(event=self.result())
        self.assertEqual(code, 1)
        self.assertEqual(calls, 0)
        self.assertEqual(preserved.read_text(encoding="utf-8"), "Earlier report")

    def test_malformed_final_result_invalidates_earlier_success(self):
        events = self.root / "events.ndjson"
        events.write_text(json.dumps(self.result()) + '\n{"event":"result","result":null}\n', encoding="utf-8")
        result, _, _ = run_agy.extract_result(events)
        self.assertEqual(result, {})

    def test_incomplete_turn_retains_top_level_initialization_session(self):
        events = self.root / "events.ndjson"
        events.write_text('{"event":"init","conversation_id":"recoverable-session"}\n', encoding="utf-8")
        result, conversation, _ = run_agy.extract_result(events)
        self.assertIsNone(result)
        self.assertEqual(conversation, "recoverable-session")

    def test_git_state_detects_changes_to_an_already_dirty_tracked_file(self):
        def git(*args):
            subprocess.run(["git", "-C", str(self.root), *args], check=True, capture_output=True)
        git("init", "-q")
        tracked = self.root / "tracked.txt"
        tracked.write_text("Base\n", encoding="utf-8")
        git("add", "tracked.txt")
        git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "commit", "-qm", "Fixture base")
        tracked.write_text("First edit\n", encoding="utf-8")
        before = run_agy.git_state(self.root)
        tracked.write_text("Second edit\n", encoding="utf-8")
        after = run_agy.git_state(self.root)
        self.assertEqual(before["status"], after["status"])
        self.assertNotEqual(before["trackedDiffSha256"], after["trackedDiffSha256"])


if __name__ == "__main__":
    unittest.main()
