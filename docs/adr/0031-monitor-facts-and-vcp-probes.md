# ADR 0031: Monitor facts from Windows and per-code VCP support probes

- Status: proposed
- Date: 2026-12-15
- Builds on: [ADR 0005](0005-mutation-journal.md) (what the journal owns),
  [ADR 0006](0006-contracts-protocol-mock.md) (section contracts),
  [ADR 0011](0011-monitor-capabilities.md) (discovery, evidence and learning),
  [ADR 0012](0012-connector-scoped-monitor-recovery.md) (recovery when the instance is missing)
- Supersedes in part: [ADR 0011](0011-monitor-capabilities.md) §1 (the second paragraph of its
  last bullet) and §2 (the VCP read scope and the storage sentence). Exact rules below.
- Issues: #16, #80, #244 (also #178; the Monitors page is PR #289)
- Research: [DDC/CI capabilities risk](../research/2026-12-15-ddcci-capabilities-risk.md)

## Context

The Monitors page (PR #289) shows what Windows reports about each monitor. The owner wants more:
which DDC/CI controls a monitor answers (brightness, contrast, input, volume, colour preset,
power mode), plus colour depth, HDR and connection facts. The usual way to learn DDC/CI features
is the capabilities string, and [ADR 0011 §1](0011-monitor-capabilities.md#1-discover-and-identify-each-monitor)
forbids reading it. That ban blocks the feature list that [#16](https://github.com/Aristotelesqc/PowerTamer/issues/16)
and [#80](https://github.com/Aristotelesqc/PowerTamer/issues/80) need, and the same section
limits VCP reads to `0xD6` (and `0x10` for dim-only).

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
reliability in the contract, in language-neutral codes ([ADR 0006](0006-contracts-protocol-mock.md)):

| Fact | Source |
| --- | --- |
| Identity, physical size, manufacture date, colour characteristics | EDID (already read by the core) |
| Names, serial string, connection type and listed supported source modes | `root\wmi`: `WmiMonitorID`, `WmiMonitorBasicDisplayParams`, `WmiMonitorConnectionParams`, `WmiMonitorListedSupportedSourceModes` |
| Bits per colour, colour space, luminance range | `IDXGIOutput6::GetDesc1` |
| HDR and advanced colour state | CCD advanced colour information, the same facts as `AdvancedColorInfo` |

- `GetDesc1` can report defaults: "if ... the EDID has missing or invalid data", "the OS will
  provide some default values that correspond to a standard SDR display". A default is not a
  measurement, so the core marks values from an output with a missing or invalid EDID, or in a
  clone set, as `default`, never as `reported`. The values can also change while the system runs
  (the GetDesc1 page says so), so they are read again on display change and not cached across
  one. `IDXGIOutput6` "can identify only HDR displays" (see the
  [Advanced Color guide](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/high-dynamic-range)),
  so SDR advanced colour comes from the CCD or `AdvancedColorInfo` source.
- `WmiMonitorBrightness` is read only for internal panels. Microsoft documents that interface
  for integrated panels ("Implements a Windows Management Instrumentation (WMI) interface" in
  [Supporting brightness controls on integrated display panels](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/supporting-brightness-controls-on-integrated-display-panels)).
  **Inferred, unconfirmed:** Microsoft does not state that external monitors never appear in
  that class. The core treats a `WmiMonitorBrightness` instance for an external output as
  unconfirmed and never uses it to claim DDC/CI support.
- These facts do not authorize writes and are not evidence of DDC/CI support. No source says
  Windows exposes a DDC/CI support flag.
- The exact WMI and CCD names and the failure behaviour on machines where a class is missing are
  implementation work; WMI errors and a missing class give an absent fact, not a failure of the
  Monitors page.

### 3. DDC/CI feature support is probed one VCP code at a time

- The core detects support for a feature by one read of that code with
  `GetVCPFeatureAndVCPFeatureReply`. A successful read means the monitor answered for that
  code: `supported`. This is the only per-feature signal available without the capabilities
  string. **Inferred:** a successful read does not show that a write works or that the reported
  range is right, so `supported` never authorizes a write.
- A failed read yields `not_confirmed`, never `unsupported`. A failure can come from an invalid
  handle, a monitor that is off or waking, a transient bus error or a feature the monitor lacks,
  and Windows does not tell them apart in one call. Treating one failure as a proven absence
  would hide features. Whether and when repeated failures may be shown as "not supported" is
  open (see Open questions).
- Codes probed: those the Control area needs, starting with `0x10` brightness, `0x12` contrast,
  `0x60` input source, `0x62` volume, `0x14` colour preset and `0xD6` power mode. A new code is
  added to the list by a pull request that names the feature that needs it. A probe never reads
  a table code (the API says it "should not be a table control code") and never reads a code
  the list does not name.
- **A probe never writes.** It sends no `SetVCPFeature`, no save-settings command and no
  vendor-specific code.
- Reads are serialised per monitor instance on the existing bounded worker, one at a time, with
  a deadline per read and a bounded count per monitor. They run off the UI path and off the
  hot path of any journal write or restore. Pacing between reads, deadlines and counts are set
  at implementation from measurements ("about 40 milliseconds" is Microsoft's figure, not a
  guarantee). A probe never starts while an owned journal record is pending for that instance,
  and never inside a counted learning step other than the `0xD6` read that step already makes.
- Probes are demand-driven: when a feature list is first needed for an opted-in instance, and
  again on request, never at startup for every monitor. They respect the opt-in under
  [ADR 0011 §4](0011-monitor-capabilities.md#4-apply-authorized-modes-and-recover-owned-changes)
  ("Per-instance opt-in is mandatory for new management writes"); this ADR extends that opt-in
  to probe reads because a read still reaches the monitor. A monitor that is not opted in shows
  only the facts of section 2.
- A probe result is evidence about one instance, connection and epoch. The same epoch rules as
  ADR 0011 §1–§2 apply: a changed full EDID hash, a new connection or transport, or a known
  firmware, driver or on-screen-setting change makes the result unknown. It is stored as probed
  support, separate from advertised support, learned results, consent and write authorization
  (the separation ADR 0011 §1 already requires). It never counts toward a learning streak.
- **Limits of this safety claim.** **Inferred:** no source documents a kernel crash path for a
  single VCP read, so the risk is probably lower than for the capabilities request. No source
  says it is safe, and Microsoft's warning ("undefined monitor behavior") covers these calls
  too. The PowerToys "Max compatibility mode", which reads codes directly, documents black
  screens and unresponsive monitors but no crash. The probe is a bounded, owner-visible risk
  that the mitigations of section 5 limit, not a proof of safety.

### 4. Writes of new codes are out of scope

This ADR authorizes reads only. A write of a code beyond what
[ADR 0005](0005-mutation-journal.md) and [ADR 0011](0011-monitor-capabilities.md) already
cover (`0xD6` Off and On, and `0x10` for dim-only with its saved-value restore) needs its own
decision with its own recovery rule ([#80](https://github.com/Aristotelesqc/PowerTamer/issues/80)).
Microsoft warns that "some VCP codes can disable important functionality or put the monitor
into a state where the user cannot see the display image" ([About Monitor Configuration](https://learn.microsoft.com/en-us/windows/win32/monitor/about-monitor-configuration)),
and a write to input source or colour preset has no restore rule today. Until such a decision
is accepted, a `supported` probe result enables no control.

### 5. Safe sources and mitigations around probing

- **Safe sources stay.** The per-model quirks table and the user's declarations remain valid
  sources of advertised support under ADR 0011 §1. Probe results and the facts of section 2 are
  added to them. Without any source the answer stays Unknown.
- **Exclusion list.** The core embeds a list of monitor models (EDID manufacturer and product
  code) that are never probed and are shown as `excluded`. It is seeded with the two entries
  PowerToys ships: `LTM2C02` ([#47556](https://github.com/microsoft/PowerToys/issues/47556))
  and `GSM7714` ([#47968](https://github.com/microsoft/PowerToys/issues/47968)). Source:
  `BuiltInMonitorBlacklist.json` in PowerToys at the revision pinned by the
  [2026-12-12 audit](../research/2026-12-12-powerdisplay-comparative-audit.md). Those entries
  were added for the capabilities request. **Inferred:** whether those models also fail on a
  single VCP read is unknown. Excluding them from probes costs a missing feature list on two
  models and protects against an unknown, so the exclusion applies to probes too. Growing the
  list is a normal pull request that cites a public report.
- **Crash marker.** Before the first probe of a batch the core durably records a marker
  (before the call, atomically, like PowerToys' `discovery.lock` described in the audit). It
  clears the marker when the batch ends. An orphaned marker at the next start means the
  previous run may have crashed during probing: the core disables probing (not the Monitors
  page, not recovery) and tells the user, who re-enables it. **Verified limit:** such a marker
  cannot prevent the first crash, and a marker around a batch does not say which monitor
  caused it. This extends the marker idea in ADR 0011's storage rules (the open evidence-run
  marker); it does not replace it.
- Recovery under [ADR 0005](0005-mutation-journal.md) and
  [ADR 0012](0012-connector-scoped-monitor-recovery.md) never waits for, or depends on, a probe
  or the state of this marker.

### 6. Exactly what this ADR replaces in ADR 0011

Takes effect when this ADR is accepted. It does not wait for ADR 0011's replacement to ship.

**Replaced:**

- ADR 0011 §1, last bullet, second paragraph, first sentence: "Advertised support comes only from
  the v0.1 model quirks table or the user". Sources now also include the Windows facts of
  section 2 (not as DDC/CI support) and probe results (as probed support, section 3).
- ADR 0011 §1, same paragraph, second sentence, only the reads: "Learn DDC/CI behaviour through
  reads and writes of VCP `0xD6`, with `0x10` reads and writes limited to the dim-only mode
  under section 4". Reads of the codes named in section 3 above are allowed as support probes.
- ADR 0011 §2, the storage paragraph sentence "Put learned observations and advertised support
  from section 1 in their own versioned local file": probed support is stored there too, as a
  separate field (section 3).

**Survives:**

- ADR 0011 §1: the ban on the capabilities string (the first paragraph of that bullet);
  "Unknown without either source" becomes Unknown without any source; the separation of
  advertised support, observed behaviour, consent and write authorization; all identity,
  fingerprint, serial-supported, unit-probable and intermediary rules.
- Writes of `0xD6` and `0x10` exactly as in ADR 0011 §4, including the dim-only limit on `0x10`
  writes.
- ADR 0011 §2 learning rules (complete cycles, the three-observation streak, pacing, re-test),
  including its `0xD6` read-back use. A probe is not a learning observation.
- ADR 0011 §§3–5, storage and privacy, and the Rejected section.

AGENTS.md rules on machine-specific data apply: probe results hold model IDs, never serials,
raw EDID or device paths, and use the hashes and redaction of ADR 0011's storage rules.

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

## Consequences

- The Monitors page can show colour depth, HDR state, connection type, supported modes and
  luminance without DDC/CI, once the core slice for them lands.
- The Control area can list features after probes. A feature list from probes can be incomplete
  (`not_confirmed`) where a capabilities string would have been complete. That is the price of
  not requesting the string.
- A probe is a real read to the monitor. It can still hang or confuse a monitor that mishandles
  DDC/CI. The mitigations limit the exposure.
- The contract gains support states `supported`, `not_confirmed`, `excluded` and fact source
  codes. A contract change goes through [ADR 0006](0006-contracts-protocol-mock.md). The
  conformance mock simulates probe results and facts ([ADR 0022](0022-mock-profiles.md)), with
  scenarios for no DDC/CI, read-only, slow, failing and excluded monitors. Simulated monitors
  never reach a native call.
- User-facing text for the states is in message keys under
  [ADR 0003](0003-interface-language.md).

## Open questions

- Per-read deadline, pacing, maximum reads per monitor and how long a probe result stays valid
  without a trigger: set from measurements on real monitors at implementation.
- When may repeated failed reads be shown as "not supported" rather than `not_confirmed`, and
  what does the page say?
- Whether the core can attribute a crash to a monitor (for instance by marking a per-monitor
  marker before each probe) and add it to a local exclusion list automatically. PowerToys'
  batch-level marker does not attribute. Not decided here.
- Wording and flow when an orphaned marker disables probing, and how a user re-enables it.
- Whether single VCP reads are safe on the models in the exclusion list (`LTM2C02`, `GSM7714`),
  and on monitors behind docks, MST hubs, KVMs or USB-C adapters; the #47968 report used a
  USB-C to HDMI route.
- The exact CCD request and its availability on supported Windows 11 builds: its Microsoft Learn
  page was not found on 2026-12-15.
- Whether `WmiMonitorBrightness` ever lists an external monitor on the reference setup.
- Whether the probe list needs vendor-specific codes. Not decided; none is in scope.

## Alignment on acceptance

- `docs/adr/README.md` and `docs/adr/DECISIONS.md`: move this ADR from proposed to accepted.
- Add a dated `Partially superseded by` note to
  [ADR 0011](0011-monitor-capabilities.md) naming §1 (last bullet, second paragraph) and §2
  (storage sentence), with the surviving rules of section 6. ADR 0011 is not edited in this
  pull request.
- Update `docs/spec.md` (Monitors section) with the facts, the probe states and the ban, and
  `docs/core-pipe-mock.md` with the contract fields, in the implementing pull request.
