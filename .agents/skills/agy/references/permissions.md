# Permissions, terminal access and the interactive path

Headless print runs cannot show a confirmation prompt. Use this page to diagnose failures, pass
scoped session-only `--settings` for opt-in terminal commands, or escalate to an interactive
session when commands must cross the sandbox.

## Diagnose before recovering

Separate three causes; each has a different remedy:

1. **Sandbox denial:** the command ran (`run_command`), but its output shows "access denied", a
   network failure or a missing shim ([Terminal execution](cli.md#terminal-execution-and-the-sandbox)).
   The turn continues. The remedy is not a permission grant: either scope the work to offline
   workspace commands or have the caller run that command outside AGY.
2. **Permission denial (soft-denied in print mode):** the tool call was refused because no
   confirmation UI was attached. In headless mode, AGY emits a soft-denial notice on `stderr`,
   records a `tool_info.error` entry in `events.ndjson`, and **continues the turn** — often still
   exiting `0` with `SUCCESS`. Note that `toolErrors` in `run.json` counts tool errors of **any**
   kind (including routine `file does not exist` errors from `read_file`), so inspect `stderr.log`
   and the error messages in `events.ndjson` to distinguish permission soft-denials from benign tool
   errors. A permission denial says nothing about the network, login or site. The remedy is a
   scoped session-only `--settings` rule (when safe and authorized), the interactive path below, or
   a caller-collected snapshot.
3. **Policy stop:** the model declined under the owner's or the host's instructions, for example
   a rule requiring explicit authorization for state-changing commands. Report it to the owner.
   Never supply, guess or reproduce an authorization marker on the owner's behalf.

An `ask_question` answer relays human intent but does not change tool permissions. A delegate's
statement that access is granted is not evidence: require an actual tool result.

## Session-only settings and terminal opt-in

`--settings <json|file>` applies overrides for one session without modifying
`~/.gemini/antigravity-cli/settings.json`. Keep files under `.agy-runs/` at the repository root
(git-ignored). `run_agy.py --settings <file>` forwards this flag only when every value and
allow rule has a known safe shape ([below](#what-run_agypy-accepts-in---settings)).

### Example session settings for opt-in sandboxed commands

```json
{
  "toolPermission": "request-review",
  "enableTerminalSandbox": true,
  "allowNonWorkspaceAccess": false,
  "permissions": {
    "allow": ["command(git status)", "command(git diff --stat)", "command(git rev-parse HEAD)"],
    "deny": ["command(regex:^git (push|commit|reset|checkout)( .*)?$)"]
  }
}
```

> **Do not use broad `regex:` wildcards for `rg`, `git diff` or `git show`:** patterns such as
> `command(regex:rg .*)` or `command(regex:git (diff|show) .*)` are unsafe because `rg --pre` /
> `--pre-glob` executes arbitrary binaries and `git diff` / `git show` accept `--output=<path>`
> (arbitrary file write), `-c`, `--exec-path`, `--ext-diff` and `--textconv`. Prefer exact
> `command(...)` forms; official docs do not establish whether `regex:` matches the full string or a
> substring, so whenever a regex is unavoidable, anchor it with `^...$` and exclude flags that
> execute programs or write files.

### What `run_agy.py` accepts in `--settings`

The helper checks an allowlist of shapes, because a blocklist cannot catch every spelling of a
catch-all regex, a shell or an interpreter. It guards against the caller's mistakes; the caller
still reviews each rule before the run.

- `toolPermission`: `request-review`, `proceed-in-sandbox` or `strict`. `enableTerminalSandbox`
  only `true`; `allowNonWorkspaceAccess` and `dangerouslySkipPermissions` only `false`.
- `permissions` is an object; `allow`, `ask` and `deny` are lists of strings. Only `allow` rules
  are checked further.
- `command(<exact command>)`: no quotes or shell metacharacters; the first word is `git`, `rg` or
  `cargo` (bare name). `git` must name `status`, `diff`, `show`, `log`, `grep`, `rev-parse`,
  `ls-files` or `blame` first, and `cargo` must name `test`, `check`, `clippy`, `build` or `fmt`.
  Options that run a program, write a file or read outside the workspace are refused: for `git`,
  `--output`, `--ext-diff`, `--textconv`, `--no-index`, `-O` / `--open-files-in-pager`; for
  `rg`, `--pre`, `--pre-glob`, `-z` / `--search-zip`, `--hostname-bin`; for `cargo`,
  `--config`, `--target-dir`, `--manifest-path`, `-Z`. Cargo still builds and runs project code
  (build scripts and tests), outside the sandbox too when an allow rule matches.
- `command(regex:^...$)`: anchored at both ends and made only of literals, groups, `|` and `?`,
  so that it stands for a finite list of commands (at most 64), each checked as above. For
  example `command(regex:^git (status|diff --stat)$)` or `command(regex:^cargo test( --lib)?$)`.
  `.`, `*`, `+`, `[...]`, `{...}` and escapes such as `\s` are refused.
- `read_file(...)` and `write_file(...)`: a named path; `*` only in the last segment, never `**`
  or a bare `*`.
- `read_url(...)`, `execute_url(...)` and `mcp(...)`: any target except a bare wildcard.
- Any other action, including `unsandboxed(...)`, is refused.

A task that needs a rule outside these shapes goes through the interactive path below or runs on
the caller side.

### Legitimate outside-workspace or outside-sandbox needs

The allowlist in `run_agy.py` still leaves narrow, auditable paths open when a task genuinely
needs resources outside the workspace or sandbox:

- **Extra directory reads or writes (headless):** pass `--add-dir <dir>` (repeatable) to widen
  readable workspace roots, or add targeted absolute-path `read_file(<abs-path>)` /
  `write_file(<abs-path>)` rules in session-only `--settings` (never `allowNonWorkspaceAccess: true`
  or `write_file(*)`).
- **Specific outside-sandbox command (headless):** add an exact or strictly anchored `^...$`
  `command(...)` rule in session-only `--settings`, remembering it allows that command both inside
  and outside the sandbox without prompting.
- **Unpredictable host/network/external work:** use the interactive confirmation path below
  (`--prompt-interactive`, optionally with `--remote-control`) so the owner approves each action,
  or run those commands on the caller side.

### Permission keys and rule precedence

- **Precedence:** `deny` always overrides `ask`, which overrides `allow`. Rules layer on top of
  `toolPermission` and `--mode` (`plan`, `accept-edits`, `auto`).
- **`toolPermission` values:**
  - `request-review` (CLI default): prompts before writes, commands, web and MCP calls unless
    covered by `allow`.
  - `proceed-in-sandbox`: runs sandboxed commands without prompting; asks before commands outside
    the sandbox (falls back to `request-review` if the OS sandbox is unavailable).
  - `strict`: prompts before every non-read action even if an `allow` rule matches (overrides
    `auto` mode).
  - `always-proceed`: **forbidden by this skill** (equivalent to `--dangerously-skip-permissions`).
- **`action(target)` syntax:** supports `command(...)`, `read_file(...)`, `write_file(...)`,
  `read_url(...)`, `execute_url(...)`, `mcp(<server>/<tool>)` (and `unsandboxed(...)` for
  business/enterprise sandbox bypasses).
- **Windows `regex:` requirement:** on Windows PowerShell or Command Prompt, command rules require
  exact matches unless prefixed with `regex:` (for example `command(regex:^cargo test( --lib)?$)`;
  avoid open arguments such as `( .*)?`). Relative `read_file`/`write_file` paths resolve against
  workspace roots; prefer absolute paths.
- **Outside-sandbox implication:** a matching `command(...)` `allow` rule lets that command run
  without prompting **both inside and outside the sandbox** (except business/enterprise accounts,
  which require `unsandboxed(...)` for outside-sandbox execution). Keep patterns narrowly anchored
  to safe read-only or test commands, never broad shells (`cmd`, `powershell`, `pwsh`).
- **Verification:** check `permissionMode`, `toolsUsed`, `commandCount` and `toolErrors` in
  `run.json`, and confirm `~/.gemini/antigravity-cli/settings.json` was not modified.

## Interactive confirmation

When a task needs commands outside the sandbox (network access, `pnpm`, external `CARGO_TARGET_DIR`,
or elevated/system checks), resume the exact owned conversation with the model and mode recorded
for that run in an attached terminal (PTY):

```text
agy --conversation <recorded-id> --model <recorded-model> --mode <recorded-mode> --log-file .agy-runs/<run>/interactive.log --prompt-interactive "<bounded-brief>"
```

- `--prompt-interactive` (`-i`) shows real tool confirmation menus. Do not combine it with
  `run_agy.py` (`stream-json`).
- The first interactive launch in a folder AGY does not trust yet shows a workspace-trust prompt
  before any turn (CLI 1.5.25, 2026-12-06). Accepting it adds the folder to `trustedWorkspaces`
  in the global settings, a persistent change: the owner answers it, never the delegating agent.
  Print mode does not show this prompt.
- **TUI approval controls:** press `y`/`n` on tool cards (for file/URL/MCP requests, you can edit
  the target string in the card to widen scope for the turn; command scopes cannot be edited in
  the card). When AGY spawns subagents, press `Alt+J` to jump to the subagent awaiting approval,
  `Ctrl+K` for inline fast-path approval, or open `/agents` (`A` approve, `D` deny, `K` kill).
- For approvals away from the terminal, `--remote-control` connects the session to Remote Control
  on the web and mobile, and `agy remote-control start|status|stop` manages the machine's daemon
  (`start` registers it). Documented by `agy --help` in 1.5.25; registering the daemon is the
  owner's decision.
- Inspect each pending request's tool, arguments and scope. Grant only the action already
  authorized, preferring "allow in this conversation" over saving to settings. Never build an
  automatic approval loop.
- Keep permission prompts enabled. Never use `--dangerously-skip-permissions`, edit global
  allow-all settings or treat an execution mode as an access grant.
- Confirm the real result of the granted tool. A prompt shown to a human is not a grant, and a
  grant is not a completed review.
- Keep the session attached while the delegate works, so newly needed tools can present their
  prompts. Record the conversation ID and the approved scopes in `.agy-runs/` at the repository
  root.

## Remote Agents warning (`--remote-agent`)

`--remote-agent` runs conversations on Remote Agents using separate remote permission settings that
default to **Always Proceed (Turbo)** and do not support `auto` mode. Never pass `--remote-agent`
without the owner's explicit request and authorization.

## Stop conditions and honest evidence

These recovery steps stay within the
[entrypoint's finite budget and owner stop policy](../SKILL.md#bound-review-and-recovery-costs).
If a confirmation is denied or cannot be shown, stop the dependent work and report the gap. Use
supplied-source reviews only as a labelled fallback; never present them as runtime verification.
Record only reviewed facts in the repository (CLI version, scope, observable results); keep
machine paths, prompts and raw diagnostics in `.agy-runs/` at the repository root.
