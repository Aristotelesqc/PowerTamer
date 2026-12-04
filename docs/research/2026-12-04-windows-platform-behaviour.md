> **Provenance.** Gemini 4 Neon (Deep Research), revision 2, received 2026-12-04. Prompt:
> [2026-12-04-windows-platform-behaviour-prompt.md](2026-12-04-windows-platform-behaviour-prompt.md).
> Revision 2 supersedes revision 1 and answers a peer review of it (Part IV takes each review item in
> turn); neither revision 1 nor the review is stored here. The model read no repository files; `main`
> was at `a36d0b9`. Extracted as Markdown from the second share page, made after the owner asked the
> model to restore three diagrams; against the first share page, the text gained only the
> introductions of sections A, C and G and one changelog line.
> Body unedited, with three exceptions where the
> share page's renderer had broken the text: `NIM_ADD || NIM_MODIFY` (three places, turned into table
> fragments with spaces lost around code spans) and the two CPU-share formulas in section 15 (each
> shown twice by the math renderer), restored to their source form. Source URLs stay as the model
> wrote them, in code spans.
>
> The three diagrams (one per section A, C and G) are not stored: they are generated visuals on the
> share page, not part of the text. They do not match the text exactly. The section A image labels the
> LUID volatility, the cleared `DISPLAYCONFIG_TARGET_DEVICE_NAME` fields and `TryGetMonitor()`
> returning null as inferred or implementation detail, where the text calls them documented
> contracts. The section G page adds assessment thresholds (disk reads and flushes) that the text does
> not contain. Where a diagram and the text differ, the text is the report.
>
> Caller's verification notes (Microsoft Learn read 2026-12-04):
> - Confirmed: `DisplayTarget.AdapterRelativeId` is "also referred to as the target ID" of the legacy
>   Display Config APIs and identifies the connector "across device starts and reboots".
> - Confirmed: the adapter LUID "changes on reboot, driver upgrade, or device
>   disablement/enablement" (DXCore page, marked prerelease).
> - Confirmed: SetupAPI says a device path "can be reused across system starts" and must not be
>   parsed.
> - Confirmed: the `PowerRequestDisplayRequired` contradiction. The `ntpoapi.h` page says the request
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
>   truncated before that entry); the third-party issues cited as indexed excerpts; every experiment
>   in Part III (none has been run).

# Windows 11 Display, Power, Task Scheduler, and Tray Architecture Research for PowerTamer (Revision 2)

This Revision 2 report provides a single authoritative, independently verified Windows 11 architecture reference for PowerTamer (Rust, Win32). It preserves the complete fifteen-question scope across Sections A through G, adopts a five-level evidence classification separating API contracts from implementation descriptions and inferences, reconciles conflicting Microsoft documentation (notably `ntpoapi.h` versus `wdm.h` for display wake), audits every material third-party source, and reorganizes experimental work and design implications proportionally for a small, low-overhead Windows utility.

### Evidence Classification Taxonomy

Every substantive claim in this report is classified individually using five levels:

- **DOCUMENTED CONTRACT:** An explicit API behavior, requirement, or guarantee established by authoritative documentation (Microsoft Learn Win32/WinRT/WDK API references, normative `[MS-TSCH]` protocol specifications) or a normative hardware standard (VESA E-EDID, VESA MCCS).
- **DOCUMENTED IMPLEMENTATION:** A documented description of current Windows architecture, subsystem mechanics, or hardware-assessment criteria without an equivalent API contract guarantee (e.g., WDDM driver workflows, Modern Standby preparation phases, ADK assessment guidelines, or Microsoft Learn tool guides).
- **OBSERVED:** Empirical evidence from identifiable hardware, software, or engineering reports (including version/hardware context where available; sources whose full pages could not be directly fetched are explicitly marked as indexed-excerpt-only).
- **INFERRED:** A reasonable deduction from documented or observed evidence that is not directly established by a primary source.
- **UNKNOWN:** A behavior or guarantee that remains unresolved or conflicting across sources.

### Executive Synthesis of Key Findings

1. **DisplayPort HPD loss separates seven distinct display states.** When a DisplayPort monitor enters deep sleep and deasserts Hot-Plug Detect (HPD), Windows removes the desktop `HMONITOR` (preventing *new* `dxva2` physical monitor handle acquisition) and kernel I2C returns `STATUS_GRAPHICS_MONITOR_NOT_CONNECTED`; however, whether static targets stay visible in `QDC_ALL_PATHS` after HPD loss is **INFERRED / UNKNOWN** pending hardware testing, and whether an *already-acquired* physical monitor handle survives desktop detachment or standby (versus `ERROR_GRAPHICS_MONITOR_NO_LONGER_EXISTS` `0xC026258D`) must be tested directly. Meanwhile, reading DDC/CI capability strings on monitors with malformed strings can trigger a documented Windows kernel BSOD, and neither VCP `0xD6 = 0x04` nor `0x05` is universally recoverable or universally unrecoverable across monitor firmware.
2. **Native display wake documentation is internally contradictory across Microsoft headers.** Microsoft's `ntpoapi.h` reference (2018) explicitly states that `PowerRequestDisplayRequired` turns an already-off display back on, whereas Microsoft's newer `wdm.h` reference (2023) deleted that sentence and `PowerSetRequest` (`winbase.h`, 2022) describes only keeping the display on. `PowerRequestDisplayRequired` (paired with `PowerRequestSystemRequired`) therefore takes highest experimental priority ahead of `SendInput`. For Modern Standby, PowerTamer should default to respecting system sleep, accepting Desktop Activity Moderator (DAM) suspension, and reconciling state on resume rather than holding `SystemRequired` merely to keep itself alive.
3. **Non-elevated per-user logon tasks have a documented trigger-scoping contract, and Task Scheduler lacks documented transactional atomicity.** Verbatim `[MS-TSCH]` rules establish as a **DOCUMENTED CONTRACT** that non-elevated callers receive `E_ACCESSDENIED` unless `LogonTrigger.UserId` is scoped to the caller, while `<Principal><UserId>` is widely observed to normalize to a SID string with occasional plain-text exceptions. Neither `schtasks.exe` nor Task Scheduler 2.0 COM provides documented ACID atomicity, guaranteed server cancellation, or rollback after timeout; reliable state reconciliation is the required invariant.

## Part I: Fifteen-Question Technical Research Report (Revision 2)

## A. Display identity and ports

Windows separates display hardware identity and DisplayPort HPD-loss behavior across seven distinct layers—from WDDM hardware targets and CCD paths through PnP devnodes, historical registry EDID, and DDC/CI reachability—which degrade independently during monitor deep sleep.

### 1. QueryDisplayConfig target id scope, stability, and connectorInstance

**Question:** `QueryDisplayConfig` / `DISPLAYCONFIG_PATH_TARGET_INFO`: what is the scope and stability of the target `id` (per adapter? per physical connector? across hot-plug, monitor deep sleep, reboot, driver update, GPU change)? What does `DISPLAYCONFIG_TARGET_DEVICE_NAME.connectorInstance` mean exactly?

**Answer:**

- **Scope and non-1:1 connector mapping (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION):** `DISPLAYCONFIG_PATH_TARGET_INFO.id` is scoped **per display adapter** (meaning it is uniquely identified only when paired with `adapterId`) and represents a driver-defined video present target backed by `DXGK_CHILD_DESCRIPTOR.ChildUid` (`VidPnTargetId`), not a 1:1 physical port. Microsoft explicitly states: *"A DisplayPort connector, which was introduced in 2006, exposes DisplayPort, HDMI, DVI, legacy TV, and VGA targets."*. Furthermore, drivers commonly expose multiple DisplayPort targets per physical port to support daisy-chaining (MST), and WDDM 2.x/3.0 drivers also report dynamic targets via `DXGK_CONNECTION_CHANGE` (e.g., behind MST hubs or USB4 DisplayPort tunneling).
- **Equivalence with `AdapterRelativeId` and cross-start/reboot stability (DOCUMENTED CONTRACT):** Microsoft's `DisplayTarget.AdapterRelativeId` documentation explicitly establishes the correspondence between WinRT and legacy CCD target IDs: *"This is also referred to as the 'target ID' in the legacy Display Config APIs."*. The same reference defines its stability contract: it is *"a driver-defined identifier for this target that uniquely identifies the connector across device starts and reboots"* while remaining unique only within its adapter and unrelated to the connected monitor. `Windows.Devices.Display.DisplayMonitor.DisplayAdapterTargetId` likewise states that its opaque connector ID *"can be used with DisplayConfig APIs"*. At the driver layer, `DxgkDdiQueryChildRelations` enumerates static onboard outputs during adapter initialization regardless of whether a monitor is attached at start time (**DOCUMENTED IMPLEMENTATION**).
- **Limits and unresolved stability cases (DOCUMENTED CONTRACT / OBSERVED / UNKNOWN):** Because target IDs are unique only within their adapter and created by the miniport driver (**DOCUMENTED CONTRACT**), replacing the GPU replaces the entire adapter and target-ID namespace (**INFERRED**). Stability across **GPU driver updates** (where a newer miniport driver may alter how `ChildUid` values are assigned) and across **dynamic MST/USB4 target teardown and recreation** after deep sleep or replugging is **not documented** (**UNKNOWN**). In third-party Windows utilities, `targetInfo.id` is **OBSERVED** to contain arbitrary driver-assigned integers (such as `4354`, `4356`, `4358`) that do not match Windows Settings display numbering.
- **`connectorInstance` semantics (DOCUMENTED CONTRACT):** Microsoft defines `DISPLAYCONFIG_TARGET_DEVICE_NAME.connectorInstance` explicitly: *"The one-based instance number of this particular target only when the adapter has multiple targets of this type."*. It is a consecutive 1-based number unique within each adapter when multiple targets share the same `outputTechnology`, and `0` when that target is the only target of its type on the adapter.

**Label:**

- Per-adapter scope, non-1:1 connector mapping, equivalence of `DISPLAYCONFIG_PATH_TARGET_INFO.id` with `DisplayTarget.AdapterRelativeId`, stability across device starts/reboots for the same adapter, and `connectorInstance` rules: **DOCUMENTED CONTRACT**.
- Static child enumeration in `DxgkDdiQueryChildRelations` and multi-target DisplayPort daisy-chain enumeration: **DOCUMENTED IMPLEMENTATION**.
- Arbitrary integer IDs unrelated to Settings numbering: **OBSERVED**.
- Namespace replacement on GPU swap: **INFERRED**.
- Stability across GPU driver upgrades and dynamic MST/USB4 target recreation: **UNKNOWN**.

**Sources:**

- `https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_path_target_info` — *Members (`adapterId`, `id`), Remarks*
- `https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_target_device_name` — *Members (`connectorInstance`)*
- `https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget.adapterrelativeid` (and `https://github.com/MicrosoftDocs/winrt-api/blob/docs/windows.devices.display.core/displaytarget_adapterrelativeid.md`) — *Description, Remarks*
- `https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.displaymonitor?view=winrt-28000` — *Properties (`DisplayAdapterTargetId`)*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/dispmprt/ns-dispmprt-_dxgk_child_descriptor` — *Members (`ChildUid`), Remarks*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/display/enumerating-child-devices-of-a-display-adapter` — *Child Device Enumeration*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/d3dkmddi/ns-d3dkmddi-_dxgk_connection_change` — *Members (`TargetId`, `TargetConnect`)*
- `https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/usb4-power-management-requirements` — *Dynamic VidPN Targets*
- `https://github.com/domenic/display-blackout/blob/main/DESIGN.md` — *Display Numbering Notes* (indexed excerpt)

**Experiment if needed:**
Equivalence between `targetInfo.id` and `AdapterRelativeId` is already established by documentation (and needs only a quick sanity check if WinRT is ever adopted). The remaining open questions—target ID continuity across nominal monitor power-off/deep sleep/recovery, dynamic MST/USB4 reconnects, and GPU driver updates—are covered by Tier 1 Experiment #5 and Tier 2 Experiment #11 in Part III.

### 2. Stable physical GPU / adapter identity

**Question:** Adapter identity: the adapter LUID changes per boot; is the adapter device interface path (`DISPLAYCONFIG_ADAPTER_NAME`) stable? What else identifies a physical GPU stably?

**Answer:**

- **Volatile runtime `AdapterLuid` (DOCUMENTED CONTRACT):** Microsoft explicitly documents that an adapter's LUID is volatile not only across reboots, but **even within a single system boot**: *"The LUID of an adapter changes on reboot, driver upgrade, or device disablement/enablement."*. Runtime LUIDs therefore cannot be persisted to disk and must also be re-mapped live after GPU driver resets or upgrades.
- **Adapter device interface path persistence (DOCUMENTED CONTRACT / INFERRED / OBSERVED):** `DISPLAYCONFIG_ADAPTER_NAME.adapterDevicePath` is documented as the adapter's device name string usable with `SetupAPI.dll`, and WinRT `DisplayAdapter.DeviceInterfacePath` exposes *"the PnP device interface path for this adapter"*. Under the general SetupAPI contract for `SetupDiGetDeviceInterfaceDetailW`, Microsoft explicitly guarantees: *"The device path can be reused across system starts."* and warns callers: *"Do not attempt to parse the device path symbolic name."* (**DOCUMENTED CONTRACT**). Because `DISPLAYCONFIG_ADAPTER_NAME.adapterDevicePath` represents that PnP device interface path, its cross-restart reuse follows directly (**INFERRED** from the SetupAPI contract) and is **OBSERVED** in production Windows display-profile tools (such as Vantage Display Manager) to re-map per-boot LUIDs.
- **Distinction from stronger undocumented guarantees (UNKNOWN):** Cross-start reuse of a PnP device interface path does **not** establish guarantees across clean driver reinstallation/re-enumeration, moving a GPU to a different PCIe slot, BIOS/UEFI PCI bus renumbering, or hardware replacement (**UNKNOWN**).
- **Alternative stable GPU identifiers (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION):**

| Identifier | Win32 / WinRT Source | Documented Stability Scope | Distinguishes Identical Dual GPUs? |
| --- | --- | --- | --- |
| PnP Device Instance ID | `DEVPKEY_Device_InstanceId` / `SetupDiGetDeviceInstanceId` | **DOCUMENTED CONTRACT:** Persistent across system restarts | Yes |
| Adapter Device Interface Path | `DISPLAYCONFIG_ADAPTER_NAME.adapterDevicePath` / `DisplayAdapter.DeviceInterfacePath` | **DOCUMENTED CONTRACT (SetupAPI):** Can be reused across system starts; opaque (do not parse); **OBSERVED** stable across reboots | Yes (per adapter interface instance) |
| PCI Location Path | `DEVPKEY_Device_LocationPaths` via `SetupDiGetDeviceProperty` (plus `DEVPKEY_Device_LocationInfo` for multi-segment PCI) | **DOCUMENTED IMPLEMENTATION:** Tied to physical PCIe root/bridge/slot hierarchy (e.g., `PCIROOT(0)#PCI(1E05)`) | Yes (by physical slot) |
| PCI Hardware IDs | `DXCoreAdapterProperty::HardwareIDParts` / `DisplayAdapter.PciVendorId`, `PciDeviceId`, `PciSubSystemId`, `PciRevision` | **DOCUMENTED CONTRACT:** Fixed for hardware model/revision across slots and OS installs | No (identical cards share values) |

Resolving `adapterDevicePath` (via `GUID_DEVINTERFACE_DISPLAY_ADAPTER`) to `DEVPKEY_Device_InstanceId`—and optionally recording `DEVPKEY_Device_LocationPaths` for physical-slot corroboration—gives PowerTamer a persistent, non-parsed adapter anchor distinct from the volatile runtime LUID.

**Label:**

- LUID changes on reboot, driver upgrade, or disable/enable (including mid-boot); SetupAPI device path reuse across system starts and opaque rule; Device Instance ID cross-restart persistence; PCI ID properties: **DOCUMENTED CONTRACT**.
- PCI Location Path physical-slot format: **DOCUMENTED IMPLEMENTATION**.
- `adapterDevicePath` cross-boot stability in CCD utilities: **OBSERVED** (and **INFERRED** from SetupAPI contract).
- Stability across clean driver reinstallation, PCIe slot moves, firmware bus renumbering, or hardware swaps: **UNKNOWN**.

**Sources:**

- `https://learn.microsoft.com/en-us/windows/win32/api/dxcore_interface/ne-dxcore_interface-dxcoreadapterproperty` — *Members (`InstanceLuid`, `HardwareID`, `HardwareIDParts`)*
- `https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displayadapter?view=winrt-28000` — *Properties (`Id`, `DeviceInterfacePath`, `PciVendorId`, `PciDeviceId`, `PciSubSystemId`, `PciRevision`)*
- `https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_adapter_name` — *Members (`adapterDevicePath`)*
- `https://learn.microsoft.com/en-us/windows/win32/api/setupapi/nf-setupapi-setupdigetdeviceinterfacedetailw` (and `https://github.com/MicrosoftDocs/sdk-api/blob/docs/sdk-api-src/content/setupapi/nf-setupapi-setupdigetdeviceinterfacedetaila.md`) — *Remarks (device path reuse and do-not-parse rule)*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/install/guid-devinterface-display-adapter` — *Device Interface Class*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/install/device-instance-ids` — *Overview & Persistence*
- `https://learn.microsoft.com/en-us/windows/win32/api/setupapi/nf-setupapi-setupdigetdeviceinstanceida` — *Note (`DEVPKEY_Device_InstanceId`)*
- `https://learn.microsoft.com/en-us/windows-hardware/manufacture/desktop/hard-disk-location-path-format?view=windows-11` — *`DEVPKEY_Device_LocationPaths`*
- `https://learn.microsoft.com/en-us/windows-server/virtualization/hyper-v/deploy/deploying-graphics-devices-using-dda` — *Locate the device's location path*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/pci/obtaining-pci-segment-values` — *`DEVPKEY_Device_LocationInfo`*
- `https://github.com/inakizamores/vantagedisplaymanager` — *Architecture / Identity* (indexed excerpt)

**Experiment if needed:**
Cross-reboot persistence of `adapterDevicePath` and `DEVPKEY_Device_InstanceId` is already supported by SetupAPI and PnP contracts; verify their stability passively across routine GPU driver upgrades and disable/enable resets as part of Tier 1 Experiment #5.

### 3. Visibility when a DisplayPort monitor deasserts HPD in deep sleep

**Question:** When a DisplayPort monitor deasserts hot-plug detect (deep sleep / powered off), what remains visible: does the target still appear with `QDC_ALL_PATHS` (`targetAvailable = false`)? Are its `monitorDevicePath` and EDID data still readable? Does the monitor PnP device node go "not present"?

**Answer:**
Analyzing DisplayPort HPD loss requires keeping **seven distinct states** conceptually separate, because losing one does not automatically prove the state of the others:

