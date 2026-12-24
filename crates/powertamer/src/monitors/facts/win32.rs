//! Native readers of the facts: DXGI output descriptions and the `root\wmi` monitor classes.
//! CCD readings live with the other CCD calls in `connection::win32`.

use super::{ColorSpace, ListedMode, Luminance, OutputReading, WmiReading};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{E_FAIL, RPC_E_TIMEOUT};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020,
};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput6};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    CoSetProxyBlanket, CoTaskMemFree, CoUninitialize, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Ole::SafeArrayGetElement;
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::{
    VARIANT, VT_ARRAY, VT_UNKNOWN, VariantClear, VariantGetElementCount, VariantGetInt32Elem,
    VariantToInt32, VariantToStringAlloc,
};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WBEM_E_INVALID_CLASS, WBEM_E_NOT_FOUND,
    WBEM_E_NOT_SUPPORTED, WBEM_FLAG_CONNECT_USE_MAX_WAIT, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_S_TIMEDOUT, WbemLocator,
};
use windows_core::{BSTR, HRESULT, IUnknown, Interface, PCWSTR, Param, w};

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

/// What WMI said about every monitor it lists.
#[derive(Default)]
pub struct WmiAnswer {
    pub readings: Vec<WmiReading>,
    /// Why a class did not answer. The facts it holds are then unknown, not absent.
    pub incomplete: Option<HRESULT>,
}

const WMI_BUDGET: Duration = Duration::from_secs(5);
const WMI_ROW_TIMEOUT_MS: i32 = 5_000;

/// Reads the monitor classes on their own thread and waits for a bounded time, because a broken
/// WMI service can block a connection for minutes. It also gives up as soon as `still_wanted`
/// says so. One read runs at a time: a leftover one is waited for within the same bounds.
pub fn read_wmi(still_wanted: &dyn Fn() -> bool) -> Result<WmiAnswer, HRESULT> {
    const STEP: Duration = Duration::from_millis(50);
    static RUNNING: AtomicBool = AtomicBool::new(false);
    struct Running;
    impl Drop for Running {
        fn drop(&mut self) {
            RUNNING.store(false, Ordering::Release);
        }
    }
    let deadline = Instant::now() + WMI_BUDGET;
    let give_up = || Instant::now() >= deadline || !still_wanted();
    if give_up() {
        return Err(RPC_E_TIMEOUT);
    }
    while RUNNING.swap(true, Ordering::AcqRel) {
        if give_up() {
            return Err(RPC_E_TIMEOUT);
        }
        std::thread::sleep(STEP);
    }
    let running = Running;
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("monitor-wmi".to_owned())
        .spawn(move || {
            let _running = running;
            let _ = sender.send(query_wmi());
        })
        .map_err(|_| E_FAIL)?;
    loop {
        match receiver.recv_timeout(STEP) {
            Ok(read) => return read,
            Err(mpsc::RecvTimeoutError::Timeout) if !give_up() => {}
            Err(_) => return Err(RPC_E_TIMEOUT),
        }
    }
}

/// COM on the current thread, until dropped.
struct ComApartment;

impl ComApartment {
    fn enter() -> windows_core::Result<Self> {
        // SAFETY: The caller's thread has no apartment of another kind; the call fails if it does.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        Ok(Self)
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        // SAFETY: Matches the successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() };
    }
}

/// Connects to a WMI namespace of this PC. The thread must be in a [`ComApartment`].
fn connect(namespace: &str) -> windows_core::Result<IWbemServices> {
    // SAFETY: COM is initialized on this thread. The strings and the interfaces outlive the calls
    // that use them.
    let services = unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let none = BSTR::new();
        locator.ConnectServer(
            &BSTR::from(namespace),
            &none,
            &none,
            &none,
            WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
            &none,
            None,
        )?
    };
    allow_impersonation(&services)?;
    Ok(services)
}

/// Only the code of an error leaves the apartment: the error itself can hold a COM object.
fn query_wmi() -> Result<WmiAnswer, HRESULT> {
    let _apartment = ComApartment::enter().map_err(|error| error.code())?;
    read_monitor_classes().map_err(|error| error.code())
}

