# ADR 0008: Persistent process rules and policy layers

- Status: accepted
- Date: 2026-12-05
- Supersedes: the Process Lasso non-goal and the process-policy coexistence bullet in
  [the spec](../spec.md)
- Builds on: [ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md),
  [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0013](0013-collection-layer.md)
- Issues: #48 (this ADR), #40 (parent), #22, #36, #43, #47 (planned ADR 0007), #59, #68, #78, #112

## Context

Task Manager exposes priority, affinity and efficiency mode for a running process. PowerTamer
saves the user's intent per executable and applies it to new instances through Windows. The
process-rule module, individual rules, elevated scope, migration and hardware tuning are off by
default. A saved or imported profile does not enable a module. Windows continues to schedule work.

## Decision

### 1. Rules and matching

- A rule carries a stable ID, an enabled flag, one executable selector and optional typed
  settings. Prefer the full absolute image path. A user can explicitly save an exact executable
  basename as a broader rule. Resolve one rule per instance: a matching path takes precedence
  over a basename, including for fields the path rule leaves to Windows. Require a verified
  image path even for basename matching so missing path evidence cannot bypass a path rule.
  Compare paths with verified Windows path semantics and reject unresolved aliases or ambiguous
  matches. A saved path describes a location and can match a later version installed there.
- Preview matches and scope before saving. Show which running instances match, which fields the
  rule would manage and why coverage is incomplete when applicable. A basename can match future
  executables in other directories. Permit basename rules only in the unelevated core's own scope.
  A basename rule exists only by explicit choice after that preview: PowerTamer never widens a
  path rule to a basename or proposes one as a silent fallback. An imported or profile-supplied
  basename rule stays inactive until the user has seen this preview and chosen it.
  Exclude wildcards, command lines, parent relationships, service names, signer, package and
  catalog categories as selectors. #68 can enrich the catalog and inform warnings on demand.
  Category overrides never relax critical or protected-process guards.
- Each field can be **Left to Windows**. An unset resolved field has the same effect. Changing
  a managed field to this state releases its claim and conditionally restores the captured prior
  value. Applies to priority, memory and I/O priority, EcoQoS and CPU placement. It sends no
  synthetic reset such as Normal priority, EcoQoS Off or an all-CPU mask. I/O priority stays
  unavailable under section 2.
- Warn before a hazardous value such as realtime priority or a rule on a Windows system process
  that Windows permits managing. Require explicit acknowledgement for the target and setting.
  Permission lasts for the session by default. Safe start skips every rule and still permits
  authorized journal recovery. Protection enforced by Windows and uncertain or conflicting
  ownership always block writes.

### 2. Windows settings and evidence

Each supported field needs a documented setter, a reliable read of the exact prior policy and
verified conditional restoration. The table distinguishes the documentation cited in the project
from work still **to verify**. Confirm minimum query and set rights separately for each candidate
field. Test `PROCESS_QUERY_LIMITED_INFORMATION`, `PROCESS_QUERY_INFORMATION` and
`PROCESS_SET_INFORMATION` as applicable, without debug privilege in the core. Compare ordinary
and elevated same-user, foreign-session, other-user and protected targets. Verify denial
reporting and require a read/apply/read/restore round trip for every supported value. An
unavailable getter, lossy restore or unsupported value leaves the field unavailable for that target.