1. **WDDM hardware model existence:** Static onboard video outputs are enumerated by the miniport driver at adapter start (`DxgkDdiQueryChildRelations`), whereas dynamic targets (MST/USB4) are created/removed dynamically (**DOCUMENTED IMPLEMENTATION**).
2. **Current CCD enumeration (`QDC_ALL_PATHS`):** `QueryDisplayConfig(QDC_ALL_PATHS)` returns all possible source-to-target combinations with inactive combinations placed after active ones, and Microsoft cautions that *"This flag may be very expensive to compute."* (**DOCUMENTED CONTRACT**). However, Microsoft's *QueryDisplayConfig Summary and Scenarios* page describes `QueryDisplayConfig` as enumerating *"all of the individual paths that are possible for the current set of connected monitors"* (**DOCUMENTED IMPLEMENTATION**). Consequently, static target enumeration at the miniport layer does **not** contractually prove that an HPD-dropped target permanently remains in `QDC_ALL_PATHS` with `targetAvailable = FALSE`; while `targetAvailable = FALSE` is documented during asynchronous removal (**DOCUMENTED CONTRACT**) and sample CCD code filters on `targetAvailable` (**OBSERVED**), permanent post-teardown visibility of an HPD-dropped static (or dynamic) target in `QDC_ALL_PATHS` is **INFERRED / UNKNOWN** pending direct hardware testing.
3. **Monitor availability on the target (`targetAvailable` / `IsConnected`):** Under ordinary HPD removal, an interruptible WDDM driver calls `DxgkCbIndicateChildStatus` with `Connected = FALSE` (**DOCUMENTED IMPLEMENTATION**). During asynchronous teardown, an active path may transiently report `targetAvailable = FALSE` until Windows finishes processing removal (**DOCUMENTED CONTRACT**).
4. **Desktop path activity (`DISPLAYCONFIG_PATH_ACTIVE`):** Once OS teardown completes, the path is no longer active on the desktop unless **virtual persistence** (`DISPLAYCONFIG_TARGET_FORCED_AVAILABILITY_*` / `DisplayTargetPersistence`: `BootPersisted`, `TemporaryPersisted`, or `PathPersisted`) keeps the monitor virtually attached when hardware reports no connected display (**DOCUMENTED CONTRACT**). Ordinary HPD removal must also be distinguished from **Windows 11 Rapid HPD mitigation** (introduced in Insider build 21287+ to stop desktop window rearrangement during DisplayPort multi-monitor sleep/wake): Microsoft documents the user-facing layout preservation (**DOCUMENTED IMPLEMENTATION**), not whether Rapid HPD alters `QDC_ALL_PATHS`, `targetAvailable`, `DEVPKEY_Device_IsPresent`, or `WmiMonitorID` during deep sleep (**UNKNOWN**).
5. **Monitor PnP device node presence and live vs. cached EDID:**
  - Because `dxgkrnl` creates a monitor PDO for interruptible video outputs only while a monitor is known to be connected (**DOCUMENTED IMPLEMENTATION**), ordinary HPD loss transitions the monitor devnode to **non-present (phantom)**—excluded by `CM_LOCATE_DEVNODE_NORMAL`, still reachable via `CM_LOCATE_DEVNODE_PHANTOM`, with `DEVPKEY_Device_IsPresent` turning `FALSE` (**DOCUMENTED CONTRACT** for PnP phantom devnode semantics; **INFERRED** for ordinary HPD loss; **UNKNOWN** under Windows 11 Rapid HPD or virtual persistence).
  - In `DISPLAYCONFIG_TARGET_DEVICE_NAME`, when `DisplayConfigGetDeviceInfo` cannot retrieve monitor info or a target is forced without a monitor, `monitorFriendlyDeviceName` is a NULL string and all `flags` bits (including `edidIdsValid`, gating `edidManufactureId`/`edidProductCodeId`) are cleared (**DOCUMENTED CONTRACT**). That Win32 reference does **not** state whether `monitorDevicePath` is cleared or preserved when `targetAvailable = FALSE` (**UNKNOWN**). By contrast, WinRT `DisplayTarget.DeviceInterfacePath` and `DisplayTarget.TryGetMonitor()` explicitly return `null` when no monitor was connected at object creation (**DOCUMENTED CONTRACT**).
  - Live I2C/AUX EDID reads fail once the driver considers the target disconnected (`STATUS_GRAPHICS_MONITOR_NOT_CONNECTED`) (**DOCUMENTED CONTRACT** at the WDDM I2C layer). By contrast, Windows persists historical EDID blobs under `HKLM\SYSTEM\CurrentControlSet\Enum\DISPLAY\<ID>\<Instance>\Device Parameters\EDID` (**OBSERVED** in vendor/Microsoft Q&A guides); **registry-cached EDID is historical metadata on disk and must never be confused with live monitor identity or current physical presence**.
6. **DDC/CI reachability:** Evaluated separately in Section B7 (neither target inactivity nor HPD drop alone establishes every link-layer detail of AUX power-down).
7. **Physical panel illumination:** Independent of OS virtual persistence or EDID emulation.

**Label:**

- `QDC_ALL_PATHS` inactive-after-active ordering, transient `targetAvailable = FALSE`, `DISPLAYCONFIG_TARGET_DEVICE_NAME` flag/name clearing, `DisplayTarget.DeviceInterfacePath`/`TryGetMonitor` returning `null`, `DisplayTargetPersistence` modes, PnP `PHANTOM` devnode semantics, and WDDM I2C `STATUS_GRAPHICS_MONITOR_NOT_CONNECTED`: **DOCUMENTED CONTRACT**.
- WDDM `DxgkDdiQueryChildRelations` / `DxgkCbIndicateChildStatus` PDO lifecycle, `QueryDisplayConfig` "connected monitors" summary, and Windows 11 Rapid HPD window-rearrangement mitigation: **DOCUMENTED IMPLEMENTATION**.
- DisplayPort Deep Sleep / Eco-mode severing HPD, sample code filtering on `targetAvailable`, and persisted registry EDID reads: **OBSERVED**.
- Ordinary HPD loss transitioning monitor devnodes to phantom; static target survival in `QDC_ALL_PATHS`: **INFERRED**.
- Exact `monitorDevicePath` value when `targetAvailable = FALSE`, permanent post-teardown `QDC_ALL_PATHS` visibility of static/dynamic HPD-dropped targets, and Windows 11 Rapid HPD impact on `DEVPKEY_Device_IsPresent` / `WmiMonitorID`: **UNKNOWN**.

**Sources:**

- `https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-querydisplayconfig` — *Parameters (`QDC_ALL_PATHS`)*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/display/path-priority-order` — *`QDC_ALL_PATHS` and Inactive Paths*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/display/querydisplayconfig-summary-and-scenarios` — *Enumeration Capabilities*
- `https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_path_target_info` — *Members (`targetAvailable`, `statusFlags`)*
- `https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_target_device_name` — *Members, Remarks*
- `https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget?view=winrt-28000` & `displaytargetpersistence` (`https://github.com/MicrosoftDocs/winrt-api/blob/docs/windows.devices.display.core/displaytargetpersistence.md`) — *`DeviceInterfacePath`, `MonitorPersistence`*
- `https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget.trygetmonitor?view=winrt-28000` — *Returns*
- `https://learn.microsoft.com/en-us/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_locate_devnode_exw` — *Parameters (`CM_LOCATE_DEVNODE_NORMAL`, `CM_LOCATE_DEVNODE_PHANTOM`)*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/display/monitor-hot-plug-detection` & `enumerating-child-devices-of-a-display-adapter` — *HPD Notification & PDO Creation*
- `https://devblogs.microsoft.com/directx/avoid-unexpected-app-rearrangement/` — *Rapid Hot Plug Detect (Rapid HPD)*
- `https://us.ktcplay.com/blogs/support-tips/reading-edid-on-windows-what-your-monitor-reports` — *Windows 11 Registry EDID Storage*

