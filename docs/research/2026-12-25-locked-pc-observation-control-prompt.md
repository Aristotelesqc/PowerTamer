> Prompts given to Gemini (Deep Research) for
> [the locked-PC report](2026-12-25-locked-pc-observation-control.md), copied as sent. Revision 1 answers the research prompt.
> Revision 2 answers the coordinator's review of revision 1 and is the version kept in the
> repository.

## Prompt for revision 1

~~~~text
# Deep Research: what can be observed and controlled on a locked Windows 11 PC

## 0. Your task

Establish, with evidence, **what software can observe and control on a Windows 11 PC while its interactive session is locked**, and which of those capabilities could become tools in PowerTamer for PCs that stay powered on and connected.

Work in this order of importance:

1. **Capability map.** Everything that keeps working, is degraded, or stops when the session is locked, and exactly why.
2. **Product opportunities.** What PowerTamer could offer any user whose PC stays on, reachable and locked, whether the request comes from a person, a script or an AI agent.
3. **Dogfooding.** How the same capabilities would let an agent test PowerTamer itself while the PC is locked. This is one application of the research, not its frame.

This is research. Do not write product code, do not decide for the project, and do not design a way around Windows security.

## 1. Context

PowerTamer is an open-source Windows 11 application: https://github.com/Aristotelesqc/PowerTamer

- `powertamer.exe`: a resident Rust core, one per user session, never elevated. It owns settings, decisions and system actions.
- `powertamer-ui.exe`: a Tauri + Svelte (WebView2) window that exits completely when closed.
- `pwrtmr.exe`: a thin command-line client of the same core.
- A local named pipe links them. Mock instances run beside the real core for development.

The product keeps a PC reachable in S0 while making it quiet and frugal when nobody is there. It already observes session lock, display power, user presence and console ownership.

**Read the repository at commit `b9d99f3d700b60e829d3090d68fe2f69bb0ad4fe` (branch `dev`), not at an unnamed state.** Read at least:

| Topic | Path |
| --- | --- |
| Product vision and what is still open | `docs/product-vision.md` |
| Index of accepted decisions | `docs/adr/DECISIONS.md` |
| Session states, presence, streaming leases | `docs/adr/0004-tier-state-machine.md` |
| Recovery journal | `docs/adr/0005-mutation-journal.md` |
| Pipe protocol and mock | `docs/adr/0006-contracts-protocol-mock.md`, `docs/adr/0018-isolated-mock-instance.md` |
| Privilege boundary | `docs/adr/0007-elevated-helper.md` |
| Command line and agent use | `docs/adr/0035-command-line-client.md` (sections 10, 14 and 15) |
| Displays at lock | `docs/adr/0039-per-instance-monitor-management.md`, `docs/adr/0045-display-requests-at-lock.md` |
| Earlier research to build on, not repeat | `docs/research/2026-12-06-locked-session-display.md`, `docs/research/2026-12-04-windows-platform-behaviour.md` |
| Session code | `crates/powertamer/src/events.rs`, `crates/powertamer/src/platform/wts.rs` |
| Testing rules | `AGENTS.md`, section on exercising the actual interaction path |

Related issues: #75 (remote streaming), #176 (phone notifications), #294 (screens that stay on while locked), #346 (streaming hooks), #394 (`pwrtmr shell`), #395 (local MCP mode), #413, #415, #416 and #417 (continuity across reboots), #523 and #527 (console held by another session).

If you cannot open a file or an issue, list it in Appendix B. Never reconstruct its content from its title.

## 2. Definitions to keep separate

Most wrong answers on this subject come from merging states. Name the state every time.

| State | Meaning |
| --- | --- |
| **L1** | Session locked, user signed in, local console active, displays on |
| **L2** | Same as L1, displays turned off by Windows |
| **L3** | Session disconnected (Remote Desktop closed, or fast user switching) |
| **L4** | Session active over Remote Desktop, so the local console shows the lock screen |
| **L5** | Nobody signed in: sign-in screen after a boot |
| **L6** | Session restored and locked by Windows after an update restart (ARSO) |
| **L7** | Modern Standby or S3. Used only to mark the limit of the subject |

