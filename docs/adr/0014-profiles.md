# ADR 0014: Composable profiles and trigger precedence

- Status: accepted
- Date: 2026-12-05
- Builds on: [ADR 0004](0004-tier-state-machine.md), [ADR 0005](0005-mutation-journal.md),
  [ADR 0006](0006-contracts-protocol-mock.md), [ADR 0008](0008-process-rules.md) and
  [ADR 0013](0013-collection-layer.md)
- Issues: #59 (this ADR), #38 (storage and lifecycle), #46 (contracts), #78 (journal extension);
  coordinates with #13, #36, #43, #44, #45 and #48

## Context

The owner wants to tune one thing at a time and reuse the result. The same CPU undervolt profile
can be referenced by several power meta-profiles, and a meta-profile can include another
meta-profile. The owner's decision in #59 puts acyclic nesting in the first resolver. Hardware
validation and ownership remain with the module. The first slice can run headless and use mock
adapters while hardware backends are still unavailable.

*Extended on 2026-12-05 by [ADR 0015](0015-fans.md) (§1, Alignment): registers the `fans` module
profile type under ADR 0014 §§1–5 (with fan-specific merge, group, and cooling-safety rules),
preserving independent hardware-baseline authority.*

## Decision

### 1. Profiles, references and module registration

- A **module profile** is a named, typed partial configuration. It has an opaque stable ID, an
  immutable monotonic revision within that ID, a module type key and a payload schema version.
  Editing creates a new revision. A name change leaves the ID intact. One profile can be used
  directly or referenced by any number of composites.
- A **meta-profile** has its own ID, revision and schema version. Each edge pins a child ID and
  exact revision and is required or optional. Bindings and live activations also pin revisions.
  Moving a pin is an explicit edit. Check the graph on save and before resolution on load, with
  bounded depth and size. Track the current traversal path by `(ID, revision)` to detect cycles
  and memoize completed nodes. Reject cycles even through optional edges. In a shared graph,
  deduplicate a referenced revision's contribution, keep all provenance paths, and treat a
  contribution as required if any path from the root to it is all required. A missing or unusable
  required child invalidates its parent. An optional edge to an unusable child skips that branch
  with a reason. Compute requiredness over the branches that remain.
- A **template** is a versioned seed for creating a new, inactive profile with a new ID. Any
  references copied from it remain pinned. Changing a template affects future instances only.
  The first slice needs the creation contract. Template catalogs and a full editor can follow.
- A module registers its type, supported schemas and migrations, typed settings and resource
  selectors, owning policy layer, and pure validation and composition rules. It declares which
  settings are eligible for transient activation and which fields require validation and apply
  as a group. Only one module owns a given resource setting. The adapter provides live capability,
  ownership and read-back. Adding a module such as fan control requires a registration and its own
  adapter and safety rules. The resolver dispatches through the same contract.

Use ADR 0006's partial-setting semantics. Omission and `inherit` contribute no value. An edit
using `inherit` removes the explicit field in the new revision. `override` supplies a typed value
validated by its module, including an explicit Left to Windows value where ADR 0008 defines it.
`release` drops the addressed runtime claim and re-resolves eligible inputs. The first profile
action releases the whole manual selection while preserving saved revisions. Undoing an owned
write follows the adapter's restore contract.

### 2. Triggers and precedence

Store trigger bindings separately from profiles. Start with at most one optional binding for each
of `Active`, `Away` and `Drowsy`, and one live manual selection per core session. The user can
select a module profile or a meta-profile for either kind of binding. Profile activation and
automatic bindings start off. Saving a profile or binding grants no module enablement, per-device
consent or write authority. With profile activation off, existing independent module policy and
ADR 0004's tier behavior continue under their own controls.

Keep ADR 0008's three ownership layers. Tier bindings and the manual profile action contribute
only reversible `tier_policy` settings. References to `hardware_baseline` or `per_process_policy`
in those selections check that the exact revision is already active and eligible. Apply the edge's
required or optional rule to a failed prerequisite. Hardware baseline activation and persistent
process-rule selection use their own explicit module operations. Hardware baselines have explicit
test, apply and restore steps. Validation binds the exact revision and target to current hardware
and firmware conditions.
Tier changes leave both independent layers in place. A transient ceiling is possible within a
validated hardware envelope only if the adapter can change and remove it without rewriting the
baseline. Saved process intent stays independent of tiers, including when there is no live match.

