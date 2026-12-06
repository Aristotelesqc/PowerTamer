# Permissions and the interactive path

Headless print runs cannot show a confirmation. Use this page when a delegated task needs a tool
or command that print mode denies, or that the sandbox blocks.

## Diagnose before recovering

Separate three causes; each has a different remedy:

1. **Sandbox denial:** the command ran but its output shows "access denied", a network failure or
   a missing shim ([Terminal execution](cli.md#terminal-execution-and-the-sandbox)). The turn
   continues. The remedy is not a permission grant: the caller runs that command outside AGY.
2. **Permission denial:** the tool call itself was refused because no confirmation UI was
   attached. This says nothing about the network, the login or the site. The remedy is the
   interactive path below, or a caller-collected snapshot.
3. **Policy stop:** the model declined under the owner's or the host's instructions, for example
   a rule requiring explicit authorization for state-changing commands. Report it to the owner.
   Never supply, guess or reproduce an authorization marker on the owner's behalf.

An `ask_question` answer relays human intent but does not change tool permissions. A delegate's
statement that access is granted is not evidence: require an actual tool result.

## Interactive confirmation

Resume the exact owned conversation with the model recorded for that run, never the global most
recent one, in an attached terminal (PTY):

```text
agy --conversation <recorded-id> --model <recorded-model> --mode plan --log-file <private-log> --prompt-interactive <bounded-brief>
```

- `--prompt-interactive` (`-i`) shows real tool confirmation menus. Do not combine it with the
  stream-json helper.
- The first interactive launch in a folder AGY does not trust yet shows a workspace-trust prompt
  before any turn (CLI 1.5.25, 2026-12-06). Accepting it adds the folder to `trustedWorkspaces`
  in the global settings, a persistent change: the owner answers it, never the delegating agent.
  Print mode does not show this prompt.
- For approvals away from the terminal, `--remote-control` connects the session to Remote
  Control on the web and mobile, and `agy remote-control start|status|stop` manages the machine's
  daemon (`start` registers it). Documented by `agy --help` in 1.5.25; not exercised, since
  registering the daemon is the owner's decision.
- Inspect each pending request's tool, arguments and scope. Grant only the action already
  authorized, preferring "allow in this conversation" over saving to settings. Never build an
  automatic approval loop.
- Keep permission prompts enabled. Never use `--dangerously-skip-permissions`, edit global
  allow-all settings or treat an execution mode as an access grant.
- Confirm the real result of the granted tool. A prompt shown to a human is not a grant, and a
  grant is not a completed review.
- Keep the session attached while the delegate works, so newly needed tools can present their
  prompts. Record the conversation ID and the approved scopes in `.agy-runs/`.

## Session-only settings

`--settings <file>` applies a settings override to one session without touching the global
configuration. Keep `toolPermission: request-review` and the terminal sandbox enabled, and
allow only anchored, exact command forms when a delegated task needs them. `deny` rules override
`ask`, which override `allow`. Check the effective `permission_mode` in the init event, and
confirm the global configuration is unchanged afterwards. Keep the settings file in `.agy-runs/`.

## Stop conditions and honest evidence

These recovery steps stay within the
[entrypoint's finite budget and owner stop policy](../SKILL.md#bound-review-and-recovery-costs).
If a confirmation is denied or cannot be shown, stop the dependent work and report the gap. Use
supplied-source reviews only as a labelled fallback; never present them as runtime verification.
Record only reviewed facts in the repository (CLI version, scope, observable results); keep
machine paths, prompts and raw diagnostics in `.agy-runs/`.