Also keep apart: Session 0 and interactive sessions; window station and desktop; the `Default` and `Winlogon` desktops; the lock app and the credential UI; integrity level, elevation and UIAccess; locked, signed out and disconnected; injected input, accessibility actions and application APIs.

## 3. Research questions

### RQ1. Mechanism

What exactly changes when `LockWorkStation` or Win+L runs? Cover the input desktop, session isolation, UIPI, UIAccess, desktop access rights, DWM composition, focus and foreground rules, timers, and power throttling of background processes. State which parts Microsoft documents and which are only observed.

### RQ2. Capability map

For each domain, say what can be **read** and what can be **changed** while locked, from an ordinary process in the locked session, from an elevated process in that session, from a Session 0 service, and from another machine:

1. Processes, shells, scheduled tasks, services, WSL, containers
2. Files, credential-protected data (DPAPI, EFS, BitLocker), network drives, VPN, saved credentials
3. Power: keep-awake, power plans, sleep, restart, Wake-on-LAN, timers
4. Displays: DDC/CI, topology, brightness, refresh rate, waking and turning off
5. CPU, GPU, fans, lighting, sensors
6. Audio, media sessions, microphone, camera
7. Network, Bluetooth, USB devices
8. Notifications: on the lock screen, to a phone, and replies to them
9. Clipboard
10. Windows of running applications: window messages, UI Automation reads, UI Automation patterns (`Invoke`, `Value`, `Toggle`), MSAA
11. Injected input: `SendInput`, touch and pen injection, virtual HID devices
12. Screen contents: GDI, `PrintWindow`, DXGI Desktop Duplication, Windows.Graphics.Capture
13. Browsers and WebView2 through the DevTools Protocol, WebDriver or Playwright, headed and headless
14. Applications with their own API: COM automation, PowerShell modules, CLIs, local HTTP or pipes
15. Launching a new graphical application inside the locked session
16. The lock screen itself: what an application may legitimately show or do there
17. Locking, and unlocking by supported means only

### RQ3. Ways to reach a usable desktop

Compare the supported ways to have an interactive desktop that software can drive while the physical screen stays locked or private. Cover at least: Remote Desktop to the same session; `tscon` to the console; a second local account or session, and what client Windows and its licence permit; Remote Desktop to `localhost`; a Hyper-V virtual machine (basic and enhanced session); Windows Sandbox; WSLg; virtual display drivers (IddCx); streaming hosts such as Sunshine, Apollo and Parsec; Quick Assist, Chrome Remote Desktop and RustDesk; KVM-over-IP hardware; GitHub-hosted and self-hosted Windows runners; robotic process automation products (Power Automate unattended mode, UiPath and similar); and the Windows features or tools aimed at AI agents that exist at your research date.

For each: is the original session unlocked or not, who can see the screen, what credentials it needs and where they are kept, what a person at the desk could do, and what is left behind afterwards.

### RQ4. How existing products do it

How do unattended automation, remote support, remote streaming, and AI agent products actually work on a locked PC? Read their documentation, and their source when it is public. Separate what they claim from what their code or documentation shows.

### RQ5. Opportunities for PowerTamer

From RQ1 to RQ4, propose capabilities PowerTamer could offer. Consider at least: reporting the locked PC's state; safe actions while locked through `pwrtmr`; a local interface for agents (#395); time-limited leases such as "keep awake until this job ends"; preparing and restoring the PC for a remote or streaming session; explaining why an automation will fail while locked before it starts; notifying the user's phone that something needs them; detecting that an application is stuck waiting for a person; continuity after an unattended reboot; coordinating a virtual display with physical monitors that stay off.

Do not limit yourself to this list, and do not keep an item that the evidence does not support. For each one, say whether it helps a user who enables **only that**.

### RQ6. Security and trust

What new attack surface would each opportunity create? Consider a person at the keyboard, malware running as the same user, a compromised remote agent, prompt injection, stolen tokens, and another account on the PC. Say what must stay impossible, and why.

### RQ7. Dogfooding