1. **Apply the control and safety gates first.** ADR 0004 owns the effective tier and debug
   override. Ordinary profile activation leaves that state machine alone. Each candidate must
   satisfy the effective tier's permitted intent, reachability, fresh evidence and applicable
   module guards. Normal-performance fallback excludes low-load restrictions. `Passive / Yielded`
   and other ownership yields fence affected writes. A live lease yields display at every tier
   and ordinarily keeps full compute. The existing forced-Drowsy debug exception applies to the
   Drowsy binding, with its warning and other guards. While the debug override is active,
   suspend the manual profile's contributions. Keep the selection visible and re-evaluate it
   when debug mode ends. Honor the debug display hold and the post-lease display handoff.
2. **Rank eligible candidates per resource setting within `tier_policy`.** The manual selection
   is highest. In `Active` or `Away`, the matching tier binding supplies unclaimed settings. In
   `Drowsy`, use the Drowsy binding first and inherit still-eligible settings from Away. For
   unclaimed settings use the module's ordinary policy or underlying Windows state under the
   same gates. Report shadowed fields and expected masks such as a display handoff or a
   Drowsy-only field in Away, even for required inputs. Requiredness governs activation failures
   such as missing capability or lost ownership.
3. **Keep the manual selection across ordinary tier transitions.** Recompute on every transition.
   An ineligible field is suspended and its former claim withdrawn. It can contribute again in
   an eligible tier. For example, leaving Drowsy removes a manual Drowsy-only cap and re-evaluates
   the rest of the profile. On release, recompute from the current tier. The selection ends on
   replacement, explicit release, tier Pause or Disable, profile feature disable, safe start,
   suspend, quit, session end or
   core restart. The first slice uses no timer or disk persistence for manual selection.
   The debug override's separate release and 30-minute TTL continue to follow ADR 0004.

