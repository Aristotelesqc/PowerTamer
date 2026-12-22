# ADR 0031: Monitor facts from Windows and per-code VCP support probes

- Status: accepted
- Date: 2026-12-16
- Accepted: 2026-12-16
- Builds on: [ADR 0005](0005-mutation-journal.md) (what the journal owns),
  [ADR 0006](0006-contracts-protocol-mock.md) (section contracts),
  [ADR 0011](0011-monitor-capabilities.md) (discovery, evidence and learning),
  [ADR 0012](0012-connector-scoped-monitor-recovery.md) (recovery when the instance is missing),
  [ADR 0019](0019-monitor-loss-at-return.md) (monitor loss and return recovery)
- Supersedes in part: [ADR 0011](0011-monitor-capabilities.md) §1 (the second paragraph of its
  last bullet) and §2 (the VCP read scope and the storage sentence). Exact rules below.
- Issues: #296 (general VCP controls, probes and write qualification), #16, #244 (cross-linked
  with #80, #178; the Monitors page is PR #289)
- Research: [DDC/CI capabilities risk](../research/2026-12-15-ddcci-capabilities-risk.md)

## Context

*Partially superseded by [ADR 0039](0039-per-instance-monitor-management.md#1-no-model-list-decides-what-powertamer-may-do)
(accepted 2026-12-22; takes effect when #464 ships): §5, first bullet, the per-model quirks table
as a safe source of advertised support. Survives: the user's declarations, the Windows facts of §2
and probe results as sources; the preventive probe exclusion list; the crash marker; every other
rule of this ADR.*

The Monitors page (PR #289) shows what Windows reports about each monitor. The owner wants more:
which DDC/CI controls a monitor answers (brightness, contrast, input, volume, colour preset,
power mode), plus colour depth, HDR and connection facts. The usual way to learn DDC/CI features
is the capabilities string, and [ADR 0011 §1](0011-monitor-capabilities.md#1-discover-and-identify-each-monitor)
forbids reading it. That ban blocks the feature list that
[#16](https://github.com/Aristotelesqc/PowerTamer/issues/16) and
[#296](https://github.com/Aristotelesqc/PowerTamer/issues/296) need, and the same section limits
VCP reads to `0xD6` (and `0x10` for dim-only).

The research note collects the sources and marks each claim verified or inferred. The facts this
decision rests on:

- **The capabilities request can crash Windows (verified).** PowerToys documents: "On a small
  number of monitors with malformed capability strings, this read can trigger a Windows kernel
  bug that causes a system crash (BSOD). The underlying issue is in Windows, not in Power
  Display." ([PowerToys Power Display](https://learn.microsoft.com/en-us/windows/powertoys/power-display))
- **The crash is in the kernel call (verified).** [PowerToys #47556](https://github.com/microsoft/PowerToys/issues/47556)
  reports bugcheck `0x139` subcode 2 in
  `win32kfull!CPhysicalMonitorHandle::DdcciGetCapabilitiesStringFromMonitor` (LG 27MR400 over
  HDMI, Windows build 26200.8328 after KB5083631). The maintainer wrote: "I don't have a good
  solution to solve it." [#47968](https://github.com/microsoft/PowerToys/issues/47968) reports
  the same bugcheck on an LG `GSM7714` through USB-C to HDMI, four times out of four, and was
  closed as a duplicate. User mode cannot contain a fault inside that kernel path.
- **Microsoft warns about the whole API (verified).** "Many monitors don't fully implement that
  standard; so your use of these commands might result in undefined monitor behavior."
  ([CapabilitiesRequestAndCapabilitiesReply](https://learn.microsoft.com/en-us/windows/win32/api/lowlevelmonitorconfigurationapi/nf-lowlevelmonitorconfigurationapi-capabilitiesrequestandcapabilitiesreply);
  the same warning is on
  [GetVCPFeatureAndVCPFeatureReply](https://learn.microsoft.com/en-us/windows/win32/api/lowlevelmonitorconfigurationapi/nf-lowlevelmonitorconfigurationapi-getvcpfeatureandvcpfeaturereply)).
- **PowerToys has a mode that avoids the string (verified).** Its "Max compatibility mode
  ignores your monitor's capabilities string and probes every supported VCP feature directly",
  with warnings of a black screen, unpredictable monitor behaviour and a monitor that "may stop
  responding to DDC/CI altogether until it's power-cycled". It lists no system crash for this
  mode. (Same Power Display page.)
- **One read is quick (verified).** "This function takes about 40 milliseconds to return."
  (GetVCPFeatureAndVCPFeatureReply page.) The capabilities request "sometimes ... can take
  several seconds" and the PowerToys design document gives "~4s per monitor via I2C".
  ([design document](https://microsoft.github.io/PowerToys/modules/powerdisplay/design/))
- **Windows already holds monitor facts without DDC/CI (verified).** EDID (read by the core
  today), the `root\wmi` monitor classes derived from
  [`MSMonitorClass`](https://learn.microsoft.com/en-us/windows/win32/wmicoreprov/msmonitorclass),
  [`IDXGIOutput6::GetDesc1`](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_6/nf-dxgi1_6-idxgioutput6-getdesc1)
  and [`AdvancedColorInfo`](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.display.advancedcolorinfo).
- **Not found (verified absence, 2026-12-15).** No Microsoft fix note or KB for the crash; no
  Microsoft statement that Windows 11 Settings controls external monitor brightness through
  DDC/CI; no registry value, WMI property or API flag that says whether a monitor supports
  DDC/CI.

Inferences are marked in the decision as **Inferred**.

## Decision

### 1. The ban on the capabilities request stays, and also covers a user's request

PowerTamer never calls `GetCapabilitiesStringLength` or `CapabilitiesRequestAndCapabilitiesReply`.
It does not call a high-level Monitor Configuration function that relies on the capabilities
string, such as `GetMonitorCapabilities`. No user action, setting, developer mode or "advanced" option
enables it, because the documented fault is in the kernel code that serves the request, so the
user's consent cannot contain it.

- **Inferred.** The high-level functions reach the same request. The
  [overview](https://learn.microsoft.com/en-us/windows/win32/monitor/monitor-configuration) says
  the high-level functions use DDC/CI internally and defines
  `ERROR_MCA_INVALID_CAPABILITIES_STRING`, which suggests they parse the string. Microsoft does
  not say they send the request. The ban is on the whole family because the cost of being wrong
  is a system crash.
- This restates and widens the first paragraph of the last bullet of ADR 0011 §1 ("PowerTamer
  never reads a monitor's DDC/CI capability string"). That sentence survives unchanged.

### 2. Monitor facts come from what Windows already exposes

The core publishes these facts without any DDC/CI traffic. Each fact names its source and its
honest reliability status (`reported`, `default`, `estimated`, or `absent`) in the contract, in
language-neutral codes ([ADR 0006](0006-contracts-protocol-mock.md)):

| Fact | Source |
| --- | --- |
| Identity, physical size, manufacture date, colour characteristics | EDID (already read by the core) |
| Names, serial string, connection type and listed supported source modes | `root\wmi`: `WmiMonitorID`, `WmiMonitorBasicDisplayParams`, `WmiMonitorConnectionParams`, `WmiMonitorListedSupportedSourceModes` |
| Bits per colour, colour space, luminance range | `IDXGIOutput6::GetDesc1` |
| HDR and advanced colour state | CCD advanced colour information, the same facts as `AdvancedColorInfo` |

- **Honest reliability and identity validation:**
  - `GetDesc1` can report defaults: "if ... the EDID has missing or invalid data", "the OS will
    provide some default values that correspond to a standard SDR display". A default is not a
    measurement, so the core marks values from an output with a missing or invalid EDID, or in a
    clone set, as `default`, never as `reported`. Derived or fallback fields (such as estimated
    physical dimensions when EDID dimensions are absent) are marked `estimated`. Missing WMI
    classes, errors, or unavailable fields are marked `absent`, never failing the Monitors page.
  - Because `GetDesc1` values can change while the system runs, they are read again on display
    change and never cached across one. `IDXGIOutput6` "can identify only HDR displays" (see the
    [Advanced Color guide](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/high-dynamic-range)),
    so SDR advanced colour comes from the CCD or `AdvancedColorInfo` source.
  - **Validate identity mapping:** Facts from `QueryDisplayConfig` / `DisplayConfigGetDeviceInfo`,
    `IDXGIOutput6::GetDesc1`, WMI (`InstanceName`), and EDID are attributed to a monitor instance
    only after validating the live mapping between them; ambiguous or mismatched mappings leave
    the dependent facts `absent` rather than mixing properties across monitors.
- `WmiMonitorBrightness` is read only for internal panels. Microsoft documents that interface
  for integrated panels ("Implements a Windows Management Instrumentation (WMI) interface" in
  [Supporting brightness controls on integrated display panels](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/supporting-brightness-controls-on-integrated-display-panels)).
  **Inferred, unconfirmed:** Microsoft does not state that external monitors never appear in
  that class. The core treats a `WmiMonitorBrightness` instance for an external output as
  unconfirmed and never uses it to claim DDC/CI support.
- **Serial and privacy rules:** Serial numbers and serial strings are restricted strictly to
  local-only identification and unit-matching needs in memory/private store. Raw EDID bytes,
  device interface paths, serial strings/numbers, and install-local hashes are **forbidden** in
  exported diagnostics, snapshots, or logs (following
  [ADR 0011 §2 Storage and privacy](0011-monitor-capabilities.md#storage-and-privacy) and
  [AGENTS.md](../../AGENTS.md#rules)).
- These Windows facts do not authorize writes and are not evidence of DDC/CI support. No source
  says Windows exposes a DDC/CI support flag.

### 3. DDC/CI feature support is probed one VCP code at a time

- **Owner-confirmed probe policy:**
  1. Explicit per-instance **discovery-only consent** (`probe_consent`) is required before probing.
  2. A failed read yields `not_confirmed`, never `unsupported`.
  3. The preventive built-in exclusion list (`LTM2C02`, `GSM7714`, §5) applies to probes.
- **Honest wire semantics and separate write qualification:**
  - The core detects response for a feature by one read of that code with
    `GetVCPFeatureAndVCPFeatureReply`.
  - The wire probe state enum is `read_responded | not_confirmed | excluded | unknown` (replacing
    any `supported` claim):
    - `read_responded`: the monitor answered that single read for that code. **Inferred:** a
      successful read proves only that the monitor answered that read — not full functionality,
      accurate value range, or writability.
    - `not_confirmed`: the read failed. A failure can come from an invalid handle, a monitor that
      is off or waking, a transient DDC/I2C bus error, or a feature the monitor lacks, and Windows
      does not separate them in one call. Treating one failure as `unsupported` would hide
      features.
    - `excluded`: the model is on the preventive exclusion list (§5); zero DDC/CI calls are made.
    - `unknown`: not yet probed, invalidated by epoch change, or missing discovery consent.
  - **Write qualification is a strictly distinct field** in the contract and evidence store.
    `read_responded` never implies write qualification and never authorizes a write.
- **Separate discovery-only consent (`probe_consent`):**
  - Per-instance **discovery-only consent** (`probe_consent`) is strictly separate from
    [ADR 0011 §4](0011-monitor-capabilities.md#4-apply-authorized-modes-and-recover-owned-changes)'s
    management/write opt-in. Neither consent grants the other: a user interested in brightness or
    feature discovery need not opt into power management (`0xD6`/`0x10` writes), and opting into
    power management does not automatically authorize general VCP discovery probes.
  - **No bulk startup probes and zero automatic epoch re-probing in v1:** PowerTamer never runs
    bulk discovery probes at startup across connected monitors (even when persisted `probe_consent`
    is present). In the first implementation, an epoch invalidation resets probed evidence to
    `unknown` and **never automatically schedules native reads**. Both the initial probe and every
    repeat discovery or re-discovery probe require an **explicit user request** for that operation
    (which may issue a bounded sequence of individually marked VCP reads for that single user action)
    alongside `probe_consent` and a qualified transport; automatic re-probing on epoch change stays
    explicitly deferred to a later decision. An instance without `probe_consent` or on an
    unqualified transport shows only the Windows facts of §2.
- **Codes probed and read-only boundary:**
  - Codes probed: those the Control area needs, starting with `0x10` brightness, `0x12` contrast,
    `0x60` input source, `0x62` volume, `0x14` colour preset, and `0xD6` power mode. A new code is
    added to the list by a pull request that names the feature that needs it. A probe never reads
    a table code (the API says it "should not be a table control code") and never reads a code
    the list does not name.
  - **A probe never writes.** It sends no `SetVCPFeature`, no save-settings command, and no
    vendor-specific code.
- **Bounded in-flight native call state machine and hybrid serialization (Owner Arbitrage 4):**
  - **OS constraint (replaces any assumption that "recovery never waits for a probe"):** A logical
    caller timeout does **not** cancel a synchronous Win32 `GetVCPFeatureAndVCPFeatureReply` call.
    If the driver or I2C/DDC bus blocks, the native call remains in flight until Windows returns.
  - **Explicit probe/domain state machine:** Each probe domain tracks explicit states:
    `Idle`, `InFlight { epoch }`, `TimedOutStillInFlight { epoch }`, and `Fenced`.
    - Admission requires: **qualified transport/configuration** (or an explicitly supervised
      qualification experiment under its separate controlled test protocol — never bypassed by user
      opt-in), explicit user discovery request for the operation, `probe_consent`, current `epoch`,
      eligible console/session state, `!recovery_pending && !recovery_in_flight`, idle
      transport/domain, no active crash marker or fence, and model not excluded.
    - When a read's logical deadline elapses before Windows returns, the caller reports timeout and
      transitions `InFlight { epoch } -> TimedOutStillInFlight { epoch }`. A logical timeout
      **never** releases in-flight native-call ownership, **never** clears the durable call marker
      (§5), and **never** spawns another overlapping native call in that domain.
    - On late native completion, the worker checks the epoch: if `epoch` changed or the domain was
      fenced, the result is rejected as stale (kept out of valid evidence and never authorizing a
      write), and ownership clears only once the native call has actually returned.
  - **Hybrid serialization strategy and three-state transport qualification (candidate subject to
    hardware qualification before normal activation):**
    - Probes are serialized against each other **per adapter** (conservative adapter/transport
      domain).
    - Incompatible operations on the **same monitor instance** are mutually excluded.
    - Queued and pending monitor recovery under [ADR 0005](0005-mutation-journal.md),
      [ADR 0012](0012-connector-scoped-monitor-recovery.md), and
      [ADR 0019](0019-monitor-loss-at-return.md) receives **strict priority**: no new probes are
      admitted while recovery is pending or in flight.
    - Avoid an artificial software-level global lock that unconditionally blocks recovery on
      unrelated screens.
    - **Explicit non-assumption and three-state qualification gate:** PowerTamer **does NOT assume**
      that separate physical outputs guarantee independent driver, display-engine, or I2C/DDC
      transport resources; hybrid serialization stays a **candidate strategy**, not a guarantee of
      independent physical outputs. If an uncancellable native probe is already blocked in a shared
      driver/bus domain when recovery arrives, conflicting operations are fenced, recovery reports
      `degraded`/`unavailable` honestly, and follows the qualified existing recovery path.
    - **Three transport/configuration states (opt-in cannot bypass qualification):**
      1. **`unqualified`:** Ordinary probes are unavailable regardless of user `probe_consent`
         (zero native DDC/CI calls).
      2. **`qualification_experiment`:** An explicitly supervised qualification experiment run under
         a separate controlled test protocol to evaluate P0 recovery coexistence; ordinary user
         discovery UI and `probe_consent` never enter this state.
      3. **`qualified`:** Coexistence with P0 recovery guarantees has been demonstrated for the
         relevant transport, driver, and configuration; ordinary probing still requires explicit
         per-instance `probe_consent`, an explicit user discovery request, and all normal admission
         conditions.
    - **Scoped evidence, fail closed:** Qualification is evidence scoped strictly to the relevant
      transport, driver, and configuration — never a global assertion after one successful hardware
      test. Any changed or unknown transport/driver/configuration evidence fails closed to
      `unqualified`.
- **Epoch and storage separation:**
  - A probe result is evidence about one instance, connection, and epoch. The same epoch rules as
    ADR 0011 §1–§2 apply: a changed full EDID hash, a new connection or transport, or a known
    firmware, driver, or on-screen-setting change makes the result `unknown`. It is stored as
    probed support, separate from advertised support, learned results, consent (`probe_consent`
    and management opt-in), and write qualification/authorization. It never counts toward a
    learning streak.
- **Limits of this safety claim.** **Inferred:** no source documents a kernel crash path for a
  single VCP read, so the risk is probably lower than for the capabilities request. No source
  says it is safe, and Microsoft's warning ("undefined monitor behavior") covers these calls
  too. The PowerToys "Max compatibility mode", which reads codes directly, documents black
  screens and unresponsive monitors but no crash. The probe is a bounded, owner-visible risk
  that the mitigations of section 5 limit, not a proof of safety.

### 4. Writes of new codes are out of scope (#296)

This ADR authorizes **reads only**. General monitor VCP controls, probe rollout, and future write
qualification are tracked in dedicated issue
[#296](https://github.com/Aristotelesqc/PowerTamer/issues/296) (cross-linked to `#16`, `#80`,
`#178`, `#244`), rather than overloading `#80` (which covers USB hub / per-monitor off modes).

A write of any VCP code beyond what [ADR 0005](0005-mutation-journal.md) and
[ADR 0011](0011-monitor-capabilities.md) already cover (`0xD6` Off and On, and `0x10` for
dim-only with its saved-value restore) needs its own decision with its own restore/recovery rule.
Microsoft warns that "some VCP codes can disable important functionality or put the monitor into a
state where the user cannot see the display image"
([About Monitor Configuration](https://learn.microsoft.com/en-us/windows/win32/monitor/about-monitor-configuration)),
and a write to input source or colour preset has no restore rule today. Until such a decision is
accepted, a `read_responded` probe result enables no control write. Existing `0xD6`/`0x10`
recovery semantics and [ADR 0011](0011-monitor-capabilities.md)'s conditional activation are
preserved unchanged; nothing in this ADR expands the active recovery path.

### 5. Safe sources and mitigations around probing

- **Safe sources stay.** The per-model quirks table and the user's declarations remain valid
  sources of advertised support under ADR 0011 §1. Probe results and the facts of section 2 are
  added to them. Without any source the answer stays `unknown`.
- **Preventive exclusion list.** The core embeds a list of monitor models (EDID manufacturer and
  product code) that are never probed and are shown as `excluded` with zero DDC/CI calls made. It
  is seeded with the two entries PowerToys ships: `LTM2C02`
  ([#47556](https://github.com/microsoft/PowerToys/issues/47556)) and `GSM7714`
  ([#47968](https://github.com/microsoft/PowerToys/issues/47968)). Source:
  `BuiltInMonitorBlacklist.json` in PowerToys at the revision pinned by the
  [2026-12-12 audit](../research/2026-12-12-powerdisplay-comparative-audit.md). Those entries
  were added for the capabilities request. **Inferred:** whether those models also fail on a
  single VCP read is unknown. Excluding them from probes costs a missing feature list on two
  models and protects against an unknown, so the exclusion applies to probes too. Growing the
  list is a normal pull request that cites a public report.
- **Durable per-native-call crash marker (Owner Arbitrage 5):**
  - Before starting each native `GetVCPFeatureAndVCPFeatureReply` call, the core durably persists
    a per-native-call marker identifying `(instance_hash, model_id, vcp_code)`. If multiple
    simultaneous calls across independent domains are ever admitted, each MUST have its own
    distinct durable marker.
  - **Fail closed:** A probe MUST NOT start if persisting the marker fails.
  - **Marker lifetime:** A logical caller timeout **never** clears the marker or in-flight
    ownership while the native call has not returned; the core clears the marker **only after the
    native call actually returns** (and any post-call outcome/invalidation is recorded).
  - **Orphaned marker semantics:** An orphaned marker found on next startup is an
    **indicator/clue, not proof of causation** (distinguishing an abnormal process exit during a
    probe from a proven monitor fault). On detecting an orphaned marker, the core disables probing
    (never disabling the Monitors page or P0 monitor recovery), preserves the clue, and surfaces
    the suspect monitor (`model_id`, `instance_hash` reference) and `vcp_code` to the user to
    review and explicitly re-enable probing — rather than silently mutating a permanent exclusion
    list.
  - **Verified limit:** Such a marker cannot prevent a first crash. This extends the marker idea
    in ADR 0011's storage rules (the open evidence-run marker); it does not replace it.
- **Recovery conflict boundary:** As specified in §3, recovery under
  [ADR 0005](0005-mutation-journal.md) and
  [ADR 0012](0012-connector-scoped-monitor-recovery.md) holds strict priority over new probe
  admission and never waits for this crash marker; any residual contention when an uncancellable
  native probe is already in flight on a shared transport is handled by fencing and explicit
  `degraded`/`unavailable` reporting, subject to the three-state hardware qualification gate
  (`unqualified` / `qualification_experiment` / `qualified`) before normal probe activation
  (unqualified transports fail closed regardless of `probe_consent`).

### 6. Exactly what this ADR replaces in ADR 0011

Takes effect when this ADR is accepted. It does not wait for ADR 0011's replacement to ship.

**Replaced:**

- ADR 0011 §1, last bullet, second paragraph, first sentence: "Advertised support comes only from
  the v0.1 model quirks table or the user". Sources now also include the Windows facts of
  section 2 (not as DDC/CI support) and probe results (as probed support, section 3).
- ADR 0011 §1, same paragraph, second sentence, only the reads: "Learn DDC/CI behaviour through
  reads and writes of VCP `0xD6`, with `0x10` reads and writes limited to the dim-only mode
  under section 4". Reads of the codes named in section 3 above are allowed as support probes
  under `probe_consent` and the bounds of §§3 and 5.
- ADR 0011 §2, the storage paragraph sentence "Put learned observations and advertised support
  from section 1 in their own versioned local file": probed support and `probe_consent` are stored
  there (with consent kept separate from evidence and separate from management opt-in, section 3).

**Survives:**

- ADR 0011 §1: the ban on the capabilities string (the first paragraph of that bullet);
  "Unknown without either source" becomes `unknown` without any source; the separation of
  advertised support, observed behaviour, consent (`probe_consent` and management opt-in), and
  write authorization; all identity, fingerprint, serial-supported, unit-probable and intermediary
  rules.
- Writes of `0xD6` and `0x10` exactly as in ADR 0011 §4, including the dim-only limit on `0x10`
  writes, and ADR 0011's conditional activation.
- ADR 0011 §2 learning rules (complete cycles, the three-observation streak, pacing, re-test),
  including its `0xD6` read-back use. A probe is not a learning observation.
- ADR 0011 §§3–5, storage and privacy, and the Rejected section.

AGENTS.md rules on machine-specific data apply: exported probe diagnostics hold model IDs, never
serials, raw EDID, device paths, or install-local hashes, using the hashes and redaction of
ADR 0011's storage rules.

### 7. Review clause for the ban

A new ADR may revisit the ban in section 1 only on evidence that the kernel fault no longer
applies. Acceptable evidence:

- a Microsoft fix note or KB that names the fault
  (`DdcciGetCapabilitiesStringFromMonitor` or bugcheck `0x139` in `win32kfull`) as fixed, with
  the Windows builds it covers; or Microsoft documentation that states the capabilities request
  is safe; or
- PowerToys lifting its mitigations for the capabilities request (the exclusion list and the
  crash marker) with a stated reason tied to a Windows fix.

A reporter's single success, a quiet issue tracker or a model-specific exclusion is not enough.
Even with such evidence the new ADR must decide which Windows builds it covers, because the
reports tie the crash to builds.

## Rejected alternatives

- **Allow the capabilities request when the user starts it.** Rejected: the fault is in the
  kernel code of the request, so consent does not contain it, and a crash takes the whole
  system down (#47968 reports a crash within seconds of each plug-in).
- **Allow the capabilities request behind an exclusion list and a crash marker, as PowerToys
  does.** Rejected: both mitigations act after a crash or for models already reported. Neither
  prevents the first bugcheck. PowerTamer's reason for existing is to avoid crashing Windows.
- **Run the capabilities request in a separate process.** Rejected: a kernel bugcheck takes the
  system down whichever process made the call.
- **Max-compatibility-style probe of every VCP code.** Rejected: it documents black screens
  and unresponsive monitors, and it reads codes no feature needs. Section 3 reads only the
  listed codes.
- **Declare support from the first successful `0xD6` or `0x10` read only.** Rejected: it says
  nothing about contrast, input or volume, which the Control area needs.
- **Only facts from Windows, no probes.** Rejected: nothing in Windows says which VCP codes a
  monitor answers, so the Control area could not show only what works.
- **Treat a failed read as `unsupported`.** Rejected: one failure has several causes that
  Windows does not separate.
- **Reuse ADR 0011's management/write opt-in for VCP discovery probes, or emit wire `supported`.**
  Rejected: discovery consent and power-management write consent serve different user goals and
  risks, and a single VCP read proves only `read_responded`, not write capability or valid range.
- **Auto-blacklist a monitor from an orphaned crash marker.** Rejected: an orphaned marker is a
  clue of abnormal exit during a call, not proof that the monitor caused the exit.
- **Release probe ownership on logical timeout.** Rejected: synchronous Win32 DDC calls cannot be
  cancelled by a caller timeout; spawning a second call would overlap in-flight native I/O.

## Consequences

- The Monitors page can show colour depth, HDR state, connection type, supported modes and
  luminance without DDC/CI, once the core slice for them lands.
- The Control area can list probed features (`read_responded`, `not_confirmed`, `excluded`,
  `unknown`) under `probe_consent` once hardware coexistence with P0 recovery is qualified. A
  feature list from probes can be incomplete (`not_confirmed`) where a capabilities string would
  have been complete. That is the price of not requesting the string.
- A probe is a real read to the monitor. It can still hang or confuse a monitor that mishandles
  DDC/CI, and an uncancellable native read cannot be preempted mid-call. The mitigations and
  hardware qualification gate limit the exposure.
- The contract gains probe states `read_responded | not_confirmed | excluded | unknown`, separate
  write qualification and `probe_consent` fields, and fact reliability codes (`reported`,
  `default`, `estimated`, `absent`). Contract changes go through
  [ADR 0006](0006-contracts-protocol-mock.md). The conformance mock simulates probe results and
  facts ([ADR 0022](0022-mock-profiles.md)), with scenarios for no DDC/CI, read-only, slow,
  failing and excluded monitors. Simulated monitors never reach a native call.
- User-facing text for the states and orphan-marker notice is in message keys under
  [ADR 0003](0003-interface-language.md).

## Claims to verify and test cases at implementation

- **Hardware qualification before normal probe activation (`unqualified` -> `qualification_experiment` -> `qualified`):**
  - Verify experimentally on the reference multi-monitor setup whether probes on one output of a
    shared adapter contend with or delay P0 `0xD6` recovery on another output (do not assume
    physical outputs imply independent driver or I2C/DDC resources).
  - Measure per-read latency, pacing, maximum reads per monitor, and whether `WmiMonitorBrightness`
    ever lists an external monitor on the reference setup.
  - Verify exact CCD advanced-colour request availability on supported Windows 11 builds.
- **Required unit, mock, and integration test cases:**
  - **Shared adapter with two outputs:** probe serialization per adapter and coexistence / strict
    priority with P0 restore on the other output.
  - **Blocked fake native read followed by restore request:** restore takes priority for queued
    work, refuses new probes, fences conflicting operations when the uncancellable read is still
    in flight, and surfaces `degraded`/`unavailable` honestly while following the qualified
    recovery path.
  - **Timeout and late return:** logical deadline transitions `InFlight { epoch }` to
    `TimedOutStillInFlight { epoch }`, retains in-flight ownership and the durable marker, spawns
    no overlapping call, clears ownership/marker only on native completion, and rejects late
    results if topology `epoch` changed (never authorizing a write).
  - **Topology epoch change and zero unsolicited reads:** epoch change invalidates probe results back
    to `unknown`, prevents stale probe evidence from being stored, and issues zero automatic native
    reads; startup with persisted `probe_consent` also issues zero unsolicited native reads (every
    discovery or re-discovery requires an explicit user request, allowing a bounded sequence of
    individually marked calls per user action).
  - **Unqualified transport + persisted `probe_consent`:** an `unqualified` (or changed/unknown)
    transport/driver/configuration refuses native DDC/CI I/O and fails closed even when
    `probe_consent` is persisted and the user requests discovery.
  - **Orphan marker at startup:** leftover `(instance_hash, model_id, vcp_code)` marker disables
    probing (leaving the Monitors page and P0 recovery active) and surfaces the suspect
    monitor/code clue to the user without claiming proof of causation or auto-blacklisting.
  - **Marker write failure refuses probe:** failing to persist the per-native-call marker fails
    closed and makes zero native DDC/CI calls.
  - **No DDC/CI call on excluded model:** models `LTM2C02` and `GSM7714` report `excluded` and
    never invoke `GetVCPFeatureAndVCPFeatureReply`.

## Open questions

- Per-read deadline, pacing, maximum reads per monitor, and how long a probe result stays valid
  without a trigger: set from measurements on real monitors at implementation.
- When may repeated failed reads be shown as "not supported" in UI presentation rather than
  `not_confirmed`, and what does the page say (keeping wire status `not_confirmed`)?
- Wording and UX flow when an orphaned per-native-call marker disables probing, and how a user
  reviews the suspect `(model_id, vcp_code)` clue and re-enables probing.
- Whether single VCP reads are safe on the models in the exclusion list (`LTM2C02`, `GSM7714`),
  and on monitors behind docks, MST hubs, KVMs or USB-C adapters; the #47968 report used a
  USB-C to HDMI route.
- Whether the probe list needs vendor-specific codes. Not decided; none is in scope.

## Alignment on acceptance (2026-12-16)

- `docs/adr/README.md` and `docs/adr/DECISIONS.md`: moved ADR 0031 from proposed to accepted.
- Added a dated `Partially superseded by` note to [ADR 0011](0011-monitor-capabilities.md) naming
  §1 (last bullet, second paragraph) and §2 (storage sentence), with the surviving rules of §6.
- Updated directly contradicted capability-string and VCP read-scope wording in
  [docs/spec.md](../spec.md#monitors).
- Update `docs/spec.md` (Monitors section) with full facts, `probe_consent`, probe states, and
  crash-marker/fencing details, and `docs/core-pipe-mock.md` with the contract fields, in the
  implementing pull request (#296).
