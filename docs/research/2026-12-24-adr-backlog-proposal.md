# Proposed backlog corrections from the accepted ADRs

> **Proposal, not applied.** No issue was created, edited or commented on for it. Nothing here
> changes until the owner approves it, as a whole or item by item.

**Provenance**

- **Model:** Claude (Claude Code), at the owner's request, 2026-12-24.
- **Revision examined:** `dev` at `eb916c5`, and the parts cited here again at `ab439dc`; issue texts
  read on 2026-12-24 at 13:06 UTC.
- **Prompt:** no separate prompt. The owner asked which accepted ADRs had been forgotten, then asked for a
  pull request that records the backlog changes first, so that they can be audited.
- **Method:** each accepted ADR was compared with the code, the issues and the plans. Two other
  agents tried to disprove 49 findings: about half held, the others were reworded or lowered, and one
  was rejected. Two more agents then reviewed this document, and an
  independent review by GPT-6.2 was checked point by point and applied where it held.
- **Not done:** nothing was built or run, and nothing was checked on Windows.

## Summary

| What | Count |
|---|---|
| Issues to create | 9 |
| Existing issues to correct | 41 |
| of which the text says something an ADR contradicts | 16 |
| of which an ADR rule is missing | 22 |
| of which the reference to an ADR is out of date or points to nothing | 3 |
| Decisions for the owner, not settled in an issue | 5 |

**How to read it.** Each item gives the exact text, the ADR it follows, the evidence, and what is
uncertain. "Current" is quoted from the issue. Text that is not quoted stays as it is.
Code paths without a folder start at `crates/powertamer/src/`; an issue body gives them in full.

