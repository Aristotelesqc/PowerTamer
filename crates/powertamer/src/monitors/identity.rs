//! Monitor instance identity parsing and clone/ambiguity classification.

use super::facts::MonitorFacts;

/// Presence classification for a target `resource_id` in the latest topology snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MonitorPresence {
    Present(DiscoveredMonitor),
    Ambiguous,
    Missing,
}

/// Raw display output collected from `EnumDisplayMonitors` + `EnumDisplayDevicesW`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawDisplayOutput {
    pub display_name: String,
    pub physical_monitor_count: u32,
    pub devices: Vec<RawMonitorDevice>,
}

/// Raw monitor device entry returned by `EnumDisplayDevicesW(..., EDD_GET_DEVICE_INTERFACE_NAME)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMonitorDevice {
    pub device_interface_id: String,
    pub state_flags: u32,
}

/// An unambiguously identified physical monitor ready for DDC/CI inspection or control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredMonitor {
    pub display_name: String,
    pub resource_id: String,
    pub edid_model_id: Option<String>,
    pub state_flags: u32,
    pub physical_monitor_count: u32,
}

/// Display-only facts about a discovered monitor. Never used for identity or control.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MonitorDetails {
    /// Friendly name from the EDID, as Windows Settings shows it.
    pub monitor_name: Option<String>,
    /// Name of the display adapter driving the output.
    pub adapter_name: Option<String>,
    /// Current desktop mode of the output.
    pub desktop_mode: Option<DisplayMode>,
    /// What Windows knows about the monitor (ADR 0031 §2). `None` until they are read.
    pub facts: Option<MonitorFacts>,
}

impl MonitorDetails {
    /// Visible image size in millimetres, in the panel's native orientation.
    pub fn physical_size_mm(&self) -> Option<PhysicalSize> {
        Some(self.facts.as_ref()?.physical_size.as_ref()?.value)
    }
}

/// Image size of a monitor in millimetres.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalSize {
    pub width: u32,
    pub height: u32,
}

/// Desktop position, resolution and refresh rate of a display output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayMode {
    /// Top-left corner in virtual-desktop pixels; the primary display is at (0, 0).
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// `None` when Windows reports the hardware default instead of a rate.
    pub refresh_hz: Option<u32>,
    /// Degrees the monitor is turned clockwise from its native orientation: 0, 90, 180 or 270.
    /// Windows turns the image by the same angle counter-clockwise to keep it upright.
    pub rotation: u16,
}

/// A display output or resource whose physical-to-interface mapping cannot be proven 1:1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmbiguousDisplay {
    pub display_name: String,
    pub physical_monitor_count: u32,
    pub interface_ids: Vec<String>,
    pub reason: &'static str,
}

/// Runtime monitor topology snapshot separating unambiguous resources from ambiguous ones.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscoverySnapshot {
    pub monitors: Vec<DiscoveredMonitor>,
    pub ambiguous: Vec<AmbiguousDisplay>,
}

impl DiscoverySnapshot {
    /// Classifies raw Win32 outputs into unambiguous monitors and ambiguous displays.
    ///
    /// Never falls back to `pm[0]` or display indices when multiple physical monitors share an
    /// `HMONITOR` (clone mode) or when duplicate `resource_id`s appear.
    pub fn from_raw_outputs(outputs: Vec<RawDisplayOutput>) -> Self {
        let mut candidates = Vec::new();
        let mut ambiguous = Vec::new();

        for output in outputs {
            if output.physical_monitor_count == 0 {
                continue;
            }
            let non_empty: Vec<RawMonitorDevice> = output
                .devices
                .into_iter()
                .filter(|d| !d.device_interface_id.trim().is_empty())
                .collect();

            if output.physical_monitor_count > 1 || non_empty.len() > 1 {
                ambiguous.push(AmbiguousDisplay {
                    display_name: output.display_name,
                    physical_monitor_count: output.physical_monitor_count,
                    interface_ids: non_empty
                        .into_iter()
                        .map(|d| d.device_interface_id)
                        .collect(),
                    reason: "clone_or_multi_monitor",
                });
                continue;
            }

            let Some(dev) = non_empty.into_iter().next() else {
                ambiguous.push(AmbiguousDisplay {
                    display_name: output.display_name,
                    physical_monitor_count: output.physical_monitor_count,
                    interface_ids: Vec::new(),
                    reason: "missing_device_interface",
                });
                continue;
            };

            let edid_model_id = extract_edid_model_id(&dev.device_interface_id);
            candidates.push(DiscoveredMonitor {
                display_name: output.display_name,
                resource_id: dev.device_interface_id,
                edid_model_id,
                state_flags: dev.state_flags,
                physical_monitor_count: output.physical_monitor_count,
            });
        }

        // Detect duplicate resource_ids appearing across separate HMONITOR outputs.
        let mut counts = std::collections::HashMap::<String, usize>::new();
        for mon in &candidates {
            let key = mon.resource_id.to_ascii_uppercase();
            *counts.entry(key).or_insert(0) += 1;
        }

        let mut monitors = Vec::new();
        for mon in candidates {
            let key = mon.resource_id.to_ascii_uppercase();
            if counts.get(&key).copied().unwrap_or(0) > 1 {
                ambiguous.push(AmbiguousDisplay {
                    display_name: mon.display_name,
                    physical_monitor_count: mon.physical_monitor_count,
                    interface_ids: vec![mon.resource_id],
                    reason: "duplicate_resource_id",
                });
            } else {
                monitors.push(mon);
            }
        }

        Self {
            monitors,
            ambiguous,
        }
    }

