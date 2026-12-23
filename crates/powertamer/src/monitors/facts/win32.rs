//! Native readers of the facts: DXGI output descriptions and the `root\wmi` monitor classes.
//! CCD readings live with the other CCD calls in `connection::win32`.

use super::{ColorSpace, ListedMode, Luminance, OutputReading, WmiReading};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;
use windows::Win32::Foundation::S_OK;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020,
};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput6};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    CoSetProxyBlanket, CoUninitialize, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Ole::SafeArrayGetElement;
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::{
    VARIANT, VT_ARRAY, VT_UNKNOWN, VariantClear, VariantGetElementCount, VariantGetInt32Elem,
    VariantToInt32, VariantToStringAlloc,
};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_CONNECT_USE_MAX_WAIT,
    WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WbemLocator,
};
use windows_core::{BSTR, IUnknown, Interface, PCWSTR, w};

/// Reads every desktop output. A new factory each time, because an old one keeps old values.
pub fn read_outputs() -> Vec<OutputReading> {
    // SAFETY: No precondition; the returned interface is owned.
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return Vec::new();
    };
    (0..)
        // SAFETY: The factory is live; the call fails past the last adapter.
        .map_while(|index| unsafe { factory.EnumAdapters1(index) }.ok())
        .flat_map(|adapter| {
            (0..)
                // SAFETY: The adapter is live; the call fails past the last output.
                .map_while(move |index| unsafe { adapter.EnumOutputs(index) }.ok())
        })
        .filter_map(|output| {
            let output: IDXGIOutput6 = output.cast().ok()?;
            // SAFETY: The interface is live and the description is returned by value.
            let desc = unsafe { output.GetDesc1() }.ok()?;
            desc.AttachedToDesktop.as_bool().then(|| OutputReading {
                display_name: text(&desc.DeviceName),
                bits_per_color: desc.BitsPerColor,
                color_space: match desc.ColorSpace {
                    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709 => ColorSpace::Srgb,
                    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020 => ColorSpace::Hdr10,
                    _ => ColorSpace::Other,
                },
                luminance: Luminance::from_nits(
                    desc.MinLuminance,
                    desc.MaxLuminance,
                    desc.MaxFullFrameLuminance,
                ),
            })
        })
        .collect()
}

fn text(buffer: &[u16]) -> String {
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

const WMI_BUDGET: Duration = Duration::from_secs(5);
const WMI_ROW_TIMEOUT_MS: i32 = 2_000;

/// Reads the monitor classes on their own thread and waits for a bounded time, because a broken
/// WMI service can block a connection for minutes. While a blocked read is still running, later
/// calls return nothing instead of adding threads.
pub fn read_wmi() -> Vec<WmiReading> {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    struct Running;
    impl Drop for Running {
        fn drop(&mut self) {
            RUNNING.store(false, Ordering::Release);
        }
    }
    if RUNNING.swap(true, Ordering::AcqRel) {
        return Vec::new();
    }
    let running = Running;
    let (sender, receiver) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("monitor-wmi".to_owned())
        .spawn(move || {
            let _running = running;
            let _ = sender.send(query_wmi().unwrap_or_default());
        });
    if spawned.is_err() {
        return Vec::new();
    }
    receiver.recv_timeout(WMI_BUDGET).unwrap_or_default()
}

struct ComApartment;

impl Drop for ComApartment {
    fn drop(&mut self) {
        // SAFETY: Matches the successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() };
    }
}

fn query_wmi() -> windows_core::Result<Vec<WmiReading>> {
    // SAFETY: This thread belongs to this read and has no apartment yet.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
    let _apartment = ComApartment;
    // SAFETY: COM is initialized on this thread for all the calls below. The strings and the
    // interfaces outlive the calls that use them.
    let services = unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let none = BSTR::new();
        locator.ConnectServer(
            &BSTR::from(r"root\wmi"),
            &none,
            &none,
            &none,
            WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
            &none,
            None,
        )?
    };
    allow_impersonation(&services)?;

    // The columns are named so that the serial number is never read.
    let mut readings: Vec<WmiReading> = rows(
        &services,
        "SELECT InstanceName, ManufacturerName, ProductCodeID, UserFriendlyName, \
         WeekOfManufacture, YearOfManufacture FROM WmiMonitorID",
    )
    .iter()
    .filter_map(|row| {
        Some(WmiReading {
            instance_name: instance_name(row)?,
            model_id: characters(row, w!("ManufacturerName"))?
                + &characters(row, w!("ProductCodeID"))?,
            name: characters(row, w!("UserFriendlyName")),
            week: integer(row, w!("WeekOfManufacture")).and_then(|week| week.try_into().ok()),
            year: integer(row, w!("YearOfManufacture")).and_then(|year| year.try_into().ok()),
            ..WmiReading::default()
        })
    })
    .collect();
    let mut join = |query: &str, add: fn(&mut WmiReading, &IWbemClassObject)| {
        for row in rows(&services, query) {
            if let Some(name) = instance_name(&row)
                && let Some(reading) = readings
                    .iter_mut()
                    .find(|reading| reading.instance_name.eq_ignore_ascii_case(&name))
            {
                add(reading, &row);
            }
        }
    };
    join(
        "SELECT InstanceName, MaxHorizontalImageSize, MaxVerticalImageSize \
         FROM WmiMonitorBasicDisplayParams",
        |reading, row| {
            let side = |name| integer(row, name)?.try_into().ok();
            reading.size_cm =
                side(w!("MaxHorizontalImageSize")).zip(side(w!("MaxVerticalImageSize")));
        },
    );
    join(
        "SELECT InstanceName, VideoOutputTechnology FROM WmiMonitorConnectionParams",
        |reading, row| {
            // A signed value in WMI: the high bit marks an internal panel.
            reading.output_technology =
                integer(row, w!("VideoOutputTechnology")).map(i32::cast_unsigned);
        },
    );
    join(
        "SELECT InstanceName, PreferredMonitorSourceModeIndex, MonitorSourceModes \
         FROM WmiMonitorListedSupportedSourceModes",
        |reading, row| {
            reading.preferred_mode = integer(row, w!("PreferredMonitorSourceModeIndex"))
                .and_then(|index| index.try_into().ok());
            reading.modes = objects(row, w!("MonitorSourceModes"))
                .iter()
                .map(|mode| listed_mode(mode.as_ref()?))
                .collect();
        },
    );
    Ok(readings)
}

