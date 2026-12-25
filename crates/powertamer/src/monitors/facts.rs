//! What Windows already knows about each monitor, without any DDC/CI traffic (ADR 0031 §2).
//!
//! Raw readings from EDID, WMI, DXGI and CCD become facts only after they are attributed to one
//! monitor. A fact that cannot be read or attributed is `None`, never an error. Facts are for
//! display: none of them authorizes a write or says that a monitor supports DDC/CI.

#[cfg(windows)]
pub mod win32;

use super::connection::{DisplayTarget, TargetError, target_for_instance};
use super::edid::Edid;
use super::identity::{DiscoveredMonitor, PhysicalSize};
use serde_json::{Value, json};

/// How far a value can be trusted. A fact without a value is `absent` in the contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Windows or the monitor states it.
    Reported,
    /// Windows filled a gap with a standard value. It says nothing about this monitor.
    Default,
    /// Derived from another fact, or from a source that does not answer the exact question.
    Estimated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Edid,
    Wmi,
    Dxgi,
    Ccd,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known<T> {
    pub value: T,
    pub status: Status,
    pub source: Source,
}

pub type Fact<T> = Option<Known<T>>;

fn fact<T>(source: Source, status: Status, value: T) -> Fact<T> {
    Some(Known {
        value,
        status,
        source,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManufactureDate {
    pub year: u16,
    /// 1 to 53, when the monitor gives one.
    pub week: Option<u8>,
    /// The year is the model's, not the unit's.
    pub model_year: bool,
}

/// What carries the picture to the monitor, as far as Windows can see. An adapter or a dock on
/// the way can hide the monitor's own input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connector {
    Vga,
    Dvi,
    Hdmi,
    DisplayPort,
    /// A panel built into the PC.
    Internal,
    Miracast,
    /// A USB display adapter or similar.
    IndirectWired,
    /// No physical monitor.
    Virtual,
    /// Named by Windows, and too rare to tell apart here.
    Other,
}

impl Connector {
    /// Reads a `DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY`, which WMI reports with the same values.
    /// `None` when Windows does not name the connector, or names one this version does not know.
    pub fn from_output_technology(technology: u32) -> Option<Self> {
        Some(match technology {
            0 => Self::Vga,
            4 => Self::Dvi,
            5 => Self::Hdmi,
            // LVDS, embedded DisplayPort, embedded UDI and "internal".
            6 | 11 | 13 | 0x8000_0000 => Self::Internal,
            // 18 is DisplayPort tunnelled over USB4.
            10 | 18 => Self::DisplayPort,
            15 => Self::Miracast,
            16 => Self::IndirectWired,
            17 => Self::Virtual,
            1..=3 | 8 | 9 | 12 | 14 => Self::Other,
            _ => return None,
        })
    }

    fn code(self) -> &'static str {
        match self {
            Self::Vga => "vga",
            Self::Dvi => "dvi",
            Self::Hdmi => "hdmi",
            Self::DisplayPort => "displayport",
            Self::Internal => "internal",
            Self::Miracast => "miracast",
            Self::IndirectWired => "indirect_wired",
            Self::Virtual => "virtual",
            Self::Other => "other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ListedMode {
    pub width: u32,
    pub height: u32,
    pub refresh_millihertz: Option<u32>,
}

impl ListedMode {
    /// `None` without a size. The refresh rate is optional.
    pub fn new(width: u32, height: u32, rate: u32, per: u32) -> Option<Self> {
        (width != 0 && height != 0).then_some(Self {
            width,
            height,
            refresh_millihertz: (u64::from(rate) * 1000)
                .checked_div(u64::from(per))
                .and_then(|rate| u32::try_from(rate).ok())
                .filter(|&rate| rate != 0),
        })
    }
}

/// The modes the monitor lists, largest and fastest first, without interlaced ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedModes {
    pub preferred: Option<ListedMode>,
    pub modes: Vec<ListedMode>,
}

/// A monitor lists a few dozen modes. The cap only bounds what a broken descriptor can publish.
const MAX_LISTED_MODES: usize = 64;

impl ListedModes {
    /// `modes` in the order Windows lists them, `None` for one that cannot be used, so that the
    /// index of the preferred one stays right.
    fn from_listed(modes: &[Option<ListedMode>], preferred: Option<usize>) -> Option<Self> {
        let preferred = preferred.and_then(|index| *modes.get(index)?);
        let mut modes: Vec<_> = modes.iter().flatten().copied().collect();
        modes.sort_by_key(|mode| {
            std::cmp::Reverse((
                u64::from(mode.width) * u64::from(mode.height),
                mode.width,
                mode.refresh_millihertz,
            ))
        });
        modes.dedup();
        modes.truncate(MAX_LISTED_MODES);
        (!modes.is_empty()).then_some(Self { preferred, modes })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorSpace {
    /// SDR. DXGI does not tell wide colour from sRGB.
    Srgb,
    Hdr10,
    Other,
}

/// Luminance in thousandths of a nit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Luminance {
    pub min: u32,
    /// Peak, usually on a small part of the screen.
    pub max: u32,
    pub max_full_frame: u32,
}

impl Luminance {
    /// `None` for values that no display can have.
    pub fn from_nits(min: f32, max: f32, max_full_frame: f32) -> Option<Self> {
        let valid = |nits: f32| (0.0..=100_000.0).contains(&nits);
        // The range check keeps every product far below the integer limits.
        let thousandths = |nits: f32| (f64::from(nits) * 1000.0).round() as u32;
        (valid(min) && valid(max) && valid(max_full_frame) && max > min).then(|| Self {
            min: thousandths(min),
            max: thousandths(max),
            max_full_frame: thousandths(max_full_frame),
        })
    }
}

/// The colour mode Windows drives the monitor in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    Sdr,
    /// SDR with automatic colour management.
    WideColor,
    Hdr,
}

/// Facts of one monitor.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MonitorFacts {
    pub name: Fact<String>,
    pub manufactured: Fact<ManufactureDate>,
    pub physical_size: Fact<PhysicalSize>,
    /// Red, green, blue and white point, as [`Edid::chromaticities`] gives them.
    pub chromaticities: Fact<[[u16; 2]; 4]>,
    pub connector: Fact<Connector>,
    pub listed_modes: Fact<ListedModes>,
    pub bits_per_color: Fact<u32>,
    pub color_space: Fact<ColorSpace>,
    pub luminance: Fact<Luminance>,
    pub color_mode: Fact<ColorMode>,
    pub hdr_supported: Fact<bool>,
    /// WMI has not answered in full for this observation. Not published.
    pub wmi_pending: bool,
}

/// `IDXGIOutput6::GetDesc1` of one desktop output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputReading {
    pub display_name: String,
    pub bits_per_color: u32,
    pub color_space: ColorSpace,
    pub luminance: Option<Luminance>,
}

