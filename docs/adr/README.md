# ADR index

An architecture decision record (ADR) documents a PowerTamer design decision and its rationale.
The `Status:` line in each ADR is authoritative. Implementation progress is tracked in
[GitHub Issues](https://github.com/Aristotelesqc/PowerTamer/issues).

| ADR | Title | Status | Date | Builds on | Supersedes | Issues |
|---|---|---|---|---|---|---|
| 0001 | [Settings window stack](0001-ui-stack.md) | accepted | 2026-11-27 | — | — | — |
| 0002 | [CSS architecture of the settings window](0002-css-architecture.md) | accepted | 2026-11-27 | [ADR 0001](0001-ui-stack.md) | — | — |
| 0003 | [Interface language and translations](0003-interface-language.md) | accepted | 2026-11-27 | [ADR 0001](0001-ui-stack.md) | — | — |
| 0004 | [Tier state machine and adaptive observation](0004-tier-state-machine.md) | accepted | 2026-11-30 | — | Principle 6 of [docs/spec.md](../spec.md) | #44, #13, #11, #12, #14, #23, #25, #37, #45, #46, #59, #60, #63, #75, #76 |
| 0005 | [System mutation ownership, journal and crash recovery](0005-mutation-journal.md) | accepted | 2026-11-30 | [ADR 0004](0004-tier-state-machine.md) | — | #45, #36, #11, #78, #12, #16, #17, #18, #46, #49, #56, #59, #75 |
| 0006 | [Section contracts, local protocol and mock boundary](0006-contracts-protocol-mock.md) | accepted | 2026-12-02 | [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md), [ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md) | — | #46, #15, #14, #11, #12, #29, #36, #38, #44, #45, #47, #49, #50-#54, #59, #60, #63 |
| 0007 | [Privilege boundary and elevated helper](0007-elevated-helper.md) | accepted | 2026-12-05 | [ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md), [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0009](0009-releases-channels-updater.md), [ADR 0012](0012-connector-scoped-monitor-recovery.md), [ADR 0015](0015-fans.md) | the separate `powertamer-elevated` executable in [the spec](../spec.md#architecture), the Context of [ADR 0006](0006-contracts-protocol-mock.md#context) (its section 4 sole-journal statement is scoped to v0.1 monitors), and the helper packaging of [ADR 0009](0009-releases-channels-updater.md) (Context and section 3) | #47, #24, #78 |
| 0008 | [Persistent process rules and policy layers](0008-process-rules.md) | accepted | 2026-12-05 | [ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md), [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0013](0013-collection-layer.md) | the Process Lasso non-goal and the process-policy coexistence bullet in [the spec](../spec.md) | #48, #40, #22, #36, #43, #47, #59, #68, #78, #112 |
| 0009 | [Versions, branches, release channels and signed auto-updates](0009-releases-channels-updater.md) | accepted | 2026-12-02 | [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md), [ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md), [ADR 0006](0006-contracts-protocol-mock.md) | — | #90, #57, #39, #14, #12, #47, #49, #56 |
| 0010 | [Message catalog format](0010-message-catalogs.md) | accepted | 2026-12-03 | [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md), [ADR 0006](0006-contracts-protocol-mock.md) | — | #33, #29, #14, #12, #37 |
| 0011 | [Discover and learn monitor capabilities per instance](0011-monitor-capabilities.md) | accepted | 2026-12-03 | [ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md), [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0012](0012-connector-scoped-monitor-recovery.md) | — | #16, #18, #19, #80 |
| 0012 | [Connector-scoped monitor recovery](0012-connector-scoped-monitor-recovery.md) | accepted | 2026-12-04 | — | the restore-only identity exception of [ADR 0005](0005-mutation-journal.md) (sections 2 and 3) | #96, #109, #36, #45 |
| 0013 | [Shared demand-driven collection layer](0013-collection-layer.md) | accepted | 2026-12-05 | [ADR 0004](0004-tier-state-machine.md), [ADR 0006](0006-contracts-protocol-mock.md) | — | #112, #13, #25, #32, #40, #48, #68, #69 |
| 0014 | [Composable profiles and trigger precedence](0014-profiles.md) | accepted | 2026-12-05 | [ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md), [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0008](0008-process-rules.md), [ADR 0013](0013-collection-layer.md) | — | #59, #38, #46, #78, #13, #36, #43, #44, #45, #48 |
| 0015 | [Fan and sensor module](0015-fans.md) | accepted | 2026-12-05 | [ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md), [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0008](0008-process-rules.md), [ADR 0013](0013-collection-layer.md), [ADR 0014](0014-profiles.md) | the kernel-driver non-goal in [the spec](../spec.md#non-goals), only for the opt-in native motherboard fan and sensor path | #120, #119, #121–#127, #47, #78, #112, #59, #32 |
| 0016 | [Persistent mutations beyond monitors](0016-persistent-mutations.md) | accepted | 2026-12-05 | extends [ADR 0005](0005-mutation-journal.md); [ADR 0004](0004-tier-state-machine.md), [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0007](0007-elevated-helper.md), [ADR 0008](0008-process-rules.md), [ADR 0009](0009-releases-channels-updater.md), [ADR 0012](0012-connector-scoped-monitor-recovery.md), [ADR 0013](0013-collection-layer.md), [ADR 0014](0014-profiles.md), [ADR 0015](0015-fans.md) | in part: Principle 1, the CPU drowsy profile and Process Lasso plan switching in [the spec](../spec.md); the default Active plan in [ADR 0004](0004-tier-state-machine.md) section 1; the uninstall deletion default in [ADR 0005](0005-mutation-journal.md) section 6; the sole-journal statement in [ADR 0006](0006-contracts-protocol-mock.md) section 4; the single-journal drain and schema ceilings in [ADR 0009](0009-releases-channels-updater.md) section 3 | #78, #36, #46, #13, #40, #47, #59, #119 |
| 0017 | [Icon sources for the settings window](0017-icon-sources.md) | accepted | 2026-12-05 | [ADR 0001](0001-ui-stack.md), [ADR 0002](0002-css-architecture.md) | the Icons row of [ADR 0001](0001-ui-stack.md#decision) and, for symbol glyphs only, the icon paragraph of [ADR 0002](0002-css-architecture.md#decision) | #133, #141 |
| 0018 | [Isolated mock core and tray instance](0018-isolated-mock-instance.md) | accepted | 2026-12-07 | [ADR 0001](0001-ui-stack.md), [ADR 0003](0003-interface-language.md), [ADR 0005](0005-mutation-journal.md), [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0009](0009-releases-channels-updater.md) | in part: section 2 mock pipe naming and session-ID fallback of [ADR 0006](0006-contracts-protocol-mock.md#2-versioned-named-pipe-protocol--hardening-15) (also extends §2 handshake, §3 tray, and §5 mock boundary) | #180, #50, #14, #63, #133 |

## Under review

No ADR is under review.

## Writing a new ADR

Follow the [sources of truth](../../AGENTS.md#sources-of-truth) and
[pull request rules](../../AGENTS.md#pull-requests) in `AGENTS.md`. Use a new ADR to supersede an
existing decision and put the ADR in its own pull request before any code that depends on it.