fn read_monitor_classes() -> windows_core::Result<WmiAnswer> {
    let services = connect(r"root\wmi")?;

    // The columns are named so that the serial number is never read.
    let mut readings: Vec<WmiReading> = rows(
        &services,
        "SELECT InstanceName, ManufacturerName, ProductCodeID, UserFriendlyName, \
         WeekOfManufacture, YearOfManufacture FROM WmiMonitorID",
    )?
    .iter()
    .filter_map(|row| {
        Some(WmiReading {
            instance_name: string(row, w!("InstanceName"))?,
            model_id: characters(row, w!("ManufacturerName"))?
                + &characters(row, w!("ProductCodeID"))?,
            name: characters(row, w!("UserFriendlyName")),
            week: integer(row, w!("WeekOfManufacture")).and_then(|week| week.try_into().ok()),
            year: integer(row, w!("YearOfManufacture")).and_then(|year| year.try_into().ok()),
            ..WmiReading::default()
        })
    })
    .collect();
    let mut incomplete = None;
    let mut join = |query: &str, add: fn(&mut WmiReading, &IWbemClassObject)| {
        for row in optional_rows(rows(&services, query), &mut incomplete) {
            if let Some(name) = string(&row, w!("InstanceName"))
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
    Ok(WmiAnswer {
        readings,
        incomplete,
    })
}

/// The rows of a class that can do without: a class this PC does not have holds no row. Any other
/// failure goes to `incomplete`, because no row then says nothing.
fn optional_rows<T>(
    rows: windows_core::Result<Vec<T>>,
    incomplete: &mut Option<HRESULT>,
) -> Vec<T> {
    const MISSING: [i32; 3] = [
        WBEM_E_INVALID_CLASS.0,
        WBEM_E_NOT_FOUND.0,
        WBEM_E_NOT_SUPPORTED.0,
    ];
    rows.unwrap_or_else(|error| {
        if !MISSING.contains(&error.code().0) {
            incomplete.get_or_insert(error.code());
        }
        Vec::new()
    })
}

/// WMI answers only a caller it can impersonate. The setting is per interface proxy, so the
/// interface itself is passed: a query for `IUnknown` would return another proxy. The rest of the
/// process keeps its own setting.
fn allow_impersonation<'a, T>(proxy: &'a T) -> windows_core::Result<()>
where
    &'a T: Param<IUnknown>,
{
    // SAFETY: The proxy is live, and the server name and identity are optional.
    unsafe {
        CoSetProxyBlanket(
            proxy,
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

/// The rows of one query. It fails when the class is missing or a row does not come in time.
fn rows(services: &IWbemServices, query: &str) -> windows_core::Result<Vec<IWbemClassObject>> {
    // SAFETY: The connection and the strings are live.
    let found = unsafe {
        services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(query),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
    }?;
    allow_impersonation(&found)?;
    let mut rows = Vec::new();
    loop {
        let mut row = [None];
        let mut count = 0;
        // SAFETY: The array has room for the one row asked for, and the count is writable.
        let status = unsafe { found.Next(WMI_ROW_TIMEOUT_MS, &mut row, &mut count) };
        status.ok()?;
        match row[0].take() {
            Some(row) => rows.push(row),
            None if status.0 == WBEM_S_TIMEDOUT.0 => return Err(RPC_E_TIMEOUT.into()),
            None => return Ok(rows),
        }
    }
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

fn string(row: &IWbemClassObject, name: PCWSTR) -> Option<String> {
    let value = property(row, name)?;
    // SAFETY: The variant is live. The returned string is owned and freed below.
    unsafe {
        let text = VariantToStringAlloc(&value.0).ok()?;
        let copy = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const _));
        copy
    }
    .filter(|text| !text.is_empty())
}

fn numbers(row: &IWbemClassObject, name: PCWSTR) -> Vec<i32> {
    let Some(value) = property(row, name) else {
        return Vec::new();
    };
    // SAFETY: The variant is live, and each index is below its element count.
    unsafe {
        (0..VariantGetElementCount(&value.0))
            .map_while(|index| VariantGetInt32Elem(&value.0, index).ok())
            .collect()
    }
}

/// Text that WMI returns as an array of character codes, up to the first zero.
fn characters(row: &IWbemClassObject, name: PCWSTR) -> Option<String> {
    let units: Vec<u16> = numbers(row, name)
        .into_iter()
        .map_while(|unit| u16::try_from(unit).ok())
        .collect();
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
    // WMI hands out an unsigned value as a signed one.
    let number = |name| integer(mode, name).map(i32::cast_unsigned);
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

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::CoQueryProxyBlanket;

    /// CI runners have no monitor, so this only shows that the native calls are sound and bounded.
    #[test]
    fn native_reads_return_without_a_monitor() {
        for output in read_outputs() {
            assert!(!output.display_name.is_empty());
        }
        for reading in read_wmi(&|| true).unwrap_or_default().readings {
            assert!(!reading.instance_name.is_empty());
            assert!(!reading.model_id.is_empty());
        }
        // An unwanted read does not start.
        assert_eq!(read_wmi(&|| false).err(), Some(RPC_E_TIMEOUT));
    }

    /// Classes that every PC has go through the same connection, query and conversions.
    #[test]
    fn wmi_rows_are_read_as_a_caller_it_can_impersonate() {
        let _apartment = ComApartment::enter().unwrap();
        let services = connect(r"root\cimv2").unwrap();
        let mut level = 0;
        // SAFETY: The proxy is live and the level is writable.
        unsafe {
            CoQueryProxyBlanket(
                &services,
                None,
                None,
                None,
                None,
                Some(&mut level),
                None,
                None,
            )
        }
        .unwrap();
        assert_eq!(level, RPC_C_IMP_LEVEL_IMPERSONATE.0);

        let systems = rows(
            &services,
            "SELECT Caption, OSType, MaxNumberOfProcesses, Primary FROM Win32_OperatingSystem",
        )
        .unwrap();
        assert_eq!(systems.len(), 1);
        assert!(string(&systems[0], w!("Caption")).is_some());
        // 18 is Windows NT and its successors.
        assert_eq!(integer(&systems[0], w!("OSType")), Some(18));
        assert_eq!(integer(&systems[0], w!("NoSuchColumn")), None);
        // An unsigned value above the signed range, and a boolean.
        assert_eq!(
            integer(&systems[0], w!("MaxNumberOfProcesses")).map(i32::cast_unsigned),
            Some(u32::MAX)
        );
        assert!(integer(&systems[0], w!("Primary")).is_some_and(|primary| primary != 0));

        let firmware = rows(&services, "SELECT BiosCharacteristics FROM Win32_BIOS").unwrap();
        assert!(!numbers(&firmware[0], w!("BiosCharacteristics")).is_empty());

        let missing = rows(&services, "SELECT Name FROM PowerTamer_NoSuchClass");
        assert!(missing.is_err());
        let mut incomplete = None;
        assert!(optional_rows(missing, &mut incomplete).is_empty());
        assert_eq!(incomplete, None);
    }

    #[test]
    fn only_a_missing_class_counts_as_an_answer() {
        let mut incomplete = None;
        let mut read = |rows: windows_core::Result<Vec<u8>>| {
            let rows = optional_rows(rows, &mut incomplete);
            (rows, incomplete)
        };
        let failure = |code: i32| Err(HRESULT(code).into());
        assert_eq!(read(Ok(vec![1])), (vec![1], None));
        assert_eq!(read(failure(WBEM_E_INVALID_CLASS.0)), (vec![], None));
        assert_eq!(read(failure(WBEM_E_NOT_SUPPORTED.0)), (vec![], None));
        // The first failure is kept, and a later class still gives its rows.
        let timeout = Some(RPC_E_TIMEOUT);
        assert_eq!(read(Err(RPC_E_TIMEOUT.into())), (vec![], timeout));
        assert_eq!(read(failure(E_FAIL.0)), (vec![], timeout));
        assert_eq!(read(Ok(vec![2])), (vec![2], timeout));
    }
}
