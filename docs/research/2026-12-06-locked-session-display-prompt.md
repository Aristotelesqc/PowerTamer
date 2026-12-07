> Prompts given to Gemini 4 Neon (Deep Research) for
> [the locked-session display report](2026-12-06-locked-session-display.md). Revision 1 answers
> the coordinator's prompt below. The prompts for revisions 2 and 2.1 were GPT-6.2's two peer
> reviews, copied below from the comments that archive them on
> [pull request #166](https://github.com/Aristotelesqc/PowerTamer/pull/166), without the archive
> note at the top of each comment. Revision 2.1 is the version kept in the repository.

## Prompt for revision 1

```text
# Research: what Windows 11 does with displays in a locked session

I maintain an open-source Windows 11 power manager. One feature turns external monitors off
through DDC/CI (VCP 0xD6) a short time after the user locks the session, because some monitors
wake each other in a loop when Windows only blanks them. I must decide whether this lock-time
Off should yield when another application asks Windows to keep the display on. I need facts,
not opinions, about Windows 11 behaviour.

## Questions

1. **Timeline after a lock.** On Windows 11 (23H2, 24H2, 25H2), after `LockWorkStation` or
   Win+L, what happens to each display, step by step? The primary display shows the lock screen
   (LogonUI). What happens to the secondary displays: are they blanked (black image, still
   powered), put in DPMS standby, or detached from the desktop? After how long, and which setting
   controls it (`VIDEOCONLOCK`, "Console lock display off timeout", the normal display timeout)?
   Does this differ between Modern Standby (S0 low power idle) and S3 systems, and between AC
   and battery?
2. **Application display requests while locked.** Does an application's display-required request
   (`SetThreadExecutionState(ES_DISPLAY_REQUIRED | ES_CONTINUOUS)` or
   `PowerSetRequest(PowerRequestDisplayRequired)`) still prevent the display from turning off
   while the session is locked? Does Windows ignore, honour or partly honour it? Same question
   for system-required and away-mode requests, and for presentation mode / full-screen apps
   (`QUNS_PRESENTATION_MODE`, `QUNS_RUNNING_D3D_FULL_SCREEN`).
3. **Can anything be shown while locked?** Apart from the lock screen itself (background,
   Spotlight, slideshow, widgets/"lock screen status"), can an application render anything
   visible on any display while the session is locked? What about secondary displays?
4. **Notifications.** Which power and session notifications fire during the lock and when the
   displays go dark: `GUID_CONSOLE_DISPLAY_STATE`, `GUID_MONITOR_POWER_ON`,
   `GUID_SESSION_DISPLAY_STATUS`, `GUID_SESSION_USER_PRESENCE`, `WTS_SESSION_LOCK`? Do they fire
   for blanking, for DPMS standby, or both?
5. **Other features that change the timing:** presence sensing (wake on approach, lock on
   leave, dim when looking away), Dynamic Lock, screen saver settings, the "Turn off my screen
   after" setting, Remote Desktop and fast user switching, and Group Policy or MDM settings that
   affect display timeouts while locked.
6. **Observing other applications' requests.** Is there a documented API that a non-elevated
   process can use to learn that another process holds a display-required request (the data
   `powercfg /requests` shows, which needs elevation)? If not, what can a non-elevated process
   learn, and how reliably?

## How to answer

- Prefer Microsoft documentation (Learn, Windows hardware docs, power and Modern Standby docs,
  Win32 API pages) and Microsoft engineers' posts. Use third-party sources only when Microsoft is
  silent, and say so.
- For every claim, give the source URL and a confidence grade: **documented** (Microsoft states
  it), **reported** (credible third-party measurement or a reproducible bug report), **anecdotal**
  (forum posts), or **unknown**. Name the Windows version each source applies to.
- Say plainly where sources disagree or where the answer is unknown. Do not fill gaps with
  guesses.
- Finish with a short test protocol that a developer can run on one Windows 11 PC with two
  monitors to settle each **unknown** or **anecdotal** point (what to run, what to observe, what
  each outcome means).
- Write in English. Put the complete report in the answer.
```

## Prompt for revision 2 (GPT-6.2 peer review of revision 1)

```text
# Peer Review: Windows 11 Display Behavior in a Locked Session

**Reviewer:** OpenAI GPT-6.2  
**Recommendation:** Accept with revisions  
**Project:** PowerTamer (Rust, Win32, Windows 11)

The report provides valuable research into locked-session display behavior, particularly the interaction between VIDEOCONLOCK, application power requests, Modern Standby, physical monitor state, and non-elevated observability.

Several key sources have been independently verified. However, some conclusions exceed the evidence, important documented APIs are missing, and the experimental protocol needs methodological corrections.

Please independently evaluate the following review, verify the additional sources, and produce a complete Revision 2. Where you disagree, explain why and provide supporting evidence.

Do not merely accept the reviewer's assertions. Preserve the substantive findings of the original report and resolve disagreements through evidence.

## 1. Evidence classification and consistency with previous PowerTamer research

Adopt the five-level evidence taxonomy already established in PowerTamer's previous Windows platform architecture research:

- **DOCUMENTED CONTRACT:** Explicit API requirements, guarantees, or normative specifications.
- **DOCUMENTED IMPLEMENTATION:** Documented Windows architecture or current implementation behavior without equivalent contractual guarantees.
- **OBSERVED:** Empirical evidence from identifiable hardware, software, engineering reports, or user reports.
- **INFERRED:** Conclusions reasonably derived from evidence but not directly established.
- **UNKNOWN:** Unresolved or insufficiently supported claims.

Within OBSERVED, distinguish controlled measurements, engineering implementation records, and anecdotal reports.

Microsoft Q&A responses, PowerToys issue reports, source-code comments, and Windows SDK comments must not automatically be classified as universal Windows API contracts.

Documentation silence is not a documented negative guarantee. Use wording such as "No documented API was identified" when reporting a negative research result.

Maintain consistency with the previous PowerTamer report, *Windows 11 Display, Power, Task Scheduler, and Tray Architecture Research for PowerTamer (Revision 2.1)*, particularly regarding HPD, DDC/CI reachability, native display wake, power-request lifetimes, and experimental proportionality.

## 2. PowerToys Awake: preserve the findings but qualify their scope

I independently verified:

- https://github.com/microsoft/PowerToys/issues/49386
- https://github.com/microsoft/PowerToys/pull/49388
- https://github.com/microsoft/PowerToys/issues/51529
- https://github.com/microsoft/PowerToys/pull/51880
- https://github.com/microsoft/PowerToys/releases
- https://learn.microsoft.com/en-us/windows/powertoys/awake

These are highly relevant implementation references.

The historical Awake behavior, the subsequent removal of ES_DISPLAY_REQUIRED while locked, and the addition of a configurable locked-screen display behavior establish that application display requests can affect locked-session display behavior on observed Windows 11 configurations.

However:

- They do not establish that every Windows 11 configuration honors the requests identically.
- Awake's implementation decisions must not be confused with Windows platform restrictions.
- The Modern Standby caveat in the release notes is product documentation, not a complete description of the Windows kernel's arbitration rules.
- Issue #51529 explicitly states that the reporter had not confirmed that background tasks stopped. The earlier SleepStudy showed an ongoing power request throughout a Screen Off interval without a separate Sleep segment.

Do not equate monitor extinction, Screen Off, system sleep, DAM suspension, and interruption of background tasks.

Inspect the relevant PowerToys source changes, preferably pinned to commits or release tags, and distinguish release dates, PR merge dates, preview availability, and currently published documentation.

Also investigate the related PowerToys issue:

https://github.com/microsoft/PowerToys/issues/48965

Determine its actual evidentiary value without treating a feature request as a controlled test.

## 3. Non-elevated observability: make this a central research question

The research concerning CallNtPowerInformation(SystemExecutionState) is particularly important and should receive highest experimental priority.

Microsoft documents that its returned ULONG may contain ES_SYSTEM_REQUIRED, ES_DISPLAY_REQUIRED, and ES_USER_PRESENT:

https://learn.microsoft.com/en-us/windows/win32/api/powerbase/nf-powerbase-callntpowerinformation

The cited Stack Overflow answer reports that only ES_SYSTEM_REQUIRED appeared to react to the author's per-thread execution-state changes:

https://stackoverflow.com/questions/71604444/how-to-get-the-thread-execution-state

This is a useful but limited observation from March 2023, without sufficient platform information to generalize to Windows 11 23H2–25H2.

Investigate whether any additional implementations, engineering reports, or public tests establish the current behavior of SystemExecutionState.

Distinguish:

- Requests made through SetThreadExecutionState.
- Requests made through PowerCreateRequest/PowerSetRequest.
- Requests from the observing process versus other processes.
- System-wide versus session-specific aggregation.
- Requested state versus effective OS enforcement.
- Behavior under ALLOWDISPLAY and per-caller request overrides.
- Behavior while unlocked, locked, and disconnected.
- Visibility of multiple simultaneous requests and the removal of the last request.

Do not treat the absence of ES_DISPLAY_REQUIRED in the returned mask as proof that no competing display request exists unless its completeness has been established.

### Privileged enumeration

The reverse-engineering project:

https://github.com/diversenok/Powercfg

explicitly describes GetPowerRequestList as requiring administrative rights and enumerating outstanding non-PLM requests, including requests that are not currently affecting the system.

This distinction is architecturally important.

Even an exact enumeration of outstanding requests is not necessarily an authoritative prediction of effective display policy.

Distinguish:

1. Application intent.
2. Registered power request.
3. Currently effective power request.
4. Logical OS display state.
5. Physical per-monitor state.

Do not present undocumented Native API structures as supported Windows interfaces.

Qualify ETW privilege requirements according to controller, consumer, provider/session ACLs, and authorized group membership. Microsoft documents configurable ETW access permissions:

https://learn.microsoft.com/en-us/windows/win32/api/evntcons/nf-evntcons-eventaccesscontrol

Also distinguish an ETW event stream from a complete snapshot of requests that may have existed before tracing started.

Microsoft's StartTrace documentation explicitly cautions against unnecessary cross-process tracing on customer machines:

https://learn.microsoft.com/en-us/windows/win32/api/evntrace/nf-evntrace-starttracew

A permanent privileged service or undocumented Native API dependency must remain optional and exploratory, justified only by a concrete product requirement that cannot reasonably be satisfied otherwise.

## 4. Missing documented API: querying current session lock state

Add a dedicated analysis of:

- WTSQuerySessionInformationW.
- WTSSessionInfoEx.
- WTSINFOEX_LEVEL1_W.SessionFlags.
- WTS_SESSIONSTATE_LOCK.
- WTS_SESSIONSTATE_UNLOCK.
- WTS_SESSIONSTATE_UNKNOWN.

Sources:

https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/nf-wtsapi32-wtsquerysessioninformationw

https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/ne-wtsapi32-wts_info_class

https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/ns-wtsapi32-wtsinfoex_level1_w

This is relevant when PowerTamer starts after a session has already been locked or misses notifications during suspension or process interruption.

Investigate access from an ordinary non-elevated Win32 process querying its own local session.

Recommend an event-driven model with initial-state reconciliation and resume reconciliation, rather than permanent polling.

Account for session transitions that may occur between notification registration and the initial snapshot. Distinguish an unknown or failed query from an unlocked session.

Also investigate:

- Session identity and notification filtering.
- Registration and unregistration lifecycle.
- Initial state availability from power-setting notifications.
- Reconciliation following resume, Fast User Switching, and session reconnection.

## 5. Display timeout policy and override semantics

VIDEOCONLOCK and VIDEOIDLE are confirmed as separate configurable timeouts:

https://learn.microsoft.com/en-us/troubleshoot/windows-client/shell-experience/monitor-powers-off-when-pc-locked

Retain the 60-second default, but avoid depicting it as the sole determinant of physical monitor extinction.

Distinguish configured timeout, effective policy, physical display behavior, user input, other timers, and application requests.

The meaning of VIDEOCONLOCK = 0 should be separated from stronger claims about indefinite display persistence. Disabling one timeout does not disable every other mechanism that can extinguish the display or suspend the system.

### Correction: powercfg /requestsoverride is officially documented

The report describes this functionality primarily through anecdotal references. Microsoft explicitly documents its syntax, caller types, and request types:

https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/powercfg-command-line-options#requestsoverride

Promote this functionality to the appropriate documented classification while retaining uncertainties about actual enforcement and interactions with other policies.

Also retain the documented ALLOWDISPLAY setting:

https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/display-settings-allow-display-required-policy

Distinguish stored power-plan settings from effective policy. Investigate whether PowerReadACValueIndex and PowerReadDCValueIndex reflect policy-enforced values or merely the selected scheme's configuration.

PowerTamer should not automatically modify or override third-party power requests or system policies merely to implement its own display behavior.

## 6. Modern Standby and power-request semantics

Use the exact documented limitation from PowerSetRequest:

On Modern Standby systems on DC power, SystemRequired and ExecutionRequired requests terminate five minutes after the system sleep timeout expires.

https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powersetrequest

The WDK POWER_REQUEST_TYPE page and Modern Standby No-CS documentation use broader wording:

https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/ne-wdm-_power_request_type

https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/prepare-software-for-modern-standby

Distinguish those descriptions rather than extending the precise Win32 SystemRequired/ExecutionRequired rule to every power-request type.

Keep separate:

- Display-required behavior.
- System-required behavior.
- Execution-required behavior.
- Away mode.
- Screen Off.
- No-CS.
- DAM suspension.
- Sleep and DRIPS residency.

Distinguish automatic idle sleep from explicit user-initiated sleep and policy overrides.

Do not assume that holding SystemRequired and holding ExecutionRequired produce identical outcomes on Modern Standby.

### Chromium and Firefox findings

Mozilla Bug 2034162 is verified:

https://bugzilla.mozilla.org/show_bug.cgi?id=2034162

It reports Chromium's conclusion that DisplayRequired alone works correctly on Windows 11 and later, unlike certain Windows 10 configurations.

The same report states that the original issue was rare and not reliably reproducible.

Inspect the linked Chromium implementation and original issue directly. Preserve this as important implementation evidence, without treating it as a universal Windows 11 guarantee or evidence specific to locked sessions.

Test DisplayRequired alone separately from DisplayRequired plus SystemRequired.

Also distinguish the foreground lifecycle of packaged WinRT/UWP DisplayRequest from its behavior in ordinary unpackaged desktop applications. Do not assume identical lifecycle enforcement without evidence.

### Screensaver documentation

The fact that SetThreadExecutionState and PowerRequestDisplayRequired have different documented screensaver semantics does not establish a documentation contradiction: these are different APIs.

Distinguish prevention of automatic screensaver activation from stopping an already-running screensaver.

## 7. Five-second pre-standby observation

The OSR report has been independently verified:

https://community.osr.com/t/display-powers-off-5-seconds-before-modern-standby-entry-on-lock-what-triggers-it/60091

Preserve its complete ten-point measured dataset.

However:

- The observations come from a single Intel Windows 11 Modern Standby laptop on AC power.
- The thread did not receive a technical answer confirming the underlying mechanism.
- Event 506 must not automatically be equated with DAM suspension, actual processor sleep, or DRIPS residency.
- Skipped Event 566 identifiers do not independently prove the existence of a particular undocumented intermediate state.
- Failure to find an Event Log entry does not establish the absence of an OS notification or ETW event.

Investigate the potential relationship to documented display-off grace periods, Modern Standby phases, and presence-sensing timing.

Microsoft documents a separate five-second pre-lock display-off mechanism for Lock on Leave:

https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/sensors-presence-lock-on-leave

Do not infer that these mechanisms are identical solely because their durations coincide.

Clarify the precise definition of physical screen-off, logical session display-off, Event 506, Screen Off, Sleep, DAM, and DRIPS.

## 8. Desktop security, LockApp, and secondary-monitor behavior

Preserve the conflicting evidence regarding the LockApp curtain and the Winlogon secure desktop.

Do not elevate third-party descriptions into guaranteed Windows 11 behavior.

OpenInputDesktop success does not identify the desktop as Default, and ERROR_ACCESS_DENIED does not independently prove that the desktop is Winlogon.

Where access is permitted, inspect the desktop's name using GetUserObjectInformation with UOI_NAME.

Sources:

https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-openinputdesktop

https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getuserobjectinformationw

Ensure CloseDesktop is called for acquired handles.

Distinguish:

- Desktop security and access permissions.
- Window Z-order restrictions.
- Session 0 isolation.
- Interactive session membership.
- Physical monitor topology.
- The ability to draw visible content above the lock screen.

LocalSystem permissions alone do not establish that a Session 0 service can render into the interactive user's secure desktop.

Assigned Access kiosks, accessibility tools, secure screensavers, GPU spanning, and OS-mediated notifications must remain separate scenarios rather than general-purpose mechanisms for ordinary desktop applications to render while locked.

Do not recommend bypassing Windows lock-screen security.

The documented IDXGISwapChain::SetFullscreenState failure conditions establish limitations on entering fullscreen, not a complete proof of every already-fullscreen application's behavior upon locking.

https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-idxgiswapchain-setfullscreenstate

Similarly, WDDM power-transition documentation does not establish the exact signal transmitted to every secondary monitor during Win+L.

https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/d3dkmddi/ns-d3dkmddi-_dxgkarg_commitvidpn_flags

Keep black pixel output, signal loss, physical standby, HPD deassertion, logical path detachment, and monitor disappearance distinct.

Use "DP Hot-Plug Detect" and "Human Presence Detection" explicitly where necessary to avoid ambiguity between the two meanings of HPD.

## 9. Notifications and observability

The report correctly identifies GUID_SESSION_DISPLAY_STATUS as the preferred signal for interactive user-mode applications.

Source:

https://learn.microsoft.com/en-us/windows/win32/power/power-setting-guids

However, its documented semantics do not establish a universal notification order or exact notification latency relative to WTS_SESSION_LOCK, physical panel extinction, or VIDEOCONLOCK.

An Off notification establishes a logical session display-state observation, not:

- That every physical monitor is off.
- That no display request exists.
- That every request was rejected or released.
- That DDC/CI is unreachable.
- That the system entered sleep.

Similarly, an absent Off notification does not establish the existence of a competing display request.

Treat GUID_CONSOLE_DISPLAY_STATE, GUID_MONITOR_POWER_ON, GUID_SESSION_DISPLAY_STATUS, and GUID_SESSION_USER_PRESENCE according to their documented scopes.

Use GUID_SESSION_DISPLAY_STATUS as the primary production candidate. Other subscriptions may be useful for diagnostic comparisons.

Clarify the distinction between the WM_POWERBROADCAST notification mechanism and the callback-based PowerSettingRegisterNotification API, including any documented initial-state behavior.

GetLastInputInfo is session-specific and its tick count is not guaranteed to be monotonically increasing:

https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getlastinputinfo

Do not use input inactivity or user presence as a substitute for a session lock-state query.

## 10. Architectural implications: Windows arbitration versus direct DDC/CI control

Add an explicit architectural analysis of three possible display-control strategies:

1. **Follow Windows arbitration:** Wait for the OS session display-off notification before initiating any additional monitor-specific action.
2. **Conditional early extinction:** Allow PowerTamer to initiate DDC/CI extinction before the Windows timeout only when sufficiently reliable evidence supports doing so.
3. **Explicit forced extinction:** Allow direct monitor control according to an explicitly selected user policy, acknowledging that this may override other applications' display intentions.

These are research alternatives, not requested implementation decisions.

Explain that direct DDC/CI commands may bypass normal Windows display-power arbitration.

If PowerTamer cannot reliably observe competing display requests, it must represent that limitation explicitly. UNKNOWN must not silently become "no competing request."

A privileged request-enumeration helper would not automatically solve the distinction between requested and effective policy, nor prevent races between observing a request list and issuing a monitor command.

Prioritize the nominal local desktop scenario. Do not introduce services, undocumented interfaces, permanent ETW tracing, or complex policy engines without demonstrated engineering need.

## 11. Correct and strengthen the experimental protocol

The proposed protocol is useful but cannot resolve every open question on a single dual-monitor PC.

Separate:

- Reference desktop testing on the actual PowerTamer development machine.
- Traditional Sleep (S3) testing, where available.
- Modern Standby testing on AC.
- Modern Standby testing on DC.
- Optional feature-specific and multi-session testing.

Document the exact OS build, GPU driver, sleep model, monitor model, firmware, connection type, power source, and relevant policy settings.

### Measurement methodology

Use a separate non-elevated observer and independently controlled request-producing processes.

Log:

- Monotonic high-resolution timestamps and correlated wall-clock timestamps.
- Exact session ID and lock state.
- API success/failure and the appropriate native error code.
- NTSTATUS values for CallNtPowerInformation.
- Win32 errors only where GetLastError is defined.
- Actual request acquisition and release times.
- Logical session display notifications.
- CCD/PnP snapshots at relevant transitions.
- Independent physical monitor observations.

Use QueryDisplayConfig and relevant PnP evidence rather than treating an EnumDisplayDevices count as proof of HPD state.

Treat monitor LEDs, backlight, and OSD messages as indirect physical observations, not direct measurements of electrical video sync or HPD.

Avoid permanent one-second polling and synchronous disk writes in the baseline experiment. Include an instrumentation-free or minimally instrumented control run to detect observer-induced changes in sleep behavior.

Use bounded polling only for the specific experiments that require it.

Account for logger suspension by DAM, delayed callbacks, and gaps in the observation timeline. A gap in application logging does not independently establish system sleep.

### Power-request matrix

Include a no-request baseline and isolated tests of:

- ES_DISPLAY_REQUIRED.
- ES_SYSTEM_REQUIRED.
- Their combination, with ES_CONTINUOUS as appropriate.
- PowerRequestDisplayRequired.
- PowerRequestSystemRequired.
- PowerRequestExecutionRequired.
- Relevant combinations, without silently adding ExecutionRequired to the Modern Standby arm.

Test acquisitions before locking, after locking, and after observed display-off.

Do not assume the displays will be off at a fixed T+25 seconds.

For SetThreadExecutionState, preserve the owning thread and clear the flags on that same thread.

For PowerSetRequest, balance successful acquisitions with PowerClearRequest and CloseHandle.

Use finite test lifetimes, repeated trials, and isolated cleanup.

Validate SystemExecutionState against requests created by another process. Compare against appropriately authorized powercfg /requests snapshots and, when justified, bounded PwrTest or ETW traces.

Sources:

https://learn.microsoft.com/en-us/windows-hardware/drivers/devtest/pwrtest-requests-scenario

https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-setthreadexecutionstate

https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powersetrequest

### DDC/CI safety and observer effects

Apply the findings from the previous PowerTamer research:

- DDC/CI reads may perturb standby.
- A read-only DDC/CI operation is not necessarily non-invasive.
- VCP 0xD6 = 0x04 is not universally recoverable.
- VCP 0xD6 = 0x05 must not be part of the default test sequence.
- Potentially unrecoverable monitor power commands require physical recovery access and explicit tester authorization.
- Avoid unnecessary capability-string queries because of the documented Windows kernel BSOD hazard.

Separate no-DDC control trials from DDC/CI experiments.

### Settings restoration

Before modifying any configuration, record the original active power scheme, AC/DC values, setting visibility attributes, screensaver configuration, slideshow settings, presence settings, and any other modified policies.

Restore the actual original values, not factory defaults.

A temporary test power scheme may be preferable where supported.

Ensure all diagnostic handles, temporary tasks, power requests, traces, and other test artifacts are cleaned up.

## 12. Consolidate experimental priorities

Reorganize the eight existing test groups into a prioritized research backlog:

### Tier 1: Core engineering questions

- Reliable non-elevated observation of competing display requests.
- Current session lock-state initialization and reconciliation.
- Lock-to-display-off event chronology.
- Secondary-monitor physical behavior and logical topology continuity.
- Display-required behavior before and after lock.
- Native wake behavior after locked display-off.

### Tier 2: Platform-specific validation

- Modern Standby AC/DC enforcement and request expiration.
- Presence sensing.
- VIDEOCONLOCK = 0 interactions with other timers.
- Relevant DDC/CI notification and recovery behavior.

### Tier 3: Conditional investigations

- Presentation Mode and fullscreen edge cases.
- Lock-screen slideshow and secure screensavers.
- Fast User Switching and RDP.
- LockApp versus LogonUI internals beyond what PowerTamer actually needs.
- Privileged helpers and undocumented request enumeration.

Preserve useful experiments, but do not imply they all block development.

Integrate these investigations with the monitor-lifecycle, resident-process performance, and platform-compatibility campaigns established by the previous PowerTamer research, rather than creating redundant diagnostic infrastructure.

## 13. Mandatory embedded diagrams, charts, and comparison tables

The final report must be fully extractable into a single GitHub-compatible Markdown file.

Generate all diagrams and charts as native Mermaid fenced code blocks embedded in the document.

Do not use generated images, externally hosted graphics, Gemini-specific chart widgets, or proprietary rendering components.

Use native Markdown tables for detailed comparative data. Mermaid diagrams may additionally summarize decision matrices and relationships, but must not replace precise tabular evidence.

Include at least the following visualizations.

### Diagram A: Locked-session event timeline

Use a Mermaid sequence diagram or equivalent.

Distinguish:

- LockWorkStation initiation.
- Confirmed session lock.
- Lock-screen/sign-in UI.
- Secondary-monitor behavior, explicitly marked unknown where necessary.
- Configurable VIDEOCONLOCK.
- Logical display-state notifications.
- Physical panel state.
- Potential HPD/topology changes.

Do not establish a guaranteed temporal ordering where the sources do not establish one.

### Chart B: Reported five-second pre-standby offset

Use Mermaid xychart-beta if supported by the target GitHub renderer, otherwise use a Mermaid-compatible alternative and preserve the complete raw data table.

Include both reported series:

| VIDEOCONLOCK (s) | Physical display-off (s) | Reported standby event (s) |
|---:|---:|---:|
| 1 | 1 | 1 |
| 2 | 2 | 2 |
| 3 | 3 | 3 |
| 4 | 4 | 4 |
| 5 | 5 | 5 |
| 6 | 1 | 6 |
| 7 | 2 | 7 |
| 10 | 5 | 10 |
| 20 | 15 | 20 |
| 60 | 55 | 60 |

Clearly identify the single-machine OSR source and the OBSERVED classification.

Do not imply interpolation, population-level statistics, or a universal Windows timing formula. If the x-axis is categorical, explicitly identify it as such.

### Diagram C: S3 versus Modern Standby

Represent:

- Display-off.
- Separate system sleep timeout.
- No-CS.
- AC/DC request handling.
- Software quiescing.
- DAM suspension.
- Sleep and DRIPS.
- Resume and reconciliation.

Distinguish documented phases from uncertain platform-specific behavior. Do not hardcode typical phase durations as universal guarantees.

### Diagram D: Power-request arbitration and observability

Represent the relationships between:

- Application intent.
- Power-request APIs.
- Registered requests.
- Windows policies and overrides.
- Effective OS arbitration.
- SystemExecutionState.
- Privileged request enumeration.
- ETW observations.
- Session display notifications.
- Physical monitor state.

Show which relationships are documented, observed, inferred, or unknown.

Explicitly represent the difference between following Windows arbitration and issuing a direct DDC/CI command.

### Diagram E: Experimental and architectural decision tree

Show how the result of SystemExecutionState testing could influence PowerTamer's available display-control strategies.

Include separate branches for:

- Reliable observable display-request state.
- Incomplete or platform-dependent observation.
- No reliable observation.
- Explicit user-authorized forced display control.

Do not translate unavailable information into permission to override other applications.

### Mandatory comparison tables

Preserve and correct the existing tables and include consolidated tables for:

- Power-request API behavior while unlocked and locked.
- S3 versus Modern Standby, AC versus DC.
- Non-elevated versus privileged observability.
- Notification semantics and limitations.
- Relevant power policies and configuration settings.
- Experimental priorities, required hardware, unresolved questions, and possible design consequences.

### Visual consistency and portability requirements

- Use standard GitHub-compatible Mermaid syntax.
- Embed raw Mermaid source directly in the Markdown.
- Keep diagrams readable in light and dark themes.
- Include legends, evidence classifications, and captions where necessary.
- Avoid excessively dense single diagrams; split them when useful.
- Do not introduce factual claims exclusively through diagrams.
- Every quantitative value must also appear in the report text or a sourced table.
- Do not use visual arrows or grouping to imply unsupported causal guarantees.
- Escape pipe characters inside Markdown table cells.
- Preserve identifiers, GUIDs, API signatures, formulas, and complete source URLs.
- Remove all Gemini-specific citation artifacts, including span markers.
- Provide the actual raw Markdown, not merely a rendered report.

## 14. Source verification and final deliverables

Verify material source contents directly wherever accessible.

Distinguish:

- Sources verified in full.
- Sources verified through indexed excerpts only.
- Claims supported by the reviewer's independent verification.
- Inaccessible or insufficiently supported sources.

Do not silently retain causal claims that their cited sources do not establish.

Pay particular attention to third-party source attribution, exact Windows versions, PowerToys release tags, and the distinction between reported behavior and controlled testing.

Produce:

1. A complete revised report titled Revision 2.
2. All mandatory Mermaid diagrams and charts embedded in the relevant sections.
3. Corrected native Markdown comparison tables.
4. A point-by-point peer-review response identifying ACCEPTED, PARTIALLY ACCEPTED, or REJECTED findings with justification.
5. A concise revision changelog.
6. An updated source-accessibility and verification disclosure.
7. A prioritized experimental backlog.
8. Architectural implications separating documented constraints, evidence-based recommendations, optional approaches, and unresolved possibilities.

The complete report must remain independently usable after extraction into a single `.md` file.

No repository modifications are requested. Do not expand the research into unrelated Windows internals unless a concrete PowerTamer engineering question justifies it.
```

## Prompt for revision 2.1 (GPT-6.2 peer review of revision 2)

```text
# Second-Round Peer Review: Windows 11 Display Behavior in a Locked Session, Revision 2

**Reviewer:** OpenAI GPT-6.2  
**Recommendation:** Accept with minor revisions  
**Requested final version:** Revision 2.1

Revision 2 is a substantial improvement. All substantive first-round review items have been addressed in principle. Your partial acceptance of item 1 is justified because the previous PowerTamer research report was not available in your active context.

No additional comprehensive Deep Research round is requested. Please make the following targeted corrections.

## 1. Critical architectural context: preventive monitor extinction

The reviewer has now inspected the actual PowerTamer repository at commit `40813ef43e913c1bcb908df64d47644040263c77`.

PowerTamer originated from a hardware-specific problem on the owner's ASUS PA278QV (EDID AUS2700). A DisplayPort hot-plug loop occurred when Windows powered down the display. The prototype successfully mitigated this behavior by issuing a DDC/CI power-off command BEFORE Windows' normal display timeout.

This context is explicitly documented in ADR 0005:

https://github.com/Aristotelesqc/PowerTamer/blob/40813ef43e913c1bcb908df64d47644040263c77/docs/adr/0005-mutation-journal.md

Consequently, Strategy 1 (waiting for Windows to report logical display-off) cannot automatically be recommended as the default solution for every managed monitor.

Waiting for Windows display-off may already allow:

- The problematic DP HPD transition.
- Monitor reconnection loops.
- Logical path removal.
- Loss of newly acquirable physical monitor handles.
- Possible loss of DDC/CI reachability.

These are possible outcomes, not universal guarantees.

The reactive strategy's ability to solve the original hardware problem remains UNKNOWN.

Retain all three strategies, but present them as research alternatives with competing objectives:

1. Following Windows arbitration.
2. Preventive extinction conditional on sufficiently reliable observations.
3. Explicitly authorized preventive or forced extinction.

Do not prescribe a new default implementation or silently supersede existing accepted ADRs.

Add a controlled comparison on the reference problematic monitor:

- Native Windows display-off, without PowerTamer intervention.
- DDC/CI extinction before the expected Windows display-off.
- DDC/CI extinction after the observed Windows logical display-off.

Measure topology changes, DP HPD-related symptoms, physical monitor state, DDC/CI reachability, and recovery behavior.

The purpose is to determine whether reactive control is actually an acceptable fallback for the original hardware problem.

## 2. Distinguish existing implementation from proposed work

PowerTamer already implements the three-state WTS lock-state query in:

https://github.com/Aristotelesqc/PowerTamer/blob/40813ef43e913c1bcb908df64d47644040263c77/crates/powertamer/src/platform/wts.rs

The existing implementation uses:

- WTSQuerySessionInformationW with WTSSessionInfoEx.
- Buffer-length validation.
- Structure-level validation.
- Explicit equality checks for LOCK and UNLOCK.
- None for unknown or failed queries.
- RAII-based WTSFreeMemory cleanup.

PowerTamer also already samples SystemExecutionState:

https://github.com/Aristotelesqc/PowerTamer/blob/40813ef43e913c1bcb908df64d47644040263c77/crates/powertamer/src/keep_awake.rs

Its existing model distinguishes Sampled, UnknownWhileOursActive, and Unavailable.

ADR 0004 already identifies SystemExecutionState display-required observability as a claim requiring verification:

https://github.com/Aristotelesqc/PowerTamer/blob/40813ef43e913c1bcb908df64d47644040263c77/docs/adr/0004-tier-state-machine.md

Accordingly, classify these research outcomes primarily as validation and refinement of existing implementation or architecture, not as recommendations to introduce entirely new mechanisms.

If repository URLs cannot be accessed, explicitly attribute this information to the reviewer's repository inspection.

## 3. SystemExecutionState: empirical coverage is not universal completeness

The additional open-source implementation references are useful. However, the existence of software that queries an API does not establish that its returned observations are accurate or complete.

Provide exact file URLs and preferably pinned commit references for the additional Looking Glass, Aerial, Mutsumi, and Godot examples wherever accessible.

Distinguish actual observed behavior from source code that merely assumes the behavior.

Revise the phrase "Reliable & Complete" in Diagram E and corresponding prose to something such as:

"Validated within tested scope."

Successful finite experimental coverage cannot establish universal completeness across all Windows configurations, future OS builds, request types, sessions, and policies.

Distinguish:

- Request observed.
- No request observed within validated coverage.
- Unknown / unavailable / stale observation.
- Ambiguous attribution when PowerTamer itself holds a request.

Even a valid zero ES_DISPLAY_REQUIRED bit should not be interpreted as universal proof of absent display-preservation intent.

Retain the TOCTOU limitation and the distinction between explicit power requests and other display-preservation mechanisms.

Diagram E must also account for situations where falling back to reactive control would fail to prevent the original monitor problem.

## 4. Notification selection and initialization races

PowerTamer's existing ADR 0004 deliberately selects GUID_CONSOLE_DISPLAY_STATE over GUID_SESSION_DISPLAY_STATUS to track the physical console's logical display state, including considerations involving RDP.

Microsoft's documentation recommends session display notifications for interactive applications, but does not establish that GUID_CONSOLE_DISPLAY_STATE is exclusively restricted to services.

https://learn.microsoft.com/en-us/windows/win32/power/power-setting-guids

Do not recommend replacing the existing notification source without comparing:

- Both GUIDs on the active local console.
- Locked and unlocked operation.
- Remote sessions.
- Fast User Switching.
- Console attachment and detachment.
- Startup and resume behavior.

Neither GUID provides authoritative physical per-monitor power state.

### Initial state

The reviewer directly verified the immediate current-value callback guarantee in PowerSettingRegisterNotification:

https://learn.microsoft.com/en-us/windows/win32/api/powersetting/nf-powersetting-powersettingregisternotification

Preserve this finding.

However, distinguish initialization of callback context, callback delivery, event serialization, and state reconciliation.

Do not assume that the callback-based API requires replacing the existing HWND-based notification architecture.

### WTS registration and snapshot race

Registering notifications before taking an initial snapshot reduces the risk of missing transitions, but does not independently establish a completely race-free state initialization.

A queued notification processed after the snapshot may describe a transition that occurred before the snapshot.

Replace "race-free initialization" with a qualified description and recommend reconciliation before consequential hardware mutations if state ordering remains ambiguous.

## 5. Refine the experimental protocol

### Independent reference observations

Do not treat powercfg /requests as universal ground truth.

Distinguish:

- Successfully acquired request.
- Registered request.
- Request permitted by policy.
- Request currently affecting OS behavior.
- Actual display state.

The PwrTest Requests Scenario documents particularly relevant XML fields:

https://learn.microsoft.com/en-us/windows-hardware/drivers/devtest/pwrtest-requests-scenario

These include Legacy, ProcessID, SessionID, DisplayAllowed, SystemAllowed, DisplayCount, SystemCount, and ExecutionRequiredCount.

Use these fields, where available, to investigate request-path differences and policy enforcement.

They do not independently establish physical display behavior.

### Additional methodological corrections

- Extend selected T1.1 observation windows beyond 30 seconds where necessary to observe sustained requests, release behavior, and policy transitions.
- Include trials without PowerTamer running, followed by trials with PowerTamer's own keep-awake request active, to evaluate aggregate-state contamination.
- Explicitly test SystemRequired and ExecutionRequired separately and preserve their distinct API semantics.
- Capture CCD snapshots at relevant logical display-off and topology transitions, in addition to pre-lock, lock, and unlock snapshots, when access is permitted.
- Treat ERROR_ACCESS_DENIED from QueryDisplayConfig as unavailable topology evidence, not evidence of topology removal.
- Correct T3.4: denied OpenInputDesktop access does not establish that the active desktop is Winlogon.
- Ensure that delayed test processes execute in the intended interactive session, not Session 0.
- Preserve all previous DDC/CI safety restrictions and exact configuration restoration.
- Add the preventive-versus-reactive comparison described in review item 1.
- Keep repeated experimental results scoped to the actual tested OS builds, hardware, and configurations.

Do not deliberately recreate the DDC/CI capability-string kernel crash. PowerTamer already prohibits those queries.

## 6. Residual power-state and evidence qualifications

Keep these distinctions explicit throughout the text, tables, and diagrams:

- PowerRequestSystemRequired and PowerRequestExecutionRequired are not identical mechanisms.
- The exact five-minute DC rule in PowerSetRequest applies to the two named request types, after expiration of the system sleep timeout.
- Modern Standby No-CS documentation is a broader architectural description.
- Resume, display-on, user interaction, and background SoC activity are not universally interchangeable events.
- Kernel-Power Event 506 and 507 should not be treated as universal substitutes for all phase-transition or application-resume observations.
- Documentation for entering exclusive fullscreen does not prove all behaviors of applications already fullscreen when locking.

For native display wake, preserve the previous PowerTamer research distinction: the older ntpoapi.h reference explicitly documents waking an already-off display; newer parallel documentation omits that statement without explicitly denying it. Current Windows 11 behavior, including locked sessions, requires testing.

## 7. Correct the Mermaid visualizations

Preserve all five visualizations as embedded Markdown Mermaid fenced code blocks.

### Diagram A

A sequence diagram visually imposes an event order, even when its caption disclaims that order.

Represent uncertain ordering explicitly, for example with parallel or unordered observations, or use a flowchart separating documented relationships from timing hypotheses.

Do not establish a universal order between WTS notifications, display-power notifications, WDDM operations, and physical monitor extinction.

### Chart B

The ten-point OSR dataset is correct.

However, Mermaid XY charts can overlay multiple bar series rather than display them as grouped side-by-side bars.

Relevant Mermaid discussions:

https://github.com/orgs/mermaid-js/discussions/5326

https://github.com/mermaid-js/mermaid/issues/7392

Do not rely on two overlapping bar series to communicate the difference.

Prefer a single bar series showing the observed gap:

`[0, 0, 0, 0, 0, 5, 5, 5, 5, 5]`

Keep the complete original three-series data (configured timeout, observed physical display-off, and reported standby event time) in the adjacent Markdown table.

Clearly state that the x-axis categories are not uniformly spaced time values.

An additional bar-plus-line chart is acceptable if it renders correctly.

### Diagram C

Avoid depicting every Modern Standby hardware or software activation as necessarily producing a visible display-on transition.

Distinguish the system's overall standby session, software quiescing, background activity, application resume, and user-visible display wake.

### Diagram D

Do not imply that every application intention creates a power request or that every logical display transition guarantees a corresponding physical monitor transition.

Use conditional or observational relationships where appropriate.

Distinguish the documented ETW event stream from the inferred absence of guaranteed historical completeness.

### Diagram E

Replace universal-completeness language with experimentally validated coverage.

Account for the original preventive DDC/CI requirement.

Do not automatically select reactive control when observability is incomplete without acknowledging its unresolved effectiveness for the problematic monitor.

The diagram must remain a research decision framework, not an unapproved ADR.

## 8. Repair Markdown extraction and table syntax

The report contains raw pipe characters inside Markdown table cells, despite Appendix A stating that these characters were escaped.

Examples include the SetThreadExecutionState flag combinations in Table 1 and the powercfg /requestsoverride syntax in Table 5.

Escape literal pipe characters wherever necessary to preserve table column alignment.

For example:

`SetThreadExecutionState(ES_DISPLAY_REQUIRED \| ES_CONTINUOUS)`

Also remove all Gemini-specific span markers and citation artifacts. Some currently interrupt API identifiers, words, and URLs.

Preserve:

- Complete source URLs.
- Exact identifiers.
- Valid Markdown tables.
- All five Mermaid code blocks.
- The complete OSR source dataset.
- The peer-review response and source verification disclosure.

Ensure the entire report can be extracted into one self-contained `.md` file.

Do not claim that GitHub rendering has been verified unless it has actually been tested.

## 9. Final deliverables

Produce:

1. Complete Revision 2.1, preserving all substantive research findings.
2. Corrected embedded Mermaid diagrams and chart.
3. Valid native Markdown comparison tables.
4. Brief responses to the second-round peer review.
5. A concise Revision 2 to Revision 2.1 changelog.
6. Updated source verification disclosure.
7. Revised experimental backlog incorporating the preventive-versus-reactive monitor comparison.

Do not reopen settled research questions or perform another comprehensive research round.

The report should remain an independently reviewed research reference. Existing architectural decisions may only be changed through PowerTamer's normal ADR process.

No repository modifications are requested.
```
