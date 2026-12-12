# Profiles and Monitors in the exploratory preview

Composition ef22125b651c49ccd6d7bca04c98571885dba3ff adds test readiness from #255 at
d51547e00b0a3ab205240896a671177c75cd63fb and the Profiles and Monitors
workspaces from #260 at b2261b015deeb6e7200a314227a88da6808967cf to the
[verified module preference composition](../../pr-248/e907a46).
The local merge keeps the existing geometry contract entries and stable
bundle assertions. The workspaces reuse the published scenario panel and
the confirmed module preference gate.

- [Profile with an omitted optional prerequisite, English light](profiles-optional-en-light.png)
- [Connected monitor and sample reply, English light](monitors-connected-en-light.png)
- [Blocked profile plan, French dark, 480 px and 200% text](profiles-blocked-fr-dark-480-200.png)
- [Missing monitor, French dark, 480 px and 200% text](monitors-missing-fr-dark-480-200.png)
- [Profiles and Monitors geometry](profiles-monitors-report.json)
- [Shared scenario geometry](scenarios-report.json)

Windows Tauri/WebView2 passed 12 workspace invariants and 8 shared scenario
invariants. The walk-through checked the selected preview against the
fixture's active profile, prerequisites, ownership, a disabled module, a
read-only simulated query, and a missing display. The integrated Chrome
run passed 45 invariants. Captures use the solid Mica fallback.
Native Narrator, Windows Contrast Themes, and hardware behavior remain
unverified. The profile plan and monitor observations are illustrative.

## Source replay

The binary-safe local source patch reproduces tree 4ae33a416c3f1a626c52ca690e8c7ed6ebafa7ad
from base feedc7ff4f743cd1a098177daebd60129638ebb4. The replay verified
git apply --index --binary and git write-tree in a detached worktree.
Use a local commit and locked dependencies for a rebuild. The preview
uses the exploratory-workspaces tag in the local build channel.

## Executable SHA-256

- powertamer.exe 3CD920A8E87D167B7518E59E501136E1459BDE428F66B60E837064FD0C1B70BE
- powertamer-ui.exe F5A6EBCD21CC69F3B1BB6B6B093BF44F1093493D61D24B0A9B62A41D949DB53A
