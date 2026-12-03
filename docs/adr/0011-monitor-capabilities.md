# ADR 0011: Discover and learn monitor capabilities per instance

- Status: proposed
- Date: 2026-12-03
- Builds on: [ADR 0004](0004-tier-state-machine.md) (sections 2, 3 and 9) and
  [ADR 0005](0005-mutation-journal.md) (accepted, minimal)
- Issues: [#16], [#18], [#19], [#80]

## Context

**The example that started PowerTamer.** On the owner's monitor, a DisplayPort hot-plug loop
after Windows turned the displays off made Explorer, DWM and the GPU container leak memory until
the PC crashed. Turning that monitor off before Windows did stopped the loop in the prototype.
The Monitors module exists to prevent this kind of behaviour and to give users finer per-monitor
power choices than Windows' global display timeout. Windows' handling is enough for most users,
so the module is optional and off by default under principle 9. [Guard prototype][prototype], [#16].

A solo maintainer with three monitors cannot validate a table for thousands of models. Behaviour
can vary with the cable, DisplayPort versus HDMI, the driver, a dock, on-screen settings such as
DisplayPort deep sleep, and what is plugged into the monitor's USB hub. A model entry cannot
distinguish a defective unit from a model trait. In one reference-PC test, software wake failed
and the owner had to press the monitor's power button, contradicting the embedded entry's
`ddc_wake_works = Yes`. Other cycles on the same instance did wake in software. [#16], [#80].

## Decision

### 1. Discover each monitor at runtime

- Use `EnumDisplayMonitors`, `GetMonitorInfoW` and
  `EnumDisplayDevicesW(..., EDD_GET_DEVICE_INTERFACE_NAME)` for the existing instance mapping.
  Use `GetNumberOfPhysicalMonitorsFromHMONITOR` and `GetPhysicalMonitorsFromHMONITOR` to obtain
  physical handles and `DestroyPhysicalMonitors` to release them. Retain ADR 0005's unambiguous
  device-interface identity rule, including during recovery.
- Read the DDC/CI capabilities string with `GetCapabilitiesStringLength` and
  `CapabilitiesRequestAndCapabilitiesReply`. Record whether it advertises VCP `0xD6` power,
  which values it lists for that code, and whether it advertises VCP `0x10` brightness. Keep the
  advertised values distinct from observed behaviour. Missing or malformed data leaves support
  unknown, and an advertised command still needs the relevant pre-write checks.
  [Capabilities string length][ddc-length], [capabilities reply][ddc-reply].
- Use `GetDisplayConfigBufferSizes` and `QueryDisplayConfig` to get display paths and read the
  target's `outputTechnology`. Use `DisplayConfigGetDeviceInfo`
  (`DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME`) to match the target's monitor device path to
  the instance. Retain the reported technology so that DisplayPort, HDMI, internal and confirmed
  virtual paths are distinguishable. An unresolved path or connector stays unknown.
  [Display paths][display-paths], [target identity][target-name], [output technology][technology].

### 2. Learn from normal use and an optional guided test

Store learned evidence locally in `monitors.json`, keyed by the unambiguous instance identity
and transport, with separate results for each off mode. For each relevant observation, retain
what happened, how it was observed (normal use or guided test), and when in UTC. Record durations
from a monotonic clock. A changed identity or transport starts fresh. A temporary disappearance
during an off/wake cycle is evidence for that cycle when the same instance and transport can
be confirmed. Invalidate evidence after a known connection or settings change that can affect it,
and let the user start learning again after changes Windows cannot see.

- Observe whether the monitor leaves the Windows device list after off and how long removal takes.
  Use arrival and removal evidence to identify repeated hot-plug cycles. Windows device-list
  disappearance is the observable proxy for loss of Hot Plug Detect (HPD).
- Use `GetVCPFeatureAndVCPFeatureReply` to check whether `0xD6` answers while off. Record the
  returned state and how long it takes for topology and available read-back to settle after off
  and wake. Verify the meaning of read-back values for each mode. For example, a hard-off
  command `5` can read back as `4`.
- Attempt software wake through `SetVCPFeature(..., 0xD6, 1)` during an authorized restore.
  Record whether wake succeeded, how long it took and whether the monitor settled. Credit
  success only when read-back confirms On or the guided test confirms the panel returned after
  the command without another wake source. A successful write or a reappearing path alone is
  insufficient. A completed attempt within a valid observation window may fail because the
  instance never becomes reachable for the wake command.
- The optional guided test can also record spontaneous re-wake, hub and peripheral availability,
  and recovery with the monitor's own power button. The user's declaration of what is plugged
  into the hub is a separate per-monitor setting. The test runs only with explicit consent for
  the selected mode and a recovery path independent of that hub. [#75], [#80].

Count at most one usable observation per off/wake cycle for each property. Three consecutive
usable observations with the same result establish **Yes** or **No** for that property and mode.
**Unknown** means there is not enough usable evidence. **No** means three completed observations
showed the behaviour was absent within the measured observation bound. The first contradiction
immediately changes a trusted result to **Unreliable**. Mixed usable results stay Unreliable
until three consecutive usable results agree again. Incomplete cycles, ambiguous mapping,
suspend or external interference do not count. Use elapsed observations to bound follow-up
checks. Observe on topology and power events, and use a bounded worker with one-shot deadlines
for signals without a suitable event. [ADR 0004](0004-tier-state-machine.md).

### 3. Run the monitor diagnostic in PowerTamer

The optional guided test on the Monitors page is the normal way for users to learn a monitor's
capabilities. The page explains one step at a time in plain words and says what should happen.
For example, “Lock the session and leave it alone for two minutes. The monitor should go dark.”
Then, “Move the mouse. The picture should come back.” The wait shown comes from the test's
actual deadline. [#52], [#80].

- The core runs the off and wake steps through authorized actions, measuring removal from the
  Windows device list, time to return and VCP read-back. It asks only about outcomes it cannot
  observe, such as whether the picture came back and whether Windows Hello worked.
  [ADR 0006](0006-contracts-protocol-mock.md).
- Save the measurements and user observations as learned capabilities with their provenance.
  Summarize them in plain words, for example, “This monitor loses its signal when off. Software
  wake worked three times out of three.” Let the user export the log filtered to the test for
  attachment to a GitHub issue.
- Keep “Turn the monitor on now” visible throughout the test with a reminder of the monitor's
  own power button. The CLI (`--opt-in`, `--list-monitors`, `--restore-owned` and related commands)
  is reserved for development and recovery.

### 4. Apply only authorized policies and modes

Explicit per-instance opt-in remains mandatory for new management writes, including guided
tests. ADR 0005's console, identity, gate, journal and ownership checks apply. Yield display
control during a live remote-stream lease, honour display-required and presentation inhibitors
for new off actions, and leave explicit sleep and hibernation to Windows. Turning management
off stops new actions and observation work, releases its power request, and reconciles owned
changes under the journal. [#92], [ADR 0004](0004-tier-state-machine.md).

- Once a user opts in, prefer standby (`0xD6 = 4`) when wake behaviour is unknown and there is
  sufficient evidence that the monitor supports standby and that it is safe for the user's inputs.
  Fall back to Windows handling when no mode qualifies. Permit hard off (`0xD6 = 5`) only with
  trusted software wake evidence from hard-off cycles on that instance and transport, or after
  the user explicitly accepts the risk for that mode and instance for the session. Standby
  wake evidence cannot clear the hard-off gate. When software wake proves unreliable, explain
  in plain words that the screen may stay dark and document the monitor's power button as the
  fallback. Keep wake-at-lock-screen a per-monitor choice.
- Offer per-monitor timeouts within the Windows timeout and a separate **off before Windows at
  lock** option for any eligible opted-in monitor. Read the active AC/DC display and lock-screen
  timeouts when needed using `PowerGetActiveScheme`, `PowerReadACValueIndex` and
  `PowerReadDCValueIndex`. A Windows timeout of Never gives the pre-emptive policy no deadline.
  Preventing a hot-plug loop is one reason to choose the option. Leave unowned monitors that
  already report a non-On state alone, including on Windows display-off. [#19].
- Off modes are power off, standby, dim only (write VCP `0x10` to zero and restore the saved
  brightness), do nothing (Windows handles it), and cut the video signal (detach the output and
  restore the saved topology using `QueryDisplayConfig` and `SetDisplayConfig`, subject to
  verification). Apply only modes compatible with observed hub behaviour and declared device
  needs. Preserve a working keyboard or mouse independent of any hub that may lose power.
- **Hold duration is a per-monitor setting (owner decision).** For dim only and cut signal, the
  user chooses whether the display hold stays active for the whole lock, or ends after a chosen
  delay and hands the displays back to Windows' own display-off. The default is to stay active,
  since a user picks these modes to keep hub devices such as a Windows Hello webcam powered. The
  settings explain the trade-off: handing back saves more power, but hub devices are no longer
  ready at once. [#80]
- To prevent Windows from turning the displays off globally, dim only and cut signal use a
  display-wide hold through `PowerCreateRequest` and `PowerSetRequest(PowerRequestDisplayRequired)`.
  Explain its effect on unmanaged monitors and require a separate choice before holding them on.
  Release the request using `PowerClearRequest` and `CloseHandle` on unlock, pause, disable,
  quit or display yield. Brightness and topology changes require ownership and journaled
  restoration before those modes ship. [#80].

### 5. Retire the table after v0.1.0

The v0.1.0 build keeps the existing behaviour for the owner's already opted-in instance,
including its off-before-Windows policy and configured lock-screen wake. The learned model
replaces that implementation only after the replacement is verified on the owner's instance.
Carry forward explicit instance settings and pending journal records. At migration, let the
existing user confirm the equivalent pre-timeout policy and relearn on first use through normal
operation or the guided test, with explicit risk acceptance for any hard-off trial before
trusted wake evidence exists. Start the learned record empty. The legacy row lacks the
per-cycle provenance required to seed it. Remove `quirks.rs` and its embedded row when the
learned implementation lands. Future user-editable hints may guide testing only. They confer
no authorization to enable a policy or send a command.

## Supersedes

This ADR replaces the per-model quirk capability fields in ADR 0005 (listed in section 7) and
the model-based authorization exceptions in section 1. Section 2's journal and gate still apply,
as do section 7's distinction between command and read-back and its verification outcomes.
Per-instance evidence also replaces the quirks-table reference for HPD in ADR 0004 and the
quirks-table design in the spec's principles and Monitors section.

## Rejected

- **Shared per-model table.** The maintainer cannot validate the combinations in use, and a
  model match can conceal a unit fault or an unreliable wake path.
- **Community table as the source of truth.** Reports are useful leads for testing. They cannot
  establish safe behaviour on the user's instance and connection.
- **Transport-agnostic records.** The same unit can behave differently on DisplayPort and HDMI.
  Reusing a wake result across those paths can leave a screen dark.

## Consequences

- A newly encountered monitor can suggest opt-in based on discovery. Safe automatic choices grow
  with local evidence and shrink after a contradiction. No model identifier authorizes a write.
- [#18] is superseded. A new sub-issue of [#16] will track per-instance learned capabilities,
  migration and removal of the table.

## Claims to verify

- Check path-to-handle mapping on clones, docks and multi-monitor handles, including how
  `QueryDisplayConfig` and `DisplayConfigGetDeviceInfo` report virtual and indirect outputs.
- Verify whether `WM_DISPLAYCHANGE` and `WM_DEVICECHANGE` (via
  `RegisterDeviceNotificationW` for `GUID_DEVINTERFACE_MONITOR`), checked against
  `CM_Get_Device_Interface_List_SizeW` and `CM_Get_Device_Interface_ListW` with
  `CM_GET_DEVICE_INTERFACE_LIST_PRESENT`, reliably distinguish device removal from an
  inactive output. Verify bounds for read-back, wake and settling, including missing devices
  and contradictory cycles on DisplayPort and HDMI.
- Verify capability-string omissions against observed DDC/CI support, and verify brightness
  restoration, topology restoration with `SetDisplayConfig`, and the effect of a
  display-required request on sleep and other outputs. Verify `DEVPKEY_Device_ContainerId`
  before using it to suggest hub wiring. [#80].

## Open questions (for the owner)

None.

[#16]: https://github.com/Aristotelesqc/PowerTamer/issues/16
[#18]: https://github.com/Aristotelesqc/PowerTamer/issues/18
[#19]: https://github.com/Aristotelesqc/PowerTamer/issues/19
[#52]: https://github.com/Aristotelesqc/PowerTamer/issues/52
[#75]: https://github.com/Aristotelesqc/PowerTamer/issues/75
[#80]: https://github.com/Aristotelesqc/PowerTamer/issues/80
[#92]: https://github.com/Aristotelesqc/PowerTamer/pull/92
[prototype]: ../../prototypes/pa278qv-guard/
[ddc-length]: https://learn.microsoft.com/en-us/windows/win32/api/lowlevelmonitorconfigurationapi/nf-lowlevelmonitorconfigurationapi-getcapabilitiesstringlength
[ddc-reply]: https://learn.microsoft.com/en-us/windows/win32/api/lowlevelmonitorconfigurationapi/nf-lowlevelmonitorconfigurationapi-capabilitiesrequestandcapabilitiesreply
[display-paths]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-querydisplayconfig
[target-name]: https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_target_device_name
[technology]: https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ne-wingdi-displayconfig_video_output_technology
