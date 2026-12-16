//! Event-scoped CCD discovery and optional EDID serial corroboration.

use super::{ConnectionQuery, DisplayTarget, EdidSerial};
use crate::monitors::identity::PhysicalSize;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DICS_FLAG_GLOBAL, DIREG_DEV, HDEVINFO, SP_DEVICE_INTERFACE_DATA, SP_DEVINFO_DATA,
    SPINT_REMOVED, SetupDiCreateDeviceInfoList, SetupDiDestroyDeviceInfoList,
    SetupDiGetDeviceInterfaceDetailW, SetupDiOpenDevRegKey, SetupDiOpenDeviceInterfaceW,
};
use windows_sys::Win32::Devices::Display::{
    DISPLAYCONFIG_ADAPTER_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo,
    GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows_sys::Win32::Foundation::{
    ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_DATA, ERROR_SUCCESS, GetLastError,
    INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::System::Registry::{
    HKEY, KEY_QUERY_VALUE, REG_BINARY, RegCloseKey, RegQueryValueExW,
};

const FRIENDLY_NAME_FROM_EDID: u32 = 1;
// Match the three-attempt budget used by PowerToys PowerDisplay for active-path queries.
const MAX_ACTIVE_PATH_QUERY_ATTEMPTS: usize = 3;
const EDID_IDS_VALID: u32 = 1 << 2;
const EDID_BLOCK_SIZE: usize = 128;
const MAX_EDID_SIZE: usize = EDID_BLOCK_SIZE * 256;

/// Request an active desktop snapshot, allowing for a resize between the two CCD calls.
/// Called on DDC workers where a short retry pause is acceptable.
pub fn query_display_targets(query: ConnectionQuery<'_>) -> Result<Vec<DisplayTarget>, u32> {
    query_active_paths(
        active_display_buffer_sizes,
        read_active_display_paths,
        || {
            std::thread::sleep(Duration::from_millis(50));
        },
    )?
    .iter()
    .map(|path| display_target(path, query))
    .collect()
}

fn query_active_paths(
    mut buffer_sizes: impl FnMut() -> Result<(u32, u32), u32>,
    mut read_paths: impl FnMut(
        &mut [DISPLAYCONFIG_PATH_INFO],
        &mut [DISPLAYCONFIG_MODE_INFO],
    ) -> Result<usize, u32>,
    mut pause_before_retry: impl FnMut(),
) -> Result<Vec<DISPLAYCONFIG_PATH_INFO>, u32> {
    for attempt in 0..MAX_ACTIVE_PATH_QUERY_ATTEMPTS {
        if attempt != 0 {
            pause_before_retry();
        }
        let (path_count, mode_count) = buffer_sizes()?;
        if path_count == 0 {
            return Ok(Vec::new());
        }

        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        match read_paths(&mut paths, &mut modes) {
            Ok(path_count) => {
                paths.truncate(path_count);
                return Ok(paths);
            }
            Err(ERROR_INSUFFICIENT_BUFFER) => continue,
            Err(error) => return Err(error),
        }
    }
    Err(ERROR_INSUFFICIENT_BUFFER)
}

fn active_display_buffer_sizes() -> Result<(u32, u32), u32> {
    let mut path_count = 0;
    let mut mode_count = 0;
    // SAFETY: Both count pointers refer to writable variables.
    let status = unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
    };
    if status != ERROR_SUCCESS {
        return Err(status);
    }
    Ok((path_count, mode_count))
}

fn read_active_display_paths(
    paths: &mut [DISPLAYCONFIG_PATH_INFO],
    modes: &mut [DISPLAYCONFIG_MODE_INFO],
) -> Result<usize, u32> {
    let mut path_count = paths.len() as u32;
    let mut mode_count = modes.len() as u32;
    // SAFETY: The arrays have the capacities passed in the in/out counts. Active-path queries
    // do not accept a topology ID pointer.
    let status = unsafe {
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            null_mut(),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(status);
    }
    Ok(path_count as usize)
}

fn display_target(
    path: &DISPLAYCONFIG_PATH_INFO,
    query: ConnectionQuery<'_>,
) -> Result<DisplayTarget, u32> {
    let target = path.targetInfo;
    let source = path.sourceInfo;
    let mut adapter_name = DISPLAYCONFIG_ADAPTER_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
            size: size_of::<DISPLAYCONFIG_ADAPTER_NAME>() as u32,
            adapterId: target.adapterId,
            id: 0,
        },
        ..Default::default()
    };
    let mut source_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: source.adapterId,
            id: source.id,
        },
        ..Default::default()
    };
    let mut target_name = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: target.adapterId,
            id: target.id,
        },
        ..Default::default()
    };
    for packet in [
        &raw mut adapter_name.header,
        &raw mut source_name.header,
        &raw mut target_name.header,
    ] {
        // SAFETY: Each header is the first field of a live C-layout packet, with its type and
        // full packet size initialized for DisplayConfigGetDeviceInfo.
        let status = unsafe { DisplayConfigGetDeviceInfo(packet) } as u32;
        if status != ERROR_SUCCESS {
            return Err(status);
        }
    }
    let adapter_path = wide_string(&adapter_name.adapterDevicePath)?;
    if adapter_path.is_empty() {
        return Err(ERROR_INVALID_DATA);
    }
    let resource_id = wide_string(&target_name.monitorDevicePath)?;
    // SAFETY: The union's integer view is valid for every flags bit pattern.
    let flags = unsafe { target_name.flags.Anonymous.value };
    let edid_model = (flags & EDID_IDS_VALID != 0).then_some(
        (u32::from(target_name.edidManufactureId) << 16) | u32::from(target_name.edidProductCodeId),
    );
    let available = target.targetAvailable != 0;
    let serial = edid_model
        .filter(|_| {
            available
                && !resource_id.is_empty()
                && query.matches(&resource_id, &adapter_path, target.id)
        })
        .and_then(|model| read_edid_serial(&target_name.monitorDevicePath, model))
        .unwrap_or_default();
    Ok(DisplayTarget {
        resource_id,
        display_name: wide_string(&source_name.viewGdiDeviceName)?,
        monitor_name: (flags & FRIENDLY_NAME_FROM_EDID != 0)
            .then(|| wide_string(&target_name.monitorFriendlyDeviceName).ok())
            .flatten()
            .map(|name| name.trim().replace(char::is_control, " "))
            .filter(|name| !name.is_empty()),
        available,
        adapter_path,
        target_id: target.id,
        output_technology: target.outputTechnology as u32,
        edid_model,
        serial,
    })
}

