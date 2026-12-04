> Prompt given to Gemini 4 Neon (Deep Research) for the first revision of
> [the Windows platform behaviour report](2026-12-04-windows-platform-behaviour.md). Revision 2.1, the
> version kept in the repository, follows two peer reviews (of revisions 1 and 2) whose texts are not
> stored here.

```text
You are a research agent. Find what Microsoft documentation (Microsoft Learn, Windows driver docs, Win32/WinRT API references, Windows hardware dev center), DisplayPort/VESA material, and credible engineering sources (Microsoft engineers' blogs, GitHub issues of mature projects, driver vendor notes) say about the Windows behaviours below. Context: PowerTamer is an open-source Windows 11 power manager (Rust, Win32). It turns monitors off over DDC/CI and must later turn the same monitors back on, even when Windows loses the monitor while it is off (DisplayPort hot-plug in deep sleep). It also holds keep-awake power requests, shows a tray icon and registers a per-user logon task.

For every question: give the answer, cite the exact source (URL + section), and label it DOCUMENTED (Microsoft states it), OBSERVED (credible third party reports it), or UNKNOWN (nothing reliable found). When UNKNOWN or contradictory, propose the smallest read-only experiment on a real Windows 11 PC that would settle it. Do not guess; prefer "not documented" over a plausible answer. Quote at most a sentence per source.

A. Display identity and ports
1. QueryDisplayConfig / DISPLAYCONFIG_PATH_TARGET_INFO: what is the scope and stability of the target `id` (per adapter? per physical connector? across hot-plug, monitor deep sleep, reboot, driver update, GPU change)? What does DISPLAYCONFIG_TARGET_DEVICE_NAME.connectorInstance mean exactly?
2. Adapter identity: the adapter LUID changes per boot; is the adapter device interface path (DISPLAYCONFIG_ADAPTER_NAME) stable? What else identifies a physical GPU stably?
3. When a DisplayPort monitor deasserts hot-plug detect (deep sleep / powered off), what remains visible: does the target still appear with QDC_ALL_PATHS (targetAvailable = false)? Are its monitorDevicePath and EDID data still readable? Does the monitor PnP device node go "not present"?
4. When it comes back on the same connector, does Windows reuse the same monitor device instance ID (the DISPLAY\<EDID>\<UID> instance and its UID suffix), and how is that UID derived (connector, EDID, enumeration order)?
5. Windows.Devices.Display.Core (DisplayManager, DisplayTarget, DisplayAdapter): what do DisplayTarget.StableMonitorId, AdapterRelativeId, IsStale, IsConnected and DisplayTarget.IsSame guarantee? Can a desktop (non-compositor) app read targets that are not currently active? Any restrictions?
6. EDID identity: reliability of the numeric and string serial numbers; known monitors with empty or duplicated serials; WmiMonitorID vs DISPLAYCONFIG data; behaviour behind MST hubs, docks, KVMs and EDID emulators.

B. DDC/CI reachability
7. Physical monitor handles (dxva2 GetPhysicalMonitorsFromHMONITOR): lifetime rules, what invalidates them, whether DDC/CI can reach a monitor whose target is inactive or has no HMONITOR, and whether any supported API reaches the I2C/DDC channel of an inactive connector.
8. What does a VCP 0xD6 (power mode) read return while the monitor is in DPM standby vs deep sleep, according to MCCS and observed behaviour?

C. Display power and wake
9. How Windows turns displays off (monitor timeout, lock-screen display-off timeout, Modern Standby vs S3) and the notifications that report it (GUID_CONSOLE_DISPLAY_STATE, GUID_MONITOR_POWER_ON, GUID_SESSION_DISPLAY_STATUS). Is there a documented delay between workstation lock and display-off, and which setting controls it?
10. Which supported mechanisms turn displays back on from a desktop app (power requests, SetThreadExecutionState, SC_MONITORPOWER, simulated input) and their documented limits, especially under Modern Standby and on the lock screen.

D. Power requests (keep-awake)
11. PowerCreateRequest/PowerSetRequest: differences between PowerRequestSystemRequired, ExecutionRequired, DisplayRequired and AwayModeRequired on Modern Standby vs S3; how `powercfg /requests` shows them; how localized reason strings (REASON_CONTEXT with a resource) work.

E. Task Scheduler
12. If schtasks.exe is killed while creating or changing a task, can the Task Scheduler service still complete the operation? Is registration through the Task Scheduler 2.0 COM API (ITaskService/RegisterTaskDefinition) atomic, and does it support timeouts or cancellation?
13. For a per-user logon task created without elevation: how is the principal UserId stored and returned in the XML (SID vs DOMAIN\user), and what are the documented requirements (LogonType, RunLevel) for it to run at that user's logon?

F. Tray icon
14. Shell_NotifyIcon: documented recovery after Explorer restarts (TaskbarCreated), NIM_SETVERSION behaviour, icon sizing per DPI, and known GDI/handle leaks when icons are updated often.

G. Measuring a resident process
15. Documented ways to measure an idle background process on Windows 11: CPU time, wakeups and timer activity (ETW, WPR/WPA, powercfg /energy, /sleepstudy), private bytes vs private working set, handle and GDI object counts.

Deliver one Markdown report with sections A to G, one entry per question in the format: Question / Answer / Label / Sources / Experiment if needed. End with a short list of the findings most likely to change a design decision. Do not include any machine-specific data.
```