/// Advanced colour state of one CCD target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorReading {
    pub mode: ColorMode,
    /// `None` when Windows gives no hint either way.
    pub hdr_supported: Option<(bool, Status)>,
}

impl ColorReading {
    /// Reads `DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO_2` (Windows 11 24H2), which separates HDR
    /// from wide colour.
    pub fn from_info_2(flags: u32, active_mode: i32) -> Option<Self> {
        const HDR_SUPPORTED: u32 = 1 << 4;
        Some(Self {
            mode: match active_mode {
                0 => ColorMode::Sdr,
                1 => ColorMode::WideColor,
                2 => ColorMode::Hdr,
                _ => return None,
            },
            hdr_supported: Some((flags & HDR_SUPPORTED != 0, Status::Reported)),
        })
    }

    /// Reads the older `DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO`, where "advanced colour" is HDR or,
    /// when wide colour is enforced, SDR with automatic colour management.
    pub fn from_info(flags: u32) -> Self {
        let [supported, enabled, wide_color] = [0, 1, 2].map(|bit| flags & (1 << bit) != 0);
        match (supported, enabled, wide_color) {
            (_, true, false) => Self {
                mode: ColorMode::Hdr,
                hdr_supported: Some((true, Status::Reported)),
            },
            (_, true, true) => Self {
                mode: ColorMode::WideColor,
                hdr_supported: None,
            },
            (true, false, _) => Self {
                mode: ColorMode::Sdr,
                hdr_supported: Some((true, Status::Estimated)),
            },
            (false, false, _) => Self {
                mode: ColorMode::Sdr,
                hdr_supported: Some((false, Status::Reported)),
            },
        }
    }
}

/// What the `root\wmi` monitor classes say about one instance. The serial number is never read.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct WmiReading {
    pub instance_name: String,
    /// Manufacturer and product code, written as in a device path (`ABC1234`).
    pub model_id: String,
    pub name: Option<String>,
    pub week: Option<u8>,
    pub year: Option<u16>,
    /// Image size in centimetres.
    pub size_cm: Option<(u32, u32)>,
    pub output_technology: Option<u32>,
    /// In the order Windows lists them; see [`ListedModes::from_listed`].
    pub modes: Vec<Option<ListedMode>>,
    pub preferred_mode: Option<usize>,
}

/// The instance name identifies one device, so it never reaches a log through `{:?}`.
impl std::fmt::Debug for WmiReading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WmiReading(..)")
    }
}

/// What ties one monitor to its readings.
pub struct Attribution<'a> {
    target: &'a DisplayTarget,
    /// The EDID Windows holds, if it is the model on the live target.
    edid: Option<Edid>,
    /// Another active target shows the same desktop output.
    cloned: bool,
}

