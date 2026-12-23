//! Restore-only connector evidence. Windows device interface paths are opaque.

use super::edid::Edid;
use super::identity::{RawDisplayOutput, resource_ids_equal};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionEvidence {
    pub adapter_path: String,
    pub target_id: u32,
    pub output_technology: u32,
    pub edid_model: u32,
    pub serial: EdidSerial,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct EdidSerial {
    pub numeric: Option<u32>,
    pub text: Option<String>,
}

impl EdidSerial {
    /// Both serial fields of `edid`, without the values that are placeholders.
    pub fn from_edid(edid: &Edid) -> Self {
        Self {
            numeric: serial_number(Some(edid.numeric_serial())),
            text: serial_text(edid.text_serial().as_deref()).map(str::to_string),
        }
    }

    /// The serials of a cached EDID, if it is still the model on the live target.
    pub fn from_cached(bytes: Vec<u8>, model: u32) -> Option<Self> {
        Edid::parse(bytes)
            .filter(|edid| edid.matches_ccd_model(model))
            .map(|edid| Self::from_edid(&edid))
    }

    fn contradicts(&self, other: &Self) -> bool {
        serial_number(self.numeric)
            .zip(serial_number(other.numeric))
            .is_some_and(|(left, right)| left != right)
            || serial_text(self.text.as_deref())
                .zip(serial_text(other.text.as_deref()))
                .is_some_and(|(left, right)| left != right)
    }
}

fn serial_number(value: Option<u32>) -> Option<u32> {
    value.filter(|&n| n.to_ne_bytes() != [n as u8; 4])
}

fn serial_text(value: Option<&str>) -> Option<&str> {
    let value = value?.trim();
    let digits = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    if digits.len() == 8
        && let Ok(number) = u32::from_str_radix(digits, 16)
        && serial_number(Some(number)).is_none()
    {
        return None;
    }
    let first = value.as_bytes().first()?;
    (value.len() == 1 || !value.as_bytes().iter().all(|byte| byte == first)).then_some(value)
}

/// One active CCD path. An unavailable or unnamed path can still make a mapping ambiguous.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayTarget {
    pub resource_id: String,
    pub display_name: String,
    pub monitor_name: Option<String>,
    pub available: bool,
    pub adapter_path: String,
    pub target_id: u32,
    pub output_technology: u32,
    pub edid_model: Option<u32>,
    pub serial: EdidSerial,
}

/// Selects which active target needs the optional serial lookup.
#[derive(Clone, Copy)]
pub enum ConnectionQuery<'a> {
    Topology,
    Instance(&'a str),
    Connector(&'a ConnectionEvidence),
}

#[cfg(windows)]
impl ConnectionQuery<'_> {
    fn matches(self, resource_id: &str, adapter_path: &str, target_id: u32) -> bool {
        match self {
            Self::Topology => false,
            Self::Instance(instance) => resource_ids_equal(resource_id, instance),
            Self::Connector(evidence) => evidence.matches_connector(adapter_path, target_id),
        }
    }
}

impl ConnectionEvidence {
    fn matches_connector(&self, adapter_path: &str, target_id: u32) -> bool {
        resource_ids_equal(&self.adapter_path, adapter_path) && self.target_id == target_id
    }
}

/// Why no single live target could be paired with a monitor interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetError {
    /// No active path leads to the interface.
    Missing,
    /// The interface or its connector appears more than once.
    Ambiguous,
    /// The path is inactive or its adapter has no name.
    Unresolved,
}

/// Finds the one active target of a monitor interface, on a connector no other path uses.
pub fn target_for_instance<'a>(
    targets: &'a [DisplayTarget],
    resource_id: &str,
) -> Result<&'a DisplayTarget, TargetError> {
    let mut matches = targets
        .iter()
        .filter(|target| resource_ids_equal(&target.resource_id, resource_id));
    let target = matches.next().ok_or(TargetError::Missing)?;
    if matches.next().is_some() {
        return Err(TargetError::Ambiguous);
    }
    if !target.available || target.adapter_path.is_empty() {
        return Err(TargetError::Unresolved);
    }
    if targets
        .iter()
        .filter(|other| same_connector(target, other))
        .count()
        != 1
    {
        return Err(TargetError::Ambiguous);
    }
    Ok(target)
}

pub fn evidence_for_instance(
    targets: &[DisplayTarget],
    resource_id: &str,
) -> Option<ConnectionEvidence> {
    let target = target_for_instance(targets, resource_id).ok()?;
    Some(ConnectionEvidence {
        adapter_path: target.adapter_path.clone(),
        target_id: target.target_id,
        output_technology: target.output_technology,
        edid_model: target.edid_model?,
        serial: target.serial.clone(),
    })
}