fn wide_string(buffer: &[u16]) -> Result<String, u32> {
    let end = buffer
        .iter()
        .position(|&ch| ch == 0)
        .ok_or(ERROR_INVALID_DATA)?;
    String::from_utf16(&buffer[..end]).map_err(|_| ERROR_INVALID_DATA)
}

struct DeviceInfoSet(HDEVINFO);

impl Drop for DeviceInfoSet {
    fn drop(&mut self) {
        // SAFETY: This set was successfully created and is owned here.
        unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

struct DeviceKey(HKEY);

impl Drop for DeviceKey {
    fn drop(&mut self) {
        // SAFETY: This key was successfully opened and is owned here.
        unsafe { RegCloseKey(self.0) };
    }
}

fn read_edid_serial(path: &[u16], model: u32) -> Option<EdidSerial> {
    serial_from_edid(&read_edid(path)?, model)
}

/// Visible image size of the monitor behind a CCD monitor device path, from its cached EDID.
pub fn physical_size_mm(resource_id: &str) -> Option<PhysicalSize> {
    let path: Vec<u16> = resource_id.encode_utf16().chain(Some(0)).collect();
    size_from_edid(&read_edid(&path)?)
}

/// Prefers the first detailed timing descriptor (millimetres) when it agrees with the basic
/// block's centimetres; EDIDs sometimes put an aspect ratio or zero in either place.
fn size_from_edid(edid: &[u8]) -> Option<PhysicalSize> {
    let block = edid.get(..EDID_BLOCK_SIZE)?;
    if block[..8] != [0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00]
        || block.iter().copied().fold(0u8, u8::wrapping_add) != 0
    {
        return None;
    }
    let basic = (block[21] != 0 && block[22] != 0).then(|| PhysicalSize {
        width: u32::from(block[21]) * 10,
        height: u32::from(block[22]) * 10,
    });
    let timing = &block[54..72];
    let detailed = (timing[0] != 0 || timing[1] != 0)
        .then(|| PhysicalSize {
            width: u32::from(timing[12]) | (u32::from(timing[14] & 0xf0) << 4),
            height: u32::from(timing[13]) | (u32::from(timing[14] & 0x0f) << 8),
        })
        .filter(|size| size.width >= 50 && size.height >= 50);
    let near = |mm: u32, cm10: u32| mm.abs_diff(cm10) * 100 <= cm10 * 15;
    match (detailed, basic) {
        (Some(mm), Some(cm)) if near(mm.width, cm.width) && near(mm.height, cm.height) => Some(mm),
        (_, Some(cm)) => Some(cm),
        (mm, None) => mm,
    }
}

fn read_edid(path: &[u16]) -> Option<Vec<u8>> {
    // SAFETY: A null class GUID and parent are permitted for a set used to open a known interface.
    let set = unsafe { SetupDiCreateDeviceInfoList(null(), null_mut()) };
    if set == INVALID_HANDLE_VALUE as HDEVINFO {
        return None;
    }
    let set = DeviceInfoSet(set);
    let mut interface = SP_DEVICE_INTERFACE_DATA {
        cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
        ..Default::default()
    };
    // SAFETY: The path came from CCD and wide_string verified its terminator. The set and output
    // structure are valid.
    let opened = unsafe { SetupDiOpenDeviceInterfaceW(set.0, path.as_ptr(), 0, &mut interface) };
    if opened == 0 || interface.Flags & SPINT_REMOVED != 0 {
        return None;
    }
    let mut device = SP_DEVINFO_DATA {
        cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
        ..Default::default()
    };
    let mut detail_size = 0;
    // SAFETY: The interface belongs to this set. The size-only call also fills device info.
    let detail = unsafe {
        SetupDiGetDeviceInterfaceDetailW(
            set.0,
            &interface,
            null_mut(),
            0,
            &mut detail_size,
            &mut device,
        )
    };
    // SAFETY: GetLastError has no preconditions and follows the SetupAPI call directly.
    if detail == 0 && unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER {
        return None;
    }
    // SAFETY: device describes the monitor associated with the interface in this set.
    let key = unsafe {
        SetupDiOpenDevRegKey(
            set.0,
            &device,
            DICS_FLAG_GLOBAL,
            0,
            DIREG_DEV,
            KEY_QUERY_VALUE,
        )
    };
    if key == INVALID_HANDLE_VALUE.cast() {
        return None;
    }
    let key = DeviceKey(key);
    let name = windows_sys::w!("EDID");
    let mut size = 0;
    let mut kind = 0;
    // SAFETY: The key and value name are valid. Only the value size and kind are requested.
    let status = unsafe { RegQueryValueExW(key.0, name, null(), &mut kind, null_mut(), &mut size) };
    if status != ERROR_SUCCESS
        || kind != REG_BINARY
        || !(EDID_BLOCK_SIZE..=MAX_EDID_SIZE).contains(&(size as usize))
    {
        return None;
    }
    let mut edid = vec![0; size as usize];
    // SAFETY: The buffer has the capacity passed in size and the key remains live.
    let status =
        unsafe { RegQueryValueExW(key.0, name, null(), &mut kind, edid.as_mut_ptr(), &mut size) };
    if status != ERROR_SUCCESS || kind != REG_BINARY {
        return None;
    }
    edid.truncate(size as usize);
    Some(edid)
}

fn serial_from_edid(edid: &[u8], model: u32) -> Option<EdidSerial> {
    let block = edid.get(..EDID_BLOCK_SIZE)?;
    if block[..8] != [0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00]
        || block.iter().copied().fold(0u8, u8::wrapping_add) != 0
    {
        return None;
    }
    // Cached EDID only corroborates the current CCD identity. Match its manufacturer bytes
    // (packed on-wire or driver-exposed byte order) and little-endian product identifier.
    let manufacturer = (model >> 16) as u16;
    if ![manufacturer.to_be_bytes(), manufacturer.to_le_bytes()]
        .iter()
        .any(|bytes| *bytes == block[8..10])
        || (model as u16).to_le_bytes() != block[10..12]
    {
        return None;
    }
    let numeric = u32::from_le_bytes(block[12..16].try_into().ok()?);
    let text = block[54..126]
        .as_chunks::<18>()
        .0
        .iter()
        .find(|descriptor| descriptor[..5] == [0, 0, 0, 0xff, 0])
        .and_then(|descriptor| {
            let end = descriptor[5..]
                .iter()
                .position(|&b| b == b'\n')
                .unwrap_or(13);
            let text = descriptor.get(5..5 + end)?;
            text.iter()
                .all(|b| b.is_ascii_graphic() || *b == b' ')
                .then(|| {
                    // Every byte is ASCII.
                    String::from_utf8_lossy(text).trim().to_string()
                })
        })
        .filter(|text| !text.is_empty());
    Some(EdidSerial {
        numeric: super::serial_number(Some(numeric)),
        text: super::serial_text(text.as_deref()).map(str::to_string),
    })
}

#[test]
fn physical_size_prefers_detailed_timing_millimetres_that_match_the_basic_block() {
    let edid = |cm: (u8, u8), mm: (u32, u32), clock: u8| {
        let mut block = [0u8; EDID_BLOCK_SIZE];
        block[..8].copy_from_slice(&[0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00]);
        (block[21], block[22]) = cm;
        block[54] = clock;
        block[66] = mm.0 as u8;
        block[67] = mm.1 as u8;
        block[68] = (((mm.0 >> 8) as u8) << 4) | ((mm.1 >> 8) as u8 & 0x0f);
        let sum = block[..127].iter().copied().fold(0u8, u8::wrapping_add);
        block[127] = 0u8.wrapping_sub(sum);
        block
    };
    let size = |width, height| Some(PhysicalSize { width, height });
    // A 27-inch panel: 60 x 34 cm in the basic block, 597 x 336 mm in the timing.
    assert_eq!(
        size_from_edid(&edid((60, 34), (597, 336), 1)),
        size(597, 336)
    );
    // An aspect ratio (16 x 9) in the timing falls back to centimetres.
    assert_eq!(size_from_edid(&edid((60, 34), (16, 9), 1)), size(600, 340));
    // A timing that disagrees with the basic block falls back to centimetres.
    assert_eq!(
        size_from_edid(&edid((60, 34), (1600, 900), 1)),
        size(600, 340)
    );
    // No basic size (projectors): the timing alone.
    assert_eq!(size_from_edid(&edid((0, 0), (597, 336), 1)), size(597, 336));
    // No size anywhere, or no timing descriptor.
    assert_eq!(size_from_edid(&edid((0, 0), (597, 336), 0)), None);
    // A bad checksum is rejected.
    let mut broken = edid((60, 34), (597, 336), 1);
    broken[127] ^= 1;
    assert_eq!(size_from_edid(&broken), None);
}

#[test]
fn active_path_query_resizes_both_buffers_after_a_topology_change() {
    let mut sizes = [(1, 2), (3, 5)].into_iter();
    let mut queries = 0;
    let paths = query_active_paths(
        || Ok(sizes.next().unwrap()),
        |paths, modes| {
            queries += 1;
            if queries == 1 {
                assert_eq!((paths.len(), modes.len()), (1, 2));
                paths[0].targetInfo.id = 99;
                return Err(ERROR_INSUFFICIENT_BUFFER);
            }

            assert_eq!((paths.len(), modes.len()), (3, 5));
            assert_eq!(paths[0].targetInfo.id, 0);
            paths[0].targetInfo.id = 42;
            Ok(1)
        },
        || {},
    )
    .unwrap();

    assert_eq!(queries, 2);
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].targetInfo.id, 42);
}