| Setting | Documented basis available to this ADR | To verify on supported Windows 11 builds |
|---|---|---|
| Priority class | Task Manager exposes the control (#40). | Qualify `GetPriorityClass` and `SetPriorityClass`, their minimum handle rights and supported classes. Compare read-back with Task Manager and `Get-Process`. Check hazardous-class refusals and whether foreground transitions, the app or Windows change the configured class. |
| Memory priority | #40 records documented `SetProcessInformation(ProcessMemoryPriority)`. [Microsoft SetProcessInformation][set-info] | Qualify `GetProcessInformation(ProcessMemoryPriority)`, the exact range, query and set rights, and read-back and restore. Check the configured process value after new threads, memory pressure and resume. |
| I/O priority | #40 records that `SetProcessInformation` has no standalone I/O priority class and that `PROCESS_MODE_BACKGROUND_BEGIN` is limited to the calling process. [PR #67 verification][io-priority], [Microsoft SetProcessInformation][set-info] | Confirm the public information classes and whether a documented standalone query/set pair exists for another process. If one appears, verify its rights, reset behavior and restore independently before proposing support. There is no I/O priority write in this decision. |
| EcoQoS | `SetProcessInformation(ProcessPowerThrottling)` exposes `PROCESS_POWER_THROTTLING_EXECUTION_SPEED` for execution-speed QoS. Expose On, Off and Left to Windows. Priority class remains a separate field. [Microsoft SetProcessInformation][set-info] | Qualify `GetProcessInformation(ProcessPowerThrottling)` and the minimum query/set rights. Verify the control and state bits for explicit On, explicit Off and OS-managed state. Round-trip all three prior states and confirm unrelated throttling flags survive. Compare configured QoS with Task Manager where exposed and test thread overrides, changes in visibility, power source and resume. |
| CPU Sets | Microsoft documents CPU Sets as soft placement and describes topology fields. [Microsoft CPU Sets][cpu-sets], [Microsoft SYSTEM_CPU_SET_INFORMATION][cpu-set-info] | Qualify `GetSystemCpuSetInformation` and `GetProcessDefaultCpuSets`/`SetProcessDefaultCpuSets`, including minimum handle rights, an empty prior selection, restricted or allocated sets, group coverage, explicit thread selections and interaction with existing hard affinity. Check read-back and restore. |
| Hard affinity | Task Manager exposes affinity (#40). | Qualify `GetProcessAffinityMask`/`SetProcessAffinityMask` and their minimum rights, mask and group restrictions, effects on existing and new threads, and exact restoration including the original multi-group default. Compare masks and observed placement under load. |

For each available setting, test whether Windows preserves, resets or derives the value at
process exit and relaunch, core restart while the target survives, logoff, reboot and
suspend/resume where applicable. Include children of modified processes, changes made by the
target and external writers. Persistence is PowerTamer's saved intent, applied to each verified
matching instance. It does not depend on Windows retaining a value across launches, resetting it
when the core exits or notifying PowerTamer of a runtime change.

### 3. CPU placement

Choose one mode per rule. Use process-default CPU Sets by default. Their soft placement gives
Windows room to schedule, especially on hybrid CPUs. Offer hard affinity only by explicit
choice, within validated scope. Neither mode rewrites individual thread settings to force
uniformity. Show the verified process policy and report known constraints on actual placement.

- Get topology through ADR 0013. Resolve P-cores only, E-cores only, one logical processor per
  physical core and all eligible logical processors from the current topology. Offer P/E choices
  only when the performance classes can be mapped reliably. For one per core use a deterministic
  eligible sibling in each physical core. This selection leaves SMT enabled and reserves no
  siblings. Present it as a process placement preset: it never changes firmware SMT settings or
  disables a physical core, and the interface does not label it as disabling SMT. Reject empty
  or unrepresentable selections. **All** is an explicit selection in the chosen mode. **Left to
  Windows** releases the setting.
- Store preset intent rather than masks or CPU Set IDs. For a custom selection, store its
  topology-scoped group and core/thread coordinates with the topology signature. On invalidation,
  read fresh topology and resolve presets again. Flag a custom choice for review if its original
  topology or a unique approved mapping cannot be verified. Show the remapped selection before
  saving a new custom mapping. Discard queued writes from the old topology and reconcile owned
  placement using only a verifiable original state and target.
- Model logical processors as group plus processor number. Resolve CPU Set IDs afresh for every
  represented group, including machines with more than 64 logical processors. Qualify multi-group
  CPU Sets before enabling that scope. Initially limit hard affinity to targets for which a
  single-group mask and exact prior placement can both be represented, applied and restored.
  Report any wider request as unsupported. Do not truncate a wide mask, silently select group
  zero or substitute a different placement mode.

### 4. Application, coverage and privilege

- Enabled rules subscribe in the core to ADR 0013's shared start/exit source, inventory and
  on-demand topology only as needed. Apply eligible fields once from a verified start or bounded
  reconciliation. #40/#68 qualify the process event backend against a controlled launch trace
  and set its latency, loss, backlog, retry and cost bounds with #37 before enabling it. There
  is no independent watcher or periodic process-list or setting scan. A backend that polls to
  synthesize starts is ineligible. A scope whose event coverage fails qualification stays
  unavailable and is reported as unsupported, with no polling fallback.
- The read-only process inventory and shared telemetry can ship before these write gates pass.
  Showing a process grants no permission to apply rules to it.
- Reconcile on activation (including startup and rule/profile changes), resume, detected loss or
  overflow and explicit refresh. Use ADR 0013's snapshot merged with events arriving during it.
  Topology invalidation rechecks placement only. Limit work per trigger and allow finite,
  coalesced retries for transient reads. Revalidate the setting before another authorized write
  or restore. A measured startup race can justify one bounded follow-up read per affected
  instance. On drift, report and yield the setting for that instance, cancel queued writes and
  require explicit re-arm with fresh ownership checks. No automatic fight with the app, Windows or
  another tool. Undetected drift between these reads is possible.
- Accept that a process may exit before validation and that starts inside a detected gap can be
  missed. Surface incomplete coverage and withhold new writes for affected targets until fresh
  evidence is available. During an active outage, stop automatic application for its affected
  scope. A reconciled inventory can qualify surviving instances once the source is healthy.
  Preserve the distinction between a repaired current snapshot and missed historical starts.
  Without a qualifying source, automatic rules for that scope are unavailable. The catalog
  still has ADR 0013's on-demand snapshot.
- The unelevated core acts only on verified same-user, non-elevated targets in its own session,
  with the minimum rights for the setting. Elevated, other-user and foreign-session targets
  can be considered only through the optional helper under planned ADR 0007 (#47) and separate
  explicit opt-in. Allow automatic rules for such targets only if the shared source already
  qualifies for that scope and the helper can independently authorize and validate the target
  under ADR 0007. Defer scopes with insufficient coverage. This ADR adds no helper-backed event
  provider. Surface a denied or unavailable privileged path as access denied with its reason.
  Report a known protected target as unsupported. Access denial alone does not identify protection.
- Treat an event or snapshot entry as a candidate. Open a process handle and verify PID and
  creation identity, live image path, owner, session, elevation and safety eligibility before
  applying. Recheck the same target, current generation, ownership and authority immediately
  before dispatch, then read back through the verified handle. Recovery after a core restart
  needs equivalent instance proof, including evidence that the record can apply to the current
  boot. Exit or PID reuse invalidates queued work and cannot authorize a write to a replacement.
  Verify `QueryFullProcessImageNameW`, `GetProcessTimes` creation identity, session and token queries
  and protection detection with the required access on actual targets. [ADR 0006, section 2][pipe]
- Request the verified image path and only the instance, scope and safety data needed for these
  checks. Keep observed executable paths and details in transient core memory. Persist only
  explicitly saved selectors and the minimum recovery evidence required by section 5. Expose path
  previews only in scoped local reads. Keep raw process data out of generic telemetry, logs and
  diagnostic exports. Dropping the last rule demand stops its collection work. Owned recovery
  retains its independent, bounded authorization path.

### 5. Ownership and restore

Process-write code must wait for the accepted #78 extension to ADR 0005's write-ahead contract.
The process resource is one setting on one verified process instance.
Serialize its writes and recovery across any authorized sessions or actors. Confirm ownership
and read the exact prior value. If the live setting already equals the desired setting on first
apply, report the match without claiming it. Otherwise durably record instance identity, owning
module and layer, original and intended values, and the transaction and generation. Recheck the
current value and authorization before writing. Verify read-back and persist the outcome, keeping
the original value through later owned updates. Record late outcomes and reconcile the newest
authorized generation. Block conflicting work while a call or outcome is unresolved. Use no
basename or path-only recovery.

On rule or module disable, profile removal, safe start, quit or session end, stop new applies and
restore eligible owned values within the lifecycle budget. Reconcile outstanding recovery before
new conflicting writes at startup. Restore the exact prior value only when the same live instance,
current authority, reliable ownership and a fresh match to the last verified applied value all
hold. Equality is necessary and cannot establish who wrote the value. A changed value or a known
competing owner yields the setting. An interrupted intent with uncertain causation, failed read,
missing access or unverified restore stays visible and unresolved. Retire an entry without
writing once evidence establishes the original value is back or the exact instance is gone.
Report bounded and offline recovery through #78/#36 with the same guards. Privileged recovery
uses the authority defined by planned ADR 0007. This ADR defines no helper protocol or trust
mechanism.

### 6. Policy layers and profiles

*Amended on 2026-12-05 by [ADR 0014](0014-profiles.md) (Alignment) and
[ADR 0015](0015-fans.md) (Alignment): generic profile graph, pinned revisions, trigger precedence,
resolution, dry-run, and lifecycle rules in this section are governed by
[ADR 0014](0014-profiles.md) (§§1–5), and [ADR 0015](0015-fans.md) adds `fans` targets to reversible
`tier_policy`. Process selectors, path/basename matching, `Left to Windows`, and policy-layer
ownership remain governed by ADR 0008; persistent process writes await `#78`.*

Resolve each resource and setting within its owning layer.

1. **Hardware baseline (`hardware_baseline`, #43).** A validated CPU or GPU hardware
   configuration with its own activation and recovery. Changes require explicit test, apply
   and restore. Boot apply is unavailable until the baseline is proven stable and the user opts
   in. Vendor backends require their own capability evidence (#41/#42).
2. **Persistent process policy (`per_process_policy`).** The selected per-app rules, independent
   of tier changes and tier Pause. Module disable and safe start still release or suppress them.
   App-triggered keep-awake or plan policy, if supported, belongs to the module that owns it.
3. **Transient tier policy (`tier_policy`).** Reversible overlays eligible under ADR 0004.
   Remove only the overlay on tier exit, returning the setting to its still-authorized
   underlying state. A module may define a temporary limit within a validated hardware
   envelope if the adapter can apply and remove it without rewriting the baseline. A tier
   transition cannot change a voltage curve, reapply the baseline or alter process-rule intent.
   An unresolved overlap yields. A resource has one writer and one composed target.

A module profile is a reusable named, versioned, typed partial configuration. A process profile
holds a set of rules. A meta-profile references independent profiles by stable IDs and explicit
revisions. It may nest other meta-profiles in an acyclic graph, reuse one validated undervolt in
several composites and reference an already active validated baseline as a read-only prerequisite.
Templates create new profile instances. Editing a referenced profile creates a revision that the
user can select explicitly. Tier, manual activation and future schedules are trigger bindings.
Tier bindings select the transient part and check prerequisites. Independent lifecycle
operations activate hardware baselines or process rules.

Resolve a dry run before activation. Omitted fields and `inherit` defer to applicable inputs.
`override` supplies a checked typed value, including explicit Left to Windows when the rule must
leave a field unmanaged despite an inherited value. `release` drops an active claim as in ADR 0006.
Compose by module, selector/resource and field. Identical requests collapse. A typed field may have a
documented composition rule or an explicit choice of winning source. Unresolved same-field
disagreements are conflicts, independent of traversal or list order. Require valid references,
reject cycles, show missing/deleted revisions and report skips with provenance. A missing required
reference, capability or ownership vetoes activation. Skip unsupported or conflicting optional
items with their reasons. On a required apply failure, roll back the affected activation in
reverse order through #78, using the same ownership checks and retaining unresolved recovery.
Optional failures are isolated. A saved process rule can be active with no live match.

Keep ADR 0004's observed context and effective tier distinct from desired and verified applied
settings. For each setting show **desired** (including source profile/revision and layer),
**applied** (read-back and freshness), **owned** (including yielded or unresolved recovery) and
**unsupported** or other unavailability reasons. A matching value without a journal claim can
be applied without being owned. Use ADR 0006's language-neutral states and core-authorized actions.

### 7. Process Lasso coexistence and migration

Coexist by default. Check current effective ownership through #22 and the journal extension,
including governor/service state, startup configuration and applicable registry-enforced policy.
Use a selective export only as an import source. Yield overlapping settings when Lasso or another
tool owns them, or when ownership is unknown. Preserve the spec's plan-switching guards.

1. **Dry run.** Read the documented selective JSON export for a verified supported version.
   Classify compatible, partial, unsupported and conflicting rules per field. Explain selector
   and topology mappings and require explicit approval of any remap. Compare against live
   policies and list what takeover would lose, including INI-only and registry-enforced
   settings and dynamic engines. Report unknowns explicitly. Keep the source intact. The user
   may save reviewed rules inactive and continue coexisting. Imported commands are never run.
2. **Prepare.** Require explicit transfer consent and acknowledgement of known material losses.
   If ownership or the scope of losses cannot be established, leave takeover unavailable.
   Back up and verify recovery of Lasso configuration, startup and service state, and any
   affected policy before changing anything. Keep a durable transition record and the prior
   PowerTamer activation state. Use only validated version-specific handoff operations.
3. **Transfer.** Suspend PowerTamer's process-rule writes and drain or reconcile in-flight work.
   With consent, stop the Lasso governor and prevent it from restarting during PowerTamer
   ownership, including service/task startup. Verify that no competing owner or enforcement
   remains. Establish clean prior values for live targets, or ask the user to restart affected
   apps before managing them. Only then activate the reviewed PowerTamer rules. No uninstall.
4. **Rollback or handback.** Fence new PowerTamer writes, drain in-flight work and restore
   affected owned settings before restoring Lasso's backed-up configuration and startup/service
   state. Verify each handoff before enabling its receiving engine. A partial failure or crash
   resumes from durable state with new writes blocked until ownership is clear. If cleanup
   cannot finish, keep the receiving engine disabled and report what remains. Restore the prior
   PowerTamer configuration on rollback, with active writes still subject to coexistence checks.
   Module disable offers handback and never starts Lasso by itself. PowerTamer never enables
   both engines for the transferred scope. If external action restarts a competing writer,
   yield immediately on detection and require a fresh handoff before applying again.

Bitsum's selective export and separate startup documentation are cited in #40. The exact
formats, version coverage, effective-policy detection and reversible stop/start operations
remain **to verify**. Unsupported or ambiguous input cannot activate a rule or a takeover.
[Bitsum JSON reference][lasso-json], [release notes][lasso-release], [INI reference][lasso-ini],
[startup reference][lasso-startup].

## Rejected

- Dynamic priority or memory trimming engines, IdleSaver, a watchdog, instance limits, program
  blocking and custom scheduling. Tiers cover PowerTamer's idle behavior.
- Undocumented I/O priority writes, implicit hard affinity, per-thread enforcement and an
  independent or polling process watcher.
- Import as ownership detection, silent takeover and restore by executable name or path.
- A kernel driver. Any future driver requires its own superseding ADR.

## Consequences

- #40 and #68 share ADR 0013's measured source. Process writes wait for the accepted #78
  journal extension. Privileged scope also waits for ADR 0007 and its implementation.
- #59 defines the profile storage and activation contract with #38 and #46. Hardware-baseline
  backends remain post-MVP research and require capability and stability evidence (#43).

### Alignment with other ADRs

- **ADR 0004, sections 1, 3 and 8.** Clarify that Active and tier rollback remove the transient
  layer, with validated baselines and persistent rules under their own activation. Extend the
  shutdown reference to cover independent module cleanup. Section 8 should point at #78 for
  the extended recovery contract and required/optional rollback. The
  hidden-core EcoQoS latency check remains a tier test. ADR 0013 already lists the separate tier
  sampling wording changes, including the scope of the ETW/WMI rejection.
- **ADR 0005, sections 1–7 and Deferred.** #78 extends the monitor-only resource schema, gates,
  verification and lifecycle rules to exact process instances and prior values, authorized
  recovery, process/profile transactions, foreign-owner checks and failure tests. Keep
  monitor-specific restore targets and exceptions in their existing scope.
- **ADR 0006, sections 1–5.** Add process/profile contracts, scoped catalog and preview reads,
  process capability and coverage reasons, and the #78 resource-state mapping. Keep saved
  intent, observed policy and ownership distinct. Clarify which process faults feed section 3's
  existing badges. Update section 4's monitor-only recovery-store reference after #78, and extend
  real/mock fixtures. Exclude raw process identity from policy diagnostics. Scope section 2's
  existing pipe-peer basename allowance to pipe-peer checks. ADR 0013 already lists the
  required shared-subscription changes.
- **ADR 0013, sections 3 and 5, Alignment and Open questions.** Link here for rule coverage,
  per-instance drift and revalidation, privilege and allowed match data. Replace the planned
  rule-policy questions when this ADR is accepted. Clarify that section 5's collection persistence
  limits leave #78's minimum recovery evidence in the separate journal. The source and
  collection privacy rules still apply.

## Claims to verify

- **APIs and lifetime (#40).** Run the per-field matrix in section 2 on hybrid and symmetric
  systems. On a multi-group system and with topology-change fixtures, check full CPU Set
  coverage, thread effects, single-group affinity limits, remaps and exact rollback. Check
  whether topology invalidation signals cover every supported change and re-read topology at
  apply time where needed. Verify that rule configuration survives app and PC restart.
- **Identity and coverage (#40/#68/#37).** Compare start/exit delivery, snapshots and
  launch-to-verified-apply against controlled launches. Test short-lived processes, bursts,
  late or lost events, provider teardown, PID reuse, rename/replacement, path aliases and
  casing, and token/session transitions. Exercise denied and protected targets. Check
  provider-side polling, latency and CPU/wake-up budgets with the catalog closed, concurrently
  with tiers and at zero demand. [ADR 0013, claims to verify][collection-checks],
  [Windows measurement references][measurement].
- **Recovery and profiles (#36/#78/#59).** Inject interruptions before and after writes and
  commits, disable during a native call, race an external change with restore and test crashes,
  safe start, session end, unavailable helper, concurrent owners and PID reuse. Verify instance
  expiry across full reboot and Fast Startup. Check shared revisions, nesting, cycles, required
  rollback, optional failures and tier transitions with zero baseline writes.
- **Migration (#40/#22).** Check the vendor references and real selective exports per supported
  version against the installed effective rules. Test unknown fields, partial import, absent or
  stale export, topology mismatch, GUI/governor/service/task modes and INI or registry-only
  enforcement. On a test account with Lasso, interrupt and resume each stage, verify rollback
  and handback restore the backups, and verify that neither engine starts while the other owns
  the scope.

## Open questions

- Which launch-to-apply latency and missed-start budgets should gate each supported scope once
  #37 and #40 have measured the candidates?
- Which installed Lasso versions and governor modes should the first verified handoff support?
- Is an explicitly chosen basename rule wanted in the first release, and which topology presets
  should ship first if multi-group verification is still pending?

[set-info]: https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-setprocessinformation
[io-priority]: https://github.com/Aristotelesqc/PowerTamer/pull/67#issuecomment-7250495885
[cpu-sets]: https://learn.microsoft.com/en-us/windows/win32/procthread/cpu-sets
[cpu-set-info]: https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-system_cpu_set_information
[pipe]: 0006-contracts-protocol-mock.md#2-versioned-named-pipe-protocol--hardening-15
[collection-checks]: 0013-collection-layer.md#claims-to-verify
[measurement]: ../research/2026-12-04-windows-platform-behaviour.md#15-documented-measurement-of-an-idle-background-process-on-windows-11
[lasso-json]: https://dl.bitsum.com/apps/process-lasso/docs/reference/json-format/
[lasso-release]: https://bitsum.com/product-update/process-lasso-v15-1-selective-rule-import-export-and-copy-paste/
[lasso-ini]: https://dl.bitsum.com/apps/process-lasso/docs/reference/ini-config/
[lasso-startup]: https://bitsum.com/apps/process-lasso/docs/deployment/auto-start/