Which PowerTamer behaviours can be tested **with a real lock**, and which need a virtual machine or a person at the desk? Separate four levels: core logic with fakes; the real core in a really locked session; the settings window driven by software; what a person sees on physical monitors.

## 4. Invariants

These are fixed. If evidence suggests that one is wrong, say so in section 11 of the report. Never drop one silently.

**Security**

- **I1.** No bypass, weakening or emulation of the lock screen, sign-in, UAC or the secure desktop. Describe such techniques only as far as needed to say that they are excluded.
- **I2.** Any option that leaves a session unlocked, stores a password, enables automatic sign-in or opens a port says so in its first sentence.
- **I3.** Unlocked is never presented as "locked with a workaround". If a method unlocks the session, the session is unlocked.

**Product**

- **I4.** The core and the interface never run elevated. Elevated work belongs to the separate, closed helper of ADR 0007.
- **I5.** Every capability is off by default, useful alone, configurable, reversible and explainable.
- **I6.** Local first: no account, no telemetry, works offline. Today the only network use is signed update checks. Anything that listens on or sends to a network is labelled **needs a new decision**.
- **I7.** One core decides. The window, the tray, the command line and any agent interface are thin clients with the same rules.
- **I8.** PowerTamer yields to other tools and never fights them. It does not become a remote desktop product, a general automation suite or an embedded AI model.
- **I9.** Accepted ADRs win over this prompt. An idea that contradicts one is labelled **needs an ADR change** and names the ADR and section. Exploratory items in the vision are never reported as decided.

**Evidence**

- **I10.** No claim without a source, a Windows version and an evidence grade.
- **I11.** Never generalise across Windows builds, editions (Home, Pro, Enterprise), locked states (L1 to L6) or privilege levels.
- **I12.** Silence in the documentation is not proof of absence. Write "no documented method was identified".
- **I13.** A call that returns success is not proof of an effect. Record the observable result separately.
- **I14.** One variable per experiment. Every experiment has a control run.
- **I15.** You have not run anything on Windows. Never write "tested", "confirmed" or "verified in practice" about your own work.

## 5. Method

1. **Inventory.** List what the repository already establishes about locked sessions. Do not present existing work as new.
2. **Search by domain.** Microsoft primary sources first: Learn, SDK headers, Windows driver documentation, official samples, Microsoft engineers' posts. Then public source code pinned to a commit. Then reproducible reports. Forums last.
3. **Look for the opposite.** For every important claim, search for evidence that contradicts it. Report the search even when it finds nothing.
4. **Check the date.** Record each source's date or version. Treat behaviour documented before Windows 10 as unproven on Windows 11 until a newer source supports it.
5. **Go to the original.** Cite the page that establishes the fact, not a mirror, an aggregator or a summary. A search result excerpt is not a page you read.
6. **Grade.** Give every claim one grade from the table below.
7. **Resolve or expose conflicts.** When sources disagree, show both and say what would settle it.
8. **Design experiments** for what remains unknown.
9. **Review yourself** with the checklist in section 9 of this prompt before answering.

| Grade | Use it when |
| --- | --- |
| **CONTRACT** | Microsoft documents a guarantee or a requirement |
| **IMPLEMENTATION** | Documented or readable in source, without a guarantee |
| **OBSERVED** | Someone measured or reproduced it, with an identifiable environment |
| **INFERRED** | You derive it. Show the reasoning in one sentence |
| **UNKNOWN** | Evidence is missing, too old or contradictory |

Add a confidence level (high, medium, low) only to INFERRED and OBSERVED claims, with the reason.

### Experiment format

Each proposed experiment states: identifier; question; hypothesis; the single variable; environment (build, edition, state L1 to L6, privilege, displays); setup; steps; control run; what to record; pass, fail and inconclusive criteria; risk; cleanup; what the result would change for PowerTamer.

- At least three repetitions per arm.
- Prefer a disposable virtual machine. Say when only a physical PC can answer.
- Each experiment that locks a session has a way back that does not depend on the tested mechanism.
- Exclude DDC/CI hard off (`VCP 0xD6 = 0x05`) and DDC/CI capability-string queries from every experiment.

