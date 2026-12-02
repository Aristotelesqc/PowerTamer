//! Pure monitor policy rules: lock timeouts, authorization guards, and hardware pre-checks.

use crate::monitors::VCP_POWER_ON;
use crate::monitors::quirks::MonitorQuirk;

/// Raw result of reading a single display timeout value from Windows' active power plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanTimeoutRead {
    Seconds(u32),
    /// Plan value `0` ("Never" turn off display).
    Never,
    /// Power-plan query failed with a Win32 error code.
    Unreadable {
        error_code: u32,
    },
}

/// Which Windows power-plan setting supplied the effective lock display timeout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeoutSource {
    ConsoleLock,
    DisplayIdle,
}

impl TimeoutSource {
    /// Returns a snake_case diagnostic identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ConsoleLock => "console_lock",
            Self::DisplayIdle => "display_idle",
        }
    }
}

/// Resolved lock-screen display timeout distinguishing `"never"` (`0`) from unreadable values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectiveLockTimeout {
    Seconds {
        seconds: u32,
        source: TimeoutSource,
    },
    Never,
    Unreadable {
        error_code: u32,
        source: TimeoutSource,
    },
}

/// Resolves the lock-screen display timeout from `GUID_VIDEO_CONSOLE_LOCK_TIMEOUT` and,
/// only when it is `0` ("never"), falls back to `GUID_VIDEO_POWERDOWN_TIMEOUT`.
///
/// Distinctly separates `Never` from `Unreadable` so an unreadable lock timeout never
/// silently degrades into `"never"` or falls back improperly.
pub fn resolve_lock_display_timeout(
    lock_read: PlanTimeoutRead,
    idle_read: impl FnOnce() -> PlanTimeoutRead,
) -> EffectiveLockTimeout {
    match lock_read {
        PlanTimeoutRead::Seconds(seconds) => EffectiveLockTimeout::Seconds {
            seconds,
            source: TimeoutSource::ConsoleLock,
        },
        PlanTimeoutRead::Unreadable { error_code } => EffectiveLockTimeout::Unreadable {
            error_code,
            source: TimeoutSource::ConsoleLock,
        },
        PlanTimeoutRead::Never => match idle_read() {
            PlanTimeoutRead::Seconds(seconds) => EffectiveLockTimeout::Seconds {
                seconds,
                source: TimeoutSource::DisplayIdle,
            },
            PlanTimeoutRead::Never => EffectiveLockTimeout::Never,
            PlanTimeoutRead::Unreadable { error_code } => EffectiveLockTimeout::Unreadable {
                error_code,
                source: TimeoutSource::DisplayIdle,
            },
        },
    }
}

/// Control mode for the monitors module (ADR 0004 / ADR 0005).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlMode {
    #[default]
    Active,
    #[cfg(test)]
    Paused,
    #[cfg(test)]
    Disabled,
    #[cfg(test)]
    ManualOverride,
}

/// Structured cause for permanent ownership yield (`relinquished`) or temporary yield.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YieldCause {
    #[allow(dead_code)]
    ExternalOwner,
    #[allow(dead_code)]
    UserAction,
    #[allow(dead_code)]
    StreamLease,
    OtherSessionActive,
}

impl YieldCause {
    /// Returns the ADR 0005 snake_case yield cause code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ExternalOwner => "external_owner",
            Self::UserAction => "user_action",
            Self::StreamLease => "stream_lease",
            Self::OtherSessionActive => "other_session_active",
        }
    }
}

/// Event that requested a protective monitor Off write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffTrigger {
    LockDeadline,
    DisplayOff,
}

impl OffTrigger {
    /// Returns a snake_case diagnostic identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LockDeadline => "lock_deadline",
            Self::DisplayOff => "display_off",
        }
    }
}

/// Console session authorization evidence (ADR 0005 Section 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionAuth {
    pub own_session_id: Option<u32>,
    pub active_console_session_id: Option<u32>,
    pub remote_or_disconnected: bool,
    pub foreign_console_unreadable: bool,
}

impl SessionAuth {
    /// Returns `true` only when this process is positively verified to own the physical
    /// console session (`WTSGetActiveConsoleSessionId() == own_session`). Fails closed if unknown.
    pub const fn holds_physical_console(&self) -> bool {
        if self.foreign_console_unreadable {
            return false;
        }
        match (self.own_session_id, self.active_console_session_id) {
            (Some(own), Some(console)) => own == console,
            _ => false,
        }
    }
}

