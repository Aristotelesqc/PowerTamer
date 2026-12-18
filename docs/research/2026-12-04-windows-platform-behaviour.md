> **Provenance.** Gemini 4 Neon (Deep Research), revision 2.1, received 2026-12-04. Prompt:
> [2026-12-04-windows-platform-behaviour-prompt.md](2026-12-04-windows-platform-behaviour-prompt.md).
> Revision 2 answered a peer review of revision 1; revision 2.1 answers a second peer review of
> revision 2 (Part IV takes each item in turn, Part V lists the changes). Revisions 1 and 2 and both
> reviews are not stored here. The model read no repository files; `main` was at `a36d0b9`.
> Extracted as Markdown from the Gemini share page. Body unedited, with two exceptions: the share
> page's "code snippet" label above each diagram is dropped, and the two CPU-share formulas in
> section 15 (shown twice by the math renderer) are restored to their source form. The share page
> cuts the last cell of Part IV item 9 short mid-sentence; the rest of that cell is lost, and Part
> V's last entry covers the same change.
>
> The three diagrams (sections A, C and G) are Mermaid code blocks in the model's text, so they are
> stored with it and GitHub renders them. The mismatches between the revision 2 diagrams and their
> text (evidence labels in section A, extra thresholds in section G) are gone in this revision.
>
> Part III numbers the experiments from 1 within each campaign; the sections cite them by one global
> number. Campaign 1 items 1 to 5 are #1 to #5; Campaign 2 items 1 and 2 are #6 and #9; Campaign 3
> items 1 to 4 are #7, #8, #10 and #11 (no section cites #8, the Modern Standby item, so its number
> is inferred); the deferred items 1 to 3 are #12 to #14.
>
> Caller's verification notes (Microsoft Learn read 2026-12-04):
> - Confirmed: `DisplayTarget.AdapterRelativeId` is "also referred to as the target ID" of the legacy
>   Display Config APIs and identifies the connector "across device starts and reboots".
> - Confirmed: the adapter LUID "changes on reboot, driver upgrade, or device
>   disablement/enablement" (DXCore page, marked prerelease).
> - Confirmed: SetupAPI says a device path "can be reused across system starts" and must not be
>   parsed.
> - Confirmed: the `PowerRequestDisplayRequired` difference. The `ntpoapi.h` page says the request
>   turns an already-off display on; the `wdm.h` page has no such sentence, and adds the
>   `PowerRequestSystemRequired` pairing and the 5-minute DC termination on Modern Standby.
> - Confirmed: `[MS-TSCH]` `SchRpcRegisterTask` returns `E_ACCESSDENIED` to a non-admin caller for a
>   logon trigger for "everyone" or another user (the same rule covers boot and session-state
>   triggers).
> - Confirmed: the PowerToys Power Display page warns that reading malformed capability strings can
>   trigger a Windows kernel bug (BSOD).
> - Confirmed: the QueryDisplayConfig summary describes paths "possible for the current set of
>   connected monitors".
> - Disputed by observation: `connectorInstance` is documented as one-based, and zero when the target
>   is the only one of its type on the adapter. On the owner's reference PC, one adapter with three
>   DisplayPort monitors reported 0, 1 and 2 (read-only snapshot, 2026-12-03). Do not rely on
>   `connectorInstance` numbering; use `targetInfo.id` with the adapter identity.
> - Unverified: the exact `ERROR_GRAPHICS_MONITOR_NO_LONGER_EXISTS` wording (the page fetch was
>   truncated before that entry); claims new in revision 2.1; the third-party issues cited as
>   indexed excerpts; every experiment in Part III (none has been run).

# Windows 11 Display, Power, Task Scheduler, and Tray Architecture Research for PowerTamer (Revision 2.1)

This Revision 2.1 document is an independently peer-reviewed Windows 11 architecture research reference for PowerTamer (Rust, Win32), with explicitly tracked unresolved experimental questions. It is intended as an evidence-based engineering reference rather than an authoritative implementation specification. It preserves the full fifteen-question structure across Sections A through G, classifies individual claims on a five-level evidence scale, embeds three GitHub-compatible Mermaid diagrams directly in the Markdown source, provides complete clickable source URLs adjacent to claims, and groups the fourteen open experimental questions into three practical test campaigns plus a deferred backlog.

### Evidence Classification Taxonomy

Every substantive claim in this report is classified individually using five levels:

- **DOCUMENTED CONTRACT:** An explicit API behavior, requirement, or guarantee established by authoritative documentation (Microsoft Learn Win32/WinRT/WDK API references, normative `[MS-TSCH]` protocol specifications) or a normative hardware standard (VESA E-EDID, VESA MCCS).
- **DOCUMENTED IMPLEMENTATION:** A documented description of current Windows architecture, subsystem mechanics, or hardware-assessment criteria without an equivalent API contract guarantee (for example, WDDM driver workflows, Modern Standby preparation phases, ADK assessment guidelines, or Microsoft Learn tool guides).
- **OBSERVED:** Empirical evidence from identifiable hardware, software, or engineering reports (including hardware/OS context where available; sources accessible only via indexed excerpts are explicitly disclosed).
- **INFERRED:** A reasonable deduction from documented or observed evidence that is not directly established by a primary source.
- **UNKNOWN:** A behavior or guarantee that remains unresolved, omitted across parallel references, or conflicting across sources.

### Executive Synthesis of Key Findings

1. **DisplayPort HPD loss separates seven distinct display states with nuanced teardown and handle behavior.** Under ordinary DisplayPort Hot-Plug Detect (HPD) removal—absent virtual persistence (`DisplayTargetPersistence` / `DISPLAYCONFIG_TARGET_FORCED_AVAILABILITY_*`) and once asynchronous topology teardown completes—the monitor is removed from the desktop so no `HMONITOR` exists to acquire a *new* Win32 `dxva2` physical monitor handle (`GetPhysicalMonitorsFromHMONITOR`), and the WDDM kernel I2C interface (`DxgkDdiI2CTransmitDataToDisplay`) lists `STATUS_GRAPHICS_MONITOR_NOT_CONNECTED` as a possible error when no monitor is connected to `VidPnTargetId`. However, post-teardown visibility in `QDC_ALL_PATHS` (**INFERRED / UNKNOWN**), survival of an *already-acquired* physical monitor handle versus asynchronous destruction (`ERROR_GRAPHICS_MONITOR_NO_LONGER_EXISTS`, `0xC026258D`) (**UNKNOWN**), Windows 11 Rapid HPD interaction (**UNKNOWN**), and physical DisplayPort AUX reachability (**UNKNOWN**) must be tested directly. Separately, Microsoft warns that reading DDC/CI capability strings on monitors with malformed strings can trigger a Windows kernel BSOD that user-mode isolation cannot contain, and neither VCP `0xD6 = 0x04` nor `0x05` is universally recoverable or universally unrecoverable across monitor firmware.
2. **Native display wake is documented in `ntpoapi.h` but omitted from newer parallel references, while Modern Standby DAM suspends desktop apps.** Native display wake via `PowerRequestDisplayRequired` is explicitly documented in Microsoft's `ntpoapi.h` reference (2018) but omitted—neither reaffirmed nor explicitly denied—from newer parallel `wdm.h` (2023) and `PowerSetRequest` (`winbase.h`, 2022) references. Current Windows 11 wake behavior remains to be validated (testing `PowerRequestDisplayRequired` both alone and paired with `PowerRequestSystemRequired`), making it the highest-priority native wake candidate ahead of `SendInput`. On Modern Standby (S0 Low Power Idle) systems, once the Desktop Activity Moderator (DAM) phase completes, Win32 desktop processes are paused, and `PowerRequestSystemRequired` / `PowerRequestExecutionRequired` terminate on battery (DC) 5 minutes after the system sleep timeout expires; PowerTamer should therefore default to respecting system sleep and reconciling state on resume rather than holding `SystemRequired` merely to stay alive.
3. **Non-elevated per-user logon tasks have a normative `[MS-TSCH]` trigger-scoping contract, and Task Scheduler lacks documented transactional atomicity.** Verbatim `[MS-TSCH]` rules establish as a **DOCUMENTED CONTRACT** that non-elevated callers receive `E_ACCESSDENIED` unless `LogonTrigger.UserId` is scoped to the caller, alongside `TASK_LOGON_INTERACTIVE_TOKEN` and `TASK_RUNLEVEL_LUA`, while `<Principal><UserId>` is widely observed to normalize to a SID string with occasional plain-text exceptions. Neither `schtasks.exe` nor Task Scheduler 2.0 COM provides documented ACID atomicity, guaranteed server cancellation, or rollback after timeout; idempotent state reconciliation is the required invariant.

## Part I: Fifteen-Question Technical Research Report (Revision 2.1)

## A. Display identity and ports

Windows separates display hardware identity and DisplayPort HPD-loss behavior across persistent versus volatile identifiers, logical targets versus physical connectors, live observations versus historical metadata, and seven distinct display-state properties that do not form an unconditional causal chain.

```mermaid
flowchart TB
    subgraph L1["1. Adapter & Logical Connector Layer (Port Anchor — NOT Proof of Physical Monitor Unit)"]
        ADAPT_PERSIST["Persistent Adapter Identity<br/>adapterDevicePath (cross-start reuse, opaque)<br/>DEVPKEY_Device_InstanceId (cross-restart)<br/>DEVPKEY_Device_LocationPaths (PCI slot)<br/>[DOCUMENTED CONTRACT / IMPL.]"]
        LUID["Runtime AdapterLuid<br/>VOLATILE: changes on reboot,<br/>driver upgrade, disable/enable<br/>[DOCUMENTED CONTRACT]"]
        PORT["Physical GPU Connector<br/>Single DP port can expose<br/>multiple targets / MST / USB4<br/>[DOCUMENTED CONTRACT / IMPL.]"]
        TARGET["Logical Video Present Target<br/>targetInfo.id == AdapterRelativeId<br/>Unique per adapter across starts/reboots;<br/>driver update & dynamic MST: UNKNOWN<br/>[DOCUMENTED CONTRACT / UNKNOWN]"]
        ADAPT_PERSIST -->|"maps volatile runtime LUID"| LUID
        ADAPT_PERSIST --> PORT
        PORT -->|"1-to-many logical targets"| TARGET
    end

    subgraph L2["2. Monitor Identity Evidence (Contextual; Missing != Contradictory; No Contradiction != Proof)"]
        MON_LIVE["Current Session Observations<br/>DISPLAYCONFIG_TARGET_DEVICE_NAME (no serial)<br/>DisplayMonitor.GetDescriptor (Edid / DisplayId)<br/>WmiMonitorID (0xFF serial observed)<br/>Opaque Monitor Device Instance ID<br/>[DOCUMENTED CONTRACT / OBSERVED]"]
        MON_SERIAL["Non-Placeholder EDID Serial & Metadata<br/>Filter 0x00000000 / 0x01010101 heuristic;<br/>unit collisions, truncation & port-dependent<br/>EDIDs occur; optional StableMonitorId<br/>[DOCUMENTED CONTRACT / OBSERVED / UNKNOWN]"]
        MON_HIST["Historical Metadata (NOT Live Presence)<br/>PnP Registry DISPLAY EDID cache<br/>& prior connector-to-monitor topology<br/>[OBSERVED]"]
        MON_LIVE -.->|"contextual identity evidence"| MON_SERIAL
    end

    subgraph L3["3. Seven Independent Display States During DP HPD Drop (Loss of One Does NOT Prove Loss of Another)"]
        HPD["DisplayPort Deep Sleep / HPD Deassertion<br/>[DOCUMENTED IMPL. / OBSERVED]"]
        S1["(1) WDDM Target Model<br/>Static child vs. dynamic MST/USB4<br/>[DOCUMENTED IMPLEMENTATION]"]
        S2["(2) CCD Enumeration (QDC_ALL_PATHS)<br/>Post-teardown target retention<br/>[INFERRED / UNKNOWN]"]
        S3["(3) Target Monitor Availability<br/>targetAvailable / IsConnected;<br/>async teardown may lag<br/>[DOCUMENTED CONTRACT / IMPL.]"]
        S4["(4) Active Desktop Path & HMONITOR<br/>DISPLAYCONFIG_PATH_ACTIVE;<br/>DisplayTargetPersistence & Rapid HPD<br/>exceptions may keep path attached<br/>[DOCUMENTED CONTRACT / IMPL.]"]
        S5["(5) Monitor PnP Devnode Presence<br/>NORMAL vs. PHANTOM / IsPresent;<br/>ordinary HPD drop: INFERRED;<br/>Rapid HPD interaction: UNKNOWN"]
        S6["(6) DDC/CI Reachability & Handles<br/>New dxva2 handle needs HMONITOR [INFERRED]<br/>Cached handle vs. 0xC026258D [UNKNOWN]<br/>Kernel I2C: possible NOT_CONNECTED [CONTRACT]<br/>Physical DP AUX & vendor I2C [UNKNOWN]"]
        S7["(7) Physical Panel Power / Backlight<br/>Independent of OS virtual persistence<br/>or external EDID emulation<br/>[DOCUMENTED CONTRACT / OBSERVED]"]

        HPD -.->|"dynamic target teardown"| S1
        HPD -.->|"uncertain post-teardown"| S2
        HPD -.->|"ordinary removal"| S3
        HPD -.->|"absent virtual persistence"| S4
        HPD -.->|"ordinary removal"| S5
        HPD -.->|"firmware-dependent AUX"| S6
        HPD -.->|"panel power state"| S7
    end

    TARGET -->|"backed by"| S1
    TARGET -.->|"port association only<br/>(NOT unit proof)"| MON_LIVE
    S4 -.->|"if HMONITOR removed,<br/>blocks NEW dxva2 handle"| S6
    S5 -.->|"cached EDID stays on disk<br/>even when PHANTOM"| MON_HIST
```

*Caption & Legend (Diagram A):* Solid arrows (`-->`) indicate documented structural or contractual mappings; dashed arrows (`-.->`) indicate conditional, inferred, empirical, or unresolved relationships. Adapter and logical connector identity are persistent port anchors (not proof of physical monitor identity), historical registry EDID is not proof of live presence, and the seven display states under DisplayPort HPD loss are independent properties rather than an unconditional causal chain.

### 1. QueryDisplayConfig target id scope, stability, and connectorInstance

**Question:** `QueryDisplayConfig` / `DISPLAYCONFIG_PATH_TARGET_INFO`: what is the scope and stability of the target `id` (per adapter? per physical connector? across hot-plug, monitor deep sleep, reboot, driver update, GPU change)? What does `DISPLAYCONFIG_TARGET_DEVICE_NAME.connectorInstance` mean exactly?

**Answer:**