## 6. Output format: Markdown only

The answer is **one complete Markdown document** that can be saved as a single `.md` file and rendered by GitHub.

**Allowed:** ATX headings, paragraphs, lists, GitHub tables, blockquotes, inline code, fenced code blocks with a language, Markdown links, and `mermaid` fenced blocks.

**Forbidden:**

- HTML tags, CSS, LaTeX, images, SVG, emoji, base64, embedded or interactive components
- generated charts, canvases, dashboards, slides, infographics or external files
- citation widgets, numbered source bubbles, footnote markers, `[cite]` or span markers, source carousels
- interface labels such as "Code snippet" or "Export to Sheets"
- a preamble before the title or a closing message after the last section

**Rules:**

- Exactly one `#` title. Sections use `##`, subsections `###`, nothing deeper. Never skip a level.
- One blank line around every heading, list, table and fenced block.
- Every citation is an inline Markdown link on descriptive words, placed right after the claim: `[LockWorkStation](https://learn.microsoft.com/...)`. Use the full original URL, never a redirect, a shortened link or a search link. For source code, use a permalink with the commit.
- Every table has a header row, the same number of cells in every row and no line break inside a cell. Escape each literal pipe as `\|`. Keep tables to six columns; split wider ones.
- Put API names, flags, paths, commands and registry names in inline code. Never place a citation inside code.
- Escape a literal `<` or `*` in prose.
- Dates as `YYYY-MM-DD`. Name Windows versions with their build, for example `25H2 (build 26200)`.
- Write in English, in plain and direct sentences. No marketing language and no filler.
- If the answer is too long for one message, stop at the end of a section, write only `<!-- CONTINUES -->` on the last line, and resume at the next section when asked. This comment is the only HTML allowed. Never shorten a section to fit.

## 7. Graphics: Mermaid only

Every graphic is a Mermaid source block in the document. Never draw with ASCII art and never describe an image instead.

- Open with three backticks followed by `mermaid`, at the left margin: never indented, quoted or inside a list.
- Use only `flowchart TB`, `sequenceDiagram`, `stateDiagram-v2` or `quadrantChart`. No beta diagram type, no `mindmap`, no icons, no `click`, no HTML labels, no `%%{init}%%`, no theme, colour or style directive. Diagrams must stay readable in light and dark themes.
- The first line after the diagram type is `accTitle:` with a short description. A `quadrantChart` uses `title` as well.
- Node identifiers are plain ASCII letters and digits. In flowcharts, state diagrams and quadrant charts, put every label in double quotes; in sequence diagrams, use plain text without quotes. No semicolon or backtick in a label. Avoid `end` as an identifier.
- At most 15 nodes and about 30 characters per label line, because these are read on a phone. Split a larger diagram.
- Precede each diagram with a `###` heading, for example `### Diagram A: ...`, and follow it with one sentence that says how to read it.
- A diagram adds no fact that the text or a table lacks. Mark uncertain links with `"UNKNOWN"` or `"INFERRED"` on the edge. An arrow never suggests a causality that no source supports.
- No numeric chart unless a cited source provides measured data, and then the data table comes first.
- You cannot check the rendering on GitHub, so do not claim it. Reread each block for syntax instead.

Required diagrams:

| Diagram | Type | Content |
| --- | --- | --- |
| **A** | `stateDiagram-v2` | States L1 to L7 and the transitions between them |
| **B** | `flowchart TB` | Sessions, window stations, desktops and where each kind of process runs |
| **C** | `sequenceDiagram` | An agent asks for an action on a locked PC, from the request to the verified result or the refusal |
| **D** | `flowchart TB` | Decision tree: which method can do a given task while locked |
| **E** | `flowchart TB` | Trust boundaries and threats for the leading opportunities |
| **F** | `quadrantChart` | Opportunities by user value and by risk. Label it as judgment, not measurement |

## 8. Required structure of the report

Use these headings, in this order:

