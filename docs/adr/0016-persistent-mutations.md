# ADR 0016: Persistent mutations beyond monitors

- Status: accepted
- Date: 2026-12-05
- Extends: [ADR 0005](0005-mutation-journal.md), including its Deferred section
- Supersedes, in part: Principle 1, the CPU drowsy profile and Process Lasso plan switching in
  [docs/spec.md](../spec.md) (§7); the default "active Windows plan as-is" in
  [ADR 0004](0004-tier-state-machine.md) §1 (§7); the uninstall deletion default in
  [ADR 0005](0005-mutation-journal.md) §6 (§4); the sole-journal statement in
  [ADR 0006](0006-contracts-protocol-mock.md) §4 (§2); and the single-journal drain and
  schema ceilings in [ADR 0009](0009-releases-channels-updater.md) §3 (§§2, 4)
- Builds on: [ADR 0004](0004-tier-state-machine.md), [ADR 0006](0006-contracts-protocol-mock.md),
  [ADR 0007](0007-elevated-helper.md), [ADR 0008](0008-process-rules.md),
  [ADR 0009](0009-releases-channels-updater.md),
  [ADR 0012](0012-connector-scoped-monitor-recovery.md),
  [ADR 0013](0013-collection-layer.md), [ADR 0014](0014-profiles.md),
  [ADR 0015](0015-fans.md)
- Issues: #78 (this ADR), #36 (journal), #46 (contracts), #13, #40, #47, #59, #119

## Context

An owned change can outlive the writer even when the target cannot. A process setting can survive
a core crash until the target exits. A power scheme value or generated configuration can survive
reboot. A fan left in manual mode can need handback before any ordinary restart. Use one mutation
contract for these cases, with identity, verification and recovery defined by each resource kind.
This decision authorizes no mutation code by itself.

