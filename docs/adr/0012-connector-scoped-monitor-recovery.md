# ADR 0012: Connector-scoped monitor recovery

- Status: accepted
- Date: 2026-12-04
- Supersedes: the restore-only identity exception of [ADR 0005](0005-mutation-journal.md)
  (sections 2 and 3); the rest of ADR 0005 stands
- Issues: #96 (implementation), #109 (hardware validation), #36, #45

## Context

ADR 0005 restores a monitor PowerTamer turned off by its exact instance. On the reference PC a
DisplayPort monitor can leave the device list while it is off, so the exact instance is missing
when it must be woken, and the monitor stays dark until someone presses its button. #96 first
added a fallback that matched by monitor model. Review found model matching too loose: it cannot
tell two monitors of the same model apart, nor which port the original monitor was on.

On a desktop PC, a monitor PowerTamer turned off on a given graphics output is almost always the
same monitor when it must be woken, and the only write at stake is VCP `0xD6` On. Refusing a
reasonable recovery has a real cost: a dark screen, a powered-down USB hub, no Windows Hello.

Windows facts this decision relies on (Microsoft Learn): the adapter LUID changes on reboot, driver
upgrade or disable/enable, while the adapter device interface path can be reused across starts and
must not be parsed; `DISPLAYCONFIG_PATH_TARGET_INFO.id` is scoped to its adapter and identifies the
connector across device starts and reboots; a new DDC/CI handle needs a live `HMONITOR`.
[DisplayTarget.AdapterRelativeId][target-id], [DXCore adapter LUID][luid],
[SetupAPI device path][setupapi], [physical monitor handles][physmon].

## Decision

New Off is unchanged: exact instance identity, opt-in, journal and every ADR 0005 guard.

### 1. Connection evidence in the journal

Add an optional `connection` object to monitor mutation entries in schema version 1. Capture it on
the Off worker before persisting the Off intent. Match the exact monitor device interface to
`DISPLAYCONFIG_TARGET_DEVICE_NAME.monitorDevicePath` case-insensitively. Use
`QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS)` and `DisplayConfigGetDeviceInfo` to obtain the mapping.

- `adapter_path` is the opaque device interface path returned by `DISPLAYCONFIG_ADAPTER_NAME`.
  The adapter LUID is used only within the live API query.
- `target_id` is `DISPLAYCONFIG_PATH_TARGET_INFO.id`, scoped to that adapter.
- `output_technology` is the target output technology and `edid_model` is the EDID manufacturer
  and product pair, packed as a `u32` with the manufacturer in the high 16 bits.
- `edid_serial_numeric` and `edid_serial_text` are optional corroboration from the valid EDID
  base block associated with the current interface. The device registry EDID is cached and can
  only corroborate the live display mapping.

Treat device interface paths as opaque. Exclude the connector-instance ordinal from the mapping
and journal. Preserve the original connection evidence across restore intents, outcomes and
migrations. An omitted or null `connection` decodes as absent and supports exact-instance
recovery. The availability of this evidence does not change authorization for a new Off.

### 2. Restore when the exact instance is missing

The core first resolves and attempts restore by exact instance. If that instance is missing, a
record authorizing owned restore may permit an On write to exactly one live candidate on the
recorded adapter and target ID. The recorded and live models must match. Resolve the target's
interface to a single unambiguous output and physical monitor handle through a live
`HMONITOR`. Repeat resolution at native open and check that the candidate still matches before
persisting restore intent.

Veto the exception when the adapter or target is unresolved, current mapping is ambiguous, the
output technology or model contradicts the record, or either serial field has different
non-placeholder values on both sides. Treat absent EDID corroboration, blank serials,
`0x00000000`, `0x01010101` and repeating bytes as neutral. A positive model match is still
required. Also veto when configuration is unavailable or another known instance of the same model
appears in configuration or the journal, including an opted-out instance. A candidate recorded
under a different identity is ineligible.

A record without connection evidence, conflicting evidence for the same instance, or a candidate
without a usable handle authorizes only exact-instance recovery. Retain unresolved records and
use the bounded +2/+5/+15-second exact-identity follow-ups where authorized. The original
connector comes only from Off-time evidence. Query the live configuration only on workers at Off
and restore. Offline `--restore-owned` continues to require exact identity.

For connector recovery, require a successful pre-write non-On read on the candidate handle.
An already-On candidate is ambiguous. Resolve the record only after an On write succeeds and
the same handle reads back On within the bounded verification window. Otherwise keep the prior
evidence intact. Diagnostics identify the restore path and report that connector recovery has
not verified the same physical unit.

The verified transition establishes that the candidate woke. A previously unseen same-model
replacement with missing or matching serial evidence on the same connector can satisfy every
check. The residual operation is a single class of mutation, VCP On. Consent, ownership and
learned trust remain attached to the exact instance. The initial opt-in covers this limited
attempt to undo PowerTamer's own Off.

## Consequences

- A monitor that drops off the device list while off can be woken without a button press, when
  Windows still exposes its connector with a live `HMONITOR`.
- Records written before this change carry no connection evidence and restore by exact identity
  only.
- Not yet validated on hardware: whether the connector and a usable `HMONITOR` are present while
  the monitor is missing after a deep sleep. If they are not, this path never fires and recovery
  falls back to the exact-identity follow-ups. The owner accepted this ADR before that
  measurement so development is not blocked; #109 tracks it, and a result that contradicts these
  assumptions changes this ADR through a new pull request.

*Amended by [ADR 0019](0019-monitor-loss-at-return.md#decision) (2026-12-07):*
For Consequences, #109 found that the reference PC's original connector stayed listed as
unavailable (`targetAvailable = 0`) with no usable `HMONITOR` during the measured loss. Section 2's
exact-identity follow-ups remain bounded, with implementation-specific timing. Active-path return
can resolve only the exact instance after recorded disappearance. Connector recovery still
requires a live candidate on the recorded connector and a verified non-On to On transition on
the same handle. Offline `--restore-owned` still requires exact identity.

[target-id]: https://learn.microsoft.com/en-us/uwp/api/windows.devices.display.core.displaytarget
[luid]: https://learn.microsoft.com/en-us/windows/win32/api/dxcore_interface/ne-dxcore_interface-dxcoreadapterproperty
[setupapi]: https://learn.microsoft.com/en-us/windows/win32/api/setupapi/nf-setupapi-setupdigetdeviceinterfacedetailw
[physmon]: https://learn.microsoft.com/en-us/windows/win32/api/physicalmonitorenumerationapi/nf-physicalmonitorenumerationapi-getphysicalmonitorsfromhmonitor