impl<'a> Attribution<'a> {
    /// Attributes `monitor` to its one live target. `before` and `after` are the active targets
    /// around the reads: a mapping that moved in between proves nothing.
    pub fn new(
        monitor: &DiscoveredMonitor,
        before: &'a [DisplayTarget],
        after: &[DisplayTarget],
        cached_edid: impl FnOnce(&str) -> Option<Vec<u8>>,
    ) -> Result<Self, TargetError> {
        let target = target_for_instance(before, &monitor.resource_id)?;
        let on_output = |target: &&DisplayTarget| {
            target
                .display_name
                .eq_ignore_ascii_case(&monitor.display_name)
        };
        let clones = |targets: &[DisplayTarget]| targets.iter().filter(on_output).count();
        if !on_output(&target)
            || target_for_instance(after, &monitor.resource_id)? != target
            || clones(before) != clones(after)
        {
            return Err(TargetError::Ambiguous);
        }
        Ok(Self {
            target,
            edid: cached_edid(&target.resource_id)
                .and_then(Edid::parse)
                .filter(|edid| {
                    target
                        .edid_model
                        .is_some_and(|model| edid.matches_ccd_model(model))
                }),
            cloned: clones(before) > 1,
        })
    }

    /// `Default` where Windows fills in what the monitor does not say. Microsoft names a clone
    /// set and an EDID with missing or invalid data for `GetDesc1`, and a monitor without a
    /// descriptor for the WMI mode list.
    fn status(&self, stated: impl FnOnce(&Edid) -> bool) -> Status {
        if !self.cloned && self.edid.as_ref().is_some_and(stated) {
            Status::Reported
        } else {
            Status::Default
        }
    }
}

impl MonitorFacts {
    /// Facts from the sources that answer at once. `color` is the state of the attributed target.
    pub fn read(
        attribution: &Attribution<'_>,
        outputs: &[OutputReading],
        color: Option<ColorReading>,
    ) -> Self {
        let edid = attribution.edid.as_ref();
        let output = only(outputs.iter().filter(|output| {
            output
                .display_name
                .eq_ignore_ascii_case(&attribution.target.display_name)
        }));
        let described = attribution.status(|_| true);
        let from_edid = Status::Reported;
        Self {
            name: edid
                .and_then(Edid::name)
                .and_then(|name| fact(Source::Edid, from_edid, name)),
            manufactured: edid
                .and_then(|edid| manufacture_date(edid.manufacture_week(), edid.manufacture_year()))
                .and_then(|date| fact(Source::Edid, from_edid, date)),
            physical_size: edid
                .and_then(Edid::physical_size)
                .and_then(|size| fact(Source::Edid, from_edid, size)),
            chromaticities: edid
                .and_then(Edid::chromaticities)
                .and_then(|points| fact(Source::Edid, from_edid, points)),
            connector: Connector::from_output_technology(attribution.target.output_technology)
                .and_then(|connector| fact(Source::Ccd, Status::Reported, connector)),
            listed_modes: None,
            bits_per_color: output
                .filter(|output| output.bits_per_color != 0)
                .and_then(|output| fact(Source::Dxgi, described, output.bits_per_color)),
            color_space: output
                .and_then(|output| fact(Source::Dxgi, described, output.color_space)),
            luminance: output
                .and_then(|output| output.luminance)
                .and_then(|luminance| {
                    let status = attribution.status(Edid::states_luminance);
                    fact(Source::Dxgi, status, luminance)
                }),
            color_mode: color.and_then(|color| fact(Source::Ccd, Status::Reported, color.mode)),
            hdr_supported: color
                .and_then(|color| color.hdr_supported)
                .and_then(|(supported, status)| fact(Source::Ccd, status, supported)),
            wmi_pending: true,
        }
    }

    /// While WMI has not answered for this observation, keeps what it said for the previous one
    /// of the same topology, so that lasting facts do not come and go on every display change.
    pub fn keep_wmi_of(&mut self, previous: &Self) {
        fn keep<T: Clone>(fact: &mut Fact<T>, previous: &Fact<T>) {
            let from_wmi = |known: &Known<T>| known.source == Source::Wmi;
            if fact.is_none() && previous.as_ref().is_some_and(from_wmi) {
                fact.clone_from(previous);
            }
        }
        if !self.wmi_pending {
            return;
        }
        keep(&mut self.name, &previous.name);
        keep(&mut self.manufactured, &previous.manufactured);
        keep(&mut self.physical_size, &previous.physical_size);
        keep(&mut self.connector, &previous.connector);
        keep(&mut self.listed_modes, &previous.listed_modes);
    }

