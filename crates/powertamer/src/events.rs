//! Platform-independent observation model and Win32 payload mappings.

/// Console display power state reported by `GUID_CONSOLE_DISPLAY_STATE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayState {
    Off,
    On,
    Dimmed,
}

impl DisplayState {
    /// Returns the snake_case diagnostic identifier for this state.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On => "on",
            Self::Dimmed => "dimmed",
        }
    }
}

/// System power source reported by `GUID_ACDC_POWER_SOURCE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerSource {
    Ac,
    Dc,
    ShortTerm,
}

impl PowerSource {
    /// Returns the snake_case diagnostic identifier for this power source.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ac => "ac",
            Self::Dc => "dc",
            Self::ShortTerm => "short_term",
        }
    }
}

/// Session user presence reported by `GUID_SESSION_USER_PRESENCE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserPresence {
    Present,
    Absent,
    Inactive,
}

impl UserPresence {
    /// Returns the snake_case diagnostic identifier for this presence state.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::Absent => "absent",
            Self::Inactive => "inactive",
        }
    }
}

/// Decoded flags from `WM_QUERYENDSESSION` and `WM_ENDSESSION` `lParam`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndSessionFlags {
    pub raw: u32,
    pub close_app: bool,
    pub critical: bool,
    pub logoff: bool,
}

/// Origin of an unrecognized raw Win32 notification value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnknownSource {
    WtsSessionChange,
    PowerBroadcast,
    ConsoleDisplayState,
    PowerSource,
    UserPresence,
}

impl UnknownSource {
    /// Returns the snake_case diagnostic identifier for this source.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WtsSessionChange => "wts_session_change",
            Self::PowerBroadcast => "power_broadcast",
            Self::ConsoleDisplayState => "console_display_state",
            Self::PowerSource => "power_source",
            Self::UserPresence => "user_presence",
        }
    }
}

/// Typed lifecycle observation produced by the platform event loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observation {
    SessionLock {
        session_id: u32,
    },
    SessionUnlock {
        session_id: u32,
    },
    ConsoleConnect {
        session_id: u32,
    },
    ConsoleDisconnect {
        session_id: u32,
    },
    RemoteConnect {
        session_id: u32,
    },
    RemoteDisconnect {
        session_id: u32,
    },
    SessionLogon {
        session_id: u32,
    },
    SessionLogoff {
        session_id: u32,
    },
    DisplayState(DisplayState),
    PowerSource(PowerSource),
    UserPresence(UserPresence),
    Suspend,
    ResumeSystem,
    ResumeAutomatic,
    PowerStatusChange,
    TaskbarCreated,
    DisplayChange,
    LockDeadline,
    RestoreFollowupTimeout,
    StartupReconcileTimeout,
    LeaseStabilizeTimeout,
    QueryEndSession {
        flags: EndSessionFlags,
    },
    EndSession {
        ending: bool,
        flags: EndSessionFlags,
    },
    Close,
    Destroy,
    Unknown {
        source: UnknownSource,
        raw: u32,
    },
}

// Win32 WTS_SESSION_* constants from winuser.h.
const WTS_CONSOLE_CONNECT: u32 = 1;
const WTS_CONSOLE_DISCONNECT: u32 = 2;
const WTS_REMOTE_CONNECT: u32 = 3;
const WTS_REMOTE_DISCONNECT: u32 = 4;
const WTS_SESSION_LOGON: u32 = 5;
const WTS_SESSION_LOGOFF: u32 = 6;
const WTS_SESSION_LOCK: u32 = 7;
const WTS_SESSION_UNLOCK: u32 = 8;

// Win32 PBT_* constants from winuser.h.
const PBT_APMSUSPEND: u32 = 0x0004;
const PBT_APMRESUMESUSPEND: u32 = 0x0007;
const PBT_APMPOWERSTATUSCHANGE: u32 = 0x000A;
const PBT_APMRESUMEAUTOMATIC: u32 = 0x0012;

