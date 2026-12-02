//! Per-model monitor quirks table (data) and semantic `0xD6` verification logic.

use crate::monitors::{VCP_POWER_HARD_OFF, VCP_POWER_ON};

/// Tri-state hardware capability field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    Yes,
    No,
    Unknown,
}

/// Protective display policy associated with a quirk entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtectivePolicy {
    /// Turn off over DDC/CI before Windows' display timeout expires.
    OffBeforeWindowsTimeout,
}

/// Model-level capability and protective quirk record keyed by EDID model ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorQuirk {
    pub edid_model_id: &'static str,
    /// Provenance label (for example `"reference_pc_measured_evidence"`).
    #[allow(dead_code)]
    pub evidence_label: &'static str,
    pub protective_policy: Option<ProtectivePolicy>,
    /// MCCS VCP `0xD6` command used to turn the panel off (`4` or `5`).
    pub off_command: u32,
    /// MCCS VCP `0xD6` command used to wake the panel (`1`).
    #[allow(dead_code)]
    pub wake_command: u32,
    /// Validated `0xD6` read-back values accepted as matching the off command; empty means unknown.
    pub acceptable_off_readback: &'static [u32],
    /// Whether `GetVCPFeatureAndVCPFeatureReply` works while the panel is off.
    #[allow(dead_code)]
    pub readback_while_off: Capability,
    /// Optional settle delay in milliseconds after `SetVCPFeature` before read-back.
    pub settle_delay_ms: Option<u64>,
    /// Whether DisplayPort/HDMI HPD stays asserted while off over DDC/CI.
    pub hpd_retained: Capability,
    /// Whether `SetVCPFeature(..., 0xD6, 1)` reliably wakes the panel.
    pub ddc_wake_works: Capability,
    /// Proposed lead time (seconds) before Windows' display timeout.
    pub protective_lead_time_sec: Option<u64>,
    /// Whether a DPMS state (`2`/`3`/`4`) may be upgraded to `off_command` on DisplayOff.
    pub allow_dpms_upgrade_on_display_off: bool,
    /// Recommended default for waking at the lock screen (for example USB hub webcam power).
    pub default_wake_at_lock_screen: bool,
}

/// Result of semantic `0xD6` verification against model capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerificationOutcome {
    /// Observed state matches the model's acceptable semantic set.
    Match(u32),
    /// Read-back failed, or the model's read-back semantics are unknown/untested.
    Unavailable(Option<u32>),
    /// Read-back succeeded and contradicted the intended state.
    Contradiction(u32),
}

/// Embedded per-model quirks data table.
///
/// Entries are matched by EDID model ID only. Unknown models are never touched.
pub const QUIRKS_TABLE: &[MonitorQuirk] = &[
    // Measured evidence from the owner's reference PC (ASUS PA278QV, DisplayPort):
    // DDC/CI 0xD6 = 5 stops the DisplayPort hot-plug loop when sent before Windows turns displays
    // off, HPD drops while off (hpd_retained: No), and 0xD6 = 1 wakes it back up. Read-back
    // behavior while off and settle delay remain unknown until verified systematically.
    MonitorQuirk {
        edid_model_id: "AUS2700",
        evidence_label: "reference_pc_measured_evidence",
        protective_policy: Some(ProtectivePolicy::OffBeforeWindowsTimeout),
        off_command: VCP_POWER_HARD_OFF,
        wake_command: VCP_POWER_ON,
        acceptable_off_readback: &[],
        readback_while_off: Capability::Unknown,
        settle_delay_ms: None,
        hpd_retained: Capability::No,
        ddc_wake_works: Capability::Yes,
        protective_lead_time_sec: Some(10),
        allow_dpms_upgrade_on_display_off: true,
        default_wake_at_lock_screen: true,
    },
];

/// Looks up a monitor quirk in the embedded `QUIRKS_TABLE` by EDID model ID.
pub fn lookup_quirk(edid_model_id: &str) -> Option<&'static MonitorQuirk> {
    lookup_quirk_in(QUIRKS_TABLE, edid_model_id)
}

/// Looks up a monitor quirk in an arbitrary table slice by EDID model ID (case-insensitive).
pub fn lookup_quirk_in<'a>(
    table: &'a [MonitorQuirk],
    edid_model_id: &str,
) -> Option<&'a MonitorQuirk> {
    table
        .iter()
        .find(|q| q.edid_model_id.eq_ignore_ascii_case(edid_model_id))
}

/// Returns whether ADR 0005 permits automatic protective Off writes for this quirk.
///
/// Command `5` combined with known HPD loss and no verified software DDC wake is refused
/// by default unless a quirk marks `ddc_wake_works == Capability::Yes`.
pub fn allows_protective_off(quirk: &MonitorQuirk) -> bool {
    if quirk.protective_policy.is_none() {
        return false;
    }
    if quirk.off_command == VCP_POWER_HARD_OFF
        && quirk.hpd_retained == Capability::No
        && quirk.ddc_wake_works != Capability::Yes
    {
        return false;
    }
    true
}

/// Evaluates post-Off read-back semantically according to the model quirk.
pub fn verify_off_readback(quirk: &MonitorQuirk, readback: Option<u32>) -> VerificationOutcome {
    let Some(observed) = readback else {
        return VerificationOutcome::Unavailable(None);
    };
    if observed == VCP_POWER_ON {
        return VerificationOutcome::Contradiction(observed);
    }
    if quirk.acceptable_off_readback.is_empty() {
        // Read-back semantics while off are unknown/untested: never claim `confirmed`.
        return VerificationOutcome::Unavailable(Some(observed));
    }
    if quirk.acceptable_off_readback.contains(&observed) {
        VerificationOutcome::Match(observed)
    } else {
        VerificationOutcome::Contradiction(observed)
    }
}