/// Per-instance monitor settings keyed by `resource_id` (defaults to opted out).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MonitorInstanceSettings {
    pub opted_in: bool,
    pub wake_at_lock_screen: bool,
}

/// Outcome of the pre-write `0xD6` hardware check (ADR 0005 Section 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreCheckDecision {
    Proceed { value_before: Option<u32> },
    SkipAlreadyNonOn { observed: u32 },
}

/// Evaluates whether PowerTamer may issue an Off write given the current hardware `0xD6` value.
///
/// - `1` (On): proceed (`value_before: Some(1)`).
/// - `2`/`3`/`4` (DPMS Standby/Suspend/Off): skip by default, except when
///   `trigger == OffTrigger::DisplayOff` and the validated model quirk explicitly permits
///   upgrading Windows DPMS to `off_command == 5` to stop a hot-plug loop.
/// - `5` (Hard Off): already off, skip.
/// - `None` (read-back unsupported/failed): proceed (`value_before: None`, yielding `presumed`).
pub fn evaluate_off_hardware_precheck(
    readback: Option<u32>,
    trigger: OffTrigger,
    quirk: &MonitorQuirk,
) -> PreCheckDecision {
    match readback {
        Some(VCP_POWER_ON) => PreCheckDecision::Proceed {
            value_before: Some(VCP_POWER_ON),
        },
        Some(v @ 2..=4)
            if trigger == OffTrigger::DisplayOff
                && quirk.allow_dpms_upgrade_on_display_off
                && quirk.off_command == 5 =>
        {
            PreCheckDecision::Proceed {
                value_before: Some(v),
            }
        }
        Some(other) => PreCheckDecision::SkipAlreadyNonOn { observed: other },
        None => PreCheckDecision::Proceed { value_before: None },
    }
}

/// Checks ADR 0005 shared authorization guards (required for BOTH restore and new Off writes).
pub fn can_authorize_shared(
    auth: &SessionAuth,
    gate_held: bool,
    journal_healthy: bool,
    display_yielded: bool,
    slot_relinquished: bool,
) -> Result<(), &'static str> {
    if !gate_held {
        return Err("gate_not_held");
    }
    if !journal_healthy {
        return Err("journal_degraded");
    }
    if !auth.holds_physical_console() {
        return Err("not_console_session");
    }
    if display_yielded {
        return Err("display_yielded");
    }
    if slot_relinquished {
        return Err("relinquished");
    }
    Ok(())
}

