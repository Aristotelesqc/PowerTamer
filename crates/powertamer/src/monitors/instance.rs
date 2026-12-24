//! Which physical monitor is behind a device interface, and how sure that is (ADR 0011 §1).
//!
//! An identity joins the EDID fingerprint to the connection: adapter path, target ID and output
//! technology. A monitor whose mapping, transport or EDID cannot be established has no
//! [`MonitorIdentity`] at all, only the reason. Nothing that depends on an identity can then be
//! recorded or authorized for it. Neither can an identity authorize anything by itself.
//!
//! Raw serials, paths and EDID bytes stay in memory. What is stored is an [`IdentityRecord`],
//! where they are salted hashes.

use crate::monitors::connection::{
    ConnectionQuery, DisplayTarget, EdidSerial, TargetError, target_for_instance,
};
use crate::monitors::discovery::MonitorDiscovery;
use crate::monitors::edid::{Edid, SignalFamily};
use crate::monitors::identity::{DiscoverySnapshot, MonitorPresence};
use crate::monitors::salt::{InstallSalt, SaltedHash};
use std::fmt;
use std::io;

/// How the output reaches the monitor, from the output technology Windows reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    Analog,
    Dvi,
    Hdmi,
    DisplayPort,
    /// A panel built into the PC.
    Internal,
    /// Through a USB display adapter, a wireless receiver or a TV dongle.
    Indirect,
    /// No physical monitor: an indirect display driver declared a virtual target.
    Virtual,
    /// A direct link Windows names but PowerTamer does not tell apart.
    Other,
}

impl Transport {
    /// Classifies a `DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY`. `None` when Windows does not name
    /// the connector, or names one unknown to this version.
    pub fn from_output_technology(technology: u32) -> Option<Self> {
        Some(match technology {
            0..=3 | 8 => Self::Analog,
            4 => Self::Dvi,
            5 => Self::Hdmi,
            6 | 11 | 13 | 0x8000_0000 => Self::Internal,
            9 | 12 => Self::Other,
            // 18 is DisplayPort tunnelled over USB4.
            10 | 18 => Self::DisplayPort,
            14..=16 => Self::Indirect,
            17 => Self::Virtual,
            _ => return None,
        })
    }

    fn signal_family(self) -> Option<SignalFamily> {
        match self {
            Self::Analog => Some(SignalFamily::Analog),
            Self::Dvi | Self::Hdmi => Some(SignalFamily::Tmds),
            Self::DisplayPort => Some(SignalFamily::DisplayPort),
            Self::Internal | Self::Indirect | Self::Virtual | Self::Other => None,
        }
    }
}

/// Why a monitor has no usable identity. Evidence about it stays Unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unattributed {
    /// Several monitors, interfaces, outputs or connectors could be meant.
    AmbiguousMapping,
    NoActivePath,
    /// The adapter or the kind of connector is unknown.
    UnresolvedConnection,
    /// There is no physical monitor to learn about.
    VirtualOutput,
    MissingEdid,
    InvalidEdid,
    /// The cached EDID is not the model on the live target, so it may be stale.
    UnconfirmedEdid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidence {
    /// A plausible serial that no other live monitor of the model shares. It supports a match
    /// with the same unit and does not prove one.
    SerialSupported,
    /// Known by model and connection only. Evidence holds while continuity is established.
    UnitProbable,
}

/// A sign that the EDID may not describe the unit on this connector. Each one caps the
/// confidence at [`Confidence::UnitProbable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttributionSignal {
    /// Another live monitor of the model has the same serial, or a serial that cannot be read.
    SerialCollision,
    /// Another live target has exactly the same EDID.
    DuplicateEdid,
    /// The EDID was written for another kind of signal than the output sends.
    SignalMismatch,
    /// The route goes through a device that can replay or substitute an EDID.
    IndirectRoute,
}

/// One monitor on one connection, with the raw values needed to match it in memory.
#[derive(Clone, PartialEq, Eq)]
pub struct MonitorIdentity {
    resource_id: String,
    adapter_path: String,
    target_id: u32,
    output_technology: u32,
    edid: Edid,
    serial: EdidSerial,
    pub transport: Transport,
    pub confidence: Confidence,
    pub signals: Vec<AttributionSignal>,
}

/// Raw values identify one unit and one PC, so `{:?}` leaves them out.
impl fmt::Debug for MonitorIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MonitorIdentity")
            .field("transport", &self.transport)
            .field("confidence", &self.confidence)
            .field("signals", &self.signals)
            .finish_non_exhaustive()
    }
}

/// A monitor of the topology snapshot, with its identity or the reason it has none.
#[derive(Clone, PartialEq, Eq)]
pub struct ObservedMonitor {
    pub resource_id: String,
    pub identity: Result<MonitorIdentity, Unattributed>,
}