/// Evaluates post-Restore (`0xD6 = 1`) read-back semantically.
pub fn verify_restore_readback(readback: Option<u32>) -> VerificationOutcome {
    match readback {
        None => VerificationOutcome::Unavailable(None),
        Some(VCP_POWER_ON) => VerificationOutcome::Match(VCP_POWER_ON),
        Some(other) => VerificationOutcome::Contradiction(other),
    }
}

/// Computes the lock-screen protective Off delay matching the prototype heuristic:
/// `timeout - lead_time` when `timeout > 2 * lead_time`, otherwise `max(1, timeout / 2)`.
pub fn compute_protective_delay_sec(timeout_sec: u64, lead_time_sec: u64) -> u64 {
    if timeout_sec > lead_time_sec.saturating_mul(2) {
        timeout_sec.saturating_sub(lead_time_sec)
    } else {
        (timeout_sec / 2).max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitors::VCP_POWER_OFF;

    #[test]
    fn aus2700_is_registered_with_measured_evidence_and_unknown_readback_fields() {
        let quirk = lookup_quirk("aus2700").expect("AUS2700 quirk");
        assert_eq!(quirk.edid_model_id, "AUS2700");
        assert_eq!(quirk.evidence_label, "reference_pc_measured_evidence");
        assert_eq!(quirk.off_command, 5);
        assert_eq!(quirk.wake_command, 1);
        assert!(quirk.acceptable_off_readback.is_empty());
        assert_eq!(quirk.readback_while_off, Capability::Unknown);
        assert_eq!(quirk.settle_delay_ms, None);
        assert_eq!(quirk.hpd_retained, Capability::No);
        assert_eq!(quirk.ddc_wake_works, Capability::Yes);
        assert_eq!(quirk.protective_lead_time_sec, Some(10));
        assert!(quirk.default_wake_at_lock_screen);
        assert!(allows_protective_off(quirk));

        assert!(lookup_quirk("UNKNOWN99").is_none());
    }

    #[test]
    fn refuses_command_5_when_hpd_lost_and_wake_unverified() {
        let unsafe_quirk = MonitorQuirk {
            edid_model_id: "FAKE001",
            evidence_label: "test",
            protective_policy: Some(ProtectivePolicy::OffBeforeWindowsTimeout),
            off_command: 5,
            wake_command: 1,
            acceptable_off_readback: &[4, 5],
            readback_while_off: Capability::No,
            settle_delay_ms: None,
            hpd_retained: Capability::No,
            ddc_wake_works: Capability::Unknown,
            protective_lead_time_sec: Some(10),
            allow_dpms_upgrade_on_display_off: false,
            default_wake_at_lock_screen: true,
        };
        assert!(!allows_protective_off(&unsafe_quirk));
    }

    #[test]
    fn semantic_verification_accepts_state_4_for_command_5_when_configured() {
        let quirk = MonitorQuirk {
            edid_model_id: "FAKE002",
            evidence_label: "test",
            protective_policy: Some(ProtectivePolicy::OffBeforeWindowsTimeout),
            off_command: VCP_POWER_HARD_OFF,
            wake_command: VCP_POWER_ON,
            acceptable_off_readback: &[VCP_POWER_OFF, VCP_POWER_HARD_OFF],
            readback_while_off: Capability::Yes,
            settle_delay_ms: None,
            hpd_retained: Capability::Yes,
            ddc_wake_works: Capability::Yes,
            protective_lead_time_sec: Some(10),
            allow_dpms_upgrade_on_display_off: true,
            default_wake_at_lock_screen: true,
        };

        assert_eq!(
            verify_off_readback(&quirk, Some(4)),
            VerificationOutcome::Match(4)
        );
        assert_eq!(
            verify_off_readback(&quirk, Some(5)),
            VerificationOutcome::Match(5)
        );
        assert_eq!(
            verify_off_readback(&quirk, Some(1)),
            VerificationOutcome::Contradiction(1)
        );
        assert_eq!(
            verify_off_readback(&quirk, None),
            VerificationOutcome::Unavailable(None)
        );

        // With unknown off read-back (AUS2700 default), non-On read-back stays Unavailable (presumed),
        // while On (1) is still a Contradiction.
        let aus = lookup_quirk("AUS2700").expect("AUS2700");
        assert_eq!(
            verify_off_readback(aus, Some(4)),
            VerificationOutcome::Unavailable(Some(4))
        );
        assert_eq!(
            verify_off_readback(aus, Some(1)),
            VerificationOutcome::Contradiction(1)
        );
    }

    #[test]
    fn verifies_restore_readback_and_protective_delay() {
        assert_eq!(
            verify_restore_readback(Some(1)),
            VerificationOutcome::Match(1)
        );
        assert_eq!(
            verify_restore_readback(Some(5)),
            VerificationOutcome::Contradiction(5)
        );
        assert_eq!(
            verify_restore_readback(None),
            VerificationOutcome::Unavailable(None)
        );

        assert_eq!(compute_protective_delay_sec(60, 10), 50);
        assert_eq!(compute_protective_delay_sec(20, 10), 10);
        assert_eq!(compute_protective_delay_sec(15, 10), 7);
        assert_eq!(compute_protective_delay_sec(1, 10), 1);
    }
}