    /// Adds what WMI knows and corroborates the connector with it.
    pub fn add_wmi(&mut self, attribution: &Attribution<'_>, reading: &WmiReading) {
        if self.name.is_none() {
            self.name = reading
                .name
                .clone()
                .and_then(|name| fact(Source::Wmi, Status::Reported, name));
        }
        if self.manufactured.is_none() {
            self.manufactured = reading
                .year
                .and_then(|year| manufacture_date(reading.week.unwrap_or(0), year))
                .and_then(|date| fact(Source::Wmi, Status::Reported, date));
        }
        if self.physical_size.is_none() {
            // Rounded to centimetres, and possibly only an aspect ratio.
            self.physical_size = reading
                .size_cm
                .filter(|(width, height)| *width >= 5 && *height >= 5)
                .and_then(|(width, height)| {
                    let size = PhysicalSize {
                        width: width * 10,
                        height: height * 10,
                    };
                    fact(Source::Wmi, Status::Estimated, size)
                });
        }
        if let Some(connector) = reading
            .output_technology
            .and_then(Connector::from_output_technology)
        {
            self.connector = match &self.connector {
                // Two sources that contradict each other do not describe the same connection.
                Some(known) if known.value != connector => None,
                _ => fact(Source::Wmi, Status::Reported, connector),
            };
        }
        // Another monitor of a clone set does not change what this one lists.
        let status = if attribution.edid.is_some() {
            Status::Reported
        } else {
            Status::Default
        };
        self.listed_modes = ListedModes::from_listed(&reading.modes, reading.preferred_mode)
            .and_then(|modes| fact(Source::Wmi, status, modes));
    }

    /// Without the facts that can change while the monitor stays connected. They are read again
    /// on a display change and never carried across one.
    pub fn without_live_state(mut self) -> Self {
        self.bits_per_color = None;
        self.color_space = None;
        self.luminance = None;
        self.color_mode = None;
        self.hdr_supported = None;
        self
    }

    /// The `facts` object of the section contract: `{ value, status, source }` for each fact.
    pub fn to_contract(&self) -> Value {
        json!({
            "name": contract(&self.name, |name| json!(name)),
            "manufacture_date": contract(&self.manufactured, |date| json!({
                "year": date.year, "week": date.week, "model_year": date.model_year,
            })),
            "physical_size_mm": contract(&self.physical_size, |size| json!({
                "width": size.width, "height": size.height,
            })),
            "color_primaries": contract(&self.chromaticities, |points| {
                let [red, green, blue, white] = points.map(|point| {
                    // The EDID steps are about 0.001.
                    point.map(|n| (f64::from(n) / 1024.0 * 10_000.0).round() / 10_000.0)
                });
                json!({"red": red, "green": green, "blue": blue, "white": white})
            }),
            "connection": contract(&self.connector, |connector| json!(connector.code())),
            "listed_modes": contract(&self.listed_modes, |listed| json!({
                "preferred": listed.preferred.map(mode_contract),
                "modes": listed.modes.iter().copied().map(mode_contract).collect::<Vec<_>>(),
            })),
            "bits_per_color": contract(&self.bits_per_color, |bits| json!(bits)),
            "color_space": contract(&self.color_space, |space| json!(match space {
                ColorSpace::Srgb => "srgb",
                ColorSpace::Hdr10 => "hdr10",
                ColorSpace::Other => "other",
            })),
            "luminance_nits": contract(&self.luminance, |luminance| {
                let nits = |value: u32| f64::from(value) / 1000.0;
                json!({"min": nits(luminance.min), "max": nits(luminance.max),
                    "max_full_frame": nits(luminance.max_full_frame)})
            }),
            "color_mode": contract(&self.color_mode, |mode| json!(match mode {
                ColorMode::Sdr => "sdr",
                ColorMode::WideColor => "wide_color",
                ColorMode::Hdr => "hdr",
            })),
            "hdr_supported": contract(&self.hdr_supported, |supported| json!(supported)),
        })
    }
}

fn contract<T>(fact: &Fact<T>, value: impl FnOnce(&T) -> Value) -> Value {
    match fact {
        None => json!({"value": null, "status": "absent", "source": null}),
        Some(known) => json!({
            "value": value(&known.value),
            "status": match known.status {
                Status::Reported => "reported",
                Status::Default => "default",
                Status::Estimated => "estimated",
            },
            "source": match known.source {
                Source::Edid => "edid",
                Source::Wmi => "wmi",
                Source::Dxgi => "dxgi",
                Source::Ccd => "ccd",
            },
        }),
    }
}

fn mode_contract(mode: ListedMode) -> Value {
    json!({"width": mode.width, "height": mode.height,
        "refresh_hz": mode.refresh_millihertz.map(|rate| f64::from(rate) / 1000.0)})
}

/// Week 0 is unspecified and 0xff makes the year a model year. EDID years start in 1990, which
/// is also what an empty field reads as.
fn manufacture_date(week: u8, year: u16) -> Option<ManufactureDate> {
    (year > 1990).then_some(ManufactureDate {
        year,
        week: (1..=53).contains(&week).then_some(week),
        model_year: week == 0xff,
    })
}