// Win32 ENDSESSION_* flags from winuser.h.
const ENDSESSION_CLOSEAPP: u32 = 0x0000_0001;
const ENDSESSION_CRITICAL: u32 = 0x4000_0000;
const ENDSESSION_LOGOFF: u32 = 0x8000_0000;

/// Maps a raw `WM_WTSSESSION_CHANGE` `wParam` code and session ID to an [`Observation`].
pub const fn map_wts_session_change(code: u32, session_id: u32) -> Observation {
    match code {
        WTS_CONSOLE_CONNECT => Observation::ConsoleConnect { session_id },
        WTS_CONSOLE_DISCONNECT => Observation::ConsoleDisconnect { session_id },
        WTS_REMOTE_CONNECT => Observation::RemoteConnect { session_id },
        WTS_REMOTE_DISCONNECT => Observation::RemoteDisconnect { session_id },
        WTS_SESSION_LOGON => Observation::SessionLogon { session_id },
        WTS_SESSION_LOGOFF => Observation::SessionLogoff { session_id },
        WTS_SESSION_LOCK => Observation::SessionLock { session_id },
        WTS_SESSION_UNLOCK => Observation::SessionUnlock { session_id },
        _ => Observation::Unknown {
            source: UnknownSource::WtsSessionChange,
            raw: code,
        },
    }
}

/// Maps a raw `WM_POWERBROADCAST` `wParam` event (other than `PBT_POWERSETTINGCHANGE`).
pub const fn map_power_broadcast(event: u32) -> Observation {
    match event {
        PBT_APMSUSPEND => Observation::Suspend,
        PBT_APMRESUMESUSPEND => Observation::ResumeSystem,
        PBT_APMRESUMEAUTOMATIC => Observation::ResumeAutomatic,
        PBT_APMPOWERSTATUSCHANGE => Observation::PowerStatusChange,
        _ => Observation::Unknown {
            source: UnknownSource::PowerBroadcast,
            raw: event,
        },
    }
}

/// Maps a raw `GUID_CONSOLE_DISPLAY_STATE` `DWORD` payload to an [`Observation`].
pub const fn map_console_display_state(raw: u32) -> Observation {
    match raw {
        0 => Observation::DisplayState(DisplayState::Off),
        1 => Observation::DisplayState(DisplayState::On),
        2 => Observation::DisplayState(DisplayState::Dimmed),
        _ => Observation::Unknown {
            source: UnknownSource::ConsoleDisplayState,
            raw,
        },
    }
}

/// Maps a raw `GUID_ACDC_POWER_SOURCE` `SYSTEM_POWER_CONDITION` value to an [`Observation`].
pub const fn map_power_source(raw: u32) -> Observation {
    match raw {
        0 => Observation::PowerSource(PowerSource::Ac),
        1 => Observation::PowerSource(PowerSource::Dc),
        2 => Observation::PowerSource(PowerSource::ShortTerm),
        _ => Observation::Unknown {
            source: UnknownSource::PowerSource,
            raw,
        },
    }
}

/// Maps a raw `GUID_SESSION_USER_PRESENCE` `USER_ACTIVITY_PRESENCE` value to an [`Observation`].
pub const fn map_user_presence(raw: u32) -> Observation {
    match raw {
        0 => Observation::UserPresence(UserPresence::Present),
        1 => Observation::UserPresence(UserPresence::Absent),
        2 => Observation::UserPresence(UserPresence::Inactive),
        _ => Observation::Unknown {
            source: UnknownSource::UserPresence,
            raw,
        },
    }
}

