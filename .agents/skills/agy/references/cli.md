# CLI protocol and recovery

Verified on Windows with Antigravity CLI **1.5.25** on 2026-12-06. Recheck `agy --help` and
`agy models` when flags or models differ; this is not a frozen vendor API.

## Invocation

- Launch from the intended checkout or worktree. `--project` selects an AGY project identity,
  not a filesystem path; omit it unless an actual project ID has been established.
- `--mode` sets the execution mode (`plan`, `accept-edits`, `auto`):
  - `plan` prepends `/plan` for read-only analysis and outlines; recommended for reviews and
    research.
  - `accept-edits` auto-approves workspace file edits and creations; use only for an assigned
    implementation with permitted paths.
  - `auto` requires the OS terminal sandbox (on Windows: Windows 11 24H2+ with the August 2026
    update or later) and a personal account; it is unavailable on business/enterprise accounts or
    when the sandbox is unavailable. When unavailable, `--mode auto` prints a warning on `stderr`
    and continues in `default` mode. Read `stderr.log` rather than assuming the active mode.
- `--sandbox` restricts terminal execution; it does not make the checkout read-only.
- Optional session flags forwarded by `run_agy.py`: `--effort` (`low|medium|high|xhigh|max`),
  `--agent <name>`, repeatable `--add-dir <dir>` (readable directories added to the workspace
  without disabling permission checks), `--json-schema <json|file>` (schema object on the final
  `result` in `stream-json`), and `--settings <json|file>` (session-only settings override;
  `run_agy.py` accepts only known safe rule shapes; see
  [permissions.md](permissions.md#what-run_agypy-accepts-in---settings)).
- The CLI warns that `--mode` has no effect with `--disable-slash-commands`, so the helper never
  combines them. Slash and mention expansion therefore stay enabled: never begin a prompt's first
  line with `/word` (it invokes a slash command or skill, and `run_agy.py` rejects it before
  launch), and remember that `@path` tokens matching existing workspace paths attach those files.
- `-p` (`--print`, `--prompt`) takes the next token as its prompt, so put it last:
  `agy --model <id> --output-format json -p "<prompt>"`. With `agy -p --model <id> ...`, the
  string `--model` becomes the prompt.
- Preferred quota check: `agy usage` or `agy usage --json` (`--output-format` accepts `text`,
  `json`, `stream-json`). In Git Bash (MSYS), a leading `/` argument is rewritten into a Windows
  path, so `agy -p "/usage"` becomes an ordinary model turn about a missing file. Use `agy usage`,
  PowerShell or `MSYS_NO_PATHCONV=1` for any slash command passed as an argument.
- Non-interactive read-only slash commands in print mode (`agy -p "/<cmd>" --output-format json`):
  `/usage`, `/quota`, `/credits`, `/model`, `/effort`, `/skills`, `/permissions`, `/hooks`,
  `/config`, `/help` and `/changelog` emit answers without starting a model turn or spending quota.
- Model discovery and usage queries need normal access to AGY's own account storage. A "not
  found" or "not logged in" result under a restricted host sandbox may be a filesystem denial; do
  not read credentials yourself or conclude the account is logged out.
- AGY reads `mcp_config.json` only from `~/.gemini/config/` or enabled plugins, never from a
  workspace `.agents/` folder.
- Pass an explicit log path under `.agy-runs/` at the repository root. Never commit account
  diagnostics.

### CLI flags reference (1.5.25)

| Flag                                    | Notes                                                                                                          |
| --------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `--model <slug>`                        | Pin model ID from `agy models`. Unknown models fail loudly in headless mode (`exit 1`).                        |
| `--effort <tier>`                       | Reasoning effort (`low\|medium\|high\|xhigh\|max`), subject to model support.                                  |
| `--mode <mode>`                         | Session execution mode (`accept-edits`, `auto`, `plan`).                                                       |
| `--agent <name>`                        | Select custom agent from `.agents/agents/` or `~/.gemini/config/agents/` (see `agy agents`).                   |
| `--add-dir <dir>`                       | Repeatable. Add a directory to the workspace.                                                                  |
| `-p`, `--print`, `--prompt <text>`      | Run one prompt non-interactively (not used with `--input-format stream-json`).                                 |
| `-i`, `--prompt-interactive <text>`     | Start an interactive TUI session with an initial prompt (human approves confirmations).                        |
| `--input-format <fmt>`                  | Headless stdin format: `text` (default) or `stream-json` (requires `--output-format stream-json`).             |
| `--output-format <fmt>`                 | Headless stdout format: `text` (default), `json` or `stream-json` (NDJSON events).                             |
| `--json-schema <json\|file>`            | Constrain final output (`structured_output` in `json`/`stream-json` result).                                   |
| `--print-timeout <dur>`                 | Time limit for print mode (default `0s`, unlimited). Cuts off turn and active subagents with exit `3`.         |
| `--disable-slash-commands`              | Disable slash/skill expansion in print mode (disables `--mode`; avoided by `run_agy.py`).                      |
| `--sandbox`                             | Enable OS terminal sandbox restrictions (`enableTerminalSandbox`).                                             |
| `--settings <json\|file>`               | Session-only `settings.json` overrides, never saved to disk.                                                   |
| `--conversation`, `-r`, `--resume <id>` | Resume an owned conversation by exact ID.                                                                      |
| `--continue`, `-c`                      | Resume most recent workspace conversation (avoided by this skill due to concurrency ambiguity).                |
| `--project <id\|name>`                  | Select AGY project identity (not a filesystem path).                                                           |
| `--new-project`                         | Create a new AGY project for this session.                                                                     |
| `--log-file <path>`                     | Override CLI log path (keep under `.agy-runs/` at the repository root).                                        |
| `--remote-control`                      | Create a Remote Control web/mobile connection at startup.                                                      |
| `--remote-agent`                        | Run conversations on Remote Agents (defaults to Always Proceed / Turbo; see [permissions.md](permissions.md)). |
| `--dangerously-skip-permissions`        | Auto-approve all tool requests without prompting (**forbidden by this skill**).                                |

### Subcommands reference (1.5.25)

| Subcommand               | Purpose                                                                                                    |
| ------------------------ | ---------------------------------------------------------------------------------------------------------- |
| `agy usage`              | Show account quota groups without a model turn (`--json`, `--output-format text\|json\|stream-json`).      |
| `agy models`             | List available model IDs and labels (`--output-format json\|stream-json` supported).                       |
| `agy agents`             | List available custom agents (`agent` alias; `--output-format json\|stream-json` supported).               |
| `agy conversations`      | Manage saved sessions: `list`, `clean` and `compact` (`--dry-run`, `--undo`, `--delete-backups`, `--yes`). |
| `agy mcp`                | Manage MCP servers (`add`, `remove`, `list`, `enable`, `disable`).                                         |
| `agy plugin`             | Manage plugins (`plugins` alias; `install`, `uninstall`, `list`, `enable`, `disable`).                     |
| `agy remote-control`     | Manage the Remote Control daemon (`start`, `status`, `stop`).                                              |
| `agy acp`                | Start the Agent Client Protocol stdio server.                                                              |
| `agy changelog`          | Print release notes.                                                                                       |
| `agy install` / `update` | Configure shell paths or update the CLI.                                                                   |
| `agy mic-serve`          | Serve local microphone audio to another CLI host.                                                          |
| `agy help`               | Show help for a subcommand (for example `agy help conversations`).                                         |

## Terminal execution and the sandbox

Verified on Windows with CLI **1.5.25** on 2026-12-06, print mode, a Gemini 4 Hydrogen Low model,
in a throwaway workspace that was a subfolder of a checkout. The init event's `permission_mode`
gives the effective `toolPermission`; `run_agy.py` records it as `permissionMode` in `run.json`.

| Setting                                                         | Observed                                                                                                                                               |
| --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `proceed-in-sandbox`, `enableTerminalSandbox: true`             | `run_command` ran without a prompt: `git --version`, `cmd /c echo`, `cargo --version`, `node --version`.                                               |
| Session-only `--settings` with `toolPermission: request-review` | `permission_mode: request-review` in the init event; a harmless `cmd /c echo` still ran without a prompt. Which commands it holds was not established. |
| Writes                                                          | Inside the workspace: allowed. Outside (`..\file`): access denied, exit 1.                                                                             |
| Reads outside the workspace                                     | Denied, including other files of the same checkout.                                                                                                    |
| Network                                                         | `git ls-remote https://…` failed (`schannel: the revocation status is unknown`).                                                                       |
| User-profile shims                                              | `pnpm` (a PowerShell shim under `%APPDATA%\npm`) was denied.                                                                                           |

Every command also printed a harmless PowerShell `InitializeDefaultDrives` warning. A sandbox
denial appears inside the command output and the turn continues; it is not a tool permission
denial. Delegate-side instructions can also make the model decline a state-changing command (one
`cargo new` request was declined that way); that is a policy stop, neither a sandbox nor a
permission denial. A full `cargo build` inside the sandbox was not tested.

Consequences for briefs: print mode can run sandboxed commands, but not PowerTamer checks that
need the network, files outside the workspace (including an external `CARGO_TARGET_DIR`) or `pnpm`.
By default the brief forbids terminal commands; when opting in (for example, read-only search with
`rg` or `git grep`, or offline workspace Rust tests), use scoped `--settings` rules
([permissions.md](permissions.md#session-only-settings-and-terminal-opt-in)) and still run the
full `AGENTS.md` checks as the caller. `--sandbox` and `--settings` are session-only; never edit
global `toolPermission` to make a run work.

## Structured protocol

The helper sends one NDJSON user event to stdin, terminated by a newline:

```json
{ "event": "user", "message": { "role": "user", "content": "The full UTF-8 prompt" } }
```

It uses `--input-format stream-json --output-format stream-json`. An object with only `type`,
`event: message`, or a string-valued `message` was rejected. Passing the prompt as an argument
also hits Windows' command-length limit; structured stdin avoids both problems without shell
interpolation of the source text. Multi-turn drivers can pipe multiple `user` lines into one
`agy --input-format stream-json --output-format stream-json` process (closing `stdin` to finish),
never sending CLI slash commands such as `/model` or `/usage` into the stream (those fail with
exit `2`).

The stream emits three event kinds:

1. `init`: carries top-level `conversation_id` and `init` (`cwd`, `tools`, `permission_mode`,
   optional `model`, `agent`, `json_schema`). Keep `conversation_id` even if the turn fails early.
2. `step_update`: carries `step_index`, `state` (`ACTIVE` or `DONE`), `step_type` (`user_input`,
   `agent_response`, `tool`, `checkpoint`), `tool_name`, `text_delta`, `tool_info` (`name`,
   `parameters`, `output`, `error` with `type` and `message`), and `subagent_info` (`subagents`
   list with `type_name`, `role`, `conversation_id`, `log_uri`, `workspace_uris`).
3. `result`: terminal payload for the turn:

```json
{
  "event": "result",
  "result": {
    "status": "SUCCESS",
    "conversation_id": "session-id",
    "response": "Completed answer",
    "structured_output": {},
    "duration_seconds": 4,
    "num_turns": 1,
    "usage": {
      "input_tokens": 0,
      "output_tokens": 0,
      "thinking_tokens": 0,
      "cache_read_tokens": 0,
      "total_tokens": 0
    }
  }
}
```

### Exit codes and `run.json` telemetry

| Exit code | Meaning in AGY CLI                                                                                                                                                                                                                                        |
| --------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0`       | Process exited cleanly (still verify `result.status == "SUCCESS"`, no `finished_reason` and `stderr.log` for soft-denials).                                                                                                                               |
| `1`       | Startup, validation or argument error (unknown `--model`, `--agent`, `--conversation` or malformed `stream-json` input).                                                                                                                                  |
| `2`       | Unsupported `stream-json` `control_request`/`control_response` or CLI-handled slash command (such as `/model`) in stream.                                                                                                                                 |
| `3`       | Either `--print-timeout` cut off the turn/subagents (`[agy] print timeout after ...` on `stderr`, `finished_reason: "print_timeout"`) **or** an agent/model API failure (`AGY_ERROR: {...}` on `stderr`, `status: "ERROR"` / `finished_reason: "error"`). |

The helper keeps `events.ndjson`, `stderr.log`, `agy.log`, `input.ndjson`, `run.json` and, only
for an uncut successful final result, `report.md`. `result` carries `finished_reason`
(`"print_timeout"`, `"interrupted"`, `"error"`, etc.) when a turn ends early, and omits it on
normal completion. `run_agy.py` classifies `print_timeout` or Python timeout as `status:
"timeout"`, classifies exit `3` with `AGY_ERROR` / `ERROR` / `finished_reason: "error"` as
`status: "agent_failed"`, and rejects any early `finished_reason` even with exit status `0`.

`run.json` records requested options (`model`, `effort`, `agent`, `mode`, `settings`, `addedDirs`,
`jsonSchema`, `inputMode`, `timeoutSeconds`), `promptSha256`, `before`/`after` Git state and
`gitStateChanged`, plus stream audit fields (`permissionMode`, `resolvedModel`, `resolvedAgent`,
`agentStatus`, `agentError`, `finishedReason`, `structuredOutput`, `toolsUsed`, `commandCount`,
`toolErrors` (count of all `tool_info.error` entries of any kind — inspect `stderr.log` and the
error messages in `events.ndjson` to identify soft-denials), `subagents`, `usage`, `nonJsonLines`,
`exitCode`, `conversationId`). Git snapshots do not fingerprint ignored or untracked contents and do
not prove no tools ran; inspect the actual diff, `toolsUsed` and `subagents`. Success means a
completed AGY response, not verified code or a reliable review.

With `--snapshot`, `--repo` names the working directory (not necessarily a Git checkout).
Metadata records `inputMode: snapshot`, the prompt hash and null Git state; put the source
revisions in the prompt. Tool permissions still come from the AGY configuration. The helper never
silently downgrades checkout mode to snapshot mode after a Git error.

## Model selection

Choose an exact ID from the current `agy models` list at launch time and pass `--model`
explicitly on a new run; keep the recorded model when resuming. On 2026-12-06, CLI 1.5.25 listed
the Gemini 4 Hydrogen, Neon and Carbon families in several effort tiers, three orchestrators
(`gemini-pro-orchestrator-neon`, `gemini-pro-orchestrator`, `gemini-pro-orchestrator-argon`) and
Claude models; the list changes over time. Use the family the owner names; a Claude model reached
through AGY is not a Gemini reviewer. Verify an orchestrator's child-agent capability before
relying on it ([subagents.md](subagents.md)). Check `--effort` support per model (not every model
supports `max`, and an invalid `--model`/`--effort` pair exits `1`). Check usage separately:
quota groups do not map one-to-one onto model families.

## Recovery

Apply the [bounded recovery policy](../SKILL.md#bound-review-and-recovery-costs) first. A final
`ERROR` with response text is still a failure. Inspect saved sessions before cleaning or resuming
with `agy conversations list` (and `agy conversations clean --dry-run` / `compact --dry-run` for
housekeeping).

| Observation                                                                                    | Next action                                                                                                                                                                                |
| ---------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Nonzero exit, authentication or launch error                                                   | Inspect `stderr.log`, `agy.log` and `agentError`; correct the demonstrated cause before retrying.                                                                                          |
| Headless tool call denied (check `stderr.log` and `tool_info.error` messages for soft-denials) | Stop dependent access. Use session-only `--settings` or the [interactive path](permissions.md) for a scoped grant, or caller-collected snapshots. Never repeat it unchanged in print mode. |
| Delegate declined under its own instructions                                                   | Policy stop: report it to the owner. Never supply or guess the authorization it asks for.                                                                                                  |
| Truncated output or no final result                                                            | Incomplete, even if some text looks like an answer. Keep the raw events; use the recorded conversation ID only after inspecting its state.                                                 |
| Report invents file paths or cannot cite the supplied source                                   | Verify the inputs and ask for a bounded correction with exact source context; it is not an applied implementation.                                                                         |
| Invalid generated diff                                                                         | Keep the original answer; ask for corrected context or integrate reviewed edits explicitly. Rerun the checks.                                                                              |
| Timeout                                                                                        | The helper stops its CLI process (and CLI `print-timeout` stops subagents); inspect `agy conversations list` and the owned session before another run.                                     |

Resume with `--conversation ID`, never the global most recent session. Give a resumed reviewer
the new HEAD or diff and the assumptions to discard. Use a fresh session for an independent
assessment. No permission bypass or auto-approval switch is part of this skill.

## Helper verification

From the repository root:

```text
python -m unittest discover -s .agents/skills/agy/scripts -p "test_*.py"
```

These standard-library tests do not call AGY or use any model quota. A real protocol smoke test
additionally needs a connected AGY installation.

## Host discovery

Canonical location: `.agents/skills/agy/`. Codex and AGY itself both auto-discover skills there;
other agents can reach it through `AGENTS.md`. A thin `.claude/skills/agy/SKILL.md` exposes
`/agy` in Claude Code and points to this entrypoint instead of copying its procedure. Because
Antigravity (both the IDE and the `agy` CLI) also discovers `.agents/skills/agy/`, any session
already running inside Antigravity — interactive IDE, `agy` CLI, delegated/headless runs, or
orchestrator models — should not re-invoke `agy` via shell commands by default; use native
delegation (`invoke_subagent`, or `/swarm` when explicitly invoked by the owner; see
[subagents.md](subagents.md)), unless the owner explicitly asks for the `agy` CLI or `run_agy.py`
harness.