**How to answer.** "Apply all", or name what to leave out or change (for example "all but N9 and
#80").

**Limits.**

- [Issue rules](../agents/issues-and-labels.md): outdated issues are completed when they are picked
  up, not in bulk. So a correction is here only when the text contradicts an accepted ADR, when a rule
  is missing from the issue that must carry it, or when it refers to an ADR wrongly. Nothing is rewritten in full,
  except #21. The other thin issues are listed at the end and left alone.
- The updater is not covered, except the uninstall rules of #56. Its plan is on #354. On 2026-12-24 at
  11:03 UTC the owner approved starting it; the ADR it needs (#517) was still open at 13:06 UTC. It already added its scope to #56, #297, #300, #342, #352, #353, #355 and #450, and opened #513 to #516.
- Priorities are the owner's. No label below sets one. Suggestions are in their own table.

## Two items first

The [product vision](../product-vision.md), section 3, makes recovery a central promise. Two items
touch it, so they come first. The order is a recommendation, not a decision of the owner.

1. **[N1](#n1): protection that stays off** after a Remote Desktop connection or a user switch.
2. **[#56](#56): uninstall without checking that the monitors are back on.** It needs **[N4](#n4)**
   first, or uninstall could trust a false "verified".

## Issues to create

| Id | Title | Parent | Follows |
|---|---|---|---|
| [N1](#n1) | Monitor protection stays off after a Remote Desktop connection or a user switch | #16 | ADR 0004 §2, 0005 §1 |
| [N2](#n2) | Monitors page: move monitors in the Windows layout (ADR 0030) | #295 | ADR 0030 |
| [N3](#n3) | Monitors: wake a protected monitor at the lock screen before Windows turns the displays off | #295 | ADR 0011 §4, 0039 §4 |
| [N4](#n4) | Restore and uninstall report "verified" after the monitor journal was unreadable | #16 | ADR 0005 §6 |
| [N5](#n5) | Report over the pipe that another Windows session holds the console | #11 | ADR 0006 §§1, 3 |
| [N6](#n6) | Mock core: keep-awake from the tray does nothing, and the paused icon is wrong | #180 | ADR 0006 §§1, 3, 0018 §3 |
| [N7](#n7) | CI: build and test the core and the window as a stable build | #5 | ADR 0018, 0028 §1 |
| [N8](#n8) | Bring docs/spec.md up to date with ADRs 0013, 0015 and 0016 | #5 | ADR 0013, 0015, 0016 |
| [N9](#n9) | Show which accepted ADRs have no tracked work | #5 | none: a safeguard |

### N1

**Monitor protection stays off after a Remote Desktop connection or a user switch**

- **Labels:** bug, area:core, area:monitors, status:backlog. **Parent:** #16.
- **ADR:** ADR 0004 §2 ("remains fail-safe in `Passive / Yielded` until an own-session event or resume"); ADR 0005 §1 (permanent yield: a record is kept only when the off state may still be in place).
- **Evidence:** `workers/reconcile.rs:301-310` sets `relinquished` on every monitor turned off or restored since the start (those that have a slot) when the session does not hold the console. The only line that can clear it (`:358`) is in a function that nothing outside the tests calls. `workers/pool.rs:704` then refuses every new Off with `relinquished`.
- **Uncertain:** Found by reading the code. Nothing was run: that a Remote Desktop connection changes the active console session is the first thing to confirm on Windows.

Body:

~~~~markdown
Parent #16

## Need

When another session takes the console (Remote Desktop, or another Windows user), the core stops managing every monitor that it has turned off or restored since it started. That is right while it lasts. But the flag is never cleared when the session gets the console back, so those monitors are no longer turned off at lock, and the DisplayPort loop protection is gone. The tray only says "Read-only", without the reason.

- Monitor that was **on**: protection comes back only when PowerTamer restarts.
- Monitor that was **off**: its recovery record is kept on purpose (ADR 0005 §1), so a restart does not help either. Only the offline restore or forget command does.

Found by reading `dev` at `eb916c5` (`crates/powertamer/src/workers/reconcile.rs:301-310`, `workers/pool.rs:704`).

## Scope

- Confirm it on Windows: connect by Remote Desktop, come back to the console, lock, and read the log (`ddc_off_skipped`, reason `relinquished`).
- When this session is verified to hold the console again, clear the flag of each monitor that it blocked, once nothing is left to resolve: no unresolved record, and no monitor command still running or not yet recorded. ADR 0004 §2 ends `Passive / Yielded` at "an own-session event or resume".
- An unknown or unreadable console state clears nothing. A flag set for another reason stays.
- A monitor with a `relinquished` record stays blocked, as ADR 0005 §1 asks. The tray and the Monitors page say so and name the way out.

## Acceptance

- [ ] Test with fake session events: a monitor turned off then restored once, console lost while it is on, console regained; the next lock sends Off again.
- [ ] Test: a monitor with a `relinquished` record still gets no automatic write after the console returns.
- [ ] Test: an Off that ends late, after the console was lost, keeps its monitor blocked while it runs, and afterwards too unless the monitor is confirmed on.
- [ ] Tests of the three states apart: console lost, unknown, and regained.
- [ ] Native check with Remote Desktop and with a second Windows user (log excerpt).

## ADRs

0004 §2, 0005 §1. Refs #17, #36, #387, #465 (forgetting a record).
~~~~

### N2

**Monitors page: move monitors in the Windows layout (ADR 0030)**

- **Labels:** enhancement, area:core, area:monitors, area:ui, status:backlog. **Parent:** #295.
- **ADR:** ADR 0030 §§1 to 6, accepted 2026-12-16.
- **Evidence:** No `LayoutRequest` and no `SetDisplayConfig` in `crates/` or `apps/ui/` on `dev`, nor on any remote branch. #52 mentions layout editing as future work and #459 says only that it does not depend on it. No issue has it to do.

Body:

~~~~markdown
Parent #295

## Need

The owner wants to arrange monitors on the Monitors page as in Windows Settings > Display. ADR 0030 decides how, since 2026-12-16, but no issue carried the work. Today the diagram only selects a monitor, and a button opens Windows Settings.

## Scope

- A setting under the diagram, **off by default**, that says that moving a monitor changes Windows display settings.
- With it on: move a monitor by pointer or with the arrow keys, in a draft. **Apply** sends one request. **Cancel** or Escape goes back to the Windows layout. A topology change marks the draft stale.
- Editing works in Windows pixel coordinates only. The physical-size view stays read-only (ADR 0030 §4).
- The core validates, applies and reads back (`SetDisplayConfig`, positions only), and shows what Windows reports. It refuses while a monitor recovery is pending, in a remote session, on a stale topology, or for duplicated displays (ADR 0030 §2).
- No journal entry and no later restore (ADR 0030 §6). No automatic, scheduled, profile or tier use.
- The same request from `pwrtmr` (owner rule of 2026-12-18, #393).
- English and French texts.
- `docs/spec.md` and `docs/core-pipe-mock.md` updated in the same pull request (ADR 0030, Alignment).

## Acceptance

- [ ] Unit tests of the geometry rules of ADR 0030 §3: overlap, connected edges, negative coordinates, overflow, primary at the origin.
- [ ] Tests of each refusal of ADR 0030 §2, and of a recovery, a suspend or a shutdown that arrives before validation, between validation and apply, and during apply. No new apply starts once a recovery is pending. A Windows call already running is not assumed cancellable.
- [ ] Mock scenarios: apply verified, mismatch, stale draft, refused.
- [ ] Keyboard moves announced to Narrator.
- [ ] Before layout writes are enabled: native check on the reference PC that monitor recovery keeps its priority over a layout edit (ADR 0030 §2), and the "Windows behaviour to verify" list of ADR 0030, with one monitor left of the primary.

## ADRs

0030, 0005, 0006, 0016. Refs #52, #226. Does not depend on #459.
~~~~

### N3

**Monitors: wake a protected monitor at the lock screen before Windows turns the displays off**

- **Labels:** area:core, area:monitors, status:backlog. **Parent:** #295.
- **ADR:** ADR 0011 §4 (the pre-timeout Off waits for a verified locked-session wake event); ADR 0039 §4 (the user may enable it without one, and is told so).
- **Evidence:** PR #96: the monitor goes dark about 66 s before Windows' own display-off, and input in between gives no event. That PR says the point is tracked in #17 and #80. Neither names the gap or the search for an event.
- **Uncertain:** ADR 0011 and ADR 0039 tolerate the gap. This is a known limit without an owner, not a broken rule.

Body:

~~~~markdown
Parent #295

## Need

This is a known limit that the ADRs accept, not a broken rule.

With the pre-timeout Off at lock, PowerTamer turns a protected monitor off before Windows does. On the reference PC, about 66 s pass before Windows turns the other displays off (measured in PR #96). During that time, the mouse and the keyboard do not bring the monitor back.

ADR 0011 §4 wants a verified wake event for this moment. ADR 0039 §4 lets the user go without it, with a warning. Nobody is looking for the event.

## Scope

- Find an event that reports local input while the session is locked and the displays are still on, without elevation and without polling. Candidates come from ADR 0004 §2.
- It must tell local input from remote or injected input (ADR 0011 §4: `probable_local`, physical console only).
- If one qualifies: wake the monitor on it, when wake at the lock screen is on for that monitor.
- If none does: record it here, propose the note to ADR 0011 in its own pull request, and keep the warning of ADR 0039 §4.

## Acceptance

- [ ] A table of the candidates tried on Windows 11, with what each one reports while locked.
- [ ] With a qualified event: native check that moving the mouse during the gap brings the monitor back.
- [ ] No periodic wake-up of the core while locked.

## ADRs

0011 §4, 0039 §4, 0004 §2. Refs #17, #80, #109, #459, #464.
~~~~

### N4

**Restore and uninstall report "verified" after the monitor journal was unreadable**

- **Labels:** bug, area:core, area:monitors, status:backlog. **Parent:** #16.
- **ADR:** ADR 0005 §6 ("Verified complete: every owned monitor verified `On`"; "Incomplete" otherwise).
- **Evidence:** `journal/store.rs:348-370` moves an unreadable journal aside and starts an empty one that counts as healthy. `cli.rs:208-227` and `:415-422` then find nothing to restore and answer `VerifiedComplete`. `journal/reconcile.rs:231-258` does the same for the journal of another, inactive session. A file that cannot be read or set aside is already reported as incomplete.
- **Uncertain:** Rare: the file is replaced atomically. The likelier cause is an older build reading a newer format. ADR 0005 §6 does not name this case: *incomplete* is a reading of "every owned monitor verified `On`".

Body:

~~~~markdown
Parent #16

## Need

If the monitor journal cannot be read, the core sets it aside and starts an empty one. The offline restore then finds nothing to do and reports that everything is verified, though a monitor may still be off. The offline uninstall gives the same answer, and the installer's uninstall is to rely on it (#56).

Found by reading `dev` at `eb916c5` (`crates/powertamer/src/journal/store.rs:348-370`, `journal/reconcile.rs:231-258`, `cli.rs:208-227` and `:415-422`).

## Scope

- Offline restore and uninstall report *incomplete* when a journal was set aside, in this run or an earlier one, for this session or an inactive one (`.corrupt-*` and `.unsupported-*` files), and say why. The same when these files cannot be listed or kept.
- The files set aside are kept until the user discards them explicitly (ADR 0005 §6, ADR 0016 §4). `forget all` discards them too, under the same session and gate rules, and says what it discarded; today it only clears journal entries. Recovery itself never deletes them, and never replays them.
- The core may still start with an empty journal and work normally (ADR 0005 §3).
- This comes before, or with, the installer's uninstall of #56, which relies on the answer.

## Acceptance

- [ ] Tests: corrupt journal, newer schema (as after going back to an older build), a file set aside by an earlier run, and one from an inactive session each give *incomplete*. So does a failure to list or keep these files.
- [ ] Test: a journal that was read and is empty still gives *verified complete*.

## ADRs

0005 §§3, 6. Refs #36, #56, #358.
~~~~

### N5

**Report over the pipe that another Windows session holds the console**

- **Labels:** bug, area:core, status:backlog. **Parent:** #11.
- **ADR:** ADR 0006 §1 (`passive_yielded`) and §3 (`readonly` badge).
- **Evidence:** `pipe/real.rs:737` always sends `passive_yielded: false`, while the tray tests the console in `workers/pool.rs:62-67`. The Status page already has the message (`StatusPage.svelte:70-72`), in both languages; it never shows.

Body:

~~~~markdown
Parent #11

## Need

When another Windows session holds the console, PowerTamer stops changing monitors and the tray icon shows it. The Status page and `pwrtmr` do not: the core always sends `passive_yielded: false` (`crates/powertamer/src/pipe/real.rs:737` on `dev` at `eb916c5`).

## Scope

- Send `passive_yielded: true` only when another session is verified to hold the console, and `false` when this session holds it or when the state is unknown. The pipe already receives this as `console_connected` (yes, no, unknown; `crates/powertamer/src/pipe/real.rs:76`). Not from the tray's read-only state, which also covers a stream lease and a relinquished monitor (ADR 0006 §3).
- While the state is unknown, writes stay refused (`crates/powertamer/src/monitors/policy.rs:147-155`), but the page does not say that another session holds the console.
- The Status page already has the message for another session, in English and French. It only waits for this value.

## Acceptance

- [ ] Tests: console lost gives `true`; regained and unknown give `false`; no monitor write is allowed while unknown; a change sends `section.changed`.
- [ ] A relinquished monitor or a stream lease alone does not set the field.

## ADRs

0006 §§1, 3, 0004 §2. Refs #15.
~~~~

### N6

**Mock core: keep-awake from the tray does nothing, and the paused icon is wrong**

- **Labels:** bug, area:core, status:backlog. **Parent:** #180.
- **ADR:** ADR 0018 §3 and ADR 0006 §§1, 3 (`tiers_enabled` is `control_mode != "disabled"`; an external owner is `readonly`).
- **Evidence:** `mock.rs:202` patches section `keep_awake`, but the contract name is `keepAwake`. `mock.rs:247` sets `tiers_enabled = false` when paused. `mock_tray.rs:379-383` shows a conflict as a warning.
- **Uncertain:** Development builds only.

Body:

~~~~markdown
Parent #180

## Need

In the isolated mock:

- turning keep-awake on or off from the tray does nothing: the request names a section that does not exist (`crates/powertamer/src/mock.rs:202` on `dev` at `eb916c5`);
- pausing the tiers while they are enabled shows the *disabled* icon, though ADR 0006 §3 keeps *enabled* with a pause badge (`mock.rs:247`). While they are disabled, *disabled* stays (ADR 0004 §3);
- a setting held by another tool shows a warning badge, though ADR 0006 maps it to *read-only* (`mock_tray.rs:379-383`).

## Scope

- Use the contract's section name. Correct the two states, and the matching line of `assets/icons/tray/README.md` (ADR 0006, Consequences, as changed by ADR 0019: `restore_unverified` alone no longer gives a warning).

## Acceptance

- [ ] Test: the tray toggle changes the mock's keep-awake section.
- [ ] Tests of the glyph and badge for paused and for an external owner. The existing test `maps_mock_view_to_badge_precedence_and_tier_keys` expects a warning for a conflict, so it changes.

## ADRs

0006 §§1, 3, 0018 §3.
~~~~

### N7

**CI: build and test the core and the window as a stable build**

- **Labels:** enhancement, area:platform, status:backlog. **Parent:** #5.
- **ADR:** ADR 0018 (Claims to verify, "Assembled stable bundle. In CI, …"); ADR 0028 §1 (nothing of the mock launcher in `stable`).
- **Evidence:** `ci.yml` sets no build channel, `dev-build.yml:28` uses `dev`, and `release.yml` never builds the window host. The test `stable_settings_rejects_mock_targets` (`apps/ui/src-tauri/src/main.rs:544`) therefore never runs.
- **Uncertain:** ADR 0028 itself asks only for an inspection when it was implemented, and that was done.

Body:

~~~~markdown
Parent #5

## Need

The code differs between `dev` and `stable` builds: mocks and their options must not exist in `stable`. No CI job compiles them as `stable` before a release tag is pushed, and none ever compiles the window host that way. An error would first show on the day of a release. The window's own test for this never runs.

## Scope

- One CI job, on pull requests that touch Rust code or build files, that compiles the core, the window host and `pwrtmr` with `POWERTAMER_BUILD_CHANNEL=stable` in the debug profile and runs their tests. The build script refuses an untagged `stable` release build, and that protection stays.
- The inspection of the assembled `stable` bundle that ADR 0018 lists (no mock options, icons, banner or redirection) goes in the release workflow, before anything is published.

## Acceptance

- [ ] The job fails on a deliberate compile error under the stable condition.
- [ ] `stable_settings_rejects_mock_targets` runs in it.

## ADRs

0018, 0028 §1, 0009 §2. Refs #180, #226, #355.
~~~~

### N8

**Bring docs/spec.md up to date with ADRs 0013, 0015 and 0016**

- **Labels:** documentation, area:docs, status:backlog. **Parent:** #5.
- **ADR:** ADR 0013 (Alignment, ADR 0004 item: "Spec principle 6's example needs the same tier-demand wording"); ADR 0015 (Alignment with the spec); ADR 0016 (Alignment); AGENTS.md, "Sources of truth" item 2.
- **Evidence:** `docs/spec.md:28-31` still says that load sampling stops whenever the user is `Active`. The file names no fan module and no exception for its driver. PR #140 lists this revision under "Not done", and no issue took it.

Body:

~~~~markdown
Parent #5

## Need

`docs/spec.md` follows the ADRs. Three accepted ADRs asked for changes that were never made (listed as "Not done" in PR #140):

- **ADR 0013:** principle 6 says that load sampling stops whenever the user is active. It should say that *the tiers'* sampling stops: an open page may still sample.
- **ADR 0015:** every item of the Spec row of its alignment table: principles 2 and 4 to 9, Architecture, Tiers, the "Fans and sensors" module, the GPU section, coexistence with other fan tools, and the PawnIO exception in Non-goals.
- **ADR 0016:** the Spec item of its Alignment section that is still open: principles 2, 8 and 9, Architecture, Tiers and the module lifecycle descriptions, with the role names of ADR 0007.

## Scope

Documentation only. No new decision: each change names the ADR section it follows. Each item is done before code that depends on it lands (AGENTS.md, "Documentation alignment rule").

## Acceptance

- [ ] Each item above is in the spec, with a link to its ADR.
- [ ] A second agent compares the changed text with the ADR sections.

## ADRs

0013, 0015, 0016.
~~~~

### N9

**Show which accepted ADRs have no tracked work**

- **Labels:** enhancement, area:governance, area:docs, area:platform, status:backlog. **Parent:** #5.
- **ADR:** AGENTS.md, "Sources of truth"; [issue rules](../agents/issues-and-labels.md), "GitHub issues are the only tracking system". No ADR requires this: it is a proposal so that the same omission does not come back.
- **Evidence:** `scripts/check-adr-rules.py` checks the form of ADRs, `scripts/backlog-index.py` reads only open issues and pull requests, and only the parent line of an issue's text. Nothing links the two. ADR 0029 was left out of the updater plan, ADR 0030 has no issue, and ADR 0024 never got its acceptance pull request.
- **Uncertain:** A script sees that an issue names an ADR, not that the work is complete. A reviewer still compares them. An earlier version of this item proposed a file kept by hand; two reviews found that it would be a second progress record beside the issues, so it was dropped.

Body:

~~~~markdown
Parent #5

## Need

An accepted ADR can be forgotten: nothing links it to the work that is left. It happened with ADR 0029 (missing from the updater plan), ADR 0030 (no issue) and ADR 0024 (accepted, never recorded in `dev`).

## Scope

A short plan first, for the owner's approval. Proposed content:

- An issue that carries work of an ADR names the ADR and its sections. Most recent issues already do.
- The existing backlog script adds a generated section to `BACKLOG.md`: for each accepted ADR, the open and closed issues that name it, and the ADRs that no issue names. Nothing is kept by hand. The script then has to read closed issues and whole texts too.
- The plan also says whether to list the `adr/*` branches that have no pull request. That is what ADR 0024 needed: `dev` still lists it as proposed, so the section above would miss it.
- A plan for a workstream lists the accepted ADRs that govern it, with their amendments, and its reviewer checks that list. This is what ADR 0029 needed: it had issues, but the plan left it out.

No new check blocks a pull request, and existing issues are not rewritten in bulk.

## Acceptance

- [ ] The owner approved the plan.
- [ ] Tests of the generated section: an ADR with open issues, with closed issues only, and with none.
- [ ] Run on the backlog of 2026-12-24, it lists ADR 0030 as named by no issue that has it to do, or the plan says why a script cannot see that.

## ADRs

None. Refs #149, #150.
~~~~

## Existing issues to correct

| Issue | Title today | Reason | Follows |
|---|---|---|---|
| [#56](#56) | User-session autostart and clean uninstall with restoration | Rule missing | ADR 0035, 0005, 0016, 0021, 0034 |
| [#342](#342) | CLI slice 1: core.quit in the real core and a quit command | Rule missing | ADR 0035 |
| [#343](#343) | CLI slice 2: generic get, set, reset and do commands with a generated reference | Contradicts an ADR | ADR 0035 |
| [#344](#344) | CLI slice 3: shortcut commands for frequent tasks | Contradicts an ADR | ADR 0035 |
| [#345](#345) | CLI slice 4: watch command for core events | Rule missing | ADR 0006 |
| [#346](#346) | CLI slice 5: do and undo hooks for streaming hosts | Wrong reference | ADR 0006, 0035 |
| [#357](#357) | CLI: pwrtmr start launches the core, with launch options | Rule missing | ADR 0035 |
| [#359](#359) | CLI: pwrtmr open opens the settings window, optionally on a page | Rule missing | ADR 0035 |
| [#371](#371) | Setting: what a second launch of PowerTamer does | Contradicts an ADR | ADR 0035 |
| [#347](#347) | Launching powertamer again must open the running core's settings window | Rule missing | ADR 0035 |
| [#464](#464) | Monitors: per-monitor mode, evidence-based eligibility, persistent override and removal of the quirks table | Rule missing | ADR 0039 |
| [#465](#465) | Monitors page: protection state, mode and override for the selected monitor | Rule missing | ADR 0039, 0005, 0006 |
| [#466](#466) | pwrtmr: monitor commands (list, opt-in, mode, override, reset learning) | Rule missing | ADR 0035 |
| [#16](#16) | Monitors module | Contradicts an ADR | ADR 0039, 0021 |
| [#17](#17) | DDC/CI power control by hardware ID | Contradicts an ADR | ADR 0039 |
| [#80](#80) | USB devices on a monitor's hub: per-monitor off mode (Windows Hello webcam, keyboards, mice) | Contradicts an ADR | ADR 0039, 0011 |
| [#178](#178) | Learn per-monitor Off behavior and propose a safer command | Contradicts an ADR | ADR 0039, 0011 |
| [#75](#75) | Remote streaming with the monitors off (Sunshine, Apollo, Parsec) | Contradicts an ADR | ADR 0039, 0011, 0004, 0006 |
| [#23](#23) | GPU module (optional, admin) | Contradicts an ADR | ADR 0007 |
| [#52](#52) | Pages, wave 2: Monitors | Contradicts an ADR | ADR 0039 |
| [#21](#21) | Drowsy power plan derived from the user's plan | Contradicts an ADR | ADR 0016, 0007 |
| [#40](#40) | Persistent per-app process rules and optional Process Lasso migration | Contradicts an ADR | ADR 0008, 0007 |
| [#24](#24) | Elevated helper through a scheduled task | Rule missing | ADR 0007 |
| [#13](#13) | Tier engine (event-driven) | Rule missing | ADR 0004 |
| [#37](#37) | Reference-PC energy and responsiveness validation protocol | Rule missing | ADR 0004 |
| [#36](#36) | System mutation ownership, rollback and crash recovery | Rule missing | ADR 0005 |
| [#14](#14) | Tray icon and native menu | Rule missing | ADR 0004, 0006 |
| [#70](#70) | Optional OpenRGB integration: load lighting profiles with PowerTamer profiles and tiers | Rule missing | ADR 0032 |
| [#397](#397) | Collection: per-connection telemetry subscriptions with signal selection, rate and hardware description | Contradicts an ADR | ADR 0040, 0022 |
| [#469](#469) | Collection: extend the registry for ADR 0037 signals and add its driver | Rule missing | ADR 0040 |
| [#470](#470) | Window bridge: relay telemetry subscriptions and the hardware description | Contradicts an ADR | ADR 0040, 0022 |
| [#401](#401) | Processor page: live observation (read-only) | Contradicts an ADR | ADR 0040, 0022 |
| [#402](#402) | Graphics page: live observation (read-only) | Contradicts an ADR | ADR 0040, 0041 |
| [#403](#403) | Temperatures on the Processor and Graphics pages | Rule missing | ADR 0041 |
| [#400](#400) | Collection source: vendor-neutral GPU load and memory (DXGI and PDH) | Rule missing | ADR 0041 |
| [#32](#32) | Accessible telemetry chart | Rule missing | ADR 0013, 0006 |
| [#493](#493) | Report translation coverage and document how to add a language | Rule missing | ADR 0010 |
| [#133](#133) | UX review and reorganization of the settings pages | Rule missing | ADR 0004 |
| [#57](#57) | Installer packaging, code signing and updates | Rule missing | ADR 0029 |
| [#206](#206) | Tray menu: composition rendering with the XAML menu look | Wrong reference | ADR 0024 |
| [#491](#491) | Tray menu: right-to-left layout with the composition renderer | Wrong reference | ADR 0024 |

### #56

[User-session autostart and clean uninstall with restoration](https://github.com/Aristotelesqc/PowerTamer/issues/56)

- **Why:** The body leaves the installer's own uninstall for "Later". That was right when only a ZIP existed. `setup.exe` is in use now, and ADR 0035 §5 decides what its uninstaller does. Today it stops the app and never checks that the monitors are back on. The rest of the section describes a headless `v0.1.0` whose scope ADR 0021 abolished, in a folder that ADR 0034 replaced.
- **ADR:** ADR 0035 §5 ("At uninstall, once the core has ended …"); ADR 0005 §6 (three outcomes); ADR 0016 §§4, 6; ADR 0021 §§4, 5; ADR 0034 §1.
- **Evidence:** `apps/ui/src-tauri/installer-hooks.nsh`, `NSIS_HOOK_PREUNINSTALL`: no restore, and the sign-in task stays behind. `docs/releasing.md:85-86`: a ZIP goes in any folder outside `%LOCALAPPDATA%\PowerTamer\`.
- **Uncertain:** ADR 0035 names #342 and #367 for this. One home is enough, and #56 is the uninstall issue. The updater plan (#354, PR 7) already lists these rules in a comment here; this puts them in the body. **Depends on N4:** without it, uninstall could trust a false *verified*. Counting a refusal, a missing `pwrtmr` or an unknown answer as *incomplete* is a reading of ADR 0005 §6, which does not name these cases.

Current:

~~~~markdown
and leaves no residue.
~~~~

Proposed:

~~~~markdown
and leaves no residue, except recovery evidence that is still unresolved (ADR 0016 §4).
~~~~

Current:

~~~~markdown
## Release split (v0.1.0 vs later)

- **P0 (`v0.1.0` headless baseline, ADR 0009):**
~~~~

Proposed:

~~~~markdown
## What the daily installation needs first, and what comes later (ADR 0021 §§4, 5)

- **Trusted dogfood baseline (`priority:p0`, no release scope):**
~~~~

Current:

~~~~markdown
scoped to the `v0.1.0` portable ZIP workflow (`docs/releasing.md`): extract/run in `%LOCALAPPDATA%\PowerTamer\bin\`, unelevated `--autostart on/off/status`
~~~~

Proposed:

~~~~markdown
for the installer's uninstall (group below) and for the portable ZIP, which is the other way to run it (`docs/releasing.md`). For the ZIP: run from a folder of the user's choice outside `%LOCALAPPDATA%\PowerTamer\`, unelevated `--autostart on/off/status`
~~~~

Current:

~~~~markdown
and reporting verified / restored-unverified / incomplete outcomes and remaining data paths.
~~~~

Proposed:

~~~~markdown
and reporting verified / restored-unverified / incomplete outcomes and remaining data paths. These options become `pwrtmr` commands with #358.
~~~~

Current:

~~~~markdown
- **Later (`P1+`, not a `v0.1.0` blocker):**
~~~~

Proposed:

~~~~markdown
- **Later:**
~~~~

Current:

~~~~markdown
  - Installer-driven install/upgrade/uninstall, Start Menu shortcuts, and interactive UI uninstaller text (`#33`, `#57`, ADR 0016 §6).
~~~~

Proposed:

~~~~markdown
  - The rest of installer-driven install and upgrade, and Start Menu shortcuts (`#33`, `#57`).
~~~~

Current:

~~~~markdown
(`#24`, `#47`, proposed ADR 0007; no elevated module ships in `v0.1.0`).
~~~~

Proposed:

~~~~markdown
(`#24`, `#47`, ADR 0007; no elevated module exists yet).
- **Installer's uninstall (`setup.exe` is in use; ADR 0035 §5), after or with N4:**
  - once the core has ended and before the exclusive `update.lock`, run `pwrtmr restore-owned` (#358) and apply the three outcomes of ADR 0005 §6, also after a forced stop;
  - a refusal, a failure, a missing `pwrtmr` or an unknown answer counts as *incomplete*, never as success;
  - say in English and French what is left, and keep the recovery record and any journal set aside while something is unresolved, unless the user discards them explicitly (ADR 0016 §§4, 6);
  - remove the user sign-in task;
  - tests with a fake `pwrtmr` for each outcome, each failure above, and a journal set aside.
~~~~

### #342

[CLI slice 1: core.quit in the real core and a quit command](https://github.com/Aristotelesqc/PowerTamer/issues/342)

- **Why:** ADR 0035 §5 lets a plain `pwrtmr quit` close a core that never answers. Merged PR #436 says that this issue stays open for it, but the body does not say so.
- **ADR:** ADR 0035 §§3, 5 (`core.close_window`).
- **Evidence:** `docs/cli.md` says that the fallback is missing.

Add after this text:

~~~~markdown
- The tray Quit and `core.quit` share one code path (test).
~~~~

Added:

~~~~markdown
- A core that never completes the handshake: after the timeout, plain `quit` falls back to `core.close_window` and answers `restoration=unknown`, exit 3. With `--require-clean` or `--mock-pipe` it never falls back (ADR 0035 §5) (test).
~~~~

### #343

[CLI slice 2: generic get, set, reset and do commands with a generated reference](https://github.com/Aristotelesqc/PowerTamer/issues/343)

- **Why:** The body gives `do` to the generic action verb. ADR 0035 gives `do` to the streaming hooks (#346) and names the generic verb `action`. The list of verbs is also incomplete.
- **ADR:** ADR 0035 §8 ("The action verb is `action`, not `do`").
- **Evidence:** Both #343 and #346 claim `do`.

Title, current:

~~~~markdown
CLI slice 2: generic get, set, reset and do commands with a generated reference
~~~~

Title, proposed:

~~~~markdown
CLI slice 2: generic get, set, reset, release and action commands with a generated reference
~~~~

Current:

~~~~markdown
- Generic verbs over the protocol, as the CLI ADR defines them: `get` / `list` (`section.get`, `section.list`), `set` and `reset` (`section.patch` with `override` and `inherit`), `do` (`section.action`).
~~~~

Proposed:

~~~~markdown
- Generic verbs over the protocol, as ADR 0035 §8 defines them: `sections` and `get` (`section.list`, `section.get`), `set`, `reset` and `release` (`section.patch` with `override`, `inherit` and `release`), `actions` (descriptors) and `action` (`section.action`). `do` is not one of them: it belongs to the streaming hooks (#346).
~~~~

### #344

[CLI slice 3: shortcut commands for frequent tasks](https://github.com/Aristotelesqc/PowerTamer/issues/344)

- **Why:** The body offers "opening the settings window" as a shortcut here. ADR 0035 makes `open` its own command. Only it and `start --open` may bring the window forward.
- **ADR:** ADR 0035 §§7, 8.
- **Evidence:** `open` is #359.

Current:

~~~~markdown
(for example pausing and resuming the tiers, keep-awake on or off, opening the settings window)
~~~~

Proposed:

~~~~markdown
(ADR 0035 §8: `pause`, `resume`, `keep-awake on|off`, `locale`, `theme`, and the monitor shortcuts with #358; opening the window is #359)
~~~~

### #345

[CLI slice 4: watch command for core events](https://github.com/Aristotelesqc/PowerTamer/issues/345)

- **Why:** `watch` relies on `tray.changed`. A client can subscribe to it, but the core never sends it, and nothing tells the client.
- **ADR:** ADR 0006 §2 (state notifications) and §3 (the tray state goes to subscribed clients).
- **Evidence:** `tray.changed` exists only as a name in `powertamer-contracts/src/protocol.rs:339`. Only `section.changed` is published.

Add after this text:

~~~~markdown
so scripts can react to state changes without polling.
~~~~

Added:

~~~~markdown
The core does not send `tray.changed` yet, though it accepts the subscription (checked on `dev` at `eb916c5`). This slice makes the core send it when the icon or badge changes, with a test (ADR 0006 §§2, 3).
~~~~

### #346

[CLI slice 5: do and undo hooks for streaming hosts](https://github.com/Aristotelesqc/PowerTamer/issues/346)

- **Why:** The acceptance says that the token is kept "where the ADR says". No ADR says where.
- **ADR:** ADR 0006 §2 (`lease.acquire`, `lease.release`); ADR 0035 §8.
- **Evidence:** Search of both ADRs.
- **Uncertain:** The choice needs a short decision (D3 below). This edit only removes the false statement.

Current:

~~~~markdown
and the token is kept where the ADR says (test against the mock)
~~~~

Proposed:

~~~~markdown
and `undo` finds the lease that `do` acquired (test against the mock). No ADR says how: that is decided first
~~~~

### #357

[CLI: pwrtmr start launches the core, with launch options](https://github.com/Aristotelesqc/PowerTamer/issues/357)

- **Why:** ADR 0035 §4 has a rule that protects monitors: a core started from an agent's or a terminal's job must not die with it. The body does not name it, and the existing helper does the opposite (it falls back instead of refusing).
- **ADR:** ADR 0035 §4 (no inherited handle, breakaway, `job_no_breakaway`), §9 (`--background`).
- **Evidence:** No issue contains `job_no_breakaway`. The mock launcher's `spawn_detached_with_breakaway` falls back.

Add after this text:

~~~~markdown
- A second `start` while a core runs launches no second process and exits with the documented code (test).
~~~~

Added:

~~~~markdown
- The started core inherits no handle and outlives the caller's job. When the job forbids that, `start` refuses with `job_no_breakaway`, exit 5, and starts nothing (ADR 0035 §4) (test).
- The core is started with `--background`, which never opens or raises a window; only `--open` does, through the `open` request once the core answers (ADR 0035 §§6, 9) (test).
~~~~

### #359

[CLI: pwrtmr open opens the settings window, optionally on a page](https://github.com/Aristotelesqc/PowerTamer/issues/359)

- **Why:** Two rules of ADR 0035 are missing: `open` says whether the window really came forward, and the rule for agents is written with this slice.
- **ADR:** ADR 0035 §7 (`focused=true|false`), §10 ("This rule lands in `apps/ui/AGENTS.md` and in `docs/cli.md` with the `open` slice (#359)").
- **Evidence:** `apps/ui/AGENTS.md` has no such rule today.

Add after this text:

~~~~markdown
- An unknown page answers the documented usage or rejected-value exit code (test).
~~~~

Added:

~~~~markdown
- `open` prints `focused=true` or `focused=false`, exit 0 either way (ADR 0035 §7) (test).
- `apps/ui/AGENTS.md` and `docs/cli.md` say when an agent may use `pwrtmr` and when it must use the window itself (ADR 0035 §10).
~~~~

### #371

[Setting: what a second launch of PowerTamer does](https://github.com/Aristotelesqc/PowerTamer/issues/371)

- **Why:** As written, someone who hides the tray icon and picks `nothing` can no longer open the app. ADR 0035 forbids that.
- **ADR:** ADR 0035 §§9, 13 ("`nothing` (visible tray icon only)").
- **Evidence:** The body and its acceptance have no exception.

Current:

~~~~markdown
and `nothing` (the second process exits without signalling the core).
~~~~

Proposed:

~~~~markdown
and `nothing` (the second process exits without signalling the core, **only while the tray icon is visible**; when the icon is hidden, the window always opens, and the saved choice is kept, ADR 0035 §9).
~~~~

Add after this text:

~~~~markdown
behaves as described and starts no second core (test).
~~~~

Added:

~~~~markdown
- With `nothing` and a hidden tray icon, a second launch opens the window, and the General page explains this exception (test).
~~~~

### #347

[Launching powertamer again must open the running core's settings window](https://github.com/Aristotelesqc/PowerTamer/issues/347)

- **Why:** Same exception, on the side that opens the window.
- **ADR:** ADR 0035 §9.
- **Evidence:** The body does not mention `second_launch`.

Add after this text:

~~~~markdown
and still exits successfully when the signal cannot be delivered, with a log entry.
~~~~

Added:

~~~~markdown
- When the tray icon is hidden, the second launch opens the window whatever `second_launch` says (#371, ADR 0035 §9).
~~~~

### #464

[Monitors: per-monitor mode, evidence-based eligibility, persistent override and removal of the quirks table](https://github.com/Aristotelesqc/PowerTamer/issues/464)

- **Why:** The scope leaves out two settings of ADR 0039 and one notice. The pre-timeout Off appears only in the acceptance, not as a setting.
- **ADR:** ADR 0039 §2 (guided test before the first Standby), §3 (cooldown kept under a forced mode; notice when evidence contradicts a forced mode), §4.
- **Evidence:** The body has "a notice when a forced mode is active", which is a different notice.

Add after this text:

~~~~markdown
- Protective lead time becomes a setting (default from ADR 0039).
~~~~

Added:

~~~~markdown
- Pre-timeout Off at lock is its own per-monitor setting, off by default (ADR 0039 §§2, 4).
- Two more per-monitor preferences, both off by default: ask for a guided test before the first Standby (§2; offered once #467 provides the test), and keep the re-test cooldown under a forced mode (§3).
- When the evidence contradicts a forced mode, the tray status and `pwrtmr` say so until the user confirms or clears it (§3). This is separate from the notice that a forced mode is active, and from the ADR 0019 alert.
~~~~

### #465

[Monitors page: protection state, mode and override for the selected monitor](https://github.com/Aristotelesqc/PowerTamer/issues/465)

- **Why:** The page's list of controls leaves out four settings of ADR 0039, though #466 has them for the command line. There is also no way, from the window or while the app runs, to forget a monitor that is gone for good: it keeps an alert and blocks automatic updates.
- **ADR:** ADR 0039 §§4, 6; ADR 0005 "Deferred" (forget controls); ADR 0006 §2 (`monitors.forget_record`).
- **Evidence:** `section_settings.rs:152` declares `monitors.forget_record`, and no code carries it out. `updater/handoff.rs:615-620` blocks updates while a record is unresolved. PR #181 says that this is tracked in #178, which does not mention it.
- **Uncertain:** ADR 0019 §4 removed the manual restore command, so this asks for *forget* only.

Add after this text:

~~~~markdown
an Advanced section with "Force this mode" (override) and "Reset what was learned", each explaining what it changes.
~~~~

Added:

~~~~markdown
- Also: pre-timeout Off at lock and its lead time, the guided test before the first Standby, and the cooldown under a forced mode. When the pre-timeout Off is enabled without evidence, the page says which of the controlled loop test and the verified lock-screen wake are missing, that wake may not work, and how to recover (ADR 0039 §4).
- When the evidence contradicts a forced mode, the page says so until the user confirms or clears it (ADR 0039 §3).
- **Forget a monitor that is gone:** removes its recovery record (`monitors.forget_record`) after a confirmation that says that PowerTamer will no longer try to turn it back on. The core carries out the action, which is only declared today.
~~~~

### #466

[pwrtmr: monitor commands (list, opt-in, mode, override, reset learning)](https://github.com/Aristotelesqc/PowerTamer/issues/466)

- **Why:** Follows from #465: the same action from the command line while the app runs.
- **ADR:** ADR 0035 §8 ("the online `monitors.forget_record` (by resource) is reached with `action`").
- **Evidence:** `pwrtmr forget` (#358) works only when the core is stopped.

Add after this text:

~~~~markdown
- Monitor selection by a stable reference shown in the list, never a raw device path in output.
~~~~

Added:

~~~~markdown
- Forget the recovery record of one monitor while the core runs, through `action monitors.forget_record` (#465).
~~~~

### #16

[Monitors module](https://github.com/Aristotelesqc/PowerTamer/issues/16)

- **Why:** The body still describes the model table, and puts its removal after the first release. ADR 0039 removes it before. Its headings also describe a headless `v0.1.0` whose scope ADR 0021 abolished.
- **ADR:** ADR 0039 §1 ("The removal happens before the first official release"); ADR 0021 §§4, 5.
- **Evidence:** #459 and #464 do the work.

Current:

~~~~markdown
leave the others to Windows standby, apply per-model quirks.
~~~~

Proposed:

~~~~markdown
leave the others to Windows standby. What PowerTamer may do depends on the user's choice and on what was observed on that monitor, never on a model list (ADR 0011, ADR 0039).
~~~~

Current:

~~~~markdown
## Release split (v0.1.0 vs later)

- **P0 (`v0.1.0` headless baseline, ADR 0009):**
~~~~

Proposed:

~~~~markdown
## What the daily installation needs first, and what comes later (ADR 0021 §§4, 5)

- **Trusted dogfood baseline (`priority:p0`, no release scope):**
~~~~

Current:

~~~~markdown
- **Later (`P1+`, not a `v0.1.0` blocker):**
~~~~

Proposed:

~~~~markdown
- **Later:**
~~~~

Current:

~~~~markdown
  - Learned per-instance capability discovery, guided diagnostics, dim-only, cut-signal, and retirement of `quirks.rs` (`ADR 0011` §5, `#18` follow-up, `#19`, `#80`).
~~~~

Proposed:

~~~~markdown
  - Dim-only and cut-signal modes, and per-monitor timeouts (`#19`, `#80`).
- **Before the first release (ADR 0039 §1):** `quirks.rs` is removed, replaced by per-monitor modes and learning (#459). The guided test is #467.
~~~~

### #17

[DDC/CI power control by hardware ID](https://github.com/Aristotelesqc/PowerTamer/issues/17)

- **Why:** The body lets a model quirk recommend wake at the lock screen. ADR 0039 removes that source, and the default is off.
- **ADR:** ADR 0039 §§1, 2 ("Wake at the lock screen defaults to off", "No default comes from a model").
- **Evidence:** Replaced by #464.

Current:

~~~~markdown
a model quirk may recommend it but never infers it.
~~~~

Proposed:

~~~~markdown
it is off by default, and no model list recommends or infers it (ADR 0039 §2).
~~~~

### #80

[USB devices on a monitor's hub: per-monitor off mode (Windows Hello webcam, keyboards, mice)](https://github.com/Aristotelesqc/PowerTamer/issues/80)

- **Why:** The body stores what was measured in the model table and unlocks modes from it. ADR 0039 removes the table.
- **ADR:** ADR 0039 §§1, 2; ADR 0011 §2.
- **Evidence:** #18 is closed as superseded.
- **Uncertain:** The body as a whole predates ADR 0039. The rest is reviewed when the issue is picked up.

Current:

~~~~markdown
- **Per-model capability data in the quirks table (#18),** measured and never assumed:
~~~~

Proposed:

~~~~markdown
- **Evidence per monitor instance (ADR 0011 §2, guided test #467, store #463),** measured and never assumed, never shared by model (ADR 0039 §1):
~~~~

Current:

~~~~markdown
A monitor with no quirk data and no measurement stays on "Do nothing" by default, as in v0.1: PowerTamer only manages monitors it knows. The guided test, or a quirk entry, unlocks the other modes with a measured recommendation.
~~~~

Proposed:

~~~~markdown
Every monitor stays on "Do nothing" (Leave to Windows) until the user chooses a mode (ADR 0039 §2). Standby can then be used at once, unless its wake was found unreliable or absent. Hard off needs a current wake result of Yes, or a mode that the user forces (ADR 0039 §§2, 3).
~~~~

Add after this text:

~~~~markdown
be power off (the v0.1 behaviour) or standby?
~~~~

Added:

~~~~markdown
   Settled: Leave to Windows (ADR 0039 §2).
~~~~

Current:

~~~~markdown
The results become quirk data for the model.
~~~~

Proposed:

~~~~markdown
The results become evidence for that monitor and connection only.
~~~~

Current:

~~~~markdown
- The reference monitor's capabilities are measured with the protocol and recorded as quirk data.
~~~~

Proposed:

~~~~markdown
- The reference monitor's capabilities are measured with the protocol and recorded as evidence for that monitor.
~~~~

### #178

[Learn per-monitor Off behavior and propose a safer command](https://github.com/Aristotelesqc/PowerTamer/issues/178)

- **Why:** Point 5 feeds the model table (#18), which ADR 0039 removes.
- **ADR:** ADR 0039 §1; ADR 0011 §2.
- **Evidence:** #18 is closed as superseded.

Current:

~~~~markdown
5. **Share what is learned.** With the redacted export of ADR 0011, a confirmed behavior can
   feed the per-model quirks table (#18) as a starting value for that model, never as proof for
   another instance.
~~~~

Proposed:

~~~~markdown
5. **Keep what is learned with its monitor.** It stays with that instance and connection, in the
   evidence store of #463. The model table is being removed (ADR 0039 §1, #464), so nothing
   is fed to it. The redacted export of
   ADR 0011 stays possible for a bug report.
~~~~

### #75

[Remote streaming with the monitors off (Sunshine, Apollo, Parsec)](https://github.com/Aristotelesqc/PowerTamer/issues/75)

- **Why:** The body records what is measured in the model table. It also gives one lease the rules of two: the lease of a script expires on its own, the lease of a running program does not. And it treats a virtual screen as an automatic lease.
- **ADR:** ADR 0039 §1; ADR 0011 §2; ADR 0004 §2 (bound and unbound leases, local input, virtual-only display as an extension after #13); ADR 0006 §2 (`lease.acquire`).
- **Evidence:** Text of the body, written while ADR 0004 was proposed.
- **Uncertain:** The owner questions of the issue are left as they are.

Current:

~~~~markdown
- **Per-model quirk data, detected, never assumed:**
~~~~

Proposed:

~~~~markdown
- **Evidence per monitor instance (ADR 0011 §2), measured, never assumed and never shared by model (ADR 0039 §1):**
~~~~

Current:

~~~~markdown
- Each owned monitor model has its keep-signal, `0xD6` value and re-wake behaviour recorded in the quirks data, from the test protocol.
~~~~

Proposed:

~~~~markdown
- Each owned monitor has its keep-signal, `0xD6` value and re-wake behaviour recorded as evidence for that monitor and connection, from the test protocol.
~~~~

Current:

~~~~markdown
### Tier side (ADR 0004, PR #74, proposed)
~~~~

Proposed:

~~~~markdown
### Tier side (ADR 0004 §2, ADR 0006 §2)
~~~~

Current:

~~~~markdown
  - holds Away (full compute) and inhibits Drowsy;
~~~~

Proposed:

~~~~markdown
  - keeps full compute and inhibits Drowsy: Away, or Active once someone uses the PC, until the last lease ends. Only the user's debug override can force Drowsy;
~~~~

Current:

~~~~markdown
  - is kept in memory only, released when the watched host process exits, and has a renewable time limit.
~~~~

Proposed:

~~~~markdown
  - is kept in memory only, and is one of two kinds: *bound* to a long-running host program (no time limit, ends with that program), or *unbound* for a script such as the `do`/`undo` hooks (renewable time limit, 30 minutes by default and 4 hours at most, ended by `undo`). A hook always uses the second.
~~~~

Current:

~~~~markdown
- **Extension:** treat a virtual-only topology (`WM_DISPLAYCHANGE` plus `QueryDisplayConfig`) as a lease.
~~~~

Proposed:

~~~~markdown
- **Later extension, once verified (ADR 0004 §2):** treat a virtual-only topology (`WM_DISPLAYCHANGE` plus `QueryDisplayConfig`) as a lease, never without a defined limit and a way to release it.
~~~~

Current:

~~~~markdown
  - never enters Drowsy while leased.
~~~~

Proposed:

~~~~markdown
  - never enters Drowsy while leased, unless the user forces it.
~~~~

### #23

[GPU module (optional, admin)](https://github.com/Aristotelesqc/PowerTamer/issues/23)

- **Why:** "No UAC prompt after setup" promises more than ADR 0007 gives. Changing or removing the protected copy also asks.
- **ADR:** ADR 0007 §§1, 2 (enrollment and protected maintenance need the administrator; task launches have "no recurring UAC prompt", Claims to verify).
- **Evidence:** Text of the body. #24 already says "no recurring prompt".

Current:

~~~~markdown
set up once with one UAC prompt.
~~~~

Proposed:

~~~~markdown
set up with the administrator's consent (UAC).
~~~~

Current:

~~~~markdown
- No UAC prompt after setup.
~~~~

Proposed:

~~~~markdown
- No recurring UAC prompt in normal use. Setup, and maintenance or removal of the protected helper, can ask (ADR 0007 §§1, 2).
~~~~

### #52

[Pages, wave 2: Monitors](https://github.com/Aristotelesqc/PowerTamer/issues/52)

- **Why:** Same cause: the page is asked to show "applied quirks".
- **ADR:** ADR 0039 §§1, 2 ("The interface shows, beside the choice, what the core does now and why").
- **Evidence:** Text of the body.

Current:

~~~~markdown
applied quirks,
~~~~

Proposed:

~~~~markdown
what PowerTamer does now with each monitor and why (ADR 0039 §2),
~~~~

### #21

[Drowsy power plan derived from the user's plan](https://github.com/Aristotelesqc/PowerTamer/issues/21)

- **Why:** The body asks for a second power plan, copied from the user's and rebuilt when it changes. ADR 0016 §7 replaced that on 2026-12-05 with one PowerTamer scheme and different rules for switching.
- **ADR:** ADR 0016 §7 (owner decision, #132); ADR 0007 (elevated writer).
- **Evidence:** No comment on the issue mentions §7. #240 does, but someone starting from #21 would build the old design.

Title, current:

~~~~markdown
Drowsy power plan derived from the user's plan
~~~~

Title, proposed:

~~~~markdown
PowerTamer power scheme for the Drowsy tier (ADR 0016 §7)
~~~~

Whole body, current:

~~~~markdown
Create the drowsy plan once through the elevated helper (`PERFBOOSTMODE`, `PERFEPP`, `HETEROPOLICY`, scheduling policies, `CPMINCORES`), then switch plans as the user. Overlays only apply on a Balanced base, so a High Performance base needs the plan route.

## Acceptance

- The drowsy plan is derived from the user's current plan: duplicate it, change only the CPU values PowerTamer owns, record the source plan, rebuild when the source changes; unrelated policies (USB, PCIe, display, storage) preserved.
- If another actor selects a plan while Drowsy is active, PowerTamer yields and reconciles through #36 instead of restoring blindly.
- Settings for hybrid CPUs applied only when the detected CPU has them; symmetric CPUs supported.
- Which operations need elevation is measured, not assumed; restore tested across a crash, plan edits and uninstall.

Parent #20
~~~~

Whole body, proposed:

~~~~markdown
Give the Drowsy tier its Windows power settings (`PERFBOOSTMODE`, `PERFEPP`, `HETEROPOLICY`, scheduling policies, `CPMINCORES`) through the single PowerTamer-owned scheme of ADR 0016 §7. Overlays only apply on a Balanced base, so a High Performance base needs the plan route.

## Acceptance

- On first enable, the scheme is created from the active one, with a stable PowerTamer name. PowerTamer writes only the settings its enabled modules own, as tiers and profiles change. Each owned setting belongs to one module and has a base value, restored when that module stops. Every other setting (sleep, display, lid, USB) stays the user's.
- The module is active exactly when the PowerTamer scheme is the active Windows scheme. Turning it off goes back to the scheme that was active just before the last activation, or to a built-in one if that was deleted.
- A switch away by anyone else turns the module off, with a notification and a banner. PowerTamer ignores the notifications of its own switches. Selecting the PowerTamer scheme again turns it back on, except during a safe start or while another session holds the console.
- Intent is journaled before each write. At start, once this session holds the console and the machine gate, and before any new policy work, unresolved settings go back to their base values. After a crash with no such start, the last values stay active; this risk is documented.
- Uninstall: if the PowerTamer scheme is active, switch to the recorded prior scheme (or a built-in one if it was deleted) and check it; leave any other active scheme alone. Delete the PowerTamer scheme only once it is verified inactive, otherwise report incomplete recovery.
- One PowerTamer instance drives the scheme at a time, under the machine gate and from the eligible console. Until that gate passes its cross-account tests on a stock install, PowerTamer writes nothing (ADR 0016 §§4, 7).
- Settings for hybrid CPUs apply only when the detected CPU has them; symmetric CPUs are supported.
- Which operations need elevation is measured, not assumed; restore tested across a crash, plan edits and uninstall.

Follows ADR 0016 §7 and ADR 0007. General recovery contract: #240.

Parent #20
~~~~

### #40

[Persistent per-app process rules and optional Process Lasso migration](https://github.com/Aristotelesqc/PowerTamer/issues/40)

- **Why:** Five sentences go further than ADR 0008: how a program is matched, I/O priority, more than 64 processors, what happens when something changes a setting back, and which programs the elevated helper reaches.
- **ADR:** ADR 0008 §1 (match), §2 ("There is no I/O priority write in this decision"), §3 (hard affinity limited at first to one processor group), §4 (scope, drift, privilege); ADR 0007 §1 (one enrolled administrator).
- **Evidence:** Text of the body. Comments of 2026-11-29 and 2026-12-05 correct the I/O priority and the file name, not the body.

Current:

~~~~markdown
- Match by executable: full path first, name as a fallback, optionally the command line. Show the match a rule would make before it is saved.
~~~~

Proposed:

~~~~markdown
- Match by executable (ADR 0008 §1): by full path. A rule on the file name alone exists only when the user chooses it after a preview; PowerTamer never falls back to it, and one that comes from an import or a profile stays inactive until then. A path rule wins over a file-name rule, also for the fields it leaves to Windows, and a file-name match still needs the verified path. Command lines are not used to match. Show the match a rule would make before it is saved.
~~~~

Current:

~~~~markdown
  - I/O priority and memory priority, where the documented APIs allow it;
~~~~

Proposed:

~~~~markdown
  - memory priority. I/O priority is shown as unavailable: no documented way to set it for another process is known, and adding it needs its own decision (ADR 0008 §2);
~~~~

Current:

~~~~markdown
Processor groups beyond 64 logical processors are handled.
~~~~

Proposed:

~~~~markdown
Beyond 64 logical processors, CPU Sets across groups are qualified first, and hard affinity stays limited to one group; a wider request is reported as unsupported (ADR 0008 §3).
~~~~

Current:

~~~~markdown
when the core starts, PID reuse, and processes that change their own settings.
~~~~

Proposed:

~~~~markdown
when the core starts, and PID reuse. When a process or another tool changes a setting back, PowerTamer reports it and stops managing that setting for that process; it does not fight (ADR 0008 §4).
~~~~

Current:

~~~~markdown
- Processes of the user's own account are handled by the unelevated core where Windows allows it. Elevated or other users' processes go through the elevated helper (ADR 0007), and are otherwise reported as "access denied", never silently skipped. Protected processes are listed as unsupported.
~~~~

Proposed:

~~~~markdown
- The unelevated core acts only on verified processes of the same user and session that are not elevated. Other processes are a later, separate opt-in through the elevated helper, only where process events and the helper's own checks are qualified (ADR 0008 §4, ADR 0007). Until then they are reported as "access denied", never silently skipped. Processes known to be protected are listed as unsupported; a denied access alone does not prove it.
~~~~

### #24

[Elevated helper through a scheduled task](https://github.com/Aristotelesqc/PowerTamer/issues/24)

- **Why:** ADR 0007 says that the core and the window never run elevated. Nothing stops a user from starting the whole app as administrator, and no test covers it.
- **ADR:** ADR 0007 §1 ("enters only the fixed role selected at launch or exits", "The core and UI never run elevated").
- **Evidence:** No elevation check anywhere in `crates/` or `apps/` (`TokenElevation` is never read).
- **Uncertain:** The ADR does not say how the user is told, nor what happens on a PC where every program runs elevated.

Add after this text:

~~~~markdown
## Acceptance
~~~~

Added:

~~~~markdown
- The core and the settings window never run elevated. Started elevated outside a fixed role, the process exits before it opens a tray, a window or the pipe, or changes a setting, the journal or a monitor, and logs why (test). How the user is told is proposed with the slice, because an elevated process may not show a window. See [ADR 0007], **1. Roles and lifetime**.
~~~~

### #13

[Tier engine (event-driven)](https://github.com/Aristotelesqc/PowerTamer/issues/13)

- **Why:** ADR 0004 leaves a place for "the graphics card is busy" as a reason not to enter Drowsy, and sends it to #23 and #25. Neither mentions it, so a long GPU job on an idle CPU could be slowed.
- **ADR:** ADR 0004 §2 (`aux_compute_busy`, optional, "not in #13").
- **Evidence:** The name appears in no issue. #25 and #37 only measure the case.
- **Uncertain:** Optional in the ADR. This records it; it does not schedule it.

Add after this text:

~~~~markdown
- Transitions logged with their cause; stale or missing evidence resolves toward normal performance.
~~~~

Added:

~~~~markdown
- Not in this issue, recorded so that it is not lost: ADR 0004 §2 keeps an optional input, `aux_compute_busy`, for GPU load. The slice that delivers GPU load (#25 or #400) says whether it feeds the tier engine.
~~~~

### #37

[Reference-PC energy and responsiveness validation protocol](https://github.com/Aristotelesqc/PowerTamer/issues/37)

- **Why:** ADR 0004 asks to compare two ways of counting busy cores here. Only a closed pull request (#116) still mentions it.
- **ADR:** ADR 0004 §4 ("In #13 and #37, compare this v1 hypothesis on recorded traces …").
- **Evidence:** Neither #13 nor #37 has it.

Add after this text:

~~~~markdown
energy-to-completion, acoustic noise, and responsiveness.
~~~~

Added:

~~~~markdown
- [ ] **Busy-core formula:** on the recorded traces, compare the 10 % cutoff with the continuous alternative of ADR 0004 §4, and report the result. Changing the formula needs a new ADR.
~~~~

### #36

[System mutation ownership, rollback and crash recovery](https://github.com/Aristotelesqc/PowerTamer/issues/36)

- **Why:** ADR 0005 names this issue and #17 for a test between two Windows accounts. Neither has it.
- **ADR:** ADR 0005 §2 ("#36 and #17 must test this delayed-completion handoff").
- **Evidence:** Text of #36 and #17.
- **Uncertain:** Needs two Windows accounts and a monitor command under way at the switch.

Add on the same line, after this text:

~~~~markdown
corrupt journal and reference-PC recovery.
~~~~

Added:

~~~~markdown
Also the handoff of ADR 0005 §2: a monitor command started by one Windows user that ends after another user took the console. If it shows an unsafe overlap, add a minimal cross-user exclusion or disable automatic writes in that case.
~~~~

### #14

[Tray icon and native menu](https://github.com/Aristotelesqc/PowerTamer/issues/14)

- **Why:** ADR 0004 wants "release all streams" in the tray, as the way out when a streaming program forgets to end its session.
- **ADR:** ADR 0004 §2 ("release all in tray and settings"); ADR 0006 §2 (`lease.release_all`).
- **Evidence:** Only the window side is planned (#133, #198).
- **Uncertain:** The real core has no streams yet (#75).

Add after this text:

~~~~markdown
full 6-badge precedence (`ADR 0006` §3), and the hidden-tray re-launch fallback to open settings (`#15`, `#27`).
~~~~

Added:

~~~~markdown
  - "Release all streams" in the menu while a remote-stream lease is live, with its owner and age (ADR 0004 §2, with #75).
~~~~

### #70

[Optional OpenRGB integration: load lighting profiles with PowerTamer profiles and tiers](https://github.com/Aristotelesqc/PowerTamer/issues/70)

- **Why:** ADR 0032 leaves a gap to measure here: the lights may stay on when only PowerTamer turns the screens off.
- **ADR:** ADR 0032 §4 ("Measure it (issue #70) before relying on it").
- **Evidence:** Missing from "Open evidence".

Add after this text:

~~~~markdown
The owner decided on 2026-12-18 that this does not block #305 or #307.
~~~~

Added:

~~~~markdown
- [ ] Lights when only DDC/CI turns the screens off, before Windows does: measure how long they stay on (ADR 0032 §4).
~~~~

### #397

[Collection: per-connection telemetry subscriptions with signal selection, rate and hardware description](https://github.com/Aristotelesqc/PowerTamer/issues/397)

- **Why:** ADR 0040 says that the mock core does not serve readings before the real core does.
- **ADR:** ADR 0040 §5; ADR 0022 §3.
- **Evidence:** Text of the body. A comment of 2026-12-22 on the issue predates the acceptance of ADR 0040 and still puts scenarios in the exploratory mock core.

Current:

~~~~markdown
the mock core emitting the same payloads from scenarios, and conformance fixtures for both cores.
~~~~

Proposed:

~~~~markdown
and conformance fixtures for both cores. The mock core serves readings only once the real core does; earlier scenarios stay in isolated tests and in the window's exploration adapter (ADR 0040 §5).
~~~~

### #469

[Collection: extend the registry for ADR 0037 signals and add its driver](https://github.com/Aristotelesqc/PowerTamer/issues/469)

- **Why:** A reading must become stale after twice the source's real interval, not the caller's. ADR 0040 gives this rule to #469.
- **ADR:** ADR 0040 §4 and Consequences ("#469 implements the registry side (… telemetry freshness, the stale notice)").
- **Evidence:** `collection.rs:217-225`: a caller that asks for 5 s from a source read every 1 s keeps its own longer limit instead of 2 s. Nothing uses this code yet.

Add after this text:

~~~~markdown
saturation across several connections and sources with no leaked demand; independent slowdown of one source.
~~~~

Added:

~~~~markdown
- A **telemetry** reading is stale at twice the source's accepted interval, even when the subscriber asked for a slower one. A failed source is unavailable, never stale. The tier engine keeps its own rules (ADR 0004). Tested with the example of ADR 0040 §4: a source read every 1 s, a subscriber at 5 s, then a slower source.
~~~~

### #470

[Window bridge: relay telemetry subscriptions and the hardware description](https://github.com/Aristotelesqc/PowerTamer/issues/470)

- **Why:** Same rule: no mock core serves readings ahead of the real one.
- **ADR:** ADR 0040 §5; ADR 0022 §3.
- **Evidence:** Text of the body.

Current:

~~~~markdown
- Works against the exploratory mock first, then the real core.
~~~~

Proposed:

~~~~markdown
- Developed against a fake pipe in tests, then the real core. The window's exploration adapter covers design work before that; no mock core pipe serves readings before the real core does (ADR 0040 §5).
~~~~

### #401

[Processor page: live observation (read-only)](https://github.com/Aristotelesqc/PowerTamer/issues/401)

- **Why:** Same rule.
- **ADR:** ADR 0040 §5; ADR 0022 §3.
- **Evidence:** Text of the body.

Current:

~~~~markdown
- Built on the mock core first, then the real core once #398 and #399 land.
~~~~

Proposed:

~~~~markdown
- Designed on the window's exploration adapter first (ADR 0022 §3, ADR 0040 §5), then on the real core once #398 and #399 land.
~~~~

### #402

[Graphics page: live observation (read-only)](https://github.com/Aristotelesqc/PowerTamer/issues/402)

- **Why:** Same rule. And ADR 0041 separates a temperature that is withheld from one that is missing.
- **ADR:** ADR 0040 §5; ADR 0041 §§1, 2.
- **Evidence:** Text of the body.

Current:

~~~~markdown
- Mock first, then the real core with #400.
~~~~

Proposed:

~~~~markdown
- Exploration adapter first (ADR 0022 §3, ADR 0040 §5), then the real core with #400.
- A withheld temperature (`hybrid_adapter_withheld`, ADR 0041) is shown as withheld, not as unavailable; the explanation is #403.
~~~~

### #403

[Temperatures on the Processor and Graphics pages](https://github.com/Aristotelesqc/PowerTamer/issues/403)

- **Why:** ADR 0041 names this issue for an explanation that it does not mention.
- **ADR:** ADR 0041, Consequences ("#403 shows the reason's explanation …") and §2 (known false positives).
- **Evidence:** Text of the body.

Add after this text:

~~~~markdown
- Unit from #406.
~~~~

Added:

~~~~markdown
- `hybrid_adapter_withheld` (ADR 0041): explain that reading the temperature could wake a dedicated graphics card that drives no display, name the known false positives, and, once #474 exists, say how to allow it. English and French.
~~~~

### #400

[Collection source: vendor-neutral GPU load and memory (DXGI and PDH)](https://github.com/Aristotelesqc/PowerTamer/issues/400)

- **Why:** ADR 0041 gives this issue its rule and a list of cases to test. The check on a real laptop is only in #472, which closes with its document.
- **ADR:** ADR 0041 §§1, 2, Consequences and "Claims to verify".
- **Evidence:** Text of #400 and #472.
- **Uncertain:** The laptop check needs a tester: the reference PC is a desktop. The owner decides whether it blocks closing the issue.

Add after this text:

~~~~markdown
- A machine without a supported adapter reports unavailable, never zero.
~~~~

Added:

~~~~markdown
- On a laptop, the temperature of a dedicated graphics card that drives no display is withheld as ADR 0041 §§1–2 decide, with tests for every case its Consequences list.

## Open evidence

- [ ] From #472: a tester with a switchable-graphics laptop checks the "Claims to verify" of ADR 0041.
~~~~

### #32

[Accessible telemetry chart](https://github.com/Aristotelesqc/PowerTamer/issues/32)

- **Why:** ADR 0013 decides that the chart's history comes from the core, and that ADR 0006 gets a bounded history read. That request has no type yet, and no issue has it to add.
- **ADR:** ADR 0013 §3 ("A history read returns retained data without starting a sampler"); ADR 0006, note of 2026-12-05 ("bounded history reads").
- **Evidence:** No history request in `crates/powertamer-contracts`. #469 keeps one aggregate per source "until #32 needs more".

Add after this text:

~~~~markdown
- Narrator reads the values without being flooded.
~~~~

Added:

~~~~markdown
- Recent history comes from the core (ADR 0013 §3): kept only while a consumer asks, at most five minutes, gaps shown, no backfill. The history read has no request or type yet; it is added to the contract before the chart is built.
~~~~

### #493

[Report translation coverage and document how to add a language](https://github.com/Aristotelesqc/PowerTamer/issues/493)

- **Why:** ADR 0010 asks for two checks that do not exist: the type of each value in a message, and messages that nothing uses.
- **ADR:** ADR 0010 ("Message signatures", "Build-time checks").
- **Evidence:** `page-catalogs.test.mjs` and both `i18n.rs` compare names only. Seven unused messages were found.
- **Uncertain:** Pull request #505 (open) changes how numbers reach plurals. Check again after it merges.

Add after this text:

~~~~markdown
- **Still a failure:** a syntax error, an unknown message, a wrong placeholder in any language; and any missing French message, as today.
~~~~

Added:

~~~~markdown
- **Two checks of ADR 0010 that are missing:** the type of each value (a number passed as text breaks plurals), and messages that no code uses, where a script can tell.
~~~~

### #133

[UX review and reorganization of the settings pages](https://github.com/Aristotelesqc/PowerTamer/issues/133)

- **Why:** ADR 0004 promises two aids on the Tiers page that were never planned.
- **ADR:** ADR 0004 §4 (32-processor example as a UI preview) and §6 ("custom settings show their own nominal bound").
- **Evidence:** Not in `apps/ui/src/views/TiersPage.svelte`.
- **Uncertain:** If the owner does not want them, a short ADR drops them instead.

Add after this text:

~~~~markdown
the `ui-screenshots` branch (`pr-<number>/<commit>/`) next to the previous ones.
~~~~

Added:

~~~~markdown
4. **Two aids of ADR 0004 on the Tiers page:** with custom limits, the detection delay they give (§6); and an example of what the limits mean on a 32-processor PC (§4).
~~~~

### #57

[Installer packaging, code signing and updates](https://github.com/Aristotelesqc/PowerTamer/issues/57)

- **Why:** The body lists what is left without naming ADR 0029, which is how the updater plan missed it.
- **ADR:** ADR 0029 (names #57).
- **Evidence:** Text of the body.

Current:

~~~~markdown
plus #300 for the installation manager.
~~~~

Proposed:

~~~~markdown
plus the local build and install from source of [ADR 0029](https://github.com/Aristotelesqc/PowerTamer/blob/dev/docs/adr/0029-pr-mock-preview-launcher.md) (#297 and #300). ADRs that govern this workstream include 0009, 0021, 0025, 0027, 0029, 0034, 0035 §§5 and 11, 0036 and 0038.
~~~~

### #206

[Tray menu: composition rendering with the XAML menu look](https://github.com/Aristotelesqc/PowerTamer/issues/206)

- **Why:** The body asks for an ADR that exists. The owner accepted ADR 0024 on 2026-12-17.
- **ADR:** ADR 0024.
- **Evidence:** `adr/accept-tray-menu-composition` (f137358) was never opened as a pull request.
- **Uncertain:** Apply once the pull request that records the acceptance is merged.

Current:

~~~~markdown
2. ADR for the rendering path and the WinRT dependency (likely the `windows` crate next to `windows-sys`).
~~~~

Proposed:

~~~~markdown
2. ADR for the rendering path and the WinRT dependency: done, [ADR 0024](https://github.com/Aristotelesqc/PowerTamer/blob/dev/docs/adr/0024-tray-menu-composition.md), accepted by the owner on 2026-12-17.
~~~~

### #491

[Tray menu: right-to-left layout with the composition renderer](https://github.com/Aristotelesqc/PowerTamer/issues/491)

- **Why:** The body calls ADR 0024 proposed.
- **ADR:** ADR 0024.
- **Evidence:** Same as #206.
- **Uncertain:** Apply once the pull request that records the acceptance is merged.

Current:

~~~~markdown
(proposed, #206)
~~~~

Proposed:

~~~~markdown
(accepted by the owner on 2026-12-17, #206)
~~~~

## Decisions for the owner

These change or complete an ADR. An issue cannot settle them ("Sources of truth" in
[AGENTS.md](../../AGENTS.md)). D1, D2 and D3 each need their own ADR pull request, without code. D4
needs one only if the answer is yes. D5 waits for the next ADR on its subject.

| Id | Question | Today | Recommendation |
|---|---|---|---|
| D1 | At lock, does the monitor turn off even when a video or a call asks to keep the screen on? | ADR 0011 §4 says to respect such requests. The owner decided the opposite for the lock on 2026-12-06, in #17 only, pending evidence in #109. The code follows the owner. ADR 0039 §3 leaves room ("the inhibitor rules in force for the Off trigger"). | Write the owner's decision in an ADR **before #464**, for the lock only, and with the owner's condition: it reopens if the evidence of #109 contradicts it. Unlocked, requests are still respected. Points 2 to 4 of the question in #17 (order between the triggers, new check just before the Off) are still open: that ADR covers them or says so. Otherwise whoever builds #464 from the ADRs does the opposite. |
| D2 | May SVG icons be written inline in the components? | ADR 0017 §3 and ADR 0002 ask for one shared `.pt-icon` rule. The components use inline SVGs, and `DESIGN.md:638` names two files that do not exist. | Accept inline SVGs in a short ADR where a component needs them, with the same sources, sizes, colors and accessibility rules, and correct `DESIGN.md` with it. Common icons keep one shared way, as ADR 0017 §3 wants for all of them today. |
| D3 | How does `pwrtmr undo` find the stream lease that `do` opened? | Releasing a lease needs its token (ADR 0006 §2). #346 says that an ADR decides where `pwrtmr` keeps it. None does. | Keep the token, and decide with #75 how `do` hands it to `undo`. The token stops one program from ending another's stream. Finding the lease by its label is simpler, but a label is visible to every program, so it protects nothing. If `pwrtmr` stores the token in a file, that needs an exception: ADR 0035 §2 says that it never writes one. |
| D4 | Should "only the session on screen drives the lights" be a setting? | ADR 0032 §11 leaves the question open. | No: keep it as a fixed protection. Two sessions would send opposite profiles to the same OpenRGB. |
| D5 | Two small texts that no longer match accepted code | ADR 0010 does not allow `_` in message names, and 27 names have one (4 of them in the exploration catalog). ADR 0004 §2 and its §3 table differ on Remote Desktop with someone at the PC; the code follows §2. | Correct each text in the next ADR on the same subject. Not worth an ADR alone. |

**ADR 0024** (tray menu) is not a question: the owner accepted it on 2026-12-17. The pull request
that records it was never opened. It has to be on its own, so it is not here.

## Suggested priorities

For the owner only. Nothing is applied from this table.

| Suggestion | Items | Reason |
|---|---|---|
| `priority:p0` | N1, N4 | Protection that the daily installation needs. #56 is `p0` already, and N4 comes before its uninstall. |
| `priority:p1` | N7 | Needed before a first release. |
| `priority:p2` | N2, N3, N5, N8, N9 | Useful, nothing unsafe meanwhile. N3 goes with #464. |
| `priority:p3` | N6 | Development builds only. |

## Looked at and left alone

- **Not certain enough to propose:**
  - #30: the check between `DESIGN.md` and the CSS goes one way only. ADR 0002 can be read as allowing it.
  - ADR 0014 (profiles): rules such as blocking the deletion of a profile in use are in no issue. #59 is still to be split, and that is the time to add them.
  - A monitor command blocked in Windows: ADR 0005 accepts the wait, and the tray already reports it.
- **Outdated or thin, to complete when picked up:** #59, and #80 beyond the lines above.
- **False statements in merged pull requests** (#96, #181, #278 say that a point is tracked in an
  issue that does not have it): history, not corrected. The points are in N3, #465 and #515.

## After approval

1. Read each issue again. If its text changed since 2026-12-24T13:06Z, show the new difference first.
   Check the open pull requests on the same subject too.
2. Create N1 to N9 and replace "N4" in #56 by its number, then apply the corrections. Name N4 in the
   plan on #354 as something its PR 7 needs. Those of #206 and #491 wait for the ADR 0024 pull request.
3. Write the new issue numbers in this file. The owner decides whether it is then merged as a dated
   record or closed unmerged. GitHub issues stay the only tracking system.
4. Open the pull request that records ADR 0024 as accepted, from `adr/accept-tray-menu-composition`
   brought up to date with `dev`. The ADR pull requests for the decisions follow the owner's answers.
   D1 comes before #464.