*Partially superseded by [ADR 0030](0030-monitor-layout-write.md#6-normative-interactive-exception-to-adr-0016-and-adr-0005--adr-0011)
(2026-12-16, scoped interactive exception, §§1–4): a user-confirmed, position-only Windows desktop
layout edit from the Monitors page (`DISPLAYCONFIG_SOURCE_MODE.position` only) is a direct OS
configuration action, not an owned policy mutation, and creates no restore ownership under §§1–4
("Other device or configuration changes" / display settings). There is no exception for resolution,
refresh rate, rotation, scaling, HDR/colour, input source, display disable/detach, or any automatic,
scheduled, profile-, or tier-driven change; all other mutation and recovery rules stand.*

*Partially superseded by [ADR 0032](0032-openrgb-lighting-rules.md#5-ownership-and-recovery)
(2026-12-18, OpenRGB profile loads only): the restore target is the user's base profile, not a
captured prior value (§1); a load OpenRGB cannot confirm is "requested, not verified" and a base
load it does not contradict clears the debt (§§2, 4); a Windows session end, an update and any
stop other than a user quit or disable release nothing and hand the debt to the next start
(§4); the console-only rule of ADR 0032 §6 replaces the machine-wide exclusion, durable claim
and cross-account gate of §4 for this resource. All other rules stand.*

*Partially superseded by [ADR 0044](0044-source-install-through-core.md#4-when-the-clean-stop-fails-the-steps-of-decision-5c)
(2026-12-24), §4 "Update", only for a source install whose clean stop has failed: a failed monitor
restoration, or a monitor command still in flight in the core that was stopped, no longer holds back
the swap, through the drain or through the deferral. The recovery records are kept, and the core
that starts next restores what is owed. Nothing else in §4 is waived: the drain of privileged work
and the deferral on unverified manual fan handback still hold, and a signed update keeps every
rule.*

## Decision

### 1. Resource kinds and restore targets

- **Process policy (ADR 0008).** One setting on one verified live process instance. Use a
  verified handle, PID and creation identity, with boot, account, session and target checks on
  reopen. Restore the exact prior value, including OS-managed QoS or an empty CPU Set selection
  where supported. A matching executable or reused PID grants no recovery authority. Proven
  instance exit resolves the claim without a write.
- **Windows power policy (ADR 0004).** Key each stored value by scheme GUID, subgroup GUID,
  setting GUID and AC/DC slot. Capture and restore each exact prior index. Treat active scheme
  selection as a separate resource with its own prior GUID. An active scheme change must never
  retarget a record. If a setter also changes selection or another setting, journal those
  effects in the same coupled group or leave the path unavailable. In-place writes target only
  the PowerTamer scheme (§7). PowerTamer never writes a scheme it does not own.
- **Power mode and effective policy.** A writable overlay, if qualified, has its own identity,
  scope and exact configured prior state. Read effective power mode, source and Energy Saver
  separately. A notification or effective mode can invalidate a plan. Verification of a stored
  value or scheme alone proves neither effective policy nor normal performance. An effective
  overlay is never a substitute for the configured value.
- **Profile activation (ADR 0014).** Group the resolved per-resource diff under one activation
  ID. Store the root and leaf IDs, pinned revisions, trigger, policy layer and all contributing
  paths. Compensate only changes made by that activation. Saved revisions, an already-active
  baseline and a per-process policy used as a prerequisite confer no new ownership.
- **Native fan control (ADR 0015).** Own the verified physical fan or the full device or coupled
  set when the interface controls it together. Capture its prior mode and the qualified
  automatic handback target before taking control. Restore and verify that automatic mode.
  A former manual duty is never a handback target.
- **Delegated fan control (ADR 0015).** Track the generated file, the loaded configuration and
  the entire affected control set. Record verified backup content or absence for owned files,
  digests and the prior authorized loaded target. Verify what Fan Control actually loaded and
  which controls it owns. Load the unchanged prior configuration only if it verifies automatic
  control for affected fans, preserves unrelated control and leaves the user's file untouched.
  Otherwise use a qualified owned automatic configuration. Clean up an owned file only when
  its contents still match the recorded digest or verified equivalent migration.
- **Other device or configuration changes.** A reviewed adapter must declare the exact state,
  scope, coupled effects and verification. Examples include vendor CPU/GPU limits, display
  settings and the consented Lasso handoff's configuration, governor, startup, task and service
  state. Restore captured values or verified absence, in dependency order. Driver and helper
  deployment follow their own authorized maintenance procedures.

Keep ADRs 0005 and 0012 for monitor DDC/CI, including connector-scoped restore to On and the
exact-instance rule for offline recovery. Restore to On is specific to display usability and
does not define generic rollback. Keep-awake requests and other resources released by an OS
handle use their qualified handle lifecycle and lifecycle logging.

### 2. Journal and writers (#36, #47)

- Keep one serialized durable writer per journal and one in-flight native mutation per resource
  or coupled set, including restores. Keep calls and durable I/O off the message loop. Store
  the schema and resource payload versions, stable record/lineage ID, operation and transaction
  IDs, group and step order, resource kind and live identity evidence, scope and owning account,
  session, module and policy layer, and the writer's fencing generation. Compare generations
  only within their authority and lineage. Retain independent histories until reconciled.
- Record the exact original state for final release, the pre-step state and prior claim for
  transaction rollback, the requested state, and the last verified owned state and observation
  freshness. Record intent, dispatch or cancellation evidence, native outcome, verification,
  failure or yield reason and any late completion. Keep original evidence across adjustments.
  Journal normal applies, compensation and restore through the same write-ahead sequence.
- Persist intent before dispatch. Immediately before the call, recheck live identity, current
  value, authorization, evidence freshness and generation. If the current state already matches
  on first apply, report the match without claiming it. Verify the actual effect after the call
  and persist the outcome before advancing dependent steps. A persistence failure before the
  call blocks it. A failure afterward leaves the last durable evidence and blocks conflicting
  work. A surviving intent can mean the call ran. A matching requested value alone cannot
  promote it to verified ownership. Where external writers can race the check, qualify the
  residual race and yield on observed loss. Equality alone cannot identify the writer.
- The unelevated core owns its operation records and the activation ledger. The ADR 0007
  helper owns privileged intent, verification and outcome in its protected store. It resolves
  restricted typed requests under its own live checks and approvals. A core transaction ID
  correlates records. Core records, saved profiles, projections and caller-provided values
  grant no privileged replay authority. Across a lost reply, query the same operation ID,
  including after restart. The core advances only on an authoritative outcome. A privileged
  release or compensation refers to a helper-owned operation and is independently authorized.
  The stopped helper's redacted snapshot can report status. Privileged recovery uses protected
  records via an authorized role or administrator maintenance when that role is unavailable.
- Keep ADR 0005 schema 1 records in their monitor journal, including ADR 0012's optional
  `connection`. Start a separately versioned store for the new records. Any later import runs
  under the source and destination gates, preserving IDs, generations, confidence, missing
  evidence and connector scope. Commit and validate the destination before retiring the
  source. After interruption, deduplicate only the same lineage. Quarantine unknown or corrupt
  evidence and block the affected scope, or the entire store's write scope if the affected scope
  cannot be identified. Migration and binary rollback preserve targets and newer evidence.

### 3. Activation and compensation (#13, #59)

1. Resolve a deterministic plan under ADR 0014. Preflight all required settings and coupled
   resources against fresh identity, capability, consent, scope, ownership, prerequisites,
   exact read-back and available writer. Revalidate the plan and observation generations.
   Reject failed required preflight before writes. An expected tier/control mask is reported
   as a mask. Skip an unavailable optional group with its reason. A rejected manual replacement
   keeps the prior selection where eligible.
2. Record transaction membership, ordering and progress before dispatch. Apply the semantic
   diff in dependency order with stable tie-breaks. Put the required changes in one activation
   commit boundary, with coupled changes kept together. An optional group has its own boundary
   and runs only after the required group commits and its dependencies are verified. A group
   commits after its outcomes and required verification are durable. This is compensation
   across OS calls and writers, so live state can be partial during application.
3. On required failure, stop later steps and compensate completed changes in reverse order.
   On optional failure, compensate that group and leave independent successes in place.
   Restore the verified pre-step value and prior claim only while eligible, or release to the
   resource's final restore target if the claim ends. Re-resolve for the latest authorized
   target; an expired or ineligible old target cannot be replayed as rollback. If compensation
   cannot be verified, keep the affected group unresolved and block conflicting work. For a
   required Drowsy failure, invoke ADR 0004's `apply_failed` fallback and breaker. Report the
   normal-performance intent separately while restoration is pending or unresolved. Whole-tier
   rollback covers the affected transient activation. Independent baselines and process rules
   retain their claims.
4. Timeout, cancellation or a newer generation fences queued work. Keep exclusion through
   native completion and durable outcome, or through positive proof no old work can still
   land. Record late effects before reconciling. A late success cannot commit a superseded
   activation. Re-read and converge only under current authority and a fresh generation.
   After yield or ownership loss, preserve the outcome and issue no competing write. After
   a crash between steps, use the ledger and writer records to reconcile or compensate work
   already dispatched. Never continue the old activation from its remaining saved steps.

### 4. Ownership and lifecycle recovery

- Apply or restore only with the live resource and the authority its scope requires. Session
  resources use account and session identity, with intersession exclusion for any shared
  target. Machine resources require the eligible interactive console under ADR 0004 and
  machine-wide exclusion keyed to the resource or coupled set, across accounts, sessions,
  core, helper and offline tools. Privileged helper gates and durable claims live in ADR 0007's
  protected store; elevated roles and the fan handback of §5 never open, write or wait on a
  path or lock that unelevated code can write or hold. For unelevated machine scopes, publish
  a durable claim or fence under a gate that cannot be redirected, where no unelevated account
  can change or clear another account's claim, before dispatch, and clear it only after
  verified release or authorized transfer. This keeps an unresolved operation fenced across
  account changes and writer exit. A new console holder gains
  no authority over foreign recovery values. Transfer only after a verified drain and
  authorized release or recovery; otherwise yield and expose a redacted reason. If exclusion,
  visibility of outstanding claims or live authority cannot be established in the admitted
  scope, offer reads only. Take multiple gates in deterministic order, preserving ADR 0009's
  update lock order. The existing monitor gate alone covers one account (ADR 0005). A
  machine-wide target scope ships only after it passes the cross-account gate and durable-claim
  tests on a stock install; until then it stays read-only. Ordinary reads need no resident
  service or elevation.
- Before release, re-resolve identity and read back the current value under the gate. For
  exact-value resources, restore only while still owned and current equals the last verified
  value PowerTamer set. Confirm the restored value before closing the obligation. An already
  restored prior state resolves without a write when verified and no late work can land.
  A changed value or known competing owner is a conflict. Fence the claim and retain evidence
  without overwriting it. Check live Process Lasso, application, vendor or OEM ownership where
  applicable. Unreadable identity, access, state or uncertain causation stays unresolved and
  cannot authorize an exact-value restore. Re-arm after conflict requires explicit action
  (or the selection of the PowerTamer scheme, §7.4) and fresh checks. Retrying recovery never
  overrides those checks. Keep unresolved evidence visible until verified resolution or an
  authorized disposition, including across restart.
- **Restart and resume.** Reconcile before conflicting new work even if policy is disabled or
  in safe start. Invalidate pre-suspend and prior-writer evidence. Use fresh session, scheme,
  topology and target reads. Unwind eligible abandoned changes and transient claims; re-admit
  enabled policy only from a fresh plan. Pause releases the transient tier layer; independent
  process policy and hardware baselines retain their own lifecycles. A resume request to
  restore performance takes precedence over new tier application.
- **Quit, logoff and shutdown.** Fence new applies and attempt bounded release of eligible
  owned changes. `WM_QUERYENDSESSION` returns promptly without writes. `WM_ENDSESSION(TRUE)`
  uses the existing shared shutdown budget (at most 1,500 ms under ADR 0005), including queueing
  and durable outcomes. Do not add a separate wait per module or helper. Preserve unfinished
  records. A cancelled shutdown re-evaluates live state. Suspend never waits for slow I/O;
  the fan path below starts authorized handback promptly and covers loss of the callback.
- **Update.** Preserve ADR 0009's monitor, lease and install locks and readiness rules. Fence
  and drain both writers before a swap. Automatic apply requires verified release of active
  claims. An explicit restart may hand off quiescent recovery records only if the successor
  and rollback path can read them and there is a compatible authorized recovery path. Defer
  on live or uncertain in-flight calls, journal faults or unverified manual fan handback.
  Check both store versions before swapping. Per-user swap and `.prev` cannot touch the
  protected deployment or replace current recovery records. The post-swap readiness phase
  issues no new writes and commits no irreversible migrations. ADR 0007 governs protected
  maintenance and helper compatibility.
- **Uninstall (#56).** Run bounded offline restore under the same gates before deleting data
  or removing the recovery path. Report verified, unverified or incomplete outcomes. For
  unresolved recovery, keep the minimum local recovery store by default, even when removal
  proceeds; a redacted export or a permitted discard happens only by explicit choice. Never
  remove a driver or helper still needed for unresolved manual fan handback; finish verified
  automatic handback first. Protected records and any remaining privileged cleanup follow ADR 0007's
  administrator maintenance path. An explicit forget can discard permitted core evidence
  without reporting recovery. It cannot clear protected evidence or bypass a live-write fence.

### 5. Fan handback (ADRs 0007 and 0015)

Treat handback as a time-sensitive safety path, independent of startup recovery and UI demand.
Stale or missing samples, failed feedback and dead or stalled writers invalidate manual command
generations. They never authorize new control writes. A live authorized writer can perform the
qualified safety sequence in ADR 0015, including its prevalidated high-cooling fallback when
applicable. That action depends on the qualified mode and independently verified ownership.

Qualify autonomous automatic handback, safe retained output or independent supervised restore
per device, backend and mode. Supervised restore uses the protected recovery-only role for
privileged fans. It needs live identity, a verified match to the recorded owned control mode,
and positive fencing of the former writer and submitted driver work. It can restore only the
recorded qualified automatic target and must verify actual automatic mode. Measure from loss or
stall through detection, fencing, start, restore and verification against the thermal margin.
The recovery role derives authority from protected approval and uses the journal for evidence.
If the mode cannot meet its gate, offer reads only. Whole-OS failure or loss of both processes
limits supervised restore. Preserve ADR 0015's Fan Control delegation exception and its
in-configuration safety curve. Disclose Fan Control's failure limits, including retained speed
after a crash. Ordinary recovery still reports unfinished handback.

### 6. Projections and fixtures (ADR 0006, #46)

Expose read-only operation and recovery projections in section snapshots and state changes.
Show desired settings and pinned provenance, group progress and required/optional outcomes,
last observed/applied values with verification and freshness, and owned, uncertain, yielded
or conflicting recovery with reason codes. Carry opaque resource, operation, activation and
record references, scope, policy layer, writer role, and recovery availability. A helper
snapshot that is missing, stale or unreadable is explicitly unavailable or stale. A dry run,
API success and a selected tier are never evidence of verified application. A live match
without a claim remains distinguishable from a verified PowerTamer write. Operation and
recovery reads do not start hardware sampling or the helper. Actions use core-computed
eligibility and recheck authority server-side. The wire and offline recovery CLI return codes
and data. UI and interactive uninstaller text use the English and French catalogs under
[ADR 0003](0003-interface-language.md) and [ADR 0010](0010-message-catalogs.md). Keep raw
identities, backups and protected restore values out of logs, snapshots and exported reports.

| Journal or runtime | Wire | Meaning |
|---|---|---|
| `intent` | `pending` | Unknown effect after interruption remains uncertain and unresolved. |
| `applied` | `applied` | API success without verification confers no new restore authority. |
| `verified` | `verified` | Read-back matched at the recorded time. |
| `failed` | `failed` | Call failed or read-back contradicted the target. Keep evidence. |
| `recovery_only` | `recovery_only` | Release is outstanding. New applies are fenced. |
| `restore_unverified` | `restore_unverified` | Retain evidence pending reliable confirmation. |
| Ownership loss | `relinquished` | Retain evidence and report the conflict reason when observed. |
| Live display lease | `stream_lease` | Temporary display yield, alongside any unresolved fault. |
| Journal or worker fault | `degraded` | Show the blocking health reason. |

Monitor `applied`, `restore_unverified` and `relinquished` retain their ADR 0005 meanings and
authority. Other unverified outcomes require guarded reconciliation under this ADR.

Every write adapter passes the same deterministic real/mock contract fixtures with synthetic
identities before native qualification. Apply the relevant resource cases in addition.

- **Crash before call, after effect before outcome, between steps or during rollback.** Reconcile
  durable evidence without false verification, resumed stale activation or duplicate writes.
- **Required or optional failure, interrupted flush or schema migration.** Compensate in reverse
  order, isolate optional failures, preserve original and pending evidence and block unsafe writes.
- **Owner change, cross-account/session handoff, stale evidence or target replacement.** Fence
  queued work and preserve conflict or uncertainty. Cover PID reuse, scheme/source change and
  device/configuration replacement.
- **Timeout, late apply or restore, lost helper reply, dead or stalled writer.** Record actual
  results, query by operation ID, prevent a second writer and converge only under fresh authority.
  Fans verify fenced timely handback or show the qualified fallback.
- **Interrupted update, rollback, logoff, resume or removal with outstanding work.** Preserve
  records, defer unsafe swap or removal, keep authorized recovery and report incomplete results.
- **Projection reconnect with stale snapshot or partial group.** Real and mock agree on desired,
  applied, uncertainty, conflicts, reason codes and recovery availability.

### 7. PowerTamer power scheme (owner decision, 2026-12-05, #132)

PowerTamer keeps its profiles itself (ADR 0014). It applies Windows power policy through one
PowerTamer-owned scheme that serves as the depot for the settings it manages. The scheme is
dynamic: enabled modules write their owned values into it as tiers and profiles change.

1. **Creation.** On first enable, create the scheme by duplicating the active scheme and give it
   a stable PowerTamer name. PowerTamer then writes only the settings its enabled modules own.
   Every other setting (sleep, display, lid, USB...) stays the user's to change in Windows and is
   never overwritten. Each owned setting has a base value that is restored when its module stops.
2. **Management follows the active scheme.** The power management module is active exactly when
   the PowerTamer scheme is the active Windows scheme. Enabling the module in the app activates
   the scheme. While the PowerTamer scheme is active, disabling the module in the app switches
   back to the scheme that was active just before the PowerTamer scheme was last activated,
   or to a built-in Windows scheme if that one was deleted.
3. **Switch away.** A switch to another scheme by any other actor (the user, Process Lasso, a
   vendor tool, a script) disables the module. PowerTamer yields and shows a notification and a
   banner in the window. The notification names the actor only when it is reliably known.
   PowerTamer recognizes and ignores the change notifications caused by its own switches.
4. **Switch back.** Selecting the PowerTamer scheme in Windows re-enables the module, the same as
   enabling it in the app. After a clean stop the scheme holds base values. At core start, once
   startup reconciliation is done, the module becomes active if the PowerTamer scheme is active
   and the session is neither in safe start nor yielded (§4). Notifications are coalesced when
   a tool switches schemes repeatedly (for example on idle); the banner always shows the
   current state.
5. **Crash and restart.** Journal the intent before each write (§2). At core start, once it
   holds the eligible console and the machine gate (§4, item 6) and before any new policy work,
   reset the owned settings with unresolved claims in the PowerTamer scheme to base values. A
   crash without an eligible core restart leaves the last written values active until the next
   eligible start. This residual risk is documented.
6. **Machine scope.** The active scheme is machine-wide. One PowerTamer instance drives it at a
   time under the machine gate (§4), and the console session decides.
7. **Modules.** Each module owns a disjoint set of settings. Tiers write caps such as maximum
   processor state. A later cores module that manages cores itself sets those Windows caps back
   to 100 % in the scheme while it is active; voltage management follows the same rule.
8. **Uninstall.** If the PowerTamer scheme is active, switch to the recorded prior scheme (or a
   built-in Windows scheme if that one was deleted) and verify the switch; if another scheme is
   already active, leave it. Delete the PowerTamer scheme only once it is verified inactive;
   otherwise report incomplete recovery.

## Rejected

- A universal reset to a default value. Exact settings, monitor wake and cooling handback have
  different restore targets and evidence requirements.
- Replaying a saved profile or timed-out request. Current authority and the actual native
  outcome determine the next action.
- Using a time limit or per-user mutex as machine-wide exclusion, or a restart journal as
  the fan watchdog. Each leaves a window for conflicting or late writes.
- Writing managed settings into the user's own schemes. Restore becomes conditional per setting,
  and PowerTamer's writes cannot be told apart from the user's edits.
- Profiles that select an existing Windows scheme. Selecting an unmanaged scheme means that
  PowerTamer yields (§7).

## Consequences

Acceptance settles the shared contract before non-monitor persistent write code lands. Each
adapter still needs its own evidence and authorization, including ADR 0007 for elevated
operations and ADR 0015 for cooling. Pure engines, read-only inventory, telemetry, profile
preview and mock UI can proceed while adapters are absent or unqualified.

### Alignment with other ADRs and the spec

- **ADR 0004 §§3, 8–9.** Point to required/optional activation and compensation. Keep transient
  rollback, effective power mode observation and bounded shutdown. Show fallback intent while
  recovery is outstanding and link the independent fan path.
- **ADRs 0005 and 0012.** ADR 0016 supplies the Deferred contract. Scope the original phases,
  per-user gate, restore-to-On and connector exception to monitors. Keep schema 1 and the
  monitor fixtures. Link offline recovery and uninstall to the extended outcomes.
- **ADR 0006 §§1–5 and #46.** Extend phase mapping, scoped reads, action eligibility, status and
  mock fixtures. Scope sole journal authority to its original monitor context. Use operation
  correlation and redacted diagnostic codes. #52 keeps its existing monitor-specific actions.
- **ADR 0007 §§3, 5–6.** Bind typed operations and protected records to resource and group
  outcomes, including offline recovery status and machine exclusion. Retain its privately
  authorized recovery-only fan role and protected maintenance boundary.
- **ADR 0008 §§4–7.** Link per-instance exact restore, independent process-policy lifetime and
  Lasso handoff to the journal and group contract. Its selector and adapter rules govern.
- **ADR 0009 §3.** Use ADR 0007's protected copy of the same executable in place of separate
  helper packaging. Extend drain, schema ceilings and readiness/rollback checks to both stores.
- **ADRs 0003 and 0010.** Add catalog coverage for interactive uninstall and recovery status.
  Keep offline CLI output language-neutral.
- **ADR 0013 §§1–2, 5 and ADR 0011 privacy.** Use shared fresh observations under demand.
  Persist only minimum local recovery evidence in the journal and redact exports. Recovery and
  fan handback have their own lifetimes and deadlines.
- **ADR 0014 §§3–5 and ADR 0015 §§3, 5–6.** Link pinned provenance, required/optional commits
  and compensation to this contract. Specify fan owner and configuration evidence, qualified
  mode handback and positive fencing. Preserve the delegated safety and failure boundary.
- **Spec.** Principle 1, the CPU drowsy profile and Process Lasso coexistence now describe the
  PowerTamer scheme (§7). Align principles 2, 8 and 9, Architecture, Tiers and module lifecycle
  descriptions with scope, privilege, exact restore and the cooling exception. Use ADR 0007's
  role terminology.

## Claims to verify

- **Power schemes and overlays (#13, #21, #22).** Verify access, scope, exact AC/DC round trips
  and effective application for `PowerGetActiveScheme`, `PowerSetActiveScheme`,
  `PowerReadACValueIndex` / `PowerReadDCValueIndex` and `PowerWriteACValueIndex` /
  `PowerWriteDCValueIndex`.
  Check whether changes require reactivation, can avoid switching the active scheme, and what
  read-back proves. Test deletion, policy locks, external scheme/value changes, AC/DC and
  `PoHot`, effective overlay and Energy Saver notifications, and coexistence with plan owners.
  Qualify configured overlay query, set and restore separately before enabling overlay writes.
- **PowerTamer scheme (§7).** Verify whether a standard user can duplicate, write, activate and
  delete the scheme, or whether these operations need ADR 0007. Check whether a written value
  applies without reactivation and whether hidden settings (processor energy performance
  preference, core parking) are reachable. On Modern Standby systems, check OEMs that hide or
  ignore custom schemes and the precedence of the Windows 11 power mode overlay. Check whether the
  actor of an external switch can be attributed. Verify that PowerTamer recognizes its own
  switches from the active-scheme GUID, without hiding a concurrent external switch.
- **Process identity and policy (#40, #48, #68).** Verify handle rights, creation time and live
  owner/session/image, handle signaling on exit, PID reuse, reboot and Fast Startup identity.
  Round-trip priority, memory priority, all EcoQoS states, CPU Sets and supported affinity,
  including topology and group changes. Qualify start/exit coverage and Lasso drift and handoff.
- **Windows lifecycle and exclusion (#13, #36, #47, #56).** Verify WTS visibility across accounts
  and session types, ACLs, contention, abandoned gates, durable claim discovery and delayed
  native completion after owner loss. Test suspend/resume, cancelled/forced session end, logoff,
  and Fast Startup and measure the whole cleanup path. Verify file flush, atomic replacement
  and migration on Windows under restart, interrupted write and sharing violation.
- **Helper and update (#24, #47, #57, #56).** Verify task role and protected store access,
  independent recovery, stale and mismatched versions, lost replies, compatibility across
  both swaps and `.prev`, and recovery when the helper is stopped or unavailable.
- **Fan and device backends (#119, #122–#126, #23, #43).** Verify instance identity and owner
  detection, exact device setting round trips, Fan Control switch/loaded state, atomic file
  publish, change notifications and external edits. For native fans measure automatic-mode
  read-back, suspend, warm reboot and driver I/O drain. #125 proves independent handback
  without the old writer's memory, including death and stall within the qualified deadline.
- **Composition and status (#59, #46).** Verify deterministic grouping, pinned provenance,
  stale previews, cross-writer outcomes, recovery-only and unverified projections and fixture
  parity. #52 exercises monitor statuses and actions through the mock without native writes.

## Owner decisions

- 2026-12-05, #132. The PowerTamer power scheme (§7).
- 2026-12-05, #132. First machine-wide write scope: ship only target scopes that pass the
  cross-account gate and durable-claim tests on a stock install (§4). Other machine writes stay
  read-only; ordinary reads need no resident service or elevation.
- 2026-12-05, #132. First Windows power adapter: the PowerTamer scheme (§7). In-place AC/DC edits
  apply to that scheme only. Writable overlays still need independent effective read-back and
  rollback tests.
- 2026-12-05, #132. Uninstall with unresolved recovery: keep the minimum local recovery store by
  default, with redacted export or permitted discard only by explicit choice, and never remove a
  component needed for unresolved manual fan handback (§4).
