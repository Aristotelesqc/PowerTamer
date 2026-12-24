"""Offline tests of the Claude Code launcher: a fake CLI in real Git repositories, no account."""

from contextlib import redirect_stderr, redirect_stdout
import io
import json
import ntpath
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

import run_claude  # noqa: E402

# Stands in for `claude`. It follows the credential order observed with Claude Code 2.1.358: an
# environment key, then a key in a settings file, then the OAuth sign-in.
FAKE_CLI = r'''
import json, os, pathlib, sys, time
here = pathlib.Path(__file__).parent
plan = json.loads((here / "plan.json").read_text(encoding="utf-8"))
args = sys.argv[1:]
isolated = "--setting-sources" in args and args[args.index("--setting-sources") + 1] == ""
if args == ["--version"]:
    print("9.9.9 (Claude Code)"); sys.exit(0)
if os.environ.get("ANTHROPIC_API_KEY") or (plan.get("settingsKey") and not isolated):
    method = "api_key"
elif os.environ.get("CLAUDE_CODE_SIMPLE") or not plan.get("signedIn", True):
    method = "none"
elif os.environ.get("CLAUDE_CODE_OAUTH_TOKEN"):
    method = "oauth_token"
else:
    method = plan.get("method", "claude.ai")
with (here / "calls.jsonl").open("a", encoding="utf-8") as log:
    stdin = "" if args[-2:] == ["auth", "status"] else sys.stdin.buffer.read().decode("utf-8")
    log.write(json.dumps({"args": args, "stdin": stdin, "method": method, "cwd": os.getcwd(),
                          "env": sorted(os.environ)}) + "\n")
if args[-2:] == ["auth", "status"]:
    if plan.get("statusText"):
        print(plan["statusText"]); sys.exit(0)
    print(json.dumps({"loggedIn": method != "none", "authMethod": method,
                      "apiProvider": plan.get("provider", "firstParty"), "subscriptionType": "max",
                      "email": "person@example.com", "orgId": "org-secret", "orgName": "Secret Org"}))
    sys.exit(0 if method != "none" else 1)
for name, text in plan.get("write", {}).items():
    path = pathlib.Path(name)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")
for command in plan.get("run", []):
    import subprocess; subprocess.run(command, check=True)
if plan.get("child"):
    import subprocess
    subprocess.Popen([sys.executable, "-c", plan["child"]])
time.sleep(plan.get("sleep", 0))
print(plan["raw"] if "raw" in plan else json.dumps({**{
    "type": "result", "subtype": "success", "is_error": False, "result": "Done: one file changed.",
    "session_id": "session-1", "num_turns": 3, "total_cost_usd": 0.12,
    "modelUsage": {"resolved-model-id": {}}, "permission_denials": []}, **plan.get("result", {})}))
sys.exit(plan.get("exit", 0))
'''


def git(repo, *args):
    subprocess.run(["git", "-C", str(repo), *args], check=True, capture_output=True)


class LauncherTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name).resolve()
        self.repo = root / "repo"
        (self.repo / "src").mkdir(parents=True)
        (self.repo / "AGENTS.md").write_text("Repository rules\n", encoding="utf-8")
        (self.repo / ".gitignore").write_text("/.claude-runs/\n/target/\n", encoding="utf-8")
        (self.repo / "src" / "a.txt").write_text("before\n", encoding="utf-8")
        (self.repo / "src" / "b.txt").write_text("before\n", encoding="utf-8")
        git(self.repo, "init", "-q")
        git(self.repo, "config", "user.name", "Test")
        git(self.repo, "config", "user.email", "test@example.com")
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-qm", "start")
        self.prompt = root / "prompt.md"
        self.text = "TASK: café — $HOME `whoami` \"quoted\" ; & %PATH%\n" * 900
        self.prompt.write_text(self.text, encoding="utf-8")
        self.out = self.repo / ".claude-runs" / "run-01"
        self.fake = root / "fake" / "claude.py"
        self.fake.parent.mkdir()
        self.fake.write_text(FAKE_CLI, encoding="utf-8")

    def invoke(self, *options, plan=None, env=None, prompt=None):
        (self.fake.parent / "plan.json").write_text(json.dumps(plan or {}), encoding="utf-8")
        clean = {k: v for k, v in os.environ.items() if not k.startswith(("ANTHROPIC_", "CLAUDE"))}
        self.stdout, self.stderr = io.StringIO(), io.StringIO()
        with (
            patch.object(run_claude, "resolve_cli", return_value=[sys.executable, str(self.fake)]),
            patch.dict(os.environ, {**clean, **(env or {})}, clear=True),
            redirect_stdout(self.stdout),
            redirect_stderr(self.stderr),
        ):
            return run_claude.main([
                "--repo", str(self.repo), "--prompt", str(prompt or self.prompt),
                "--out", str(self.out), *options,
            ])

    def implement(self, *options, **kwargs):
        return self.invoke("--mode", "implement", "--target", "src/a.txt", *options, **kwargs)

    def calls(self):
        log = self.fake.parent / "calls.jsonl"
        return [json.loads(line) for line in log.read_text(encoding="utf-8").splitlines()] if log.exists() else []

    def model_calls(self):
        return [call for call in self.calls() if "-p" in call["args"]]

    def record(self):
        return json.loads((self.out / "run.json").read_text(encoding="utf-8"))

    def values(self, flag):
        """Every value that follows a flag, up to the next flag."""
        args = self.model_calls()[0]["args"]
        values = []
        for value in args[args.index(flag) + 1:]:
            if value.startswith("--"):
                break
            values.append(value)
        return values

    # Invocation

    def test_prompt_goes_through_stdin_and_the_report_is_kept(self):
        self.assertEqual(self.invoke(), 0, self.stderr.getvalue())
        call = self.model_calls()[0]
        self.assertEqual(call["stdin"], self.text)
        self.assertNotIn("TASK:", " ".join(call["args"]))
        self.assertEqual(Path(call["cwd"]), self.repo)
        self.assertEqual((self.out / "report.md").read_text(encoding="utf-8"), "Done: one file changed.")
        self.assertEqual((self.out / "prompt.md").read_text(encoding="utf-8"), self.text)

    def test_every_run_is_isolated_bounded_and_never_waits_for_an_approval(self):
        self.invoke()
        args = self.model_calls()[0]["args"]
        self.assertIn("--safe-mode", args)
        self.assertIn("--strict-mcp-config", args)
        self.assertEqual(self.values("--setting-sources"), [""])
        self.assertEqual(self.values("--permission-mode"), ["dontAsk"])
        self.assertEqual(self.values("--max-turns"), ["15"])
        self.assertEqual(self.values("--max-budget-usd"), ["3.0"])
        self.assertEqual(self.values("--model"), ["opus"])
        self.assertEqual(self.values("--append-system-prompt-file"), [str(self.repo / "AGENTS.md")])
        self.assertEqual(
            json.loads(self.values("--settings")[0]),
            {"env": {"ANTHROPIC_BASE_URL": "https://api.anthropic.com"}},
        )
        for flag in ("--bare", "--dangerously-skip-permissions", "--continue"):
            self.assertNotIn(flag, args)

    def test_review_has_no_editing_tool_and_no_approval_rule(self):
        self.invoke()
        tools = self.values("--tools")[0].split(",")
        self.assertIn("Read", tools)
        self.assertNotIn("Edit", tools)
        self.assertNotIn("Write", tools)
        self.assertNotIn("--allowedTools", self.model_calls()[0]["args"])

    def test_implement_approves_edits_of_the_targets_only(self):
        self.implement("--target", "docs/new/", plan={"write": {"src/a.txt": "after"}})
        self.assertEqual(self.values("--allowedTools"), ["Edit(/src/a.txt)", "Edit(/docs/new/**)"])
        self.assertIn("Write", self.values("--tools")[0].split(","))

    def test_allowed_commands_become_rules_for_each_shell_tool(self):
        with patch.object(run_claude, "SHELL_TOOLS", ("Bash", "PowerShell")):
            self.implement("--allow-command", "cargo test *")
        self.assertEqual(
            self.values("--allowedTools"),
            ["Edit(/src/a.txt)", "Bash(cargo test *)", "PowerShell(cargo test *)"],
        )
        self.assertIn("PowerShell", self.values("--tools")[0].split(","))

    def test_dry_run_starts_nothing_and_writes_nothing(self):
        self.assertEqual(self.invoke("--dry-run"), 0)
        self.assertEqual(self.calls(), [])
        self.assertFalse(self.out.exists())

    # Authentication

    def test_oauth_is_used_even_when_a_key_is_in_the_environment(self):
        env = {
            "ANTHROPIC_API_KEY": "sk-secret", "ANTHROPIC_AUTH_TOKEN": "secret-token",
            "ANTHROPIC_BASE_URL": "http://127.0.0.1:9", "ANTHROPIC_PROFILE": "work",
            "CLAUDE_CODE_USE_BEDROCK": "1", "CLAUDE_CODE_SIMPLE": "1",
            "CLAUDE_CODE_USE_POWERSHELL_TOOL": "1", "CLAUDE_CONFIG_DIR": "/somewhere",
        }
        self.assertEqual(self.invoke(env=env), 0, self.stderr.getvalue())
        for call in self.calls():
            self.assertEqual(call["method"], "claude.ai")
            self.assertFalse([name for name in call["env"] if name.startswith("ANTHROPIC_")])
            self.assertNotIn("CLAUDE_CODE_USE_BEDROCK", call["env"])
            self.assertNotIn("CLAUDE_CODE_SIMPLE", call["env"])
            # These choose the shell and the signed-in account, not another credential.
            self.assertIn("CLAUDE_CODE_USE_POWERSHELL_TOOL", call["env"])
            self.assertIn("CLAUDE_CONFIG_DIR", call["env"])
        self.assertEqual(self.record()["auth"]["method"], "claude.ai")

    def test_oauth_is_used_even_when_a_key_is_in_a_settings_file(self):
        self.assertEqual(self.invoke(plan={"settingsKey": True}), 0, self.stderr.getvalue())
        self.assertEqual({call["method"] for call in self.calls()}, {"claude.ai"})

    def test_long_lived_oauth_token_is_accepted(self):
        self.assertEqual(self.invoke(env={"CLAUDE_CODE_OAUTH_TOKEN": "token-secret"}), 0)
        self.assertEqual(self.record()["auth"]["method"], "oauth_token")

    def test_without_a_sign_in_nothing_is_sent_to_a_model(self):
        for plan, env in (
            ({"signedIn": False}, {}),
            ({"signedIn": False}, {"ANTHROPIC_API_KEY": "sk-secret"}),
            ({"method": "api_key"}, {}),
            ({"method": "oauth_token"}, {}),
            ({"provider": "bedrock"}, {}),
            ({"statusText": "not json"}, {}),
        ):
            with self.subTest(plan=plan, env=env):
                self.assertEqual(self.invoke(plan=plan, env=env), 1)
                self.assertEqual(self.model_calls(), [])
                self.assertIn("claude auth login", self.stderr.getvalue())
                self.assertFalse(self.out.exists())

    def test_api_is_used_only_on_explicit_request(self):
        self.assertEqual(self.invoke("--auth", "api", env={"ANTHROPIC_API_KEY": "sk-secret"}), 0)
        self.assertEqual({call["method"] for call in self.calls()}, {"api_key"})
        self.assertEqual(self.record()["auth"]["method"], "api_key")

    def test_api_without_a_key_stops_instead_of_using_the_sign_in(self):
        self.assertEqual(self.invoke("--auth", "api"), 1)
        self.assertEqual(self.model_calls(), [])
        self.assertIn("ANTHROPIC_API_KEY", self.stderr.getvalue())

    def test_no_secret_or_account_detail_is_recorded(self):
        env = {"ANTHROPIC_API_KEY": "sk-secret", "CLAUDE_CODE_OAUTH_TOKEN": "token-secret"}
        for number, options in enumerate(([], ["--auth", "api"])):
            self.out = self.out.with_name(f"secret-{number}")
            self.assertEqual(self.invoke(*options, env=env), 0)
            kept = self.stdout.getvalue() + self.stderr.getvalue() + "".join(
                path.read_text(encoding="utf-8") for path in self.out.iterdir())
            for secret in ("sk-secret", "token-secret", "person@example.com", "org-secret", "Secret Org"):
                self.assertNotIn(secret, kept)

    # Diff gate

    def test_implement_succeeds_when_only_targets_changed(self):
        self.assertEqual(self.implement(plan={"write": {"src/a.txt": "after"}}), 0, self.stderr.getvalue())
        record = self.record()
        self.assertEqual(record["status"], "success")
        self.assertEqual(record["changedFiles"], ["src/a.txt"])
        self.assertEqual(record["outOfScope"], [])
        self.assertEqual(record["resolvedModels"], ["resolved-model-id"])
        self.assertEqual((record["turns"], record["sessionId"]), (3, "session-1"))
        self.assertEqual(record["cliVersion"], "9.9.9 (Claude Code)")

    def test_a_directory_target_covers_new_files_below_it_and_no_sibling(self):
        plan = {"write": {"docs/new/deep/x.md": "x", "docs/newer.md": "x"}}
        self.assertEqual(self.implement("--target", "docs/new/", plan=plan), 1)
        self.assertEqual(self.record()["outOfScope"], ["docs/newer.md"])

    def test_an_existing_directory_needs_no_final_slash(self):
        plan = {"write": {"src/new.txt": "x"}}
        self.assertEqual(self.invoke("--mode", "implement", "--target", "src", plan=plan), 0)
        self.assertEqual(self.values("--allowedTools"), ["Edit(/src/**)"])

    def test_letter_case_does_not_matter_on_windows(self):
        self.assertFalse(run_claude.in_scope("src/a.txt", ["Src/A.txt"]) and os.name != "nt")
        with patch.object(run_claude.os.path, "normcase", ntpath.normcase):
            self.assertTrue(run_claude.in_scope("src/a.txt", ["Src/A.txt"]))
            self.assertTrue(run_claude.in_scope("src/deep/a.txt", ["Src/"]))
            self.assertFalse(run_claude.in_scope("srcs/a.txt", ["Src/"]))

    def test_changed_or_new_file_outside_the_targets_fails(self):
        for number, name in enumerate(("src/b.txt", "src/new file é.txt", "src/a.txt.bak")):
            with self.subTest(name=name):
                self.out = self.out.with_name(f"scope-{number}")
                self.assertEqual(self.implement(plan={"write": {"src/a.txt": "after", name: "x"}}), 1)
                self.assertEqual(self.record()["status"], "out_of_scope")
                self.assertEqual(self.record()["outOfScope"], [name])
                self.assertIsNone(self.record()["error"])
                self.assertTrue((self.out / "report.md").exists())
                git(self.repo, "checkout", "-q", "--", ".")
                git(self.repo, "clean", "-fdq")

    def test_a_target_renamed_away_reports_the_new_name(self):
        plan = {"run": [["git", "mv", "src/a.txt", "src/c.txt"]]}
        self.assertEqual(self.implement(plan=plan), 1)
        self.assertEqual(self.record()["outOfScope"], ["src/c.txt"])

    def test_out_of_scope_files_are_listed_even_when_the_run_failed(self):
        self.assertEqual(self.implement(plan={"write": {"src/b.txt": "x"}, "exit": 1}), 1)
        self.assertEqual(self.record()["status"], "agent_failed")
        self.assertEqual(self.record()["outOfScope"], ["src/b.txt"])

    def test_a_commit_by_the_worker_fails(self):
        plan = {"write": {"src/a.txt": "after"}, "run": [["git", "commit", "-qam", "worker"]]}
        self.assertEqual(self.implement(plan=plan), 1)
        self.assertEqual(self.record()["status"], "head_moved")

    def test_implement_refuses_a_dirty_tree(self):
        (self.repo / "note.txt").write_text("someone's work", encoding="utf-8")
        self.assertEqual(self.implement(), 1)
        self.assertEqual(self.calls(), [])
        self.assertIn("note.txt", self.stderr.getvalue())

    def test_review_accepts_a_dirty_tree_but_fails_if_it_changes(self):
        (self.repo / "note.txt").write_text("someone's work", encoding="utf-8")
        self.assertEqual(self.invoke(), 0, self.stderr.getvalue())
        self.out = self.out.with_name("run-02")
        self.assertEqual(self.invoke(plan={"write": {"note.txt": "overwritten"}}), 1)
        self.assertEqual(self.record()["status"], "checkout_changed")
        self.assertEqual(self.record()["changedFiles"], ["note.txt"])

    # Failures

    def test_failed_runs_are_never_a_success(self):
        cases = {
            "agent_failed": {"result": {"is_error": True, "result": "API Error: 400"}, "exit": 1},
            "limit_reached": {"result": {"is_error": True, "subtype": "error_max_turns", "result": None,
                                         "errors": ["Reached maximum number of turns (15)"]}, "exit": 1},
            "empty_report": {"result": {"result": "  "}},
            "missing_result": {"raw": "not json"},
        }
        for status, plan in cases.items():
            with self.subTest(status=status):
                self.out = self.out.with_name(status)
                self.assertEqual(self.invoke(plan=plan), 1)
                self.assertEqual(self.record()["status"], status)
                self.assertFalse((self.out / "report.md").exists())

    def test_an_error_flag_or_an_exit_code_alone_is_a_failure(self):
        for number, plan in enumerate(({"result": {"is_error": True}}, {"exit": 1})):
            self.out = self.out.with_name(f"flag-{number}")
            self.assertEqual(self.invoke(plan=plan), 1)
            self.assertEqual(self.record()["status"], "agent_failed")

    def test_a_failed_agent_records_its_error(self):
        plan = {"exit": 1, "result": {"is_error": True, "result": "API Error: 401"}}
        self.assertEqual(self.invoke(plan=plan), 1)
        self.assertEqual(self.record()["error"], "API Error: 401")

    def test_timeout_stops_the_worker_and_the_commands_it_started(self):
        # The child beats for two minutes. How long stopping it takes does not matter, only that the
        # beat has ended when the launcher returns.
        beat = self.fake.parent / "beat"
        child = (
            "import pathlib, time\nfor count in range(2400):\n"
            f"    pathlib.Path({str(beat)!r}).write_text(str(count))\n    time.sleep(0.05)"
        )
        self.assertEqual(self.implement("--timeout", "5", plan={"sleep": 120, "child": child}), 1)
        self.assertEqual(self.record()["status"], "timeout")
        last = beat.read_text()
        time.sleep(1)
        self.assertEqual(beat.read_text(), last)

    @unittest.skipUnless(os.name == "nt", "taskkill is the Windows path")
    def test_a_failed_taskkill_is_reported(self):
        for outcome in (subprocess.CompletedProcess([], 1), subprocess.TimeoutExpired("taskkill", 60)):
            with (
                self.subTest(outcome=outcome),
                subprocess.Popen([sys.executable, "-c", "import time; time.sleep(120)"]) as process,
                patch.object(run_claude.subprocess, "run", side_effect=[outcome]),
            ):
                with self.assertRaisesRegex(OSError, "may still be running"):
                    run_claude.stop_tree(process)
                self.assertIsNotNone(process.poll())

    def test_a_failure_after_the_launch_is_recorded(self):
        with patch.object(run_claude, "judge", side_effect=OSError("git status failed")):
            self.assertEqual(self.invoke(), 1)
        self.assertEqual(self.record()["status"], "launcher_failed")
        self.assertEqual(self.record()["error"], "git status failed")

    def test_an_unpaired_surrogate_in_the_report_is_kept_readable(self):
        self.assertEqual(self.invoke(plan={"result": {"result": "bad \ud83d end"}}), 0)
        self.assertEqual((self.out / "report.md").read_text(encoding="utf-8"), "bad ? end")

    def test_denied_calls_are_recorded_without_their_content(self):
        denied = [{"tool_name": "Write", "tool_use_id": "1",
                   "tool_input": {"file_path": "/elsewhere/x", "content": "long content"}},
                  {"tool_name": "Bash", "tool_use_id": "2", "tool_input": {"command": "git push"}}]
        self.assertEqual(self.invoke(plan={"result": {"permission_denials": denied}}), 0)
        self.assertEqual(self.record()["deniedCalls"], ["Write /elsewhere/x", "Bash git push"])

    # Refused input

    def test_unsafe_targets_are_refused(self):
        for target in ("", ".", "/", "../other", "src/../../x", "/etc/passwd", "C:/x", "src/*.txt",
                       ".git/hooks/pre-commit", ".claude/skills/x/SKILL.md", "src/a.txt)", "src/a,b", "!src"):
            with self.subTest(target=target):
                self.assertEqual(self.invoke("--mode", "implement", f"--target={target}"), 1)
                self.assertEqual(self.calls(), [])

    @unittest.skipIf(os.name == "nt", "symbolic links need a privilege on Windows")
    def test_a_target_reached_through_a_link_out_of_the_repository_is_refused(self):
        (self.repo / "src" / "link").symlink_to(self.fake.parent, target_is_directory=True)
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-qm", "link")
        self.assertEqual(self.invoke("--mode", "implement", "--target", "src/link/x"), 1)
        self.assertEqual(self.calls(), [])

    def test_backslashes_in_a_target_are_accepted(self):
        self.invoke("--mode", "implement", "--target", "src\\a.txt")
        self.assertEqual(self.values("--allowedTools"), ["Edit(/src/a.txt)"])

    def test_too_wide_or_compound_commands_are_refused(self):
        for command in ("", "*", "cargo", "cargo *", "car* test", "cargo te*", "cargo test*",
                        "cargo test * --all", "cargo test && rm x", "cargo test; ls", "cargo test > x",
                        "cargo test $(ls)", "cargo test)", "git push *", "git commit *",
                        "/usr/bin/git push *", "C:/Git/bin/git.exe push *", "git.cmd push *"):
            with self.subTest(command=command):
                self.assertEqual(self.implement(f"--allow-command={command}"), 1)
                self.assertEqual(self.calls(), [])

    def test_mode_and_options_must_agree(self):
        for options in (["--mode", "implement"], ["--target", "src/a.txt"], ["--allow-command", "cargo test *"]):
            with self.subTest(options=options):
                self.assertEqual(self.invoke(*options), 1)
                self.assertEqual(self.calls(), [])

    def test_empty_prompt_and_slash_commands_are_refused(self):
        for text in ("  \n", "/usage"):
            self.prompt.write_text(text, encoding="utf-8")
            self.assertEqual(self.invoke(), 1)
            self.assertEqual(self.calls(), [])

    def test_a_brief_may_have_a_byte_order_mark_but_must_be_utf8(self):
        self.prompt.write_text("TASK: é", encoding="utf-8-sig")
        self.assertEqual(self.invoke(), 0)
        self.assertEqual(self.model_calls()[0]["stdin"], "TASK: é")
        self.out = self.out.with_name("run-02")
        self.prompt.write_text("ADR 0012 §3", encoding="cp1252")
        self.assertEqual(self.invoke(), 1)
        self.assertIn("UTF-8", self.stderr.getvalue())

    def test_a_run_directory_is_new_and_ignored_by_git(self):
        self.out.mkdir(parents=True)
        self.assertEqual(self.invoke(), 1)
        self.out = self.repo / "runs" / "01"
        self.assertEqual(self.invoke(), 1)
        self.assertEqual(self.calls(), [])
        self.assertFalse(self.out.exists())

    def test_valid_json_that_is_not_an_object_is_no_result(self):
        path = self.prompt.with_name("result.json")
        for text in ('[{"type": "result"}]', '"result"', "3", "null"):
            with self.subTest(text=text):
                path.write_text(text, encoding="utf-8")
                self.assertIsNone(run_claude.read_result(path))

    def test_a_cli_found_in_the_current_directory_is_refused(self):
        planted = self.fake.parent / ("claude.exe" if os.name == "nt" else "claude")
        planted.touch()
        planted.chmod(0o755)
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(self.fake.parent)
        with patch.dict(os.environ, {"PATH": str(self.fake.parent)}):
            with self.assertRaisesRegex(ValueError, "current directory"):
                run_claude.resolve_cli("claude")
        self.assertEqual(run_claude.resolve_cli(str(planted)), [str(planted.resolve())])

    def test_a_missing_cli_is_never_taken_from_the_current_directory(self):
        (self.fake.parent / "claude").touch()
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(self.fake.parent)
        with patch.object(run_claude.shutil, "which", return_value=None):
            with self.assertRaisesRegex(ValueError, "not found"):
                run_claude.resolve_cli("claude")

    def test_wrappers_resolve_to_the_native_cli(self):
        folder = self.fake.parent
        shim = folder / "claude.cmd"
        shim.touch()
        with self.assertRaises(ValueError):
            run_claude.resolve_cli(str(shim))
        native = folder / "node_modules" / "@anthropic-ai" / "claude-code" / "bin" / "claude.exe"
        native.parent.mkdir(parents=True)
        native.touch()
        self.assertEqual(run_claude.resolve_cli(str(shim)), [str(native.resolve())])


if __name__ == "__main__":
    unittest.main()