fn same_connector(left: &DisplayTarget, right: &DisplayTarget) -> bool {
    resource_ids_equal(&left.adapter_path, &right.adapter_path) && left.target_id == right.target_id
}

#[derive(Debug, Clone)]
pub struct ConnectorCandidate {
    pub resource_id: String,
    pub display_name: String,
    pub state_flags: u32,
    serial: EdidSerial,
}

impl ConnectorCandidate {
    /// Compare two independently enumerated candidates before opening the physical handle.
    pub fn matches_at_open(&self, current: &Self) -> bool {
        resource_ids_equal(&self.resource_id, &current.resource_id)
            && self
                .display_name
                .eq_ignore_ascii_case(&current.display_name)
            && !self.serial.contradicts(&current.serial)
    }
}

pub fn find_connector_candidate<'a>(
    outputs: impl IntoIterator<Item = &'a RawDisplayOutput>,
    targets: &[DisplayTarget],
    evidence: &ConnectionEvidence,
) -> Result<ConnectorCandidate, &'static str> {
    let mut on_connector = targets
        .iter()
        .filter(|target| evidence.matches_connector(&target.adapter_path, target.target_id));
    let target = on_connector.next().ok_or("connector_missing")?;
    if on_connector.next().is_some() {
        return Err("multiple_candidates");
    }
    if !target.available || target.resource_id.is_empty() || target.display_name.is_empty() {
        return Err("connector_unavailable");
    }
    match target.edid_model {
        Some(model) if model == evidence.edid_model => {}
        Some(_) => return Err("contradictory_model"),
        None => return Err("model_unavailable"),
    }
    if target.output_technology != evidence.output_technology {
        return Err("contradictory_output_technology");
    }
    if evidence.serial.contradicts(&target.serial) {
        return Err("contradictory_serial");
    }
    if targets.iter().any(|other| {
        !std::ptr::eq(target, other)
            && (target
                .display_name
                .eq_ignore_ascii_case(&other.display_name)
                || resource_ids_equal(&target.resource_id, &other.resource_id))
    }) {
        return Err("multiple_candidates");
    }

    let mut matching = outputs.into_iter().filter(|output| {
        output
            .display_name
            .eq_ignore_ascii_case(&target.display_name)
            || output
                .devices
                .iter()
                .any(|child| resource_ids_equal(&child.device_interface_id, &target.resource_id))
    });
    let output = matching.next().ok_or("no_hmonitor")?;
    if matching.next().is_some() {
        return Err("multiple_candidates");
    }
    if !output
        .display_name
        .eq_ignore_ascii_case(&target.display_name)
    {
        return Err("connector_output_mismatch");
    }
    if output.physical_monitor_count != 1 {
        return Err("physical_count");
    }
    let mut children = output
        .devices
        .iter()
        .filter(|child| !child.device_interface_id.trim().is_empty());
    let child = children.next().ok_or("connector_child_missing")?;
    if children
        .any(|other| !resource_ids_equal(&child.device_interface_id, &other.device_interface_id))
        || !resource_ids_equal(&child.device_interface_id, &target.resource_id)
    {
        return Err("conflicting_child");
    }
    Ok(ConnectorCandidate {
        resource_id: child.device_interface_id.clone(),
        display_name: output.display_name.clone(),
        state_flags: child.state_flags,
        serial: target.serial.clone(),
    })
}

#[cfg(windows)]
pub mod win32;

#[cfg(test)]
mod tests {
    use super::super::edid::test_support::FakeEdid;
    use super::*;

    #[test]
    fn reads_both_serials_and_drops_placeholders() {
        let serial = |numeric_serial, text_serial| {
            let fake = FakeEdid {
                numeric_serial,
                text_serial,
                ..FakeEdid::default()
            };
            EdidSerial::from_edid(&Edid::parse(fake.bytes()).unwrap())
        };
        assert_eq!(
            serial(0x2345_6789, "serial-test "),
            EdidSerial {
                numeric: Some(0x2345_6789),
                text: Some("serial-test".to_string()),
            }
        );
        assert_eq!(serial(0, ""), EdidSerial::default());
        assert_eq!(serial(0x0101_0101, "0x01010101"), EdidSerial::default());
        assert_eq!(serial(0xffff_ffff, "00000000"), EdidSerial::default());
    }

    #[test]
    fn a_cached_serial_needs_a_valid_edid_of_the_live_model() {
        let fake = FakeEdid::default();
        let model = fake.ccd_model();
        assert!(EdidSerial::from_cached(fake.bytes(), model).is_some());
        assert_eq!(EdidSerial::from_cached(fake.bytes(), model + 1), None);
        let mut broken = fake.bytes();
        broken[127] ^= 1;
        assert_eq!(EdidSerial::from_cached(broken, model), None);
    }
}