/// WMI answers only a caller it can impersonate. The setting is per proxy, so that the rest of
/// the process keeps its own.
fn allow_impersonation(proxy: &impl Interface) -> windows_core::Result<()> {
    let proxy: IUnknown = proxy.cast()?;
    // SAFETY: The proxy is live, and the server name and identity are optional.
    unsafe {
        CoSetProxyBlanket(
            &proxy,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
    }
}

/// The rows of one query; none when the class is missing or the query fails.
fn rows(services: &IWbemServices, query: &str) -> Vec<IWbemClassObject> {
    // SAFETY: The connection and the strings are live.
    let Ok(found) = (unsafe {
        services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(query),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
    }) else {
        return Vec::new();
    };
    if allow_impersonation(&found).is_err() {
        return Vec::new();
    }
    std::iter::from_fn(|| {
        let mut row = [None];
        let mut count = 0;
        // SAFETY: The array has room for the one row asked for, and the count is writable.
        let status = unsafe { found.Next(WMI_ROW_TIMEOUT_MS, &mut row, &mut count) };
        if status == S_OK { row[0].take() } else { None }
    })
    .collect()
}

/// A property value, cleared when dropped.
struct Property(VARIANT);

impl Drop for Property {
    fn drop(&mut self) {
        // SAFETY: The variant was filled by WMI, or is still empty.
        let _ = unsafe { VariantClear(&mut self.0) };
    }
}

fn property(row: &IWbemClassObject, name: PCWSTR) -> Option<Property> {
    let mut value = Property(VARIANT::default());
    // SAFETY: The row and the name are live, and the variant is writable and empty.
    unsafe { row.Get(name, 0, &mut value.0, None, None) }.ok()?;
    (!value.0.is_empty()).then_some(value)
}

fn integer(row: &IWbemClassObject, name: PCWSTR) -> Option<i32> {
    let value = property(row, name)?;
    // SAFETY: The variant is live.
    unsafe { VariantToInt32(&value.0) }.ok()
}

fn instance_name(row: &IWbemClassObject) -> Option<String> {
    let value = property(row, w!("InstanceName"))?;
    // SAFETY: The variant is live. The returned string is owned and freed below.
    unsafe {
        let text = VariantToStringAlloc(&value.0).ok()?;
        let name = text.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(text.0 as *const _));
        name
    }
    .filter(|name| !name.is_empty())
}

/// Text that WMI returns as an array of character codes, up to the first zero.
fn characters(row: &IWbemClassObject, name: PCWSTR) -> Option<String> {
    let value = property(row, name)?;
    // SAFETY: The variant is live, and each index is below its element count.
    let units: Vec<u16> = unsafe {
        (0..VariantGetElementCount(&value.0))
            .map_while(|index| VariantGetInt32Elem(&value.0, index).ok())
            .map_while(|unit| u16::try_from(unit).ok())
            .collect()
    };
    let text = text(&units).trim().replace(char::is_control, " ");
    (!text.is_empty()).then_some(text)
}

/// The embedded objects of an array property, `None` for one that cannot be read.
fn objects(row: &IWbemClassObject, name: PCWSTR) -> Vec<Option<IWbemClassObject>> {
    let Some(value) = property(row, name) else {
        return Vec::new();
    };
    // SAFETY: The union is read as an array only when its type says so, and the array belongs to
    // the live variant.
    let (count, array) = unsafe {
        let content = &value.0.Anonymous.Anonymous;
        if content.vt.0 != VT_ARRAY.0 | VT_UNKNOWN.0 {
            return Vec::new();
        }
        (
            VariantGetElementCount(&value.0),
            content.Anonymous.parray.cast_const(),
        )
    };
    (0..i32::try_from(count).unwrap_or(0))
        .map(|index| {
            let mut element: Option<IUnknown> = None;
            // SAFETY: The array holds interface pointers. The call adds a reference, which
            // `element` then owns.
            unsafe { SafeArrayGetElement(array, &index, (&raw mut element).cast()) }.ok()?;
            element?.cast().ok()
        })
        .collect()
}

fn listed_mode(mode: &IWbemClassObject) -> Option<ListedMode> {
    let number = |name| -> Option<u32> { integer(mode, name)?.try_into().ok() };
    if integer(mode, w!("IsInterlaced")).unwrap_or(0) != 0 {
        return None;
    }
    ListedMode::new(
        number(w!("HorizontalActivePixels"))?,
        number(w!("VerticalActivePixels"))?,
        number(w!("VerticalRefreshRateNumerator")).unwrap_or(0),
        number(w!("VerticalRefreshRateDenominator")).unwrap_or(0),
    )
}

/// Runners have no monitor, so this only shows that the native calls are sound and bounded.
#[test]
fn native_reads_return_without_a_monitor() {
    let started = std::time::Instant::now();
    for output in read_outputs() {
        assert!(!output.display_name.is_empty());
    }
    for reading in read_wmi() {
        assert!(!reading.instance_name.is_empty());
        assert!(!reading.model_id.is_empty());
    }
    assert!(started.elapsed() < Duration::from_secs(60));
}
