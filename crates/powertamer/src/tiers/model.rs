use crate::events::{DisplayState, PowerSource, UserPresence};

use super::settings::Settings;

pub type Millis = u64;

pub const fn seconds(value: u32) -> Millis {
    value as Millis * 1_000
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Active,
    Away,
    Drowsy,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Gate {
    #[default]
    Enabled,
    Disabled,
    Paused,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Lifecycle {
    #[default]
    Running,
    Suspended,
    Shutdown,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SessionAccess {
    #[default]
    Unknown,
    Authorized,
    ReadOnly,
    OtherLocalConsole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Away,
    Drowsy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayPolicy {
    Yielded,
    Held,
    Baseline,
    Away { monitor_off_eligible: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sampling {
    Stopped,
    Steady {
        interval: Millis,
    },
    /// The current confirmation request. Only `Decision::next_deadline` arms a one-shot.
    Confirm {
        at: Millis,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effective {
    pub tier: Tier,
    pub lifecycle: Lifecycle,
    pub gate: Gate,
    pub session_access: SessionAccess,
    pub manual_override: Option<Target>,
    pub live_leases: usize,
    pub display: DisplayPolicy,
    pub raw_input: bool,
    pub sampling: Sampling,
    pub throttles_stream: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deadline {
    pub at: Millis,
    pub generation: u64,
    pub purpose: DeadlinePurpose,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeadlinePurpose {
    Reconcile,
    IdleRead,
    LoadConfirmation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    pub effective: Effective,
    pub transition: Option<Transition>,
    pub next_deadline: Option<Deadline>,
    pub load_generation: u64,
    pub compute_generation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transition {
    pub at: Millis,
    pub from: Option<Effective>,
    pub to: Effective,
    pub cause: Cause,
    pub origin: Option<InputOrigin>,
}

macro_rules! causes {
    ($($variant:ident => $code:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Cause { $($variant),+ }

        impl Cause {
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $code),+ }
            }
        }
    };
}

causes!(
    StartupActive => "startup_initial_active",
    StartupAway => "startup_initial_away",
    StartupOtherSession => "startup_other_session",
    SessionLocked => "session_locked",
    ConsoleDisconnected => "console_disconnected",
    RemoteConnected => "remote_session_connected",
    RemoteDisconnected => "remote_session_disconnected",
    SessionUnlocked => "session_unlocked",
    ConsoleConnected => "console_connected",
    LocalInput => "local_input",
    UserPresent => "user_present",
    OtherSession => "other_session_active",
    IdleTimeout => "idle_timeout",
    IdleNever => "away_idle_timeout_never",
    LowLoad => "low_load_dwell",
    SustainedLoad => "sustained_load",
    StaleEvidence => "stale_evidence",
    LoadUnavailable => "pdh_unavailable",
    ApplyFailed => "apply_failed",
    LeaseAcquired => "remote_stream_lease_acquired",
    LeaseReleased => "remote_stream_lease_released",
    LeaseExpired => "remote_stream_lease_expired",
    LeaseProcessExited => "remote_stream_process_exited",
    LeaseOverridden => "remote_stream_lease_overridden",
    LeaseHandoff => "remote_stream_lease_handoff_complete",
    PolicyPaused => "policy_paused",
    PolicyDisabled => "policy_disabled",
    PolicyEnabled => "policy_enabled",
    Shutdown => "core_shutdown",
    Suspend => "system_suspended",
    Resume => "system_resumed",
    ForceAway => "manual_override_away",
    ForceDrowsy => "manual_override_drowsy",
    OverrideReleased => "manual_override_released",
    OverrideExpired => "manual_override_expired",
    PowerChanged => "power_context_changed",
    DisplayChanged => "display_state_changed",
    ContextChanged => "observed_context_changed",
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerContext {
    /// Opaque plan identity. Timeout must come from this plan and source.
    pub plan: u128,
    pub overlay: Option<u128>,
    pub source: PowerSource,
    pub ac_video_timeout_sec: Option<u32>,
    pub dc_video_timeout_sec: Option<u32>,
    pub energy_saver: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputOrigin {
    ProbableLocal,
    RemoteOrInjected,
    Unknown,
}

impl InputOrigin {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ProbableLocal => "probable_local",
            Self::RemoteOrInjected => "identified_remote_or_injected",
            Self::Unknown => "unknown_origin",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputTick {
    pub last_input_tick: u32,
    /// 64-bit uptime in the same tick domain as last_input_tick.
    pub uptime: Millis,
    pub origin: InputOrigin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaseKind {
    /// The caller has acquired a process handle and observes its exit.
    Bound,
    Unbound {
        ttl_sec: Option<u32>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct LeaseKey {
    /// Strictly increasing internal ID. Retired IDs cannot be reused.
    pub id: u64,
    /// Opaque, verified requester identity from the adapter.
    pub owner: u64,
}

#[derive(Debug, Clone, Copy)]
pub enum LeaseAction {
    Acquire(LeaseKey, LeaseKind),
    Renew(LeaseKey, Option<u32>),
    Release(LeaseKey),
    ProcessExited(LeaseKey),
    ReleaseAll,
    LocalTakeover,
}

#[derive(Debug, Clone, Copy)]
pub enum ApplyOutcome {
    Verified,
    RequiredTransientFailure,
    RequiredStructuralFailure,
}

#[derive(Debug, Clone, Copy)]
pub enum Signal<'a> {
    Lock(Option<bool>),
    LocalConsole(Option<bool>),
    Rdp(Option<bool>),
    SessionAccess(SessionAccess),
    Presence(Option<UserPresence>),
    Display(Option<DisplayState>),
    AwayInhibited(Option<bool>),
    InputTick(Option<InputTick>),
    /// Normalized keyboard, click or wheel input without payload.
    InputPulse(InputOrigin),
    /// Absolute displacement from probable-local mouse input in normalized counts.
    LocalMouseMotion(u32),
    Power(Option<PowerContext>),
    Settings(Settings),
    Gate(Gate),
    Force(Target),
    ReleaseOverride,
    Lease(LeaseAction),
    /// Adapter validates topology identities, counter status and counter priming.
    /// None means unready/invalid. Interval is the requested cadence for this sample.
    Load {
        generation: u64,
        interval: Millis,
        cores: Option<&'a [f64]>,
    },
    Apply {
        generation: u64,
        outcome: ApplyOutcome,
    },
    ApplyContextChanged,
    Suspend,
    ResumeAutomatic,
    ResumeInteractive,
    QueryEndSession,
    EndSession(bool),
    Quit,
}

#[derive(Debug, Clone, Copy)]
pub struct Observation<'a> {
    pub at: Millis,
    pub signal: Signal<'a>,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Slot<T> {
    pub(super) at: Option<Millis>,
    pub(super) value: T,
}

impl<T: Default> Default for Slot<T> {
    fn default() -> Self {
        Self {
            at: None,
            value: T::default(),
        }
    }
}

impl<T> Slot<T> {
    pub(super) fn accepts(&self, at: Millis) -> bool {
        self.at.is_none_or(|previous| at >= previous)
    }

    /// Refresh the evidence even if its value is unchanged.
    pub(super) fn put(&mut self, at: Millis, value: T) -> bool
    where
        T: PartialEq,
    {
        if !self.accepts(at) {
            return false;
        }
        self.at = Some(at);
        let changed = self.value != value;
        self.value = value;
        changed
    }
}

#[derive(Default)]
pub(super) struct Context {
    pub(super) locked: Slot<Option<bool>>,
    pub(super) local: Slot<Option<bool>>,
    pub(super) rdp: Slot<Option<bool>>,
    pub(super) access: Slot<SessionAccess>,
    pub(super) presence: Slot<Option<UserPresence>>,
    pub(super) display: Slot<Option<DisplayState>>,
    pub(super) inhibited: Slot<Option<bool>>,
    pub(super) power: Slot<Option<PowerContext>>,
}

impl Context {
    pub(super) fn unlocked_local(&self) -> bool {
        self.locked.value == Some(false)
            && self.local.value == Some(true)
            && self.rdp.value == Some(false)
    }
}
