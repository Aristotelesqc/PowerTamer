# ADR 0011: Discover and learn monitor capabilities per instance

- Status: accepted
- Date: 2026-12-03
- Builds on: [ADR 0004](0004-tier-state-machine.md) (sections 2, 3, 5 and 9),
  [ADR 0005](0005-mutation-journal.md) (accepted, minimal) and
  [ADR 0006](0006-contracts-protocol-mock.md) (sections 1, 2, 4 and 5),
  [ADR 0012](0012-connector-scoped-monitor-recovery.md) (recovery when the exact instance is missing)
- Issues: [#16], [#18], [#19], [#80]

## Context

**The example that started PowerTamer.** On the owner's DisplayPort monitor, a hot-plug loop
made Explorer, DWM and the GPU container leak memory until the PC crashed. The loop started
when Windows turned the displays off. It also started when a display configuration change made
the output go dark. Turning the monitor off before Windows did stopped the loop in the prototype.
The Monitors module exists to prevent this kind of failure and give users finer control than
Windows' global display timeout. The module is optional and off by default under
[spec principle 9](../spec.md#principles). [Guard prototype][prototype], [#16], [#18].

A solo maintainer cannot validate a table for thousands of models. Behaviour can vary with the
cable, transport, driver, dock, on-screen settings and the monitor's USB hub. A model entry
cannot distinguish a defective unit from a model trait. In one reference-PC test, software wake
failed and the owner had to press the monitor's power button. This contradicted the embedded
entry's `ddc_wake_works = Yes`. Other cycles on the same instance did wake in software. [#16], [#80].

*Extended by [ADR 0030](0030-monitor-layout-write.md#decision) (2026-12-16): adds user-confirmed,
position-only Windows desktop layout writes via `SetDisplayConfig` (`SDC_VALIDATE` then
`SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_SAVE_TO_DATABASE` without `SDC_ALLOW_CHANGES`)
serialized on the monitor gate, under strict recovery admission/dispatch priority (refusing new
edits when recovery is pending/in flight, rechecking before Apply, preserving non-cancellable
in-flight native-call ownership, and gating enablement on hardware coexistence qualification).*

*Partially superseded by [ADR 0031](0031-monitor-facts-and-vcp-probes.md#6-exactly-what-this-adr-replaces-in-adr-0011)
(2026-12-16, takes effect immediately on acceptance; does not wait for ADR 0011's replacement to
ship):*
- *Replaced: §1 (last bullet, second paragraph, first sentence — sources of advertised support now
  also include Windows facts from ADR 0031 §2, not as DDC/CI support, and per-code VCP probe
  results from ADR 0031 §3 as probed support); §1 (same paragraph, second sentence, reads only —
  reads of the Control-area codes named in ADR 0031 §3 are allowed as read-only `GetVCPFeatureAndVCPFeatureReply`
  support probes under separate `probe_consent`, explicit user discovery requests, and the bounds
  of ADR 0031 §§3 and 5); and §2 (storage paragraph sentence on learned observations and advertised
  support — probed support and `probe_consent` are stored in that versioned local file, keeping
  consent separate from evidence and management opt-in).*
- *Survives: §1 ban on the capabilities string (widened by ADR 0031 §1 to cover high-level calls
  such as `GetMonitorCapabilities` and user requests); `"Unknown without either source"` becomes
  `unknown` without any source; separation of advertised support, observed behaviour, consent
  (`probe_consent` and management opt-in), and write authorization; all identity, fingerprint,
  serial-supported, unit-probable, and intermediary rules; writes of `0xD6` and `0x10` exactly as
  in §4 (including the dim-only limit on `0x10` writes) and ADR 0011's conditional activation
  (`#296` tracks any new VCP writes); §2 learning rules including `0xD6` read-back (a probe is not
  a learning observation); §§3–5, storage and privacy (including exported-diagnostic redaction),
  and the Rejected section.*

*Partially superseded by [ADR 0039](0039-per-instance-monitor-management.md#decision)
(accepted 2026-12-22; takes effect when the mode slice #464 ships, and ADR 0011's own conditional
amendments to ADR 0004, ADR 0005 and ADR 0006 take effect with it):*
- *Replaced: §1, the per-model table as a source of advertised support (sources are the user's
  declarations, the Windows facts of ADR 0031 §2 not as DDC/CI support, and probed support; none
  authorizes a write); §2, for a forced mode only, the suspension of unattended hard off on a
  contradiction, the requalification it requires and the re-test cooldown after a failure; §2
  storage and privacy, the meaning of the version 1 intent file (`opted_in` true only for a Hard
  off choice) and, for a forced mode only, the block of new hard off after a failed evidence
  transaction (with the matching sentence of §4); §3, session risk acceptance (replaced by the
  persistent forced mode of ADR 0039 §3); §4, for a forced Hard off only, the current hard-off wake
  Yes, and for an explicitly enabled pre-timeout Off only, the controlled loop test and the
  verified locked-session wake event; §5, the timing of the table's removal (before the first
  official release) and the migration of the `v0.1.0` behaviour (no build migrates anything; the
  owner's installation is set up once by hand).*
- *Survives: everything else, including all identity, fingerprint, continuity and intermediary
  rules; the three-observation Yes, Unknown, No and Unreliable; learning, spacing, one unattended
  hard off per lock, 60 seconds between attempts and a new lock after restart; the guided test and
  its recovery-path, consent and outcome rules for supervised trials; the `0xD6` and dim-only
  `0x10` write limits; recovery never gated by evidence; the rest of §4 (Never timeout,
  `probable_local` wake, yields, no Off over an unowned DPMS state, DPMS upgrade retired); §5's
  rule that learned records start empty; storage, privacy and redaction; and the Rejected
  section.*

*Partially superseded by [ADR 0045](0045-display-requests-at-lock.md#decision) (accepted
2026-12-24; takes effect when the mode slice #464 ships):*
- *Replaced: §4, the yield of new Off actions to display-required and presentation inhibitors, for
  two triggers only. The pre-timeout Off at lock ignores both by default; the setting of ADR 0045 §2
  (off by default, in effect with #536) restores the yield to display requests only, never to
  presentations, on the monitors where the user turns it on. The Off sent when Windows reports its
  displays off does not check them again.*
- *Survives: that yield for every other new Off, locked or not, and everything else in §4.*

## Decision

### 1. Discover and identify each monitor

- Map Windows monitor device interfaces to physical handles. Use `EnumDisplayMonitors`,
  `GetMonitorInfoW` and `EnumDisplayDevicesW(..., EDD_GET_DEVICE_INTERFACE_NAME)`. Open handles
  with `GetNumberOfPhysicalMonitorsFromHMONITOR` and `GetPhysicalMonitorsFromHMONITOR`, and release
  them with `DestroyPhysicalMonitors`. Keep ADR 0005's requirement for unambiguous device-interface
  identity when authorizing writes. ADR 0012 defines the only restore exception (section 4).
- Discover the connection through `GetDisplayConfigBufferSizes`, `QueryDisplayConfig` and
  `DisplayConfigGetDeviceInfo`. Match the target monitor device path to the instance with
  `DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME`. Treat the monitor device interface path and
  device instance ID as opaque. [Display paths][display-paths], [target name][target-name],
  [device interface paths][interface-path], [device instance IDs][device-instance-id].
- Identify the adapter by `DISPLAYCONFIG_ADAPTER_NAME.adapterDevicePath`. The device interface
  path is reusable across system starts and must never be parsed. Use the adapter LUID only at
  runtime. It changes on reboot, driver upgrade or device disable/enable.
  [Adapter name][adapter-name], [device interface paths][interface-path], [adapter LUID][adapter-luid].
- Pair the adapter path with the logical target ID, `targetInfo.id`. It is specific to the
  adapter and documented as stable across device starts and reboots. Its stability across
  driver updates and MST or USB4 target re-creation is unknown. A physical port can expose
  multiple logical targets. Do not rely on `connectorInstance` for identity. Retain
  `outputTechnology` to distinguish DisplayPort, HDMI, internal and confirmed virtual outputs.
  If the path, target or transport is unresolved, evidence stays Unknown and cannot authorize
  a new action. [Target ID][adapter-relative-id], [logical targets][display-targets],
  [target name][target-name], [output technology][technology].
- PowerTamer never reads a monitor's DDC/CI capability string. A malformed string can trigger
  a Windows kernel crash that user mode cannot contain. [PowerToys Power Display][power-display].

  Advertised support comes only from the v0.1 model quirks table or the user and is Unknown
  without either source. Learn DDC/CI behaviour through reads and writes of VCP `0xD6`, with
  `0x10` reads and writes limited to the dim-only mode under section 4. Keep advertised support,
  observed behaviour, consent and current write authorization separate.

Build the EDID fingerprint from the manufacturer, product code, numeric serial, serial string
descriptor and manufacture week/year. Missing identity evidence is neutral. A missing or invalid
EDID cannot support a learned Yes. The absence of a contradiction does not establish that the
same unit returned. Associate the fingerprint with the connection. Hash the full EDID, including
its extension blocks, separately. A changed full hash resets all learned properties for that
instance to Unknown. This catches some replacements and firmware updates. An unchanged hash cannot
rule out an update. Record firmware as unknown unless there is a credible readout or the user
supplies a version. Record where the version came from. A known firmware, driver or relevant
on-screen setting change also resets affected evidence. The diagnostic lets the user reset
learning after changes Windows cannot see.

- **Serial-supported.** Screen out empty serials and likely placeholders, including repeating
  values such as `0x00000000` and `0x01010101`. This is a heuristic. A plausible matching serial
  supports a unit match and can still be shared by different units. Treat a duplicate of either
  plausible serial field for the same model as a collision. The same unit can report different
  identifiers on different inputs. Preserve history across ports when the evidence supports
  attribution to the same unit, and start a fresh streak on a new connection or transport before
  using a learned hard-off Yes there. Device-interface consent, ownership and pending restores
  require their own checks. Explicit reassociation in [#16] cannot transfer authorization.
  [Monitor identity across inputs][stable-monitor-id].
- **Unit-probable.** Without a plausible serial that supports a unit match, bind evidence to
  model and connection. Use it while continuity is established. Reset risky Yes results to Unknown
  after a connection change or a long or unobserved disconnect. Use 24 hours as the initial
  long-disconnect bound. A different full EDID hash resets all the evidence as above. Identical
  units swapped on a port can share a fingerprint. If continuity cannot be established, do not
  reuse risky evidence.
- **Intermediaries.** KVMs, docks, DisplayPort-to-HDMI adapters, MST hubs and EDID emulators can
  replay or substitute EDIDs. Treat path or transport mismatches, duplicate EDIDs on distinct
  live targets, and a known EDID-emulating route as signs of uncertain attribution. Check the
  display paths, PnP topology and what the user reports about intervening hardware. Cap confidence
  at unit-probable on a known intermediary route unless the physical unit can be independently
  confirmed. An ambiguous mapping cannot support an instance streak or new write. A known
  substituting or suspected stale EDID cannot authorize unattended hard off. A transparent
  intermediary may escape detection. Revalidate aged evidence and let users report a swap or
  reset learning. A returning interface by itself does not prove which panel returned.

### 2. Learn from complete cycles

Keep results per property, off mode, connection, transport and observation epoch within the
instance record. An epoch ends when a change invalidates the relevant evidence. Count at most
one observation per property in a complete off/wake cycle. For a brief disappearance, attribute
the removal and return to the cycle only if the pre-Off and post-return mappings independently
confirm the same instance and transport. A missing device may count as a bounded wake failure
if the original mapping was clear and remained attributable through the observation window.
An ambiguous return or intervening topology change that breaks attribution makes the test
incomplete.

- **Removal and settling.** Record whether and when the monitor leaves Windows' device list.
  This is a proxy for loss of Hot Plug Detect (HPD). Record when topology and available read-back
  settle after off and wake.
- **Loops when dark.** Record repeated removal and arrival after the output goes dark. Keep
  Windows display-off and display-configuration detach as separate triggers. A single removal
  and return during an intended cycle does not show a loop. A bounded observation without
  repeated arrivals and removals supports No only for the trigger and conditions tested.
- **Read-back and wake.** Use `GetVCPFeatureAndVCPFeatureReply` to see whether `0xD6` answers
  while off and which state it reports. For example, command `5` may read back as `4`. During
  an authorized restore, try `SetVCPFeature(..., 0xD6, 1)`. Count success if read-back confirms
  On or the user confirms that the picture returned after the command without another wake
  source. Record that source. A successful write or a reappearing path alone is insufficient.
- **Hub and input.** Record spontaneous re-wake, hub and peripheral availability, and physical
  power-button recovery during guided tests. Which devices the user declares on the hub is a
  separate setting. [#75], [#80].

Three consecutive usable observations that agree establish **Yes** or **No**. This is an
operational threshold. It gives no estimate of future reliability. **Unknown** means there is
too little current usable evidence. **No** means the behaviour was absent within the bounds of
three valid tests. **Unreliable** means usable results disagree after a contradiction. An
incomplete or interfered cycle neither counts nor resets a streak. External interference includes
an unrelated topology change, a lease or console handoff, an external DDC or monitor control
change, or input that wakes the display outside the step being tested. Suspend and ambiguous
identity also invalidate a cycle. Keep failures, the observation bounds, the UTC time and elapsed
monotonic durations, and distinguish core measurements from user confirmation. Only a guided
answer tied to a completed, unambiguous step may count.

For unattended cycles, require separate lock sessions and at least 60 seconds between counted
cycle starts for a given property. The same spacing applies to repeated guided trials. A
contradiction counts immediately for safety even during that interval. It makes the property
Unreliable and withdraws any dependent recommendation. Immediately suspend unattended hard
off for the instance when safety evidence is contradicted. Invalidate queued work and recheck
the authorization generation before the native write. Reconcile writes already in flight
through the journal. Authorized recovery remains available.

**Re-test and pacing.** After No or Unreliable, mark a guided re-test due after one day. Double
the delay after each unsuccessful re-test, up to 30 days. Check whether it is due on a relevant
event or when the diagnostic opens. A due re-test offers a diagnostic when the user is present
and never sends an unattended trial. A known identity or firmware change resets learning and
makes a fresh guided test available. The user may also request one from any state. Three new
matching valid observations establish the new result. Require new evidence after 30 days
without a valid supporting observation. Allow at most one unattended hard off per instance per
lock and at least 60 seconds between attempts. After restart, wait for a new lock before
resuming unattended hard off. After a failure or an interruption, also apply the re-test
cooldown to subsequent unattended hard off. A contradictory result must be requalified as well.
These initial learning limits are independent of the display timeout. Wake and recovery have
their own journal rules and never wait for this pacing.

Observe on topology and power events. Run device calls, timed follow-up checks and disk work on a
bounded worker with one-shot deadlines. Avoid periodic polling or background tests. Stop learning
and evidence writes when management is disabled.

#### Storage and privacy

Keep `monitors.json` as the version 1 intent file for opt-in and wake-at-lock. Put additional
intent fields in a separately versioned settings file. Put learned observations and advertised
support from section 1 in their own versioned local file. An evidence update cannot grant consent
or overwrite settings. An older binary still reads the original opt-ins. It ignores new files.
An unsupported evidence schema is Unknown, with the file preserved. Never interpret a missing or
unsupported setting as new consent.

The resident core that holds the per-user monitor-mutation gate is the only runtime writer.
Retain the shared `monitors.lock` lease while using the configuration. Live edits go through
authorized [#15] IPC. Serialize them and evidence updates under the mutation gate, and reload
state on writer handoff before authorizing new work. Offline CLI intent edits still take
`monitors.lock` exclusively across load, change and save. Use atomic replacement for each file.
Discard an uncommitted authorizing result after a failed save. Persist changed evidence at most
once per minute across the store, coalescing complete cycles on the worker. Apply invalidation
in memory immediately. Before using cached hard-off evidence, persist a marker that marks the
writer's run as open. Clear it only after all invalidations are durable and the writer stops.
An open marker on restart or handoff invalidates cached hard-off Yes. A failed evidence
transaction blocks new hard off. The separate ADR 0005 mutation journal remains the authority
for ownership and recovery.

Keep at most eight observations per property and mode per instance, with at most 64 instance
records and a 30-day age limit. Count interrupted observations in the same cap. Enforce limits
when loading and when saving; expired or evicted evidence cannot authorize anything. Under the
cap, keep the relevant contradictions and observation bounds alongside the current streak.

Store serials and instance or connection identifiers in evidence only as hashes with a random
install-local salt. Apply the same salt to the full EDID hash. Keep raw EDID and identifiers in
memory for matching. The private ADR 0005 journal and version 1 intent file retain the exact
interface path for recovery and consent. Never include raw device paths, serials, EDID bytes or
install-local hashes in diagnostic logs or reports. Export only the selected test, on request,
using [#60] redaction. Allow a fresh per-export token, model ID, relative timings and bounds,
command and mode, observation scope, provenance, completion status and contradictions. Omit
absolute timestamps and user-entered free text. [AGENTS.md](../../AGENTS.md#rules) permits
redacted reports and excludes raw machine logs and identifiers from the repository.

### 3. Run a guided diagnostic

The optional diagnostic on the Monitors page starts at Unknown for the new test. It shows a
step at a time, explains the current deadline and asks only about outcomes the core cannot
measure. For example, the user can say whether the picture returned or Windows Hello worked.
Show the source and limits of each result. For software wake, use wording such as “Succeeded
in the last 3 valid tests.” Show why a result became Unreliable. Put messages and accessibility
labels in English and French Fluent catalogs under [ADR 0003](0003-interface-language.md) and
[ADR 0010][adr-0010]. The CLI supports development and recovery. [#52], [#80].

Before a hard-off or input-cutting trial, require explicit consent for the mode and confirm a
usable recovery path independent of the tested screen and hub. This can be an alternate display
with working input, or a verified physical monitor control the user can reach. Explain physical
recovery before sending the command. If there is no such path, refuse the trial. Keep “Turn
the monitor on now” available while the UI is reachable. The core schedules a bounded authorized
restore attempt from the worker, independent of the UI and hub. A missing device may remain
unreachable. The journal retains unresolved recovery work across process failure.

Record distinct outcomes for explicit cancel, window close, suspend and lease acquisition.
Cancel future trial steps on each. Attempt authorized recovery on cancel or close. On suspend
or lease acquisition, preserve the journal entry and recover when authorization returns.
A deadline without a usable result is recorded separately. None of these incomplete cycles
counts toward promotion.

Trial consent permits one supervised trial on the selected instance, connection and mode.
Any acceptance of unattended hard-off risk requires a separate explicit action and independent
recovery path. Session risk acceptance ends at sign-out, core restart, suspend, lease acquisition,
opt-out, identity or connection change, or contradictory safety evidence. It cannot bypass an
Unreliable result, pacing, missing attribution or the normal write guards. It is never inferred
from test results or opt-in.

### 4. Apply authorized modes and recover owned changes

Per-instance opt-in is mandatory for new management writes, including trials. Apply ADR 0005's
console, identity, gate, journal and ownership guards. Yield to a live remote-stream lease.
Respect display-required and presentation inhibitors for new Off actions, and leave explicit
sleep and hibernation to Windows. Opt-out, pause or disable stops new actions and releases
management holds. Reconcile owned changes under the journal.
[PR #92], [ADR 0004](0004-tier-state-machine.md).

**Restore and recovery.** Learned evidence never gates an authorized restore or recovery. With
an owned pending journal record, proceed under ADR 0005 even if evidence is Unknown, No or
Unreliable, unreadable, or failed to save. When read-back fails, ADR 0005 still calls for a
bounded restore attempt where authorized. A failed evidence save fails closed for new hard-off
actions only. The journal and its authorization checks still govern recovery independently.

**Restore fallback.** [ADR 0012](0012-connector-scoped-monitor-recovery.md) defines the only
exception to exact device-interface recovery: a connector-scoped On for a previously owned record,
in the resident core. This ADR does not restate its rules. A fallback transition is a recovery
observation with uncertain identity. Never count it toward the instance streak, even if the
original interface later returns. A new exact-identity test can count. Fallback cannot authorize
Off, move configuration or ownership, or transfer learned evidence.

**Mode and protection.** The user chooses a desired mode. The core computes an eligible mode
from that choice, live checks and evidence. If the chosen mode is blocked, explain why and
send no substitute command without consent. Prefer suggesting standby (`0xD6 = 4`) when
valid standby cycles confirm semantic Off and software wake and it meets the user's input
needs. Hard off (`0xD6 = 5`) requires current hard-off wake Yes for the instance and connection,
or separate session risk acceptance within the limits above. Standby wake does not qualify.
The user can also choose to leave the display to Windows. Windows handles it by default
when no mode is eligible.

Retire the DPMS upgrade when the learned implementation lands. It replaces
`allow_dpms_upgrade_on_display_off` with an opted-in pre-timeout policy on an eligible On
monitor. Leave unowned non-On states alone, including DPMS `2`/`3`/`4` at Windows display-off.
The global notification cannot tell whether Windows or the user turned off that monitor.
Pre-timeout Off can protect an instance that loops when dark only after a controlled test
shows that the selected mode prevents the applicable loop. Standby alone gives no such assurance.

Offer per-monitor timeouts within the Windows timeout and a separate pre-timeout Off choice at
lock. Read the active AC/DC and lock-screen timeouts when needed using `PowerGetActiveScheme`,
`PowerReadACValueIndex` and `PowerReadDCValueIndex`. If the relevant Windows timeout is set to
**Never**, schedule no pre-timeout Off deadline. [#19].

**Wake before Windows display-off.** A pre-timeout Off needs a verified per-monitor wake path
that works before Windows sends a global display-state change. While an owned Off record is
pending during lock, use an event source verified to deliver eligible local wake intent on the
lock screen within the ADR 0004 budget. Route one wake per pending Off generation to that
monitor when wake-at-lock is enabled. Require `probable_local` origin, the physical console
and no stream lease or other yield. Ignore remote, injected and unknown-origin input for this
wake. Coalesce repeated events and disarm on wake, unlock, yield, suspend or end of the bounded
pre-timeout window. Unlock still triggers authorized recovery. Check event delivery on the
secure lock screen before enabling pre-timeout Off. ADR 0004's Raw Input path is scoped to the
unlocked console. If a suitable locked-session event is unavailable, pre-timeout Off stays
unavailable. A global display-on transition can prompt a per-monitor recovery check but does
not prove a monitor is On. [#19], [PR #96].

**Dim, cut signal and hand-back.** Dim only writes VCP `0x10` and restores the saved brightness.
Cut signal detaches the output and restores the saved topology through `QueryDisplayConfig`
and `SetDisplayConfig`. Ship neither until the ADR 0005 extension in [#78] covers ownership,
conditional exact-value brightness restore and verified topology recovery. Apply modes only
when they meet declared input needs. Preserve usable input outside a hub that may lose power.

Offer unattended cut signal only when the detach trigger's loops-when-dark result is No.
Offer planned hand-back to Windows display-off only when that trigger's result is No for
every affected managed output. Yes, Unknown or Unreliable blocks the relevant choice. An
active display hold prevents Windows' idle display-off while the request is honoured. It
cannot prevent a loop caused by detaching an output. A supervised diagnostic can test each
trigger. If a contradiction makes planned hand-back unsafe, withdraw that choice. Keep an
existing authorized hold only while it remains permitted. For mandatory release, cancel queued
writes and restore owned overlays where authorized. Surface any pending recovery or loss of
protection. A hold does not override a lease, opt-out, shutdown or explicit sleep.

**Display-hold arbiter.** For dim only and cut signal, each instance can request a hold for the
whole lock (the default for these opted-in modes) or for a chosen duration. A finite duration
requires the hand-back check and consent to stay held until unlock if hand-back becomes
unsafe. Explain that a whole-lock hold can keep hub devices ready and that Windows
display-off can save power at the cost of immediate hub availability. The core keeps one
arbiter. It combines eligible per-instance intents into one global
`PowerRequestDisplayRequired` through `PowerCreateRequest` and
`PowerSetRequest`. A hold requires separate informed consent for the actual set of unmanaged
outputs it affects. Reassess and obtain fresh consent before holding a changed set. Yield
when the current set lacks consent.

At a monitor's expiry, end its timed intent and reconcile its brightness or topology overlay
through the journal. Before releasing the last hold as planned, verify that owned overlays
are restored and the hand-back guard still passes. If either check fails, keep the hold under
the user's fallback consent while it remains authorized, and show why. If another hold
remains, Windows still cannot turn off displays by its idle timeout. Show desired duration,
effective global hold and the reason for any difference, including an independent Windows
display-required request if detectable.
Reevaluate on expiry, policy or consent change, topology change, lease, pause, disable,
suspend/resume and unlock. Clear the request and close its handle when the aggregate ends
or on unlock, pause, disable, quit, suspend or display yield. [#80].

### 5. Retire the model table after v0.1.0

The v0.1.0 build keeps the existing behaviour of the owner's already opted-in instance,
including its pre-timeout policy and configured wake-at-lock. Carry forward exact-instance
settings and pending journal records. Start learned records empty. The embedded row lacks
cycle provenance. Remove `quirks.rs` only after the replacement is verified on the affected
reference setup, including loop prevention and recovery during the pre-timeout gap.

Before switching an existing protective policy, show what protection and wake behaviour will
be available. Confirm the equivalent policy with the user. If it cannot yet protect that
instance, defer the switch and keep the v0.1.0 path available during migration. If the user
chooses to switch without equivalent protection, show the loss before applying the change.
Keep the recovery record even if no replacement policy is enabled. Trial risk acceptance
never migrates into unattended consent. Future model reports can guide testing only.

## Supersedes

These amendments take effect when this proposal is accepted and the replacement ships.

- [ADR 0004, section 1](0004-tier-state-machine.md#1-tier-contract-and-separation-of-concerns)
  (Away display policy row and HPD paragraph) and its
  [HPD verification claim](0004-tier-state-machine.md#claims-to-verify-at-implementation-in-13)
  use instance- and connection-scoped observations from sections 1–2 above.
- [ADR 0005, Context and section 1](0005-mutation-journal.md#1-ownership-confidence-pre-write-checks-and-yield):
  the per-model quirk data, the hard-off guard's model exception and the protective DPMS
  upgrade give way to the evidence, consent and pre-timeout rules in section 4 above. Restore's
  On target and the distinction between new-Off and recovery guards still apply.
- [ADR 0005, section 3](0005-mutation-journal.md#3-crash-and-restart-recovery): loss of policy
  eligibility replaces quirk removal as a reason to retain owned work as recovery-only when
  immediate restore is inappropriate. Section 4 above preserves the restore obligation.
- [ADR 0005, section 7](0005-mutation-journal.md#7-semantic-0xd6-verification-and-status), its
  [failure-injection matrix](0005-mutation-journal.md#deterministic-failure-injection-matrix-36--17),
  [Consequences](0005-mutation-journal.md#consequences) and
  [hardware verification claims](0005-mutation-journal.md#claims-to-verify): replace the proposed
  model capability fields, the command-5/state-4 matrix expectation and the per-model #18
  implementation and validation work with per-instance evidence. Command and observed state
  remain distinct, with ADR 0005's verification outcomes.
- [ADR 0006, section 1](0006-contracts-protocol-mock.md#1-section-contracts): the `off command 4 | 5`
  setting becomes a desired mode. If migrated, `4` maps to standby and `5` to hard off as
  preferences only. The core resolves and reports eligibility separately from the desire under
  section 4 above. Report each learned result as `unknown`, `yes`, `no` or `unreliable` with
  mode, observation bounds, usable count, and provenance (`normal_use` or `guided_test`, with
  `core_measured` or `user_confirmed` per observation). Unknown may have no observations.
  Advertised support and write authorization have separate fields. Use language-neutral result
  and reason codes. The UI localizes them under ADRs 0003 and 0010.
- [ADR 0006, section 5](0006-contracts-protocol-mock.md#5-mock-core-boundary--contract-conformance-fixtures):
  use the same evidence shape in fixtures, marked `simulated: true` with mock origin. Unset
  fixtures start at Unknown. Simulated results cannot appear as verified local hardware or
  grant real permission to act.
- [AGENTS.md, Rules](../../AGENTS.md#rules): the model-ID exception in the machine-data rule
  permits model IDs for discovery and redacted evidence. The reference-PC rule uses
  instance-scoped evidence in place of model quirks. The spec's Monitors section follows
  the same rules.

[#18] asked for evidence by tested connection and firmware, conservative opt-in, model versus
instance separation and verification beyond an acknowledged write. It also records the loop
when an output goes dark, including after display reconfiguration. Sections 1–2 cover identity,
firmware and verification. Section 4 covers loop triggers and policy. Keep #18 open until a
replacement sub-issue of [#16] exists and carries those requirements, migration and removal of
the table.

## Rejected

- **Shared per-model table.** A model match can conceal a unit fault or an unreliable wake path.
  Community reports can suggest tests.
- **Transport-agnostic evidence.** The same unit can behave differently on DisplayPort and HDMI.

## Claims to verify

- Check instance mapping on clones, MST, docks and multi-monitor handles. Include missing or
  duplicate serials, swapped twins, changed EDIDs and firmware, and a KVM replaying a cached EDID.
- Verify whether `WM_DISPLAYCHANGE` and `WM_DEVICECHANGE` with `GUID_DEVINTERFACE_MONITOR`,
  checked against `CM_Get_Device_Interface_List_SizeW` and `CM_Get_Device_Interface_ListW` with
  `CM_GET_DEVICE_INTERFACE_LIST_PRESENT`, distinguish removal from inactive output. Measure
  read-back, wake, settling and loop observations on DisplayPort and HDMI.
- Exercise three successes, then a contradiction while an Off is queued, incomplete cycles,
  and three further results. Check that a hot-plug loop cannot build a streak in seconds.
  Test No re-test, cooldowns, concurrent intent edits, corrupt or unsupported evidence, failed
  save, restart and migration with pending journal entries. Verify authorized recovery with
  No, Unreliable, unreadable evidence and failed saves.
- Verify the owned restore fallback and its vetoes separately (ADR 0012, [#109]). The observed
  [PR #96] cycle kept the monitor enumerated and did not exercise fallback.
- For [#19] and the learned-capability follow-up, reproduce the reported ~66-second gap between
  the per-monitor Off and Windows' global display-off, with another display lit. Test local
  input within that gap, short and long locks, unlock, repeated input, wake-at-lock off,
  lease acquisition, and remote, injected or unknown input.
- Test loop prevention for both Windows display-off and detach, hold durations on two monitors
  (including whole-lock plus finite), unmanaged topology changes, early opt-out and lease
  acquisition. Verify conditional brightness restore and topology restore after [#78].
- Verify whether `DEVPKEY_Device_ContainerId` can suggest hub wiring. Test the guided recovery
  path with the tested display and hub both unavailable, and exercise cancel, close, suspend and
  lease separately. [#80].

## Open questions

- Which event, if any, gives usable local wake intent on the Windows lock screen while another
  display remains lit? Pre-timeout Off depends on that verification.
- Which intermediary and firmware signals can Windows report reliably? Which hardware-specific
  observation windows and initial re-test and retention limits hold up in testing?
- When should system sleep, independent holds or topology changes make dim-only and cut-signal
  unavailable on tested hardware? The coordinator and owner will consider a separate ADR for
  these modes and the hold design.

[#15]: https://github.com/Aristotelesqc/PowerTamer/issues/15
[#16]: https://github.com/Aristotelesqc/PowerTamer/issues/16
[#18]: https://github.com/Aristotelesqc/PowerTamer/issues/18
[#19]: https://github.com/Aristotelesqc/PowerTamer/issues/19
[#52]: https://github.com/Aristotelesqc/PowerTamer/issues/52
[#60]: https://github.com/Aristotelesqc/PowerTamer/issues/60
[#75]: https://github.com/Aristotelesqc/PowerTamer/issues/75
[#78]: https://github.com/Aristotelesqc/PowerTamer/issues/78
[#80]: https://github.com/Aristotelesqc/PowerTamer/issues/80
[#109]: https://github.com/Aristotelesqc/PowerTamer/issues/109
[PR #92]: https://github.com/Aristotelesqc/PowerTamer/pull/92
[PR #96]: https://github.com/Aristotelesqc/PowerTamer/pull/96
[adr-0010]: https://github.com/Aristotelesqc/PowerTamer/blob/7d1dc732d0e403f1a1006117b4e84a439a43b5ad/docs/adr/0010-message-catalogs.md
[prototype]: ../../prototypes/pa278qv-guard/
[power-display]: https://learn.microsoft.com/en-us/windows/powertoys/power-display
[display-paths]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-querydisplayconfig
[target-name]: https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_target_device_name
[interface-path]: https://learn.microsoft.com/en-us/windows/win32/api/setupapi/nf-setupapi-setupdigetdeviceinterfacedetailw
[device-instance-id]: https://learn.microsoft.com/en-us/windows-hardware/drivers/install/device-instance-ids
[adapter-name]: https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_adapter_name
[adapter-luid]: https://learn.microsoft.com/en-us/windows/win32/api/dxcore_interface/ne-dxcore_interface-dxcoreadapterproperty
[adapter-relative-id]: https://github.com/MicrosoftDocs/winrt-api/blob/docs/windows.devices.display.core/displaytarget_adapterrelativeid.md
[display-targets]: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/dispmprt/ns-dispmprt-_dxgk_child_descriptor
[technology]: https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ne-wingdi-displayconfig_video_output_technology
[stable-monitor-id]: https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget.stablemonitorid?view=winrt-28000