#[test]
fn active_path_query_exhausts_its_budget_during_repeated_topology_changes() {
    let pauses = std::cell::Cell::new(0);
    let mut size_queries = 0;
    let mut path_queries = 0;
    let result = query_active_paths(
        || {
            assert_eq!(pauses.get(), size_queries);
            size_queries += 1;
            Ok((size_queries, size_queries))
        },
        |paths, modes| {
            path_queries += 1;
            assert_eq!((paths.len(), modes.len()), (path_queries, path_queries));
            Err(ERROR_INSUFFICIENT_BUFFER)
        },
        || pauses.set(pauses.get() + 1),
    );

    assert_eq!(result.err(), Some(ERROR_INSUFFICIENT_BUFFER));
    assert_eq!(size_queries, 3);
    assert_eq!(path_queries, 3);
    assert_eq!(pauses.get(), 2);
}

#[test]
fn active_path_query_does_not_retry_console_access_denial() {
    use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;

    let mut sizes = std::iter::once((1, 2));
    let result = query_active_paths(
        || Ok(sizes.next().unwrap()),
        |_, _| Err(ERROR_ACCESS_DENIED),
        || panic!("access denial must not cause a retry"),
    );

    assert_eq!(result.err(), Some(ERROR_ACCESS_DENIED));
}