    /// Looks up a `resource_id` in this snapshot, distinguishing `Present`, `Ambiguous`, and `Missing`.
    pub fn find_monitor(&self, resource_id: &str) -> MonitorPresence {
        if self.ambiguous.iter().any(|entry| {
            entry
                .interface_ids
                .iter()
                .any(|id| resource_ids_equal(id, resource_id))
        }) {
            return MonitorPresence::Ambiguous;
        }
        if let Some(mon) = self
            .monitors
            .iter()
            .find(|m| resource_ids_equal(&m.resource_id, resource_id))
        {
            return MonitorPresence::Present(mon.clone());
        }
        MonitorPresence::Missing
    }
}

/// Compares two Windows monitor device-interface `resource_id` strings case-insensitively.
pub fn resource_ids_equal(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Extracts the EDID PnP/model identifier from a Windows monitor device-interface path.
///
/// Expected form: `\\?\DISPLAY#<MODEL>#<INSTANCE>#<GUID>` (case-insensitive prefix).
pub fn extract_edid_model_id(device_interface_path: &str) -> Option<String> {
    let trimmed = device_interface_path.trim();
    let rest = trimmed
        .strip_prefix(r"\\?\")
        .or_else(|| trimmed.strip_prefix(r"\\.\"))
        .unwrap_or(trimmed);

    let mut parts = rest.split('#');
    let enumerator = parts.next()?;
    if !enumerator.eq_ignore_ascii_case("DISPLAY") {
        return None;
    }
    let model = parts.next()?.trim();
    if model.is_empty() || !model.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(model.to_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_edid_model_from_device_interface_paths() {
        let id = r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        assert_eq!(extract_edid_model_id(id).as_deref(), Some("AUS2700"));

        let lower =
            r"\\?\display#del4200#4&00000002&0&UID0002#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        assert_eq!(extract_edid_model_id(lower).as_deref(), Some("DEL4200"));

        assert_eq!(extract_edid_model_id(r"\\.\DISPLAY1"), None);
        assert_eq!(extract_edid_model_id(""), None);
    }

    #[test]
    fn keeps_two_identical_models_with_distinct_interfaces_separate() {
        let id_a =
            r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        let id_b =
            r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0002#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        let snap = DiscoverySnapshot::from_raw_outputs(vec![
            RawDisplayOutput {
                display_name: r"\\.\DISPLAY1".to_string(),
                physical_monitor_count: 1,
                devices: vec![RawMonitorDevice {
                    device_interface_id: id_a.to_string(),
                    state_flags: 0, // Inactive flag still preserved!
                }],
            },
            RawDisplayOutput {
                display_name: r"\\.\DISPLAY2".to_string(),
                physical_monitor_count: 1,
                devices: vec![RawMonitorDevice {
                    device_interface_id: id_b.to_string(),
                    state_flags: 1,
                }],
            },
        ]);

        assert_eq!(snap.monitors.len(), 2);
        assert!(snap.ambiguous.is_empty());
        assert!(matches!(
            snap.find_monitor(id_a),
            MonitorPresence::Present(_)
        ));
        assert!(matches!(
            snap.find_monitor(id_b),
            MonitorPresence::Present(_)
        ));
    }

    #[test]
    fn marks_clone_mode_multi_monitor_output_ambiguous() {
        let id_a =
            r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        let id_b =
            r"\\?\DISPLAY#DEL4200#5&00000001&0&UID0002#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        let snap = DiscoverySnapshot::from_raw_outputs(vec![RawDisplayOutput {
            display_name: r"\\.\DISPLAY1".to_string(),
            physical_monitor_count: 2,
            devices: vec![
                RawMonitorDevice {
                    device_interface_id: id_a.to_string(),
                    state_flags: 1,
                },
                RawMonitorDevice {
                    device_interface_id: id_b.to_string(),
                    state_flags: 1,
                },
            ],
        }]);

        assert!(snap.monitors.is_empty());
        assert_eq!(snap.ambiguous.len(), 1);
        assert_eq!(snap.ambiguous[0].reason, "clone_or_multi_monitor");
        assert_eq!(snap.find_monitor(id_a), MonitorPresence::Ambiguous);
        assert_eq!(snap.find_monitor(id_b), MonitorPresence::Ambiguous);
    }
}
