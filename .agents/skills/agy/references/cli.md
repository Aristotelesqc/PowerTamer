# CLI protocol and recovery

Verified on Windows with Antigravity CLI **1.5.25** on 2026-12-06. Recheck `agy --help` and
`agy models` when flags or models differ; this is not a frozen vendor API.

## Invocation

- Launch from the intended checkout or worktree. `--project` selects an AGY project identity,
  not a filesystem path; omit it unless an actual project ID has been established.
- `--mode plan` is the review and research mode. Use `accept-edits` only for an assigned
  implementation with permitted paths. `--mode auto` was refused on the owner's account in 1.5.25
  ("not available for this account"; the run continued in the default mode). Read the warning on
  `stderr` rather than assuming the mode.
- `--sandbox` restricts terminal execution; it does not make the checkout read-only.
- Optional session flags forwarded by `run_agy.py`: `--effort` (`low|medium|high|xhigh|max`,
  session-only), repeatable `--add-dir <dir>` (file reads in additional approved directories,
  without disabling permission checks) and `--json-schema <json|file>` (a JSON object schema on
  the final `result` in `stream-json`). The helper does not forward `--settings`; session-only
  permission overrides stay explicit in [permissions.md](permissions.md).
- The CLI warns that `--mode` has no effect with `--disable-slash-commands`, so the helper never
  combines them. Slash and mention expansion therefore stay enabled: never begin a prompt's first
  line with `/word` (it invokes a slash command or skill), and remember that `@path` tokens
  matching existing workspace paths attach those files.
- `-p` takes the next token as its prompt, so put it last:
  `agy --model <id> --output-format json -p "<prompt>"`. With `agy -p --model <id> ...`, the
  string `--model` becomes the prompt.
- In Git Bash (MSYS), a leading `/` argument is rewritten into a Windows path, so
  `agy -p "/usage"` becomes an ordinary model turn about a missing file. Use `agy usage`,
  PowerShell or `MSYS_NO_PATHCONV=1`. The same applies to any slash command passed as an argument.
- Model discovery and usage queries need normal access to AGY's own account storage. A "not
  found" or "not logged in" result under a restricted host sandbox may be a filesystem denial; do
  not read credentials yourself or conclude the account is logged out.
- AGY reads `mcp_config.json` only from its user configuration or enabled plugins, never from a
  workspace `.agents/` folder.
- Pass an explicit log path under `.agy-runs/`. Never commit account diagnostics.

## Terminal execution and the sandbox

Verified on Windows with CLI **1.5.25** on 2026-12-06, print mode, a Gemini 4 Hydrogen Low model,
in a throwaway workspace that was a subfolder of a checkout. The init event's `permission_mode`
gives the effective `toolPermission`; record it with each run.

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

Consequences for briefs: print mode can run sandboxed commands, but not the PowerTamer checks
that need the network, files outside the workspace or `pnpm`. Keep the
[headless rule](../SKILL.md#headless-lessons): the caller runs the checks. `--sandbox` and
`--settings` are session-only; never edit the global `toolPermission` to make a run work.

## Structured protocol

The helper sends one NDJSON user event to stdin, terminated by a newline:

```json
{ "event": "user", "message": { "role": "user", "content": "The full UTF-8 prompt" } }
```

It uses `--input-format stream-json --output-format stream-json`. An object with only `type`,
`event: message`, or a string-valued `message` was rejected. Passing the prompt as an argument
also hits Windows' command-length limit; structured stdin avoids both problems without shell
interpolation of the source text.

Initialization events may carry `conversation_id` at the top level; keep it even if the turn
fails before its final result. Observed final result shape:

```json
{
  "event": "result",
  "result": {
    "status": "SUCCESS",
    "conversation_id": "session-id",
    "response": "Completed answer",
    "duration_seconds": 4,
    "usage": {}
  }
}
```

The helper keeps `events.ndjson`, `stderr.log`, `agy.log`, `input.ndjson`, `run.json` and, only
for an uncut successful final result, `report.md`. `result` carries `finished_reason`
(`"print_timeout"`, `"interrupted"`, `"error"`) when a turn ends early, and omits it on normal
completion; `--print-timeout` exits with code `3`. `run_agy.py` records `finishedReason`,
classifies exit code `3` or `print_timeout` as `status: "timeout"`, and rejects any early
`finished_reason` even with exit status `0`. Metadata records the model, optional
effort/schema/added directories, checkout HEAD, working-tree status and tracked diff hash before
and after, prompt hash, exit status and conversation ID. These snapshots do not fingerprint
ignored or untracked contents and do not prove that no tools ran; inspect the actual artifacts.
Success means a completed AGY response, not verified code or a reliable review.

With `--snapshot`, `--repo` names the working directory (not necessarily a Git checkout).
Metadata records `inputMode: snapshot`, the prompt hash and null Git state; put the source
revisions in the prompt. Tool permissions still come from the AGY configuration. The helper never
silently downgrades checkout mode to snapshot mode after a Git error.

## Model selection

Choose an exact ID from the current `agy models` list at launch time and pass `--model`
explicitly on a new run; keep the recorded model when resuming. On 2026-12-06, CLI 1.5.25 listed
the Gemini 4 Hydrogen, Neon and Carbon families in several effort tiers, three orchestrators
(Neon, Carbon, Argon) and Claude models; the list changes over time. Use the family the owner
names; a Claude model reached through AGY is not a Gemini reviewer. Verify an orchestrator's child-agent capability before relying on
it. Check usage separately: quota groups do not map one-to-one onto model families.

## Recovery

Apply the [bounded recovery policy](../SKILL.md#bound-review-and-recovery-costs) first. A final
`ERROR` with response text is still a failure.

| Observation                                                        | Next action                                                                                                                                                   |
| ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Nonzero exit, authentication or launch error                       | Inspect the retained diagnostics; correct the demonstrated cause before retrying.                                                                             |
| Headless tool call denied (not a sandbox denial in command output) | Stop dependent access. Use the [interactive path](permissions.md) for a scoped grant, or caller-collected snapshots. Never repeat it unchanged in print mode. |
| Delegate declined under its own instructions                       | Policy stop: report it to the owner. Never supply or guess the authorization it asks for.                                                                     |
| Truncated output or no final result                                | Incomplete, even if some text looks like an answer. Keep the raw events; use the recorded conversation ID only after inspecting its state.                    |
| Report invents file paths or cannot cite the supplied source       | Verify the inputs and ask for a bounded correction with exact source context; it is not an applied implementation.                                            |
| Invalid generated diff                                             | Keep the original answer; ask for corrected context or integrate reviewed edits explicitly. Rerun the checks.                                                 |
| Timeout                                                            | The helper stops its CLI process; the backend turn may continue. Inspect the owned session before another run. No automatic replay.                           |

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

Canonical location: `.agents/skills/agy/`. Codex reads repository skills there; other agents
can reach it through `AGENTS.md`. A thin `.claude/skills/agy/SKILL.md` exposes `/agy` in Claude
Code and points to this entrypoint instead of copying its procedure.