#[test]
fn active_path_query_returns_access_denial_after_a_topology_change() {
    use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;

    let mut errors = [ERROR_INSUFFICIENT_BUFFER, ERROR_ACCESS_DENIED].into_iter();
    let result = query_active_paths(|| Ok((1, 2)), |_, _| Err(errors.next().unwrap()), || {});

    assert_eq!(result.err(), Some(ERROR_ACCESS_DENIED));
    assert_eq!(errors.next(), None);
}

#[test]
fn active_path_query_accepts_an_empty_topology_after_resizing() {
    let mut sizes = [(1, 2), (0, 0)].into_iter();
    let mut queries = 0;
    let paths = query_active_paths(
        || Ok(sizes.next().unwrap()),
        |_, _| {
            queries += 1;
            Err(ERROR_INSUFFICIENT_BUFFER)
        },
        || {},
    )
    .unwrap();

    assert!(paths.is_empty());
    assert_eq!(queries, 1);
}

#[test]
fn edid_serial_corroboration_requires_a_matching_valid_base_block() {
    let mut block = [0; EDID_BLOCK_SIZE];
    block[..8].copy_from_slice(&[0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00]);
    block[8..12].copy_from_slice(&[0x12, 0x34, 0x78, 0x56]);
    block[12..16].copy_from_slice(&0x2345_6789u32.to_le_bytes());
    block[54..59].copy_from_slice(&[0, 0, 0, 0xff, 0]);
    block[59..72].copy_from_slice(b"serial-test \n");
    block[127] = 0u8.wrapping_sub(block[..127].iter().copied().fold(0u8, u8::wrapping_add));

    assert_eq!(
        serial_from_edid(&block, 0x1234_5678),
        Some(EdidSerial {
            numeric: Some(0x2345_6789),
            text: Some("serial-test".to_string()),
        }),
    );
    assert_eq!(serial_from_edid(&block, 0x1234_5679), None);
    assert_eq!(serial_from_edid(&block[..127], 0x1234_5678), None);
    block[127] ^= 1;
    assert_eq!(serial_from_edid(&block, 0x1234_5678), None);
}