Future schedules and app conditions can supply pinned selections through the same trigger
boundary. Their priority and overlap and expiry rules require a later decision. Existing
per-app rule matching and keep-awake scheduling (#76) retain their own lifecycle. Profile
selection is event-driven using core state and observations supplied under ADR 0013. A saved
binding and a preview add no periodic demand. An enabled, active module may use its declared
demand and releases it when the work ends. Settings-window lifetime is independent of activation.

### 3. Resolution and preview

The pure resolver takes a snapshot of pinned revisions, active selections, control and evidence,
module descriptors, capability and ownership. It emits the same plan and reasons for the same
inputs regardless of ordering. Expand and validate each root, omitting unusable optional branches.
Within a trigger's rank, equal requests collapse and keep all contributors. For compatible
requests, use only the field's declared order-independent merge. For example, two eligible
ceilings for the same quantity may take the tighter ceiling. Competing affinity masks require
agreement unless a module defines another supported rule. Voltage curves are validated as a
baseline group. A transient trigger may check the active curve revision as a prerequisite.

Unresolved disagreement among required contributions rejects that root. When optional requests
conflict with a required result, keep the required result and skip the conflicting optional
requests. If only optional requests disagree and the module has no merge rule, skip those
requests for that setting. Revalidate the composed target, including cross-field constraints and
the current hardware envelope, before planning writes. If a composed group is invalid, exclude
its optional contributors for this plan and resolve again. If the group is still invalid, reject
the highest-ranked root that supplied a value involved in the failed constraint and recompute.
For a rejected Drowsy root, use ADR 0004's safe fallback and evaluate Away. Report each rejection
and skip. A single resource has one final target and one writer. A saved list's order does not
break ties.

Dry run uses this same plan without mutations. Show each selected root and revision, the
constituents, underlying value when known, proposed effective value and diff, and the reasons for
overrides, conflicts, skips and required failures. In `desired_settings`, use `profile_id` for
the selecting root, `source_profile_id` and `source_revision` for the leaf supplying the value,
and `policy_layer` for its owning layer. Add the root revision, trigger and paths to the
provenance details, with all contributors for equal or merged values. For a joint result with
no single supplying leaf, leave the singular source fields empty and show the contributing
sources. Keep `conflict_or_skip_reason` and detailed diagnostics language-neutral. Keep observed
context, effective tier/control, desired intent and verified application separately observable.

### 4. Application, failure and recovery

- Before manual activation or binding enablement, preview the pinned selection and validate the
  current plan in the core. For an automatic transition, run the same preflight before writes.
  Recheck plan and observation generations at activation and authority immediately before each
  mutation. A missing prerequisite, unavailable module or resource, denied authority or conflict
  follows the required/optional rule. On rejected manual replacement, keep the prior selection
  where eligible. When a selected root loses a required input, withdraw its activation, show the
  blocking reason and re-evaluate on relevant evidence changes. Optional failures show a degraded
  activation. Expected tier/control masks follow section 2.
- Apply only the authorized semantic diff. A matching live value needs no write or new claim.
  Keep any existing claim while it is still authorized and owned. Each adapter
  checks live resource identity, capability, enablement, consent and ownership. Machine-wide
  writes require a single interactive session and current machine authority. Session-scoped
  work uses its own authorization. Yield to a known or uncertain competing owner. A privileged
  write requires the already authorized optional helper (#47). A profile cannot request
  elevation, start a disabled module or write an unvalidated hardware baseline.
- Use ADR 0005's durable intent, serialized resource writes, read-back and outcome recording.
  Use its existing monitor contract and [ADR 0012](0012-connector-scoped-monitor-recovery.md)
  for owned monitor recovery. OS-managed requests such as keep-awake use their handle lifecycle.
  Before any new persistent resource or multi-resource transaction
  is implemented, #78 must define its journal, arbitration and exact-value recovery contract.
- Group required changes in the affected activation, including coupled settings declared by the
  adapter. On required apply failure, roll back the changes made by that activation in reverse
  application order under the journal. Optional groups are isolated. Roll back the failed
  optional group and keep unrelated successful work. Reconcile to the latest still-authorized
  target, or conditionally restore the exact prior value for an owned non-monitor setting when
  releasing the final claim. Preserve the original recovery evidence across owned updates.
  Required Drowsy apply failure follows ADR 0004's normal-performance fallback and breaker.
  A failed rollback remains unresolved and visible. Block conflicting work until reconciled.
- Cancel stale queued applies when context changes. Record in-flight outcomes and reconcile
  them to the latest authorized generation. On startup, recover outstanding owned mutations
  before new conflicting applies, even with profiles disabled. The durable journal governs
  recovery independently of saved profiles. Recheck identity and ownership, preserve unresolved
  evidence and never replay a saved activation as recovery. Use bounded shutdown and resume
  reconciliation under ADRs 0004 and 0005. Report pending, applied, verified, yielded, failed
  and unresolved states using the #46 contract.

### 5. Storage and first slice

#38 owns the local settings store, atomic writes, schema migrations and enablement. Keep profile
revisions, module schema versions and separate trigger bindings in that store. Keep the mutation
journal and diagnostics separate. Preserve pinned revisions including those used by saved inactive
composites. Block deletion while a saved reference, binding or live selection pins the revision.
Missing or deleted revisions encountered on load are explicit missing references, with the same
required and optional rules as resolution. Migrate schema versions transactionally and preserve
IDs, pins and meaning. A change in meaning creates a new inactive revision for review. Retain
unknown types/versions as inert data. When settings cannot be read safely, report the fault and
keep profile activation off while leaving the independent recovery path available. Any existing
standalone module settings or tier defaults keep their behavior through migration. Moving them
into profile bindings requires an explicit edit.

Deliver the registry, pinned graph with nesting, resolver, dry run, minimal create/revise and
bind/activate/release operations, and real/mock contract fixtures first. Follow-ups under #59
cover the full editor and template catalog, schedule and app trigger policy, and import/export
with identity, revision and redaction rules. Integrate persistent writes after #78 and hardware
baselines after #43 and the relevant backend ADRs. Automated baseline switching needs its own
decision and safety evidence.

## Rejected

- **Whole-trigger or whole-module replacement.** Selecting a partial profile would suppress
  unrelated settings, including useful fields in the same module.
- **Tier bindings always win.** The next automatic selection could hide an explicit eligible
  manual choice. Unconditional manual priority also fails because it could prolong a Drowsy
  cap or interfere with a live stream's display handoff.
- **End every manual selection on a tier transition.** Ordinary presence or idle changes could
  silently drop the user's intent. A mandatory timeout adds expiry to every activation, and a
  persisted selection would reactivate a transient choice at startup.
- **Order-based ties or references to the latest revision.** Reordering or editing a shared
  profile would change an existing activation without an explicit selection.

## Consequences

- A shared profile can evolve while existing composites keep their pinned behavior. Each
  consuming module must define typed composition, validation and recovery before offering writes.
- Ship only supported adapters and report why other settings are unavailable. #38 and #46 can
  stabilize the contract before all hardware modules exist. Merge this decision separately from
  dependent implementation.

### Alignment with other ADRs

- **ADR 0004, sections 1 and 3.** Spell out the Active/Away/Drowsy binding stack, the independent
  manual selection and the safety gates. Update transition/fallback, anti-flapping, startup,
  suspend and shutdown wording for required versus optional application and manual clearing.
  **Sections 7–8:** distinguish the two manual actions and release paths, add profile suppression
  during debug and carry required/optional activation groups and generation invalidation into #78.
  **Section 9:** include manual profile claims in resume reconciliation.
- **ADR 0005, sections 1–2.** #78 must extend write guards, scope arbitration and durable intent
  to exact-value resources, layers and transaction membership. **Sections 3–6:** cover rollback,
  dead-session/startup recovery, bounded lifecycle cleanup, stale work, offline recovery and
  uninstall for those resources. **Section 7, failure-injection matrix, alignment and Deferred:**
  add per-adapter verification and partial-failure states and fixtures. Preserve the monitor
  rules and ADR 0012's restore-only exception.
- **ADR 0006, section 1.** Activate the `profiles` contract, replace the temporary `baseline`
  patch target with explicit pinned-revision edits, define preview, activation and release actions,
  extend `desired_settings` for multiple contributors, and map required, optional, masked and
  unresolved outcomes. **Section 4:** add trigger and
  activation correlation with language-neutral reasons and redaction. **Section 5:** add shared
  mock/real fixtures for resolution, lifecycle and #78 state mapping.
- **ADR 0008, sections 5–6.** Link process selection and restore to the pinned lifecycle and #78.
  Defer generic graph, trigger and provenance rules to this ADR, keeping process selectors,
  matching, Left to Windows and policy-layer ownership in ADR 0008.
- **ADR 0013, sections 1–2.** Mention effective tier, control and capability invalidation as
  inputs for profile reevaluation and clarify that profile selection and preview add no periodic
  demand. **Section 3 and Alignment:** tie process collection demand to independently active
  process policy. Address source demand and privacy for future app triggers in their own decision.

## Claims to verify

- Exercise partial settings, shared nested revisions, changed pins, missing or deleted nodes,
  cycles, unsupported schemas, optional branches and permutations of sibling order. Use equal,
  mergeable and conflicting settings, including coupled settings and multi-source provenance.
- Exercise manual activate/replace/release across all tiers, Pause/Disable, debug override,
  lease overlap and release, passive yield, stale evidence, suspend and restart. Verify tier
  changes leave baseline and process-policy intent untouched, including with the window closed.
- Inject required and optional failures, ownership changes, late completions and crash points
  across write, journal commit and rollback. Verify startup and migration with unresolved
  journal records. Compare dry run with the same preflight snapshot in real and mock contracts.

## Owner decisions

The owner settled the four precedence questions on 2026-12-05, following the ChatGPT review of
#118. Each keeps the rule in section 2:

- **Tier changes.** Eligible manual fields keep winning across ordinary tier transitions and are
  re-evaluated on each one (section 2, rule 3). Tier bindings do not override eligible manual
  fields, and a tier change does not end the selection.
- **Scope.** Manual priority covers only the overlapping eligible settings of the selection, not
  the whole module or tier selection (section 2, rule 2).
- **End of a manual selection.** Explicit release, replacement and the lifecycle events of
  section 2, rule 3. No timeout in the first slice; an optional timeout may be proposed later.
- **Debug tier override.** It suspends manual contributions, keeps the selection visible and
  recomputes when the override ends (section 2, rule 1). Profile selection stays distinct from
  forcing a tier.

Safety, ownership, lease and normal-performance fallback gates always come first. Composition
never acquires or transfers write authority: a reference to a hardware baseline or a persistent
rule set only checks that its exact revision is already active (section 2).