/// Reads the identity of every monitor from Windows. No DDC/CI traffic. Same threading rule as
/// [`MonitorDiscovery::connection_targets`].
pub fn observe(discovery: &dyn MonitorDiscovery) -> Result<Vec<ObservedMonitor>, u32> {
    let snapshot = discovery.enumerate()?;
    let targets = discovery.connection_targets(ConnectionQuery::Topology)?;
    Ok(attribute(&snapshot, &targets, |resource_id| {
        discovery.cached_edid(resource_id)
    }))
}

/// A live target with the EDID Windows cached for it.
struct Candidate<'a> {
    target: &'a DisplayTarget,
    edid: Result<Edid, Unattributed>,
}

impl Candidate<'_> {
    /// The EDID, if it is the model Windows reports on the target now.
    fn confirmed_edid(&self) -> Result<&Edid, Unattributed> {
        let edid = self.edid.as_ref().map_err(|reason| *reason)?;
        match self.target.edid_model {
            Some(model) if edid.matches_ccd_model(model) => Ok(edid),
            _ => Err(Unattributed::UnconfirmedEdid),
        }
    }
}

fn attribute(
    snapshot: &DiscoverySnapshot,
    targets: &[DisplayTarget],
    read_edid: impl Fn(&str) -> Option<Vec<u8>>,
) -> Vec<ObservedMonitor> {
    let live: Vec<_> = targets
        .iter()
        .filter(|target| target.available)
        .map(|target| Candidate {
            target,
            edid: read_edid(&target.resource_id)
                .ok_or(Unattributed::MissingEdid)
                .and_then(|bytes| Edid::parse(bytes).ok_or(Unattributed::InvalidEdid)),
        })
        .collect();
    let ambiguous = snapshot
        .ambiguous
        .iter()
        .flat_map(|display| &display.interface_ids);
    snapshot
        .monitors
        .iter()
        .map(|monitor| &monitor.resource_id)
        .chain(ambiguous)
        .map(|resource_id| ObservedMonitor {
            resource_id: resource_id.clone(),
            identity: identify(resource_id, snapshot, targets, &live),
        })
        .collect()
}

fn identify(
    resource_id: &str,
    snapshot: &DiscoverySnapshot,
    targets: &[DisplayTarget],
    live: &[Candidate<'_>],
) -> Result<MonitorIdentity, Unattributed> {
    let MonitorPresence::Present(monitor) = snapshot.find_monitor(resource_id) else {
        return Err(Unattributed::AmbiguousMapping);
    };
    let target = target_for_instance(targets, resource_id).map_err(|error| match error {
        TargetError::Missing => Unattributed::NoActivePath,
        TargetError::Ambiguous => Unattributed::AmbiguousMapping,
        TargetError::Unresolved => Unattributed::UnresolvedConnection,
    })?;
    // The desktop output found by enumeration must be the target's own, and only its own.
    let on_output = |other: &DisplayTarget| {
        other
            .display_name
            .eq_ignore_ascii_case(&monitor.display_name)
    };
    if !on_output(target) || targets.iter().filter(|other| on_output(other)).count() != 1 {
        return Err(Unattributed::AmbiguousMapping);
    }
    let transport = Transport::from_output_technology(target.output_technology)
        .ok_or(Unattributed::UnresolvedConnection)?;
    if transport == Transport::Virtual {
        return Err(Unattributed::VirtualOutput);
    }
    let edid = live
        .iter()
        .find(|candidate| std::ptr::eq(candidate.target, target))
        .ok_or(Unattributed::UnresolvedConnection)?
        .confirmed_edid()?;
    let serial = plausible_serial(edid);
    let has_serial = serial != EdidSerial::default();

    let mut signals = Vec::new();
    let mut others = live
        .iter()
        .filter(|candidate| !std::ptr::eq(candidate.target, target));
    if has_serial && others.clone().any(|other| may_share_serial(edid, other)) {
        signals.push(AttributionSignal::SerialCollision);
    }
    if others.any(|other| other.edid.as_ref() == Ok(edid)) {
        signals.push(AttributionSignal::DuplicateEdid);
    }
    if edid
        .signal_family()
        .zip(transport.signal_family())
        .is_some_and(|(written_for, sent)| written_for != sent)
    {
        signals.push(AttributionSignal::SignalMismatch);
    }
    if transport == Transport::Indirect {
        signals.push(AttributionSignal::IndirectRoute);
    }

    Ok(MonitorIdentity {
        resource_id: monitor.resource_id,
        adapter_path: target.adapter_path.clone(),
        target_id: target.target_id,
        output_technology: target.output_technology,
        edid: edid.clone(),
        serial,
        transport,
        confidence: if has_serial && signals.is_empty() {
            Confidence::SerialSupported
        } else {
            Confidence::UnitProbable
        },
        signals,
    })
}

/// Numeric serials seen on many units: 1 from several brands, "ET" from BenQ and 0x01000E00 from
/// Samsung.
const SHARED_NUMERIC_SERIALS: [u32; 3] = [1, 0x5445, 0x0100_0e00];

/// The serials that can support a unit match. This is a heuristic and stricter than the screening
/// of connector recovery, which only vetoes on a difference: here a serial adds confidence, so a
/// value that many units share, or a text such as `0`, is screened out too.
fn plausible_serial(edid: &Edid) -> EdidSerial {
    let mut serial = EdidSerial::from_edid(edid);
    serial.numeric = serial
        .numeric
        .filter(|number| !SHARED_NUMERIC_SERIALS.contains(number));
    serial.text = serial.text.filter(|text| {
        let mut letters = text.bytes().filter(u8::is_ascii_alphanumeric);
        letters
            .next()
            .is_some_and(|first| letters.any(|letter| letter != first))
    });
    serial
}

/// Whether `other` is the same model with one of the serials of `edid`, or with serials that
/// cannot be read and so cannot be told apart.
fn may_share_serial(edid: &Edid, other: &Candidate<'_>) -> bool {
    let same_model = match other.target.edid_model {
        Some(model) => edid.matches_ccd_model(model),
        // Windows does not name the live model: go by the cached one.
        None => other.edid.as_ref().is_ok_and(|cached| {
            cached.manufacturer() == edid.manufacturer() && cached.product() == edid.product()
        }),
    };
    if !same_model {
        return false;
    }
    let Ok(other) = other.confirmed_edid() else {
        return true;
    };
    let (mine, theirs) = (plausible_serial(edid), plausible_serial(other));
    (mine.numeric.is_some() && mine.numeric == theirs.numeric)
        || (mine.text.is_some() && mine.text == theirs.text)
}

/// What is stored about an identity: serials, paths and the EDID only as salted hashes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityRecord {
    /// Device interface, for lookups. Consent and ownership keep their own exact-interface check,
    /// so [`IdentityRecord::change_to`] does not look at it.
    pub instance: SaltedHash,
    /// Adapter device path and target ID.
    pub connection: SaltedHash,
    /// `DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY`, as Windows reports it.
    pub output_technology: u32,
    pub manufacturer: [u8; 2],
    pub product: u16,
    pub manufacture_week: u8,
    pub manufacture_year: u16,
    /// Absent when the monitor gives none or a placeholder.
    pub numeric_serial: Option<SaltedHash>,
    pub text_serial: Option<SaltedHash>,
    /// The full EDID, extension blocks included.
    pub edid: SaltedHash,
    pub confidence: Confidence,
}