/// Decodes `ENDSESSION_*` bitflags from `WM_QUERYENDSESSION` or `WM_ENDSESSION` `lParam`.
pub const fn map_end_session_flags(raw: u32) -> EndSessionFlags {
    EndSessionFlags {
        raw,
        close_app: (raw & ENDSESSION_CLOSEAPP) != 0,
        critical: (raw & ENDSESSION_CRITICAL) != 0,
        logoff: (raw & ENDSESSION_LOGOFF) != 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_known_wts_session_codes() {
        assert_eq!(
            map_wts_session_change(1, 3),
            Observation::ConsoleConnect { session_id: 3 }
        );
        assert_eq!(
            map_wts_session_change(2, 3),
            Observation::ConsoleDisconnect { session_id: 3 }
        );
        assert_eq!(
            map_wts_session_change(3, 4),
            Observation::RemoteConnect { session_id: 4 }
        );
        assert_eq!(
            map_wts_session_change(4, 4),
            Observation::RemoteDisconnect { session_id: 4 }
        );
        assert_eq!(
            map_wts_session_change(5, 1),
            Observation::SessionLogon { session_id: 1 }
        );
        assert_eq!(
            map_wts_session_change(6, 1),
            Observation::SessionLogoff { session_id: 1 }
        );
        assert_eq!(
            map_wts_session_change(7, 2),
            Observation::SessionLock { session_id: 2 }
        );
        assert_eq!(
            map_wts_session_change(8, 2),
            Observation::SessionUnlock { session_id: 2 }
        );
    }

    #[test]
    fn maps_unknown_wts_session_code() {
        assert_eq!(
            map_wts_session_change(99, 1),
            Observation::Unknown {
                source: UnknownSource::WtsSessionChange,
                raw: 99,
            }
        );
    }

    #[test]
    fn maps_power_broadcast_events() {
        assert_eq!(map_power_broadcast(0x0004), Observation::Suspend);
        assert_eq!(map_power_broadcast(0x0007), Observation::ResumeSystem);
        assert_eq!(map_power_broadcast(0x0012), Observation::ResumeAutomatic);
        assert_eq!(map_power_broadcast(0x000A), Observation::PowerStatusChange);
        assert_eq!(
            map_power_broadcast(0x1234),
            Observation::Unknown {
                source: UnknownSource::PowerBroadcast,
                raw: 0x1234,
            }
        );
    }

    #[test]
    fn maps_console_display_state_values() {
        assert_eq!(
            map_console_display_state(0),
            Observation::DisplayState(DisplayState::Off)
        );
        assert_eq!(
            map_console_display_state(1),
            Observation::DisplayState(DisplayState::On)
        );
        assert_eq!(
            map_console_display_state(2),
            Observation::DisplayState(DisplayState::Dimmed)
        );
        assert_eq!(
            map_console_display_state(3),
            Observation::Unknown {
                source: UnknownSource::ConsoleDisplayState,
                raw: 3,
            }
        );
    }

    #[test]
    fn maps_power_source_values() {
        assert_eq!(
            map_power_source(0),
            Observation::PowerSource(PowerSource::Ac)
        );
        assert_eq!(
            map_power_source(1),
            Observation::PowerSource(PowerSource::Dc)
        );
        assert_eq!(
            map_power_source(2),
            Observation::PowerSource(PowerSource::ShortTerm)
        );
        assert_eq!(
            map_power_source(42),
            Observation::Unknown {
                source: UnknownSource::PowerSource,
                raw: 42,
            }
        );
    }

    #[test]
    fn maps_user_presence_values() {
        assert_eq!(
            map_user_presence(0),
            Observation::UserPresence(UserPresence::Present)
        );
        assert_eq!(
            map_user_presence(1),
            Observation::UserPresence(UserPresence::Absent)
        );
        assert_eq!(
            map_user_presence(2),
            Observation::UserPresence(UserPresence::Inactive)
        );
        assert_eq!(
            map_user_presence(7),
            Observation::Unknown {
                source: UnknownSource::UserPresence,
                raw: 7,
            }
        );
    }

    #[test]
    fn decodes_end_session_flags() {
        let flags = map_end_session_flags(0x8000_0001);
        assert_eq!(flags.raw, 0x8000_0001);
        assert!(flags.close_app);
        assert!(!flags.critical);
        assert!(flags.logoff);
    }
}
