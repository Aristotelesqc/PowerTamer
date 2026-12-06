# Subagents, custom agents and orchestrators

Verified against Antigravity CLI **1.5.25** and the official Antigravity subagent and CLI docs on
2026-12-06. Standard briefs forbid subagent spawning unless the caller explicitly authorizes it;
read this page before enabling AGY's own subagents or custom agents.

## Built-in subagents and workspace isolation

An AGY parent agent can invoke subagents with `invoke_subagent` (and define transient ones with
`define_subagent`, list/kill with `manage_subagents`, message with `send_message`, or run Python
fan-out scripts with `run_workflow` when available). Each subagent starts with a clean context
window containing only its prompt and role.

Built-in subagent types:

- `research`: read-only codebase exploration inside a read-only sandbox with no network access.
- `browser`: Chrome DevTools UI inspection (`click`, `navigate_page`, screenshots); in the CLI,
  `/browser` connects to Google Chrome (headless Chrome access is normally denied unless configured).
- `self`: clones the parent agent's system instructions and toolset.

Workspace isolation modes on `invoke_subagent`:

- `inherit` (default): shares the parent's workspace; use for read-only reviewers and verifiers.
- `branch`: creates an isolated Git worktree/clone; required whenever multiple concurrent writers
  might touch overlapping files (`AGENTS.md`: one writer per overlapping file set).
- `share`: isolated workspace sharing repository storage.

## Custom agents and `--agent`

Antigravity automatically discovers custom Markdown agents (`.md` with YAML frontmatter) in:

- Workspace: `.agents/agents/<name>.md` or `.agents/agents/<name>/agent.md`
- Global: `~/.gemini/config/agents/<name>.md` or `~/.gemini/config/agents/<name>/agent.md`
- Plugins: `plugins/<plugin_name>/agents/`

List discovered agents with `agy agents`, and select one at launch with `--agent <name>`. If
`--agent` does not match a known agent, headless runs exit with code `1` and list available
agents.

### YAML frontmatter keys

| Key                      | Type       | Default   | Purpose                                                                                         |
| ------------------------ | ---------- | --------- | ----------------------------------------------------------------------------------------------- |
| `name`                   | `string`   | Required  | Unique agent identifier passed to `--agent` or `invoke_subagent`.                               |
| `description`            | `string`   | Required  | Trigger/capability summary for planners.                                                        |
| `tools`                  | `string[]` | `[]`      | Explicit allowlist of tool names (`read_file`, `edit_file`, `write_file`, `run_command`, etc.). |
| `mainAgent`              | `boolean`  | `true`    | Allows selection as the primary agent (`--agent` or `/agents`).                                 |
| `subagent`               | `boolean`  | `true`    | Allows invocation via `invoke_subagent`.                                                        |
| `model`                  | `string`   | `inherit` | Model tier when invoked (`inherit`, `flash`, `pro`).                                            |
| `commandExecutionPolicy` | `string`   | `sandbox` | Shell execution policy (`off`, `auto`, `eager`, `sandbox`).                                     |
| `mcpServers`             | `object[]` | `[]`      | Custom MCP server entries for this agent.                                                       |
| `skills` / `plugins`     | `string[]` | `[]`      | Skill paths or plugin dependencies.                                                             |

### Critical 1.2.7+ baseline toolset change

CLI **1.2.7** retired `find_by_name`, `grep_search` and `list_dir` from the default agent and
subagent baseline toolset, keeping them available **only** to custom agents that explicitly list
them in `tools:`.

Example minimal read-only reviewer agent (`.agents/agents/readonly-reviewer/agent.md`):

```markdown
---
name: readonly-reviewer
description: Read-only code and ADR reviewer using search tools without shell commands.
mainAgent: true
subagent: true
commandExecutionPolicy: off
tools:
  - read_file
  - grep_search
  - find_by_name
  - list_dir
---

You are a read-only reviewer. Inspect only the files and paths requested in the prompt, cite
exact file paths and line numbers, and never run shell commands or modify files.
```

> **Known tool-list hazard:** official Antigravity docs warn that an unmapped or misspelled tool
> name in `tools:` can cause the subagent process to hang during execution. In CLI 1.5.25, the
> `init` event's `tools` array still lists retired tools (`grep_search`, `find_by_name`,
> `list_dir`) that are unavailable in the default baseline and uses different names from recorded
> tool calls (listing `view_file` while calls invoke `read_file`), so do not use `init.tools` as a
> proof of availability. Verify exact tool names against official Antigravity docs plus an actual
> tool call result in `events.ndjson`.

## Orchestrators and multi-agent modes

- **Standard models vs orchestrators:** standard Gemini 4 models (`gemini-4-hydrogen-*`,
  `gemini-4-neon-*`, `gemini-4-carbon-*`) can spawn subagents when their prompt authorizes it.
  CLI 1.5.25 also exposes dedicated orchestrator slugs (`gemini-pro-orchestrator-neon`,
  `gemini-pro-orchestrator`, `gemini-pro-orchestrator-argon`). Verify child-agent behavior in
  `events.ndjson` and check quota separately before relying on an orchestrator.
- **Interactive multi-agent workflows vs headless `run_agy.py`:** inside an interactive `agy` TUI
  session, users can inspect/manage subagents via `/agents` (`Enter` detail view, `K` kill, `A`
  approve, `D` deny), monitor background commands via `/tasks`, teleport to pending approvals with
  `Alt+J`, fast-approve with `Ctrl+K`, message a subagent directly with `@<type>:<role> <text>`,
  or drive `/swarm`, `/teamwork`, `/boost` and `/run-workflow`. In headless `run_agy.py` calls,
  there is no TUI: keep fan-out bounded and self-contained within one turn.

## Headless subagent delegation

When authorizing subagents inside a headless `run_agy.py` run:

1. **Authorize explicitly in the brief:** state the allowed subagent types, maximum concurrent
   count, role split, model tier and workspace mode (`inherit` for read-only, `branch` if writers
   ever edit). Do not let an AGY delegate spawn recursive `agy` CLI shells.
2. **Require inline synthesis:** instruct the parent agent to wait for all subagents and return
   their complete findings and synthesis directly in its final response body (not only in `brain/`
   artifacts).
3. **Account for permissions:** subagent tool calls that lack approval in headless mode are
   soft-denied (notice on `stderr`, error in `events.ndjson`), unless covered by scoped
   `--settings` rules or handled in an interactive (`-i`) session.
4. **Budget `--timeout` for the full tree:** since CLI 1.5.0, headless `-p` / `stream-json` runs
   wait for active background tasks and subagents to finish up to `--print-timeout`. If the
   deadline expires, `agy` terminates the remaining tasks/subagents, names them in `AGY_ERROR`, and
   exits with code `3` (`finished_reason: "print_timeout"`). Size `--timeout` for parent + child
   runtime, and never auto-retry a timeout.
5. **Audit `subagents` after the run:** `run_agy.py` extracts `subagent_info.subagents` from
   `events.ndjson` into `run.json` (`subagents` list with `type_name`, `role`, `conversation_id`).
   Inspect `events.ndjson` for `log_uri` and `workspace_uris` if any `branch`/`share` workspace was
   created, and integrate or clean up worktrees explicitly.