/// What differs between a stored identity and the one observed now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityChange {
    /// Nothing visible changed. This does not prove that the same unit returned.
    None,
    /// Same fingerprint and connection, other EDID content: learned results start over.
    FullEdid,
    /// Another port, adapter or transport: a learned result does not apply there.
    Connection {
        /// Whether a serial supports that the same unit moved, so that its history may be kept.
        same_unit_supported: bool,
    },
    /// Another monitor on the same connection.
    Replaced,
}

impl MonitorIdentity {
    pub fn record(&self, salt: &InstallSalt) -> io::Result<IdentityRecord> {
        // Windows device paths compare without case.
        let instance = self.resource_id.to_ascii_uppercase();
        let adapter = self.adapter_path.to_ascii_uppercase();
        let numeric_serial = self
            .serial
            .numeric
            .map(|serial| salt.hash("numeric_serial", &[&serial.to_le_bytes()]))
            .transpose()?;
        let text_serial = self
            .serial
            .text
            .as_deref()
            .map(|serial| salt.hash("text_serial", &[serial.as_bytes()]))
            .transpose()?;
        Ok(IdentityRecord {
            instance: salt.hash("instance", &[instance.as_bytes()])?,
            connection: salt.hash(
                "connection",
                &[adapter.as_bytes(), &self.target_id.to_le_bytes()],
            )?,
            output_technology: self.output_technology,
            manufacturer: self.edid.manufacturer(),
            product: self.edid.product(),
            manufacture_week: self.edid.manufacture_week(),
            manufacture_year: self.edid.manufacture_year(),
            numeric_serial,
            text_serial,
            edid: salt.hash("edid", &[self.edid.as_bytes()])?,
            confidence: self.confidence,
        })
    }
}

impl IdentityRecord {
    /// Compares this stored record with the identity `now`.
    pub fn change_to(&self, now: &Self) -> IdentityChange {
        let same_fingerprint = self.fingerprint_agrees(now);
        if self.connection != now.connection || self.output_technology != now.output_technology {
            let supported = |record: &Self| record.confidence == Confidence::SerialSupported;
            return IdentityChange::Connection {
                same_unit_supported: same_fingerprint
                    && self.shares_a_serial(now)
                    && supported(self)
                    && supported(now),
            };
        }
        if !same_fingerprint {
            IdentityChange::Replaced
        } else if self.edid != now.edid {
            IdentityChange::FullEdid
        } else {
            IdentityChange::None
        }
    }