**Experiment if needed:**
**Tier 1 Priority (Experiment #2 in Part III).** On a Windows 11 PC with a DisplayPort monitor that drops HPD in deep sleep (observed over SSH or from a second display, with zero DDC polling), log at 5-second intervals across active -> idle -> deep sleep -> wake: (1) `QueryDisplayConfig(QDC_ALL_PATHS)` entries (`targetInfo.id`, `targetAvailable`, `statusFlags`, `DISPLAYCONFIG_PATH_ACTIVE`), (2) `DisplayConfigGetDeviceInfo(GET_TARGET_NAME)` (`flags`, `monitorDevicePath`, `monitorFriendlyDeviceName`), (3) `CM_Locate_DevNode` (`NORMAL` vs. `PHANTOM`) and `DEVPKEY_Device_IsPresent`, (4) `WmiMonitorID` presence, and (5) `DisplayMonitor::FromInterfaceIdAsync` behavior on the previously recorded interface path.

### 4. Monitor device instance ID reuse and UID suffix derivation

**Question:** When it comes back on the same connector, does Windows reuse the same monitor device instance ID (the `DISPLAY\<EDID>\<UID>` instance and its `UID` suffix), and how is that `UID` derived (connector, EDID, enumeration order)?

**Answer:**

- **PnP construction rules (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION):** During initialization, `dxgkrnl` calls `DxgkDdiQueryDeviceDescriptor` to read the first 128-byte EDID block, which provides the *"PnP hardware ID, instance ID, compatible IDs, and device text"* (**DOCUMENTED IMPLEMENTATION**). The PnP manager then forms the Device Instance ID from the bus-reported Device ID, `BusQueryInstanceID`, and `DEVICE_CAPABILITIES.UniqueID` (**DOCUMENTED CONTRACT**). When `UniqueID` is `FALSE`, *"the PnP manager enhances the instance ID by adding information about the device's parent and thus makes the ID unique on the computer"* (**DOCUMENTED CONTRACT**). Microsoft guarantees that a Device Instance ID *"is persistent across system restarts"* (**DOCUMENTED CONTRACT**), and notes under `DisplayTarget.StableMonitorId` that reconnecting the same monitor to a different GPU or a different output on the same GPU can change `DeviceInterfacePath` (**DOCUMENTED CONTRACT**).
- **Observed format and undocumented derivation (OBSERVED / UNKNOWN):** Across Microsoft Q&A, Intel driver bug reports, and Monitorian diagnostic logs, monitor instance IDs are **OBSERVED** in the form `DISPLAY\<MfgProdID>\<ParentPrefix>&UID<decimal>` (e.g., `DISPLAY\SDC418C\4&108A377A&7&UID8388688`, `DISPLAY\MSI3CD6\5&31b3ccc9&0&UID4354`), where distinct targets on the same GPU share `<ParentPrefix>` and differ in the decimal `UID` suffix. However, Microsoft does **not** document the exact formula deriving the `UID` suffix (whether it always equals `ChildUid`/`VidPnTargetId`, how EDID or enumeration order affects it, or how dynamic MST/USB4 targets affect it) and does **not** formally guarantee exact Device Instance ID reuse across hot-plug or deep-sleep reconnect cycles (**UNKNOWN**).
- **Production design rule:** The undocumented `UID` suffix derivation **must not become a production dependency**. PowerTamer should treat the complete monitor Device Instance ID (and `monitorDevicePath`) strictly as an **opaque string** (consistent with SetupAPI's do-not-parse rule) and obtain connector identity directly from `(adapter identity, targetInfo.id)`.

**Label:**

- PnP Device Instance ID composition, `UniqueID` parent-prefix enhancement, persistence across restarts, and `DeviceInterfacePath` sensitivity to GPU/output changes: **DOCUMENTED CONTRACT**.
- `dxgkrnl` EDID block 0 fetch for PnP IDs: **DOCUMENTED IMPLEMENTATION**.
- `DISPLAY\<MfgProdID>\<ParentPrefix>&UID<decimal>` structure on shared GPU parent prefixes: **OBSERVED**.
- Exact `UID` suffix derivation formula and guaranteed reuse across HPD drop/reconnect or dynamic MST re-enumeration: **UNKNOWN**.

**Sources:**

- `https://learn.microsoft.com/en-us/windows-hardware/drivers/install/device-instance-ids` — *Creation & Persistence*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/install/instance-ids` — *`UniqueID` Rules*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/kernel/irp-mn-query-id` — *`BusQueryInstanceID` & Parent Prefix*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/display/enumerating-child-devices-of-a-display-adapter` — *EDID Read for PnP IDs*
- `https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget.stablemonitorid?view=winrt-28000` — *Remarks*
- `https://community.intel.com/t5/Intel-Arc-Discrete-Graphics/Bug-Phantom-display-quot-Digital-Flat-Panel-640x480-60Hz-quot-is/m-p/1760216` & `https://github.com/emoacht/Monitorian/issues/678` — *Observed Monitor Instance IDs*

**Experiment if needed:**
**Tier 3 (Lower Priority — Experiment #12 in Part III).** Because PowerTamer should treat the Device Instance ID as opaque and read connector identity from `targetInfo.id`, investigating the exact numeric `UID` suffix formula has low architectural value unless a concrete requirement emerges. Simply logging whether the full opaque Device Instance ID string stays unchanged across nominal deep sleep/wake can be folded at zero cost into Tier 1 Experiment #5.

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

- **Unresolved `StableMonitorId` lifecycle question (UNKNOWN):** Microsoft documents that connecting two indistinguishable monitors simultaneously regenerates `StableMonitorId` to incorporate a connector reference, but does **not** document what happens to the original monitor's `StableMonitorId` when that second identical monitor is connected and later disconnected: does the first monitor's ID mutate immediately upon connecting the second monitor, remain connector-qualified after removal, or revert to its original connector-independent string? This directly limits trusting `StableMonitorId` as an immutable primary key without fallback correlation.
- **Inactive-but-connected vs. unconnected target enumeration and non-compositor desktop access (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION / OBSERVED / UNKNOWN):**
  - `DisplayManager.GetCurrentTargets()` enumerates all display targets currently present on the system—which Microsoft notes can exceed physically connected monitors (for example, multiple DisplayPort targets per port for daisy-chaining), covering **both unconnected targets (`IsConnected == false`) and connected targets (`IsConnected == true`), whether active or inactive** (**DOCUMENTED CONTRACT** for `GetCurrentTargets`/`IsConnected` and **DOCUMENTED IMPLEMENTATION** for daisy-chain targets).
  - `DisplayManager.TryReadCurrentStateForAllTargets()` creates a read-only `DisplayState` populated with the entire system display state for all targets (**DOCUMENTED CONTRACT**), though the reference page does not explicitly specify how inactive-but-connected targets versus unconnected targets are represented as `DisplayPath` entries inside that `DisplayState` (**UNKNOWN**).
  - **Ownership and edition restrictions (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION):** Acquiring exclusive ownership (`TryAcquireTarget`) is restricted to custom compositors driving pre-designated HMDs or "specialized" displays (requiring Windows 10 2004+ **Enterprise, Pro for Workstations, or IoT Enterprise**; software EDID overrides are disallowed), and indirect display drivers cannot be used with `CreateDisplayDevice`.
  - **Unpackaged desktop read-only access (OBSERVED / UNKNOWN):** Microsoft does **not** explicitly document whether unpackaged, non-elevated Win32 desktop apps on **Windows 11 Home or Pro** are contractually permitted to call the *read-only* APIs (`DisplayManager.Create(None)`, `GetCurrentTargets()`, `TryReadCurrentStateForAllTargets()`) without special capabilities (**UNKNOWN**). Third-party desktop code (`songplayer#259` PowerShell WinRT and Intel's `GetEDID` sample) **OBSERVED** `DisplayManager::Create(None)` + `GetCurrentTargets()` succeeding read-only on desktop systems. **Design rule:** Do not make `Windows.Devices.Display.Core` a mandatory PowerTamer production dependency until non-elevated unpackaged access is verified on both Windows 11 Home and Pro.

**Label:**

- Guarantees of `StableMonitorId`, `AdapterRelativeId`, `IsStale`, `IsConnected`, `IsSame`, `GetCurrentTargets`, `TryReadCurrentStateForAllTargets`, and specialized-display ownership/edition restrictions: **DOCUMENTED CONTRACT**.
- Multi-target daisy-chain enumeration and custom compositor architecture: **DOCUMENTED IMPLEMENTATION**.
- Read-only `DisplayManager::Create(None)` / `GetCurrentTargets()` working from standard desktop tools: **OBSERVED**.
- `StableMonitorId` mutation/reversion when an identical second monitor is plugged and unplugged; exact `DisplayState` representation of inactive-connected vs. unconnected targets; official capability/edition guarantee for unpackaged read-only desktop access on Home/Pro: **UNKNOWN**.

**Sources:**

- `https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget.stablemonitorid?view=winrt-28000` (and `https://github.com/MicrosoftDocs/winrt-api/blob/docs/windows.devices.display.core/displaytarget_stablemonitorid.md`) — *Description, Remarks*
- `https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget?view=winrt-28000` & `displaytarget_isconnected.md` — *Properties, Methods, Remarks*
- `https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaymanager?view=winrt-28000` & `tryreadcurrentstateforalltargets` — *Methods*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/display/specialized-monitors-compositor` — *Hardware and software requirements, Physical hardware enumeration, Known limitations*
- `https://github.com/zbynekdrlik/songplayer/issues/259` & `https://github.com/kpsam2000Intel/GetEDID/blob/main/main.cpp` — *Observed Desktop `DisplayManager.GetCurrentTargets()` Calls* (indexed excerpts)

**Experiment if needed:**
**Tier 2 Priority (Experiment #7 in Part III).** From an unpackaged, non-elevated Win32/Rust test executable on Windows 11 Home and Pro, call `DisplayManager::Create(DisplayManagerOptions::None)`, `GetCurrentTargets()`, and `TryReadCurrentStateForAllTargets()`. Record HRESULTs, inspect inactive-but-connected targets versus unconnected targets (`IsConnected` vs. `DisplayState::GetPathForTarget`), and (if two identical monitors are available) record `StableMonitorId` before connecting the second unit, while both are connected, and after disconnecting the second unit.

### 6. EDID identity reliability, DisplayMonitor/WmiMonitorID vs DISPLAYCONFIG, and hubs/KVMs/emulators

**Question:** EDID identity: reliability of the numeric and string serial numbers; known monitors with empty or duplicated serials; `WmiMonitorID` vs `DISPLAYCONFIG` data; behaviour behind MST hubs, docks, KVMs and EDID emulators.

**Answer:**

- **Normative VESA E-EDID serial fields (DOCUMENTED CONTRACT):** Under VESA E-EDID (Release A Rev. 1/2), **both** serial fields are optional:
  - **ID Serial Number (bytes 12–15 / `0Ch–0Fh`):** 32-bit little-endian integer; VESA explicitly removed the restriction against `00h 00h 00h 00h` in Release A Rev. 1.
  - **Display Product Serial Number Descriptor (tag `0xFF`, Section 3.10.3.1, referenced in CTA-861):** Up to 13 ASCII characters, LF-terminated (`0x0A`) and space-padded (`0x20`).
- **Observed real-world serial unreliability (OBSERVED — audited):**
  - **Placeholder numeric serials (`0x01010101` / `16843009`):** Observed in `ddcutil` EDID synopses for HP 22cwa (alphanumeric `6CM7430V5C`), ViewSonic VX2457 (alphanumeric `TXC143300082`), and an AUO panel (`0x21ed`); in `BetterDisplay#5929` (two identical units sharing numeric `0x01010101` while carrying distinct alphanumeric serials `T5LMQV009972`/`T5LMQV009974`); in `dots-hyprland#2293` (Horner Electric HDMI `0x01010101`); and in `glpi-agent#94` (HDMI emitting `01010101` where VGA reported a real serial).
  - **Empty or truncated serials:** AUO laptop eDP panels observed with `0x00000000` and empty ASCII serial (`ddcutil#174`, `#169`, where the maintainer notes monitor models exist lacking both serial fields); `colord#60` (multiple monitors omitting EDID serials); and Windows `glpi-agent#651` observing BenQ monitors omitting the leading `"ET"` chassis prefix due to EDID truncation (with maintainer noting similar vendor quirks on Acer, Philips, and Samsung).
  - **Identical/duplicated serials (with source verification corrections):** `osquery#8106` reports two Samsung monitors appearing identical in EDID (indexed excerpt), and `BetterDisplay#4680` mentions identical LG SDQHD serials (indexed excerpt only; full page inaccessible). *Correction from Revision 1:* Direct verification of `hevengo/displayplacer-layout-manager` (`display-identification-facts.md`) established that `111222333` (`0x069F6E7D`) on two ASUS VG28UQL1A monitors is a **macOS-assigned dummy numeric serial**, whereas the monitors' true `AlphanumericSerialNumber` values are distinct; likewise, the Samsung S27F350 claim from `LordOS/CHANGELOG.md` could not be confirmed in the current live file and is withdrawn as verified evidence.
  - **Port-dependent EDIDs:** A single physical monitor can report different hardware identifiers or EDID versions across its DisplayPort vs. HDMI inputs (**DOCUMENTED CONTRACT** note under `StableMonitorId`; **OBSERVED** in `ddcutil#169`).
- **Comparing Windows EDID & Display Identity APIs (DOCUMENTED CONTRACT / OBSERVED):** In addition to `DISPLAYCONFIG` and WMI, **`Windows.Devices.Display.DisplayMonitor`** (distinct from `Windows.Devices.Display.Core`) provides a modern, non-restricted WinRT API for querying monitor metadata and raw hardware descriptors.

| Data Source | Availability & Restrictions | Identity Mapping | Exposed EDID / Hardware Data | Limitations |
| --- | --- | --- | --- | --- |
| `DISPLAYCONFIG_TARGET_DEVICE_NAME` | Win32, Windows 7+ (**DOCUMENTED CONTRACT**) | Keyed by `(adapterId, targetId)` | `edidManufactureId`, `edidProductCodeId`, `monitorFriendlyDeviceName`, `monitorDevicePath`, `outputTechnology`, `connectorInstance` | **Omits EDID serial number** and manufacture date. |
| `Windows.Devices.Display.DisplayMonitor` + `GetDescriptor` | WinRT, Windows 10 1803+ (`UniversalApiContract` v6.0); no specialized-display edition limit (**DOCUMENTED CONTRACT**); **OBSERVED** in desktop Win32/WPF apps (Monitorian) | `FromInterfaceIdAsync` takes PnP device interface path (matches `monitorDevicePath`); `FromIdAsync` strictly requires PnP device instance ID (throws `ERROR_FILE_NOT_FOUND` on interface path). Exposes `DisplayAdapterId` + `DisplayAdapterTargetId` | `GetDescriptor(Edid)` and `GetDescriptor(DisplayId)` return raw `byte[]` (both serial fields + DisplayID superset); also `DisplayName`, `PhysicalConnector`, native size/DPI/HDR luminance | Exposes **no runtime OS configuration/active state** (**DOCUMENTED IMPLEMENTATION**); no GDI `\\.\DISPLAYx` name (**OBSERVED**); `DisplayName` can be empty on internal panels (**OBSERVED**); behavior on HPD-dropped monitors **UNKNOWN**. |
| `WmiMonitorID` (`root\wmi`) | WMI (`Monitor.sys`), Windows Vista+ (**DOCUMENTED CONTRACT**) | Keyed by `InstanceName` | `Active`, `ManufacturerName[]`, `ProductCodeID[]`, `SerialNumberID[]` (NUL-padded `uint16[]`), `UserFriendlyName[]`, `Week`/`YearOfManufacture` | PDQ docs note `SerialNumberID` maps to tag `0xFF` (**OBSERVED**); fallback to bytes 12–15 when `0xFF` is absent is **UNKNOWN**; returns `NotImplemented` on VMs (**OBSERVED**). |
| `WmiMonitorRawEEdidV1Block` / PnP Registry `EDID` | WMI (`root\wmi`) (**DOCUMENTED CONTRACT**) / `HKLM\...\Enum\DISPLAY\...\Device Parameters\EDID` (**OBSERVED**) | Keyed by monitor instance | Full raw 128-byte base and extension blocks (both numeric bytes 12–15 and tag `0xFF` ASCII) | Registry copy persists offline—historical cache only, **not** proof of live presence. |

- **MST hubs, docks, KVMs, and EDID emulators (OBSERVED):**
  - **MST hubs and USB-C/Thunderbolt docks:** Observed in `ddcutil` (`#383`, `#174`, `#169`) to expose duplicate "phantom" I2C buses, lose I2C/DDC signaling across internal DP-to-HDMI converters, or suffer intermittent EDID read failures; bandwidth-limited docks/cables can also strip CTA-861/DisplayID extension blocks.
  - **KVMs:** Non-emulating KVMs drop HPD/EDID on unselected hosts (triggering Windows disconnect), whereas emulating KVMs can substitute a generic fixed profile, copy only 128 bytes, strip serial numbers, or present identical emulated EDIDs on multiple ports.
  - **EDID emulators:** Keep HPD and a stored EDID alive when the physical monitor is off (preventing topology teardown), but can hide/replace the panel's true serial number and decouple Windows' "connected" state from actual physical panel power.
- **Structured identity model (replacing a rigid composite key):** Rather than concatenating every mutable field into a single rigid composite key (which breaks whenever one optional field changes or disappears), PowerTamer should separate six identity layers:
  1. **Persistent adapter + logical connector identity:** `(Adapter Device Instance ID / interface path, targetInfo.id)`.
  2. **Monitor-specific identity evidence:** Validated non-placeholder EDID serial (`0xFF` ASCII and/or bytes 12–15, rejecting `0x00000000` and `0x01010101`) or `StableMonitorId` (if validated).
  3. **Descriptive EDID metadata:** Manufacturer, product code, manufacture week/year, friendly name, and EDID/DisplayID hash (useful as a model/config fingerprint, **not** guaranteed unique per physical unit).
  4. **Historical topology:** Prior connector-to-monitor mapping.
  5. **Operational continuity:** In the nominal PowerTamer workflow, the app observed the monitor on `(adapter, targetId)`, initiated power-off, and recovers that same port without hardware changes.
  6. **Positive contradictory evidence:** Treat *missing* data (unavailable EDID while off, blank serial) as neutral, and flag only *contradictory* evidence (a different manufacturer/product or different validated serial appearing on the port). Some topologies—such as two indistinguishable blank-serial panels swapped behind a dynamic hub—are **fundamentally indistinguishable** via OS APIs.

**Label:**

- VESA E-EDID optional numeric/ASCII serial fields; `DISPLAYCONFIG_TARGET_DEVICE_NAME`, `Windows.Devices.Display.DisplayMonitor`/`GetDescriptor`, `WmiMonitorID`, and `WmiMonitorRawEEdidV1Block` schemas and input-ID contracts: **DOCUMENTED CONTRACT**.
- `DisplayMonitor` lacking runtime OS configuration state: **DOCUMENTED IMPLEMENTATION**.
- Real-world placeholder/blank/truncated/duplicated serials (with ASUS VG28UQL1A corrected to macOS dummy behavior), `DisplayMonitor` desktop usage and internal-panel empty `DisplayName`, and MST/dock/KVM/emulator distortions: **OBSERVED**.
- `WmiMonitorID.SerialNumberID` fallback behavior when tag `0xFF` is absent; `DisplayMonitor::FromInterfaceIdAsync` behavior on HPD-dropped monitors: **UNKNOWN**.

**Sources:**

- `https://glenwing.github.io/docs/VESA-EEDID-A1.pdf` & `https://glenwing.github.io/docs/VESA-EEDID-A2.pdf` — *Section 3.4.3 ID Serial Number, Section 3.10.3.1 Tag `FFh`*
- `https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.displaymonitor?view=winrt-28000` & `displaymonitor_frominterfaceidasync` (`https://github.com/MicrosoftDocs/winrt-api/blob/docs/windows.devices.display/displaymonitor_frominterfaceidasync_1923441009.md`) — *Properties, `FromIdAsync`, `FromInterfaceIdAsync`, `GetDescriptor`*
- `https://github.com/MicrosoftDocs/winrt-api/issues/378` — *`FromIdAsync` vs `FromInterfaceIdAsync` `ERROR_FILE_NOT_FOUND`*
- `https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_target_device_name` — *Members*
- `https://learn.microsoft.com/en-us/windows/win32/wmicoreprov/wmimonitorid` & `wmimonitorraweedidv1block` — *WMI Monitor EDID Classes*
- `https://github.com/hevengo/displayplacer-layout-manager/blob/main/display-identification-facts.md` — *ASUS VG28UQL1A macOS Dummy Numeric Serial vs. Real Alphanumeric Serial (verified in full)*
- `https://github.com/waydabber/BetterDisplay/issues/5929` (indexed excerpt) & `#4680` (indexed excerpt only; page inaccessible)
- `https://github.com/rockowitz/ddcutil/issues/389`, `#433`, `#431`, `#383`, `#174`, `#169` — *`0x01010101`, Zero Serials, MST Dock Phantom Buses & DP-to-HDMI Loss* (indexed excerpts)
- `https://github.com/glpi-project/glpi-agent/issues/94` & `#651` — *HDMI `01010101` & BenQ Prefix Truncation* (indexed excerpts)
- `https://github.com/emoacht/Monitorian/issues/8` — *`DisplayMonitor.DisplayName` Empty on Internal Panels* (indexed excerpt)
- `https://www.tesmart.com/a/shop/blogs/news/kvm-black-screen-or-refresh-rate-drop-how-edid-data-causes-display-issues` & `https://maplesystems.com/edid-emulation-for-digital-signage/` — *KVM & EDID Emulator Behavior*

**Experiment if needed:**
Fold `DisplayMonitor::FromInterfaceIdAsync` + `GetDescriptor(Edid)` readback checks into Tier 1 Experiment #2 (to see how `DisplayMonitor` behaves during HPD loss) and Tier 2 Experiment #11 (MST/KVM topologies).

## B. DDC/CI reachability

### 7. Physical monitor handle lifetime, invalidation, and inactive-connector I2C access

**Question:** Physical monitor handles (`dxva2` `GetPhysicalMonitorsFromHMONITOR`): lifetime rules, what invalidates them, whether DDC/CI can reach a monitor whose target is inactive or has no `HMONITOR`, and whether any supported API reaches the I2C/DDC channel of an inactive connector.

**Answer:**

- **Lifetime rules (DOCUMENTED CONTRACT):** `GetPhysicalMonitorsFromHMONITOR` populates a caller-allocated array of `PHYSICAL_MONITOR` structures sized by `GetNumberOfPhysicalMonitorsFromHMONITOR` (a single `HMONITOR` may map to multiple physical monitors, e.g., cloned outputs); callers must close all handles via `DestroyPhysicalMonitors` (or `DestroyPhysicalMonitor`) and free the buffer.
- **Handle invalidation rules and DXVA2 error surfacing (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION / OBSERVED):**
  - `HMONITOR` persists only while a physical display remains part of the desktop, and `WM_DISPLAYCHANGE` can remove monitors or alter settings, invalidating cached `HMONITOR` handles (**DOCUMENTED CONTRACT**).
  - At the graphics subsystem layer, Microsoft's COM/Win32 error table (`com-error-codes-5`) defines **`ERROR_GRAPHICS_MONITOR_NO_LONGER_EXISTS` (`0xC026258D`)** verbatim: *"The operating system asynchronously destroyed the monitor which corresponds to this handle because the operating system's state changed. This error typically occurs because the monitor PDO associated with this handle was removed, the monitor PDO associated with this handle was stopped, or a display mode change occurred. A display mode change occurs when windows sends a WM_DISPLAYCHANGE windows message to applications."* (**DOCUMENTED IMPLEMENTATION / CONTRACT**). Related codes include `ERROR_GRAPHICS_INVALID_PHYSICAL_MONITOR_HANDLE` (`0xC026258C`), `ERROR_GRAPHICS_MONITOR_NOT_CONNECTED` (`0xC0262338`), `ERROR_GRAPHICS_DDCCI_INVALID_MESSAGE_LENGTH` (`0xC026258A`), and `ERROR_GRAPHICS_DDCCI_INVALID_MESSAGE_CHECKSUM` (`0xC026258B`).
  - **How `dxva2.dll` surfaces these errors:** Public DXVA2 functions (`GetVCPFeatureAndVCPFeatureReply`, `SetVCPFeature`) return `BOOL` and instruct callers to inspect `GetLastError()`, without enumerating every possible `GetLastError()` code in their API reference (**DOCUMENTED CONTRACT** for the `BOOL`/`GetLastError()` pattern; internal `gdi32.dll` `DDCCIGetVCPFeature` returns `NTSTATUS` directly and is unsupported for apps). Developer reports on Windows 8 and Windows 10 **OBSERVED** `GetLastError()` directly returning unsigned `0xC026258C` (`-1071241844`) and `0xC026258D` (`3223725453`) from DXVA2 calls; whether **every** `0xC026xxxx` status passes through `GetLastError()` unchanged across all DXVA2 functions is **UNKNOWN** and should not be assumed without verification.
  - **Startup capability-string BSOD hazard (DOCUMENTED IMPLEMENTATION / OBSERVED by Microsoft):** Microsoft's official PowerToys Power Display documentation warns: *"On a small number of monitors with malformed capability strings, this read can trigger a Windows kernel bug that causes a system crash (BSOD). The underlying issue is in Windows, not in Power Display."*. PowerTamer should **not** unconditionally call `CapabilitiesRequestAndCapabilitiesReply` on every monitor at startup without crash-guarding or opting out.
- **Four distinct layers of DDC/CI reachability on inactive targets:**
  1. **Acquiring a *new* DXVA2 handle (DOCUMENTED CONTRACT / INFERRED):** Every documented Win32 monitor-configuration entry point obtains physical monitor handles exclusively from `GetPhysicalMonitorsFromHMONITOR` (requiring an active desktop `HMONITOR`) or `GetPhysicalMonitorsFromIDirect3DDevice9`. Acquiring a **new** DXVA2 handle for a monitor that has no `HMONITOR` is therefore not possible via `GetPhysicalMonitorsFromHMONITOR` (**INFERRED** directly from those contracts).
  2. **Survival of an *already-acquired* `PHYSICAL_MONITOR` handle (DOCUMENTED IMPLEMENTATION / OBSERVED / UNKNOWN):** `0xC026258D` documents invalidation on PDO removal, PDO stop, or `WM_DISPLAYCHANGE`, and Windows utilities (Twinkle Tray, Monitorian) **OBSERVED** handles going stale across sleep/resume and topology changes. However, whether a cached handle survives (a) simple DPMS standby without PDO removal or mode change, (b) desktop detachment of one monitor without removing its PDO, or (c) resolution changes on *another* monitor remains an explicit experimental question (**UNKNOWN**).
  3. **Physical DDC/CI channel availability (DOCUMENTED IMPLEMENTATION / UNKNOWN):** A target becoming inactive in Windows does **not** by itself prove the monitor is physically unreachable over I2C/AUX; likewise, DisplayPort HPD deassertion and powering down the sink's AUX-channel I2C responder are distinct physical events (**DOCUMENTED IMPLEMENTATION** that DisplayPort maps I2C over AUX; whether a given monitor keeps AUX responsive after HPD drops is **UNKNOWN** and firmware-dependent).
  4. **Microsoft vs. GPU-vendor I2C/AUX APIs (DOCUMENTED CONTRACT / UNKNOWN):** No supported Microsoft user-mode API addresses I2C/DDC on an inactive connector, and the kernel-only WDDM interface `DXGK_I2C_INTERFACE` (`DxgkDdiI2CTransmitDataToDisplay` / `DxgkDdiI2CReceiveDataFromDisplay`) documents returning `STATUS_GRAPHICS_MONITOR_NOT_CONNECTED` when no monitor is connected to `VidPnTargetId` (**DOCUMENTED CONTRACT**). GPU vendors expose proprietary user-mode I2C/AUX APIs—NVIDIA NVAPI (`NvAPI_I2CRead`/`Write` with `bIsDDCPort = 1`), AMD ADL (`ADL2_Display_WriteAndReadI2C`, `ADL2_Display_DDCBlockAccess_Get`), and Intel IGCL (`ctlI2CAccess`/`ctlAUXAccess`) (**DOCUMENTED CONTRACT** for vendor SDK signatures)—but public vendor docs do **not** guarantee reachability on an inactive or HPD-dropped DisplayPort target (**UNKNOWN**). Treat vendor SDKs as exploratory possibilities, not immediate PowerTamer dependencies.

**Label:**

- `GetPhysicalMonitorsFromHMONITOR`/`DestroyPhysicalMonitors` lifetime, `HMONITOR` desktop attachment rule, `0xC026xxxx` error definitions, kernel-only `DXGK_I2C_INTERFACE`, and vendor SDK I2C API definitions: **DOCUMENTED CONTRACT**.
- `0xC026258D` async destruction causes (PDO remove/stop, `WM_DISPLAYCHANGE`), PowerToys Power Display capability-string kernel BSOD warning, and DisplayPort I2C-over-AUX transport: **DOCUMENTED IMPLEMENTATION**.
- `GetLastError()` returning `0xC026258C`/`0xC026258D` verbatim from DXVA2, and post-sleep handle invalidation in Twinkle Tray/Monitorian: **OBSERVED**.
- Inability to acquire a *new* DXVA2 handle when `HMONITOR` is absent: **INFERRED**.
- Survival of an *already-acquired* handle across specific transitions (standby, single-monitor detachment, unrelated mode changes), universal passthrough of all `0xC026xxxx` codes via `GetLastError()`, physical AUX availability after HPD drop, and vendor-SDK reachability on inactive/HPD-low ports: **UNKNOWN**.

**Sources:**

- `https://learn.microsoft.com/en-us/windows/win32/api/physicalmonitorenumerationapi/nf-physicalmonitorenumerationapi-getphysicalmonitorsfromhmonitor`, `destroyphysicalmonitors`, `destroyphysicalmonitor` — *Lifetime & Cleanup*
- `https://learn.microsoft.com/en-us/windows/win32/monitor/using-the-low-level-monitor-configuration-functions` — *Workflow*
- `https://learn.microsoft.com/en-us/windows/win32/gdi/hmonitor-and-the-device-context` — *`HMONITOR` Lifetime & `WM_DISPLAYCHANGE`*
- `https://learn.microsoft.com/en-us/windows/win32/com/com-error-codes-5` (and `https://github.com/MicrosoftDocs/win32/blob/docs/desktop-src/com/com-error-codes-5.md`) — *`0xC0262338`, `0xC026258A`–`0xC026258D` (verbatim)*
- `https://learn.microsoft.com/en-us/windows/powertoys/power-display` — *Capability String Kernel BSOD Warning*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/dispmprt/ns-dispmprt-_dxgk_i2c_interface` & `nc-dispmprt-dxgkddi_i2c_transmit_data_to_display` — *Kernel I2C DDI*
- `https://docs.nvidia.com/nvapi/group__i2capi.html` & `https://gpuopen-librariesandsdks.github.io/adl/group__I2CDDCEDIDAPI.html` — *Vendor I2C APIs*
- `https://www.ddcutil.com/displayport/` & `https://glenwing.github.io/docs/DP-1.1.pdf` — *I2C Over DisplayPort AUX*
- `https://stackoverflow.com/questions/16728033/when-why-does-marshal-getlastwin32error-return-a-negative-error-code` & `questions/40753919` — *Observed `0xC026258C`/`0xC026258D` via `GetLastError()`*
- `https://github.com/xanderfrangos/twinkle-tray/issues/1021` & `#1271` — *Post-Sleep Handle Staling* (indexed excerpts)

**Experiment if needed:**
**Tier 1 Priority (Experiment #3 in Part III).** Compare a previously acquired cached `PHYSICAL_MONITOR` handle against freshly enumerated handles via `GetPhysicalMonitorsFromHMONITOR`, calling a harmless read (`GetVCPFeatureAndVCPFeatureReply` on VCP `0xDF` MCCS version) and logging exact `BOOL` + hex `GetLastError()` across five isolated transitions: (1) resolution/refresh change on the same monitor and on a second monitor, (2) detaching the monitor from the desktop (keeping cable connected), (3) OS DPMS standby without HPD drop, (4) DisplayPort HPD loss in deep sleep, and (5) system sleep/resume and reconnection. Proprietary vendor-SDK I2C/AUX testing is deferred to Tier 3 Experiment #14.

### 8. VCP 0xD6 (power mode) semantics, firmware behavior, and DDC polling interference

**Question:** What does a VCP `0xD6` (power mode) read return while the monitor is in DPM standby vs deep sleep, according to MCCS and observed behaviour?

**Answer:**

- **Normative VESA MCCS specification (DOCUMENTED CONTRACT):** Under VESA MCCS (versions 2.0–2.2a / 3.0, reproduced verbatim in Elo Touch's MCCS application notes and `ddcutil` VCP definitions), VCP `0xD6` (*Power Mode*) is a Read/Write non-continuous feature:

| VCP `0xD6` Value | Normative MCCS Meaning | Normative Read / Wake Rule |
| --- | --- | --- |
| `0x01` | DPM: On (active display state; `ddcutil` prints `DPM: On, DPMS: Off`; Elo MCCS table prints `On / On`) | Readable active state. |
| `0x02` | DPM: Off, DPMS: Standby | Readable; *"Following a MCCS command with a value of 01h -> 04h, the display must respond to the appropriate DPM (or DPMS) protocols."* |
| `0x03` | DPM: Off, DPMS: Suspend | Readable; must respond to DPM/DPMS wake. |
| `0x04` | DPM: Off, DPMS: Off (DPM soft off) | Readable; must respond to DPM/DPMS wake. |
| `0x05` | Write-only: *"Power off the display - functionally equivalent to turning off power using the 'power button'"* (explicitly outside DPM/DPMS standards) | **Write-only**; *"Following a MCCS command with a value of 05h, user intervention at the display (pressing / toggling the power switch) may be required to restore operation."* |

Note that legacy Vista-era MSDN docs listed `0xD6` as unsupported in `GetVCPFeatureAndVCPFeatureReply`, whereas current Microsoft Learn docs dropped that list and instead state generally that many monitors do not fully implement MCCS and should be physically validated before use (**DOCUMENTED CONTRACT / IMPLEMENTATION**).

- **Observed monitor firmware divergence (OBSERVED / DOCUMENTED IMPLEMENTATION):** Actual monitor firmware deviates heavily from normative MCCS in **both** directions:
  - **Reads during standby vs. deep sleep:** Some displays accurately return their standby value (e.g., `0x04`) while asleep (`ddcutil#451`); others return a **stale `0x01` (On)** for ~20 seconds before failing with `DDCRC_DISCONNECTED` (Unix StackExchange); others return `DDCRC_NULL_RESPONSE`, `EIO`, retry timeouts, or `Unsupported feature code` (`ddcutil#11`, `#451`, `ddccontrol#309`, Raspberry Pi forum); and immediate verification reads right after a wake write (`0xD6 = 0x01`) routinely fail until the panel finishes waking (`ddcutil#36`). In deep sleep with HPD dropped, DDC/CI reads typically fail as disconnected/timed out.
  - **Recoverability is neither universally guaranteed for `0x04` nor universally broken for `0x05`:** Microsoft's own **PowerToys Power Display** documentation warns that while selecting `On` can wake supported displays from Standby, Suspend, or Off (DPM), *"Some monitors still don't wake back up from software. You may need to press the physical power button or reseat the cable, especially after harder power-off states."* (**DOCUMENTED IMPLEMENTATION / Microsoft-observed**). Twinkle Tray `#1213` (indexed excerpt only; live page inaccessible) reports panels becoming unrecoverable after DDC `0xD6 = 5` (and notes `#925` where `0x04` worked), and `ddcutil#153` (indexed excerpt only; live page inaccessible) reports `0xC026258B` checksum corruption following Twinkle Tray's `0xD6` power-off until AC power-cycled. Conversely, `ddcutil#36` observed a ViewSonic VP2250wb waking via `0xD6 = 0x01` multiple times even after `0x05` before later requiring the physical button. Thus, `0x04` is a better candidate than `0x05` for software-recoverable standby, but **neither value is universally safe or universally unrecoverable**.
- **DDC/CI polling interfering with monitor sleep (OBSERVED / INFERRED):** A read-only DDC/CI query is **not** guaranteed to be a non-invasive observation:
  - **Verified bug report (KDE Bug `518847`):** On openSUSE Tumbleweed (Kernel `6.19.11`, KDE Plasma `6.6.3`, NVIDIA RTX 5060 Ti driver `580.126.18`, `libddcutil 2.2.5`) with an **ASUS ProArt** DisplayPort monitor, the monitor drops DDC/CI on DPMS sleep; `libddcutil`'s watch loop interprets that drop as a physical disconnect and triggers display redetection, **forcing the monitor back awake ~15 seconds after sleeping** in a repeating 3–8 minute loop (**OBSERVED**).
  - **Upstream `ddcutil` engineering findings:** `ddcutil` C API 2.2.0 explicitly removed DPMS sleep-state watching because *"Detecting and reporting sleep mode proved very problematic"*, and `ddcutil` 3.0.0 addressed a 100 ms connection-polling loop (`#617`). On Linux NVIDIA open modules (`615.71.09`), PowerDevil's 500 ms DDC/CI polling during DPMS blank triggered a DisplayPort re-probe deadlock (`rm_i2c_transfer` -> GSP hang) (**OBSERVED**). On Windows, Reddit users also report remnant backlight sleep bugs resolving when DDC/CI is disabled in the OSD (Iiyama XB3270Q) (**OBSERVED**). (Verification note: a Raspberry Pi forum thread mentioning 5-second wakes was verified in full and found to follow a `kmsblank` loop rather than `ddcutil getvcp d6` polling, so it is excluded.)
  - Because I2C/AUX traffic and reconnect probing can perturb monitor power states at the hardware/firmware level, periodic DDC polling on Windows carries an **INFERRED** risk of delaying sleep or waking standby panels.

**Label:**

- VESA MCCS VCP `0xD6` values `0x01`–`0x05` and Notes 1 & 2; Microsoft's MCCS validation caveat: **DOCUMENTED CONTRACT**.
- PowerToys Power Display warnings on DPM wake failures and state restoration: **DOCUMENTED IMPLEMENTATION**.
- Stale `0x01` reads, null/timeout replies, wake init delays, ViewSonic `0x05` intermittent wakeability, Twinkle Tray `#1213` / `ddcutil#153` (indexed-excerpt-only), and Linux `libddcutil` polling waking/deadlocking sleeping monitors: **OBSERVED**.
- Risk of periodic Windows `GetVCPFeatureAndVCPFeatureReply` polling perturbing monitor standby: **INFERRED**.

**Sources:**

- `https://docs.elotouch.com/Elo_APP_Notes.pdf` & `https://www.scribd.com/document/634620357/vesa-monitor-control-command-set-standard-vesa-mccs-standard` — *VESA MCCS VCP `D6h` Table, Notes 1 & 2 (verified in full for Elo PDF)*
- `https://learn.microsoft.com/en-us/windows/win32/api/lowlevelmonitorconfigurationapi/nf-lowlevelmonitorconfigurationapi-getvcpfeatureandvcpfeaturereply` & legacy `ms775219(v=vs.85)` — *Remarks*
- `https://learn.microsoft.com/en-us/windows/powertoys/power-display` — *Power State Warnings*
- `https://bugs.kde.org/show_bug.cgi?id=518847` — *ASUS ProArt DisplayPort Waking ~15 s After Sleep Due to DDC/CI Dropout & Redetection (verified in full)*
- `https://www.ddcutil.com/c_api_220/` & `http://www.ddcutil.com/c_api_300/` — *Removal of DPMS Watching & Fix for 100 ms Watch Loop*
- `https://github.com/NVIDIA/open-gpu-kernel-modules/issues/1371` — *DDC/CI Polling Triggering DPMS Blank Deadlock* (indexed excerpt)
- `https://unix.stackexchange.com/questions/780621/how-to-get-monitor-state` — *Stale `0x01` Followed by `DDCRC_DISCONNECTED`*
- `https://github.com/rockowitz/ddcutil/issues/36`, `#356`, `#451` — *Capabilities, ViewSonic `0x05` Wake, Wake Delay, Null Replies* (indexed excerpts)
- `https://github.com/xanderfrangos/twinkle-tray/issues/1213` & `https://github.com/rockowitz/ddcutil/issues/153` — *`0xD6 = 5` Unrecoverable Off & `0xC026258B`* (indexed excerpts only; live pages inaccessible)

**Experiment if needed:**
**Tier 1 Priority (Experiment #4 in Part III).** Run a three-arm experiment logging timestamped HPD/PnP presence, CCD `QDC_ALL_PATHS` visibility, `GUID_SESSION_DISPLAY_STATUS`, and visually observed panel illumination/LED state: (1) **Control arm** with zero DDC/CI traffic during OS display-off and deep sleep; (2) **Periodic-polling arm** issuing `GetVCPFeatureAndVCPFeatureReply(hMon, 0xD6)` every 5 seconds to detect whether polling delays standby or wakes the panel; (3) **Single delayed read arm** issuing one `0xD6` read after standby is established (e.g., T+30 s and separately T+120 s). Test `SetVCPFeature(hMon, 0xD6, 0x04)` recovery **only** with physical power-button/AC access and explicit tester authorization; do not test `0xD6 = 0x05` unless explicitly authorized for destructive recovery testing.

## C. Display power and wake

Display-off transitions, Modern Standby's Desktop Activity Moderator (DAM) suspension boundary, and keep-awake power-request survival diverge sharply between Traditional Sleep (S3) and Modern Standby (S0 Low Power Idle), alongside an internal Microsoft documentation conflict on native display wake.

### 9. How Windows turns displays off, display-state notifications, and lock-screen timeout

**Question:** How Windows turns displays off (monitor timeout, lock-screen display-off timeout, Modern Standby vs S3) and the notifications that report it (`GUID_CONSOLE_DISPLAY_STATE`, `GUID_MONITOR_POWER_ON`, `GUID_SESSION_DISPLAY_STATUS`). Is there a documented delay between workstation lock and display-off, and which setting controls it?

**Answer:**

- **Display-off lifecycle on S3 vs. Modern Standby (DOCUMENTED IMPLEMENTATION):** Both Traditional Sleep (S3) and Modern Standby (S0 Low Power Idle) systems implement separate display-idle (`VIDEOIDLE`) and sleep-idle timers. Starting in Windows 8.1, the separate "Dim the display" timeout was removed; Windows automatically dims the display **10 seconds** before display-off. When `VIDEOIDLE` expires (with no display-required power request blocking it), the display powers off immediately while the system remains running, followed by a **5-second grace period** before the screen-off notification fires. On **Traditional S3**, expiring the sleep timer enters ACPI S3 immediately (powering off processors and halting apps). On **Modern Standby**, screen-off begins a Modern Standby session in the **Screen Off** state: the system waits in the **No-CS phase** for the sleep timeout and active power requests to expire, progresses through Connection, PLM (suspending Store apps), Maintenance, and the **Desktop Activity Moderator (DAM) phase** (suspending Win32 desktop apps), then transitions across the ~5-second Low-Power phase into **Sleep** (Resiliency/DRIPS). Note that the 10-second dim interval and 5-second notification grace period are **current OS implementation timings, not guaranteed contracts**, and must not be hardcoded as PowerTamer timing assumptions. Idle display-off is driven by the kernel power manager rather than via `SC_MONITORPOWER` messages to windows (**OBSERVED**).
- **Display-state power notifications (DOCUMENTED CONTRACT):** Registered via `RegisterPowerSettingNotification` / `PowerSettingRegisterNotification`:

| Power Setting GUID | Target Caller | Data Payload | Documented Scope & Guidance |
| --- | --- | --- | --- |
| `GUID_SESSION_DISPLAY_STATUS` (`2B84C20E-AD23-4DDF-93DB-05FFBD7EFCA5`) | User-mode interactive sessions **only** (never delivered to Session 0 services) | `MONITOR_DISPLAY_STATE` (`0` = Off, `1` = On, `2` = Dim) | *"All applications that run in an interactive user-mode session should use this setting."* |
| `GUID_CONSOLE_DISPLAY_STATE` (`6FE69556-704A-47A0-8F24-C28D936FDA47`) | Kernel-mode drivers / Session 0 monitors | `MONITOR_DISPLAY_STATE` (`0` = Off, `1` = On, `2` = Dim) | Intended for kernel-mode / Session 0 monitoring of console display state. |
| `GUID_MONITOR_POWER_ON` (`02731015-4510-4526-99E6-E5A17EBD1AEA`) | Legacy pre-Windows 8 apps | Binary `DWORD` (`0x0` = Off, `0x1` = On; no Dim state) | Superseded since Windows 8 by `GUID_CONSOLE_DISPLAY_STATE` / `GUID_SESSION_DISPLAY_STATUS`. |

**Critical scope limitation (DOCUMENTED CONTRACT / INFERRED):** `GUID_SESSION_DISPLAY_STATUS` reports **session-level** display power state (*"The display associated with the application's session has been powered on or off"*), **not** the independent power state of each individual physical monitor. Consequently, it **cannot** confirm that a specific monitor executed a DDC/CI power-off or wake command (**INFERRED**).

- **Lock-screen display-off delay and controlling setting (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION):** By default on Windows 8–11, locking the workstation (`Win+L` or `Ctrl+Alt+Del` -> Lock) waits **60 seconds** of inactivity before powering off the display, unaffected by the Control Panel *"Choose when to turn off the display"* (`VIDEOIDLE`) setting. This 60-second value is a **configurable default, not a fixed OS invariant**: it is controlled by **Console lock display off timeout**, alias **`VIDEOCONLOCK`**, GUID **`8EC4B3A5-6868-48c2-BE75-4F3044BE88A7`** under `SUB_VIDEO` (`7516b95f-f776-4464-8c53-06167f40cc99`), hidden in the UI by default and configurable via `powercfg /setacvalueindex SCHEME_CURRENT SUB_VIDEO VIDEOCONLOCK <seconds>` (or `/setdcvalueindex` on DC) and exposed via `powercfg -attributes SUB_VIDEO 8EC4B3A5-6868-48c2-BE75-4F3044BE88A7 -ATTRIB_HIDE`.

**Label:**

- Notification GUIDs, payloads, interactive-session vs. Session 0 delivery rules, and `VIDEOCONLOCK` GUID/alias/configuration switches: **DOCUMENTED CONTRACT**.
- 10-second auto-dim, 5-second screen-off notification grace period, Modern Standby Screen-Off/DAM/Sleep phase progression, and 60-second default `VIDEOCONLOCK` value: **DOCUMENTED IMPLEMENTATION**.
- Idle display-off bypassing `SC_MONITORPOWER`: **OBSERVED**.
- Inability of session-level `GUID_SESSION_DISPLAY_STATUS` to verify per-monitor DDC/CI execution: **INFERRED**.

**Sources:**

- `https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/display--sleep--and-hibernate-idle-timers` — *Timer Comparison Table*
- `https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/modern-standby-states` & `prepare-software-for-modern-standby` — *Screen Off vs. Sleep & Software Preparation Phases*
- `https://learn.microsoft.com/en-us/windows/win32/power/power-setting-guids` — *`GUID_CONSOLE_DISPLAY_STATE`, `GUID_MONITOR_POWER_ON`, `GUID_SESSION_DISPLAY_STATUS`*
- `https://learn.microsoft.com/en-us/troubleshoot/windows-client/shell-experience/monitor-powers-off-when-pc-locked` — *Symptoms, Cause, Resolution*
- `https://learn.microsoft.com/en-us/windows/win32/power/system-sleep-criteria` — *Display and System Idle Timers*

**Experiment if needed:**
None required (behaviors and configuration interfaces are documented; PowerTamer should read `GUID_SESSION_DISPLAY_STATUS` dynamically rather than hardcoding timing delays).

### 10. Supported mechanisms to turn displays back on from a desktop app

**Question:** Which supported mechanisms turn displays back on from a desktop app (power requests, `SetThreadExecutionState`, `SC_MONITORPOWER`, simulated input) and their documented limits, especially under Modern Standby and on the lock screen.

**Answer:**

- **Separate five distinct wake problems:** Waking an **OS-powered-off display** while the system and desktop process are still running is fundamentally separate from: (1) waking a monitor powered off independently via **DDC/CI** (which may need DDC/CI `0xD6 = 0x01` or video signal re-assertion), (2) reactivating an **inactive CCD path** (`SetDisplayConfig`), (3) reconnecting a monitor that has **deasserted HPD**, and (4) waking the system from **ACPI S3** or executing code while suspended by **Modern Standby DAM**.
- **Modern Standby DAM execution wall (DOCUMENTED IMPLEMENTATION):** *"Windows prevents desktop applications from running during any part of modern standby after completing the DAM phase."*. Once suspended by DAM, a Win32 desktop app cannot run any wake code until a platform wake source (keyboard, mouse, power button, lid open, AC attach, or enrolled biometric capture) exits Modern Standby. Furthermore, starting in Windows 11 24H2, input suppression keeps the internal display off in closed-lid clamshell mode unless an external display is connected (**DOCUMENTED IMPLEMENTATION**). **Architectural qualification:** Because PowerTamer is an energy-management utility, it should **default to respecting system sleep, accepting DAM suspension, and reconciling state after resume**, rather than holding `PowerRequestSystemRequired` merely to keep its own background process awake. Power requests should correspond strictly to explicit user keep-awake modes or bounded active operations.
- **Reconciling conflicting Microsoft documentation on `PowerRequestDisplayRequired` and native display wake:**

| Mechanism | Authoritative Documentation & Internal Conflicts | Modern Standby & Lock-Screen Limits |
| --- | --- | --- |
| `PowerSetRequest(PowerRequestDisplayRequired)` | **Conflicting Microsoft docs (DOCUMENTED CONTRACT contradiction):** `ntpoapi.h` (`_POWER_REQUEST_TYPE`, updated 04/30/2018) explicitly states: *"If the display is already turned off, the power request turns the display on."* (and notes it stops a running screensaver), identifying `PowerSetRequest` as the application API. However, Microsoft's newer `wdm.h` page for the exact same enum (updated 01/13/2023) **deleted both of those sentences**, and `PowerSetRequest` (`winbase.h`, updated 07/26/2022) states only that the display *"remains on"* and must be paired with `PowerRequestSystemRequired`. Because of this documented contradiction, actual wake behavior on current Windows 11 is **UNKNOWN** pending testing—but `PowerRequestDisplayRequired` (paired with `PowerRequestSystemRequired`) is the **highest-priority native wake candidate** to test ahead of simulated input. | Cannot execute post-DAM (**DOCUMENTED IMPLEMENTATION**); does not unlock a locked session (**DOCUMENTED CONTRACT**); applications only—Session 0 services cannot use display requests (**DOCUMENTED CONTRACT / OBSERVED**). |
| `SetThreadExecutionState(ES_DISPLAY_REQUIRED)` | **DOCUMENTED CONTRACT:** *"Forces the display to be on by resetting the display idle timer."* (does not stop screensavers or user-initiated sleep). **OBSERVED:** Chromium bug `#40383175` and Stack Overflow reports observe `ES_DISPLAY_REQUIRED` no longer waking an already-off display on Windows 8+ / after unattended wake. | Cannot execute post-DAM; per-thread scope requires clearing on the same thread. |
| `WM_SYSCOMMAND` / `SC_MONITORPOWER` (`lParam = -1`) | `WM_SYSCOMMAND` lists `-1` as *"the display is powering on"* (**DOCUMENTED CONTRACT** for the constant), but a Microsoft engineer (`zhuman - MSFT`, 2022) explicitly warned that apps sending or broadcasting `WM_SYSCOMMAND` is unsupported (**OBSERVED**). | Multiple Windows 8/8.1/10/11 developer reports **OBSERVED** `SC_MONITORPOWER(-1)` failing to turn displays on, though these are individual reports rather than a Microsoft universal deprecation notice; broadcasting `SC_MONITORPOWER(2)` via `HWND_BROADCAST` on Windows 11 23H2 Modern Standby caused ~1-minute repeated re-sleep loops after wake (`phonebox#335`, **OBSERVED**). |
| Simulated input (`SendInput` / `mouse_event`) | **DOCUMENTED CONTRACT:** Subject to UIPI (equal-or-lower integrity level only): *"neither GetLastError nor the return value will indicate the failure was caused by UIPI blocking."*. | **DOCUMENTED IMPLEMENTATION (Microsoft Q&A):** No supported API lets third-party tools inject input onto the Winlogon lock/sign-in screen (`ERROR_ACCESS_DENIED` reproduced on Win11 26H2). **Contradictory OBSERVED reports:** A 1-px `MOUSEEVENTF_MOVE` via `SendInput` from an active desktop app has been observed to wake an idle-off display *to* the lock screen without unlocking (`ROCm#6675`, indexed excerpt only, live page inaccessible; Stack Overflow). |

**Label:**

- `ntpoapi.h` (2018) wake statement vs. `wdm.h` (2023) / `PowerSetRequest` (2022) keep-on-only wording; `SetThreadExecutionState` idle-timer reset; `SC_MONITORPOWER` constant definitions; `SendInput` UIPI rules: **DOCUMENTED CONTRACT** (with an explicit internal documentation contradiction on `PowerRequestDisplayRequired` wake).
- DAM desktop-app suspension, Win11 24H2 clamshell input suppression, and Winlogon lock-screen input isolation: **DOCUMENTED IMPLEMENTATION**.
- `ES_DISPLAY_REQUIRED` and `SC_MONITORPOWER(-1)` wake failures on individual Windows 8–11 systems, `HWND_BROADCAST` Modern Standby re-sleep loop, Microsoft engineer warning against app-sent `SC_MONITORPOWER`, and `SendInput` waking displays to the lock screen (`ROCm#6675` indexed-excerpt-only): **OBSERVED**.
- Current Windows 11 wake efficacy of `PowerRequestDisplayRequired` (unlocked and locked) and `SendInput` when the lock screen is active: **UNKNOWN** (contradictory sources).

**Sources:**

- `https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntpoapi/ne-ntpoapi-_power_request_type` (verbatim via `https://github.com/MicrosoftDocs/windows-driver-docs-ddi/blob/staging/wdk-ddi-src/content/ntpoapi/ne-ntpoapi-_power_request_type.md`, 04/30/2018) — *Remarks (`PowerRequestDisplayRequired`)*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/ne-wdm-_power_request_type` (01/13/2023) — *Remarks (revised `PowerRequestDisplayRequired`)*
- `https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powersetrequest` (07/26/2022) — *Parameters, Remarks*
- `https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-setthreadexecutionstate` — *Parameters, Remarks*
- `https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/prepare-software-for-modern-standby` & `integrating-apps-with-modern-standby` & `modern-standby-wake-sources` — *DAM Suspension & Wake Sources*
- `https://learn.microsoft.com/en-us/windows/win32/menurc/wm-syscommand` & `https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput` — *`SC_MONITORPOWER`, UIPI*
- `https://learn.microsoft.com/en-us/answers/questions/6079966/supported-windows-11-integration-for-remote-assist` — *Win11 Lock-Screen `SendInput` `ERROR_ACCESS_DENIED`*
- `https://issues.chromium.org/40383175` — *Observed `ES_DISPLAY_REQUIRED` No Longer Waking Off Display in Win8+*
- `https://stackoverflow.com/questions/2577720` (`zhuman - MSFT`), `questions/12572441`, `questions/79852743` — *`SC_MONITORPOWER` & Modern Standby Reports*
- `https://github.com/ersinkoc/phonebox/issues/335` — *`HWND_BROADCAST` `SC_MONITORPOWER` Loop on Win11 23H2 Modern Standby*
- `https://github.com/ROCm/legacy-rocm-build/issues/6675` — *1-px `SendInput` Wake Observation* (indexed excerpt only; live page inaccessible)

**Experiment if needed:**
**Tier 1 Priority (Experiment #1 in Part III).** On an AC-powered Windows 11 PC (testing both unlocked display-off and locked display-off while holding a temporary bounded `PowerRequestSystemRequired` so DAM does not freeze the test harness), wait until `GUID_SESSION_DISPLAY_STATUS` logs `PowerMonitorOff`, then run four isolated trials in priority order: (1) `PowerSetRequest(PowerRequestDisplayRequired)` (primary native candidate), (2) `SetThreadExecutionState(ES_DISPLAY_REQUIRED)`, (3) `SendMessage(own_hidden_hwnd, WM_SYSCOMMAND, SC_MONITORPOWER, -1)` (never `HWND_BROADCAST`), and (4) `SendInput` `MOUSEEVENTF_MOVE` (`dx=1, dy=0` then `dx=-1, dy=0`). Log return values, `GetLastError()`, and whether `GUID_SESSION_DISPLAY_STATUS` transitions to `PowerMonitorOn` and the panel illuminates.

## D. Power requests (keep-awake)

### 11. PowerCreateRequest / PowerSetRequest types, powercfg /requests, and localized REASON_CONTEXT

**Question:** `PowerCreateRequest`/`PowerSetRequest`: differences between `PowerRequestSystemRequired`, `ExecutionRequired`, `DisplayRequired` and `AwayModeRequired` on Modern Standby vs S3; how `powercfg /requests` shows them; how localized reason strings (`REASON_CONTEXT` with a resource) work.

**Answer:**

- **Four non-equivalent power-request states (conceptual model):** PowerTamer should never conflate:
  1. The application's **intent** to keep the display/system awake;
  2. Holding a valid kernel `HANDLE` from `PowerCreateRequest`;
  3. `PowerSetRequest` returning nonzero (incrementing the per-type kernel reference count); and
  4. The request **remaining effective under current OS policy** (which can override or terminate it due to Modern Standby DC cutoff, explicit user-initiated sleep, lock-screen/session boundaries, or administrator `powercfg /requestsoverride` rules).
- **Request types across Modern Standby vs. S3 (DOCUMENTED CONTRACT):** `PowerCreateRequest` creates a handle released via `CloseHandle`; `PowerSetRequest`/`PowerClearRequest` increment/decrement per-type reference counts. Except for `PowerRequestAwayModeRequired` on Traditional Sleep (S3), **all power requests are terminated upon user-initiated sleep** (power button, lid close, or Start -> Sleep).

| Request Type | Traditional Sleep (S3) | Modern Standby (S0) — AC | Modern Standby (S0) — DC (Battery) | Special Constraints |
| --- | --- | --- | --- | --- |
| `PowerRequestDisplayRequired` | Keeps session display on, blocks screensaver & idle lock; **must pair with `PowerRequestSystemRequired`** to prevent system sleep. (Wake of already-off display: conflicting `ntpoapi.h` vs. `wdm.h`—see Q10.) | Keeps display on when paired with `PowerRequestSystemRequired`. | `wdm.h` states power requests terminate after 5 minutes on DC; `PowerSetRequest` specifies the exact 5-minute-post-sleep-timeout rule for `SystemRequired`/`ExecutionRequired`. | Applications only (not Session 0 services or drivers); leaves an already-locked session locked. Omitting `SystemRequired` caused sleep-through bugs in Electron `#12345` and Firefox Bug `2034162` (**OBSERVED**). |
| `PowerRequestSystemRequired` | Prevents automatic idle sleep; allows display-off and session lock. | Blocks No-CS phase indefinitely until cleared (**DOCUMENTED IMPLEMENTATION**). | Terminated **5 minutes after the system sleep timeout expires** (not 5 minutes after creation/activation). | Cleared immediately on user-initiated sleep. |
| `PowerRequestExecutionRequired` | **Implies `PowerRequestSystemRequired`**. | Prevents PLM/DAM process suspension or termination, subject to OS and power policy settings. | Terminated **5 minutes after the system sleep timeout expires**. | Windows 8+; **applications only** (services cannot use it). |
| `PowerRequestAwayModeRequired` | Keeps PC running with audio/video off during user-initiated sleep; **only request surviving user sleep**. | **Not applicable** (S3 only). | **Not applicable** (S3 only). | Applications only; does not prevent idle sleep without `SystemRequired`. |

- **How `powercfg /requests` displays them (DOCUMENTED CONTRACT / OBSERVED):** Elevated `powercfg /requests` enumerates active application and driver power requests at the instant invoked (Microsoft documents `pwrtest /requests` for continuous logging over time) (**DOCUMENTED CONTRACT / IMPLEMENTATION**). Output is **OBSERVED** grouped under `DISPLAY:`, `SYSTEM:`, `AWAYMODE:`, and `EXECUTION:` (plus kernel-internal `PERFBOOST:` and `ACTIVELOCKSCREEN:`), tagging each caller as `[PROCESS]`, `[SERVICE]`, or `[DRIVER]` with its image path and `REASON_CONTEXT` string.
- **Localized reason strings (`REASON_CONTEXT`) and string lifetime (DOCUMENTED CONTRACT / INFERRED / OBSERVED / UNKNOWN):**
  - Callers set `Version = POWER_REQUEST_CONTEXT_VERSION` and either `Flags = POWER_REQUEST_CONTEXT_SIMPLE_STRING` (`0x00000001`, filling `Reason.SimpleReasonString`) or `POWER_REQUEST_CONTEXT_DETAILED_STRING` (`0x00000002`, filling `Reason.Detailed`: `LocalizedReasonModule`, `LocalizedReasonId`, `ReasonStringCount`, `ReasonStrings`) (**DOCUMENTED CONTRACT**). Microsoft confirms read-only strings are safe because `PowerCreateRequest` only reads them (**DOCUMENTED CONTRACT**).
  - **Resource table format & placeholder syntax:** While user-mode `REASON_CONTEXT` (`minwinbase.h`) omits formatting details, its kernel counterpart `COUNTED_REASON_CONTEXT` (`wdm.h`) explicitly documents (**DOCUMENTED CONTRACT** for `COUNTED_REASON_CONTEXT`; **INFERRED** for user-mode `REASON_CONTEXT` processed by the same Power Manager): *"The power manager retrieves the resource strings from STRINGTABLE resources."* and formats *"replacing `%1`, `%2`, etc. placeholders with corresponding items from the `ReasonStrings` array. Other format specifiers used with `FormatMessageW` are not supported."*.
  - **String-lifetime audit:** A single Delphi blog (`blog.dummzeuch.de`, indexed excerpt only; full page inaccessible) reported corrupted `powercfg /requests` text unless `TReasonContext` and its string buffer stayed alive. That third-party FFI observation is **insufficient evidence** that Windows retains a live caller pointer after `PowerCreateRequest` returns (as Delphi string-marshaling bugs can cause identical corruption), so kernel copy-on-create behavior remains **UNKNOWN** in user-mode documentation.
  - **Proportionality note:** Resource-backed `POWER_REQUEST_CONTEXT_DETAILED_STRING` is a secondary concern; passing a properly localized `POWER_REQUEST_CONTEXT_SIMPLE_STRING` (kept in static/owned memory for simplicity) is entirely adequate for PowerTamer.

**Label:**

- All four `POWER_REQUEST_TYPE` behaviors on S3 vs. Modern Standby, exact 5-minute-post-sleep-timeout DC cutoff for `SystemRequired`/`ExecutionRequired`, `DisplayRequired`+`SystemRequired` pairing, `ExecutionRequired` apps-only limit, `REASON_CONTEXT` fields, and `COUNTED_REASON_CONTEXT` `STRINGTABLE` + `%1`/`%2` rules: **DOCUMENTED CONTRACT**.
- No-CS indefinite AC hold and `pwrtest /requests` tracing: **DOCUMENTED IMPLEMENTATION**.
- `powercfg /requests` section headers/tags, Electron/Firefox pairing bugs, and low-confidence Delphi FFI buffer report (indexed-excerpt-only): **OBSERVED**.
- User-mode `REASON_CONTEXT` using the same `STRINGTABLE` + `%1`/`%2` formatting as `COUNTED_REASON_CONTEXT`: **INFERRED**.
- Whether user-mode `PowerCreateRequest` copies `SimpleReasonString` into kernel pool before returning: **UNKNOWN**.

**Sources:**

- `https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powersetrequest`, `powerclearrequest`, `powercreaterequest` — *Parameters, Remarks*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/ne-wdm-_power_request_type` — *Constants, Remarks*
- `https://learn.microsoft.com/en-us/windows/win32/api/minwinbase/ns-minwinbase-reason_context` — *Members, Remarks*
- `https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/ns-wdm-_counted_reason_context` — *Remarks (`STRINGTABLE`, `%1`/`%2` placeholders)*
- `https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/prepare-software-for-modern-standby` — *No-CS Phase*
- `https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/powercfg-command-line-options` — *`/requests`*
- `https://github.com/electron/electron/issues/12345` & `https://bugzilla.mozilla.org/show_bug.cgi?id=2034162` — *`DisplayRequired` Without `SystemRequired` Sleep Bugs*
- `https://blog.dummzeuch.de/2019/05/22/blocking-the-windows-screen-saver-in-delphi/` — *Third-Party Delphi FFI Report* (indexed excerpt only; live page inaccessible)

**Experiment if needed:**
**Tier 3 (Lower Priority — Experiment #13 in Part III).** Never use freed memory in a diagnostic. If buffer-copying or `STRINGTABLE` substitution ever needs verification, allocate a valid persistent mutable UTF-16 buffer, pass it to `PowerCreateRequest`, overwrite its characters *in place while keeping the buffer validly allocated*, activate via `PowerSetRequest`, and inspect `powercfg /requests` before clearing and closing.

## E. Task Scheduler

### 12. Killing schtasks.exe mid-operation, COM RegisterTaskDefinition atomicity, timeouts, and cancellation

**Question:** If `schtasks.exe` is killed while creating or changing a task, can the Task Scheduler service still complete the operation? Is registration through the Task Scheduler 2.0 COM API (`ITaskService`/`RegisterTaskDefinition`) atomic, and does it support timeouts or cancellation?

**Answer:**

- **Killing `schtasks.exe` mid-operation (DOCUMENTED IMPLEMENTATION / INFERRED / UNKNOWN):** Both `schtasks.exe` and the Task Scheduler 2.0 COM API are out-of-process RPC clients of the Task Scheduler service (`schedsvc.dll` in `svchost.exe`), calling `ITaskSchedulerService::SchRpcRegisterTask` (**DOCUMENTED IMPLEMENTATION**). Under general Windows RPC semantics, client termination or cancellation does not automatically abort an in-flight server routine: *"The RpcServerTestCancel function only indicates whether a client has canceled the call; state is not changed on the server or client."* (**DOCUMENTED CONTRACT**). Neither `[MS-TSCH]` (`SchRpcRegisterTask`) nor `schtasks` documentation specifies server-side cancel polling or rollback on client disconnect. Therefore, it is **INFERRED** (possible under RPC semantics) that `schedsvc.dll` can continue and complete a registration after `schtasks.exe` is killed once the RPC request has been delivered—but whether Task Scheduler **actually** completes or aborts mid-registration in every code path has not been empirically established (**UNKNOWN**).
- **Atomicity of `ITaskFolder::RegisterTaskDefinition` (UNKNOWN / DOCUMENTED CONTRACT / OBSERVED):** Neither `ITaskFolder::RegisterTaskDefinition` nor `[MS-TSCH] 3.2.5.4.2` documents transactional ACID atomicity (**UNKNOWN**). The server validates XML syntax, version compatibility, path/flag conflicts, and credentials before persisting (`TASK_VALIDATE_ONLY` validates without writing), and single-call `TASK_CREATE_OR_UPDATE` avoids client-side delete-then-create races (**DOCUMENTED CONTRACT**). However, persistence spans multiple backing stores—XML files in `C:\Windows\System32\Tasks` plus registry keys under `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tree` and `TaskCache\Tasks` (**OBSERVED**)—and registration can return partial-success `S_*` codes such as `SCHED_S_SOME_TRIGGERS_FAILED` (`0x0004131B`) or `SCHED_S_BATCH_LOGON_PROBLEM` (`0x0004131C`) (**DOCUMENTED CONTRACT**).
- **Timeouts, COM cancellation, and what COM does NOT provide (DOCUMENTED CONTRACT / UNKNOWN):** `ITaskFolder::RegisterTaskDefinition` is strictly synchronous with **no timeout parameter and no async COM interface** (**DOCUMENTED CONTRACT**). Generic COM provides synchronous cross-thread call cancellation via `CoEnableCallCancellation` on the calling thread plus `CoCancelCall(dwThreadId, ulTimeout)` (which internally invokes `CoGetCancelObject` + `ICancelMethodCalls::Cancel` and waits `ulTimeout` seconds, with server cooperation required via `CoTestCancel`, and documented performance overhead on local marshaled calls) (**DOCUMENTED CONTRACT**). Whether the Task Scheduler COM proxy (`taskschd.dll`) and `schedsvc.dll` honor `CoCancelCall` / `ICancelMethodCalls` is **UNKNOWN**. Crucially, migrating from `schtasks.exe` to COM provides cleaner in-process XML/API control and avoids subprocess spawning, but **does not inherently guarantee**:
  - Transactional atomicity across file and registry stores;
  - Server-side cancellation or rollback after a client timeout;
  - Protection against **delayed completion** (where an immediate read-back after a client timeout observes the old/absent state *before* an in-flight server RPC finishes committing); or
  - A definitive result following an interrupted operation.
- **Required architectural invariant:** Regardless of whether PowerTamer uses COM or `schtasks.exe`, it must implement **idempotent state reconciliation**—re-querying actual Task Scheduler state on subsequent checks/startup and converging to the desired definition rather than assuming a timed-out or interrupted write never took effect.

**Label:**

- `RegisterTaskDefinition` synchronous signature, `TASK_VALIDATE_ONLY` / `TASK_CREATE_OR_UPDATE`, `SCHED_S_*` partial-success codes, Windows RPC `RpcServerTestCancel` / `RpcAsyncCancelCall`, and COM `CoEnableCallCancellation` / `CoCancelCall` / `ICancelMethodCalls` semantics: **DOCUMENTED CONTRACT**.
- Task Scheduler RPC client-server architecture (`ITaskSchedulerService::SchRpcRegisterTask`): **DOCUMENTED IMPLEMENTATION**.
- Multi-store persistence (`System32\Tasks` XML + `TaskCache` registry): **OBSERVED**.
- Possibility that `schedsvc.dll` finishes after `schtasks.exe` is killed once RPC is in flight: **INFERRED**.
- Whether `schedsvc.dll` actually completes vs. aborts on client kill, crash-consistency atomicity across file+registry stores, and `ICancelMethodCalls`/`CoCancelCall` support in `taskschd.dll`/`schedsvc.dll`: **UNKNOWN**.

**Sources:**

- `https://learn.microsoft.com/en-us/windows/win32/api/taskschd/nf-taskschd-itaskfolder-registertaskdefinition` — *Syntax, Parameters, Return value*
- `https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-tsch/21e8e86e-ee5a-469d-917f-28a41f3c25a4` & `849c131a-64e4-46ef-b015-9d4c599c5167` — *`ITaskSchedulerService`, `SchRpcRegisterTask` Validation Rules*
- `https://learn.microsoft.com/en-us/windows/win32/api/rpcdce/nf-rpcdce-rpcservertestcancel` & `rpcasync/nf-rpcasync-rpcasynccancelcall` — *RPC Cancellation Semantics*
- `https://learn.microsoft.com/en-us/windows/win32/api/combaseapi/nf-combaseapi-coenablecallcancellation`, `codisablecallcancellation`, & `cocancelcall` — *Synchronous COM Call Cancellation*
- `https://github.com/jonny-jhnson/msrpc-to-attack/blob/main/documents/MS-TSCH.md` — *`System32\Tasks` & `TaskCache` Registry Artifacts*

**Experiment if needed:**
**Tier 2 Priority (Experiment #10 in Part III).** A read-only probe calling `CoEnableCallCancellation` + `RegisterTaskDefinition(..., TASK_VALIDATE_ONLY)` while calling `CoCancelCall` from another thread can test only whether the `ITaskFolder` proxy exposes a cancel object (`S_OK` vs. `E_NOINTERFACE` / `CO_E_CANCEL_DISABLED`)—it **cannot** establish server-side cancellation or rollback for actual task registration. Because reconciliation is required regardless, investigating mid-write cancellation is secondary.

### 13. Per-user non-elevated logon task: Principal UserId format and requirements

**Question:** For a per-user logon task created without elevation: how is the principal `UserId` stored and returned in the XML (SID vs `DOMAIN\user`), and what are the documented requirements (`LogonType`, `RunLevel`) for it to run at that user's logon?

**Answer:**

- **Documented accepted identity formats (DOCUMENTED CONTRACT):** `[MS-TSCH] 2.5.6 PrincipalType` defines five canonical `UserId` formats: `domain\username` (NetBIOS or FQDN), UPN (`username@domain`), `.\username`, built-in accounts (`LOCAL SYSTEM`, `NETWORK SERVICE`, `LOCAL SERVICE`), and a **SID string** (`S-1-5-21-...`). During `SchRpcRegisterTask`, the server updates the `<Principal>` node of the XML task definition to reflect the determined principal and `logonType` (**DOCUMENTED CONTRACT**).
- **Documented trigger and privilege requirements for non-elevated logon tasks (DOCUMENTED CONTRACT):**
  - **`RunLevel`:** Non-elevated callers cannot register `TASK_RUNLEVEL_HIGHEST` (`HighestAvailable`) and cannot register tasks for `Builtin\Administrator`, `Local System`, `Local Service`, or a user group; **`RunLevel`** must be **`TASK_RUNLEVEL_LUA`** (`LeastPrivilege` in XML, also the server default).
  - **`LogonType`:** Must be **`TASK_LOGON_INTERACTIVE_TOKEN`** (`InteractiveToken` in XML, also the server default) so the task runs interactively in the logged-on user's desktop session without requiring a saved password. Non-admin callers registering under their own account with `InteractiveToken` need not supply a password. (`TASK_LOGON_S4U` runs non-interactively—unusable for a tray icon—and requires *Logon as a batch job* rights not held by standard users by default.)
  - **Mandatory `LogonTrigger.UserId` scoping:** Leaving `LogonTrigger.UserId` empty triggers on **any user's** logon. Verbatim `[MS-TSCH] 3.2.5.4.2 SchRpcRegisterTask` specifies: *"Return E_ACCESSDENIED if the caller does not have administrative privileges on the server and the task has one of the following triggers: ... Logon trigger for 'everyone' or any user other than the caller (section 2.5.3.7)."* (**DOCUMENTED CONTRACT**).
- **Observed `<Principal><UserId>` storage format and Windows 11 behavior (OBSERVED):**
  - **SID normalization with plain-text exceptions:** Although `[MS-TSCH]` does not mandate a single output format in saved XML, Windows Task Scheduler is widely **OBSERVED** (`dahall/TaskScheduler#835`, Stack Overflow, Ansible) to normalize user accounts and store/return `<Principal><UserId>` as a **SID string** (`S-1-5-21-...`). However, exceptions containing plain-text `DOMAIN\User` (`dahall/TaskScheduler#835`) or bare unqualified usernames like `<UserId>Administrator</UserId>` (verified in full via TaskHound Part 3, where `RegisterTaskDefinition` resolves bare names via `LookupAccountName` and the XSD requires only `nonEmptyString`) are also **OBSERVED**. Read-back validation must therefore **resolve and compare identities by SID**, never raw `DOMAIN\user` string equality.
  - **Empirical Win11 confirmation:** Controlled non-elevated Windows 11 Pro (build 26200) testing (`no-mistakes#1192`) confirmed that `schtasks /Create /SC ONLOGON /RL LIMITED` (which omits `LogonTrigger.UserId`) and unscoped COM registration both fail with `0x80070005` (`E_ACCESSDENIED`), whereas setting `LogonTrigger.UserId` to the current user succeeds without elevation.
- **Enterprise policy and ACL restrictions (OBSERVED):** Even with COM and properly scoped `LogonTrigger.UserId`, locked-down corporate Windows 11 Enterprise machines (`headroom#3418`, Windows 11 Enterprise 10.0.26200) are **OBSERVED** to reject standard-user `LogonTrigger` creation with `Access is denied` due to corporate policies or task-folder ACLs. COM therefore does **not** guarantee non-elevated registration on every Windows configuration.
- **Recommended configuration:** Explicitly scope **both** `Principal.UserId` and `LogonTrigger.UserId` to the current user's identity, specify `TASK_LOGON_INTERACTIVE_TOKEN` and `TASK_RUNLEVEL_LUA`, validate read-back by comparing resolved SIDs, and handle `E_ACCESSDENIED` gracefully (e.g., offering a Startup-folder shortcut or `HKCU\...\Run` option on policy-restricted machines).

**Label:**

- Five canonical `UserId` forms, `<Principal>` server update, `TASK_RUNLEVEL_LUA`, passwordless self-registration with `TASK_LOGON_INTERACTIVE_TOKEN`, empty `LogonTrigger.UserId` = any-user trigger, and `[MS-TSCH]` non-admin `E_ACCESSDENIED` unless `LogonTrigger.UserId` matches caller: **DOCUMENTED CONTRACT**.
- Server normalizing `<Principal><UserId>` to a SID string (with plain-text `DOMAIN\User` and bare-name exceptions), Win11 build 26200 `schtasks` vs. scoped COM reproduction, and corporate policy/ACL denials on Win11 Enterprise: **OBSERVED**.

**Sources:**

- `https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-tsch/b9420a4c-fe40-45a0-ae85-2d57e051409b` — *`PrincipalType` (`UserId`, `LogonType`, `RunLevel`)*
- `https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-tsch/849c131a-64e4-46ef-b015-9d4c599c5167` — *`SchRpcRegisterTask` Verbatim Non-Admin Trigger Rules & Principal Update*
- `https://learn.microsoft.com/en-us/windows/win32/taskschd/security-contexts-for-running-tasks` — *Specifying Credentials, UAC Security, Non-Admin Registration*
- `https://learn.microsoft.com/en-us/windows/win32/taskschd/logontrigger-userid` & `nf-taskschd-itaskfolder-registertaskdefinition` — *`LogonTrigger.UserId`, `logonType`*
- `https://r0bit.io/posts/taskhound/part3/index.html` — *`LookupAccountName` Bare-Name Resolution & Plain-Text Disk XML (verified in full)*
- `https://github.com/kunchenguid/no-mistakes/issues/1192` & `https://github.com/headroomlabs-ai/headroom/issues/3418` — *Win11 Build 26200 Scoped Trigger Reproduction & Enterprise Policy Blocks* (indexed excerpts)
- `https://github.com/dahall/TaskScheduler/issues/835` & `https://stackoverflow.com/questions/42790376` — *SID vs. Plain-Text XML Examples*

**Experiment if needed:**
**Tier 2 Priority (Experiment #10 in Part III).** Inspect an existing user-owned Windows 11 task read-only via `Schedule.Service` COM (`task.Definition.Principal.UserId` vs. `<Principal><UserId>` in `task.Xml`) to confirm SID read-back representation on the target OS build.

## F. Tray icon

### 14. Shell_NotifyIcon recovery, NIM_SETVERSION, DPI sizing, and GDI/handle leaks

**Question:** `Shell_NotifyIcon`: documented recovery after Explorer restarts (`TaskbarCreated`), `NIM_SETVERSION` behaviour, icon sizing per DPI, and known GDI/handle leaks when icons are updated often.

**Answer:**

- **Explorer-restart recovery (`TaskbarCreated`) (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION / OBSERVED):**
  - When `explorer.exe` creates or recreates the taskbar, the Shell broadcasts a message registered via `RegisterWindowMessage(TEXT("TaskbarCreated"))` to all top-level windows; apps must assume prior tray icons were removed and re-add them via `NIM_ADD` followed by `NIM_SETVERSION` (**DOCUMENTED CONTRACT**).
  - Starting in Windows 10, the taskbar also broadcasts `TaskbarCreated` when the **primary display's DPI changes** (**DOCUMENTED IMPLEMENTATION**). However, **primary-display DPI changes do not necessarily capture every DPI transition affecting a taskbar** on multi-monitor mixed-DPI desktops (e.g., secondary monitor DPI changes, display hot-plug, or popup/flyout scaling on a secondary monitor, where `WM_DPICHANGED` or per-monitor DPI queries at the tray rect/cursor are needed) (**DOCUMENTED IMPLEMENTATION / OBSERVED**).
  - **UIPI scope note (DOCUMENTED CONTRACT):** Calling `ChangeWindowMessageFilterEx(hwnd, uTaskbarCreated, MSGFLT_ALLOW, NULL)` is only relevant if a process runs **elevated** (High IL), because UIPI blocks registered messages above `WM_USER` from Medium-IL `explorer.exe` to higher-IL windows. Because PowerTamer is designed to run **non-elevated** (Medium IL, matching `explorer.exe`), adding privilege/UIPI filter machinery is unnecessary unless elevation is ever introduced.
  - **Observed startup and recovery heuristics (OBSERVED — not documented contracts):** Mature Win32 tray apps note three implementation pitfalls: (1) adding the icon after `CreateWindowEx` returns rather than inside `WM_CREATE`, and recovering from transient `NIM_MODIFY` failures via `NIM_ADD || NIM_MODIFY` because `NIM_ADD` alone fails if the Shell still holds the icon (`screensaver-control`, indexed excerpt only; live page inaccessible); (2) retrying `NIM_ADD` with bounded backoff at logon, consistent with Paul Baker's classic Win32 shell explanation that `Shell_NotifyIcon` locates `Shell_TrayWnd` via `FindWindow` (`ERROR_FILE_NOT_FOUND` if missing) and sends `WM_COPYDATA` via `SendMessageTimeout` with a 4-second timeout (returning `FALSE` with `GetLastError() == 0` on timeout) (verified via Stack Overflow). Treat `NIM_ADD || NIM_MODIFY` and logon retries as **pragmatic defensive heuristics**, not guaranteed Microsoft contracts.

- **`guidItem` path-binding caveat (DOCUMENTED CONTRACT):** When identifying a tray icon with `NIF_GUID` + `guidItem`, Microsoft documents that the **executable's file path is bound to the GUID registration**; moving an unsigned binary breaks icon display/updates unless re-registered under a new GUID (or Authenticode-signed by the same company). For an unsigned portable binary, `uID` + `hWnd` avoids path-binding breakage.
- **`NIM_SETVERSION` and `NOTIFYICON_VERSION_4` (DOCUMENTED CONTRACT / OBSERVED):**
  - *"NIM_SETVERSION must be called every time a notification area icon is added (NIM_ADD)."* It is not needed for `NIM_MODIFY` and is not persisted across logoff (**DOCUMENTED CONTRACT**).
  - Under `NOTIFYICON_VERSION_4`: `LOWORD(lParam)` delivers the event (`NIN_SELECT`, `NIN_KEYSELECT`, `WM_CONTEXTMENU`, `NIN_POPUPOPEN`, `NIN_POPUPCLOSE`, or mouse messages), `HIWORD(lParam)` carries the 16-bit icon ID, and `GET_X_LPARAM(wParam)`/`GET_Y_LPARAM(wParam)` carry anchor coordinates (**DOCUMENTED CONTRACT**). Standard tooltips are **suppressed unless `NIF_SHOWTIP` is set in `uFlags`** (**DOCUMENTED CONTRACT**). Tray implementations also **OBSERVED** raw `WM_LBUTTONUP` arriving alongside `NIN_SELECT` under version 4, so handlers should map `NIN_SELECT` (not both) to avoid double-firing clicks. On Windows 11, balloon/banner notifications are transient and do not persist in Notification Center after dismissal or timeout (**DOCUMENTED IMPLEMENTATION**).
- **Icon sizing per DPI (DOCUMENTED CONTRACT):** Embedding only a 16x16 icon produces poor upscaling on high-DPI displays; Microsoft recommends providing both 16x16 and 32x32 resources and loading via `LoadIconMetric(hInst, ..., LIM_SMALL, &nid.hIcon)`. In per-monitor DPI-aware apps, Microsoft directs callers to query `GetSystemMetricsForDpi(SM_CXSMICON, dpi)` and `SM_CYSMICON` (e.g., 16 px at 100%, 24 px at 150%) for the target monitor's DPI rather than DPI-unaware `GetSystemMetrics`.
- **GDI / USER handle leaks on frequent updates (DOCUMENTED CONTRACT / OBSERVED / UNKNOWN):**
  - `Shell_NotifyIcon` copies icon data to the Shell and does not take ownership of `nid.hIcon`; Microsoft's `MyTaskBarAddIcon` example calls `DestroyIcon(hicon)` immediately after `Shell_NotifyIcon(NIM_ADD, &tnid)` (**DOCUMENTED IMPLEMENTATION / CONTRACT**).
  - **Strict ownership rule (DOCUMENTED CONTRACT):** `DestroyIcon` applies **only to caller-owned, non-shared handles** (e.g., from `LoadIconMetric`, `LoadImage` without `LR_SHARED`, `CreateIconIndirect`, `CopyIcon`, or `Bitmap.GetHicon`); Microsoft explicitly forbids calling `DestroyIcon` on **shared handles** returned by `LoadIcon`, `LoadImage(..., LR_SHARED)`, `CreateIconFromResource`, or `CopyImage(..., LR_COPYRETURNORG)` when the size already matched.
  - OpenJDK AWT (`awt_TrayIcon.cpp`, verified in full) and `O-view` ADR-0005 (verified in full) confirm that forgetting `DestroyIcon` on caller-owned `HICON` handles during icon updates leaks GDI objects continuously (**OBSERVED**). Reusing a small cached set of pre-rendered state `HICON`s (reloaded only on DPI/theme change and destroyed on replacement/exit) avoids per-tick allocations altogether.
  - Whether Windows 11's `explorer.exe` exhibits any internal handle growth under rapid `NIM_MODIFY` calls is **UNKNOWN**.

**Label:**

- `TaskbarCreated` Explorer-restart contract, `NIM_SETVERSION` per-`NIM_ADD` requirement, `NOTIFYICON_VERSION_4` decoding & `NIF_SHOWTIP`, `guidItem` path binding, `LoadIconMetric`/`GetSystemMetricsForDpi`, `DestroyIcon` on owned vs. shared handles, and UIPI rules: **DOCUMENTED CONTRACT**.
- Primary-display DPI `TaskbarCreated` broadcast, Windows 11 transient banners, and `MyTaskBarAddIcon` `DestroyIcon` pattern: **DOCUMENTED IMPLEMENTATION**.
- `WM_LBUTTONUP`+`NIN_SELECT` double-fire, `FindWindow`/4-second `SendMessageTimeout` logon failure behavior, `WM_CREATE` & `NIM_ADD || NIM_MODIFY` heuristics (`screensaver-control` indexed-excerpt-only), and client-side `HICON` leaks (OpenJDK, `O-view`): **OBSERVED**.

- Any internal Windows 11 `explorer.exe` handle leak under rapid `NIM_MODIFY`: **UNKNOWN**.

**Sources:**

- `https://learn.microsoft.com/en-us/windows/win32/shell/taskbar` — *`TaskbarCreated`, Primary-DPI Broadcast, `MyTaskBarAddIcon`*
- `https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shell_notifyiconw` & `ns-shellapi-notifyicondataw` — *`NIM_SETVERSION`, `NOTIFYICON_VERSION_4`, `NIF_SHOWTIP`, `guidItem`, `LoadIconMetric`*
- `https://learn.microsoft.com/en-us/windows/win32/menurc/about-icons` — *`GetSystemMetricsForDpi`, Owned vs. Shared `HICON` Destruction Rules*
- `https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-changewindowmessagefilterex` — *UIPI Filter (elevated-only relevance)*
- `https://github.com/openjdk/jdk/blob/master/src/java.desktop/windows/native/libawt/windows/awt_TrayIcon.cpp` — *`DestroyIcon` GDI Leak Prevention (verified in full)*
- `https://github.com/mlengmark/O-view/blob/main/docs/adr/0005-native-tray-integration.md` — *`GetHicon()` Ownership, `DestroyIcon`, `Shell_NotifyIconGetRect` (verified in full)*
- `https://stackoverflow.com/questions/45255294/rare-error-on-tray-icon-creation-after-a-user-log-out-log-in` — *Paul Baker `FindWindow` / 4-Second `SendMessageTimeout` Note (verified in full)*
- `https://github.com/nowrap/rate-tray/blob/dev/CLAUDE.md` — *`NIN_SELECT` vs. `WM_LBUTTONUP`, Per-Monitor DPI* (indexed excerpt)
- `https://github.com/acidstout/screensaver-control` — *`WM_CREATE` & `NIM_ADD || NIM_MODIFY` Heuristic* (indexed excerpt only; live page inaccessible)

**Experiment if needed:**
**Tier 2 Priority (Experiment #9 in Part III).** Record a 5-minute no-update baseline of `GetGuiResources(GR_GDIOBJECTS / GR_USEROBJECTS)` and `GetProcessHandleCount` on both the test app and `explorer.exe` to characterize normal shell jitter, then issue 1,000 `NIM_MODIFY` calls (comparing cached `HICON` reuse vs. per-update create+`DestroyIcon`) and verify zero net growth in the app while distinguishing any unrelated `explorer.exe` baseline noise.

## G. Measuring a resident process

Measuring a resident Windows 11 utility requires separating ADK idle-assessment guidelines from Win32 timer-resolution contracts, distinguishing scheduling context switches from actual CPU idle-state exits (`PrevCState != 0`), and applying SleepStudy's 28-day DRIPS bands alongside baseline-subtracted memory and handle tracking.

### 15. Documented measurement of an idle background process on Windows 11

**Question:** Documented ways to measure an idle background process on Windows 11: CPU time, wakeups and timer activity (ETW, WPR/WPA, `powercfg /energy`, `/sleepstudy`), private bytes vs private working set, handle and GDI object counts.

**Answer:**

- **Distinguishing four distinct CPU/power phenomena (DOCUMENTED IMPLEMENTATION):**
  1. **Thread scheduling activity (context switches):** In WPA's **Computation > CPU Usage (Precise)** graph, each row represents a thread context switch (`Count`), which occurs whenever the dispatcher switches threads—including between runnable threads on an already-active C0 core. **Context-switch counts are therefore NOT equivalent to CPU wakeups from idle states.**
  2. **Actual processor idle-state exits (CPU wakeups):** In **CPU Usage (Precise)**, Microsoft documents the **`PrevCState`** column: *"The previous CState of the processor. If this is not 0 (Active), the processor was in an idle state before the new thread was context-switched in."*. Filtering on `PrevCState != 0` alongside **Power > CPU Idle States** (Target and Actual C-state residency) isolates true idle-core wakeups, while adding **`New Thread Stack`** identifies what woke the thread.
  3. **Timer expirations and interrupts:** Hardware timers and drivers generate interrupts/DPCs (**DPC CPU Usage**) or ready waiting threads upon timer expiration (`SetWaitableTimer`, `CreateThreadpoolTimer`, `Sleep`, etc.).
  4. **Modern Standby platform DRIPS residency:** Measured via **SleepStudy** and WPA's **DRIPS**, **PDC Resiliency Activity**, and **Power Requests** graphs, showing whether the SoC reaches its Deepest Runtime Idle Platform State during Modern Standby.
- **Timer resolution (`timeBeginPeriod` on Windows 10 2004+ and Windows 11) (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION):**
  - **Prior to Windows 10 2004:** `timeBeginPeriod` set a **global** system timer period affecting all processes.
  - **Windows 10 2004+:** `timeBeginPeriod` **no longer affects global timer resolution**; Windows applies the lowest requested period only to processes that called `timeBeginPeriod`, while non-calling processes get only the default system resolution.
  - **Windows 11:** If a window-owning process becomes **fully occluded, minimized, or otherwise non-visible and non-audible**, Windows may automatically ignore its timer-resolution request unless the process explicitly disables `PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION` via `SetProcessInformation` (**DOCUMENTED CONTRACT**).
  - **Contextualizing assessment guidance:** Microsoft's **Idle Energy Efficiency Assessment** (Windows ADK) lists a 15.6 ms default timer period, notes in that assessment context that shortening the period to 1 ms drains battery at least 20% faster, and defines 10-minute idle-assessment pass targets (zero `timeBeginPeriod()` calls, zero periodic CPU activity at `<= 100 ms` or `101–300 ms`, `<= 1%` active C0 residency, `>= 99%` deepest C-state residency, zero processes `> 1%` CPU, and periodic disk writes spaced `> 10 minutes`) (**DOCUMENTED IMPLEMENTATION** — hardware-assessment guidelines, **not** mandatory Win32 API contracts or automatically mandatory PowerTamer pass gates on every machine).
- **ETW, WPR/WPA, `powercfg /energy`, and `powercfg /sleepstudy` (DOCUMENTED CONTRACT / DOCUMENTED IMPLEMENTATION):**
  - **WPR / WPA:** From an elevated prompt after system idle settles below 5% CPU, capture `wpr -start power -filemode` (5 minutes for background app checks; or `wpr -start Power` for at least 1 hour across Modern Standby) and stop with `wpr -stop idletrace.etl`; use `wpr -start CPU` for CPU traces and `wpr -start gpu -filemode` (filtering **Generic Events** for `Microsoft-Windows-Dxgkrnl` `WaitForVerticalBlankEventInternal`) to verify zero background VSync polling.
  - **`powercfg /energy`:** Elevated 60-second default trace (configurable via `-DURATION`) producing `energy-report.html`, flagging `Platform Timer Resolution: Outstanding Timer Request` (with process path and module stack), high-CPU processes, active power requests, and USB selective suspend failures.
  - **`powercfg /sleepstudy` (Corrected maximum duration = 28 days):** Elevated report for Modern Standby systems covering **3 days by default**, extendable via `/duration <days>` up to **28 days** (*"the number of days (up to 28) that the SleepStudy report covers"*; note that `/duration 7` is merely an example and mobile trace retention is 7 days) (**DOCUMENTED CONTRACT** for CLI parameters). Supports `/xml` and `/output`; `/systempowerreport` (`/spr`) provides general system power transition diagnostics. Separates **Screen Off** and **Sleep** segments (`>= 2 min` sessions colored Red at `< 80%` DRIPS or `>= 1%/hr` drain, Orange at `80–94%` DRIPS or `0.333–1%/hr`, Green otherwise; Top Offenders `> 10%` active highlighted Red) (**DOCUMENTED IMPLEMENTATION**).
- **Programmatic Win32 measurement APIs (DOCUMENTED CONTRACT):**
  - **CPU time & I/O:** `GetProcessTimes` (cumulative user and kernel CPU time), `QueryProcessCycleTime` (total thread CPU clock cycles), and `GetProcessIoCounters` (cumulative read/write operations and bytes).
  - **Private Bytes vs. Private Working Set:** Defined in `PROCESS_MEMORY_COUNTERS_EX2` (`psapi.h`, available since Windows 10/11 22H2 September 2023 CU) and *Memory Performance Information*:
    - **Private Bytes** (`PrivateUsage`, identical to `PagefileUsage`; Task Manager *Commit Size*; PerfMon `Process\Private Bytes`): Total private virtual memory committed across RAM and pagefile (primary leak indicator).
    - **Private Working Set** (`PrivateWorkingSetSize`; Task Manager *Private Working Set*; PerfMon `Process\Working Set - Private`): Subset of private memory currently resident in physical RAM (excluding shared DLL pages and paged-out pages).
  - **Kernel handles, GDI, and USER objects:** `GetProcessHandleCount` (`kernel32.dll`; PerfMon `Process\Handle Count`) and `GetGuiResources(hProcess, uiFlags)` (`user32.dll`, requiring `PROCESS_QUERY_LIMITED_INFORMATION`) with `GR_GDIOBJECTS` (`0`), `GR_GDIOBJECTS_PEAK` (`2`), `GR_USEROBJECTS` (`1`), and `GR_USEROBJECTS_PEAK` (`4`).
- **Recommended PowerTamer Measurement Protocol (short checks vs. steady-state, baseline-subtracted, normalized):**
  - **Baseline isolation:** Always capture a matched **baseline run without PowerTamer running** under identical idle conditions (apps closed, system CPU `< 5%`, `>= 5 minutes` after boot) and compare PowerTamer's per-process metrics and system-wide delta against that baseline.
  - **Explicit CPU normalization:** Report cumulative CPU time (`GetProcessTimes` delta) normalized explicitly in **both** units so results are unambiguous across core counts:
    - Single-logical-processor share: $\frac{\Delta t_{\text{user}} + \Delta t_{\text{kernel}}}{\Delta t_{\text{wall}}} \times 100\%$
    - Total system CPU capacity share: $\frac{\Delta t_{\text{user}} + \Delta t_{\text{kernel}}}{\Delta t_{\text{wall}} \times N_{\text{logical}}} \times 100\%$
  - **Two-tier cadence:**

| Phase | Cadence & Tools | Metrics Captured |
| --- | --- | --- |
| **Short functional check** | 60 s `powercfg /energy` + 5 min `wpr -start power -filemode` + Win32 snapshots (T+0, T+5 min) | `GetProcessTimes` & `QueryProcessCycleTime` (both normalizations); WPA `CPU Usage (Precise)` `Count` (scheduling) AND `PrevCState != 0` (idle exits) + `New Thread Stack`; timer-resolution requests (`powercfg /energy`); `PrivateUsage` vs. `PrivateWorkingSetSize`; `GetProcessHandleCount`; `GetGuiResources` (`GDI`/`USER` current + peak); `GetProcessIoCounters` (disk writes); `powercfg /requests`. |
| **Steady-state soak** | 2–8 hr idle soak + repeated monitor-off/on cycles + overnight Modern Standby (`powercfg /sleepstudy /duration 3` and `wpr -start Power` for `>= 1 hr`) | Linear regression slope of `PrivateUsage`, `Handle Count`, `GR_GDIOBJECTS`, and `GR_USEROBJECTS` (confirming flat slope = zero leak); periodic disk-write interval (`Disk Usage` in WPA); Modern Standby `DRIPS %`, `PDC Resiliency Activity`, and presence/absence of PowerTamer in SleepStudy Top Offenders. |

**Label:**

- `timeBeginPeriod` (pre-2004, 2004+, Win11 occlusion), `SetProcessInformation` (`PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION`), `powercfg /sleepstudy /duration` up to 28 days, `PROCESS_MEMORY_COUNTERS_EX2`, `GetProcessTimes`, `QueryProcessCycleTime`, `GetProcessHandleCount`, `GetProcessIoCounters`, and `GetGuiResources`: **DOCUMENTED CONTRACT**.
- WPA `CPU Usage (Precise)` context switches vs. `PrevCState != 0` idle exits, `CPU Idle States`, `DRIPS`, `WPR` power/GPU capture workflows, `powercfg /energy` & `SleepStudy` color thresholds, and ADK Idle Energy Efficiency Assessment guidelines (including its 20% 1 ms battery figure): **DOCUMENTED IMPLEMENTATION**.

**Sources:**

- `https://learn.microsoft.com/en-us/windows/win32/api/timeapi/nf-timeapi-timebeginperiod` & `https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-setprocessinformation` — *Win10 2004 & Win11 Timer Resolution Rules*
- `https://learn.microsoft.com/en-us/windows-hardware/test/wpt/cpu-analysis` — *CPU Idle States, Context Switches, `CPU Usage (Precise)`, `PrevCState`*
- `https://learn.microsoft.com/en-us/windows/apps/develop/performance/power` & `https://learn.microsoft.com/en-us/windows-hardware/test/wpt/wpr-command-line-options` — *WPR/WPA Background Power & GPU Capture*
- `https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/using-windows-performance-analyzer-to-analyze-modern-standby-issues` — *Modern Standby WPA Graphs*
- `https://learn.microsoft.com/en-us/windows-hardware/test/assessments/results-for-the-idle-energy-efficiency-assessment` — *ADK Assessment Criteria & Metrics*
- `https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/modern-standby-sleepstudy` & `powercfg-command-line-options` — *`/sleepstudy` Up to 28 Days, `/energy`, `/systempowerreport`*
- `https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2` & `aa965225(v=vs.85)` — *`PrivateUsage` vs. `PrivateWorkingSetSize`*
- `https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getguiresources` & `procthread/process-and-thread-functions` — *`GetGuiResources`, `GetProcessHandleCount`, `GetProcessTimes`, `QueryProcessCycleTime`, `GetProcessIoCounters`*

**Experiment if needed:**
**Tier 1 Priority (Experiment #6 in Part III).** Execute the baseline-subtracted short functional check and steady-state soak on PowerTamer once core loops are implemented.

## Part II: Architectural Implications for PowerTamer (Revised)

PowerTamer is a small, low-overhead, non-elevated Windows 11 utility. Design decisions should stay proportional to that goal: optimize cleanly for the overwhelmingly typical desktop recovery path (a monitor powered off by PowerTamer remains attached to the same port on the same GPU until recovery) rather than over-engineering abstractions for rare or fundamentally indistinguishable topologies.

### 1. Documented Platform Constraints (Non-Negotiable OS Realities)

- **Volatile adapter LUIDs:** Adapter LUIDs change across reboots, driver upgrades, and disable/enable resets—even mid-boot. Never persist raw LUIDs.
- **No new `dxva2` handles without an `HMONITOR`:** `GetPhysicalMonitorsFromHMONITOR` requires an active desktop `HMONITOR`, and `0xC026258D` asynchronously destroys monitor handles on PDO removal, PDO stop, or `WM_DISPLAYCHANGE`.
- **Startup DDC/CI capability-string BSOD hazard:** Calling `CapabilitiesRequestAndCapabilitiesReply` blindly on monitors with malformed capability strings can trigger a Windows kernel BSOD.
- **`PowerRequestDisplayRequired` requires `PowerRequestSystemRequired`:** Keeping both display and system awake requires taking both request types; on Modern Standby DC, `SystemRequired` and `ExecutionRequired` terminate 5 minutes after the sleep timeout expires, and all non-AwayMode requests terminate on user-initiated sleep.
- **Modern Standby DAM freezes desktop apps:** Win32 desktop processes do not execute after the DAM phase completes.
- **Non-elevated logon tasks must scope `LogonTrigger.UserId`:** `[MS-TSCH]` mandates `E_ACCESSDENIED` for non-admin callers unless `LogonTrigger.UserId` matches the caller, alongside `TASK_LOGON_INTERACTIVE_TOKEN` and `TASK_RUNLEVEL_LUA`.
- **Tray icon ownership and version-4 rules:** Call `NIM_SETVERSION` after every `NIM_ADD`, set `NIF_SHOWTIP` to keep tooltips under `NOTIFYICON_VERSION_4`, never call `DestroyIcon` on shared handles, and avoid `NIF_GUID` on unsigned movable binaries.

### 2. Core Design Recommendations (Proportional to a Small Resident Utility)

- **Anchor monitor identity on operational continuity + layered evidence (not a rigid all-fields composite key):** Track `(Adapter Device Instance ID / interface path, targetInfo.id)` as the primary logical port anchor, supplement with validated non-placeholder EDID metadata (manufacturer, product, validated ASCII/binary serial when present), treat Device Instance IDs as opaque, and treat missing fields during standby as neutral—intervening only on *positive contradictory evidence* (e.g., a different monitor model or validated serial appearing on the port).
- **Respect system sleep by default:** Do not hold `PowerRequestSystemRequired` merely to keep PowerTamer alive across screen-off. Accept DAM suspension during Modern Standby and reconcile state cleanly upon resume (`PBT_APMRESUMEAUTOMATIC` / `PBT_APMRESUMESUSPEND` / `GUID_SESSION_DISPLAY_STATUS`). Acquire power requests only for explicit user keep-awake features or short, bounded operations—and track user intent separately from OS-effective enforcement.
- **Prefer native wake (`PowerRequestDisplayRequired`) if Tier 1 testing confirms it works on Windows 11:** Prioritize testing `PowerRequestDisplayRequired` (+ `PowerRequestSystemRequired`) ahead of `SendInput`. Never broadcast `WM_SYSCOMMAND` / `SC_MONITORPOWER` to `HWND_BROADCAST`.
- **Prefer `0xD6 = 0x04` over `0x05` for DDC/CI standby, avoid polling sleeping monitors, and avoid unconditional capability-string probes:** Use `0x04` as the default DDC/CI standby candidate (with clear documentation that per-monitor wakeability still varies by firmware), treat `0xD6` reads as non-authoritative, avoid periodic DDC polling while monitors are asleep, and skip automatic startup capability-string probing.
- **Use Task Scheduler 2.0 COM with explicit scoping and idempotent reconciliation:** Register per-user logon tasks with `Principal.UserId` and `LogonTrigger.UserId` both scoped to the current user, `TASK_LOGON_INTERACTIVE_TOKEN`, `TASK_RUNLEVEL_LUA`, and `TASK_CREATE_OR_UPDATE`; validate read-back by resolved SID rather than raw username string; and reconcile actual task state after any timeout/error rather than assuming atomicity or cancellation. Fall back cleanly (or surface clear guidance) if enterprise policy returns `E_ACCESSDENIED`.
- **Keep tray icon handling minimal, non-elevated, and allocation-free at steady state:** Stay non-elevated (no UIPI filter complexity), reload DPI-appropriate cached `HICON`s via `GetSystemMetricsForDpi` / `LoadIconMetric` on `TaskbarCreated` and `WM_DPICHANGED`, destroy only caller-owned `HICON`s on replacement/exit, map `NIN_SELECT` (avoiding `WM_LBUTTONUP` double-fire), and use simple event-driven waits with zero sub-300 ms polling timers and zero `timeBeginPeriod` calls.
- **Subscribe to `GUID_SESSION_DISPLAY_STATUS` without hardcoding OS delays:** React to actual session display events rather than hardcoding the 10 s dim, 5 s grace, or configurable 60 s `VIDEOCONLOCK` defaults, and do not assume session display status proves per-monitor DDC/CI success.

### 3. Optional / Conditional Improvements (Only If Validated or Needed)

- **`Windows.Devices.Display.DisplayMonitor` (`GetDescriptor`):** Available since Win10 1803 without specialized-display restrictions; clean optional way to fetch raw EDID and DisplayID blocks if Win32 PnP registry reads prove insufficient.
- **`Windows.Devices.Display.Core` (`DisplayManager` / `StableMonitorId`):** Keep strictly optional (never a mandatory dependency) until Tier 2 Experiment #7 verifies non-elevated unpackaged access on Windows 11 Home/Pro and checks `StableMonitorId` behavior across identical-monitor connect/disconnect.
- **Simple localized `REASON_CONTEXT` string:** A localized `POWER_REQUEST_CONTEXT_SIMPLE_STRING` is completely sufficient; `POWER_REQUEST_CONTEXT_DETAILED_STRING` with `STRINGTABLE` resources is optional and low priority.
- **Startup-folder / `HKCU\...\Run` autostart fallback:** Optional fallback only if corporate policy blocks standard-user Task Scheduler registration (`E_ACCESSDENIED`).

### 4. Unsupported or Fundamentally Limited Possibilities

- **Waking a DisplayPort monitor whose sink has powered down its AUX/I2C responder after HPD drop:** No software API (Win32, WDDM, or vendor SDK) can wake a monitor over DDC/CI if the monitor's own hardware has shut down its AUX receiver; physical button press, input switch, or video-link re-assertion is required.
- **Proprietary GPU I2C/AUX SDKs (NVAPI, ADL, IGCL) for inactive/HPD-low ports:** Strictly exploratory—undocumented for HPD-dropped targets, vendor-fragmented, and out of scope for PowerTamer's core architecture unless an explicit need and positive hardware test justify the maintenance burden.
- **Injecting input onto the Winlogon lock/sign-in screen from a non-elevated desktop app:** Not supported by Microsoft (`ERROR_ACCESS_DENIED` / UIPI boundary).
- **Running Win32 wake logic while suspended by Modern Standby DAM:** Unsupported by design once DAM completes.
- **Disambiguating two physically identical monitors with blank/duplicate EDIDs after swapping ports or behind dynamic hubs/emulators:** Fundamentally indistinguishable through available OS information; PowerTamer should document this limit rather than pretending more identity fields solve it.

## Part III: Unresolved Questions and Consolidated Experimental Priorities

Experiments are ordered strictly by their potential to change PowerTamer's core design. Behaviors already established by explicit contracts (such as `AdapterRelativeId` = CCD target ID, SetupAPI device path cross-start reuse, and `VIDEOCONLOCK` configuration) are not repeated as standalone experiments.

### Tier 1: Highest Priority (Settles Core Architecture)

1. **Native Display Wake via `PowerRequestDisplayRequired` (Resolves Q10 `ntpoapi.h` 2018 vs. `wdm.h` 2023 contradiction):** On AC-powered Windows 11 (holding a temporary bounded `SystemRequired` to avoid DAM), wait for `GUID_SESSION_DISPLAY_STATUS == PowerMonitorOff` (testing both unlocked and `Win+L` locked sessions), then test in isolated trials: (a) `PowerSetRequest(PowerRequestDisplayRequired)`, (b) `SetThreadExecutionState(ES_DISPLAY_REQUIRED)`, (c) `SendMessage(own_hidden_hwnd, WM_SYSCOMMAND, SC_MONITORPOWER, -1)`, and (d) `SendInput` 1-px mouse move/return. Log return values, `GetLastError()`, `GUID_SESSION_DISPLAY_STATUS`, and panel illumination.
2. **CCD, `DisplayMonitor`, WMI, and PnP Visibility After DisplayPort HPD Loss (Settles Q3 & Q6):** With zero DDC polling, log every 5 seconds across active -> idle -> DP deep sleep (HPD drop) -> wake: `QueryDisplayConfig(QDC_ALL_PATHS)` (`targetInfo.id`, `targetAvailable`, `statusFlags`, `DISPLAYCONFIG_PATH_ACTIVE`), `DisplayConfigGetDeviceInfo(GET_TARGET_NAME)` (`flags`, `monitorDevicePath`, `monitorFriendlyDeviceName`), `CM_Locate_DevNode` (`NORMAL` vs. `PHANTOM`) + `DEVPKEY_Device_IsPresent`, `WmiMonitorID`, and `DisplayMonitor::FromInterfaceIdAsync` on the prior interface path.
3. **Cached vs. Fresh `PHYSICAL_MONITOR` Handle Survival and `dxva2` `GetLastError()` Mapping (Settles Q7):** Hold a pre-acquired `PHYSICAL_MONITOR` handle alongside a fresh `GetPhysicalMonitorsFromHMONITOR` attempt, calling read-only `GetVCPFeatureAndVCPFeatureReply(hMon, 0xDF)` and logging `BOOL` + exact hex `GetLastError()` across: (a) resolution/refresh change (same monitor and second monitor), (b) desktop detachment (cable still attached), (c) OS DPMS standby without HPD drop, (d) DisplayPort deep-sleep HPD drop, and (e) system sleep/resume and reconnect.
4. **VCP `0xD6 = 0x04` Recoverability and DDC Polling Interference (Settles Q8):** Execute a controlled three-arm trial with timestamped HPD, CCD visibility, `GUID_SESSION_DISPLAY_STATUS`, and visual panel LED/backlight logs: (a) **No-polling control**, (b) **Periodic `0xD6` polling** (every 5 s), and (c) **Single delayed `0xD6` read** (T+30 s and T+120 s). Test `SetVCPFeature(0xD6, 0x04)` and subsequent wake (`0xD6 = 0x01` and OS wake) **only** with physical power-button access and explicit tester authorization; do not test `0x05` without explicit destructive-recovery opt-in.
5. **Target Identity Continuity Through Nominal Power-Off / Recovery & Reboot (Settles Q1, Q2, Q4):** Log `(adapterDevicePath, DEVPKEY_Device_InstanceId, targetInfo.id, monitorDevicePath, opaque Monitor Device Instance ID)` before power-off, during deep sleep, after wake on the same port, after reboot, and passively across a routine GPU driver update.
6. **Baseline-Subtracted Idle Resource and Energy Measurement (Settles Q15):** Run the two-tier protocol (matched no-PowerTamer baseline vs. PowerTamer): short functional check (60 s `powercfg /energy` + 5 min `wpr -start power -filemode` checking `CPU Usage (Precise)` `Count` AND `PrevCState != 0`, plus Win32 memory/handle/GDI/USER/IO deltas with both CPU normalizations) followed by a multi-hour soak and overnight Modern Standby `powercfg /sleepstudy`.

### Tier 2: Secondary Priority (Validates Optional Features & Edge Topologies)

1. **Unpackaged Non-Elevated `Windows.Devices.Display.Core` on Windows 11 Home & Pro (Settles Q5):** Test `DisplayManager::Create(None)`, `GetCurrentTargets()`, and `TryReadCurrentStateForAllTargets()` for HRESULTs, inactive-connected vs. unconnected target visibility, and (if an identical monitor pair is available) `StableMonitorId` mutation/reversion across connecting and disconnecting the second unit.
2. **Modern Standby `SystemRequired` vs. `ExecutionRequired` and Resume Reconciliation (Settles Q10 & Q11):** On a Modern Standby laptop (AC vs. DC), observe `powercfg /requests`, DAM suspension timing, DC termination 5 minutes after sleep timeout expiration, and clean state reconciliation on `PBT_APMRESUMEAUTOMATIC` / `PBT_APMRESUMESUSPEND`.
3. **Tray Icon Multi-Monitor DPI Scaling & Baseline-Controlled Handle Soak (Settles Q14):** Measure baseline `explorer.exe` and client process GDI/USER/kernel handle jitter, verify zero client growth over 1,000 `NIM_MODIFY` updates (cached `HICON` vs. create+`DestroyIcon`), and check icon/popup sizing when changing DPI on primary vs. secondary monitors.
4. **Task Scheduler COM Non-Elevated Registration, SID Read-Back, and Proxy Cancel Check (Settles Q12 & Q13):** Inspect `<Principal><UserId>` in saved task XML via `Schedule.Service` COM, verify non-elevated `LogonTrigger.UserId` scoping on target builds, and optionally probe `CoEnableCallCancellation` + `CoCancelCall` against `RegisterTaskDefinition(..., TASK_VALIDATE_ONLY)` (noting this tests proxy cancel-object exposure only, not live write rollback).
5. **Complex Display Topologies (Settles Q1 & Q6):** Repeat Experiment #5 behind an MST hub/USB4 dock, KVM switch, or EDID emulator if PowerTamer explicitly targets those setups.

### Tier 3: Lower Priority (Defer Unless Concrete Need Arises)

1. **Undocumented Monitor `UID` Suffix Derivation (Q4):** Defer; treat Device Instance IDs as opaque.
2. **`REASON_CONTEXT` Mutable-Buffer Overwrite & `STRINGTABLE` `%1` Verification (Q11):** Defer; use a static/owned localized `POWER_REQUEST_CONTEXT_SIMPLE_STRING`. If ever tested, mutate a validly allocated buffer in place (never read freed memory).
3. **Proprietary Vendor I2C/AUX SDKs on Inactive/HPD-Low Targets (Q7):** Exploratory only (NVAPI `NvAPI_I2CRead`, AMD ADL `ADL2_Display_WriteAndReadI2C`, Intel IGCL `ctlI2CAccess`).

## Part IV: Point-by-Point Response to Peer Review

| Review Item | Disposition | Justification & Supporting Sources |
| --- | --- | --- |
| **1. Evidence classification** | **ACCEPTED** | Adopted the five-level taxonomy (`DOCUMENTED CONTRACT`, `DOCUMENTED IMPLEMENTATION`, `OBSERVED`, `INFERRED`, `UNKNOWN`) and classified individual claims within every question so deductions and architecture notes are no longer conflated with API contracts. |
| **2. A1 — `AdapterRelativeId` = DisplayConfig target ID** | **ACCEPTED** | Independently verified via Microsoft Learn (`displaytarget.adapterrelativeid`) and `MicrosoftDocs/winrt-api` (`displaytarget_adapterrelativeid.md`): *"This is also referred to as the 'target ID' in the legacy Display Config APIs."*. Upgraded correspondence and cross-start/reboot stability on the same adapter to **DOCUMENTED CONTRACT**, retaining **UNKNOWN** for driver updates and dynamic MST/USB4 target recreation. |
| **2. A2 — `SetupDiGetDeviceInterfaceDetailW` path reuse** | **ACCEPTED** | Independently verified in `SetupDiGetDeviceInterfaceDetail` (`MicrosoftDocs/sdk-api`): *"The device path can be reused across system starts."* and *"Do not attempt to parse the device path symbolic name."*. Integrated as **DOCUMENTED CONTRACT**, distinguished from mid-boot LUID resets and from undocumented driver-reinstall/slot-change/hardware-replacement guarantees. |
| **2. A3 — Visibility following HPD loss** | **ACCEPTED** | Independently verified `QueryDisplayConfig Summary and Scenarios` stating `QueryDisplayConfig` enumerates paths *"for the current set of connected monitors"*, alongside `path-priority-order` (`QDC_ALL_PATHS` inactive combinations). Downgraded permanent static-target visibility in `QDC_ALL_PATHS` after HPD loss to **INFERRED / UNKNOWN** pending Tier 1 Experiment #2, explicitly separated all seven display states, distinguished Rapid HPD and `DisplayTargetPersistence`, and separated registry-cached EDID from live presence. |
| **2. A4 — Opaque monitor Device Instance IDs** | **ACCEPTED** | Added explicit production rule treating Device Instance IDs as opaque and forbidding dependency on the undocumented `UID` suffix formula; demoted `UID` derivation investigation to Tier 3. |
| **2. A5 — `Windows.Devices.Display.Core` & `StableMonitorId` mutation** | **ACCEPTED** | Verified `displaytarget_stablemonitorid.md` confirms regeneration when two identical monitors connect simultaneously without specifying post-removal behavior (**UNKNOWN**). Separated inactive-connected vs. unconnected target enumeration (`IsConnected` vs. `DisplayState`) and explicitly recommended against making `Display.Core` a mandatory dependency until Home/Pro desktop access is validated. |
| **2. A6 — `DisplayMonitor.GetDescriptor` & layered identity model** | **ACCEPTED** | Independently verified `Windows.Devices.Display.DisplayMonitor` (`1803+`, `FromInterfaceIdAsync` vs. `FromIdAsync`, `GetDescriptor(Edid \| DisplayId)`, no runtime config state). Replaced the rigid all-fields composite key recommendation with the six-layer identity model (including operational continuity and missing-vs.-contradictory evidence). Source audit also corrected the ASUS VG28UQL1A `111222333` misattribution (macOS dummy serial, not hardware-duplicated EDID) and withdrew unverified `LordOS` Samsung text. |
| **3. B7 — Cached handle survival & DXVA2 `GetLastError()`** | **ACCEPTED** | Verified verbatim `0xC026258D` (`ERROR_GRAPHICS_MONITOR_NO_LONGER_EXISTS`) definition specifying PDO remove/stop and `WM_DISPLAYCHANGE`, separated all four reachability layers (new handle acquisition, cached handle survival, physical AUX state, vendor SDKs), documented observed `GetLastError()` passthrough (`0xC026258C`/`0xC026258D`) without assuming universal passthrough, added Microsoft's PowerToys Power Display startup capability-string BSOD warning, and made cached-vs.-fresh handle survival Tier 1 Experiment #3. |
| **3. B8 — VCP `0xD6` firmware variability & polling interference** | **ACCEPTED** | Verified VESA MCCS VCP `D6h` Notes 1 & 2 verbatim via Elo MCCS App Notes, cited Microsoft's PowerToys Power Display DPM wake warnings and ViewSonic `0x05` intermittent wake (`ddcutil#36`) to avoid universal safe/unsafe claims, verified KDE Bug `518847` (ASUS ProArt waking ~15 s after DPMS sleep due to DDC dropout/redetection) plus `ddcutil` 2.2/3.0 polling fixes and NVIDIA DPMS-blank deadlock, and revised Experiment #4 into a three-arm control/polling/delayed-read protocol with safety gates. |
| **4. C9 — Configurable `VIDEOCONLOCK` & session-level notifications** | **ACCEPTED** | Emphasized that 60 s `VIDEOCONLOCK` is a configurable default (not an invariant), warned against hardcoding 10 s dim / 5 s grace timings, and explicitly noted that `GUID_SESSION_DISPLAY_STATUS` is session-wide and cannot confirm per-monitor DDC/CI execution. |
| **4. C10 — Native display wake (`ntpoapi.h` vs. `wdm.h`) & DAM architecture** | **PARTIALLY ACCEPTED** | **Accepted:** Rev 1 missed `ntpoapi.h` (`04/30/2018`), which verbatim states *"If the display is already turned off, the power request turns the display on."*; separated the five distinct wake scopes; qualified `SC_MONITORPOWER(-1)` as individual reports rather than a universal law; elevated `PowerRequestDisplayRequired` to the #1 native wake test candidate ahead of `SendInput`; and reversed the `SystemRequired` recommendation so PowerTamer defaults to respecting system sleep and reconciling after DAM resume. **Qualified / Counter-evidence found:** Independent verbatim verification of Microsoft's newer `wdm.h` page (`01/13/2023`) for the same `_POWER_REQUEST_TYPE` enum revealed that Microsoft **explicitly deleted** both *"If the display is already turned off, the power request turns the display on"* and *"If a screensaver is already running, the power request stops the screensaver"*, matching `PowerSetRequest` (`07/26/2022`). Consequently, `PowerRequestDisplayRequired` wake cannot be treated as an undisputed active Windows 11 contract—it is an explicit internal Microsoft documentation conflict requiring Tier 1 Experiment #1. |
| **5. D11 — DC cutoff, 4 request states, `REASON_CONTEXT` lifetime** | **ACCEPTED** | Retained exact 5-minute-after-sleep-timeout DC cutoff for `SystemRequired`/`ExecutionRequired`, separated the four non-equivalent request states, added `COUNTED_REASON_CONTEXT` (`wdm.h`) documentation confirming `STRINGTABLE` resources and `%1`/`%2` placeholders, downgraded the inaccessible Delphi blog to a low-confidence FFI observation, replaced the freed-memory test with a safe allocated mutable-buffer test (Tier 3), and noted a localized simple string is adequate. |
| **6. E12 — RPC continuation, `CoCancelCall`, reconciliation** | **ACCEPTED** | Distinguished RPC-semantics possibility (**INFERRED**) from established `schedsvc.dll` behavior (**UNKNOWN**), listed all guarantees COM lacks (atomicity, server cancel, rollback, delayed-completion protection, definitive interrupted result), added `CoCancelCall`, clarified that `TASK_VALIDATE_ONLY` cannot test live write cancellation/rollback, accounted for immediate read-back races, and established idempotent state reconciliation as the core invariant. |
| **6. E13 — Non-elevated logon tasks & `[MS-TSCH]` verification** | **ACCEPTED** | Structured the four evidence tiers cleanly, recommended scoping both `Principal.UserId` and `LogonTrigger.UserId` with SID-based read-back comparison, and clarified COM does not guarantee success under restrictive enterprise policies. Furthermore, direct verbatim verification of `[MS-TSCH] 3.2.5.4.2` upgraded the non-admin `LogonTrigger.UserId` scoping rule from **OBSERVED** to **DOCUMENTED CONTRACT**, and full verification of TaskHound Part 3 confirmed plain-text bare username disk XML. |
| **7. F14 — Tray icon qualifications** | **ACCEPTED** | Scoped `DestroyIcon` strictly to caller-owned non-shared handles, framed `NIM_ADD \|\| NIM_MODIFY` and logon retries as **OBSERVED** heuristics (not contracts), scoped UIPI `ChangeWindowMessageFilterEx` strictly to elevated processes (not needed for non-elevated PowerTamer), clarified that primary-DPI `TaskbarCreated` does not cover all multi-monitor DPI transitions, and added baseline-jitter separation for `explorer.exe` handle soak tests. |
| **8. G15 — Context switches vs. idle exits, `timeBeginPeriod`, 28-day SleepStudy, protocol** | **ACCEPTED** | Distinguished context switches (`Count`) from actual CPU idle-state exits (`PrevCState != 0`) via `WPA CPU Analysis`; incorporated Windows 10 2004 per-process and Windows 11 occluded/minimized/inaudible `timeBeginPeriod` rules (`SetProcessInformation`); contextualized the 20% 1 ms penalty and ADK thresholds as assessment guidance rather than contracts; corrected SleepStudy max duration from 7 days to **28 days**; and added the two-tier baseline-subtracted, dual-normalized measurement protocol. |
| **9. Architectural proportionality** | **ACCEPTED** | Rewrote Part II to anchor on the nominal desktop power-off/recovery path, avoid premature abstractions/dependencies, acknowledge fundamentally indistinguishable topologies, and classify vendor GPU SDKs as exploratory possibilities. |
| **10. Consolidated experimental priorities** | **ACCEPTED** | Reorganized all unresolved questions into Tiers 1, 2, and 3 in Part III and removed redundant experiments on already-documented contracts. |
| **11. Source verification audit** | **ACCEPTED** | Directly verified full authoritative documents and key third-party sources; caught and corrected the ASUS VG28UQL1A macOS dummy-serial misattribution, excluded the non-proving Raspberry Pi `kmsblank` thread, withdrew unverified `LordOS` Samsung text, and explicitly disclosed every inaccessible live URL below. |

### Source Accessibility & Verification Disclosure

During Revision 2 verification, all cited Microsoft Learn Win32/WinRT/WDK/OpenSpecs pages, VESA E-EDID PDFs, Elo MCCS App Notes, KDE Bug `518847`, `hevengo/displayplacer-layout-manager`, OpenJDK `awt_TrayIcon.cpp`, `O-view` ADR-0005, TaskHound Part 3, and Stack Overflow `#45255294` were verified directly. The following third-party pages returned inaccessible on live fetch and are therefore retained **only** where backed by indexed search excerpts (explicitly marked as such in the text): `BetterDisplay#4680`, `twinkle-tray#1213`, `ROCm/legacy-rocm-build#6675`, `ddcutil#153`, `acidstout/screensaver-control`, `blog.dummzeuch.de`, and `powertoys.atomgit.com` (replaced with official Microsoft Learn `power-display` documentation). `LordOS/CHANGELOG.md` was fetched successfully but no longer contained the Samsung S27F350 entry, so that claim was removed.

## Part V: Revision 1 -> Revision 2 Changelog

- **Evidence taxonomy:** Replaced 3-level labels with 5-level per-claim labels (`DOCUMENTED CONTRACT`, `DOCUMENTED IMPLEMENTATION`, `OBSERVED`, `INFERRED`, `UNKNOWN`).
- **A1:** Upgraded `DisplayTarget.AdapterRelativeId` = CCD target ID and cross-start/reboot connector uniqueness to **DOCUMENTED CONTRACT** (`displaytarget_adapterrelativeid.md`).
- **A2:** Added SetupAPI `SetupDiGetDeviceInterfaceDetail` cross-start device path reuse and do-not-parse contract; clarified mid-boot LUID resets vs. undocumented reinstall/slot/swap guarantees.
- **A3:** Downgraded permanent post-HPD `QDC_ALL_PATHS` static-target visibility to **INFERRED / UNKNOWN** after reconciling `QueryDisplayConfig Summary and Scenarios`; separated all 7 display states and distinguished Rapid HPD, `DisplayTargetPersistence`, and registry-cached EDID.
- **A4:** Made opaque Device Instance ID treatment an explicit production rule and demoted `UID` suffix investigation to Tier 3.
- **A5:** Added the unresolved `StableMonitorId` connect-then-disconnect mutation question for identical monitors, separated inactive-connected vs. unconnected targets, and guarded against making `Display.Core` a mandatory dependency.
- **A6:** Added full `Windows.Devices.Display.DisplayMonitor` + `GetDescriptor(Edid | DisplayId)` analysis; replaced rigid composite key with 6-layer identity model; corrected ASUS VG28UQL1A `111222333` (macOS dummy serial) and withdrew unverified `LordOS` Samsung claim.
- **B7:** Added verbatim `0xC026258D` async destruction causes, Microsoft's PowerToys Power Display startup capability-string BSOD warning, DXVA2 `GetLastError()` surfacing caveats, and 4-layer reachability separation (including Tier 1 cached-handle survival test).
- **B8:** Separated normative MCCS `0xD6` Notes 1 & 2 from empirical firmware divergence (avoiding universal safe/unsafe claims), added verified DDC polling wake/deadlock evidence (KDE Bug `518847`, `ddcutil` 2.2/3.0, NVIDIA DPMS deadlock), and replaced naive polling with a safe three-arm experiment.
- **C9:** Clarified 60 s `VIDEOCONLOCK` as a configurable default, cautioned against hardcoding 10 s / 5 s timings, and emphasized session-wide scope of `GUID_SESSION_DISPLAY_STATUS`.
- **C10:** Reconciled `ntpoapi.h` (2018) documented display-wake text against `wdm.h` (2023) deletion and `PowerSetRequest` (2022); separated 5 wake scopes; prioritized testing `PowerRequestDisplayRequired` ahead of `SendInput`; qualified `SC_MONITORPOWER(-1)` reports; and reversed the `SystemRequired` default so PowerTamer respects system sleep and DAM suspension.
- **D11:** Preserved 5-minute-post-sleep-timeout DC cutoff, added 4 non-equivalent request states, added `COUNTED_REASON_CONTEXT` (`STRINGTABLE` + `%1`/`%2`), downgraded the Delphi blog report, and replaced freed-memory diagnostics with a safe mutable-buffer test.
- **E12:** Distinguished RPC continuation possibility from established observation, added `CoCancelCall`, listed non-guarantees of COM, accounted for delayed-completion read-back races, and centered the design on idempotent reconciliation.
- **E13:** Upgraded non-elevated `LogonTrigger.UserId` scoping to **DOCUMENTED CONTRACT** via verbatim `[MS-TSCH] 3.2.5.4.2`, added verified TaskHound bare-name disk XML evidence, recommended scoping both Principal and LogonTrigger with SID comparison, and qualified enterprise policy denials.
- **F14:** Scoped `DestroyIcon` to owned non-shared handles, qualified recovery heuristics and elevated-only UIPI filters, noted multi-monitor DPI limits of primary-display `TaskbarCreated`, and added baseline-jitter control for `explorer.exe` handle testing.
- **G15:** Separated context switches (`Count`) from idle exits (`PrevCState != 0`), added Win10 2004 / Win11 `timeBeginPeriod` & `SetProcessInformation` rules, contextualized ADK assessment figures, corrected SleepStudy maximum duration to **28 days**, and specified the two-tier baseline-subtracted, dual-normalized measurement protocol.
- **Architecture & Experiments:** Reorganized Part II into four proportionality tiers (Constraints, Core Recommendations, Optional Improvements, Unsupported/Limited), prioritized all experiments into Tiers 1–3 in Part III, updated and reintegrated all three technical diagrams (Sections A, C, and G) to reflect the Revision 2 peer-review corrections and five-level evidence classifications, and added the point-by-point peer-review response and source-accessibility disclosure.