1. `# What can be observed and controlled on a locked Windows 11 PC`, followed by a blockquote with: model name, research date, repository commit read, Windows versions covered, number of sources read in full
2. `## 1. Answer in brief`: at most 12 bullets, each with its grade. Say plainly what works, what does not, and what surprised you
3. `## 2. Scope, states and vocabulary`: with Diagram A
4. `## 3. What locking changes`: RQ1, with Diagram B
5. `## 4. Capability map`: RQ2, one table per group of domains. Columns: capability; read or change; required context; L1 and L2; L3 to L6; grade and source. Use only these values for a state: works, degraded, blocked, unknown, not applicable
6. `## 5. Ways to reach a usable desktop`: RQ3, comparison tables and Diagram D
7. `## 6. How existing products do it`: RQ4
8. `## 7. Opportunities for PowerTamer`: RQ5, with Diagrams C and F. For each: user problem; what the user would see; mechanism; useful alone or not; privilege needed; fit with the vision; ADR status (**fits accepted ADRs**, **needs an ADR change**, or **needs a new decision**); related issue; main risk; smallest useful first step
9. `## 8. Security analysis`: RQ6, with Diagram E and a threat table
10. `## 9. Dogfooding PowerTamer while locked`: RQ7, with a table of behaviours by test level
11. `## 10. Experiments`: ordered by what they unblock, in the format given above
12. `## 11. Conflicts and open questions`: contradictory sources, challenged invariants, choices that belong to the owner. State each choice with its consequences and your recommendation
13. `## 12. What not to build`: rejected ideas, with the reason
14. `## Appendix A. Sources`: table with title and link, publisher, date or version, read in full or excerpt only, claims supported
15. `## Appendix B. What could not be read`
16. `## Appendix C. Claim ledger`: the 20 claims that matter most, with grade, source, Windows version and the strongest contrary evidence found
17. `## Appendix D. Self-review`: the checklist below, each item with pass or fail and a short note

## 9. Self-review before you answer

- [ ] Every row of the capability map names a state, a privilege level and a source, or says UNKNOWN
- [ ] No method that unlocks the session is described as working while locked
- [ ] No claim from one Windows build, edition or state was extended to another
- [ ] Every link points to the original page and was opened, or is marked as excerpt only
- [ ] For each key claim, contrary evidence was searched for
- [ ] Every opportunity was checked against the accepted ADRs and the vision, by file and section
- [ ] Nothing exploratory is presented as decided
- [ ] Nothing is said to have been tested by you
- [ ] Diagrams A to F are present, in `mermaid` blocks, and follow section 7
- [ ] The document contains no HTML except the allowed continuation comment, no image and no citation widget
- [ ] Every table has a constant number of cells and escaped pipes
- [ ] The document starts with its title and ends with Appendix D

If an item fails, fix the report. If you cannot fix it, leave the item marked as failed and say why.
~~~~

## Prompt for revision 2

~~~~text
Revise the report. Keep its structure and correct these points everywhere they appear (summary, tables, sections 6-12, appendices):
1. Q&A #6079966: read the full answer. It says there is no special API or partner program, but describes a LocalSystem helper in the console session (OpenInputDesktop, SetThreadDesktop, SendInput), and the January 2026 limits on credential dialogs (KB5080542). Separate ordinary apps, a Session 0 process and a SYSTEM helper in the session. Resolve the contradiction with your Sunshine and RustDesk findings.
2. winapp CLI: only set-value, scroll-into-view and scroll --direction/--to are documented as "headless/locked-session friendly". invoke is listed as taking the desktop exclusively. Mark invoke while locked as UNKNOWN until EXP-03.
3. playwright #43036: read every comment. The failed logon comes from Chromium starting with a fresh profile, not from locking, and was reproduced with headless Chrome 159. Correct the headless row, O4 and the dogfooding section, and redesign EXP-04.
4. Do not grade a claim "high confidence" when its source was read only as an excerpt.
5. Read product-vision.md sections 3 and 5-9, and DECISIONS.md after ADR 0032, then recheck O1-O8.
Return raw Markdown with the Mermaid source of diagrams A-F, plus the original research prompt as a separate file.
~~~~