/// Whether a model written as `ABC1234` is the one the display configuration API packs in
/// `ccd_model`, in either byte order of the manufacturer (see [`Edid::matches_ccd_model`]).
fn is_ccd_model(model_id: &str, ccd_model: u32) -> bool {
    let Some((manufacturer, product)) = model_id.split_at_checked(3) else {
        return false;
    };
    // Three letters of five bits, A being 1.
    let Some(manufacturer) = manufacturer.bytes().try_fold(0u16, |packed, letter| {
        let letter = letter.to_ascii_uppercase();
        letter
            .is_ascii_uppercase()
            .then(|| (packed << 5) | u16::from(letter - b'A' + 1))
    }) else {
        return false;
    };
    let live = (ccd_model >> 16) as u16;
    (live == manufacturer || live.swap_bytes() == manufacturer)
        && u16::from_str_radix(product, 16) == Ok(ccd_model as u16)
}

/// The WMI reading of the monitor device `device_id`. Windows names a WMI instance after its
/// device with `_` and a number added. Only one row may fit, and its model must be the one on the
/// live target or, when Windows gives none there, the one in the device path.
pub fn wmi_reading<'a>(
    readings: &'a [WmiReading],
    device_id: &str,
    monitor: &DiscoveredMonitor,
    attribution: &Attribution<'_>,
) -> Option<&'a WmiReading> {
    let names_device = |instance: &str| {
        instance.rsplit_once('_').is_some_and(|(device, index)| {
            device.eq_ignore_ascii_case(device_id)
                && !index.is_empty()
                && index.bytes().all(|byte| byte.is_ascii_digit())
        })
    };
    only(
        readings
            .iter()
            .filter(|reading| names_device(&reading.instance_name)),
    )
    .filter(|reading| match attribution.target.edid_model {
        Some(live) => is_ccd_model(&reading.model_id, live),
        None => monitor
            .edid_model_id
            .as_deref()
            .is_some_and(|model| model.eq_ignore_ascii_case(&reading.model_id)),
    })
}