/// Checks ADR 0005 additional authorization guards required ONLY for issuing a new protective Off.
pub fn can_authorize_new_off(
    opted_in: bool,
    control_mode: ControlMode,
    quirk_allows: bool,
    shutting_down: bool,
) -> Result<(), &'static str> {
    if shutting_down {
        return Err("shutting_down");
    }
    if !opted_in {
        return Err("opted_out");
    }
    match control_mode {
        ControlMode::Active => {}
        #[cfg(test)]
        ControlMode::Paused => return Err("policy_paused"),
        #[cfg(test)]
        ControlMode::Disabled => return Err("policy_disabled"),
        #[cfg(test)]
        ControlMode::ManualOverride => return Err("manual_override"),
    }
    if !quirk_allows {
        return Err("quirk_disallowed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitors::quirks::lookup_quirk;

    #[test]
    fn resolves_lock_timeout_distinguishing_never_from_unreadable() {
        assert_eq!(
            resolve_lock_display_timeout(PlanTimeoutRead::Seconds(60), || {
                PlanTimeoutRead::Seconds(300)
            }),
            EffectiveLockTimeout::Seconds {
                seconds: 60,
                source: TimeoutSource::ConsoleLock,
            }
        );

        assert_eq!(
            resolve_lock_display_timeout(PlanTimeoutRead::Never, || PlanTimeoutRead::Seconds(180)),
            EffectiveLockTimeout::Seconds {
                seconds: 180,
                source: TimeoutSource::DisplayIdle,
            }
        );

        assert_eq!(
            resolve_lock_display_timeout(PlanTimeoutRead::Never, || PlanTimeoutRead::Never),
            EffectiveLockTimeout::Never
        );

        assert_eq!(
            resolve_lock_display_timeout(PlanTimeoutRead::Unreadable { error_code: 2 }, || {
                PlanTimeoutRead::Seconds(120)
            }),
            EffectiveLockTimeout::Unreadable {
                error_code: 2,
                source: TimeoutSource::ConsoleLock,
            }
        );

        assert_eq!(
            resolve_lock_display_timeout(PlanTimeoutRead::Never, || {
                PlanTimeoutRead::Unreadable { error_code: 5 }
            }),
            EffectiveLockTimeout::Unreadable {
                error_code: 5,
                source: TimeoutSource::DisplayIdle,
            }
        );
    }

    #[test]
    fn hardware_precheck_leaves_external_non_on_alone_except_dpms_quirk_on_display_off() {
        let aus = lookup_quirk("AUS2700").expect("AUS2700");

        assert_eq!(
            evaluate_off_hardware_precheck(Some(1), OffTrigger::LockDeadline, aus),
            PreCheckDecision::Proceed {
                value_before: Some(1)
            }
        );
        // On lock deadline, external DPMS 4 is left alone!
        assert_eq!(
            evaluate_off_hardware_precheck(Some(4), OffTrigger::LockDeadline, aus),
            PreCheckDecision::SkipAlreadyNonOn { observed: 4 }
        );
        // On Windows DisplayOff, validated DPMS upgrade to 5 proceeds and records value_before.
        assert_eq!(
            evaluate_off_hardware_precheck(Some(4), OffTrigger::DisplayOff, aus),
            PreCheckDecision::Proceed {
                value_before: Some(4)
            }
        );
        // Already hard off (5) is skipped even on DisplayOff.
        assert_eq!(
            evaluate_off_hardware_precheck(Some(5), OffTrigger::DisplayOff, aus),
            PreCheckDecision::SkipAlreadyNonOn { observed: 5 }
        );
        // Read-back unsupported proceeds with value_before: None.
        assert_eq!(
            evaluate_off_hardware_precheck(None, OffTrigger::LockDeadline, aus),
            PreCheckDecision::Proceed { value_before: None }
        );
    }

    #[test]
    fn shared_and_off_guards_separate_restore_from_new_off() {
        let auth_ok = SessionAuth {
            own_session_id: Some(1),
            active_console_session_id: Some(1),
            remote_or_disconnected: false,
            foreign_console_unreadable: false,
        };
        let auth_other = SessionAuth {
            own_session_id: Some(1),
            active_console_session_id: Some(2),
            remote_or_disconnected: false,
            foreign_console_unreadable: false,
        };

        assert!(can_authorize_shared(&auth_ok, true, true, false, false).is_ok());
        assert_eq!(
            can_authorize_shared(&auth_other, true, true, false, false),
            Err("not_console_session")
        );
        assert_eq!(
            can_authorize_shared(&auth_ok, false, true, false, false),
            Err("gate_not_held")
        );
        assert_eq!(
            can_authorize_shared(&auth_ok, true, false, false, false),
            Err("journal_degraded")
        );
        assert_eq!(
            can_authorize_shared(&auth_ok, true, true, true, false),
            Err("display_yielded")
        );
        assert_eq!(
            can_authorize_shared(&auth_ok, true, true, false, true),
            Err("relinquished")
        );

        // Opted-out / Disabled / Paused block new Off, NOT shared restore authorization.
        assert_eq!(
            can_authorize_new_off(false, ControlMode::Active, true, false),
            Err("opted_out")
        );
        assert_eq!(
            can_authorize_new_off(true, ControlMode::Disabled, true, false),
            Err("policy_disabled")
        );
        assert_eq!(
            can_authorize_new_off(true, ControlMode::Paused, true, false),
            Err("policy_paused")
        );
        assert_eq!(
            can_authorize_new_off(true, ControlMode::ManualOverride, true, false),
            Err("manual_override")
        );
        assert!(can_authorize_new_off(true, ControlMode::Active, true, false).is_ok());
    }

    #[test]
    fn monitor_instance_settings_default_to_opted_out_and_no_lock_wake() {
        assert_eq!(
            MonitorInstanceSettings::default(),
            MonitorInstanceSettings {
                opted_in: false,
                wake_at_lock_screen: false,
            }
        );
    }
}