- **Scope and non-1:1 connector mapping (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION):** `DISPLAYCONFIG_PATH_TARGET_INFO.id` is scoped **per display adapter** (uniquely identified only when paired with `adapterId`) and represents a driver-defined video present target backed by `DXGK_CHILD_DESCRIPTOR.ChildUid` (`VidPnTargetId`), not a 1:1 physical port ([DISPLAYCONFIG_PATH_TARGET_INFO](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_path_target_info), [DXGK_CHILD_DESCRIPTOR](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/dispmprt/ns-dispmprt-_dxgk_child_descriptor)). Microsoft explicitly states: *"A DisplayPort connector, which was introduced in 2006, exposes DisplayPort, HDMI, DVI, legacy TV, and VGA targets."*. Furthermore, drivers commonly expose multiple DisplayPort targets per physical port to support daisy-chaining (MST), and WDDM 2.x/3.0 drivers also report dynamic targets via `DXGK_CONNECTION_CHANGE` (for example, behind MST hubs or USB4 DisplayPort tunneling) ([Specialized Monitors Compositor](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/specialized-monitors-compositor), [DXGK_CONNECTION_CHANGE](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/d3dkmddi/ns-d3dkmddi-_dxgk_connection_change), [USB4 Power Management Requirements](https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/usb4-power-management-requirements)).
- **Equivalence with `AdapterRelativeId` and cross-start/reboot stability (DOCUMENTED CONTRACT):** Microsoft's `DisplayTarget.AdapterRelativeId` documentation explicitly establishes correspondence with legacy CCD target IDs: *"This is also referred to as the 'target ID' in the legacy Display Config APIs."* ([DisplayTarget.AdapterRelativeId](https://github.com/MicrosoftDocs/winrt-api/blob/docs/windows.devices.display.core/displaytarget_adapterrelativeid.md)). The same reference defines its stability contract: it is *"a driver-defined identifier for this target that uniquely identifies the connector across device starts and reboots"* while remaining unique only within its adapter and unrelated to the connected monitor ([DisplayTarget](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget?view=winrt-28000)). `Windows.Devices.Display.DisplayMonitor.DisplayAdapterTargetId` likewise states that its opaque connector ID *"can be used with DisplayConfig APIs"* ([DisplayMonitor](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.displaymonitor?view=winrt-28000)). At the driver layer, `DxgkDdiQueryChildRelations` enumerates static onboard outputs during adapter initialization regardless of whether a monitor is attached at start time (**DOCUMENTED IMPLEMENTATION**, [Enumerating Child Devices](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/enumerating-child-devices-of-a-display-adapter)).
- **Limits and unresolved stability cases (DOCUMENTED CONTRACT / INFERRED / OBSERVED / UNKNOWN):** Because target IDs are unique only within their adapter and created by the miniport driver (**DOCUMENTED CONTRACT**), replacing the GPU replaces the entire adapter and target-ID namespace (**INFERRED**). Stability across **GPU driver updates** (where a newer miniport driver may alter how `ChildUid` values are assigned) and across **dynamic MST/USB4 target teardown and recreation** after deep sleep or replugging is **not documented** (**UNKNOWN**). In third-party Windows utilities, `targetInfo.id` is **OBSERVED** to contain arbitrary driver-assigned integers (such as `4354`, `4356`, `4358`) that do not match Windows Settings display numbering ([display-blackout DESIGN.md](https://github.com/domenic/display-blackout/blob/main/DESIGN.md)).
- **`connectorInstance` semantics (DOCUMENTED CONTRACT):** Microsoft defines `DISPLAYCONFIG_TARGET_DEVICE_NAME.connectorInstance` explicitly: *"The one-based instance number of this particular target only when the adapter has multiple targets of this type."* ([DISPLAYCONFIG_TARGET_DEVICE_NAME](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_target_device_name)). It is a consecutive 1-based number unique within each adapter when multiple targets share the same `outputTechnology`, and `0` when that target is the only target of its type on the adapter.

**Label:**

- Per-adapter scope, non-1:1 connector mapping, equivalence of `DISPLAYCONFIG_PATH_TARGET_INFO.id` with `DisplayTarget.AdapterRelativeId`, stability across device starts/reboots for the same adapter, and `connectorInstance` rules: **DOCUMENTED CONTRACT**.
- Static child enumeration in `DxgkDdiQueryChildRelations` and multi-target DisplayPort daisy-chain enumeration: **DOCUMENTED IMPLEMENTATION**.
- Arbitrary integer IDs unrelated to Settings numbering: **OBSERVED**.
- Namespace replacement on GPU swap: **INFERRED**.
- Stability across GPU driver upgrades and dynamic MST/USB4 target recreation: **UNKNOWN**.

**Sources:**

- [DISPLAYCONFIG_PATH_TARGET_INFO — Members (`adapterId`, `id`), Remarks](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_path_target_info)
- [DISPLAYCONFIG_TARGET_DEVICE_NAME — Members (`connectorInstance`)](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_target_device_name)
- [DisplayTarget.AdapterRelativeId (MicrosoftDocs/winrt-api) — Description, Remarks](https://github.com/MicrosoftDocs/winrt-api/blob/docs/windows.devices.display.core/displaytarget_adapterrelativeid.md)
- [DisplayTarget — Properties (`AdapterRelativeId`)](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget?view=winrt-28000)
- [DisplayMonitor — Properties (`DisplayAdapterTargetId`)](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.displaymonitor?view=winrt-28000)
- [DXGK_CHILD_DESCRIPTOR — Members (`ChildUid`), Remarks](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/dispmprt/ns-dispmprt-_dxgk_child_descriptor)
- [Enumerating Child Devices of a Display Adapter — Child Device Enumeration](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/enumerating-child-devices-of-a-display-adapter)
- [DXGK_CONNECTION_CHANGE — Members (`TargetId`, `TargetConnect`)](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/d3dkmddi/ns-d3dkmddi-_dxgk_connection_change)
- [USB4 Power Management Requirements — Dynamic VidPN Targets](https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/usb4-power-management-requirements)
- [display-blackout DESIGN.md — Display Numbering Notes (indexed excerpt)](https://github.com/domenic/display-blackout/blob/main/DESIGN.md)

**Experiment if needed:**
Equivalence between `targetInfo.id` and `AdapterRelativeId` is already established by documentation (needing only a quick interop sanity check if WinRT is ever used). Target ID continuity across nominal power-off/deep sleep/recovery, GPU driver updates, and dynamic MST/USB4 reconnects is covered by Experiment #5 (Campaign 1) and Experiment #11 (Campaign 3) in Part III.

### 2. Stable physical GPU / adapter identity

**Question:** Adapter identity: the adapter LUID changes per boot; is the adapter device interface path (`DISPLAYCONFIG_ADAPTER_NAME`) stable? What else identifies a physical GPU stably?

**Answer:**

- **Volatile runtime `AdapterLuid` (DOCUMENTED CONTRACT):** Microsoft explicitly documents that an adapter's LUID is volatile not only across reboots, but **even within a single system boot**: *"The LUID of an adapter changes on reboot, driver upgrade, or device disablement/enablement."* ([DXCoreAdapterProperty](https://learn.microsoft.com/en-us/windows/win32/api/dxcore_interface/ne-dxcore_interface-dxcoreadapterproperty), [DisplayAdapter](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displayadapter?view=winrt-28000)). Runtime LUIDs therefore cannot be persisted to disk and must also be re-mapped live after mid-boot GPU driver resets or upgrades.
- **Adapter device interface path persistence (DOCUMENTED CONTRACT / INFERRED / OBSERVED):** `DISPLAYCONFIG_ADAPTER_NAME.adapterDevicePath` is documented as the adapter's device name string usable with `SetupAPI.dll` ([DISPLAYCONFIG_ADAPTER_NAME](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_adapter_name)), and WinRT `DisplayAdapter.DeviceInterfacePath` exposes *"the PnP device interface path for this adapter"* ([DisplayAdapter](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displayadapter?view=winrt-28000)). Under the general SetupAPI contract for `SetupDiGetDeviceInterfaceDetailW`, Microsoft explicitly guarantees: *"The device path can be reused across system starts."* and instructs callers: *"Do not attempt to parse the device path symbolic name."* (**DOCUMENTED CONTRACT**, [SetupDiGetDeviceInterfaceDetailW](https://learn.microsoft.com/en-us/windows/win32/api/setupapi/nf-setupapi-setupdigetdeviceinterfacedetailw), [MicrosoftDocs/sdk-api](https://github.com/MicrosoftDocs/sdk-api/blob/docs/sdk-api-src/content/setupapi/nf-setupapi-setupdigetdeviceinterfacedetaila.md)). Because `DISPLAYCONFIG_ADAPTER_NAME.adapterDevicePath` represents that PnP device interface path, cross-start reuse follows directly (**INFERRED** from the SetupAPI contract) and is **OBSERVED** in production Windows display-profile tools ([Vantage Display Manager](https://github.com/inakizamores/vantagedisplaymanager)) to re-map per-boot LUIDs.
- **Distinction from stronger undocumented guarantees (UNKNOWN):** Cross-start reuse of a PnP device interface path does **not** establish guarantees across clean driver reinstallation/re-enumeration, moving a GPU to a different PCIe slot, BIOS/UEFI PCI bus renumbering, or hardware replacement (**UNKNOWN**).
- **Alternative stable GPU identifiers (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION):**

| Identifier | Win32 / WinRT Source | Documented Stability Scope | Distinguishes Identical Dual GPUs? |
| --- | --- | --- | --- |
| PnP Device Instance ID | `DEVPKEY_Device_InstanceId` / `SetupDiGetDeviceInstanceId` | **DOCUMENTED CONTRACT:** Persistent across system restarts | Yes |
| Adapter Device Interface Path | `DISPLAYCONFIG_ADAPTER_NAME.adapterDevicePath` / `DisplayAdapter.DeviceInterfacePath` | **DOCUMENTED CONTRACT (SetupAPI):** Reusable across system starts; opaque (do not parse); **OBSERVED** stable across reboots | Yes (per adapter interface instance) |
| PCI Location Path | `DEVPKEY_Device_LocationPaths` via `SetupDiGetDeviceProperty` (plus `DEVPKEY_Device_LocationInfo` for multi-segment PCI) | **DOCUMENTED IMPLEMENTATION:** Tied to physical PCIe root/bridge/slot hierarchy (for example, `PCIROOT(0)#PCI(1E05)`) | Yes (by physical slot) |
| PCI Hardware IDs | `DXCoreAdapterProperty::HardwareIDParts` / `DisplayAdapter.PciVendorId`, `PciDeviceId`, `PciSubSystemId`, `PciRevision` | **DOCUMENTED CONTRACT:** Fixed for hardware model and revision across slots and OS installs | No (identical cards share values) |

Resolving `adapterDevicePath` via SetupAPI (`GUID_DEVINTERFACE_DISPLAY_ADAPTER`) to `DEVPKEY_Device_InstanceId`—and optionally recording `DEVPKEY_Device_LocationPaths` for physical-slot corroboration—gives PowerTamer a persistent, non-parsed adapter anchor distinct from the volatile runtime LUID.

**Label:**

- LUID changes on reboot, driver upgrade, or disable/enable (including mid-boot); SetupAPI device path reuse across system starts and opaque rule; Device Instance ID cross-restart persistence; PCI ID properties: **DOCUMENTED CONTRACT**.
- PCI Location Path physical-slot format: **DOCUMENTED IMPLEMENTATION**.
- `adapterDevicePath` cross-boot stability in CCD utilities: **OBSERVED** (and **INFERRED** from the SetupAPI contract).
- Stability across clean driver reinstallation, PCIe slot moves, firmware bus renumbering, or hardware swaps: **UNKNOWN**.

**Sources:**

- [DXCoreAdapterProperty — Members (`InstanceLuid`, `HardwareID`, `HardwareIDParts`)](https://learn.microsoft.com/en-us/windows/win32/api/dxcore_interface/ne-dxcore_interface-dxcoreadapterproperty)
- [DisplayAdapter — Properties (`Id`, `DeviceInterfacePath`, PCI IDs)](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displayadapter?view=winrt-28000)
- [DISPLAYCONFIG_ADAPTER_NAME — Members (`adapterDevicePath`)](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_adapter_name)
- [SetupDiGetDeviceInterfaceDetailW — Remarks](https://learn.microsoft.com/en-us/windows/win32/api/setupapi/nf-setupapi-setupdigetdeviceinterfacedetailw)
- [SetupDiGetDeviceInterfaceDetail (MicrosoftDocs/sdk-api) — Remarks (reuse and do-not-parse rule)](https://github.com/MicrosoftDocs/sdk-api/blob/docs/sdk-api-src/content/setupapi/nf-setupapi-setupdigetdeviceinterfacedetaila.md)
- [GUID_DEVINTERFACE_DISPLAY_ADAPTER — Device Interface Class](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/guid-devinterface-display-adapter)
- [Device Instance IDs — Overview & Persistence](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/device-instance-ids)
- [SetupDiGetDeviceInstanceIdA — Note (`DEVPKEY_Device_InstanceId`)](https://learn.microsoft.com/en-us/windows/win32/api/setupapi/nf-setupapi-setupdigetdeviceinstanceida)
- [Hard Disk Location Path Format — `DEVPKEY_Device_LocationPaths`](https://learn.microsoft.com/en-us/windows-hardware/manufacture/desktop/hard-disk-location-path-format?view=windows-11)
- [Deploying Graphics Devices Using DDA — Locate the device's location path](https://learn.microsoft.com/en-us/windows-server/virtualization/hyper-v/deploy/deploying-graphics-devices-using-dda)
- [Obtaining PCI Segment Values — `DEVPKEY_Device_LocationInfo`](https://learn.microsoft.com/en-us/windows-hardware/drivers/pci/obtaining-pci-segment-values)
- [Vantage Display Manager — Architecture / Identity (indexed excerpt)](https://github.com/inakizamores/vantagedisplaymanager)

**Experiment if needed:**
Cross-reboot persistence of `adapterDevicePath` and `DEVPKEY_Device_InstanceId` is already established by SetupAPI and PnP contracts; passive verification across routine GPU driver upgrades and disable/enable resets is included in Experiment #5 (Campaign 1).

### 3. Visibility when a DisplayPort monitor deasserts HPD in deep sleep

**Question:** When a DisplayPort monitor deasserts hot-plug detect (deep sleep / powered off), what remains visible: does the target still appear with `QDC_ALL_PATHS` (`targetAvailable = false`)? Are its `monitorDevicePath` and EDID data still readable? Does the monitor PnP device node go "not present"?

**Answer:**
Analyzing DisplayPort HPD loss requires keeping **seven distinct states** conceptually separate, because losing one does not unconditionally prove the state of the others:

1. **WDDM hardware model existence:** Static onboard video outputs are enumerated by the miniport driver at adapter start (`DxgkDdiQueryChildRelations`), whereas dynamic targets (MST/USB4) are reported and removed dynamically via `DXGK_CONNECTION_CHANGE` (**DOCUMENTED IMPLEMENTATION**, [Enumerating Child Devices](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/enumerating-child-devices-of-a-display-adapter), [DXGK_CONNECTION_CHANGE](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/d3dkmddi/ns-d3dkmddi-_dxgk_connection_change)).
2. **Current CCD enumeration (`QDC_ALL_PATHS`):** `QueryDisplayConfig(QDC_ALL_PATHS)` returns all possible source-to-target combinations with inactive combinations placed after active ones, and Microsoft cautions that *"This flag may be very expensive to compute."* (**DOCUMENTED CONTRACT**, [QueryDisplayConfig](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-querydisplayconfig), [Path Priority Order](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/path-priority-order)). However, Microsoft's [QueryDisplayConfig Summary and Scenarios](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/querydisplayconfig-summary-and-scenarios) describes `QueryDisplayConfig` as enumerating *"all of the individual paths that are possible for the current set of connected monitors"* (**DOCUMENTED IMPLEMENTATION**). Consequently, static target enumeration at the miniport layer does **not** contractually prove that an HPD-dropped target permanently remains in `QDC_ALL_PATHS` with `targetAvailable = FALSE`; while `targetAvailable = FALSE` is documented during asynchronous removal (**DOCUMENTED CONTRACT**, [DISPLAYCONFIG_PATH_TARGET_INFO](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_path_target_info)) and sample CCD code filters on `targetAvailable` (**OBSERVED**, [Microsoft Q&A #58261](https://learn.microsoft.com/en-us/answers/questions/58261/display-duplicate-optionally-with-three-monitors-c)), permanent post-teardown visibility of an HPD-dropped static (or dynamic) target in `QDC_ALL_PATHS` is **INFERRED / UNKNOWN** pending direct hardware testing.
3. **Monitor availability on the target (`targetAvailable` / `IsConnected`):** Under ordinary HPD removal, an interruptible WDDM driver calls `DxgkCbIndicateChildStatus` with `Connected = FALSE` (**DOCUMENTED IMPLEMENTATION**, [Monitor Hot Plug Detection](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/monitor-hot-plug-detection)). During asynchronous teardown, an active path may transiently report `targetAvailable = FALSE` until Windows finishes processing removal (**DOCUMENTED CONTRACT**).
4. **Desktop path activity (`DISPLAYCONFIG_PATH_ACTIVE`):** Once OS teardown completes, the path is no longer active on the desktop unless **virtual persistence** (`DISPLAYCONFIG_TARGET_FORCED_AVAILABILITY_*` / `DisplayTargetPersistence`: `BootPersisted`, `TemporaryPersisted`, or `PathPersisted`) keeps the monitor virtually attached when hardware reports no connected display (**DOCUMENTED CONTRACT**, [DISPLAYCONFIG_PATH_TARGET_INFO](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_path_target_info), [DisplayTargetPersistence](https://github.com/MicrosoftDocs/winrt-api/blob/docs/windows.devices.display.core/displaytargetpersistence.md)). Ordinary HPD removal must also be distinguished from **Windows 11 Rapid HPD mitigation** (introduced in Insider build 21287+ to stop desktop window rearrangement during DisplayPort multi-monitor sleep/wake, [DirectX Developer Blog](https://devblogs.microsoft.com/directx/avoid-unexpected-app-rearrangement/)): Microsoft documents the user-facing layout preservation (**DOCUMENTED IMPLEMENTATION**), not whether Rapid HPD alters `QDC_ALL_PATHS`, `targetAvailable`, `DEVPKEY_Device_IsPresent`, or `WmiMonitorID` during deep sleep (**UNKNOWN**).
5. **Monitor PnP device node presence and live vs. cached EDID:**
  - Because `dxgkrnl` creates a monitor PDO for interruptible video outputs only while a monitor is known to be connected (**DOCUMENTED IMPLEMENTATION**), ordinary HPD loss transitions the monitor devnode to **non-present (phantom)**—excluded by `CM_LOCATE_DEVNODE_NORMAL`, still reachable via `CM_LOCATE_DEVNODE_PHANTOM`, with `DEVPKEY_Device_IsPresent` turning `FALSE` (**DOCUMENTED CONTRACT** for PnP phantom devnode semantics via [CM_Locate_DevNode_ExW](https://learn.microsoft.com/en-us/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_locate_devnode_exw); **INFERRED** for ordinary HPD loss; **UNKNOWN** under Windows 11 Rapid HPD or virtual persistence).
  - In `DISPLAYCONFIG_TARGET_DEVICE_NAME`, when `DisplayConfigGetDeviceInfo` cannot retrieve monitor info or a target is forced without a monitor, `monitorFriendlyDeviceName` is a NULL string and all `flags` bits (including `edidIdsValid`, gating `edidManufactureId` and `edidProductCodeId`) are cleared (**DOCUMENTED CONTRACT**). That Win32 reference does **not** state whether `monitorDevicePath` is cleared or preserved when `targetAvailable = FALSE` (**UNKNOWN**). By contrast, WinRT `DisplayTarget.DeviceInterfacePath` and `DisplayTarget.TryGetMonitor()` explicitly return `null` when no monitor was connected at object creation (**DOCUMENTED CONTRACT**, [DisplayTarget](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget?view=winrt-28000), [DisplayTarget.TryGetMonitor](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget.trygetmonitor?view=winrt-28000)).
  - At the kernel WDDM I2C layer, `DxgkDdiI2CTransmitDataToDisplay` and `DxgkDdiI2CReceiveDataFromDisplay` document `STATUS_GRAPHICS_MONITOR_NOT_CONNECTED` as a possible return code when no monitor is connected to `VidPnTargetId` (**DOCUMENTED CONTRACT**). By contrast, Windows persists historical EDID blobs under `HKLM\SYSTEM\CurrentControlSet\Enum\DISPLAY\<ID>\<Instance>\Device Parameters\EDID` (**OBSERVED**, [KTC Support Guide](https://us.ktcplay.com/blogs/support-tips/reading-edid-on-windows-what-your-monitor-reports), [Microsoft Q&A #1525390](https://learn.microsoft.com/en-us/answers/questions/1525390/command-to-get-monitor-model-number-and-serial-num)); **registry-cached EDID is historical metadata on disk and must never be confused with live monitor identity or current physical presence**.
6. **DDC/CI reachability:** Evaluated separately in Section B7 (neither target inactivity nor HPD drop alone establishes every link-layer detail of AUX power-down or cached-handle survival).
7. **Physical panel illumination:** Independent of OS virtual persistence or external EDID emulation.

**Label:**

- `QDC_ALL_PATHS` inactive-after-active ordering, transient `targetAvailable = FALSE`, `DISPLAYCONFIG_TARGET_DEVICE_NAME` flag/name clearing, `DisplayTarget.DeviceInterfacePath`/`TryGetMonitor` returning `null`, `DisplayTargetPersistence` modes, PnP `PHANTOM` devnode semantics, and WDDM I2C `STATUS_GRAPHICS_MONITOR_NOT_CONNECTED` as a possible return code: **DOCUMENTED CONTRACT**.
- WDDM `DxgkDdiQueryChildRelations` / `DxgkCbIndicateChildStatus` PDO lifecycle, `QueryDisplayConfig` "connected monitors" summary, and Windows 11 Rapid HPD window-rearrangement mitigation: **DOCUMENTED IMPLEMENTATION**.
- DisplayPort deep sleep severing HPD, sample code filtering on `targetAvailable`, and persisted registry EDID reads: **OBSERVED**.
- Ordinary HPD loss transitioning monitor devnodes to phantom; static target survival in `QDC_ALL_PATHS`: **INFERRED**.
- Exact `monitorDevicePath` value when `targetAvailable = FALSE`, permanent post-teardown `QDC_ALL_PATHS` visibility of static/dynamic HPD-dropped targets, and Windows 11 Rapid HPD impact on `DEVPKEY_Device_IsPresent` / `WmiMonitorID`: **UNKNOWN**.

**Sources:**

- [QueryDisplayConfig — Parameters (`QDC_ALL_PATHS`)](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-querydisplayconfig)
- [Path Priority Order — `QDC_ALL_PATHS` and Inactive Paths](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/path-priority-order)
- [QueryDisplayConfig Summary and Scenarios — Enumeration Capabilities](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/querydisplayconfig-summary-and-scenarios)
- [DISPLAYCONFIG_PATH_TARGET_INFO — Members (`targetAvailable`, `statusFlags`)](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_path_target_info)
- [DISPLAYCONFIG_TARGET_DEVICE_NAME — Members, Remarks](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_target_device_name)
- [DisplayTarget — Properties (`DeviceInterfacePath`, `MonitorPersistence`)](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget?view=winrt-28000)
- [DisplayTargetPersistence (MicrosoftDocs/winrt-api) — Enum Fields](https://github.com/MicrosoftDocs/winrt-api/blob/docs/windows.devices.display.core/displaytargetpersistence.md)
- [DisplayTarget.TryGetMonitor — Returns](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget.trygetmonitor?view=winrt-28000)
- [CM_Locate_DevNode_ExW — Parameters (`CM_LOCATE_DEVNODE_NORMAL`, `CM_LOCATE_DEVNODE_PHANTOM`)](https://learn.microsoft.com/en-us/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_locate_devnode_exw)
- [Monitor Hot Plug Detection — HPD Interruptible Notification](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/monitor-hot-plug-detection)
- [Enumerating Child Devices of a Display Adapter — PDO Creation](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/enumerating-child-devices-of-a-display-adapter)
- [DirectX Developer Blog — Avoid Unexpected App Rearrangement (Rapid HPD)](https://devblogs.microsoft.com/directx/avoid-unexpected-app-rearrangement/)
- [KTC Support Guide — Reading EDID on Windows 11 Registry Storage](https://us.ktcplay.com/blogs/support-tips/reading-edid-on-windows-what-your-monitor-reports)
- [Microsoft Q&A #1525390 — Windows 11 `Device Parameters\EDID` Storage](https://learn.microsoft.com/en-us/answers/questions/1525390/command-to-get-monitor-model-number-and-serial-num)

**Experiment if needed:**
**Tier 1 Priority (Campaign 1, Experiment #2 in Part III).** On a Windows 11 PC with a DisplayPort monitor that drops HPD in deep sleep (observed over SSH or from a second display, with zero DDC polling), log at 5-second intervals across active -> idle -> deep sleep -> wake: (1) `QueryDisplayConfig(QDC_ALL_PATHS)` entries (`targetInfo.id`, `targetAvailable`, `statusFlags`, `DISPLAYCONFIG_PATH_ACTIVE`), (2) `DisplayConfigGetDeviceInfo(GET_TARGET_NAME)` (`flags`, `monitorDevicePath`, `monitorFriendlyDeviceName`), (3) `CM_Locate_DevNode` (`NORMAL` vs. `PHANTOM`) and `DEVPKEY_Device_IsPresent`, (4) `WmiMonitorID` presence, and (5) `DisplayMonitor::FromInterfaceIdAsync` behavior on the previously recorded interface path.

### 4. Monitor device instance ID reuse and UID suffix derivation

**Question:** When it comes back on the same connector, does Windows reuse the same monitor device instance ID (the `DISPLAY\<EDID>\<UID>` instance and its `UID` suffix), and how is that `UID` derived (connector, EDID, enumeration order)?

**Answer:**

- **PnP construction rules (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION):** During initialization, `dxgkrnl` calls `DxgkDdiQueryDeviceDescriptor` to read the first 128-byte EDID block, which provides the *"PnP hardware ID, instance ID, compatible IDs, and device text"* (**DOCUMENTED IMPLEMENTATION**, [Enumerating Child Devices](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/enumerating-child-devices-of-a-display-adapter)). The PnP manager then forms the Device Instance ID from the bus-reported Device ID, `BusQueryInstanceID`, and `DEVICE_CAPABILITIES.UniqueID` (**DOCUMENTED CONTRACT**, [Device Instance IDs](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/device-instance-ids), [Instance IDs](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/instance-ids), [IRP_MN_QUERY_ID](https://learn.microsoft.com/en-us/windows-hardware/drivers/kernel/irp-mn-query-id)). When `UniqueID` is `FALSE`, *"the PnP manager enhances the instance ID by adding information about the device's parent and thus makes the ID unique on the computer"* (**DOCUMENTED CONTRACT**). Microsoft guarantees that a Device Instance ID *"is persistent across system restarts"* (**DOCUMENTED CONTRACT**), and notes under [DisplayTarget.StableMonitorId](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget.stablemonitorid?view=winrt-28000) that reconnecting the same monitor to a different GPU or a different output on the same GPU can change `DeviceInterfacePath` (**DOCUMENTED CONTRACT**).
- **Observed format and undocumented derivation (OBSERVED / UNKNOWN):** Across Microsoft Q&A, Intel driver bug reports, and Monitorian diagnostic logs, monitor instance IDs are **OBSERVED** in the form `DISPLAY\<MfgProdID>\<ParentPrefix>&UID<decimal>` (for example, `DISPLAY\SDC418C\4&108A377A&7&UID8388688`, `DISPLAY\MSI3CD6\5&31b3ccc9&0&UID4354`), where distinct targets on the same GPU share `<ParentPrefix>` and differ in the decimal `UID` suffix ([Intel Community #1760216](https://community.intel.com/t5/Intel-Arc-Discrete-Graphics/Bug-Phantom-display-quot-Digital-Flat-Panel-640x480-60Hz-quot-is/m-p/1760216), [Monitorian #678](https://github.com/emoacht/Monitorian/issues/678)). However, Microsoft does **not** document the exact formula deriving the `UID` suffix (whether it always equals `ChildUid`/`VidPnTargetId`, how EDID or enumeration order affects it, or how dynamic MST/USB4 targets affect it) and does **not** formally guarantee exact Device Instance ID reuse across hot-plug or deep-sleep reconnect cycles (**UNKNOWN**). <!-- machine-data: allow (third-party examples quoted from the cited reports) -->
- **Production design rule:** The undocumented `UID` suffix derivation **must not become a production dependency**. PowerTamer should treat the complete monitor Device Instance ID (and `monitorDevicePath`) strictly as an **opaque string** (consistent with SetupAPI's do-not-parse rule) and obtain connector identity directly from `(adapter identity, targetInfo.id)`.

**Label:**

- PnP Device Instance ID composition, `UniqueID` parent-prefix enhancement, persistence across restarts, and `DeviceInterfacePath` sensitivity to GPU/output changes: **DOCUMENTED CONTRACT**.
- `dxgkrnl` EDID block 0 fetch for PnP IDs: **DOCUMENTED IMPLEMENTATION**.
- `DISPLAY\<MfgProdID>\<ParentPrefix>&UID<decimal>` structure on shared GPU parent prefixes: **OBSERVED**.
- Exact `UID` suffix derivation formula and guaranteed reuse across HPD drop/reconnect or dynamic MST re-enumeration: **UNKNOWN**.

**Sources:**

- [Device Instance IDs — Creation & Persistence](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/device-instance-ids)
- [Instance IDs — `UniqueID` Capability Rules](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/instance-ids)
- [IRP_MN_QUERY_ID — `BusQueryInstanceID` & Parent Prefix Enhancement](https://learn.microsoft.com/en-us/windows-hardware/drivers/kernel/irp-mn-query-id)
- [Enumerating Child Devices of a Display Adapter — EDID Read for PnP IDs](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/enumerating-child-devices-of-a-display-adapter)
- [DisplayTarget.StableMonitorId — Remarks](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget.stablemonitorid?view=winrt-28000)
- [Intel Arc Community #1760216 — Shared GPU Parent Prefix with Distinct Target UIDs](https://community.intel.com/t5/Intel-Arc-Discrete-Graphics/Bug-Phantom-display-quot-Digital-Flat-Panel-640x480-60Hz-quot-is/m-p/1760216)
- [Monitorian #678 — Observed Monitor Instance ID](https://github.com/emoacht/Monitorian/issues/678)

**Experiment if needed:**
**Tier 3 Deferred (Experiment #12 in Part III).** Because PowerTamer should treat Device Instance IDs as opaque and read connector identity from `targetInfo.id`, investigating the exact numeric `UID` suffix formula has low architectural value unless a concrete requirement emerges. Simply logging whether the full opaque Device Instance ID string stays unchanged across nominal deep sleep/wake is folded at zero cost into Experiment #5 (Campaign 1).

### 5. Windows.Devices.Display.Core guarantees and non-compositor desktop access

**Question:** `Windows.Devices.Display.Core` (`DisplayManager`, `DisplayTarget`, `DisplayAdapter`): what do `DisplayTarget.StableMonitorId`, `AdapterRelativeId`, `IsStale`, `IsConnected` and `DisplayTarget.IsSame` guarantee? Can a desktop (non-compositor) app read targets that are not currently active? Any restrictions?

**Answer:**

- **`DisplayTarget` contracts (DOCUMENTED CONTRACT, Windows 10 1809+ / build 17763):**

| Member | Documented Guarantee & Exceptions |
| --- | --- |
| `StableMonitorId` | Opaque string (must not be parsed or displayed to users) designed to persist monitor-specific settings regardless of which GPU adapter or connector the monitor attaches to. **Documented exceptions:** (1) when two completely identical monitors are connected simultaneously, Windows regenerates `StableMonitorId` to include a connector reference for uniqueness; (2) monitors exposing different hardware identifiers per input port may yield a different `StableMonitorId` per input. |
| `AdapterRelativeId` | Driver-defined `UINT32` uniquely identifying the connector across device starts and reboots; unique only within its adapter, unrelated to the connected monitor, and explicitly documented as the legacy Display Config "target ID". |
| `IsStale` | Sole mutable property on an otherwise immutable `DisplayTarget` snapshot. Returns `true` if system display state (or the connected monitor) may have changed since object creation; caller must re-enumerate via `DisplayManager.GetCurrentTargets()`. |
| `IsConnected` | Immutable Boolean snapshot reporting whether a monitor was connected to this target *when the `DisplayTarget` object was created*. |
| `IsSame(DisplayTarget)` | Compares `Adapter` and `AdapterRelativeId` to match newly enumerated `DisplayTarget` snapshots to the same underlying hardware target (whereas `IsEqual` checks equivalence of all properties). |

- **Unresolved `StableMonitorId` lifecycle question (UNKNOWN):** Microsoft documents that connecting two indistinguishable monitors simultaneously regenerates `StableMonitorId` to incorporate a connector reference ([DisplayTarget.StableMonitorId](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget.stablemonitorid?view=winrt-28000)), but does **not** document what happens to the original monitor's `StableMonitorId` when that second identical monitor is connected and subsequently disconnected: does the first monitor's ID mutate immediately upon connecting the second monitor, remain connector-qualified after removal, or revert to its original connector-independent string? This directly limits trusting `StableMonitorId` as an immutable primary key without fallback correlation.
- **Inactive-but-connected vs. unconnected target enumeration and non-compositor desktop access (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION / OBSERVED / UNKNOWN):**
  - `DisplayManager.GetCurrentTargets()` enumerates all display targets currently present on the system—which Microsoft notes can exceed physically connected monitors (for example, multiple DisplayPort targets per port for daisy-chaining), covering **both unconnected targets (`IsConnected == false`) and connected targets (`IsConnected == true`), whether active or inactive** (**DOCUMENTED CONTRACT** for `GetCurrentTargets`/`IsConnected` and **DOCUMENTED IMPLEMENTATION** for daisy-chain targets).
  - `DisplayManager.TryReadCurrentStateForAllTargets()` creates a read-only `DisplayState` populated with the entire system display state for all targets (**DOCUMENTED CONTRACT**, [TryReadCurrentStateForAllTargets](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaymanager.tryreadcurrentstateforalltargets?view=winrt-28000)), though the reference page does not explicitly specify how inactive-but-connected targets versus unconnected targets are represented as `DisplayPath` entries inside that `DisplayState` (**UNKNOWN**).
  - **Ownership and edition restrictions (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION):** Acquiring exclusive ownership (`TryAcquireTarget`) is restricted to custom compositors driving pre-designated HMDs or "specialized" displays (requiring Windows 10 2004+ **Enterprise, Pro for Workstations, or IoT Enterprise**; software EDID overrides are disallowed), and indirect display drivers cannot be used with `CreateDisplayDevice` ([Specialized Monitors Compositor](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/specialized-monitors-compositor)).
  - **Unpackaged desktop read-only access (OBSERVED / UNKNOWN):** Microsoft does **not** explicitly document whether unpackaged, non-elevated Win32 desktop apps on **Windows 11 Home or Pro** are contractually permitted to call the *read-only* APIs (`DisplayManager.Create(None)`, `GetCurrentTargets()`, `TryReadCurrentStateForAllTargets()`) without special capabilities (**UNKNOWN**). Third-party desktop code ([songplayer #259](https://github.com/zbynekdrlik/songplayer/issues/259) PowerShell WinRT and Intel's [GetEDID](https://github.com/kpsam2000Intel/GetEDID/blob/main/main.cpp) sample) **OBSERVED** `DisplayManager::Create(None)` and `GetCurrentTargets()` succeeding read-only on desktop systems. **Design rule:** Do not make `Windows.Devices.Display.Core` a mandatory PowerTamer dependency until non-elevated unpackaged access is validated on both Windows 11 Home and Pro.

**Label:**

- Guarantees of `StableMonitorId`, `AdapterRelativeId`, `IsStale`, `IsConnected`, `IsSame`, `GetCurrentTargets`, `TryReadCurrentStateForAllTargets`, and specialized-display ownership/edition restrictions: **DOCUMENTED CONTRACT**.
- Multi-target daisy-chain enumeration and custom compositor architecture: **DOCUMENTED IMPLEMENTATION**.
- Read-only `DisplayManager::Create(None)` / `GetCurrentTargets()` working from standard desktop tools: **OBSERVED**.
- `StableMonitorId` mutation/reversion when an identical second monitor is plugged and unplugged; exact `DisplayState` representation of inactive-connected vs. unconnected targets; official capability/edition guarantee for unpackaged read-only desktop access on Home/Pro: **UNKNOWN**.

**Sources:**

- [DisplayTarget.StableMonitorId — Description, Remarks](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget.stablemonitorid?view=winrt-28000)
- [DisplayTarget.StableMonitorId (MicrosoftDocs/winrt-api) — Remarks](https://github.com/MicrosoftDocs/winrt-api/blob/docs/windows.devices.display.core/displaytarget_stablemonitorid.md)
- [DisplayTarget — Properties, Methods, Remarks](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget?view=winrt-28000)
- [DisplayTarget.IsConnected (MicrosoftDocs/winrt-api) — Description](https://github.com/MicrosoftDocs/winrt-api/blob/docs/windows.devices.display.core/displaytarget_isconnected.md)
- [DisplayManager — Methods](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaymanager?view=winrt-28000)
- [DisplayManager.TryReadCurrentStateForAllTargets — Definition](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaymanager.tryreadcurrentstateforalltargets?view=winrt-28000)
- [DisplayState.GetPathForTarget (MicrosoftDocs/winrt-api) — Description](https://github.com/MicrosoftDocs/winrt-api/blob/docs/windows.devices.display.core/displaystate_getpathfortarget_321523760.md)
- [Specialized Monitors Compositor — Requirements, Physical Hardware Enumeration, Known Limitations](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/specialized-monitors-compositor)
- [songplayer #259 — Observed PowerShell WinRT `DisplayManager.GetCurrentTargets()` (indexed excerpt)](https://github.com/zbynekdrlik/songplayer/issues/259)
- [kpsam2000Intel/GetEDID — Observed C++/WinRT `DisplayManager::Create(None)` (indexed excerpt)](https://github.com/kpsam2000Intel/GetEDID/blob/main/main.cpp)

**Experiment if needed:**
**Tier 2 Priority (Campaign 3, Experiment #7 in Part III).** From an unpackaged, non-elevated Win32/Rust test executable on Windows 11 Home and Pro, call `DisplayManager::Create(DisplayManagerOptions::None)`, `GetCurrentTargets()`, and `TryReadCurrentStateForAllTargets()`. Record HRESULTs, inspect inactive-but-connected targets versus unconnected targets (`IsConnected` vs. `DisplayState::GetPathForTarget`), and (if two identical monitors are available) record `StableMonitorId` before connecting the second unit, while both are connected, and after disconnecting the second unit.

### 6. EDID identity reliability, DisplayMonitor/WmiMonitorID vs DISPLAYCONFIG, and hubs/KVMs/emulators

**Question:** EDID identity: reliability of the numeric and string serial numbers; known monitors with empty or duplicated serials; `WmiMonitorID` vs `DISPLAYCONFIG` data; behaviour behind MST hubs, docks, KVMs and EDID emulators.

**Answer:**

- **Normative VESA E-EDID serial fields (DOCUMENTED CONTRACT):** Under VESA E-EDID Release A Rev. 1/2 ([VESA-EEDID-A1.pdf](https://glenwing.github.io/docs/VESA-EEDID-A1.pdf), [VESA-EEDID-A2.pdf](https://glenwing.github.io/docs/VESA-EEDID-A2.pdf)), **both** serial fields are optional:
  - **ID Serial Number (bytes 12–15 / `0Ch`–`0Fh`):** 32-bit little-endian integer; VESA explicitly removed the restriction against `00h 00h 00h 00h` in Release A Rev. 1.
  - **Display Product Serial Number Descriptor (tag `0xFF`, Section 3.10.3.1, referenced in CTA-861):** Up to 13 ASCII characters, LF-terminated (`0x0A`) and space-padded (`0x20`).
- **Observed real-world serial unreliability (OBSERVED — audited):**
  - **Placeholder numeric serials (`0x01010101` / `16843009`):** Observed in `ddcutil` EDID synopses for HP 22cwa (alphanumeric `6CM7430V5C`, [ddcutil #389](https://github.com/rockowitz/ddcutil/issues/389)), ViewSonic VX2457 (alphanumeric `TXC143300082`, [ddcutil #433](https://github.com/rockowitz/ddcutil/issues/433)), and an AUO panel (`0x21ed`, [ddcutil #431](https://github.com/rockowitz/ddcutil/issues/431)); in [BetterDisplay #5929](https://github.com/waydabber/BetterDisplay/issues/5929) (two identical units sharing numeric `0x01010101` while carrying distinct alphanumeric serials `T5LMQV009972` and `T5LMQV009974`); in [dots-hyprland #2293](https://github.com/end-4/dots-hyprland/issues/2293) (Horner Electric HDMI `0x01010101`); and in [glpi-agent #94](https://github.com/glpi-project/glpi-agent/issues/94) (HDMI emitting `01010101` where VGA reported a real serial).
  - **Empty or truncated serials:** AUO laptop eDP panels observed with `0x00000000` and empty ASCII serial ([ddcutil #174](https://github.com/rockowitz/ddcutil/issues/174), [ddcutil #169](https://github.com/rockowitz/ddcutil/issues/169), where the maintainer notes monitor models exist lacking both serial fields); [colord #60](https://github.com/hughsie/colord/issues/60) (multiple monitors omitting EDID serials); and Windows [glpi-agent #651](https://github.com/glpi-project/glpi-agent/issues/651) observing BenQ monitors omitting the leading `"ET"` chassis prefix due to EDID truncation (with maintainer noting similar vendor quirks on Acer, Philips, and Samsung).
  - **Identical/duplicated serials (with source verification corrections):** [osquery #8106](https://github.com/osquery/osquery/issues/8106) reports two Samsung monitors appearing identical in EDID (indexed excerpt), and [BetterDisplay #4680](https://github.com/waydabber/BetterDisplay/issues/4680) mentions identical LG SDQHD serials (indexed excerpt only; live fetch inaccessible). Direct verification of [hevengo/displayplacer-layout-manager](https://github.com/hevengo/displayplacer-layout-manager/blob/main/display-identification-facts.md) established that `111222333` (`0x069F6E7D`) on two ASUS VG28UQL1A monitors is a **macOS-assigned dummy numeric serial**, whereas the monitors' true `AlphanumericSerialNumber` values are distinct; likewise, a Samsung S27F350 claim from `LordOS/CHANGELOG.md` could not be confirmed in the live file and is excluded.
  - **Port-dependent EDIDs:** A single physical monitor can report different hardware identifiers or EDID versions across its DisplayPort versus HDMI inputs (**DOCUMENTED CONTRACT** note under [DisplayTarget.StableMonitorId](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget.stablemonitorid?view=winrt-28000); **OBSERVED** in [ddcutil #169](https://github.com/rockowitz/ddcutil/issues/169)).
- **Comparing Windows EDID & Display Identity APIs (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION / OBSERVED):** In addition to `DISPLAYCONFIG` and WMI, **`Windows.Devices.Display.DisplayMonitor`** (distinct from `Windows.Devices.Display.Core`) provides a modern, non-restricted WinRT API for querying monitor metadata and raw hardware descriptors ([DisplayMonitor](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.displaymonitor?view=winrt-28000), [Windows.Devices.Display Namespace](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display?view=winrt-28000)).

| Data Source | Availability & Restrictions | Identity Mapping | Exposed EDID / Hardware Data | Limitations |
| --- | --- | --- | --- | --- |
| `DISPLAYCONFIG_TARGET_DEVICE_NAME` | Win32, Windows 7+ (**DOCUMENTED CONTRACT**) | Keyed by `(adapterId, targetId)` | `edidManufactureId`, `edidProductCodeId`, `monitorFriendlyDeviceName`, `monitorDevicePath`, `outputTechnology`, `connectorInstance` | **Omits EDID serial number** and manufacture date. |
| `Windows.Devices.Display.DisplayMonitor` + `GetDescriptor` | WinRT, Windows 10 1803+ (`UniversalApiContract` v6.0); no specialized-display edition limit (**DOCUMENTED CONTRACT**); **OBSERVED** in desktop apps (Monitorian) | `FromInterfaceIdAsync` takes PnP device interface path (matches `monitorDevicePath`); `FromIdAsync` strictly requires PnP device instance ID (throws `ERROR_FILE_NOT_FOUND` on interface path). Exposes `DisplayAdapterId` and `DisplayAdapterTargetId`. | `GetDescriptor(Edid)` and `GetDescriptor(DisplayId)` return raw `byte[]` (both serial fields plus DisplayID superset); also `DisplayName`, `PhysicalConnector`, native size/DPI/HDR luminance. | Exposes **no runtime OS configuration or active state** (**DOCUMENTED IMPLEMENTATION**); no GDI `\\.\DISPLAYx` name (**OBSERVED**); `DisplayName` can be empty on internal panels (**OBSERVED**); behavior on HPD-dropped monitors is **UNKNOWN**. |
| `WmiMonitorID` (`root\wmi`) | WMI (`Monitor.sys`), Windows Vista+ (**DOCUMENTED CONTRACT**) | Keyed by `InstanceName` | `Active`, `ManufacturerName[]`, `ProductCodeID[]`, `SerialNumberID[]` (NUL-padded `uint16[]`), `UserFriendlyName[]`, `WeekOfManufacture`, `YearOfManufacture` | PDQ docs note `SerialNumberID` maps to tag `0xFF` (**OBSERVED**); fallback to bytes 12–15 when `0xFF` is absent is **UNKNOWN**; returns `NotImplemented` on VMs (**OBSERVED**). |
| `WmiMonitorRawEEdidV1Block` / PnP Registry `EDID` | WMI (`root\wmi`) (**DOCUMENTED CONTRACT**) / `HKLM\...\Enum\DISPLAY\...\Device Parameters\EDID` (**OBSERVED**) | Keyed by monitor instance | Full raw 128-byte base and extension blocks (both numeric bytes 12–15 and tag `0xFF` ASCII) | Registry copy persists offline—historical cache only, **not** proof of live presence. |

- **MST hubs, docks, KVMs, and EDID emulators (OBSERVED):**
  - **MST hubs and USB-C/Thunderbolt docks:** Observed in `ddcutil` ([ddcutil #383](https://github.com/rockowitz/ddcutil/issues/383), [ddcutil #174](https://github.com/rockowitz/ddcutil/issues/174), [ddcutil #169](https://github.com/rockowitz/ddcutil/issues/169)) to expose duplicate "phantom" I2C buses, lose I2C/DDC signaling across internal DP-to-HDMI converters, or suffer intermittent EDID read failures; bandwidth-limited docks/cables can also strip CTA-861/DisplayID extension blocks ([KTC Support Guide](https://us.ktcplay.com/blogs/support-tips/reading-edid-on-windows-what-your-monitor-reports)).
  - **KVMs:** Non-emulating KVMs drop HPD/EDID on unselected hosts (triggering Windows disconnect), whereas emulating KVMs can substitute a generic fixed profile, copy only 128 bytes, strip serial numbers, or present identical emulated EDIDs on multiple ports ([TESmart KVM EDID Analysis](https://www.tesmart.com/a/shop/blogs/news/kvm-black-screen-or-refresh-rate-drop-how-edid-data-causes-display-issues), [Level1Techs KVM FAQ](https://forum.level1techs.com/t/official-l1techs-kvm-faq-ultimate-guide-help/186196?page=29)).
  - **EDID emulators:** Keep HPD and a stored EDID alive when the physical monitor is off (preventing topology teardown), but can hide/replace the panel's true serial number and decouple Windows' "connected" state from actual physical panel power ([Maple Systems EDID Emulation](https://maplesystems.com/edid-emulation-for-digital-signage/), [TESmart](https://www.tesmart.com/a/shop/blogs/news/kvm-black-screen-or-refresh-rate-drop-how-edid-data-causes-display-issues)).
- **Structured identity model and qualified EDID serial evidence:** Rather than concatenating every mutable field into a rigid composite key, PowerTamer should separate six identity layers:
  1. **Persistent adapter + logical connector identity:** `(Adapter Device Instance ID / interface path, targetInfo.id)`.
  2. **Monitor-specific identity evidence (contextual, not absolute proof):** Filtering known placeholder values such as `0x00000000` and `0x01010101` is a useful heuristic, but **does not establish that every remaining serial value is genuine or globally unique**—non-placeholder serials (tag `0xFF` ASCII and/or bytes 12–15) remain contextual identity evidence subject to unit collisions, vendor truncation, and port-dependent EDIDs (alongside optional `StableMonitorId` if validated).
  3. **Descriptive EDID metadata:** Manufacturer, product code, manufacture week/year, friendly name, and EDID/DisplayID hash (useful as a model/configuration fingerprint, **not** guaranteed unique per physical unit).
  4. **Historical topology:** Prior connector-to-monitor mapping.
  5. **Operational continuity:** In the nominal PowerTamer workflow, the app observed the monitor on `(adapter, targetId)`, initiated power-off, and recovers that same port without hardware changes.
  6. **Epistemic boundary between missing, non-contradictory, and contradictory evidence:** Treat *missing* data (unavailable EDID while asleep, blank serial) as neutral rather than contradictory; flag *positive contradictory evidence* (a different manufacturer/product or conflicting non-placeholder serial appearing on the port); and **do not assume that the absence of contradictory evidence proves identical physical monitor identity** (for example, swapping two identical monitors with blank or colliding serials on the same port produces no contradiction). Some topologies remain fundamentally indistinguishable through available OS APIs.

**Label:**

- VESA E-EDID optional numeric/ASCII serial fields; `DISPLAYCONFIG_TARGET_DEVICE_NAME`, `Windows.Devices.Display.DisplayMonitor`/`GetDescriptor`, `WmiMonitorID`, and `WmiMonitorRawEEdidV1Block` schemas and input-ID contracts: **DOCUMENTED CONTRACT**.
- `DisplayMonitor` lacking runtime OS configuration state: **DOCUMENTED IMPLEMENTATION**.
- Real-world placeholder/blank/truncated/duplicated serials (with ASUS VG28UQL1A corrected to macOS dummy behavior), `DisplayMonitor` desktop usage and internal-panel empty `DisplayName`, and MST/dock/KVM/emulator distortions: **OBSERVED**.
- `WmiMonitorID.SerialNumberID` fallback behavior when tag `0xFF` is absent; `DisplayMonitor::FromInterfaceIdAsync` behavior on HPD-dropped monitors: **UNKNOWN**.

**Sources:**

- [VESA E-EDID Standard Release A, Rev. 1 — Section 3.4 Zero Serial](https://glenwing.github.io/docs/VESA-EEDID-A1.pdf)
- [VESA E-EDID Standard Release A, Rev. 2 — Section 3.4.3 ID Serial Number, Section 3.10.3.1 Tag `FFh`](https://glenwing.github.io/docs/VESA-EEDID-A2.pdf)
- [DisplayMonitor — Properties, `FromIdAsync`, `FromInterfaceIdAsync`, `GetDescriptor`](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.displaymonitor?view=winrt-28000)
- [DisplayMonitor.FromInterfaceIdAsync (MicrosoftDocs/winrt-api) — Win32 Interop & Sample](https://github.com/MicrosoftDocs/winrt-api/blob/docs/windows.devices.display/displaymonitor_frominterfaceidasync_1923441009.md)
- [MicrosoftDocs/winrt-api #378 — `FromIdAsync` vs. `FromInterfaceIdAsync` `ERROR_FILE_NOT_FOUND`](https://github.com/MicrosoftDocs/winrt-api/issues/378)
- [Windows.Devices.Display Namespace — `DisplayMonitorDescriptorKind`](https://learn.microsoft.com/en-us/uwp/api/windows.devices.display?view=winrt-28000)
- [DISPLAYCONFIG_TARGET_DEVICE_NAME — Members](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_target_device_name)
- [WmiMonitorID — Syntax, Properties](https://learn.microsoft.com/en-us/windows/win32/wmicoreprov/wmimonitorid)
- [WmiMonitorRawEEdidV1Block — Raw E-EDID Block Class](https://learn.microsoft.com/en-us/windows/win32/wmicoreprov/wmimonitorraweedidv1block)
- [WmiGetMonitorRawEEdidV1Block — Raw E-EDID Block Method](https://learn.microsoft.com/en-us/windows/win32/wmicoreprov/wmigetmonitorraweedidv1block-wmimonitordescriptormethods)
- [PDQ Inventory Displays Documentation — Tag `0xFF` vs. `WmiMonitorID.SerialNumberID`](https://docs.pdq.com/current-version/Inventory/computer_data_sources_displays.htm)
- [hevengo/displayplacer-layout-manager — ASUS VG28UQL1A macOS Dummy Numeric Serial vs. Real Alphanumeric Serial (verified in full)](https://github.com/hevengo/displayplacer-layout-manager/blob/main/display-identification-facts.md)
- [BetterDisplay #5929 — Duplicate `0x01010101` with Distinct Alphanumeric Serials (indexed excerpt)](https://github.com/waydabber/BetterDisplay/issues/5929)
- [BetterDisplay #4680 — LG SDQHD Identical Serials (indexed excerpt only; live fetch inaccessible)](https://github.com/waydabber/BetterDisplay/issues/4680)
- [ddcutil #389 (HP 22cwa), #433 (ViewSonic VX2457), #431 (AUO) — `0x01010101` Binary Serials (indexed excerpts):](https://github.com/rockowitz/ddcutil/issues/389) [ddcutil #433](https://github.com/rockowitz/ddcutil/issues/433), [ddcutil #431](https://github.com/rockowitz/ddcutil/issues/431)
- [ddcutil #383 (MST Dock Phantom Buses & DP-to-HDMI DDC Loss), #174 (Zero Serial), #169 (Port-Dependent EDID) (indexed excerpts):](https://github.com/rockowitz/ddcutil/issues/383) [ddcutil #174](https://github.com/rockowitz/ddcutil/issues/174), [ddcutil #169](https://github.com/rockowitz/ddcutil/issues/169)
- [glpi-agent #94 (HDMI `01010101`) & #651 (BenQ Prefix Truncation) (indexed excerpts):](https://github.com/glpi-project/glpi-agent/issues/94) [glpi-agent #651](https://github.com/glpi-project/glpi-agent/issues/651)
- [Monitorian #8 — `DisplayMonitor.DisplayName` Empty on Internal Panels (indexed excerpt)](https://github.com/emoacht/Monitorian/issues/8)
- [Stack Overflow #78179265 — `DisplayMonitor` Lacking GDI Device Name](https://stackoverflow.com/questions/78179265/displaymonitor-to-forms-screen-mapping)
- [Stack Overflow #79377043 — `WmiMonitorID` `NotImplemented` on VMs](https://stackoverflow.com/questions/79377043/powershell-script-on-virtual-machines-notimplemented-root-wmiwmimonitorid)
- [TESmart KVM EDID Analysis](https://www.tesmart.com/a/shop/blogs/news/kvm-black-screen-or-refresh-rate-drop-how-edid-data-causes-display-issues)
- [Maple Systems — EDID Emulation for Digital Signage](https://maplesystems.com/edid-emulation-for-digital-signage/)

**Experiment if needed:**
Fold `DisplayMonitor::FromInterfaceIdAsync` + `GetDescriptor(Edid)` readback checks into Experiment #2 (Campaign 1) to evaluate `DisplayMonitor` behavior during HPD loss, and Experiment #11 (Campaign 3) for MST/KVM topologies.

## B. DDC/CI reachability

### 7. Physical monitor handle lifetime, invalidation, and inactive-connector I2C access

**Question:** Physical monitor handles (`dxva2` `GetPhysicalMonitorsFromHMONITOR`): lifetime rules, what invalidates them, whether DDC/CI can reach a monitor whose target is inactive or has no `HMONITOR`, and whether any supported API reaches the I2C/DDC channel of an inactive connector.

**Answer:**

- **Lifetime rules (DOCUMENTED CONTRACT):** `GetPhysicalMonitorsFromHMONITOR` populates a caller-allocated array of `PHYSICAL_MONITOR` structures sized by `GetNumberOfPhysicalMonitorsFromHMONITOR` (a single `HMONITOR` may map to multiple physical monitors, for example cloned outputs); callers must close all handles via `DestroyPhysicalMonitors` (or `DestroyPhysicalMonitor`) and free the buffer ([GetPhysicalMonitorsFromHMONITOR](https://learn.microsoft.com/en-us/windows/win32/api/physicalmonitorenumerationapi/nf-physicalmonitorenumerationapi-getphysicalmonitorsfromhmonitor), [DestroyPhysicalMonitors](https://learn.microsoft.com/en-us/windows/win32/api/physicalmonitorenumerationapi/nf-physicalmonitorenumerationapi-destroyphysicalmonitors), [DestroyPhysicalMonitor](https://learn.microsoft.com/en-us/windows/win32/api/physicalmonitorenumerationapi/nf-physicalmonitorenumerationapi-destroyphysicalmonitor)).
- **Handle invalidation rules and DXVA2 error surfacing (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION / OBSERVED / UNKNOWN):**
  - `HMONITOR` persists while a physical display remains part of the desktop, and `WM_DISPLAYCHANGE` can remove monitors or modify settings, so applications must re-check whether cached `HMONITOR` handles remain valid (**DOCUMENTED CONTRACT**, [HMONITOR and the Device Context](https://learn.microsoft.com/en-us/windows/win32/gdi/hmonitor-and-the-device-context)).
  - At the graphics subsystem layer, Microsoft's COM error table ([com-error-codes-5.md](https://github.com/MicrosoftDocs/win32/blob/docs/desktop-src/com/com-error-codes-5.md)) defines **`ERROR_GRAPHICS_MONITOR_NO_LONGER_EXISTS` (`0xC026258D`)** verbatim: *"The operating system asynchronously destroyed the monitor which corresponds to this handle because the operating system's state changed. This error typically occurs because the monitor PDO associated with this handle was removed, the monitor PDO associated with this handle was stopped, or a display mode change occurred. A display mode change occurs when windows sends a WM_DISPLAYCHANGE windows message to applications."* (**DOCUMENTED IMPLEMENTATION / CONTRACT**). Crucially, this describes **possible/typical causes** of asynchronous handle destruction—it does **not** establish that every `WM_DISPLAYCHANGE` event necessarily invalidates every physical monitor handle. Related definitions include `ERROR_GRAPHICS_INVALID_PHYSICAL_MONITOR_HANDLE` (`0xC026258C`), `ERROR_GRAPHICS_MONITOR_NOT_CONNECTED` (`0xC0262338`), `ERROR_GRAPHICS_DDCCI_INVALID_MESSAGE_LENGTH` (`0xC026258A`), and `ERROR_GRAPHICS_DDCCI_INVALID_MESSAGE_CHECKSUM` (`0xC026258B`) ([COM Error Codes 5](https://learn.microsoft.com/en-us/windows/win32/com/com-error-codes-5), [MS-ERREF Win32 Error Codes](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-erref/705fb797-2175-4a90-b5a3-3918024b10b8)).
  - **How `dxva2.dll` surfaces these errors:** Public DXVA2 functions (`GetVCPFeatureAndVCPFeatureReply`, `SetVCPFeature`) return `BOOL` and direct callers to `GetLastError()`, without enumerating every possible `GetLastError()` value in their reference pages (**DOCUMENTED CONTRACT** for the `BOOL`/`GetLastError()` pattern; internal `gdi32.dll` `DDCCIGetVCPFeature` returns `NTSTATUS` directly and is explicitly unsupported for apps, [DDCCIGetVCPFeature](https://learn.microsoft.com/en-us/windows/win32/monitor/ddccigetvcpfeature)). Developer reports on Windows 8 and Windows 10 **OBSERVED** `GetLastError()` directly returning unsigned `0xC026258C` (`-1071241844`) and `0xC026258D` (`3223725453`) from DXVA2 calls ([Stack Overflow #16728033](https://stackoverflow.com/questions/16728033/when-why-does-marshal-getlastwin32error-return-a-negative-error-code), [Stack Overflow #40753919](https://stackoverflow.com/questions/40753919/winapi-c-trying-to-get-primary-monitors-brightness)); whether **every** documented `0xC026xxxx` graphics error passes through `GetLastError()` unchanged across all DXVA2 functions is **UNKNOWN** and must not be assumed without testing.
  - **Startup capability-string kernel BSOD hazard and limits of user-mode containment (DOCUMENTED IMPLEMENTATION / Microsoft-observed):** Microsoft's [PowerToys Power Display documentation](https://learn.microsoft.com/en-us/windows/powertoys/power-display) explicitly warns: *"On a small number of monitors with malformed capability strings, this read can trigger a Windows kernel bug that causes a system crash (BSOD). The underlying issue is in Windows, not in Power Display."*. **Critical safety qualification:** Because this defect triggers a **Windows kernel bugcheck (BSOD)**, **user-mode process isolation, structured exception handling (SEH), worker-thread timeouts, and Rust panic recovery cannot contain or survive the crash**. The primary mitigation is to **avoid calling `CapabilitiesRequestAndCapabilitiesReply` unnecessarily altogether**. If capability-string queries are ever genuinely required, distinguish **pre-probe safeguards** (such as explicit opt-in or persisting an in-flight probe marker before calling) and **post-crash exclusion mechanisms** (detecting an unclean crash on the next launch and excluding the monitor on future runs, as PowerToys implements) from **actual crash prevention**—none of those mechanisms prevents the initial BSOD. PowerToys' exclusion and recovery workflow is a useful implementation reference, not an automatic PowerTamer requirement if capability-string reads are simply omitted.
- **Four distinct layers of DDC/CI reachability on inactive targets:**
  1. **Acquiring a *new* DXVA2 handle (DOCUMENTED CONTRACT / INFERRED):** Documented Win32 low-level monitor-configuration entry points obtain physical monitor handles exclusively from `GetPhysicalMonitorsFromHMONITOR` (requiring an active desktop `HMONITOR`) or `GetPhysicalMonitorsFromIDirect3DDevice9` ([Using Low-Level Monitor Configuration Functions](https://learn.microsoft.com/en-us/windows/win32/monitor/using-the-low-level-monitor-configuration-functions)). Acquiring a **new** DXVA2 handle for a monitor that has no `HMONITOR` is therefore not possible via `GetPhysicalMonitorsFromHMONITOR` (**INFERRED** directly from those contracts).
  2. **Survival of an *already-acquired* `PHYSICAL_MONITOR` handle (DOCUMENTED IMPLEMENTATION / OBSERVED / UNKNOWN):** `0xC026258D` identifies PDO removal, PDO stop, and `WM_DISPLAYCHANGE` as typical causes of asynchronous handle destruction, and Windows utilities ([Twinkle Tray #1001](https://github.com/xanderfrangos/twinkle-tray/issues/1001), [Twinkle Tray #1021](https://github.com/xanderfrangos/twinkle-tray/issues/1021), [Twinkle Tray #1271](https://github.com/xanderfrangos/twinkle-tray/issues/1271), [Monitorian/Twinkle Tray Open Source](https://github.com/twinkle-tray-open-source/twinkle-tray-brightness-slider)) **OBSERVED** handles becoming stale across sleep/resume and topology changes. However, whether a cached handle survives (a) simple DPMS standby without PDO removal or mode change, (b) desktop detachment of one monitor without removing its PDO, or (c) resolution changes on *another* monitor remains an explicit experimental question (**UNKNOWN**).
  3. **Physical DDC/CI channel availability (DOCUMENTED IMPLEMENTATION / UNKNOWN):** A target becoming inactive in Windows does **not** by itself prove the monitor is physically unreachable over I2C/AUX; likewise, DisplayPort HPD deassertion and powering down the sink's AUX-channel I2C responder are distinct physical events (**DOCUMENTED IMPLEMENTATION** that DisplayPort maps I2C over AUX, [ddcutil DisplayPort](https://www.ddcutil.com/displayport/), [DisplayPort 1.1](https://glenwing.github.io/docs/DP-1.1.pdf); whether a given monitor keeps AUX responsive after HPD drops is **UNKNOWN** and firmware-dependent).
  4. **Microsoft vs. GPU-vendor I2C/AUX APIs (DOCUMENTED CONTRACT / UNKNOWN):** No supported Microsoft user-mode API addresses I2C/DDC on an inactive connector, and the kernel-only WDDM interface `DXGK_I2C_INTERFACE` ([DXGK_I2C_INTERFACE](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/dispmprt/ns-dispmprt-_dxgk_i2c_interface), [DxgkDdiI2CTransmitDataToDisplay](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/dispmprt/nc-dispmprt-dxgkddi_i2c_transmit_data_to_display), [DxgkDdiI2CReceiveDataFromDisplay](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/dispmprt/nc-dispmprt-dxgkddi_i2c_receive_data_from_display)) lists `STATUS_GRAPHICS_MONITOR_NOT_CONNECTED` as a possible error when no monitor is connected to `VidPnTargetId` (**DOCUMENTED CONTRACT**). GPU vendors expose proprietary user-mode I2C/AUX APIs—NVIDIA NVAPI (`NvAPI_I2CRead` / `NvAPI_I2CWrite` with `bIsDDCPort = 1`, [NVIDIA NVAPI I2C](https://docs.nvidia.com/nvapi/group__i2capi.html)), AMD ADL (`ADL2_Display_WriteAndReadI2C`, `ADL2_Display_DDCBlockAccess_Get`, [AMD ADL I2C/DDC](https://gpuopen-librariesandsdks.github.io/adl/group__I2CDDCEDIDAPI.html)), and Intel IGCL (`ctlI2CAccess` / `ctlAUXAccess`, [Intel Community #1758198](https://community.intel.com/t5/Graphics/Apple-Studio-Display-XDR-2026-on-Intel-Arc-140V-Lunar-Lake-over/td-p/1758198/highlight/true)) (**DOCUMENTED CONTRACT** for vendor SDK signatures)—but public vendor docs do **not** guarantee reachability on an inactive or HPD-dropped DisplayPort target (**UNKNOWN**). Treat vendor SDKs as exploratory possibilities, not PowerTamer architecture requirements.

**Label:**

- `GetPhysicalMonitorsFromHMONITOR`/`DestroyPhysicalMonitors` lifetime, `HMONITOR` desktop attachment rule, `0xC026xxxx` error definitions, kernel-only `DXGK_I2C_INTERFACE` and its possible `STATUS_GRAPHICS_MONITOR_NOT_CONNECTED` return code, and vendor SDK I2C API definitions: **DOCUMENTED CONTRACT**.
- `0xC026258D` typical async destruction causes (PDO remove/stop, `WM_DISPLAYCHANGE`), PowerToys Power Display capability-string kernel BSOD warning (and impossibility of user-mode BSOD containment), and DisplayPort I2C-over-AUX transport: **DOCUMENTED IMPLEMENTATION**.
- `GetLastError()` returning `0xC026258C`/`0xC026258D` verbatim from DXVA2, and post-sleep handle invalidation in Twinkle Tray/Monitorian: **OBSERVED**.
- Inability to acquire a *new* DXVA2 handle when `HMONITOR` is absent: **INFERRED**.
- Survival of an *already-acquired* handle across specific transitions (standby, single-monitor detachment, unrelated mode changes), universal passthrough of all `0xC026xxxx` codes via `GetLastError()`, physical AUX availability after HPD drop, and vendor-SDK reachability on inactive/HPD-low ports: **UNKNOWN**.

**Sources:**

- [GetPhysicalMonitorsFromHMONITOR — Parameters, Remarks](https://learn.microsoft.com/en-us/windows/win32/api/physicalmonitorenumerationapi/nf-physicalmonitorenumerationapi-getphysicalmonitorsfromhmonitor)
- [DestroyPhysicalMonitors — Handle Array Cleanup](https://learn.microsoft.com/en-us/windows/win32/api/physicalmonitorenumerationapi/nf-physicalmonitorenumerationapi-destroyphysicalmonitors)
- [DestroyPhysicalMonitor — Single Handle Cleanup](https://learn.microsoft.com/en-us/windows/win32/api/physicalmonitorenumerationapi/nf-physicalmonitorenumerationapi-destroyphysicalmonitor)
- [Using the Low-Level Monitor Configuration Functions — Workflow](https://learn.microsoft.com/en-us/windows/win32/monitor/using-the-low-level-monitor-configuration-functions)
- [DDCCIGetVCPFeature — Internal Unsupported Notice](https://learn.microsoft.com/en-us/windows/win32/monitor/ddccigetvcpfeature)
- [HMONITOR and the Device Context — Lifetime & `WM_DISPLAYCHANGE`](https://learn.microsoft.com/en-us/windows/win32/gdi/hmonitor-and-the-device-context)
- [COM Error Codes 5 (`0xC0262338`, `0xC026258B`–`0xC026258D`)](https://learn.microsoft.com/en-us/windows/win32/com/com-error-codes-5)
- [COM Error Codes 5 (MicrosoftDocs/win32) — Verbatim `0xC026258D` Definition](https://github.com/MicrosoftDocs/win32/blob/docs/desktop-src/com/com-error-codes-5.md)
- [MS-ERREF Win32 Error Codes — `0xC0262338`, `0xC026258A`, `0xC026258B`](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-erref/705fb797-2175-4a90-b5a3-3918024b10b8)
- [PowerToys Power Display — Capability String Kernel BSOD Warning & Exclusion Mechanism](https://learn.microsoft.com/en-us/windows/powertoys/power-display)
- [DXGK_I2C_INTERFACE — Kernel I2C Structure](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/dispmprt/ns-dispmprt-_dxgk_i2c_interface)
- [DxgkDdiI2CTransmitDataToDisplay — Return Values](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/dispmprt/nc-dispmprt-dxgkddi_i2c_transmit_data_to_display)
- [DxgkDdiI2CReceiveDataFromDisplay — Return Values](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/dispmprt/nc-dispmprt-dxgkddi_i2c_receive_data_from_display)
- [NVIDIA NVAPI I2C API — `NvAPI_I2CRead`, `NvAPI_I2CWrite`](https://docs.nvidia.com/nvapi/group__i2capi.html)
- [AMD ADL I2C/DDC API — `ADL2_Display_WriteAndReadI2C`, `ADL2_Display_DDCBlockAccess_Get`](https://gpuopen-librariesandsdks.github.io/adl/group__I2CDDCEDIDAPI.html)
- [Intel Graphics Community #1758198 — IGCL `ctlAUXAccess`](https://community.intel.com/t5/Graphics/Apple-Studio-Display-XDR-2026-on-Intel-Arc-140V-Lunar-Lake-over/td-p/1758198/highlight/true)
- [ddcutil — DDC Over DisplayPort AUX Channel](https://www.ddcutil.com/displayport/)
- [VESA DisplayPort 1.1 Standard — I2C Over AUX Mapping](https://glenwing.github.io/docs/DP-1.1.pdf)
- [Stack Overflow #16728033 — Observed `0xC026258C` via `GetLastError()`](https://stackoverflow.com/questions/16728033/when-why-does-marshal-getlastwin32error-return-a-negative-error-code)
- [Stack Overflow #40753919 — Observed `0xC026258D` (`3223725453`) via `GetLastError()`](https://stackoverflow.com/questions/40753919/winapi-c-trying-to-get-primary-monitors-brightness)
- [Twinkle Tray #1021 (indexed excerpt)](https://github.com/xanderfrangos/twinkle-tray/issues/1021) and [Twinkle Tray #1271 (indexed excerpt)](https://github.com/xanderfrangos/twinkle-tray/issues/1271) — *Post-Sleep Handle Staling*

**Experiment if needed:**
**Tier 1 Priority (Campaign 1, Experiment #3 in Part III).** Compare a previously acquired cached `PHYSICAL_MONITOR` handle against freshly enumerated handles via `GetPhysicalMonitorsFromHMONITOR`, calling a harmless read (`GetVCPFeatureAndVCPFeatureReply` on VCP `0xDF` MCCS version) and logging exact `BOOL` + hex `GetLastError()` across five isolated transitions: (1) resolution/refresh change on the same monitor and on a second monitor, (2) detaching the monitor from the desktop (keeping cable connected), (3) OS DPMS standby without HPD drop, (4) DisplayPort HPD loss in deep sleep, and (5) system sleep/resume and reconnection. Proprietary vendor-SDK I2C/AUX testing is deferred to Tier 3 (Experiment #14).

### 8. VCP 0xD6 (power mode) semantics, firmware behavior, and DDC polling interference

**Question:** What does a VCP `0xD6` (power mode) read return while the monitor is in DPM standby vs deep sleep, according to MCCS and observed behaviour?

**Answer:**

- **Normative VESA MCCS specification (DOCUMENTED CONTRACT):** Under VESA MCCS (versions 2.0–2.2a / 3.0, reproduced verbatim in [Elo Touch MCCS App Notes](https://docs.elotouch.com/Elo_APP_Notes.pdf) and [ddcutil VCP info](https://www.ddcutil.com/vcpinfo_output/)), VCP `0xD6` (*Power Mode*) is a Read/Write non-continuous feature:

| VCP `0xD6` Value | Normative MCCS Meaning | Normative Read / Wake Rule |
| --- | --- | --- |
| `0x01` | DPM: On (active display state; `ddcutil` prints `DPM: On, DPMS: Off`; Elo MCCS table prints `On / On`) | Readable active state. |
| `0x02` | DPM: Off, DPMS: Standby | Readable; *"Following a MCCS command with a value of 01h -> 04h, the display must respond to the appropriate DPM (or DPMS) protocols."* |
| `0x03` | DPM: Off, DPMS: Suspend | Readable; must respond to DPM/DPMS wake. |
| `0x04` | DPM: Off, DPMS: Off (DPM soft off) | Readable; must respond to DPM/DPMS wake. |
| `0x05` | Write-only: *"Power off the display - functionally equivalent to turning off power using the 'power button'"* (explicitly outside DPM/DPMS standards) | **Write-only**; *"Following a MCCS command with a value of 05h, user intervention at the display (pressing / toggling the power switch) may be required to restore operation."* |

Legacy Vista-era MSDN docs ([ms775219(v=vs.85)](https://learn.microsoft.com/en-us/previous-versions/ms775219(v=vs.85))) listed `0xD6` as unsupported in `GetVCPFeatureAndVCPFeatureReply`, whereas current Microsoft Learn docs ([GetVCPFeatureAndVCPFeatureReply](https://learn.microsoft.com/en-us/windows/win32/api/lowlevelmonitorconfigurationapi/nf-lowlevelmonitorconfigurationapi-getvcpfeatureandvcpfeaturereply)) dropped that list and instead warn generally that many monitors do not fully implement MCCS and should be physically validated before use (**DOCUMENTED CONTRACT / IMPLEMENTATION**).

- **Observed monitor firmware divergence (OBSERVED / DOCUMENTED IMPLEMENTATION):** Actual monitor firmware deviates heavily from normative MCCS in **both** directions:
  - **Reads during standby vs. deep sleep:** Some displays accurately return their standby value (for example, `0x04`) while asleep ([ddcutil #451](https://github.com/rockowitz/ddcutil/issues/451)); others return a **stale `0x01` (On)** for ~20 seconds before failing with `DDCRC_DISCONNECTED` ([Unix StackExchange #780621](https://unix.stackexchange.com/questions/780621/how-to-get-monitor-state)); others return `DDCRC_NULL_RESPONSE`, `EIO`, retry timeouts, or `Unsupported feature code` ([ddcutil #11](https://github.com/rockowitz/ddcutil/issues/11), [ddcutil #451](https://github.com/rockowitz/ddcutil/issues/451), [ddccontrol #309](https://github.com/ddccontrol/ddccontrol/issues/309), [Raspberry Pi Forum #2388094](https://forums.raspberrypi.com/viewtopic.php?p=2388094)); and immediate verification reads right after a wake write (`0xD6 = 0x01`) routinely fail until the panel finishes waking ([ddcutil #36](https://github.com/rockowitz/ddcutil/issues/36)). In deep sleep with HPD dropped, DDC/CI reads typically fail as disconnected/timed out.
  - **Recoverability is neither universally guaranteed for `0x04` nor universally broken for `0x05`:** Microsoft's [PowerToys Power Display documentation](https://learn.microsoft.com/en-us/windows/powertoys/power-display) warns that while selecting `On` can wake supported displays from Standby, Suspend, or Off (DPM), *"Some monitors still don't wake back up from software. You may need to press the physical power button or reseat the cable, especially after harder power-off states."* (**DOCUMENTED IMPLEMENTATION / Microsoft-observed**). [Twinkle Tray #1213](https://github.com/xanderfrangos/twinkle-tray/issues/1213) (indexed excerpt only; live fetch inaccessible) reports panels becoming unrecoverable after DDC `0xD6 = 5` (noting `#925` where `0x04` worked).
  - **Corrected attribution for [ddcutil #153](https://github.com/rockowitz/ddcutil/issues/153):** That issue contains **two separate observations** that must not be conflated: (1) a persistent Xiaomi G Pro 27i OSD malfunction (lost OSD / stuck `0xDC`), suspected by the reporter to have been triggered by Twinkle Tray's VCP `0xD6` power control and later recovered via factory reset (`ddcutil setvcp 04 1`); and (2) invalid DDC/CI response checksums rejected by Windows as `0xC026258B` (cleared by pulling AC power), which occurred as a side effect of issuing a **separate vendor-specific read command (`7B 99 22`)** during EEPROM investigation—not directly established to be caused by VCP `0xD6`.
  - Conversely, [ddcutil #36](https://github.com/rockowitz/ddcutil/issues/36) observed a ViewSonic VP2250wb waking via `0xD6 = 0x01` multiple times even after `0x05` before later requiring the physical button. Thus, `0x04` is a better candidate than `0x05` for software-recoverable standby, but **neither value is universally safe or universally unrecoverable**.
- **DDC/CI polling interfering with monitor sleep (OBSERVED / INFERRED):** A read-only DDC/CI query is **not** guaranteed to be a non-invasive observation:
  - **Verified bug report ([KDE Bug 518847](https://bugs.kde.org/show_bug.cgi?id=518847)):** On openSUSE Tumbleweed (Kernel `6.19.11`, KDE Plasma `6.6.3`, NVIDIA RTX 5060 Ti driver `580.126.18`, `libddcutil 2.2.5`) with an **ASUS ProArt** DisplayPort monitor, the monitor drops DDC/CI on DPMS sleep; `libddcutil`'s watch loop interprets that drop as a physical disconnect and triggers display redetection, **forcing the monitor back awake ~15 seconds after sleeping** in a repeating 3–8 minute loop (**OBSERVED**).
  - **Upstream `ddcutil` and GPU-driver findings:** `ddcutil` C API 2.2.0 ([ddcutil C API 2.2.0](https://www.ddcutil.com/c_api_220/)) explicitly removed DPMS sleep-state watching because *"Detecting and reporting sleep mode proved very problematic"*, and `ddcutil` 3.0.0 ([ddcutil C API 3.0.0](http://www.ddcutil.com/c_api_300/)) addressed a 100 ms watch loop ([ddcutil #617](https://github.com/rockowitz/ddcutil/issues/617)). On Linux NVIDIA open kernel modules (`615.71.09`), PowerDevil's 500 ms DDC/CI polling during DPMS blank triggered a DisplayPort re-probe deadlock (`rm_i2c_transfer` -> GSP hang) (**OBSERVED**, [NVIDIA open-gpu-kernel-modules #1371](https://github.com/NVIDIA/open-gpu-kernel-modules/issues/1371), [CachyOS #35987](https://discuss.cachyos.org/t/pc-does-not-recover-from-monitor-going-to-sleep/35987)). On Windows, users also report remnant backlight sleep bugs resolving when DDC/CI is disabled in the OSD (Iiyama XB3270Q, [Reddit r/MSI_Gaming](https://www.reddit.com/r/MSI_Gaming/comments/i7ar61/monitor_backlight_stays_on_when_connected_via/)) (**OBSERVED**). (A Raspberry Pi thread mentioning 5-second wakes was verified in full and found to follow a `kmsblank` loop rather than `ddcutil getvcp d6` polling, so it is excluded.)
  - Because I2C/AUX traffic and reconnect probing can perturb monitor power states at the hardware/firmware level, periodic DDC polling on Windows carries an **INFERRED** risk of delaying sleep or waking standby panels.

**Label:**

- VESA MCCS VCP `0xD6` values `0x01`–`0x05` and Notes 1 & 2; Microsoft's MCCS validation caveat: **DOCUMENTED CONTRACT**.
- PowerToys Power Display warnings on DPM wake failures and state restoration: **DOCUMENTED IMPLEMENTATION**.
- Stale `0x01` reads, null/timeout replies, wake init delays, ViewSonic `0x05` intermittent wakeability, Twinkle Tray `#1213` (indexed-excerpt-only), `ddcutil#153` Xiaomi OSD lockup vs. separate vendor-read `0xC026258B` checksum errors, and Linux `libddcutil` polling waking/deadlocking sleeping monitors: **OBSERVED**.
- Risk of periodic Windows `GetVCPFeatureAndVCPFeatureReply` polling perturbing monitor standby: **INFERRED**.

**Sources:**

- [Elo Touch MCCS Application Notes (verified in full) — VCP `D6h` Table, Notes 1 & 2](https://docs.elotouch.com/Elo_APP_Notes.pdf)
- [Elo Touch MCCS Notes 17084AEB00033 — VCP `D6h` Note 2](https://docs.elotouch.com/collateral/ELO_APP_Notes_17084AEB00033_Web.pdf)
- [VESA MCCS Standard Version 2.2a — VCP `D6h` `05h` Note](https://www.scribd.com/document/634620357/vesa-monitor-control-command-set-standard-vesa-mccs-standard)
- [GetVCPFeatureAndVCPFeatureReply — Remarks](https://learn.microsoft.com/en-us/windows/win32/api/lowlevelmonitorconfigurationapi/nf-lowlevelmonitorconfigurationapi-getvcpfeatureandvcpfeaturereply)
- [Legacy GetVCPFeatureAndVCPFeatureReply (Vista MSDN) — Historical `0xD6` Exclusion](https://learn.microsoft.com/en-us/previous-versions/ms775219(v=vs.85))
- [PowerToys Power Display — Power State Warnings](https://learn.microsoft.com/en-us/windows/powertoys/power-display)
- [KDE Bug 518847 (verified in full) — ASUS ProArt DisplayPort Waking ~15 s After Sleep Due to DDC/CI Dropout & Redetection](https://bugs.kde.org/show_bug.cgi?id=518847)
- [ddcutil C API 2.2.0 — Removal of DPMS Watching](https://www.ddcutil.com/c_api_220/)
- [ddcutil C API 3.0.0 — Fix for 100 ms Watch Loop (#617)](http://www.ddcutil.com/c_api_300/)
- [NVIDIA open-gpu-kernel-modules #1371 — DDC/CI Polling Triggering DPMS Blank Deadlock (indexed excerpt)](https://github.com/NVIDIA/open-gpu-kernel-modules/issues/1371)
- [Unix StackExchange #780621 — Stale `0x01` Followed by `DDCRC_DISCONNECTED`](https://unix.stackexchange.com/questions/780621/how-to-get-monitor-state)
- [ddcutil #36 (ViewSonic `0x05` Wake & Wake Delay, indexed excerpt)](https://github.com/rockowitz/ddcutil/issues/36), [ddcutil #356 (Capabilities, indexed excerpt)](https://github.com/rockowitz/ddcutil/issues/356), [ddcutil #451 (Null Replies, indexed excerpt)](https://github.com/rockowitz/ddcutil/issues/451)
- [ddcutil #153 — Xiaomi G Pro 27i OSD Malfunction (Suspected `0xD6`) vs. Separate Vendor-Read `0xC026258B` Checksums (indexed excerpts corroborated by second-round reviewer full-page check)](https://github.com/rockowitz/ddcutil/issues/153)
- [Twinkle Tray #1213 — `0xD6 = 5` Unrecoverable Off (indexed excerpt only; live fetch inaccessible)](https://github.com/xanderfrangos/twinkle-tray/issues/1213)

**Experiment if needed:**
**Tier 1 Priority (Campaign 1, Experiment #4 in Part III).** Run a three-arm experiment logging timestamped HPD/PnP presence, CCD `QDC_ALL_PATHS` visibility, `GUID_SESSION_DISPLAY_STATUS`, and visually observed panel illumination/LED state: (1) **Control arm** with zero DDC/CI traffic during OS display-off and deep sleep; (2) **Periodic-polling arm** issuing `GetVCPFeatureAndVCPFeatureReply(hMon, 0xD6)` every 5 seconds to detect whether polling delays standby or wakes the panel; (3) **Single delayed read arm** issuing one `0xD6` read after standby is established (for example, T+30 s and separately T+120 s). Test `SetVCPFeature(hMon, 0xD6, 0x04)` recovery **only** with physical power-button/AC access and explicit tester authorization; do not test `0xD6 = 0x05` unless explicitly authorized for destructive recovery testing.

## C. Display power and wake

Windows separates OS-level session display power state, independent physical monitor power state, system sleep state (Traditional S3 versus Modern Standby S0), Win32 desktop-app execution availability (halted in S3 or frozen post-DAM in Modern Standby), explicit keep-awake requests, and wake/recovery candidates.

```mermaid
flowchart TB
    subgraph S_DISP["1. OS-Level Session Display State (Session-Wide, NOT Per-Monitor DDC/CI)"]
        D_ON["Session Display On<br/>GUID_SESSION_DISPLAY_STATUS = On<br/>[DOCUMENTED CONTRACT]"]
        D_DIM["Auto-Dim (current impl.: ~10 s pre-off;<br/>not a hardcoded contract)<br/>[DOCUMENTED IMPLEMENTATION]"]
        D_OFF["OS Session Display Off<br/>Unlocked: configurable VIDEOIDLE<br/>Locked: configurable VIDEOCONLOCK (default 60 s)<br/>Notif. grace (current impl.: ~5 s)<br/>[DOCUMENTED CONTRACT / IMPL.]"]
        D_ON --> D_DIM --> D_OFF
    end

    subgraph S_PHYS["2. Independent Physical Monitor Power State"]
        P_MON["Physical Monitor Panel / Backlight<br/>OS DPMS standby, DP deep sleep (HPD drop),<br/>or DDC/CI VCP 0xD6 (0x04 / 0x05)<br/>Independent of session notification<br/>[DOCUMENTED CONTRACT / OBSERVED]"]
    end

    D_OFF -.->|"OS DPMS signal<br/>(separate from DDC/CI)"| P_MON

    subgraph S_REQ["3. Explicit Keep-Awake Requests (Intent != Handle != Active OS Policy)"]
        R_DISP["PowerRequestDisplayRequired<br/>Must pair w/ SystemRequired to block sleep;<br/>apps only (no Session 0)<br/>[DOCUMENTED CONTRACT]"]
        R_SYS["PowerRequestSystemRequired / ExecutionRequired<br/>S3 & Modern Standby AC: holds until cleared<br/>Modern Standby DC: ends 5 min AFTER sleep timeout<br/>User sleep clears all except S3 AwayModeRequired<br/>[DOCUMENTED CONTRACT / IMPL.]"]
        R_DISP -->|"required pairing"| R_SYS
    end

    R_DISP -.->|"prevents idle off<br/>while policy allows"| D_ON

    subgraph S_S3["4A. Traditional Sleep (ACPI S3) & App Availability"]
        S3_RUN["Display Off, System Active<br/>Win32 App: RUNNING<br/>[DOCUMENTED IMPLEMENTATION]"]
        S3_SLP["Sleep Timeout -> ACPI S3<br/>CPUs Off; Win32 App: HALTED<br/>(AwayModeRequired: S3 user-sleep only)<br/>[DOCUMENTED CONTRACT / IMPL.]"]
        S3_RUN -->|"sleep timeout"| S3_SLP
    end

    subgraph S_MS["4B. Modern Standby (S0 Low Power Idle) & App Availability"]
        MS_NOCS["Screen-Off: No-CS Phase<br/>Win32 App: RUNNING<br/>Waits for sleep timeout & requests<br/>[DOCUMENTED IMPLEMENTATION]"]
        MS_PREP["Conn -> PLM -> Maint<br/>[DOCUMENTED IMPLEMENTATION]"]
        MS_DAM["DAM Phase (Execution Barrier)<br/>Win32 Desktop Apps: FROZEN<br/>PowerTamer default: respect sleep<br/>[DOCUMENTED IMPLEMENTATION]"]
        MS_SLP["Low-Power (~5 s) -> Sleep / Resiliency (DRIPS)<br/>Win32 App: FROZEN until platform wake<br/>(keyboard, mouse, button, lid, AC, biometrics)<br/>[DOCUMENTED IMPLEMENTATION]"]
        MS_NOCS --> MS_PREP --> MS_DAM --> MS_SLP
    end

    D_OFF -->|"on S3 PC"| S3_RUN
    D_OFF -->|"on Modern Standby PC"| MS_NOCS
    R_SYS -.->|"blocks S3 idle sleep<br/>while policy allows"| S3_RUN
    R_SYS -.->|"blocks No-CS<br/>(AC: indef., DC: sleep + 5m)"| MS_NOCS

    RESUME["Platform Resume / User Wake<br/>Win32 App: RESUMED -> Reconcile State<br/>(Win11 24H2: closed-lid input suppression<br/>unless external display connected)<br/>[DOCUMENTED IMPLEMENTATION]"]
    S3_SLP -->|"hardware wake"| RESUME
    MS_SLP -->|"platform wake source"| RESUME

    subgraph S_WAKE["5. Wake & Recovery Candidates (Executable ONLY While App Is Running; Distinct Scopes)"]
        W_NAT["Documented Native OS Wake Candidate (Tier 1 Test)<br/>PowerRequestDisplayRequired<br/>Explicitly documented in ntpoapi.h (2018);<br/>omitted in wdm.h (2023) & PowerSetRequest (2022);<br/>test alone AND paired w/ SystemRequired<br/>[DOCUMENTED CONTRACT (ntpoapi) / UNKNOWN on Win11]"]
        W_ALT["Other OS-Level Candidates & Limits<br/>SetThreadExecutionState: idle-timer reset [CONTRACT];<br/>Win8+ off-wake fail [OBSERVED]<br/>SC_MONITORPOWER(-1): app-sent unsupported & fails [OBS.]<br/>SendInput: UIPI [CONTRACT]; lock-screen denied [IMPL.] vs. wake [OBS.]"]
        W_PHY["Independent Monitor / Link Recovery<br/>DDC/CI 0xD6=0x01, CCD path reactivation, HPD re-link,<br/>or physical button (NOT guaranteed by OS wake)<br/>[DOCUMENTED IMPL. / OBSERVED / UNKNOWN]"]
    end

    S3_RUN -.->|"app running"| W_NAT
    MS_NOCS -.->|"pre-DAM only"| W_NAT
    W_NAT -.->|"OS display-on candidate<br/>(validate on Win11)"| D_ON
    W_ALT -.->|"constrained /<br/>unverified fallbacks"| D_ON
    W_PHY -.->|"separate physical<br/>panel recovery"| P_MON
```

*Caption & Legend (Diagram C):* Solid arrows (`-->`) denote documented OS state progressions or contractual pairings; dashed arrows (`-.->`) denote policy-gated effects, independent hardware transitions, or wake candidates requiring Windows 11 validation. All Windows timeouts (`VIDEOIDLE`, `VIDEOCONLOCK` 60 s default) are configurable rather than fixed invariants, and current implementation timings (~10 s auto-dim, ~5 s grace, ~5 s Low-Power) must not be hardcoded.

### 9. How Windows turns displays off, display-state notifications, and lock-screen timeout

**Question:** How Windows turns displays off (monitor timeout, lock-screen display-off timeout, Modern Standby vs S3) and the notifications that report it (`GUID_CONSOLE_DISPLAY_STATE`, `GUID_MONITOR_POWER_ON`, `GUID_SESSION_DISPLAY_STATUS`). Is there a documented delay between workstation lock and display-off, and which setting controls it?

**Answer:**

- **Display-off lifecycle on S3 vs. Modern Standby (DOCUMENTED IMPLEMENTATION):** Both Traditional Sleep (S3) and Modern Standby (S0 Low Power Idle) systems implement separate display-idle (`VIDEOIDLE`) and sleep-idle timers ([Display, Sleep, and Hibernate Idle Timers](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/display--sleep--and-hibernate-idle-timers)). Starting in Windows 8.1, the separate "Dim the display" timeout was removed; Windows automatically dims the display **10 seconds** before display-off. When `VIDEOIDLE` expires (with no display-required power request blocking it), the display powers off immediately while the system remains running, followed by a **5-second grace period** before the screen-off notification fires ([System Sleep Criteria](https://learn.microsoft.com/en-us/windows/win32/power/system-sleep-criteria), [Display, Sleep, and Hibernate Idle Timers](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/display--sleep--and-hibernate-idle-timers)). On **Traditional S3**, expiring the sleep timer enters ACPI S3 immediately (powering off processors and halting apps). On **Modern Standby**, screen-off begins a Modern Standby session in the **Screen Off** state: the system waits in the **No-CS phase** for the sleep timeout and active power requests to expire, progresses through Connection, PLM (suspending Store apps), Maintenance, and the **Desktop Activity Moderator (DAM) phase** (suspending Win32 desktop apps), then transitions across the ~5-second Low-Power phase into **Sleep** (Resiliency/DRIPS) ([Prepare Software for Modern Standby](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/prepare-software-for-modern-standby), [Modern Standby States](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/modern-standby-states)). Note that the 10-second dim interval and 5-second notification grace period are **current OS implementation timings, not guaranteed contracts**, and must not be hardcoded as PowerTamer timing assumptions. Idle display-off is driven by the kernel power manager rather than via `SC_MONITORPOWER` messages to windows (**OBSERVED**, [TrussC #296](https://github.com/TrussC-org/TrussC/issues/296)).
- **Display-state power notifications (DOCUMENTED CONTRACT):** Registered via `RegisterPowerSettingNotification` / `PowerSettingRegisterNotification` ([Power Management Functions](https://learn.microsoft.com/en-us/windows/win32/power/power-management-functions), [Power Setting GUIDs](https://learn.microsoft.com/en-us/windows/win32/power/power-setting-guids)):

| Power Setting GUID | Target Caller | Data Payload | Documented Scope & Guidance |
| --- | --- | --- | --- |
| `GUID_SESSION_DISPLAY_STATUS` (`2B84C20E-AD23-4DDF-93DB-05FFBD7EFCA5`) | User-mode interactive sessions **only** (never delivered to Session 0 services) | `MONITOR_DISPLAY_STATE` (`0` = Off, `1` = On, `2` = Dim) | *"All applications that run in an interactive user-mode session should use this setting."* |
| `GUID_CONSOLE_DISPLAY_STATE` (`6FE69556-704A-47A0-8F24-C28D936FDA47`) | Kernel-mode drivers / Session 0 monitors | `MONITOR_DISPLAY_STATE` (`0` = Off, `1` = On, `2` = Dim) | Intended for kernel-mode / Session 0 monitoring of console display state. |
| `GUID_MONITOR_POWER_ON` (`02731015-4510-4526-99E6-E5A17EBD1AEA`) | Legacy pre-Windows 8 apps | Binary `DWORD` (`0x0` = Off, `0x1` = On; no Dim state) | Superseded since Windows 8 by `GUID_CONSOLE_DISPLAY_STATE` / `GUID_SESSION_DISPLAY_STATUS`. |

**Critical scope limitation (DOCUMENTED CONTRACT / INFERRED):** `GUID_SESSION_DISPLAY_STATUS` reports **session-level** display power state (*"The display associated with the application's session has been powered on or off"*), **not** the independent power state of each individual physical monitor. Consequently, it **cannot** confirm that a specific monitor executed a DDC/CI power-off or wake command (**INFERRED**).

- **Lock-screen display-off delay and controlling setting (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION):** By default on Windows 8–11, locking the workstation (`Win+L` or `Ctrl+Alt+Del` -> Lock) waits **60 seconds** of inactivity before powering off the display, unaffected by the Control Panel *"Choose when to turn off the display"* (`VIDEOIDLE`) setting ([Monitor Powers Off When PC Is Locked](https://learn.microsoft.com/en-us/troubleshoot/windows-client/shell-experience/monitor-powers-off-when-pc-locked)). This 60-second value is a **configurable default, not a fixed OS invariant**: it is controlled by **Console lock display off timeout**, alias **`VIDEOCONLOCK`**, GUID **`8EC4B3A5-6868-48c2-BE75-4F3044BE88A7`** under `SUB_VIDEO` (`7516b95f-f776-4464-8c53-06167f40cc99`), hidden in the UI by default and configurable via `powercfg /setacvalueindex SCHEME_CURRENT SUB_VIDEO VIDEOCONLOCK <seconds>` (or `/setdcvalueindex` on DC) and exposed via `powercfg -attributes SUB_VIDEO 8EC4B3A5-6868-48c2-BE75-4F3044BE88A7 -ATTRIB_HIDE`.

**Label:**

- Notification GUIDs, payloads, interactive-session vs. Session 0 delivery rules, and `VIDEOCONLOCK` GUID/alias/configuration switches: **DOCUMENTED CONTRACT**.
- 10-second auto-dim, 5-second screen-off notification grace period, Modern Standby Screen-Off/DAM/Sleep phase progression, and 60-second default `VIDEOCONLOCK` value: **DOCUMENTED IMPLEMENTATION**.
- Idle display-off bypassing `SC_MONITORPOWER`: **OBSERVED**.
- Inability of session-level `GUID_SESSION_DISPLAY_STATUS` to verify per-monitor DDC/CI execution: **INFERRED**.

**Sources:**

- [Display, Sleep, and Hibernate Idle Timers — Timer Comparison Table](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/display--sleep--and-hibernate-idle-timers)
- [Modern Standby States — Screen Off vs. Sleep](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/modern-standby-states)
- [Prepare Software for Modern Standby — Software Preparation Phases](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/prepare-software-for-modern-standby)
- [Power Setting GUIDs — `GUID_CONSOLE_DISPLAY_STATE`, `GUID_MONITOR_POWER_ON`, `GUID_SESSION_DISPLAY_STATUS`](https://learn.microsoft.com/en-us/windows/win32/power/power-setting-guids)
- [Power Management Functions — `RegisterPowerSettingNotification`](https://learn.microsoft.com/en-us/windows/win32/power/power-management-functions)
- [Monitor Powers Off After 1 Minute When PC Is Locked — Symptoms, Cause, Resolution](https://learn.microsoft.com/en-us/troubleshoot/windows-client/shell-experience/monitor-powers-off-when-pc-locked)
- [System Sleep Criteria — Display and System Idle Timers](https://learn.microsoft.com/en-us/windows/win32/power/system-sleep-criteria)
- [TrussC #296 — Idle Display-Off Bypassing `SC_MONITORPOWER`](https://github.com/TrussC-org/TrussC/issues/296)

**Experiment if needed:**
None required (behaviors and configuration interfaces are documented; PowerTamer should react to `GUID_SESSION_DISPLAY_STATUS` dynamically rather than hardcoding timing delays).

### 10. Supported mechanisms to turn displays back on from a desktop app

**Question:** Which supported mechanisms turn displays back on from a desktop app (power requests, `SetThreadExecutionState`, `SC_MONITORPOWER`, simulated input) and their documented limits, especially under Modern Standby and on the lock screen.

**Answer:**

- **Separate five distinct wake problems:** Waking an **OS-powered-off display** while the system and desktop process are still running is fundamentally separate from: (1) waking a monitor powered off independently via **DDC/CI** (which may need DDC/CI `0xD6 = 0x01` or video signal re-assertion), (2) reactivating an **inactive CCD path** (`SetDisplayConfig`), (3) reconnecting a monitor that has **deasserted HPD**, and (4) waking the system from **ACPI S3** or executing code while suspended by **Modern Standby DAM**.
- **Modern Standby DAM execution wall (DOCUMENTED IMPLEMENTATION):** *"Windows prevents desktop applications from running during any part of modern standby after completing the DAM phase."* ([Prepare Software for Modern Standby](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/prepare-software-for-modern-standby), [Integrating Apps with Modern Standby](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/integrating-apps-with-modern-standby)). Once suspended by DAM, a Win32 desktop app cannot run any wake code until a platform wake source (keyboard, mouse, power button, lid open, AC attach, or enrolled biometric capture) exits Modern Standby ([Modern Standby Wake Sources](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/modern-standby-wake-sources), [Modern Standby Basic Test Scenarios](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/modern-standby-basic-test-scenarios), [Stack Overflow #79852743](https://stackoverflow.com/questions/79852743/winforms-app-cannot-wake-or-turn-on-display-on-windows-modern-standby-s0-low-po)). Furthermore, starting in Windows 11 24H2, input suppression keeps the internal display off in closed-lid clamshell mode unless an external display is connected (**DOCUMENTED IMPLEMENTATION**). **Architectural qualification:** Because PowerTamer is an energy-management utility, it should **default to respecting system sleep, accepting DAM suspension, and reconciling state after resume**, rather than holding `PowerRequestSystemRequired` merely to keep its own background process awake. Power requests should correspond strictly to explicit user keep-awake intent or short, bounded operations.
- **Native display wake documentation (omission in newer parallel references vs. explicit statement in `ntpoapi.h`):**

| Mechanism | Authoritative Documentation & Qualification | Modern Standby & Lock-Screen Limits |
| --- | --- | --- |
| `PowerSetRequest(PowerRequestDisplayRequired)` | **Native display wake is explicitly documented in the `ntpoapi.h` reference but omitted from newer parallel documentation.** Specifically, `_POWER_REQUEST_TYPE` in `ntpoapi.h` (04/30/2018) explicitly states: *"If the display is already turned off, the power request turns the display on."* (and notes it stops a running screensaver), identifying `PowerSetRequest` as the application API (**DOCUMENTED CONTRACT** in `ntpoapi.h`). Newer parallel documentation in `wdm.h` (01/13/2023) and `PowerSetRequest` (`winbase.h`, 07/26/2022) describes keeping the display on (requiring pairing with `PowerRequestSystemRequired` to block sleep) and omits the wake statement without explicitly denying it. Because an omission is not an explicit denial or proven revocation, current Windows 11 implementation behavior remains to be validated (**UNKNOWN** on Win11)—making `PowerRequestDisplayRequired` the **highest-priority native wake candidate** ahead of simulated input. | Cannot execute post-DAM (**DOCUMENTED IMPLEMENTATION**); does not unlock a locked session (**DOCUMENTED CONTRACT**); applications only—Session 0 services cannot use display requests (**DOCUMENTED CONTRACT / OBSERVED**). |
| `SetThreadExecutionState(ES_DISPLAY_REQUIRED)` | **DOCUMENTED CONTRACT:** *"Forces the display to be on by resetting the display idle timer."* (does not stop screensavers or user-initiated sleep). **OBSERVED:** Chromium bug `#40383175` and Stack Overflow reports observe `ES_DISPLAY_REQUIRED` not waking an already-off display on Windows 8+ / after unattended wake. | Cannot execute post-DAM; per-thread scope requires clearing on the same thread. |
| `WM_SYSCOMMAND` / `SC_MONITORPOWER` (`lParam = -1`) | `WM_SYSCOMMAND` lists `-1` as *"the display is powering on"* (**DOCUMENTED CONTRACT** for the constant), but a Microsoft engineer (`zhuman - MSFT`, 2022) explicitly warned that apps sending or broadcasting `WM_SYSCOMMAND` is unsupported (**OBSERVED**). | Individual Windows 8/8.1/10/11 reports **OBSERVED** `SC_MONITORPOWER(-1)` failing to turn displays on (not a universal Microsoft deprecation statement); broadcasting `SC_MONITORPOWER(2)` via `HWND_BROADCAST` on Windows 11 23H2 Modern Standby caused ~1-minute repeated re-sleep loops after wake (`phonebox #335`, **OBSERVED**). |
| Simulated input (`SendInput` / `mouse_event`) | **DOCUMENTED CONTRACT:** Subject to UIPI (equal-or-lower integrity level only): *"neither GetLastError nor the return value will indicate the failure was caused by UIPI blocking."* | **DOCUMENTED IMPLEMENTATION (Microsoft Q&A):** No supported API lets third-party tools inject input onto the Winlogon lock/sign-in screen (`ERROR_ACCESS_DENIED` reproduced on Win11 26H2). **Contradictory OBSERVED reports:** A 1-px `MOUSEEVENTF_MOVE` via `SendInput` from an active desktop app has been observed to wake an idle-off display *to* the lock screen without unlocking (`ROCm #6675`, indexed excerpt only; Stack Overflow). |

**Label:**

- `ntpoapi.h` (2018) documented display wake vs. omission in newer `wdm.h` (2023) / `PowerSetRequest` (2022); `SetThreadExecutionState` idle-timer reset; `SC_MONITORPOWER` constant definitions; `SendInput` UIPI rules: **DOCUMENTED CONTRACT** (with omission across parallel Microsoft references regarding display wake).
- DAM desktop-app suspension, Win11 24H2 clamshell input suppression, and Winlogon lock-screen input isolation: **DOCUMENTED IMPLEMENTATION**.
- `ES_DISPLAY_REQUIRED` and `SC_MONITORPOWER(-1)` wake failures on individual Windows 8–11 systems, `HWND_BROADCAST` Modern Standby re-sleep loop, Microsoft engineer warning against app-sent `SC_MONITORPOWER`, and `SendInput` waking displays to the lock screen (`ROCm #6675` indexed-excerpt-only): **OBSERVED**.
- Current Windows 11 wake efficacy of `PowerRequestDisplayRequired` (alone and paired with `PowerRequestSystemRequired`, unlocked and locked) and `SendInput` when the lock screen is active: **UNKNOWN**.

**Sources:**

- [ntpoapi.h `_POWER_REQUEST_TYPE` (MicrosoftDocs/windows-driver-docs-ddi, 04/30/2018, verified verbatim) — Remarks (`PowerRequestDisplayRequired`)](https://github.com/MicrosoftDocs/windows-driver-docs-ddi/blob/staging/wdk-ddi-src/content/ntpoapi/ne-ntpoapi-_power_request_type.md)
- [wdm.h `POWER_REQUEST_TYPE` (01/13/2023) — Remarks](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/ne-wdm-_power_request_type)
- [PowerSetRequest (07/26/2022) — Parameters, Remarks](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powersetrequest)
- [SetThreadExecutionState — Parameters, Remarks](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-setthreadexecutionstate)
- [Prepare Software for Modern Standby — DAM Phase](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/prepare-software-for-modern-standby)
- [Integrating Apps with Modern Standby — Desktop Applications and System Services](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/integrating-apps-with-modern-standby)
- [Modern Standby Wake Sources — Win11 24H2 Input Suppression](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/modern-standby-wake-sources)
- [WM_SYSCOMMAND — `SC_MONITORPOWER`](https://learn.microsoft.com/en-us/windows/win32/menurc/wm-syscommand)
- [SendInput — Return Value, Remarks (UIPI)](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput)
- [Microsoft Q&A #6079966 — Lock-Screen `SendInput` `ERROR_ACCESS_DENIED`](https://learn.microsoft.com/en-us/answers/questions/6079966/supported-windows-11-integration-for-remote-assist)
- [Microsoft Q&A #1791593 — Windows Service Cannot Set `DISPLAY_REQUIRED`](https://learn.microsoft.com/en-us/answers/questions/1791593/windows-service-cannot-set-display-required)
- [Chromium Issue #40383175 — Observed `ES_DISPLAY_REQUIRED` Not Waking Off Display in Win8+](https://issues.chromium.org/40383175)
- [Stack Overflow #2577720 (`zhuman - MSFT` Warning Against App-Sent `SC_MONITORPOWER`)](https://stackoverflow.com/questions/2577720/how-to-turn-on-monitor-after-wake-up-from-suspend-mode)
- [Stack Overflow #12572441](https://stackoverflow.com/questions/12572441/sendmessage-sc-monitorpower-wont-turn-monitor-on-when-running-windows-8), [Stack Overflow #25011141](https://stackoverflow.com/questions/25011141/turn-off-on-monitor-cant-turn-on), [Stack Overflow #53593140](https://stackoverflow.com/questions/53593140/turning-the-monitor-on-and-off), [Stack Overflow #79852743](https://stackoverflow.com/questions/79852743/winforms-app-cannot-wake-or-turn-on-display-on-windows-modern-standby-s0-low-po) — *`SC_MONITORPOWER(-1)` & Modern Standby Reports*
- [phonebox #335 — `HWND_BROADCAST` `SC_MONITORPOWER` Loop on Win11 23H2 Modern Standby](https://github.com/ersinkoc/phonebox/issues/335)
- [ROCm/legacy-rocm-build #6675 — 1-px `SendInput` Wake Observation (indexed excerpt only; live fetch inaccessible)](https://github.com/ROCm/legacy-rocm-build/issues/6675)

**Experiment if needed:**
**Tier 1 Priority (Campaign 1, Experiment #1 in Part III).** On an AC-powered Windows 11 PC (testing both unlocked display-off and `Win+L` locked display-off), wait until `GUID_SESSION_DISPLAY_STATUS` logs `PowerMonitorOff`, then run five isolated trials in priority order—separating `PowerRequestDisplayRequired` alone from the paired request whenever the platform permits (before sleep timeout / DAM): (1) `PowerSetRequest(PowerRequestDisplayRequired)` **alone** (without `SystemRequired`, to isolate its independent wake contribution), (2) `PowerSetRequest(PowerRequestDisplayRequired)` **paired with `PowerRequestSystemRequired`** (also used when needed to hold off DAM during Screen-Off), (3) `SetThreadExecutionState(ES_DISPLAY_REQUIRED)`, (4) `SendMessage(own_hidden_hwnd, WM_SYSCOMMAND, SC_MONITORPOWER, -1)` (never `HWND_BROADCAST`), and (5) `SendInput` `MOUSEEVENTF_MOVE` (`dx=1, dy=0` then `dx=-1, dy=0`). Log return values, `GetLastError()`, `GUID_SESSION_DISPLAY_STATUS`, and physical panel illumination.

## D. Power requests (keep-awake)

### 11. PowerCreateRequest / PowerSetRequest types, powercfg /requests, and localized REASON_CONTEXT

**Question:** `PowerCreateRequest`/`PowerSetRequest`: differences between `PowerRequestSystemRequired`, `ExecutionRequired`, `DisplayRequired` and `AwayModeRequired` on Modern Standby vs S3; how `powercfg /requests` shows them; how localized reason strings (`REASON_CONTEXT` with a resource) work.

**Answer:**

- **Four non-equivalent power-request states (conceptual model):** PowerTamer should never conflate:
  1. The application's **intent** to keep the display or system awake;
  2. Holding a valid kernel `HANDLE` from `PowerCreateRequest`;
  3. `PowerSetRequest` returning nonzero (incrementing the per-type kernel reference count); and
  4. The request **remaining effective under current OS policy** (which can override or terminate it due to Modern Standby DC cutoff, explicit user-initiated sleep, lock-screen/session boundaries, or administrator `powercfg /requestsoverride` rules).
- **Request types across Modern Standby vs. S3 (DOCUMENTED CONTRACT):** `PowerCreateRequest` creates a handle released via `CloseHandle` ([PowerCreateRequest](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powercreaterequest)); `PowerSetRequest` and `PowerClearRequest` increment and decrement per-type reference counts ([PowerSetRequest](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powersetrequest), [PowerClearRequest](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powerclearrequest)). Except for `PowerRequestAwayModeRequired` on Traditional Sleep (S3), **all power requests are terminated upon user-initiated sleep** (power button, lid close, or Start -> Sleep).

| Request Type | Traditional Sleep (S3) | Modern Standby (S0) — AC | Modern Standby (S0) — DC (Battery) | Special Constraints |
| --- | --- | --- | --- | --- |
| `PowerRequestDisplayRequired` | Keeps session display on, blocks screensaver and idle lock; **must pair with `PowerRequestSystemRequired`** to prevent system sleep. (Wake of already-off display: documented in `ntpoapi.h`, omitted in newer `wdm.h` / `PowerSetRequest`—see Q10.) | Keeps display on when paired with `PowerRequestSystemRequired`. | `wdm.h` states power requests terminate after 5 minutes on DC; `PowerSetRequest` specifies the exact 5-minute-post-sleep-timeout rule for `SystemRequired` and `ExecutionRequired`. | Applications only (not Session 0 services or drivers); leaves an already-locked session locked. Omitting `SystemRequired` caused sleep-through bugs in Electron `#12345` and Firefox Bug `2034162` (**OBSERVED**). |
| `PowerRequestSystemRequired` | Prevents automatic idle sleep; allows display-off and session lock. | Blocks No-CS phase indefinitely until cleared (**DOCUMENTED IMPLEMENTATION**). | Terminated **5 minutes after the system sleep timeout expires** (not 5 minutes after creation or activation). | Cleared immediately on user-initiated sleep. |
| `PowerRequestExecutionRequired` | **Implies `PowerRequestSystemRequired`**. | Prevents PLM/DAM process suspension or termination, subject to OS and power policy settings. | Terminated **5 minutes after the system sleep timeout expires**. | Windows 8+; **applications only** (services cannot use it). |
| `PowerRequestAwayModeRequired` | Keeps PC running with audio and video off during user-initiated sleep; **only request surviving user sleep**. | **Not applicable** (S3 only). | **Not applicable** (S3 only). | Applications only; does not prevent idle sleep without `SystemRequired`. |

- **How `powercfg /requests` displays them (DOCUMENTED CONTRACT / OBSERVED):** Elevated `powercfg /requests` enumerates active application and driver power requests at the instant invoked (Microsoft documents `pwrtest /requests` for continuous logging over time) (**DOCUMENTED CONTRACT / IMPLEMENTATION**, [Powercfg Command-Line Options](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/powercfg-command-line-options), [Microsoft Q&A #6085163](https://learn.microsoft.com/en-us/answers/questions/6085163/monitor-on-windows-11-desktop-refusing-to-sleep)). Output is **OBSERVED** grouped under `DISPLAY:`, `SYSTEM:`, `AWAYMODE:`, and `EXECUTION:` (plus kernel-internal `PERFBOOST:` and `ACTIVELOCKSCREEN:`), tagging each caller as `[PROCESS]`, `[SERVICE]`, or `[DRIVER]` with its image path and `REASON_CONTEXT` string ([Microsoft Q&A #5720149](https://learn.microsoft.com/en-us/answers/questions/5720149/my-2025-hp-does-not-go-to-sleep-even-though-i-set), [Microsoft Q&A #2790021](https://learn.microsoft.com/en-us/answers/questions/2790021/system-keeps-waking-up-at-4-am-waketimers-gives-no), [stopcaffeinating.com](https://stopcaffeinating.com/posts/windows-power-requests-for-long-running-dev-processes)).
- **Localized reason strings (`REASON_CONTEXT`) and string lifetime (DOCUMENTED CONTRACT / INFERRED / OBSERVED / UNKNOWN):**
  - Callers set `Version = POWER_REQUEST_CONTEXT_VERSION` and either `Flags = POWER_REQUEST_CONTEXT_SIMPLE_STRING` (`0x00000001`, filling `Reason.SimpleReasonString`) or `Flags = POWER_REQUEST_CONTEXT_DETAILED_STRING` (`0x00000002`, filling `Reason.Detailed`: `LocalizedReasonModule`, `LocalizedReasonId`, `ReasonStringCount`, `ReasonStrings`) (**DOCUMENTED CONTRACT**, [REASON_CONTEXT](https://learn.microsoft.com/en-us/windows/win32/api/minwinbase/ns-minwinbase-reason_context)). Microsoft confirms read-only strings are safe because `PowerCreateRequest` only reads them (**DOCUMENTED CONTRACT**).
  - **Resource table format & placeholder syntax:** While user-mode `REASON_CONTEXT` (`minwinbase.h`) omits formatting details, its kernel counterpart `COUNTED_REASON_CONTEXT` (`wdm.h`, [COUNTED_REASON_CONTEXT](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/ns-wdm-_counted_reason_context)) explicitly documents (**DOCUMENTED CONTRACT** for `COUNTED_REASON_CONTEXT`; **INFERRED** for user-mode `REASON_CONTEXT` handled by the same Power Manager): *"The power manager retrieves the resource strings from STRINGTABLE resources."* and formats *"replacing `%1`, `%2`, etc. placeholders with corresponding items from the `ReasonStrings` array. Other format specifiers used with `FormatMessageW` are not supported."*.
  - **String-lifetime audit:** A single Delphi blog ([blog.dummzeuch.de](https://blog.dummzeuch.de/2019/05/22/blocking-the-windows-screen-saver-in-delphi/), indexed excerpt only; live fetch inaccessible) reported corrupted `powercfg /requests` text unless `TReasonContext` and its string buffer stayed alive. That third-party FFI observation is **insufficient evidence** that Windows retains a live caller pointer after `PowerCreateRequest` returns (as language-binding/memory-management bugs can produce identical corruption), so kernel copy-on-create behavior remains **UNKNOWN** in user-mode documentation.
  - **Proportionality note:** Resource-backed `POWER_REQUEST_CONTEXT_DETAILED_STRING` is a secondary concern; passing a properly localized `POWER_REQUEST_CONTEXT_SIMPLE_STRING` (kept in static/owned memory for simplicity) is entirely adequate for PowerTamer.

**Label:**

- All four `POWER_REQUEST_TYPE` behaviors on S3 vs. Modern Standby, exact 5-minute-post-sleep-timeout DC cutoff for `SystemRequired`/`ExecutionRequired`, `DisplayRequired`+`SystemRequired` pairing, `ExecutionRequired` apps-only limit, `REASON_CONTEXT` fields, and `COUNTED_REASON_CONTEXT` `STRINGTABLE` + `%1`/`%2` rules: **DOCUMENTED CONTRACT**.
- No-CS indefinite AC hold and `pwrtest /requests` tracing: **DOCUMENTED IMPLEMENTATION**.
- `powercfg /requests` section headers/tags, Electron/Firefox pairing bugs, and low-confidence Delphi FFI buffer report (indexed-excerpt-only): **OBSERVED**.
- User-mode `REASON_CONTEXT` using the same `STRINGTABLE` + `%1`/`%2` formatting as `COUNTED_REASON_CONTEXT`: **INFERRED**.
- Whether user-mode `PowerCreateRequest` copies `SimpleReasonString` into kernel pool before returning: **UNKNOWN**.

**Sources:**

- [PowerSetRequest — Parameters, Remarks](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powersetrequest)
- [PowerClearRequest — Parameters (`ExecutionRequired` Apps-Only Limit)](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powerclearrequest)
- [PowerCreateRequest — Remarks](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powercreaterequest)
- [wdm.h `POWER_REQUEST_TYPE` — Constants, Remarks](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/ne-wdm-_power_request_type)
- [REASON_CONTEXT — Members, Remarks](https://learn.microsoft.com/en-us/windows/win32/api/minwinbase/ns-minwinbase-reason_context)
- [COUNTED_REASON_CONTEXT — Remarks (`STRINGTABLE`, `%1`/`%2` Placeholders)](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/ns-wdm-_counted_reason_context)
- [Prepare Software for Modern Standby — No-CS Phase](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/prepare-software-for-modern-standby)
- [Powercfg Command-Line Options — `/requests`](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/powercfg-command-line-options)
- [Electron #12345](https://github.com/electron/electron/issues/12345) and [Mozilla Bug 2034162](https://bugzilla.mozilla.org/show_bug.cgi?id=2034162) — *`DisplayRequired` Without `SystemRequired` Sleep Bugs*
- [blog.dummzeuch.de — Third-Party Delphi FFI Report (indexed excerpt only; live fetch inaccessible)](https://blog.dummzeuch.de/2019/05/22/blocking-the-windows-screen-saver-in-delphi/)

**Experiment if needed:**
**Tier 3 Deferred (Experiment #13 in Part III).** Never intentionally access freed memory in a diagnostic. If buffer copying or `STRINGTABLE` substitution ever requires verification, allocate a valid persistent mutable UTF-16 buffer, pass it to `PowerCreateRequest`, overwrite its characters *in place while keeping the buffer validly allocated*, activate via `PowerSetRequest`, and inspect `powercfg /requests` before clearing and closing.

## E. Task Scheduler

### 12. Killing schtasks.exe mid-operation, COM RegisterTaskDefinition atomicity, timeouts, and cancellation

**Question:** If `schtasks.exe` is killed while creating or changing a task, can the Task Scheduler service still complete the operation? Is registration through the Task Scheduler 2.0 COM API (`ITaskService`/`RegisterTaskDefinition`) atomic, and does it support timeouts or cancellation?

**Answer:**

- **Killing `schtasks.exe` mid-operation (DOCUMENTED IMPLEMENTATION / DOCUMENTED CONTRACT / INFERRED / UNKNOWN):** Both `schtasks.exe` and the Task Scheduler 2.0 COM API are out-of-process RPC clients of the Task Scheduler service (`schedsvc.dll` in `svchost.exe`), calling `ITaskSchedulerService::SchRpcRegisterTask` (**DOCUMENTED IMPLEMENTATION**, [MS-TSCH Overview](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-tsch/21e8e86e-ee5a-469d-917f-28a41f3c25a4), [schtasks Reference](https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-server-2012-r2-and-2012/cc725744(v=ws.11))). Under general Windows RPC semantics, client termination or cancellation does not automatically abort an in-flight server routine: *"The RpcServerTestCancel function only indicates whether a client has canceled the call; state is not changed on the server or client."* (**DOCUMENTED CONTRACT**, [RpcServerTestCancel](https://learn.microsoft.com/en-us/windows/win32/api/rpcdce/nf-rpcdce-rpcservertestcancel), [RpcAsyncCancelCall](https://learn.microsoft.com/en-us/windows/win32/api/rpcasync/nf-rpcasync-rpcasynccancelcall)). Neither `[MS-TSCH]` (`SchRpcRegisterTask`) nor `schtasks` documentation specifies server-side cancel polling or rollback on client disconnect. Therefore, it is **INFERRED** (possible under RPC semantics) that `schedsvc.dll` can continue and complete a registration after `schtasks.exe` is killed once the RPC request has been delivered—but whether Task Scheduler **actually** completes or aborts mid-registration in every code path has not been empirically established (**UNKNOWN**).
- **Atomicity of `ITaskFolder::RegisterTaskDefinition` (UNKNOWN / DOCUMENTED CONTRACT / OBSERVED):** Neither [ITaskFolder::RegisterTaskDefinition](https://learn.microsoft.com/en-us/windows/win32/api/taskschd/nf-taskschd-itaskfolder-registertaskdefinition) nor [MS-TSCH 3.2.5.4.2 SchRpcRegisterTask](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-tsch/849c131a-64e4-46ef-b015-9d4c599c5167) documents transactional ACID atomicity (**UNKNOWN**). The server validates XML syntax, version compatibility, path/flag conflicts, and credentials before persisting (`TASK_VALIDATE_ONLY` validates without writing), and single-call `TASK_CREATE_OR_UPDATE` avoids client-side delete-then-create races (**DOCUMENTED CONTRACT**). However, persistence spans multiple backing stores—XML files in `C:\Windows\System32\Tasks` plus registry keys under `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tree` and `TaskCache\Tasks` (**OBSERVED**, [MSRPC-to-ATTACK MS-TSCH.md](https://github.com/jonny-jhnson/msrpc-to-attack/blob/main/documents/MS-TSCH.md))—and registration can return partial-success `S_*` codes such as `SCHED_S_SOME_TRIGGERS_FAILED` (`0x0004131B`) or `SCHED_S_BATCH_LOGON_PROBLEM` (`0x0004131C`) (**DOCUMENTED CONTRACT**).
- **Timeouts, COM cancellation, and what COM does NOT provide (DOCUMENTED CONTRACT / UNKNOWN):** `ITaskFolder::RegisterTaskDefinition` is strictly synchronous with **no timeout parameter and no async COM interface** (**DOCUMENTED CONTRACT**). Generic COM provides synchronous cross-thread call cancellation via `CoEnableCallCancellation` on the calling thread plus `CoCancelCall(dwThreadId, ulTimeout)` (which internally invokes `CoGetCancelObject` + `ICancelMethodCalls::Cancel` and waits `ulTimeout` seconds, requiring server cooperation via `CoTestCancel` and incurring documented performance overhead on local marshaled calls) (**DOCUMENTED CONTRACT**, [CoEnableCallCancellation](https://learn.microsoft.com/en-us/windows/win32/api/combaseapi/nf-combaseapi-coenablecallcancellation), [CoDisableCallCancellation](https://learn.microsoft.com/en-us/windows/win32/api/combaseapi/nf-combaseapi-codisablecallcancellation), [CoCancelCall](https://learn.microsoft.com/en-us/windows/win32/api/combaseapi/nf-combaseapi-cocancelcall)). Whether the Task Scheduler COM proxy (`taskschd.dll`) and `schedsvc.dll` honor `CoCancelCall` / `ICancelMethodCalls` is **UNKNOWN**. Crucially, migrating from `schtasks.exe` to COM provides cleaner in-process XML/API control and avoids subprocess spawning, but **does not inherently guarantee**:
  - Transactional atomicity across file and registry stores;
  - Server-side cancellation or rollback after a client timeout;
  - Protection against **delayed completion** (where an immediate read-back after a client timeout observes the old or absent state *before* an in-flight server RPC finishes committing); or
  - A definitive result following an interrupted operation.
- **Required architectural invariant:** Regardless of whether PowerTamer uses COM or `schtasks.exe`, it must implement **idempotent state reconciliation**—re-querying actual Task Scheduler state on subsequent checks/startup and converging to the desired definition rather than assuming a timed-out or interrupted write never took effect.

**Label:**

- `RegisterTaskDefinition` synchronous signature, `TASK_VALIDATE_ONLY` / `TASK_CREATE_OR_UPDATE`, `SCHED_S_*` partial-success codes, Windows RPC `RpcServerTestCancel` / `RpcAsyncCancelCall`, and COM `CoEnableCallCancellation` / `CoCancelCall` / `ICancelMethodCalls` semantics: **DOCUMENTED CONTRACT**.
- Task Scheduler RPC client-server architecture (`ITaskSchedulerService::SchRpcRegisterTask`): **DOCUMENTED IMPLEMENTATION**.
- Multi-store persistence (`System32\Tasks` XML + `TaskCache` registry): **OBSERVED**.
- Possibility that `schedsvc.dll` finishes after `schtasks.exe` is killed once RPC is in flight: **INFERRED**.
- Whether `schedsvc.dll` actually completes vs. aborts on client kill, crash-consistency atomicity across file+registry stores, and `ICancelMethodCalls`/`CoCancelCall` support in `taskschd.dll`/`schedsvc.dll`: **UNKNOWN**.

**Sources:**

- [ITaskFolder::RegisterTaskDefinition — Syntax, Parameters, Return Value](https://learn.microsoft.com/en-us/windows/win32/api/taskschd/nf-taskschd-itaskfolder-registertaskdefinition)
- [MS-TSCH Overview — `ITaskSchedulerService` RPC Interface](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-tsch/21e8e86e-ee5a-469d-917f-28a41f3c25a4)
- [MS-TSCH `SchRpcRegisterTask` — Validation & Processing Rules](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-tsch/849c131a-64e4-46ef-b015-9d4c599c5167)
- [RpcServerTestCancel — Remarks](https://learn.microsoft.com/en-us/windows/win32/api/rpcdce/nf-rpcdce-rpcservertestcancel)
- [RpcAsyncCancelCall — Remarks](https://learn.microsoft.com/en-us/windows/win32/api/rpcasync/nf-rpcasync-rpcasynccancelcall)
- [CoEnableCallCancellation — Remarks](https://learn.microsoft.com/en-us/windows/win32/api/combaseapi/nf-combaseapi-coenablecallcancellation)
- [CoDisableCallCancellation — Remarks](https://learn.microsoft.com/en-us/windows/win32/api/combaseapi/nf-combaseapi-codisablecallcancellation)
- [CoCancelCall — Syntax, Return Value, Remarks](https://learn.microsoft.com/en-us/windows/win32/api/combaseapi/nf-combaseapi-cocancelcall)
- [MSDN Magazine (April 2000) — Canceling a Blocking COM Call](https://learn.microsoft.com/en-us/archive/msdn-magazine/2000/april/windows-2000-asynchronous-method-calls-eliminate-the-wait-for-com-clients-and-servers)
- [MSRPC-to-ATTACK MS-TSCH.md — `System32\Tasks` & `TaskCache` Registry Artifacts](https://github.com/jonny-jhnson/msrpc-to-attack/blob/main/documents/MS-TSCH.md)

**Experiment if needed:**
**Tier 2 Priority (Campaign 3, Experiment #10 in Part III).** A read-only probe calling `CoEnableCallCancellation` + `RegisterTaskDefinition(..., TASK_VALIDATE_ONLY)` while calling `CoCancelCall` from another thread can test only whether the `ITaskFolder` proxy exposes a cancel object (`S_OK` vs. `E_NOINTERFACE` / `CO_E_CANCEL_DISABLED`)—it **cannot** establish server-side cancellation or rollback for actual task registration. Because reconciliation is required regardless, investigating mid-write cancellation is secondary.

### 13. Per-user non-elevated logon task: Principal UserId format and requirements

**Question:** For a per-user logon task created without elevation: how is the principal `UserId` stored and returned in the XML (SID vs `DOMAIN\user`), and what are the documented requirements (`LogonType`, `RunLevel`) for it to run at that user's logon?

**Answer:**

- **Documented accepted identity formats (DOCUMENTED CONTRACT):** [MS-TSCH 2.5.6 PrincipalType](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-tsch/b9420a4c-fe40-45a0-ae85-2d57e051409b) defines five canonical `UserId` formats: `domain\username` (NetBIOS or FQDN), UPN (`username@domain`), `.\username`, built-in accounts (`LOCAL SYSTEM`, `NETWORK SERVICE`, `LOCAL SERVICE`), and a **SID string** (`S-1-5-21-...`). During `SchRpcRegisterTask`, the server updates the `<Principal>` node of the XML task definition to reflect the determined principal and `logonType` (**DOCUMENTED CONTRACT**, [MS-TSCH SchRpcRegisterTask](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-tsch/849c131a-64e4-46ef-b015-9d4c599c5167)).
- **Documented trigger and privilege requirements for non-elevated logon tasks (DOCUMENTED CONTRACT):**
  - **`RunLevel`:** Non-elevated callers cannot register `TASK_RUNLEVEL_HIGHEST` (`HighestAvailable`) and cannot register tasks for `Builtin\Administrator`, `Local System`, `Local Service`, or a user group; **`RunLevel`** must be **`TASK_RUNLEVEL_LUA`** (`LeastPrivilege` in XML, also the server default) ([Security Contexts for Running Tasks](https://learn.microsoft.com/en-us/windows/win32/taskschd/security-contexts-for-running-tasks), [MS-TSCH SchRpcRegisterTask](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-tsch/849c131a-64e4-46ef-b015-9d4c599c5167)).
  - **`LogonType`:** Must be **`TASK_LOGON_INTERACTIVE_TOKEN`** (`InteractiveToken` in XML, also the server default) so the task runs interactively in the logged-on user's desktop session without requiring a saved password. Non-admin callers registering under their own account with `InteractiveToken` need not supply a password. (`TASK_LOGON_S4U` runs non-interactively—unusable for a tray icon—and requires *Logon as a batch job* rights not held by standard users by default.)
  - **Mandatory `LogonTrigger.UserId` scoping:** Leaving `LogonTrigger.UserId` empty triggers on **any user's** logon ([LogonTrigger.UserId](https://learn.microsoft.com/en-us/windows/win32/taskschd/logontrigger-userid)). Verbatim [MS-TSCH 3.2.5.4.2 SchRpcRegisterTask](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-tsch/849c131a-64e4-46ef-b015-9d4c599c5167) specifies: *"Return E_ACCESSDENIED if the caller does not have administrative privileges on the server and the task has one of the following triggers: ... Logon trigger for 'everyone' or any user other than the caller (section 2.5.3.7)."* (**DOCUMENTED CONTRACT**).
- **Observed `<Principal><UserId>` storage format and Windows 11 behavior (OBSERVED):**
  - **SID normalization with plain-text exceptions:** Although `[MS-TSCH]` does not mandate a single output format in saved XML, Windows Task Scheduler is widely **OBSERVED** ([dahall/TaskScheduler #835](https://github.com/dahall/TaskScheduler/issues/835), [Stack Overflow #42790376](https://stackoverflow.com/questions/42790376/taskscheduler-registertaskdefinition-fails-with-384userid), [ansible.windows #268](https://github.com/ansible-collections/ansible.windows/issues/268)) to normalize user accounts and store/return `<Principal><UserId>` as a **SID string** (`S-1-5-21-...`). However, exceptions containing plain-text `DOMAIN\User` ([dahall/TaskScheduler #835](https://github.com/dahall/TaskScheduler/issues/835)) or bare unqualified usernames like `<UserId>Administrator</UserId>` (verified in full via [TaskHound Part 3](https://r0bit.io/posts/taskhound/part3/index.html), where `RegisterTaskDefinition` resolves bare names via `LookupAccountName` and the XSD requires only `nonEmptyString`) are also **OBSERVED**. Read-back validation must therefore **resolve and compare identities by SID**, never raw `DOMAIN\user` string equality.
  - **Empirical Win11 confirmation:** Controlled non-elevated Windows 11 Pro (build 26200) testing ([no-mistakes #1192](https://github.com/kunchenguid/no-mistakes/issues/1192)) confirmed that `schtasks /Create /SC ONLOGON /RL LIMITED` (which omits `LogonTrigger.UserId`) and unscoped COM registration both fail with `0x80070005` (`E_ACCESSDENIED`), whereas setting `LogonTrigger.UserId` to the current user succeeds without elevation.
- **Enterprise policy and ACL restrictions (OBSERVED):** Even with COM and properly scoped `LogonTrigger.UserId`, locked-down corporate Windows 11 Enterprise machines ([headroom #3418](https://github.com/headroomlabs-ai/headroom/issues/3418), Windows 11 Enterprise 10.0.26200) are **OBSERVED** to reject standard-user `LogonTrigger` creation with `Access is denied` due to corporate policies or task-folder ACLs. COM therefore does **not** guarantee non-elevated registration on every Windows configuration.
- **Recommended configuration:** Explicitly scope **both** `Principal.UserId` and `LogonTrigger.UserId` to the current user's identity, specify `TASK_LOGON_INTERACTIVE_TOKEN` and `TASK_RUNLEVEL_LUA`, validate read-back by comparing resolved SIDs, and handle `E_ACCESSDENIED` gracefully (for example, surfacing clear guidance or offering a Startup-folder / `HKCU\...\Run` option on policy-restricted machines).

**Label:**

- Five canonical `UserId` forms, `<Principal>` server update, `TASK_RUNLEVEL_LUA`, passwordless self-registration with `TASK_LOGON_INTERACTIVE_TOKEN`, empty `LogonTrigger.UserId` = any-user trigger, and `[MS-TSCH]` non-admin `E_ACCESSDENIED` unless `LogonTrigger.UserId` matches caller: **DOCUMENTED CONTRACT**.
- Server normalizing `<Principal><UserId>` to a SID string (with plain-text `DOMAIN\User` and bare-name exceptions), Win11 build 26200 `schtasks` vs. scoped COM reproduction, and corporate policy/ACL denials on Win11 Enterprise: **OBSERVED**.

**Sources:**

- [MS-TSCH `PrincipalType` — `UserId`, `LogonType`, `RunLevel`](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-tsch/b9420a4c-fe40-45a0-ae85-2d57e051409b)
- [MS-TSCH `SchRpcRegisterTask` — Verbatim Non-Admin Trigger Rules & Principal Update](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-tsch/849c131a-64e4-46ef-b015-9d4c599c5167)
- [Security Contexts for Running Tasks — Specifying Credentials, UAC Security, Non-Admin Registration](https://learn.microsoft.com/en-us/windows/win32/taskschd/security-contexts-for-running-tasks)
- [LogonTrigger.UserId — Property Value, Remarks](https://learn.microsoft.com/en-us/windows/win32/taskschd/logontrigger-userid)
- [ITaskFolder::RegisterTaskDefinition — Parameters (`logonType`)](https://learn.microsoft.com/en-us/windows/win32/api/taskschd/nf-taskschd-itaskfolder-registertaskdefinition)
- [TaskHound Part 3 (verified in full) — `LookupAccountName` Bare-Name Resolution & Plain-Text Disk XML](https://r0bit.io/posts/taskhound/part3/index.html)
- [no-mistakes #1192 — Win11 Build 26200 Non-Elevated Scoped `LogonTrigger.UserId` Reproduction (indexed excerpt)](https://github.com/kunchenguid/no-mistakes/issues/1192)
- [headroom #3418 — Win11 Enterprise Corporate Policy Standard-User `LogonTrigger` Denial (indexed excerpt)](https://github.com/headroomlabs-ai/headroom/issues/3418)
- [dahall/TaskScheduler #835 — SID vs. Plain-Text `<UserId>` in Task XML](https://github.com/dahall/TaskScheduler/issues/835)
- [Stack Overflow #42790376 — Exported XML SID Example](https://stackoverflow.com/questions/42790376/taskscheduler-registertaskdefinition-fails-with-384userid)

**Experiment if needed:**
**Tier 2 Priority (Campaign 3, Experiment #10 in Part III).** Inspect an existing user-owned Windows 11 task read-only via `Schedule.Service` COM (`task.Definition.Principal.UserId` vs. `<Principal><UserId>` in `task.Xml`) to confirm SID read-back representation on the target OS build.

## F. Tray icon

### 14. Shell_NotifyIcon recovery, NIM_SETVERSION, DPI sizing, and GDI/handle leaks

**Question:** `Shell_NotifyIcon`: documented recovery after Explorer restarts (`TaskbarCreated`), `NIM_SETVERSION` behaviour, icon sizing per DPI, and known GDI/handle leaks when icons are updated often.

**Answer:**

- **Explorer-restart recovery (`TaskbarCreated`) (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION / OBSERVED):**
  - When `explorer.exe` creates or recreates the taskbar, the Shell broadcasts a message registered via `RegisterWindowMessage(TEXT("TaskbarCreated"))` to all top-level windows; apps must assume prior tray icons were removed and re-add them via `NIM_ADD` followed by `NIM_SETVERSION` (**DOCUMENTED CONTRACT**, [The Taskbar](https://learn.microsoft.com/en-us/windows/win32/shell/taskbar), [Shell_NotifyIconW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shell_notifyiconw)).
  - Starting in Windows 10, the taskbar also broadcasts `TaskbarCreated` when the **primary display's DPI changes** (**DOCUMENTED IMPLEMENTATION**, [The Taskbar](https://learn.microsoft.com/en-us/windows/win32/shell/taskbar)). However, **primary-display DPI changes do not necessarily capture every DPI transition affecting a taskbar** on multi-monitor mixed-DPI desktops (for example, secondary monitor DPI changes, display hot-plug, or popup/flyout scaling on a secondary monitor, where `WM_DPICHANGED` or per-monitor DPI queries at the tray rect/cursor are needed) (**DOCUMENTED IMPLEMENTATION / OBSERVED**, [Microsoft Q&A #382518](https://learn.microsoft.com/en-us/answers/questions/382518/setwindowpos-scaling-behaviour-with-ws-ex-layered), [rate-tray CLAUDE.md](https://github.com/nowrap/rate-tray/blob/dev/CLAUDE.md), [O-view ADR-0005](https://github.com/mlengmark/O-view/blob/main/docs/adr/0005-native-tray-integration.md)).
  - **UIPI scope note (DOCUMENTED CONTRACT):** Calling `ChangeWindowMessageFilterEx(hwnd, uTaskbarCreated, MSGFLT_ALLOW, NULL)` is only relevant if a process runs **elevated** (High IL), because UIPI blocks registered messages above `WM_USER` from Medium-IL `explorer.exe` to higher-IL windows ([ChangeWindowMessageFilterEx](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-changewindowmessagefilterex), [ChangeWindowMessageFilter](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-changewindowmessagefilter)). Because PowerTamer is designed to run **non-elevated** (Medium IL, matching `explorer.exe`), adding privilege/UIPI filter machinery is unnecessary unless elevation is ever introduced.
  - **Observed startup and recovery heuristics (OBSERVED — not documented contracts):** Mature Win32 tray apps note three implementation pitfalls: (1) adding the icon after `CreateWindowEx` returns rather than inside `WM_CREATE`, and recovering from transient `NIM_MODIFY` failures by attempting `NIM_ADD` and falling back to `NIM_MODIFY` on failure (a logical-OR `NIM_ADD` / `NIM_MODIFY` pattern, because `NIM_ADD` alone fails if the Shell still holds the icon; [acidstout/screensaver-control](https://github.com/acidstout/screensaver-control), indexed excerpt only, live fetch inaccessible); and (2) retrying `NIM_ADD` with bounded backoff at logon, consistent with Paul Baker's classic Win32 shell explanation that `Shell_NotifyIcon` locates `Shell_TrayWnd` via `FindWindow` (`ERROR_FILE_NOT_FOUND` if missing) and sends `WM_COPYDATA` via `SendMessageTimeout` with a 4-second timeout (returning `FALSE` with `GetLastError() == 0` on timeout; verified via [Stack Overflow #45255294](https://stackoverflow.com/questions/45255294/rare-error-on-tray-icon-creation-after-a-user-log-out-log-in)). Treat the `NIM_ADD` / `NIM_MODIFY` fallback and logon retries as **pragmatic defensive heuristics**, not guaranteed Microsoft contracts.
  - **`guidItem` path-binding caveat (DOCUMENTED CONTRACT):** When identifying a tray icon with `NIF_GUID` + `guidItem`, Microsoft documents that the **executable's file path is bound to the GUID registration**; moving an unsigned binary breaks icon display/updates unless re-registered under a new GUID (or Authenticode-signed by the same company) ([NOTIFYICONDATAW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/ns-shellapi-notifyicondataw)). For an unsigned portable binary, `uID` + `hWnd` avoids path-binding breakage.
- **`NIM_SETVERSION` and `NOTIFYICON_VERSION_4` (DOCUMENTED CONTRACT / OBSERVED):**
  - *"NIM_SETVERSION must be called every time a notification area icon is added (NIM_ADD)."* It is not needed for `NIM_MODIFY` and is not persisted across logoff (**DOCUMENTED CONTRACT**, [Shell_NotifyIconW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shell_notifyiconw)).
  - Under `NOTIFYICON_VERSION_4`: `LOWORD(lParam)` delivers the event (`NIN_SELECT`, `NIN_KEYSELECT`, `WM_CONTEXTMENU`, `NIN_POPUPOPEN`, `NIN_POPUPCLOSE`, or mouse messages), `HIWORD(lParam)` carries the 16-bit icon ID, and `GET_X_LPARAM(wParam)` / `GET_Y_LPARAM(wParam)` carry anchor coordinates (**DOCUMENTED CONTRACT**, [NOTIFYICONDATAW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/ns-shellapi-notifyicondataw), [Shell_NotifyIconW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shell_notifyiconw)). Standard tooltips are **suppressed unless `NIF_SHOWTIP` is set in `uFlags`** (**DOCUMENTED CONTRACT**). Tray implementations also **OBSERVED** raw `WM_LBUTTONUP` arriving alongside `NIN_SELECT` under version 4, so handlers should map `NIN_SELECT` (not both) to avoid double-firing clicks ([rate-tray CLAUDE.md](https://github.com/nowrap/rate-tray/blob/dev/CLAUDE.md)). On Windows 11, balloon/banner notifications are transient and do not persist in Notification Center after dismissal or timeout (**DOCUMENTED IMPLEMENTATION**).
- **Icon sizing per DPI (DOCUMENTED CONTRACT):** Embedding only a 16x16 icon produces poor upscaling on high-DPI displays; Microsoft recommends providing both 16x16 and 32x32 resources and loading via `LoadIconMetric(hInst, ..., LIM_SMALL, &nid.hIcon)` ([NOTIFYICONDATAW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/ns-shellapi-notifyicondataw)). In per-monitor DPI-aware apps, Microsoft directs callers to query `GetSystemMetricsForDpi(SM_CXSMICON, dpi)` and `SM_CYSMICON` (for example, 16 px at 100%, 24 px at 150%) for the target monitor's DPI rather than DPI-unaware `GetSystemMetrics` ([About Icons](https://learn.microsoft.com/en-us/windows/win32/menurc/about-icons)).
- **GDI / USER handle leaks on frequent updates (DOCUMENTED CONTRACT / OBSERVED / UNKNOWN):**
  - `Shell_NotifyIcon` copies icon data to the Shell and does not take ownership of `nid.hIcon`; Microsoft's `MyTaskBarAddIcon` example calls `DestroyIcon(hicon)` immediately after `Shell_NotifyIcon(NIM_ADD, &tnid)` (**DOCUMENTED IMPLEMENTATION / CONTRACT**, [The Taskbar](https://learn.microsoft.com/en-us/windows/win32/shell/taskbar)).
  - **Strict ownership rule (DOCUMENTED CONTRACT):** `DestroyIcon` applies **only to caller-owned, non-shared handles** (for example, from `LoadIconMetric`, `LoadImage` without `LR_SHARED`, `CreateIconIndirect`, `CopyIcon`, or `Bitmap.GetHicon`); Microsoft explicitly forbids calling `DestroyIcon` on **shared handles** returned by `LoadIcon`, `LoadImage(..., LR_SHARED)`, `CreateIconFromResource`, or `CopyImage(..., LR_COPYRETURNORG)` when the size already matched ([About Icons](https://learn.microsoft.com/en-us/windows/win32/menurc/about-icons)).
  - OpenJDK AWT ([awt_TrayIcon.cpp](https://github.com/openjdk/jdk/blob/master/src/java.desktop/windows/native/libawt/windows/awt_TrayIcon.cpp), verified in full) and [O-view ADR-0005](https://github.com/mlengmark/O-view/blob/main/docs/adr/0005-native-tray-integration.md) (verified in full) confirm that forgetting `DestroyIcon` on caller-owned `HICON` handles during icon updates leaks GDI objects continuously (**OBSERVED**). Reusing a small cached set of pre-rendered state `HICON`s (reloaded only on DPI/theme change and destroyed on replacement/exit) avoids per-tick allocations altogether.
  - Whether Windows 11's `explorer.exe` exhibits any internal handle growth under rapid `NIM_MODIFY` calls is **UNKNOWN**.

**Label:**

- `TaskbarCreated` Explorer-restart contract, `NIM_SETVERSION` per-`NIM_ADD` requirement, `NOTIFYICON_VERSION_4` decoding & `NIF_SHOWTIP`, `guidItem` path binding, `LoadIconMetric`/`GetSystemMetricsForDpi`, `DestroyIcon` on owned vs. shared handles, and UIPI rules: **DOCUMENTED CONTRACT**.
- Primary-display DPI `TaskbarCreated` broadcast, Windows 11 transient banners, and `MyTaskBarAddIcon` `DestroyIcon` pattern: **DOCUMENTED IMPLEMENTATION**.
- `WM_LBUTTONUP`+`NIN_SELECT` double-fire, `FindWindow`/4-second `SendMessageTimeout` logon failure behavior, `WM_CREATE` and `NIM_ADD` / `NIM_MODIFY` fallback heuristics (`screensaver-control` indexed-excerpt-only), and client-side `HICON` leaks (OpenJDK, `O-view`): **OBSERVED**.
- Any internal Windows 11 `explorer.exe` handle leak under rapid `NIM_MODIFY`: **UNKNOWN**.

**Sources:**

- [The Taskbar — `TaskbarCreated`, Primary-DPI Broadcast, `MyTaskBarAddIcon`](https://learn.microsoft.com/en-us/windows/win32/shell/taskbar)
- [Shell_NotifyIconW — Parameters (`NIM_SETVERSION`), Remarks (`NOTIFYICON_VERSION_4`, Windows 11 Banners)](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shell_notifyiconw)
- [NOTIFYICONDATAW — Members (`hIcon`, `guidItem`, `uVersion`, `NOTIFYICON_VERSION_4`, `NIF_SHOWTIP`, `LoadIconMetric`)](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/ns-shellapi-notifyicondataw)
- [About Icons — `GetSystemMetricsForDpi`, Owned vs. Shared `HICON` Destruction Rules](https://learn.microsoft.com/en-us/windows/win32/menurc/about-icons)
- [ChangeWindowMessageFilterEx — UIPI Filter (elevated-only relevance)](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-changewindowmessagefilterex)
- [ChangeWindowMessageFilter — UIPI Default Rules Above `WM_USER`](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-changewindowmessagefilter)
- [OpenJDK `awt_TrayIcon.cpp` (verified in full) — `DestroyIcon` GDI Leak Prevention](https://github.com/openjdk/jdk/blob/master/src/java.desktop/windows/native/libawt/windows/awt_TrayIcon.cpp)
- [O-view ADR-0005 (verified in full) — `GetHicon()` Ownership, `DestroyIcon`, `Shell_NotifyIconGetRect`](https://github.com/mlengmark/O-view/blob/main/docs/adr/0005-native-tray-integration.md)
- [Stack Overflow #45255294 (verified in full) — Paul Baker `FindWindow` / 4-Second `SendMessageTimeout` Note](https://stackoverflow.com/questions/45255294/rare-error-on-tray-icon-creation-after-a-user-log-out-log-in)
- [rate-tray CLAUDE.md — `NIN_SELECT` vs. `WM_LBUTTONUP`, Per-Monitor DPI (indexed excerpt)](https://github.com/nowrap/rate-tray/blob/dev/CLAUDE.md)
- [acidstout/screensaver-control — `WM_CREATE` & `NIM_ADD` / `NIM_MODIFY` Fallback Heuristic (indexed excerpt only; live fetch inaccessible)](https://github.com/acidstout/screensaver-control)

**Experiment if needed:**
**Tier 2 Priority (Campaign 2, Experiment #9 in Part III).** Record a 5-minute no-update baseline of `GetGuiResources(GR_GDIOBJECTS / GR_USEROBJECTS)` and `GetProcessHandleCount` on both the test app and `explorer.exe` to characterize normal shell jitter, then issue 1,000 `NIM_MODIFY` calls (comparing cached `HICON` reuse vs. per-update create+`DestroyIcon`) and verify no detected sustained growth in the app while distinguishing any unrelated `explorer.exe` baseline variation.

## G. Measuring a resident process

Measuring a resident Windows 11 utility requires separating directly measured quantities, derived metrics, diagnostic attribution indicators, Microsoft hardware-assessment guidance, and proposed PowerTamer acceptance criteria—without equating context switches with all hardware wakeups, process I/O with physical disk I/O, or finite-soak stability with universal leak absence.

```mermaid
flowchart TB
    subgraph G1["1. Directly Measured Quantities (Win32 API Contracts & ETW / CLI Capture)"]
        M_CPU["CPU Time & Cycles<br/>GetProcessTimes (user/kernel)<br/>QueryProcessCycleTime<br/>[DOCUMENTED CONTRACT]"]
        M_SCHED["Scheduling & C-States<br/>wpr -start power -filemode -> WPA:<br/>CPU Usage (Precise) Count,<br/>PrevCState != 0, CPU Idle States<br/>[DOCUMENTED IMPLEMENTATION]"]
        M_TIMER["Timer Activity & Resolution<br/>powercfg /energy (60 s default)<br/>timeBeginPeriod / SetProcessInformation<br/>[DOCUMENTED CONTRACT / IMPL.]"]
        M_MEM["Memory Footprint<br/>PROCESS_MEMORY_COUNTERS_EX2:<br/>PrivateUsage (committed private)<br/>PrivateWorkingSetSize (resident RAM)<br/>[DOCUMENTED CONTRACT]"]
        M_IO["Process I/O vs. Disk I/O<br/>GetProcessIoCounters (ALL process I/O,<br/>NOT exclusively disk) [CONTRACT]<br/>WPA Disk Usage (ETW disk/file) [IMPL.]"]
        M_HAND["Kernel, GDI & USER Handles<br/>GetProcessHandleCount<br/>GetGuiResources: GR_GDIOBJECTS,<br/>GR_USEROBJECTS & _PEAK<br/>[DOCUMENTED CONTRACT]"]
        M_PWR["Power Requests & Standby<br/>powercfg /requests<br/>powercfg /sleepstudy (3 d default,<br/>/duration up to 28 d)<br/>[DOCUMENTED CONTRACT / IMPL.]"]
    end

    subgraph G2["2. Derived Metrics (Baseline-Subtracted Short Check & Multi-Hour Soak)"]
        D_CPU["Dual-Normalized Idle CPU<br/>1-logical-core % AND total-system %<br/>(subtract matched no-app baseline)"]
        D_WAKE["Scheduling vs. Post-Idle Switch-Ins<br/>Context-switch Count != HW wakeups;<br/>PrevCState != 0 shows post-idle switch-ins<br/>(not all ISR/DPC hardware wakeups)"]
        D_SLOPE["Finite-Soak Stability Slopes<br/>PrivateUsage, Handles, GDI, USER<br/>(separate from explorer.exe jitter;<br/>flat slope != universal leak proof)"]
        D_DISK["Disk-Specific Write Periodicity<br/>Derived from ETW Disk Usage<br/>(not GetProcessIoCounters alone)"]
        D_DRIPS["Modern Standby DRIPS %<br/>& Battery Drain Rate (%/hr)<br/>across Screen-Off vs. Sleep"]
    end

    subgraph G3["3. Diagnostic Attribution Indicators"]
        A_STACK["Thread Wake & IRQ Attribution<br/>NewThreadStack (incoming stack)<br/>ReadyThreadStack & ReadyingProcess<br/>(what readied waiting thread)<br/>DPC CPU Usage (driver/timer IRQs)<br/>[DOCUMENTED IMPLEMENTATION]"]
        A_GPU["Background GPU / VSync Check<br/>wpr -start gpu -filemode -> WPA<br/>Dxgkrnl WaitForVerticalBlankEventInternal<br/>[DOCUMENTED IMPLEMENTATION]"]
        A_BLK["Standby & Timer Blockers<br/>WPA Power Requests & PDC Resiliency;<br/>powercfg /energy timer request stacks<br/>[DOCUMENTED IMPLEMENTATION]"]
    end

    subgraph G4["4. Microsoft Assessment Guidance (DOCUMENTED IMPLEMENTATION — Not Win32 API Contracts)"]
        ADK["ADK Idle Energy Efficiency (10-min trace)<br/>15.6 ms default timer (0 timeBeginPeriod;<br/>ADK notes at least 20% drain at 1 ms);<br/>0 periodic wakeups at most 100 ms & 101-300 ms;<br/>C0 at most 1%, deepest C-state at least 99%,<br/>proc at most 1%; disk writes over 10 min,<br/>at most 200 reads/flushes, 0 procs over 50 reads or 1 MB"]
        SS["SleepStudy Bands (sessions at least 2 min)<br/>Red: under 80% DRIPS or at least 1%/hr drain<br/>Orange: 80-94% DRIPS or 0.333-1%/hr<br/>Green: at least 95% DRIPS & under 0.333%/hr<br/>Top Offenders: over 10% Red, 5-10% Orange"]
    end

    subgraph G5["5. Proposed PowerTamer Acceptance Criteria (Engineering Goals, Subject to Test Campaign 2)"]
        ACC["- Baseline-subtracted idle CPU near 0% (both normalizations)<br/>- 0 timeBeginPeriod calls; 0 sub-300 ms polling timers<br/>- 0 background Dxgkrnl VSync waits<br/>- No detected sustained commit/handle/GDI/USER growth<br/>  over observed soak (does not prove universal leak absence)<br/>- No idle powercfg /requests hold; absent from SleepStudy Top Offenders"]
    end

    M_CPU --> D_CPU
    M_SCHED --> D_WAKE
    M_SCHED -.->|"attribute causes"| A_STACK
    M_TIMER -.->|"attribute stacks"| A_BLK
    M_MEM --> D_SLOPE
    M_HAND --> D_SLOPE
    M_IO --> D_DISK
    M_PWR --> D_DRIPS
    M_PWR -.->|"correlate blockers"| A_BLK
    D_CPU -.->|"reference against"| ADK
    D_WAKE -.->|"reference against"| ADK
    D_DISK -.->|"reference against"| ADK
    D_DRIPS -.->|"evaluate via"| SS
    D_CPU -.->|"inform"| ACC
    D_WAKE -.->|"inform"| ACC
    D_SLOPE -.->|"inform"| ACC
    D_DISK -.->|"inform"| ACC
    D_DRIPS -.->|"inform"| ACC
    A_GPU -.->|"verify zero waits"| ACC
```

*Caption & Legend (Diagram G):* Solid arrows (`-->`) link raw Win32/ETW measurements to derived metrics; dashed arrows (`-.->`) link measurements to diagnostic attribution graphs, Microsoft ADK/SleepStudy assessment guidance (not Win32 API contracts), and proposed PowerTamer engineering checks. Every quantitative assessment threshold in Box 4 matches Section G15 verbatim with its exact source and applicability.

### 15. Documented measurement of an idle background process on Windows 11

**Question:** Documented ways to measure an idle background process on Windows 11: CPU time, wakeups and timer activity (ETW, WPR/WPA, `powercfg /energy`, `/sleepstudy`), private bytes vs private working set, handle and GDI object counts.

**Answer:**

- **Distinguishing four distinct CPU/power phenomena (DOCUMENTED IMPLEMENTATION):**
  1. **Thread scheduling activity (context switches):** In WPA's **Computation > CPU Usage (Precise)** graph, each row represents a thread context switch (`Count`), which occurs whenever the dispatcher switches threads—including between runnable threads on an already-active C0 core ([WPA CPU Analysis](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/cpu-analysis)). **Context-switch counts are therefore NOT equivalent to CPU wakeups from idle states.**
  2. **Post-idle switch-ins vs. full hardware-wakeup attribution (`PrevCState != 0`, `NewThreadStack`, `ReadyThreadStack`, `ReadyingProcess`):** In **CPU Usage (Precise)**, Microsoft defines `PrevCState` as *"The previous CState of the processor. If this is not 0 (Active), the processor was in an idle state before the new thread was context-switched in."*. Filtering `PrevCState != 0` alongside **Power > CPU Idle States** (Target and Actual C-state residency) identifies context switches following processor idle states, **but does not independently establish every hardware wakeup (such as ISRs/DPCs that wake a core without switching to a user thread) or full causal attribution**. For stack attribution, **`NewThreadStack`** shows the incoming thread's execution stack when switched in, whereas **`ReadyThreadStack`**, **`ReadyingProcess`** / **`ReadyingProcess Name`**, and **`Readying ThreadId`** are needed to investigate *what made a waiting thread runnable* ([WPA CPU Analysis](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/cpu-analysis)).
  3. **Timer expirations and interrupts:** Hardware timers and drivers generate interrupts/DPCs (**DPC CPU Usage**) or ready waiting threads upon timer expiration (`SetWaitableTimer`, `CreateThreadpoolTimer`, `Sleep`, etc.).
  4. **Modern Standby platform DRIPS residency:** Measured via **SleepStudy** and WPA's **DRIPS**, **PDC Resiliency Activity**, and **Power Requests** graphs, showing whether the SoC reaches its Deepest Runtime Idle Platform State during Modern Standby ([Using WPA to Analyze Modern Standby Issues](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/using-windows-performance-analyzer-to-analyze-modern-standby-issues)).
- **Timer resolution (`timeBeginPeriod` on Windows 10 2004+ and Windows 11) (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION):**
  - **Prior to Windows 10 2004:** `timeBeginPeriod` affected a **global** Windows timer setting across all processes ([timeBeginPeriod](https://learn.microsoft.com/en-us/windows/win32/api/timeapi/nf-timeapi-timebeginperiod)).
  - **Windows 10 2004+:** `timeBeginPeriod` no longer affects global timer resolution; for processes that call it, Windows uses the lowest period requested by any calling process, and *"For processes which have not called this function, Windows does not guarantee a higher resolution than the default system resolution."* (**DOCUMENTED CONTRACT**—note that this states non-calling processes are not guaranteed higher resolution than default; it does **not** categorically guarantee they always receive *exactly* the default resolution).
  - **Windows 11:** If a window-owning process becomes **fully occluded, minimized, or otherwise invisible and inaudible** to the end user, Windows may automatically ignore its timer-resolution request unless the process explicitly disables `PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION` via `SetProcessInformation` (**DOCUMENTED CONTRACT**, [timeBeginPeriod](https://learn.microsoft.com/en-us/windows/win32/api/timeapi/nf-timeapi-timebeginperiod), [SetProcessInformation](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-setprocessinformation)).
  - **Contextualizing Microsoft ADK Idle Energy Efficiency Assessment guidelines (DOCUMENTED IMPLEMENTATION):** Microsoft's Windows ADK [Results for the Idle Energy Efficiency Assessment](https://learn.microsoft.com/en-us/windows-hardware/test/assessments/results-for-the-idle-energy-efficiency-assessment) defines 10-minute idle-trace criteria (excluding the first and last 30 seconds of an 11-minute trace) as hardware-assessment guidelines—**not** mandatory Win32 API contracts or automatically mandatory PowerTamer pass gates on every machine:
    - **Timer & CPU criteria:** `15.6 ms` default system timer resolution (`0` processes calling `timeBeginPeriod()`; in this assessment context, Microsoft notes shortening to `1 ms` drains battery at least 20% faster), `0` periodic CPU activity sources at `<= 100 ms` or `101-300 ms` intervals, active C-state (C0) residency `<= 1%`, lowest (deepest) C-state residency `>= 99%`, and `0` processes with `> 1%` CPU usage.
    - **Disk criteria:** periodic disk activity interval `> 10 minutes`, total disk reads `<= 200`, total disk flushes `<= 200`, `0` processes reading `> 1 MB`, and `0` processes performing `> 50` read operations.
- **ETW, WPR/WPA, `powercfg /energy`, and `powercfg /sleepstudy` (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION):**
  - **WPR / WPA:** From an elevated prompt after system idle settles below `5%` CPU (and at least `5 minutes` after boot to avoid startup noise), capture `wpr -start power -filemode` for **5 minutes** for background app checks (or `wpr -start Power` for **at least 1 hour** across Modern Standby) and stop with `wpr -stop idletrace.etl`; use `wpr -start CPU` for CPU traces and `wpr -start gpu -filemode` (filtering **Generic Events** for `Microsoft-Windows-Dxgkrnl` `WaitForVerticalBlankEventInternal`) to verify zero background VSync polling ([App Power Performance](https://learn.microsoft.com/en-us/windows/apps/develop/performance/power), [WPR Command-Line Options](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/wpr-command-line-options), [Using WPA for Modern Standby](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/using-windows-performance-analyzer-to-analyze-modern-standby-issues)).
  - **`powercfg /energy`:** Elevated **60-second** default trace (adjustable via `-DURATION`) producing `energy-report.html`, flagging `Platform Timer Resolution: Outstanding Timer Request` (with process path and module stack), high-CPU processes, active power requests, and USB selective suspend blockers ([Powercfg Command-Line Options](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/powercfg-command-line-options), [Power Performance Tuning](https://learn.microsoft.com/en-us/windows-server/administration/performance-tuning/hardware/power/power-performance-tuning), [Microsoft Q&A #2509837](https://learn.microsoft.com/en-us/answers/questions/2509837/powercfg-energy-report)).
  - **`powercfg /sleepstudy`:** Elevated report for Modern Standby systems covering **3 days by default**, extendable via `/duration <days>` up to **28 days** (*"the number of days (up to 28) that the SleepStudy report covers"*; mobile trace retention is 7 days) (**DOCUMENTED CONTRACT** for CLI options, [Modern Standby SleepStudy](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/modern-standby-sleepstudy)). Supports `/xml` and `/output`; `/systempowerreport` (`/spr`) provides general system power transition diagnostics. SleepStudy separates **Screen Off** and **Sleep** segments; for Sleep sessions `>= 2 minutes`, sessions are colored by worst performance: **Red** at `< 80%` DRIPS or `>= 1%/hr` drain (at most 4 days standby), **Orange/Yellow** at `80-94%` DRIPS or `0.333-1%/hr` drain, and **Green** at `>= 95%` DRIPS and `< 0.333%/hr` drain (12+ days standby); in the **Top Offenders** table, components `> 10%` active are highlighted Red and `5-10%` active are highlighted Orange (**DOCUMENTED IMPLEMENTATION**).
- **Programmatic Win32 measurement APIs (DOCUMENTED CONTRACT):**
  - **CPU time & process I/O:** `GetProcessTimes` (cumulative user and kernel CPU time, [GetProcessTimes](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes)), `QueryProcessCycleTime` (total thread CPU clock cycles, [Process and Thread Functions](https://learn.microsoft.com/en-us/windows/win32/procthread/process-and-thread-functions)), and `GetProcessIoCounters` / `IO_COUNTERS` ([GetProcessIoCounters](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getprocessiocounters), [IO_COUNTERS](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-io_counters)). **Crucial scope distinction:** `GetProcessIoCounters` reports **overall process I/O accounting** (reads, writes, and other operations across files, pipes, devices, sockets, etc.), **not exclusively physical disk activity**; use ETW / WPA **Disk Usage** (and File I/O) analysis for disk-specific conclusions.
  - **Private Bytes vs. Private Working Set:** Defined in `PROCESS_MEMORY_COUNTERS_EX2` (`psapi.h`, available since Windows 10/11 22H2 September 2023 CU, [PROCESS_MEMORY_COUNTERS_EX2](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2)) and [Memory Performance Information](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/legacy/aa965225(v=vs.85)):
    - **Private Bytes** (`PrivateUsage`, identical to `PagefileUsage`; Task Manager *Commit Size*; PerfMon `Process\Private Bytes`): Total private virtual memory committed across RAM and pagefile (primary indicator for heap or commit growth).
    - **Private Working Set** (`PrivateWorkingSetSize`; Task Manager *Private Working Set*; PerfMon `Process\Working Set - Private`): Subset of private memory currently resident in physical RAM (excluding shared DLL pages and paged-out pages).
  - **Kernel handles, GDI, and USER objects:** `GetProcessHandleCount` (`kernel32.dll`; [GetProcessHandleCount](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesshandlecount)) and `GetGuiResources(hProcess, uiFlags)` (`user32.dll`, requiring `PROCESS_QUERY_LIMITED_INFORMATION`, [GetGuiResources](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getguiresources)) with `GR_GDIOBJECTS` (`0`), `GR_GDIOBJECTS_PEAK` (`2`), `GR_USEROBJECTS` (`1`), and `GR_USEROBJECTS_PEAK` (`4`).
- **Recommended PowerTamer Measurement Protocol (short checks vs. steady-state, baseline-subtracted, dual-normalized):**
  - **Baseline isolation:** Capture a matched **baseline run without PowerTamer running** under identical idle conditions (apps closed, system CPU `< 5%`, `>= 5 minutes` after boot) and compare PowerTamer's per-process metrics and system-wide delta against that baseline.
  - **Explicit CPU normalization:** Report cumulative CPU time (`GetProcessTimes` delta) normalized explicitly in **both** units so results are unambiguous across core counts:
    - Single-logical-processor share: $\frac{\Delta t_{\text{user}} + \Delta t_{\text{kernel}}}{\Delta t_{\text{wall}}} \times 100\%$
    - Total system CPU capacity share: $\frac{\Delta t_{\text{user}} + \Delta t_{\text{kernel}}}{\Delta t_{\text{wall}} \times N_{\text{logical}}} \times 100\%$
  - **Two-tier cadence:**

| Phase | Cadence & Tools | Metrics Captured & Interpretation Guardrails |
| --- | --- | --- |
| **Short functional check** | 60 s `powercfg /energy` + 5 min `wpr -start power -filemode` + `wpr -start gpu -filemode` + Win32 snapshots (T+0, T+5 min) | `GetProcessTimes` and `QueryProcessCycleTime` (both CPU normalizations); WPA `CPU Usage (Precise)` `Count` (scheduling), `PrevCState != 0` (post-idle switch-ins, not all HW wakeups), `NewThreadStack` (incoming stack), plus `ReadyThreadStack` and `ReadyingProcess` (causal attribution); `DPC CPU Usage`; `Dxgkrnl` VSync waits; `powercfg /energy` timer requests; `PrivateUsage` vs. `PrivateWorkingSetSize`; `GetProcessHandleCount`; `GetGuiResources` (`GDI`/`USER` current + peak); `GetProcessIoCounters` (general process I/O) plus WPA `Disk Usage` (disk-specific I/O); `powercfg /requests`. |
| **Steady-state soak** | 2–8 hr idle soak + repeated monitor-off/on cycles + overnight Modern Standby (`powercfg /sleepstudy /duration 3` and `wpr -start Power` for `>= 1 hr`) | Regression slope of `PrivateUsage`, `Handle Count`, `GR_GDIOBJECTS`, and `GR_USEROBJECTS` (a flat slope demonstrates no detected sustained growth over the observed workload and duration, **not** universal proof of leak absence); ETW disk-write periodicity (`Disk Usage`); Modern Standby `DRIPS %`, `PDC Resiliency Activity`, and presence/absence of PowerTamer in SleepStudy Top Offenders. |

**Label:**

- `timeBeginPeriod` (pre-2004, 2004+ non-calling caveat, Win11 occlusion), `SetProcessInformation` (`PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION`), `powercfg /sleepstudy /duration` up to 28 days, `PROCESS_MEMORY_COUNTERS_EX2`, `GetProcessTimes`, `QueryProcessCycleTime`, `GetProcessHandleCount`, `GetProcessIoCounters` / `IO_COUNTERS`, and `GetGuiResources`: **DOCUMENTED CONTRACT**.
- WPA `CPU Usage (Precise)` context switches vs. `PrevCState != 0`, `NewThreadStack` vs. `ReadyThreadStack` / `ReadyingProcess`, `CPU Idle States`, `DRIPS`, `WPR` power/GPU capture workflows, `powercfg /energy` & `SleepStudy` color thresholds, and ADK Idle Energy Efficiency Assessment guidelines (including its 20% 1 ms battery figure): **DOCUMENTED IMPLEMENTATION**.

**Sources:**

- [timeBeginPeriod — Win10 2004 & Win11 Timer Resolution Rules](https://learn.microsoft.com/en-us/windows/win32/api/timeapi/nf-timeapi-timebeginperiod)
- [SetProcessInformation — `PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION`](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-setprocessinformation)
- [WPA CPU Analysis — CPU Idle States, Context Switches, `PrevCState`, `NewThreadStack`, `ReadyThreadStack`, `ReadyingProcess`](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/cpu-analysis)
- [App Power Performance — WPR/WPA Background Power & GPU VSync Capture](https://learn.microsoft.com/en-us/windows/apps/develop/performance/power)
- [WPR Command-Line Options — `-start`, `-filemode`, `-stop`](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/wpr-command-line-options)
- [Using WPA to Analyze Modern Standby Issues — SleepStudy-to-WPA Mapping](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/using-windows-performance-analyzer-to-analyze-modern-standby-issues)
- [Results for the Idle Energy Efficiency Assessment — ADK Criteria & Thresholds](https://learn.microsoft.com/en-us/windows-hardware/test/assessments/results-for-the-idle-energy-efficiency-assessment)
- [Modern Standby SleepStudy — Up to 28 Days Duration, DRIPS & Top Offender Bands](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/modern-standby-sleepstudy)
- [Powercfg Command-Line Options — `/energy`, `/sleepstudy`, `/systempowerreport`](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/powercfg-command-line-options)
- [PROCESS_MEMORY_COUNTERS_EX2 — `PrivateUsage` vs. `PrivateWorkingSetSize`](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2)
- [Memory Performance Information — Process Memory Counters](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/legacy/aa965225(v=vs.85))
- [GetGuiResources — `GR_GDIOBJECTS`, `GR_USEROBJECTS`, `_PEAK`](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getguiresources)
- [GetProcessTimes](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes), [GetProcessHandleCount](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesshandlecount), [GetProcessIoCounters](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getprocessiocounters), and [IO_COUNTERS](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-io_counters)

**Experiment if needed:**
**Tier 1 Priority (Campaign 2, Experiment #6 in Part III).** Execute the baseline-subtracted short functional check and steady-state soak on PowerTamer once core loops are implemented.

## Part II: Architectural Reference Notes for PowerTamer

These notes summarize platform realities and proportional engineering trade-offs derived from the research above, with unresolved behaviors explicitly routed to the experimental campaigns in Part III. Because PowerTamer is a small, low-overhead, non-elevated Windows 11 utility, design choices should stay anchored on the overwhelmingly typical desktop scenario (a monitor intentionally powered off by PowerTamer remains attached to the same physical port on the same GPU until recovery) rather than adding premature abstractions for rare or fundamentally indistinguishable edge cases.

### 1. Documented Platform Constraints (Non-Negotiable OS Realities)

- **Volatile adapter LUIDs:** Adapter LUIDs change across reboots, driver upgrades, and disable/enable resets—including mid-boot. Never persist raw LUIDs.
- **Desktop `HMONITOR` requirement for new `dxva2` handles and possible async destruction:** `GetPhysicalMonitorsFromHMONITOR` requires an active desktop `HMONITOR`, and `0xC026258D` (`ERROR_GRAPHICS_MONITOR_NO_LONGER_EXISTS`) documents that the OS can asynchronously destroy a physical monitor handle when OS state changes (typically on monitor PDO removal/stop or a `WM_DISPLAYCHANGE` mode change, without establishing that every `WM_DISPLAYCHANGE` invalidates every handle). Kernel WDDM I2C lists `STATUS_GRAPHICS_MONITOR_NOT_CONNECTED` as a possible error when no monitor is connected to `VidPnTargetId`.
- **DDC/CI capability-string kernel BSOD hazard:** Reading malformed DDC/CI capability strings (`CapabilitiesRequestAndCapabilitiesReply`) can trigger a Windows kernel BSOD. User-mode process isolation, exception handling, worker-thread timeouts, and Rust panic recovery cannot contain a kernel bugcheck.
- **`PowerRequestDisplayRequired` requires `PowerRequestSystemRequired` to block sleep:** Keeping both display and system awake requires taking both request types; on Modern Standby DC, `SystemRequired` and `ExecutionRequired` terminate 5 minutes after the sleep timeout expires, and all non-AwayMode requests terminate on user-initiated sleep.
- **Modern Standby DAM freezes desktop apps:** Win32 desktop processes do not execute after the DAM phase completes.
- **Non-elevated logon tasks must scope `LogonTrigger.UserId`:** `[MS-TSCH]` mandates `E_ACCESSDENIED` for non-admin callers unless `LogonTrigger.UserId` matches the caller, alongside `TASK_LOGON_INTERACTIVE_TOKEN` and `TASK_RUNLEVEL_LUA`.
- **Tray icon ownership and version-4 rules:** Call `NIM_SETVERSION` after every `NIM_ADD`, set `NIF_SHOWTIP` to preserve tooltips under `NOTIFYICON_VERSION_4`, call `DestroyIcon` only on caller-owned non-shared handles, and avoid `NIF_GUID` on unsigned movable binaries.

### 2. Core Design Recommendations (Proportional to a Small Resident Utility)

- **Anchor monitor identity on operational continuity + layered contextual evidence:** Track `(Adapter Device Instance ID / interface path, targetInfo.id)` as the primary logical port anchor, supplement with contextual EDID metadata (manufacturer, product, non-placeholder ASCII/binary serial while recognizing unit collisions and port-dependent EDIDs), treat monitor Device Instance IDs as opaque, treat missing fields during standby as neutral, act on *positive contradictory evidence*, and avoid assuming that absence of contradiction proves identical physical unit identity.
- **Respect system sleep by default:** Do not hold `PowerRequestSystemRequired` merely to keep PowerTamer alive across screen-off. Accept DAM suspension during Modern Standby and reconcile state cleanly upon resume. Acquire power requests only for explicit user keep-awake intent or short, bounded operations—tracking user intent separately from active OS-policy enforcement.
- **Prioritize validating `PowerRequestDisplayRequired` as the primary native display wake candidate:** Test `PowerRequestDisplayRequired` alone and paired with `PowerRequestSystemRequired` ahead of `SendInput` (Campaign 1, Experiment #1). Never broadcast `WM_SYSCOMMAND` / `SC_MONITORPOWER` to `HWND_BROADCAST`.
- **Avoid unnecessary DDC/CI capability-string queries, prefer `0xD6 = 0x04` over `0x05`, and do not poll sleeping monitors:** Omit `CapabilitiesRequestAndCapabilitiesReply` unless genuinely needed (referencing PowerToys' pre-probe marker and post-crash exclusion only if such probing is ever introduced, while recognizing it does not prevent the first BSOD). Use `0x04` as the default DDC/CI standby candidate (documenting that per-monitor wakeability varies by firmware), treat `0xD6` reads as non-authoritative, and avoid periodic DDC polling while monitors are asleep.
- **Use Task Scheduler 2.0 COM with explicit scoping and idempotent reconciliation:** Scope both `Principal.UserId` and `LogonTrigger.UserId` to the current user with `TASK_LOGON_INTERACTIVE_TOKEN`, `TASK_RUNLEVEL_LUA`, and `TASK_CREATE_OR_UPDATE`; validate read-back by resolved SID rather than raw username string; and reconcile actual task state after any timeout or error rather than assuming atomicity or cancellation. Handle `E_ACCESSDENIED` gracefully on policy-restricted enterprise PCs.
- **Keep tray icon handling non-elevated, DPI-aware, and steady-state allocation-free:** Stay non-elevated (no UIPI filter complexity), reload cached caller-owned `HICON`s via `GetSystemMetricsForDpi` / `LoadIconMetric` on `TaskbarCreated` and `WM_DPICHANGED`, destroy only caller-owned `HICON`s on replacement/exit, map `NIN_SELECT` (avoiding `WM_LBUTTONUP` double-fire), and use event-driven waits with zero sub-300 ms timers and zero `timeBeginPeriod` calls.
- **Subscribe to `GUID_SESSION_DISPLAY_STATUS` without hardcoding OS delays:** React dynamically to session display transitions without hardcoding 10 s dim, 5 s grace, or configurable 60 s `VIDEOCONLOCK` defaults, and do not assume session display state proves per-monitor DDC/CI execution.

### 3. Optional / Conditional Improvements (Only If Validated or Needed)

- **`Windows.Devices.Display.DisplayMonitor` (`GetDescriptor`):** Available since Win10 1803 without specialized-display restrictions; clean optional way to fetch raw EDID and DisplayID blocks if Win32 PnP registry reads prove insufficient.
- **`Windows.Devices.Display.Core` (`DisplayManager` / `StableMonitorId`):** Keep strictly optional (never a mandatory dependency) until Campaign 3 Experiment #7 validates non-elevated unpackaged access on Windows 11 Home/Pro and checks `StableMonitorId` behavior across identical-monitor connect/disconnect.
- **Simple localized `REASON_CONTEXT` string:** A localized `POWER_REQUEST_CONTEXT_SIMPLE_STRING` is completely sufficient; `POWER_REQUEST_CONTEXT_DETAILED_STRING` with `STRINGTABLE` resources is optional and deferred.
- **Startup-folder / `HKCU\...\Run` autostart fallback:** Optional fallback only if corporate policy blocks standard-user Task Scheduler registration (`E_ACCESSDENIED`).

### 4. Unsupported or Fundamentally Limited Possibilities

- **Waking a DisplayPort monitor whose sink has powered down its AUX/I2C responder after HPD drop:** No software API (Win32, WDDM, or vendor SDK) can wake a monitor over DDC/CI if the monitor's hardware has powered down its AUX receiver; physical button press, input switch, or video-link re-assertion is required.
- **Proprietary GPU I2C/AUX SDKs (NVAPI, ADL, IGCL) for inactive/HPD-low ports:** Strictly exploratory—undocumented for HPD-dropped targets, vendor-fragmented, and out of scope for PowerTamer's core architecture unless an explicit need and positive test justify the maintenance cost.
- **Injecting input onto the Winlogon lock/sign-in screen from a non-elevated desktop app:** Not supported by Microsoft (`ERROR_ACCESS_DENIED` / UIPI boundary).
- **Running Win32 wake logic while suspended by Modern Standby DAM:** Unsupported by design once DAM completes.
- **Disambiguating two physically identical monitors with blank/duplicate EDIDs after swapping ports or behind dynamic hubs/emulators:** Fundamentally indistinguishable through available OS information; document this limit rather than implying additional identity fields solve it.

## Part III: Consolidated Experimental Backlog (Grouped Into Practical Campaigns)

All fourteen unresolved experimental questions are retained with their original priority tiers (**Tier 1** = settles core design; **Tier 2** = validates optional features & edge topologies; **Tier 3** = deferred unless a concrete engineering need emerges) and grouped into three practical execution campaigns plus the deferred backlog. Already-documented contracts (`AdapterRelativeId` = CCD target ID, SetupAPI device path cross-start reuse, `VIDEOCONLOCK` configuration) are not repeated as standalone experiments.

### Campaign 1: Monitor Lifecycle and Recovery (All Tier 1 — Core Architecture)

1. **[Tier 1] Native Display Wake via `PowerRequestDisplayRequired` (Q10):** On AC-powered Windows 11, wait for `GUID_SESSION_DISPLAY_STATUS == PowerMonitorOff` (testing both unlocked and `Win+L` locked sessions), then run isolated trials: (a) `PowerSetRequest(PowerRequestDisplayRequired)` **alone** (whenever platform allows before sleep timeout/DAM, to isolate its independent contribution), (b) `PowerSetRequest(PowerRequestDisplayRequired)` **paired with `PowerRequestSystemRequired`**, (c) `SetThreadExecutionState(ES_DISPLAY_REQUIRED)`, (d) `SendMessage(own_hidden_hwnd, WM_SYSCOMMAND, SC_MONITORPOWER, -1)`, and (e) `SendInput` 1-px mouse move/return. Log return values, `GetLastError()`, `GUID_SESSION_DISPLAY_STATUS`, and panel illumination.
2. **[Tier 1] CCD, `DisplayMonitor`, WMI, and PnP Visibility After DisplayPort HPD Loss (Q3 & Q6):** With zero DDC polling, log every 5 seconds across active -> idle -> DP deep sleep (HPD drop) -> wake: `QueryDisplayConfig(QDC_ALL_PATHS)` (`targetInfo.id`, `targetAvailable`, `statusFlags`, `DISPLAYCONFIG_PATH_ACTIVE`), `DisplayConfigGetDeviceInfo(GET_TARGET_NAME)` (`flags`, `monitorDevicePath`, `monitorFriendlyDeviceName`), `CM_Locate_DevNode` (`NORMAL` vs. `PHANTOM`) + `DEVPKEY_Device_IsPresent`, `WmiMonitorID`, and `DisplayMonitor::FromInterfaceIdAsync` on the prior interface path.
3. **[Tier 1] Cached vs. Fresh `PHYSICAL_MONITOR` Handle Survival and `dxva2` `GetLastError()` Mapping (Q7):** Hold a pre-acquired `PHYSICAL_MONITOR` handle alongside a fresh `GetPhysicalMonitorsFromHMONITOR` attempt, calling read-only `GetVCPFeatureAndVCPFeatureReply(hMon, 0xDF)` and logging `BOOL` + exact hex `GetLastError()` across: (a) resolution/refresh change (same monitor and second monitor), (b) desktop detachment (cable attached), (c) OS DPMS standby without HPD drop, (d) DisplayPort deep-sleep HPD drop, and (e) system sleep/resume and reconnect.
4. **[Tier 1] VCP `0xD6 = 0x04` Recoverability and DDC Polling Interference (Q8):** Execute a controlled three-arm trial with timestamped HPD, CCD visibility, `GUID_SESSION_DISPLAY_STATUS`, and visual panel LED/backlight logs: (a) **No-polling control**, (b) **Periodic `0xD6` polling** (every 5 s), and (c) **Single delayed `0xD6` read** (T+30 s and T+120 s). Test `SetVCPFeature(0xD6, 0x04)` and subsequent wake (`0xD6 = 0x01` and OS wake) **only** with physical power-button access and explicit tester authorization; do not test `0x05` without explicit destructive-recovery opt-in.
5. **[Tier 1] Target Identity Continuity Through Nominal Power-Off / Recovery & Reboot (Q1, Q2, Q4):** Log `(adapterDevicePath, DEVPKEY_Device_InstanceId, targetInfo.id, monitorDevicePath, opaque Monitor Device Instance ID)` before power-off, during deep sleep, after wake on the same port, after reboot, and passively across a routine GPU driver update.

### Campaign 2: Resident-Process Performance and Tray Stability (Tier 1 & Tier 2)

1. **[Tier 1] Baseline-Subtracted Idle Resource and Energy Measurement (Q15):** Run the two-tier protocol against a matched no-PowerTamer baseline: short functional check (60 s `powercfg /energy` + 5 min `wpr -start power -filemode` + `wpr -start gpu -filemode`, checking `CPU Usage (Precise)` `Count`, `PrevCState != 0`, `NewThreadStack`, `ReadyThreadStack`, `ReadyingProcess`, `DPC CPU Usage`, ETW `Disk Usage`, plus Win32 memory/handle/GDI/USER/process-I/O deltas with both CPU normalizations) followed by a multi-hour soak and overnight Modern Standby `powercfg /sleepstudy`.
2. **[Tier 2] Tray Icon Multi-Monitor DPI Scaling & Baseline-Controlled Handle Soak (Q14):** Measure a 5-minute no-update baseline of `explorer.exe` and client process GDI/USER/kernel handle variation, verify no detected sustained client growth over 1,000 `NIM_MODIFY` updates (cached `HICON` reuse vs. per-update create+`DestroyIcon`), and check icon/popup sizing when changing DPI on primary vs. secondary monitors.

### Campaign 3: Windows Platform Compatibility and Edge Topologies (All Tier 2)

1. **[Tier 2] Unpackaged Non-Elevated `Windows.Devices.Display.Core` on Windows 11 Home & Pro (Q5):** Test `DisplayManager::Create(None)`, `GetCurrentTargets()`, and `TryReadCurrentStateForAllTargets()` for HRESULTs, inactive-connected vs. unconnected target visibility, and (if an identical monitor pair is available) `StableMonitorId` mutation/reversion across connecting and disconnecting the second unit.
2. **[Tier 2] Modern Standby `SystemRequired` vs. `ExecutionRequired` and Resume Reconciliation (Q10 & Q11):** On a Modern Standby laptop (AC vs. DC), observe `powercfg /requests`, DAM suspension timing, DC termination 5 minutes after sleep timeout expiration, and clean state reconciliation on `PBT_APMRESUMEAUTOMATIC` / `PBT_APMRESUMESUSPEND`.
3. **[Tier 2] Task Scheduler COM Non-Elevated Registration, SID Read-Back, and Proxy Cancel Check (Q12 & Q13):** Inspect `<Principal><UserId>` in saved task XML via `Schedule.Service` COM, verify non-elevated `LogonTrigger.UserId` scoping on target builds, and optionally probe `CoEnableCallCancellation` + `CoCancelCall` against `RegisterTaskDefinition(..., TASK_VALIDATE_ONLY)` (noting this tests proxy cancel-object exposure only, not live write cancellation or rollback).
4. **[Tier 2] Complex Display Topologies (Q1 & Q6):** Repeat Experiment #5 behind an MST hub/USB4 dock, KVM switch, or EDID emulator if PowerTamer explicitly targets those setups.

### Deferred Backlog (All Tier 3 — Defer Unless Concrete Engineering Need Emerges)

1. **[Tier 3] Undocumented Monitor `UID` Suffix Derivation (Q4):** Defer; treat Monitor Device Instance IDs as opaque.
2. **[Tier 3] `REASON_CONTEXT` Mutable-Buffer Overwrite & `STRINGTABLE` `%1` Verification (Q11):** Defer; use a static/owned localized `POWER_REQUEST_CONTEXT_SIMPLE_STRING`. If ever tested, mutate a validly allocated buffer in place (never read freed memory).
3. **[Tier 3] Proprietary Vendor I2C/AUX SDKs on Inactive/HPD-Low Targets (Q7):** Strictly exploratory (NVAPI `NvAPI_I2CRead`, AMD ADL `ADL2_Display_WriteAndReadI2C`, Intel IGCL `ctlI2CAccess`).

## Part IV: Point-by-Point Response to Second-Round Peer Review & Source Disclosure

| Review Item | Disposition | Justification & Supporting Sources |
| --- | --- | --- |
| **1. Native display wake: omission vs. contradiction** | **ACCEPTED** | Re-checked verbatim [ntpoapi.h (2018)](https://github.com/MicrosoftDocs/windows-driver-docs-ddi/blob/staging/wdk-ddi-src/content/ntpoapi/ne-ntpoapi-_power_request_type.md), [wdm.h (2023)](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/ne-wdm-_power_request_type), and [PowerSetRequest (2022)](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powersetrequest). Neither `wdm.h` nor `PowerSetRequest` explicitly denies waking an off display; calling it an "explicit contradiction" or claiming Microsoft "explicitly deleted" the behavior overclaimed intent without revision history. Adopted the recommended framing (explicitly documented in `ntpoapi.h`, omitted in newer parallel references, Win11 behavior to be validated) and split Experiment #1 to test `PowerRequestDisplayRequired` alone separately from `PowerRequestDisplayRequired` + `PowerRequestSystemRequired`. |
| **2. Harmonize executive synthesis & constraints with technical sections** | **ACCEPTED** | Re-checked [DxgkDdiI2CTransmitDataToDisplay](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/dispmprt/nc-dispmprt-dxgkddi_i2c_transmit_data_to_display) (`STATUS_GRAPHICS_MONITOR_NOT_CONNECTED` is listed as a *possible* error code) and [com-error-codes-5.md](https://github.com/MicrosoftDocs/win32/blob/docs/desktop-src/com/com-error-codes-5.md) (`0xC026258D` *typically* occurs on PDO remove/stop or `WM_DISPLAYCHANGE`, not guaranteeing every `WM_DISPLAYCHANGE` destroys every handle). Harmonized the Executive Synthesis, Section A3, Section B7, and Part II constraints to reflect virtual persistence, asynchronous teardown, and unresolved cached-handle survival. |
| **3. Correct source attribution: `ddcutil` issue #153** | **ACCEPTED** | Targeted indexed excerpts of [ddcutil #153](https://github.com/rockowitz/ddcutil/issues/153) directly corroborate the reviewer's full-page verification: the Xiaomi G Pro 27i lost OSD (suspected Twinkle Tray VCP `0xD6` trigger; recovered via `ddcutil setvcp 04 1`) and the `0xC026258B` invalid DDC/CI checksum replies (side effect of a separate vendor-specific read `7B 99 22`; cleared by power-cycling) are two distinct observations. Corrected Section B8 and updated the Source Disclosure. |
| **4. Qualify EDID serial validation** | **ACCEPTED** | Updated Section A6, Diagram A, and Part II to state that rejecting `0x00000000` and `0x01010101` is only a heuristic that does not prove uniqueness or genuineness of remaining serials; kept unit collisions and port-dependent EDIDs explicit; and stated both epistemic rules: missing evidence is not contradictory, and absence of contradictory evidence does not prove physical monitor identity. |
| **5. Refine performance measurement methodology** | **ACCEPTED** | Verified all five refinements directly against [WPA CPU Analysis](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/cpu-analysis) (`PrevCState != 0` shows post-idle switch-ins rather than all hardware wakeups; `NewThreadStack` is the incoming stack while `ReadyThreadStack` and `ReadyingProcess` identify what readied a waiting thread), [IO_COUNTERS](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-io_counters) (overall process I/O accounting, not exclusively physical disk I/O), and [timeBeginPeriod](https://learn.microsoft.com/en-us/windows/win32/api/timeapi/nf-timeapi-timebeginperiod) (non-calling processes are *not guaranteed higher resolution than default*, not guaranteed *exactly* default); also qualified flat regression slopes as no detected sustained growth over the observed run rather than universal proof of leak absence. |
| **6. DDC/CI capability-string BSOD mitigation** | **ACCEPTED** | Clarified in Section B7 and Part II that user-mode process isolation, SEH, worker-thread timeouts, and Rust panic recovery cannot contain a Windows kernel BSOD; recommended avoiding unnecessary capability-string queries altogether; distinguished pre-probe safeguards and post-crash exclusion from crash prevention; and positioned [PowerToys Power Display](https://learn.microsoft.com/en-us/windows/powertoys/power-display) as an implementation reference rather than a mandatory requirement. |
| **7. Preserve architectural proportionality & campaign grouping** | **ACCEPTED** | Framed Revision 2.1 explicitly as an independently reviewed research reference with open experimental questions (not a rigid implementation specification) and grouped all 14 experimental questions (preserving Tiers 1–3) into the three practical execution campaigns plus the deferred Tier 3 backlog in Part III. |
| **8. Preserve & correct three diagrams as native GitHub-compatible Mermaid** | **ACCEPTED** | Removed all external/interactive chart placeholders and embedded three native GitHub-compatible `mermaid` fenced code blocks directly in Sections A, C, and G, avoiding hardcoded theme colors/CSS/JS, matching all Revision 2.1 text and thresholds 1:1, avoiding unconditional causal chains in Diagram A, separating all six power/wake layers in Diagram C, and separating the five measurement categories in Diagram G. |
| **9. Source integrity and Markdown portability** | **ACCEPTED** | Replaced every abbreviated URL fragment with complete clickable Markdown links adjacent to claims, eliminated raw ` |

### Updated Source-Accessibility & Verification Disclosure

- **Verified in full (authoritative & primary third-party sources):** All cited Microsoft Learn Win32, WinRT, WDK, and OpenSpecs pages (including `MicrosoftDocs/winrt-api`, `MicrosoftDocs/sdk-api`, `MicrosoftDocs/win32/com-error-codes-5.md`, `MicrosoftDocs/windows-driver-docs-ddi/ntpoapi`, and `PowerToys Power Display`), `VESA-EEDID-A1.pdf` and `VESA-EEDID-A2.pdf`, `Elo_APP_Notes.pdf`, `KDE Bug 518847`, `hevengo/displayplacer-layout-manager`, OpenJDK `awt_TrayIcon.cpp`, `O-view` ADR-0005, `TaskHound Part 3`, and `Stack Overflow #45255294`.
- **Available via indexed search excerpts (live fetch not directly performed or returned inaccessible):**
  - **Live fetch inaccessible (retained only where explicitly labeled as indexed excerpts):** `https://github.com/waydabber/BetterDisplay/issues/4680`, `https://github.com/xanderfrangos/twinkle-tray/issues/1213`, `https://github.com/ROCm/legacy-rocm-build/issues/6675`, `https://github.com/acidstout/screensaver-control`, and `https://blog.dummzeuch.de/2019/05/22/blocking-the-windows-screen-saver-in-delphi/`.
  - **`https://github.com/rockowitz/ddcutil/issues/153`:** Live fetch remained inaccessible to automated retrieval, while multiple targeted indexed excerpts ([ddcutil #153](https://github.com/rockowitz/ddcutil/issues/153)) directly corroborated the second-round peer reviewer's full-page verification separating the Xiaomi G Pro 27i OSD malfunction (suspected `0xD6` trigger) from the `0xC026258B` checksum errors (triggered by vendor-specific read `7B 99 22`).
  - **Other third-party GitHub issues cited from indexed excerpts:** `domenic/display-blackout`, `inakizamores/vantagedisplaymanager`, `zbynekdrlik/songplayer#259`, `kpsam2000Intel/GetEDID`, `waydabber/BetterDisplay#5929`, `osquery#8106`, `rockowitz/ddcutil` (`#11`, `#36`, `#169`, `#174`, `#356`, `#383`, `#389`, `#431`, `#433`, `#451`, `#617`), `glpi-project/glpi-agent` (`#94`, `#651`), `emoacht/Monitorian` (`#8`, `#270`, `#678`), `xanderfrangos/twinkle-tray` (`#1001`, `#1021`, `#1271`), `NVIDIA/open-gpu-kernel-modules#1371`, `kunchenguid/no-mistakes#1192`, `headroomlabs-ai/headroom#3418`, and `nowrap/rate-tray`.
- **Withdrawn or replaced during verification:** `powertoys.atomgit.com` (inaccessible mirror; replaced with official Microsoft Learn [PowerToys Power Display](https://learn.microsoft.com/en-us/windows/powertoys/power-display)); `LordOS/CHANGELOG.md` (fetched in full, Samsung S27F350 entry absent; withdrawn); Raspberry Pi forum `t=363392` (fetched in full, 5-second wake followed `kmsblank` loop rather than `ddcutil getvcp d6`; excluded).

## Part V: Revision 2 -> Revision 2.1 Changelog

- **Framing & Proportionality:** Explicitly framed the document as an independently peer-reviewed research reference with open experimental questions (rather than an implementation specification).
- **Executive Synthesis & Part II Constraints:** Harmonized HPD-loss, `HMONITOR`, `STATUS_GRAPHICS_MONITOR_NOT_CONNECTED` (possible WDDM I2C return code), and `0xC026258D` (typical causes of async handle destruction, not universal across every `WM_DISPLAYCHANGE`) with the qualified analyses in Sections A3 and B7.
- **Section A6 (EDID Identity):** Qualified non-placeholder serial filtering (`0x00000000` / `0x01010101`) as a contextual heuristic that does not prove uniqueness or genuineness, and stated explicitly that absence of contradictory evidence does not prove identical physical monitor identity.
- **Section B7 (DDC/CI BSOD Hazard):** Clarified that user-mode isolation, exception handling, worker-thread timeouts, and Rust panic recovery cannot contain a kernel BSOD; emphasized avoiding unnecessary capability-string queries; distinguished pre-probe safeguards and post-crash exclusion from crash prevention; and positioned PowerToys' mechanism as an optional reference rather than a requirement.
- **Section B8 (`ddcutil` #153):** Corrected causal attribution to separate the Xiaomi G Pro 27i OSD malfunction (suspected `0xD6` trigger; recovered via `ddcutil setvcp 04 1`) from the `0xC026258B` checksum errors (caused by a separate vendor-specific read `7B 99 22`), and updated the Source Disclosure.
- **Section C10 & Experiment #1 (Native Display Wake):** Replaced "explicit contradiction" / "explicitly deleted" wording with accurate omission framing (`ntpoapi.h` 2018 documents display wake; newer `wdm.h` 2023 and `PowerSetRequest` 2022 omit it without explicit denial; Win11 behavior to be validated), and split Experiment #1 to test `PowerRequestDisplayRequired` alone separately from `PowerRequestDisplayRequired` + `PowerRequestSystemRequired`.
- **Section G15 (Measurement Methodology):** Added all five refinements—`PrevCState != 0` vs. all hardware wakeups, `NewThreadStack` vs. `ReadyThreadStack`/`ReadyingProcess`, `GetProcessIoCounters` (all process I/O) vs. ETW disk analysis, flat soak slopes not proving universal leak absence, and exact Win10 2004 `timeBeginPeriod` wording—and synchronized every ADK/SleepStudy threshold verbatim between text and Diagram G.
- **Diagrams (Sections A, C, G):** Replaced external/interactive visual widgets with three native, GitHub-compatible embedded `mermaid` fenced code blocks (light/dark theme safe, matching all Revision 2.1 text and evidence classifications, with captions and legends).
- **Part III (Experimental Backlog):** Retained all 14 questions and Tiers 1–3 while organizing execution into three practical campaigns (Monitor Lifecycle & Recovery, Resident-Process Performance & Tray Stability, Windows Platform Compatibility & Edge Topologies) plus the Deferred Tier 3 Backlog.
- **Markdown Portability & Source Integrity:** Expanded every abbreviated URL fragment into complete clickable URLs adjacent to claims, eliminated broken `||` / unescaped pipe formatting artifacts (especially in Section F14 and tables), and verified clean Markdown tables and formulas throughout.