fn only<T>(mut items: impl Iterator<Item = T>) -> Option<T> {
    let first = items.next();
    items.next().is_none().then_some(first).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitors::connection::EdidSerial;
    use crate::monitors::edid::test_support::{FakeEdid, seal};
    use crate::monitors::identity::extract_edid_model_id;

    const ID: &str =
        r"\\?\DISPLAY#DQT5678#5&00000001&0&UID1#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
    const DEVICE: &str = r"DISPLAY\DQT5678\5&00000001&0&UID1";
    const OUTPUT: &str = r"\\.\DISPLAY1";

    fn monitor() -> DiscoveredMonitor {
        DiscoveredMonitor {
            display_name: OUTPUT.into(),
            resource_id: ID.into(),
            edid_model_id: extract_edid_model_id(ID),
            state_flags: 1,
            physical_monitor_count: 1,
        }
    }

    fn target() -> DisplayTarget {
        DisplayTarget {
            resource_id: ID.into(),
            display_name: OUTPUT.into(),
            monitor_name: None,
            available: true,
            adapter_path: "adapter".into(),
            target_id: 1,
            output_technology: 10,
            edid_model: Some(FakeEdid::default().ccd_model()),
            serial: EdidSerial::default(),
        }
    }

    /// An EDID with a name, a size and chromaticities, and a peak luminance if `hdr`.
    fn edid(hdr: bool) -> Vec<u8> {
        let mut bytes = if hdr {
            // The vendor block starts as an extended block, whose tag is the first byte given.
            let mut bytes = FakeEdid::default().hdmi_bytes([6, 5, 1]);
            bytes[134] = 0xe5;
            bytes[138] = 120;
            seal(&mut bytes[128..]);
            bytes
        } else {
            FakeEdid::default().bytes()
        };
        (bytes[21], bytes[22]) = (60, 34);
        bytes[25..35]
            .copy_from_slice(&[0xee, 0x91, 0xa3, 0x54, 0x4c, 0x99, 0x26, 0x0f, 0x50, 0x54]);
        bytes[90..95].copy_from_slice(&[0, 0, 0, 0xfc, 0]);
        bytes[95..108].copy_from_slice(b"Example 27\n  ");
        seal(&mut bytes);
        bytes
    }

    fn output(display_name: &str) -> OutputReading {
        OutputReading {
            display_name: display_name.into(),
            bits_per_color: 8,
            color_space: ColorSpace::Srgb,
            luminance: Luminance::from_nits(0.5, 270.0, 250.0),
        }
    }

    fn wmi() -> WmiReading {
        WmiReading {
            instance_name: format!("{DEVICE}_0"),
            model_id: "DQT5678".into(),
            name: Some("From WMI".into()),
            week: Some(0),
            year: Some(2023),
            size_cm: Some((60, 34)),
            output_technology: Some(10),
            modes: [(1920, 1080, 60), (2560, 1440, 60), (2560, 1440, 144)]
                .map(|(width, height, rate)| ListedMode::new(width, height, rate, 1))
                .into(),
            preferred_mode: Some(1),
        }
    }

    fn attribute(targets: &[DisplayTarget], edid: Option<Vec<u8>>) -> Attribution<'_> {
        Attribution::new(&monitor(), targets, targets, |_| edid)
            .unwrap_or_else(|error| panic!("not attributed: {error:?}"))
    }

    fn status<T>(fact: &Fact<T>) -> Option<Status> {
        fact.as_ref().map(|known| known.status)
    }

    fn value<T: Clone>(fact: &Fact<T>) -> Option<T> {
        fact.as_ref().map(|known| known.value.clone())
    }

    #[test]
    fn a_described_monitor_has_reported_facts_from_every_source() {
        let targets = [target()];
        let attribution = attribute(&targets, Some(edid(true)));
        let color = ColorReading::from_info_2(1 << 4, 2);
        let mut facts = MonitorFacts::read(&attribution, &[output(OUTPUT)], color);
        facts.add_wmi(&attribution, &wmi());

        // The EDID wins over WMI, which derives the same facts from it.
        assert_eq!(value(&facts.name).as_deref(), Some("Example 27"));
        assert_eq!(
            value(&facts.manufactured),
            Some(ManufactureDate {
                year: 2024,
                week: Some(12),
                model_year: false
            })
        );
        assert_eq!(
            value(&facts.physical_size),
            Some(PhysicalSize {
                width: 600,
                height: 340
            })
        );
        assert_eq!(status(&facts.luminance), Some(Status::Reported));
        assert_eq!(status(&facts.bits_per_color), Some(Status::Reported));
        assert_eq!(value(&facts.color_mode), Some(ColorMode::Hdr));
        assert_eq!(value(&facts.connector), Some(Connector::DisplayPort));
        let listed = value(&facts.listed_modes).unwrap();
        assert_eq!(listed.preferred, ListedMode::new(2560, 1440, 60, 1));
        assert_eq!(
            listed.modes[0],
            ListedMode::new(2560, 1440, 144, 1).unwrap()
        );

        let contract = facts.to_contract();
        assert_eq!(
            contract["name"],
            json!({"value": "Example 27", "status": "reported", "source": "edid"})
        );
        assert_eq!(
            contract["color_primaries"]["value"]["red"],
            json!([0.6396, 0.3301])
        );
        assert_eq!(
            contract["listed_modes"]["value"]["preferred"],
            json!({"width": 2560, "height": 1440, "refresh_hz": 60.0})
        );
        assert_eq!(
            contract["luminance_nits"]["value"],
            json!({"min": 0.5, "max": 270.0, "max_full_frame": 250.0})
        );
        // Nothing that identifies the unit or its device.
        let text = contract.to_string();
        for private in ["unit-a", "UID1", "adapter", "DISPLAY"] {
            assert!(!text.contains(private), "{private}");
        }
    }

    #[test]
    fn a_luminance_the_monitor_does_not_state_is_a_default() {
        let targets = [target()];
        let attribution = attribute(&targets, Some(edid(false)));
        let facts = MonitorFacts::read(&attribution, &[output(OUTPUT)], None);
        assert_eq!(status(&facts.luminance), Some(Status::Default));
        assert_eq!(status(&facts.bits_per_color), Some(Status::Reported));
    }

    #[test]
    fn without_a_usable_edid_windows_values_are_defaults_and_wmi_fills_in() {
        let targets = [target()];
        let mut stale = FakeEdid::default();
        stale.product += 1;
        for bytes in [None, Some(vec![0; 128]), Some(stale.bytes())] {
            let attribution = attribute(&targets, bytes);
            let mut facts = MonitorFacts::read(&attribution, &[output(OUTPUT)], None);
            assert_eq!(facts.name, None);
            assert_eq!(facts.chromaticities, None);
            assert_eq!(status(&facts.bits_per_color), Some(Status::Default));
            assert_eq!(status(&facts.color_space), Some(Status::Default));
            assert_eq!(status(&facts.luminance), Some(Status::Default));
            // The connection does not depend on the monitor's description.
            assert_eq!(status(&facts.connector), Some(Status::Reported));

            facts.add_wmi(&attribution, &wmi());
            assert_eq!(value(&facts.name).as_deref(), Some("From WMI"));
            assert_eq!(value(&facts.manufactured).unwrap().week, None);
            assert_eq!(status(&facts.physical_size), Some(Status::Estimated));
            assert_eq!(status(&facts.listed_modes), Some(Status::Default));
        }
    }

    #[test]
    fn a_clone_set_keeps_the_edid_facts_and_makes_the_output_a_default() {
        let mut other = target();
        (other.resource_id, other.target_id) = ("other".into(), 2);
        let targets = [target(), other];
        let attribution = attribute(&targets, Some(edid(true)));
        let facts = MonitorFacts::read(&attribution, &[output(OUTPUT)], None);
        assert_eq!(status(&facts.name), Some(Status::Reported));
        assert_eq!(status(&facts.bits_per_color), Some(Status::Default));
        assert_eq!(status(&facts.luminance), Some(Status::Default));
    }

    #[test]
    fn an_uncertain_mapping_attributes_nothing() {
        let attributed = |before: &[DisplayTarget], after: &[DisplayTarget]| {
            Attribution::new(&monitor(), before, after, |_| None).is_ok()
        };
        let changed = |change: fn(&mut DisplayTarget)| {
            let mut target = target();
            change(&mut target);
            target
        };
        let same = [target()];
        assert!(attributed(&same, &same));
        // No path, two paths, an inactive one, or one that leads to another desktop output.
        assert!(!attributed(&[], &[]));
        let twice = [target(), target()];
        assert!(!attributed(&twice, &twice));
        let inactive = [changed(|target| target.available = false)];
        assert!(!attributed(&inactive, &inactive));
        let elsewhere = [changed(|target| {
            target.display_name = r"\\.\DISPLAY2".into()
        })];
        assert!(!attributed(&elsewhere, &elsewhere));
        // The mapping moved while the facts were read.
        assert!(!attributed(&same, &[]));
        assert!(!attributed(&same, &elsewhere));
        assert!(!attributed(
            &same,
            &[changed(|target| target.target_id = 2)]
        ));
        let joined = changed(|target| {
            (target.resource_id, target.target_id) = ("other".into(), 2);
        });
        assert!(!attributed(&same, &[target(), joined]));
    }

    #[test]
    fn output_facts_need_exactly_one_output_of_that_name() {
        let targets = [target()];
        let attribution = attribute(&targets, Some(edid(false)));
        let bits = |outputs: &[OutputReading]| {
            value(&MonitorFacts::read(&attribution, outputs, None).bits_per_color)
        };
        assert_eq!(bits(&[output(r"\\.\display1"), output("other")]), Some(8));
        assert_eq!(bits(&[output("other")]), None);
        assert_eq!(bits(&[output(OUTPUT), output(OUTPUT)]), None);
        assert_eq!(bits(&[]), None);
    }

    #[test]
    fn a_wmi_row_must_name_the_device_and_its_model() {
        let row = |instance: &str, model: &str| WmiReading {
            instance_name: instance.into(),
            model_id: model.into(),
            ..WmiReading::default()
        };
        let targets = [target()];
        let attribution = attribute(&targets, None);
        let found =
            |rows: &[WmiReading]| wmi_reading(rows, DEVICE, &monitor(), &attribution).is_some();
        let own = row(&format!("{}_0", DEVICE.to_lowercase()), "dqt5678");
        assert!(found(std::slice::from_ref(&own)));
        assert!(found(&[row("another_0", "DQT5678"), own.clone()]));
        assert!(!found(&[]));
        assert!(!found(&[row(DEVICE, "DQT5678")]));
        assert!(!found(&[row(&format!("{DEVICE}_"), "DQT5678")]));
        // Instance 1 is the start of the name of instance 12.
        assert!(!found(&[row(&format!("{DEVICE}2_0"), "DQT5678")]));
        assert!(!found(&[row(&format!("{DEVICE}_0"), "ABC9999")]));
        assert!(!found(&[
            own.clone(),
            row(&format!("{DEVICE}_1"), "DQT5678")
        ]));

        // The live model decides, in either byte order; without one, the device path does.
        let on_model = |edid_model| {
            let mut targets = [target()];
            targets[0].edid_model = edid_model;
            let attribution = attribute(&targets, None);
            wmi_reading(std::slice::from_ref(&own), DEVICE, &monitor(), &attribution).is_some()
        };
        assert!(on_model(Some(0x1234_5678)));
        assert!(on_model(Some(0x3412_5678)));
        assert!(on_model(None));
        assert!(!on_model(Some(0x1234_5679)));
        assert!(!on_model(Some(0x1235_5678)));
        for malformed in ["", "DQ", "D1T5678", "DQT", "DQTxyz", "ÉQ5678"] {
            assert!(!is_ccd_model(malformed, 0x1234_5678), "{malformed}");
        }
    }

    #[test]
    fn wmi_facts_stay_while_a_new_answer_is_pending() {
        let targets = [target()];
        let attribution = attribute(&targets, None);
        let read = || MonitorFacts::read(&attribution, &[output(OUTPUT)], None);
        let mut complete = read();
        complete.add_wmi(&attribution, &wmi());
        complete.wmi_pending = false;

        let mut pending = read();
        pending.keep_wmi_of(&complete);
        assert_eq!(pending.name, complete.name);
        assert_eq!(pending.listed_modes, complete.listed_modes);
        assert_eq!(pending.physical_size, complete.physical_size);
        // The live path answered at once for the connector.
        assert_eq!(pending.connector, read().connector);
        // What another source answered at once is not replaced.
        let edid_facts = {
            let attribution = attribute(&targets, Some(edid(false)));
            MonitorFacts::read(&attribution, &[], None)
        };
        let mut described = edid_facts.clone();
        described.keep_wmi_of(&complete);
        assert_eq!(described.name, edid_facts.name);
        // One class failed: what the others said is new, and the rest is kept.
        let mut partial = read();
        partial.add_wmi(
            &attribution,
            &WmiReading {
                name: Some("Renamed".into()),
                modes: Vec::new(),
                size_cm: None,
                ..wmi()
            },
        );
        partial.keep_wmi_of(&complete);
        assert_eq!(value(&partial.name).as_deref(), Some("Renamed"));
        assert_eq!(partial.listed_modes, complete.listed_modes);
        assert_eq!(partial.physical_size, complete.physical_size);
        // An answer without a fact is final.
        let mut answered = read();
        answered.wmi_pending = false;
        answered.keep_wmi_of(&complete);
        assert_eq!(answered.name, None);
    }

    #[test]
    fn two_sources_that_disagree_leave_no_connection() {
        let mut targets = [target()];
        targets[0].output_technology = 0x8000_0000;
        let attribution = attribute(&targets, None);
        let connector = |technology| {
            let mut facts = MonitorFacts::read(&attribution, &[], None);
            let reading = WmiReading {
                output_technology: technology,
                ..wmi()
            };
            facts.add_wmi(&attribution, &reading);
            facts.connector
        };
        // Embedded DisplayPort and "internal" are the same thing to the user.
        let internal = connector(Some(11)).unwrap();
        assert_eq!(internal.value, Connector::Internal);
        assert_eq!(internal.source, Source::Wmi);
        assert_eq!(connector(Some(5)), None);
        // Unknown to WMI: the live path still names it.
        assert_eq!(connector(None).unwrap().source, Source::Ccd);
        assert_eq!(connector(Some(u32::MAX)).unwrap().source, Source::Ccd);
    }

    #[test]
    fn older_windows_separates_hdr_from_wide_color_only_when_active() {
        let read = |flags| {
            let reading = ColorReading::from_info(flags);
            (reading.mode, reading.hdr_supported)
        };
        assert_eq!(read(0), (ColorMode::Sdr, Some((false, Status::Reported))));
        assert_eq!(
            read(0b001),
            (ColorMode::Sdr, Some((true, Status::Estimated)))
        );
        assert_eq!(
            read(0b011),
            (ColorMode::Hdr, Some((true, Status::Reported)))
        );
        assert_eq!(read(0b111), (ColorMode::WideColor, None));
        assert_eq!(ColorReading::from_info_2(0, 3), None);
        assert_eq!(
            ColorReading::from_info_2(0b0100_0001, 1),
            Some(ColorReading {
                mode: ColorMode::WideColor,
                hdr_supported: Some((false, Status::Reported)),
            })
        );
    }

    #[test]
    fn implausible_values_are_absent() {
        assert_eq!(Luminance::from_nits(0.0, 0.0, 0.0), None);
        assert_eq!(Luminance::from_nits(f32::NAN, 400.0, 400.0), None);
        assert_eq!(Luminance::from_nits(0.1, f32::INFINITY, 400.0), None);
        assert_eq!(ListedMode::new(0, 1080, 60, 1), None);
        assert_eq!(
            ListedMode::new(1920, 1080, 60, 0)
                .unwrap()
                .refresh_millihertz,
            None
        );
        assert_eq!(
            ListedMode::new(1920, 1080, 60_000, 1001)
                .unwrap()
                .refresh_millihertz,
            Some(59_940)
        );
        assert_eq!(manufacture_date(12, 1990), None);
        assert!(manufacture_date(0xff, 2024).unwrap().model_year);
        assert_eq!(ListedModes::from_listed(&[None], Some(0)), None);
        // The index counts the unusable modes too.
        let modes = [None, ListedMode::new(800, 600, 60, 1)];
        assert_eq!(
            ListedModes::from_listed(&modes, Some(1)).unwrap().preferred,
            modes[1]
        );
        let many: Vec<_> = (1..200)
            .map(|side| ListedMode::new(side, side, 60, 1))
            .collect();
        let listed = ListedModes::from_listed(&many, Some(500)).unwrap();
        assert_eq!((listed.modes.len(), listed.preferred), (64, None));
        assert_eq!(listed.modes[0].width, 199);
    }
}
