> **Provenance.** Claude Opus 5.5, 2026-12-15 UTC, for the coordinator session on
> [#289](https://github.com/Aristotelesqc/PowerTamer/pull/289). Revision examined:
> PowerTamer `dev` at `80596022f6eb`. No separate research prompt file: the brief came from the
> coordinator and the owner's decision of 2026-12-15 (see
> [ADR 0031](../adr/0031-monitor-facts-and-vcp-probes.md)).
>
> **Coordinator verification notes (2026-12-15 UTC).** Every Microsoft Learn page and PowerToys
> issue cited below was fetched on 2026-12-15 and the quotes checked against the page text. The
> PowerToys exclusion list was read at the pinned revision used by the
> [2026-12-12 audit](2026-12-12-powerdisplay-comparative-audit.md). No tests or hardware trials
> were run. Nothing here was measured on a monitor.

# DDC/CI capabilities request: documented risk, and what Windows exposes without it

This note supports [ADR 0031](../adr/0031-monitor-facts-and-vcp-probes.md). It informs the
decision; it is not one. Cite the ADR, not this note.

Each finding is marked **Verified** (stated by the cited source) or **Inferred** (our reading,
not stated by any source).

## 1. The capabilities request can crash Windows

**Verified.** PowerToys documents the risk in the
[Power Display page](https://learn.microsoft.com/en-us/windows/powertoys/power-display):
"On a small number of monitors with malformed capability strings, this read can trigger a Windows
kernel bug that causes a system crash (BSOD). The underlying issue is in Windows, not in Power
Display."

**Verified.** [PowerToys #47556](https://github.com/microsoft/PowerToys/issues/47556) reports
bugcheck `0x139` (`KERNEL_SECURITY_CHECK_FAILURE`), subcode 2 (stack cookie check failure), in
`win32kfull!CPhysicalMonitorHandle::DdcciGetCapabilitiesStringFromMonitor`. The reporter names an
LG 27MR400 over HDMI on Windows build 26200.8328 after KB5083631 (the thread notes the EDID
reports a different manufacturer ID, so the model is the reporter's reading). The maintainer
answered: "I don't have a good solution to solve it." The root cause in the kernel was not
confirmed in the thread.

**Verified.** [PowerToys #47968](https://github.com/microsoft/PowerToys/issues/47968): LG
UltraWide `GSM7714` through a passive USB-C to HDMI cable, same bugcheck and function, 4 of 4
times within seconds of plugging in. Closed as a duplicate of #47556.

**Verified.** The crash path is the kernel code that serves the capabilities request, so a
caller cannot contain it from user mode. The two reports name the same function.

**Verified.** Microsoft documents that the call is slow and unreliable on some monitors
([CapabilitiesRequestAndCapabilitiesReply](https://learn.microsoft.com/en-us/windows/win32/api/lowlevelmonitorconfigurationapi/nf-lowlevelmonitorconfigurationapi-capabilitiesrequestandcapabilitiesreply)):
"This function usually returns quickly, but sometimes it can take several seconds to complete."
The [design document](https://microsoft.github.io/PowerToys/modules/powerdisplay/design/) shows
discovery calling `GetCapabilitiesStringLength` then `CapabilitiesRequestAndCapabilitiesReply`
for each handle, "~4s per monitor via I2C", run in parallel.

**Verified, no fix found.** No Microsoft fix note, KB or documentation stating the request is
safe was found on 2026-12-15. #47556 is closed as completed, but the thread records mitigations
(crash detection, a built-in exclusion list), not a kernel fix.

**Inferred.** The high-level Monitor Configuration functions (for example
`GetMonitorCapabilities`) reach the same request. The
[overview](https://learn.microsoft.com/en-us/windows/win32/monitor/monitor-configuration) says
the high-level functions use DDC/CI internally, and they return
`ERROR_MCA_INVALID_CAPABILITIES_STRING`, which suggests they parse the capabilities string.
Microsoft does not state that they send the capabilities request.

## 2. What PowerToys does about it

**Verified.** From the Power Display page: "Power Display automatically disables itself the next
time PowerToys launches" after a detected crash, and "adds the offending monitor to its exclusion
list". The page also says Power Display "Ships with a built-in monitor exclusion list so known
problematic displays are skipped".

**Verified (source, not the design page).** At the revision pinned by the
[2026-12-12 audit](2026-12-12-powerdisplay-comparative-audit.md#3-plantage-de-processus-panne-noyau-et-reprise-de-mutation),
`BuiltInMonitorBlacklist.json` lists `LTM2C02` (see #47556) and `GSM7714` (see #47968). The audit
describes a `discovery.lock` written before the parallel DDC batch, removed on normal exit, and
read on the next start as an orphan that writes `crash_detected.flag` and disables the module.
The design page itself names neither the list entries nor the lock.

**Verified.** The mitigations cannot prevent the first crash. The marker is written before the
batch, not per monitor, so a crash points at the batch, not at one monitor. The audit states
this ("Le garde ne peut pas empêcher le premier bugcheck").

**Verified.** The Power Display page documents a "Max compatibility mode" that "ignores your
monitor's capabilities string and probes every supported VCP feature directly". Its stated
risks: the screen "may briefly go black or lose signal", the monitor "may respond
unpredictably", and it "may stop responding to DDC/CI altogether until it's power-cycled". It
lists no system crash for this mode.

## 3. Reading single VCP codes

**Verified.** [GetVCPFeatureAndVCPFeatureReply](https://learn.microsoft.com/en-us/windows/win32/api/lowlevelmonitorconfigurationapi/nf-lowlevelmonitorconfigurationapi-getvcpfeatureandvcpfeaturereply):
"This function takes about 40 milliseconds to return." It carries the same warning as the
capabilities function: "Many monitors don't fully implement that standard; so your use of these
commands might result in undefined monitor behavior."

**Verified.** [About Monitor Configuration](https://learn.microsoft.com/en-us/windows/win32/monitor/about-monitor-configuration):
"some VCP codes can disable important functionality or put the monitor into a state where the
user cannot see the display image." This concerns sending codes, not reading.

**Inferred.** No source documents a kernel crash path for a single VCP read, so its risk is
probably lower than the capabilities request. No source states single reads are safe, and the
Microsoft warning above covers them too. PowerTamer already reads `0xD6` and `0x10`
([ADR 0011](../adr/0011-monitor-capabilities.md)); no crash from those reads is recorded in the
repository, which is absence of a report, not evidence of safety.

**Inferred.** A successful read of a code shows the monitor answered for that code. It does not
show that writing the code works, or that the reported range is correct.

## 4. What Windows already exposes without DDC/CI

**Verified.** The `root\wmi` monitor classes derive from
[`MSMonitorClass`](https://learn.microsoft.com/en-us/windows/win32/wmicoreprov/msmonitorclass),
including `WmiMonitorID`, `WmiMonitorBasicDisplayParams`, `WmiMonitorConnectionParams`,
`WmiMonitorListedSupportedSourceModes` and `WmiMonitorBrightness`.

**Verified.** [IDXGIOutput6::GetDesc1](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_6/nf-dxgi1_6-idxgioutput6-getdesc1)
returns colour and luminance characteristics. Its remarks: if "the EDID has missing or invalid
data", "the OS will provide some default values that correspond to a standard SDR display". The
page also says the values can change at run time.

**Verified.** [AdvancedColorInfo](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.display.advancedcolorinfo)
reports HDR, wide colour gamut and bit depth. The
[Advanced Color guide](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/high-dynamic-range)
adds that `IDXGIOutput6` "doesn't support SDR displays with Advanced Color capabilities such as
auto color management; it can identify only HDR displays."

**Not verified.** The name of the CCD request that returns advanced colour information per
target (`DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO`) comes from the Windows SDK header.
Its Microsoft Learn page was not found on 2026-12-15 (the struct page URL returned 404).

**Verified, scope of brightness.** Microsoft documents the WMI brightness interface for
integrated panels: the monitor driver "implements a Windows Management Instrumentation (WMI)
interface" for brightness in
[Supporting brightness controls on integrated display panels](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/supporting-brightness-controls-on-integrated-display-panels).
**Inferred.** `WmiMonitorBrightness` therefore describes internal panels only. Microsoft does
not state that external monitors never appear in it, so this stays unconfirmed.

**Not found.** No Microsoft documentation says Windows 11 Settings controls external monitor
brightness through DDC/CI. No registry value, WMI property or API flag reports whether a
monitor supports DDC/CI.

## 5. Consequences used by the ADR

- The ban on the capabilities request has a documented kernel crash behind it, not only a
  malformed-string parsing problem, so a user opt-in does not make it contained.
- Monitor facts that Windows already holds can replace most uses of the capabilities string.
- A successful single-code read is the only per-feature support signal available without the
  capabilities string. Its limits are in section 3.
- Whether the ban can be lifted depends on evidence in section 1 that does not exist today.