    /// No field of the fingerprint contradicts the other. A missing serial is neutral.
    fn fingerprint_agrees(&self, other: &Self) -> bool {
        let agree = |left: Option<SaltedHash>, right: Option<SaltedHash>| {
            left.zip(right).is_none_or(|(left, right)| left == right)
        };
        self.manufacturer == other.manufacturer
            && self.product == other.product
            && self.manufacture_week == other.manufacture_week
            && self.manufacture_year == other.manufacture_year
            && agree(self.numeric_serial, other.numeric_serial)
            && agree(self.text_serial, other.text_serial)
    }

    fn shares_a_serial(&self, other: &Self) -> bool {
        (self.numeric_serial.is_some() && self.numeric_serial == other.numeric_serial)
            || (self.text_serial.is_some() && self.text_serial == other.text_serial)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitors::discovery::test_support::FakeDiscovery;
    use crate::monitors::edid::test_support::{FakeEdid, HDMI_OUI, seal};
    use crate::monitors::identity::{RawDisplayOutput, RawMonitorDevice};

    const DISPLAYPORT: u32 = 10;
    const HDMI: u32 = 5;

    /// One monitor on its own output, port and interface, numbered by `port`.
    struct Attached {
        port: u32,
        technology: u32,
        ccd_model: Option<u32>,
        edid: Option<Vec<u8>>,
    }

    fn attached(port: u32, edid: &FakeEdid) -> Attached {
        Attached {
            port,
            technology: DISPLAYPORT,
            ccd_model: Some(edid.ccd_model()),
            edid: Some(edid.bytes()),
        }
    }

    fn interface(port: u32) -> String {
        format!(r"\\?\DISPLAY#ABC1234#5&00000001&0&UID000{port}#{{test}}")
    }

    fn target(monitor: &Attached) -> DisplayTarget {
        DisplayTarget {
            resource_id: interface(monitor.port),
            display_name: format!(r"\\.\DISPLAY{}", monitor.port),
            monitor_name: None,
            available: true,
            adapter_path: r"test\adapter".to_string(),
            target_id: monitor.port,
            output_technology: monitor.technology,
            edid_model: monitor.ccd_model,
            serial: EdidSerial::default(),
        }
    }

    fn discovery(monitors: &[Attached]) -> (FakeDiscovery, Vec<DisplayTarget>) {
        let fake = FakeDiscovery::new(DiscoverySnapshot::default());
        fake.set_outputs(
            monitors
                .iter()
                .map(|monitor| RawDisplayOutput {
                    display_name: format!(r"\\.\DISPLAY{}", monitor.port),
                    physical_monitor_count: 1,
                    devices: vec![RawMonitorDevice {
                        device_interface_id: interface(monitor.port),
                        state_flags: 1,
                    }],
                })
                .collect(),
        );
        let targets: Vec<_> = monitors.iter().map(target).collect();
        fake.set_connection_targets(targets.clone());
        fake.set_edids(
            monitors
                .iter()
                .filter_map(|monitor| Some((interface(monitor.port), monitor.edid.clone()?)))
                .collect(),
        );
        (fake, targets)
    }

    fn identities(monitors: &[Attached]) -> Vec<Result<MonitorIdentity, Unattributed>> {
        observe(&discovery(monitors).0)
            .unwrap()
            .into_iter()
            .map(|monitor| monitor.identity)
            .collect()
    }

    fn identity(monitor: Attached) -> MonitorIdentity {
        identities(&[monitor]).remove(0).expect("identity")
    }

    fn reason(monitor: Attached) -> Unattributed {
        identities(&[monitor]).remove(0).expect_err("no identity")
    }

    fn salt() -> InstallSalt {
        InstallSalt::for_tests([9; 32])
    }

    fn change(from: Attached, to: Attached) -> IdentityChange {
        let record = |monitor| identity(monitor).record(&salt()).unwrap();
        record(from).change_to(&record(to))
    }

    #[test]
    fn two_identical_models_with_different_serials_are_two_supported_units() {
        let a = FakeEdid::default();
        let b = FakeEdid {
            numeric_serial: 0x2345_678a,
            text_serial: "unit-b",
            ..a.clone()
        };
        let both = identities(&[attached(1, &a), attached(2, &b)]);
        assert_eq!(both.len(), 2);
        for identity in &both {
            let identity = identity.as_ref().unwrap();
            assert_eq!(identity.confidence, Confidence::SerialSupported);
            assert_eq!(identity.signals, []);
            assert_eq!(identity.transport, Transport::DisplayPort);
        }
        // The second unit on the first one's port is a replacement, not the same monitor.
        assert_eq!(
            change(attached(1, &a), attached(1, &b)),
            IdentityChange::Replaced
        );
    }

    #[test]
    fn placeholder_serials_leave_the_unit_only_probable() {
        for (numeric_serial, text_serial) in [
            (0, ""),
            (0x0101_0101, ""),
            (0xffff_ffff, "0x01010101"),
            (0, "0"),
            (0, "0000-0000"),
            (1, ""),
            (0x5445, ""),
            (0x0100_0e00, ""),
        ] {
            let edid = FakeEdid {
                numeric_serial,
                text_serial,
                ..FakeEdid::default()
            };
            let identity = identity(attached(1, &edid));
            assert_eq!(identity.confidence, Confidence::UnitProbable);
            assert_eq!(identity.signals, []);
        }
        // One plausible field is enough.
        let text_only = FakeEdid {
            numeric_serial: 0x0101_0101,
            ..FakeEdid::default()
        };
        assert_eq!(
            identity(attached(1, &text_only)).confidence,
            Confidence::SerialSupported
        );
    }

    #[test]
    fn a_serial_shared_by_two_live_monitors_supports_neither() {
        let a = FakeEdid::default();
        // Either field is enough for a collision, even when the other one differs.
        for b in [
            FakeEdid {
                text_serial: "unit-b",
                ..a.clone()
            },
            FakeEdid {
                numeric_serial: 0x2345_678a,
                ..a.clone()
            },
        ] {
            for identity in identities(&[attached(1, &a), attached(2, &b)]) {
                let identity = identity.unwrap();
                assert_eq!(identity.confidence, Confidence::UnitProbable);
                assert_eq!(identity.signals, [AttributionSignal::SerialCollision]);
            }
        }
        // Another model may use the same serial.
        let other_model = FakeEdid {
            product: 0x5679,
            ..a.clone()
        };
        for identity in identities(&[attached(1, &a), attached(2, &other_model)]) {
            assert_eq!(identity.unwrap().confidence, Confidence::SerialSupported);
        }
    }

    #[test]
    fn a_twin_whose_serial_cannot_be_read_counts_as_a_collision() {
        let edid = FakeEdid::default();
        let unreadable = Attached {
            edid: None,
            ..attached(2, &edid)
        };
        let both = identities(&[attached(1, &edid), unreadable]);
        let first = both[0].as_ref().unwrap();
        assert_eq!(first.confidence, Confidence::UnitProbable);
        assert_eq!(first.signals, [AttributionSignal::SerialCollision]);
        assert_eq!(both[1], Err(Unattributed::MissingEdid));

        // Windows names no live model for the twin, and its cached EDID is not the same bytes.
        let unnamed = Attached {
            ccd_model: None,
            ..attached(
                2,
                &FakeEdid {
                    extension: Some(1),
                    ..edid.clone()
                },
            )
        };
        let first = identities(&[attached(1, &edid), unnamed])
            .remove(0)
            .unwrap();
        assert_eq!(first.signals, [AttributionSignal::SerialCollision]);
    }

    #[test]
    fn the_same_edid_on_two_live_targets_is_uncertain_even_without_a_serial() {
        let edid = FakeEdid {
            numeric_serial: 0,
            text_serial: "",
            ..FakeEdid::default()
        };
        for identity in identities(&[attached(1, &edid), attached(2, &edid)]) {
            let identity = identity.unwrap();
            assert_eq!(identity.confidence, Confidence::UnitProbable);
            assert_eq!(identity.signals, [AttributionSignal::DuplicateEdid]);
        }
    }

    #[test]
    fn an_adapter_between_two_kinds_of_signal_caps_the_confidence() {
        let with_input = |technology, video_input| {
            let edid = FakeEdid {
                video_input,
                ..FakeEdid::default()
            };
            identity(Attached {
                technology,
                ..attached(1, &edid)
            })
        };
        // An EDID written for DisplayPort on an HDMI output, and the reverse.
        for (technology, video_input) in [(HDMI, 0xa5), (DISPLAYPORT, 0xa2), (HDMI, 0x00)] {
            let identity = with_input(technology, video_input);
            assert_eq!(identity.signals, [AttributionSignal::SignalMismatch]);
            assert_eq!(identity.confidence, Confidence::UnitProbable);
        }
        for (technology, video_input) in [(HDMI, 0xa1), (DISPLAYPORT, 0xa5), (HDMI, 0x80), (6, 0)] {
            assert_eq!(with_input(technology, video_input).signals, []);
        }
    }

    #[test]
    fn an_hdmi_input_behind_a_displayport_output_is_a_mismatch() {
        let edid = FakeEdid::default();
        let on = |technology| {
            identity(Attached {
                technology,
                edid: Some(edid.hdmi_bytes(HDMI_OUI)),
                ..attached(1, &edid)
            })
        };
        assert_eq!(on(DISPLAYPORT).signals, [AttributionSignal::SignalMismatch]);
        assert_eq!(on(DISPLAYPORT).confidence, Confidence::UnitProbable);
        assert_eq!(on(HDMI).confidence, Confidence::SerialSupported);
    }

    #[test]
    fn a_usb_or_wireless_route_caps_the_confidence() {
        for technology in [14, 15, 16] {
            let identity = identity(Attached {
                technology,
                ..attached(1, &FakeEdid::default())
            });
            assert_eq!(identity.transport, Transport::Indirect);
            assert_eq!(identity.signals, [AttributionSignal::IndirectRoute]);
            assert_eq!(identity.confidence, Confidence::UnitProbable);
        }
    }

    #[test]
    fn output_technologies_map_to_transports() {
        for (technology, transport) in [
            (0, Some(Transport::Analog)),
            (4, Some(Transport::Dvi)),
            (5, Some(Transport::Hdmi)),
            (6, Some(Transport::Internal)),
            (9, Some(Transport::Other)),
            (10, Some(Transport::DisplayPort)),
            (11, Some(Transport::Internal)),
            (13, Some(Transport::Internal)),
            (16, Some(Transport::Indirect)),
            (17, Some(Transport::Virtual)),
            (18, Some(Transport::DisplayPort)),
            (0x8000_0000, Some(Transport::Internal)),
            (7, None),
            (19, None),
            (u32::MAX, None),
        ] {
            assert_eq!(
                Transport::from_output_technology(technology),
                transport,
                "{technology}"
            );
        }
    }

    #[test]
    fn a_missing_invalid_or_stale_edid_gives_no_identity() {
        let edid = FakeEdid::default();
        assert_eq!(
            reason(Attached {
                edid: None,
                ..attached(1, &edid)
            }),
            Unattributed::MissingEdid
        );
        let mut broken = edid.bytes();
        broken[127] ^= 1;
        assert_eq!(
            reason(Attached {
                edid: Some(broken),
                ..attached(1, &edid)
            }),
            Unattributed::InvalidEdid
        );
        // Windows reports another model on the live target, or none at all.
        for ccd_model in [Some(edid.ccd_model() + 1), None] {
            assert_eq!(
                reason(Attached {
                    ccd_model,
                    ..attached(1, &edid)
                }),
                Unattributed::UnconfirmedEdid
            );
        }
    }

    #[test]
    fn an_unknown_or_virtual_output_gives_no_identity() {
        let with_technology = |technology| Attached {
            technology,
            ..attached(1, &FakeEdid::default())
        };
        assert_eq!(
            reason(with_technology(u32::MAX)),
            Unattributed::UnresolvedConnection
        );
        assert_eq!(reason(with_technology(17)), Unattributed::VirtualOutput);
    }

    #[test]
    fn an_ambiguous_mapping_gives_no_identity() {
        let edid = FakeEdid::default();
        let after = |edit: &dyn Fn(&mut Vec<DisplayTarget>)| {
            let (fake, mut targets) = discovery(&[attached(1, &edid)]);
            edit(&mut targets);
            fake.set_connection_targets(targets);
            observe(&fake).unwrap().remove(0).identity.unwrap_err()
        };
        let ambiguous = Unattributed::AmbiguousMapping;
        // The interface on two targets.
        let twice = |targets: &mut Vec<DisplayTarget>| {
            let mut second = targets[0].clone();
            second.target_id = 2;
            targets.push(second);
        };
        assert_eq!(after(&twice), ambiguous);
        // Another interface on the same connector.
        let same_connector = |targets: &mut Vec<DisplayTarget>| {
            let mut second = targets[0].clone();
            second.resource_id = interface(2);
            second.display_name = r"\\.\DISPLAY2".to_string();
            targets.push(second);
        };
        assert_eq!(after(&same_connector), ambiguous);
        // Another target showing the same desktop output.
        let same_output = |targets: &mut Vec<DisplayTarget>| {
            let mut second = targets[0].clone();
            second.resource_id = interface(2);
            second.target_id = 2;
            targets.push(second);
        };
        assert_eq!(after(&same_output), ambiguous);
        // Two sources that disagree on the output of the interface.
        let other_output = |targets: &mut Vec<DisplayTarget>| {
            targets[0].display_name = r"\\.\DISPLAY7".to_string();
        };
        assert_eq!(after(&other_output), ambiguous);

        assert_eq!(
            after(&|targets| targets.clear()),
            Unattributed::NoActivePath
        );
        assert_eq!(
            after(&|targets| targets[0].adapter_path.clear()),
            Unattributed::UnresolvedConnection
        );
        assert_eq!(
            after(&|targets| targets[0].available = false),
            Unattributed::UnresolvedConnection
        );
    }

    #[test]
    fn cloned_outputs_are_reported_as_ambiguous() {
        let edid = FakeEdid::default();
        let (fake, _) = discovery(&[attached(1, &edid), attached(2, &edid)]);
        fake.set_outputs(vec![RawDisplayOutput {
            display_name: r"\\.\DISPLAY1".to_string(),
            physical_monitor_count: 2,
            devices: [1, 2]
                .map(|port| RawMonitorDevice {
                    device_interface_id: interface(port),
                    state_flags: 1,
                })
                .to_vec(),
        }]);
        let observed = observe(&fake).unwrap();
        assert_eq!(observed.len(), 2);
        for (monitor, port) in observed.iter().zip([1, 2]) {
            assert_eq!(monitor.resource_id, interface(port));
            assert_eq!(monitor.identity, Err(Unattributed::AmbiguousMapping));
        }
    }

    #[test]
    fn an_enumeration_failure_is_an_error_and_not_an_empty_topology() {
        let (fake, _) = discovery(&[]);
        fake.set_enumerate_error(Some(5));
        assert_eq!(observe(&fake).err(), Some(5));
    }

    #[test]
    fn an_unchanged_monitor_shows_no_change() {
        let edid = FakeEdid {
            extension: Some(1),
            ..FakeEdid::default()
        };
        assert_eq!(
            change(attached(1, &edid), attached(1, &edid)),
            IdentityChange::None
        );
    }

    #[test]
    fn device_paths_match_in_any_ascii_case() {
        let edid = FakeEdid::default();
        let (fake, mut targets) = discovery(&[attached(1, &edid)]);
        let record = |fake: &FakeDiscovery| {
            let identity = observe(fake).unwrap().remove(0).identity.unwrap();
            identity.record(&salt()).unwrap()
        };
        let before = record(&fake);
        targets[0].adapter_path = targets[0].adapter_path.to_ascii_uppercase();
        fake.set_connection_targets(targets);
        assert_eq!(record(&fake), before);
    }

    #[test]
    fn a_change_in_an_extension_block_is_a_full_edid_change() {
        let with_extension = |extension| FakeEdid {
            extension,
            ..FakeEdid::default()
        };
        assert_eq!(
            change(
                attached(1, &with_extension(Some(1))),
                attached(1, &with_extension(Some(2)))
            ),
            IdentityChange::FullEdid
        );
        // The same base fields with a changed descriptor, as after a firmware update.
        let mut updated = FakeEdid::default().bytes();
        updated[21] = 60;
        seal(&mut updated);
        assert_eq!(
            change(
                attached(1, &FakeEdid::default()),
                Attached {
                    edid: Some(updated),
                    ..attached(1, &FakeEdid::default())
                }
            ),
            IdentityChange::FullEdid
        );
    }

    #[test]
    fn another_model_or_manufacture_date_on_the_port_is_a_replacement() {
        let edid = FakeEdid::default();
        for other in [
            FakeEdid {
                product: 0x5679,
                ..edid.clone()
            },
            FakeEdid {
                manufacturer: [0x12, 0x35],
                ..edid.clone()
            },
            FakeEdid {
                week: 13,
                ..edid.clone()
            },
            FakeEdid {
                year: 35,
                ..edid.clone()
            },
        ] {
            assert_eq!(
                change(attached(1, &edid), attached(1, &other)),
                IdentityChange::Replaced
            );
        }
    }

    #[test]
    fn a_new_port_or_transport_is_a_connection_change() {
        let edid = FakeEdid::default();
        let moved = |to| change(attached(1, &edid), to);
        let supported = IdentityChange::Connection {
            same_unit_supported: true,
        };
        let unsupported = IdentityChange::Connection {
            same_unit_supported: false,
        };
        assert_eq!(moved(attached(2, &edid)), supported);
        assert_eq!(
            moved(Attached {
                technology: HDMI,
                ..attached(1, &edid)
            }),
            supported
        );
        // Another input often has its own EDID, with the same serial.
        let hdmi_input = FakeEdid {
            extension: Some(3),
            ..edid.clone()
        };
        assert_eq!(moved(attached(2, &hdmi_input)), supported);

        // Another unit, and a unit that no serial tells apart from its twins.
        let other_unit = FakeEdid {
            numeric_serial: 0x2345_678a,
            text_serial: "unit-b",
            ..edid.clone()
        };
        assert_eq!(moved(attached(2, &other_unit)), unsupported);
        let anonymous = FakeEdid {
            numeric_serial: 0,
            text_serial: "",
            ..edid.clone()
        };
        assert_eq!(
            change(attached(1, &anonymous), attached(2, &anonymous)),
            unsupported
        );
        // A serial on a route that can substitute the EDID supports nothing.
        assert_eq!(
            moved(Attached {
                technology: 16,
                ..attached(2, &edid)
            }),
            unsupported
        );
    }

    #[test]
    fn swapped_outputs_are_ambiguous() {
        let edid = FakeEdid::default();
        let (fake, mut targets) = discovery(&[attached(1, &edid), attached(2, &edid)]);
        targets[0].display_name = r"\\.\DISPLAY2".to_string();
        targets[1].display_name = r"\\.\DISPLAY1".to_string();
        fake.set_connection_targets(targets);
        for monitor in observe(&fake).unwrap() {
            assert_eq!(monitor.identity, Err(Unattributed::AmbiguousMapping));
        }
    }

    #[test]
    fn twins_with_one_shared_placeholder_are_told_apart_by_the_other_serial() {
        for (numeric, text) in [
            ([0, 0], ["unit-a", "unit-b"]),
            ([0x5445, 0x5445], ["unit-a", "unit-b"]),
            ([0x2345_6789, 0x2345_678a], ["", ""]),
        ] {
            let pair = [0, 1].map(|index| {
                let edid = FakeEdid {
                    numeric_serial: numeric[index],
                    text_serial: text[index],
                    ..FakeEdid::default()
                };
                attached(index as u32 + 1, &edid)
            });
            for identity in identities(&pair) {
                assert_eq!(identity.unwrap().confidence, Confidence::SerialSupported);
            }
        }
    }

    #[test]
    fn the_same_target_id_on_another_adapter_is_another_connection() {
        let (fake, mut targets) = discovery(&[attached(1, &FakeEdid::default())]);
        let record = |fake: &FakeDiscovery| {
            let identity = observe(fake).unwrap().remove(0).identity.unwrap();
            identity.record(&salt()).unwrap()
        };
        let before = record(&fake);
        targets[0].adapter_path = r"test\other".to_string();
        fake.set_connection_targets(targets);
        assert_eq!(
            before.change_to(&record(&fake)),
            IdentityChange::Connection {
                same_unit_supported: true
            }
        );
    }

    #[test]
    fn each_serial_field_counts_alone_and_a_missing_one_is_neutral() {
        let edid = |(numeric_serial, text_serial)| FakeEdid {
            numeric_serial,
            text_serial,
            ..FakeEdid::default()
        };
        let on = |port, from, to| change(attached(1, &edid(from)), attached(port, &edid(to)));
        let (one, two) = (0x2345_6789, 0x2345_678a);
        for (to, expected) in [
            ((two, "unit-a"), IdentityChange::Replaced),
            ((one, "unit-b"), IdentityChange::Replaced),
            ((0, "unit-a"), IdentityChange::FullEdid),
            ((one, ""), IdentityChange::FullEdid),
        ] {
            assert_eq!(on(1, (one, "unit-a"), to), expected);
        }
        for (from, to, same_unit_supported) in [
            ((one, "unit-a"), (one, ""), true),
            ((one, "unit-a"), (0, "unit-a"), true),
            ((one, "unit-a"), (two, "unit-a"), false),
            ((one, "unit-a"), (one, "unit-b"), false),
            ((one, ""), (0, "unit-a"), false),
        ] {
            assert_eq!(
                on(2, from, to),
                IdentityChange::Connection {
                    same_unit_supported
                }
            );
        }
    }

    #[test]
    fn a_unit_stored_as_only_probable_is_not_supported_after_a_move() {
        let edid = FakeEdid::default();
        let through_usb = Attached {
            technology: 16,
            ..attached(1, &edid)
        };
        assert_eq!(
            change(through_usb, attached(2, &edid)),
            IdentityChange::Connection {
                same_unit_supported: false
            }
        );
    }

    #[test]
    fn records_and_debug_output_hold_no_raw_value() {
        let identity = identity(attached(1, &FakeEdid::default()));
        let record = identity.record(&salt()).unwrap();
        let other_install = InstallSalt::for_tests([8; 32]);
        assert_ne!(identity.record(&other_install).unwrap(), record);
        let text = format!("{identity:?} {record:?}").to_lowercase();
        for raw in [
            "unit-a",
            "display#",
            "uid0001",
            "adapter",
            "591751049",
            "[0, 255",
        ] {
            assert!(!text.contains(raw), "{raw} in {text}");
        }
        assert!(text.contains("serialsupported"));
    }

    /// The runner may have no display; this only shows that the Windows calls are safe to make.
    #[cfg(windows)]
    #[test]
    fn reading_the_live_topology_never_fails_unexpectedly() {
        use crate::monitors::discovery::win32::Win32Discovery;
        if let Ok(observed) = observe(&Win32Discovery) {
            assert!(
                observed
                    .iter()
                    .all(|monitor| !monitor.resource_id.is_empty())
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn transports_use_the_windows_values() {
        use windows_sys::Win32::Devices::Display as ccd;
        for (value, transport) in [
            (
                ccd::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HD15,
                Some(Transport::Analog),
            ),
            (
                ccd::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DVI,
                Some(Transport::Dvi),
            ),
            (
                ccd::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI,
                Some(Transport::Hdmi),
            ),
            (
                ccd::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS,
                Some(Transport::Internal),
            ),
            (
                ccd::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EXTERNAL,
                Some(Transport::DisplayPort),
            ),
            (
                ccd::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_USB_TUNNEL,
                Some(Transport::DisplayPort),
            ),
            (
                ccd::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
                Some(Transport::Internal),
            ),
            (
                ccd::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED,
                Some(Transport::Internal),
            ),
            (
                ccd::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
                Some(Transport::Internal),
            ),
            (
                ccd::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_SDTVDONGLE,
                Some(Transport::Indirect),
            ),
            (
                ccd::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_MIRACAST,
                Some(Transport::Indirect),
            ),
            (
                ccd::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_WIRED,
                Some(Transport::Indirect),
            ),
            (
                ccd::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_VIRTUAL,
                Some(Transport::Virtual),
            ),
            (ccd::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_OTHER, None),
        ] {
            assert_eq!(Transport::from_output_technology(value as u32), transport);
        }
    }
}
