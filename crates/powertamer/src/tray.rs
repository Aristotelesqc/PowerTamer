//! Language-neutral tray state and presentation lifecycle.

use crate::autostart::{self, Action, Status};
use crate::events::Observation;
use crate::journal::model::EntryPhase;
use crate::log::{FieldValue, Logger};
use std::cell::Cell;

#[cfg(any(windows, test))]
pub mod render;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    Error,
    Warning,
    Readonly,
    Paused,
    KeepAwake,
    None,
}

impl Badge {
    pub(crate) fn choose(
        error: bool,
        warning: bool,
        readonly: bool,
        paused: bool,
        keep_awake: bool,
    ) -> Self {
        [
            (error, Self::Error),
            (warning, Self::Warning),
            (readonly, Self::Readonly),
            (paused, Self::Paused),
            (keep_awake, Self::KeepAwake),
        ]
        .into_iter()
        .find_map(|(active, badge)| active.then_some(badge))
        .unwrap_or(Self::None)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MonitorStatus {
    pub journal_degraded: bool,
    pub failed: bool,
    pub restore_unverified: bool,
    pub can_restore: bool,
    pub readonly: bool,
}

impl MonitorStatus {
    pub fn from_journal(
        phases: impl IntoIterator<Item = (EntryPhase, bool)>,
        journal_degraded: bool,
        yielded: bool,
    ) -> Self {
        let mut status = Self {
            journal_degraded,
            readonly: yielded,
            ..Self::default()
        };
        for (phase, authorized) in phases {
            status.readonly |= phase == EntryPhase::Relinquished;
            status.failed |= phase == EntryPhase::Failed;
            status.restore_unverified |= phase == EntryPhase::RestoreUnverified;
            status.can_restore |= !journal_degraded
                && authorized
                && (phase.authorizes_automatic_restore() || phase == EntryPhase::RestoreUnverified);
        }
        status
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrayState {
    pub tiers_enabled: bool,
    pub badge: Badge,
    pub keep_awake_active: bool,
    pub keep_awake_enabled: bool,
    pub can_toggle_keep_awake: bool,
    pub keep_awake_toggle_failed: bool,
    pub keep_awake_apply_failed: bool,
    pub can_restore: bool,
    journal_degraded: bool,
}

impl TrayState {
    pub fn from_core(
        monitors: MonitorStatus,
        keep_awake_active: bool,
        keep_awake_enabled: bool,
        can_toggle_keep_awake: bool,
    ) -> Self {
        Self {
            tiers_enabled: true,
            badge: Badge::choose(
                monitors.failed || monitors.journal_degraded,
                monitors.restore_unverified,
                monitors.readonly,
                false,
                keep_awake_active,
            ),
            keep_awake_active,
            keep_awake_enabled,
            can_toggle_keep_awake,
            keep_awake_toggle_failed: false,
            keep_awake_apply_failed: false,
            can_restore: monitors.can_restore,
            journal_degraded: monitors.journal_degraded,
        }
    }

    #[cfg(powertamer_mock)]
    pub(crate) fn for_mock(tiers_enabled: bool, badge: Badge, keep_awake_enabled: bool) -> Self {
        Self {
            tiers_enabled,
            badge,
            keep_awake_active: keep_awake_enabled,
            keep_awake_enabled,
            can_toggle_keep_awake: true,
            keep_awake_toggle_failed: false,
            keep_awake_apply_failed: false,
            can_restore: false,
            journal_degraded: false,
        }
    }

    pub fn status_key(self) -> &'static str {
        match self.badge {
            Badge::Error if self.journal_degraded => "tray-status-journal-degraded",
            Badge::Error | Badge::Warning => "tray-status-monitor-attention",
            Badge::Readonly => "tray-status-readonly",
            Badge::Paused => "tray-status-paused",
            Badge::KeepAwake if !self.keep_awake_enabled => {
                "tray-status-keep-awake-release-pending"
            }
            Badge::KeepAwake => "tray-status-keep-awake",
            Badge::None => "tray-status-ready",
        }
    }

    pub fn restore_item_key(self) -> &'static str {
        if self.journal_degraded {
            "tray-restore-monitors-journal-degraded"
        } else {
            MenuAction::RestoreMonitors.key()
        }
    }

    pub fn tooltip(self, text: impl Fn(&str) -> String) -> [u16; 128] {
        self.tooltip_with_notice(text, None)
    }

    pub fn tooltip_with_notice(
        self,
        text: impl Fn(&str) -> String,
        notice: Option<&str>,
    ) -> [u16; 128] {
        let mut tip = text("tray-product");
        for key in notice
            .into_iter()
            .chain(self.status_keys().into_iter().flatten())
        {
            tip.push('\n');
            tip.push_str(&text(key));
        }
        tooltip_utf16(&tip)
    }

    #[cfg(powertamer_mock)]
    pub(crate) fn mock_tooltip(
        self,
        header: &str,
        tier_key: &str,
        text: impl Fn(&str) -> String,
    ) -> [u16; 128] {
        let mut tip = header.to_owned();
        tip.push('\n');
        tip.push_str(&text(tier_key));
        for key in self.status_keys().into_iter().flatten() {
            tip.push('\n');
            tip.push_str(&text(key));
        }
        tooltip_utf16(&tip)
    }

    pub fn status_keys(self) -> [Option<&'static str>; 3] {
        let primary = self.status_key();
        let keep_awake = match (self.keep_awake_enabled, self.keep_awake_active) {
            (true, true) => Some("tray-status-keep-awake"),
            (true, false) => Some("tray-status-keep-awake-inactive"),
            (false, true) => Some("tray-status-keep-awake-release-pending"),
            (false, false) => None,
        };
        let failure = if self.keep_awake_toggle_failed {
            Some("tray-status-keep-awake-toggle-failed")
        } else {
            self.keep_awake_apply_failed
                .then_some("tray-status-keep-awake-apply-failed")
        };
        [
            Some(primary),
            failure,
            keep_awake.filter(|&key| key != primary),
        ]
    }

    fn same_icon_and_tooltip(self, other: Self) -> bool {
        self.tiers_enabled == other.tiers_enabled
            && self.badge == other.badge
            && self.status_keys() == other.status_keys()
    }
}

fn tooltip_utf16(text: &str) -> [u16; 128] {
    let mut tip = [0; 128];
    let mut len = 0;
    for ch in text.chars().take_while(|&ch| ch != '\0') {
        let end = len + ch.len_utf16();
        if end >= tip.len() {
            break;
        }
        ch.encode_utf16(&mut tip[len..end]);
        len = end;
    }
    tip
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    SetKeepAwake(bool),
    RestoreMonitors,
    OpenLogs,
    ToggleAutostart,
    Quit,
    #[cfg(powertamer_mock)]
    MockTogglePause,
    #[cfg(powertamer_mock)]
    MockToggleAway,
    #[cfg(powertamer_mock)]
    MockToggleDrowsy,
    #[cfg(powertamer_mock)]
    MockSwitchLocale,
    #[cfg(powertamer_mock)]
    MockOpenSettings,
}

impl MenuAction {
    pub const fn all(keep_awake_enabled: bool) -> [Self; 5] {
        [
            Self::SetKeepAwake(!keep_awake_enabled),
            Self::RestoreMonitors,
            Self::OpenLogs,
            Self::ToggleAutostart,
            Self::Quit,
        ]
    }

    #[cfg(powertamer_mock)]
    pub const fn mock_all(keep_awake_enabled: bool) -> [Self; 9] {
        [
            Self::SetKeepAwake(!keep_awake_enabled),
            Self::OpenLogs,
            Self::ToggleAutostart,
            Self::MockOpenSettings,
            Self::Quit,
            Self::MockTogglePause,
            Self::MockToggleAway,
            Self::MockToggleDrowsy,
            Self::MockSwitchLocale,
        ]
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::SetKeepAwake(_) => "tray-keep-awake",
            Self::RestoreMonitors => "tray-restore-monitors",
            Self::OpenLogs => "tray-open-logs",
            Self::ToggleAutostart => "tray-autostart",
            Self::Quit => "tray-quit",
            #[cfg(powertamer_mock)]
            Self::MockTogglePause => "tray-mock-pause",
            #[cfg(powertamer_mock)]
            Self::MockToggleAway => "tray-mock-away",
            #[cfg(powertamer_mock)]
            Self::MockToggleDrowsy => "tray-mock-drowsy",
            #[cfg(powertamer_mock)]
            Self::MockSwitchLocale => "tray-mock-switch-language",
            #[cfg(powertamer_mock)]
            Self::MockOpenSettings => "tray-mock-settings",
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::SetKeepAwake(_) => "toggle_keep_awake",
            Self::RestoreMonitors => "restore_monitors",
            Self::OpenLogs => "open_logs",
            Self::ToggleAutostart => "toggle_autostart",
            Self::Quit => "quit",
            #[cfg(powertamer_mock)]
            Self::MockTogglePause => "mock_toggle_pause",
            #[cfg(powertamer_mock)]
            Self::MockToggleAway => "mock_toggle_away",
            #[cfg(powertamer_mock)]
            Self::MockToggleDrowsy => "mock_toggle_drowsy",
            #[cfg(powertamer_mock)]
            Self::MockSwitchLocale => "mock_switch_locale",
            #[cfg(powertamer_mock)]
            Self::MockOpenSettings => "mock_open_settings",
        }
    }

    pub fn log(self, logger: &Logger) {
        logger.try_info(
            "tray_menu_action",
            &[("action", FieldValue::Str(self.code()))],
        );
    }

    pub const fn observation(self) -> Option<Observation> {
        match self {
            Self::Quit => Some(Observation::Close),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AutostartItem(Option<Result<Status, autostart::Failure>>);

pub fn autostart_failure_key(failure: autostart::Failure) -> Option<&'static str> {
    match failure.stage {
        autostart::PATH_CONTAINS_PERCENT => Some("tray-status-autostart-path-percent"),
        autostart::BUSY_OR_BLOCKED => Some("tray-status-autostart-busy-or-blocked"),
        _ if failure.is_uncertain() => Some("tray-status-autostart-uncertain"),
        _ => None,
    }
}

impl AutostartItem {
    pub fn on_menu_open(read: impl FnOnce() -> Result<Status, autostart::Failure>) -> Self {
        Self(Some(read()))
    }

    pub fn checked(self) -> bool {
        self.0 == Some(Ok(Status::On))
    }

    pub fn status_key(self) -> Option<&'static str> {
        match self.0 {
            None => Some("tray-status-autostart-unknown"),
            Some(Err(failure)) => {
                autostart_failure_key(failure).or(Some("tray-status-autostart-unknown"))
            }
            Some(Ok(Status::Modified)) => Some("tray-status-autostart-modified"),
            Some(Ok(Status::PointsElsewhere)) => Some("tray-status-autostart-points-elsewhere"),
            _ => None,
        }
    }

    pub fn action(self) -> Option<Action> {
        match self.0?.ok()? {
            Status::On => Some(Action::Off),
            Status::Off | Status::PointsElsewhere | Status::Modified => Some(Action::On),
        }
    }
}

pub trait Shell {
    type Icon;

    fn render(&self, state: TrayState) -> Result<Self::Icon, Failure>;
    fn add(&self, icon: &Self::Icon) -> Result<(), Failure>;
    fn modify(&self, icon: &Self::Icon) -> Result<(), Failure>;
    fn set_version(&self) -> Result<(), Failure>;
    fn remove(&self) -> Result<(), Failure>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure {
    pub stage: &'static str,
    pub error_code: u32,
}

impl Failure {
    pub fn log(&self, logger: &Logger) {
        logger.warn(
            "tray_failed",
            &[
                ("stage", FieldValue::Str(self.stage)),
                ("error_code", FieldValue::U64(u64::from(self.error_code))),
            ],
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    StateChanged,
    AppearanceChanged,
    TaskbarCreated,
}

impl Refresh {
    pub fn for_observation(obs: Observation, keep_awake_changed: bool) -> Option<Self> {
        if matches!(obs, Observation::TaskbarCreated) {
            Some(Self::TaskbarCreated)
        } else {
            keep_awake_changed.then_some(Self::StateChanged)
        }
    }
}

#[derive(Default)]
pub struct Presentation {
    shown: Cell<Option<TrayState>>,
}

impl Presentation {
    pub fn refresh(&self, shell: &impl Shell, logger: &Logger, state: TrayState, cause: Refresh) {
        let previous = self.shown.get();
        if cause == Refresh::TaskbarCreated {
            self.shown.set(None);
        }
        if cause == Refresh::StateChanged
            && previous.is_some_and(|previous| state.same_icon_and_tooltip(previous))
        {
            return;
        }
        let result = shell.render(state).and_then(|icon| {
            if self.shown.get().is_some() {
                return shell.modify(&icon);
            }

            match shell.add(&icon) {
                Ok(()) => logger.info("tray_icon_added", &[("error_code", FieldValue::U64(0))]),
                Err(failure) => {
                    // The shell can report failure after registering the icon, or
                    // retain it across a TaskbarCreated broadcast on a DPI change.
                    failure.log(logger);
                    shell.modify(&icon)?;
                }
            }
            if let Err(failure) = shell.set_version() {
                if let Err(cleanup) = shell.remove() {
                    cleanup.log(logger);
                }
                return Err(failure);
            }
            Ok(())
        });
        match result {
            Ok(()) => self.shown.set(Some(state)),
            Err(failure) => failure.log(logger),
        }
    }

    pub fn remove(&self, shell: &impl Shell, logger: &Logger) {
        if self.shown.take().is_some()
            && let Err(failure) = shell.remove()
        {
            failure.log(logger);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn selects_one_badge_in_adr_precedence_order() {
        for (flags, expected) in [
            ([true, true, true, true, true], Badge::Error),
            ([false, true, true, true, true], Badge::Warning),
            ([false, false, true, true, true], Badge::Readonly),
            ([false, false, false, true, true], Badge::Paused),
            ([false, false, false, false, true], Badge::KeepAwake),
            ([false, false, false, false, false], Badge::None),
        ] {
            let [error, warning, readonly, paused, keep_awake] = flags;
            assert_eq!(
                Badge::choose(error, warning, readonly, paused, keep_awake),
                expected
            );
        }
    }

    #[test]
    fn derives_tray_state_from_monitor_phases_and_live_request() {
        for (phases, degraded, yielded, restore_enabled, expected) in [
            (&[][..], false, false, false, Badge::KeepAwake),
            (&[][..], true, false, false, Badge::Error),
            (&[][..], false, true, false, Badge::Readonly),
            (
                &[EntryPhase::Relinquished][..],
                false,
                false,
                false,
                Badge::Readonly,
            ),
            (
                &[EntryPhase::RecoveryOnly][..],
                false,
                false,
                true,
                Badge::KeepAwake,
            ),
            (
                &[EntryPhase::RestoreUnverified][..],
                false,
                false,
                true,
                Badge::Warning,
            ),
            (
                &[EntryPhase::RestoreUnverified, EntryPhase::Failed][..],
                false,
                false,
                true,
                Badge::Error,
            ),
        ] {
            let monitors = MonitorStatus::from_journal(
                phases.iter().map(|&phase| (phase, true)),
                degraded,
                yielded,
            );
            let state = TrayState::from_core(monitors, true, true, true);
            assert!(state.tiers_enabled);
            assert_eq!(state.badge, expected);
            assert_eq!(state.can_restore, restore_enabled);
        }
        let rejected = TrayState::from_core(MonitorStatus::default(), false, true, true);
        assert_eq!(rejected.badge, Badge::None);
        assert!(rejected.keep_awake_enabled);
        assert!(!rejected.keep_awake_active);
    }

    #[test]
    fn tooltip_reserves_the_terminator_without_splitting_a_surrogate_pair() {
        let text = format!("{}🚀z", "é".repeat(126));
        let tip = tooltip_utf16(&text);
        assert_eq!(&tip[126..], &[0, 0]);
        assert_eq!(String::from_utf16(&tip[..126]).unwrap(), "é".repeat(126));

        let text = format!("{}🚀z", "é".repeat(125));
        let tip = tooltip_utf16(&text);
        assert_eq!(tip[127], 0);
        assert_eq!(
            String::from_utf16(&tip[..127]).unwrap(),
            format!("{}🚀", "é".repeat(125))
        );
        assert_eq!(tooltip_utf16("x\0hidden"), tooltip_utf16("x"));
    }

    #[test]
    fn tooltip_distinguishes_preference_request_and_save_failure() {
        let mut state = TrayState::from_core(MonitorStatus::default(), false, true, true);
        assert_eq!(state.badge, Badge::None);
        assert!(
            state
                .status_keys()
                .contains(&Some("tray-status-keep-awake-inactive"))
        );

        let degraded = MonitorStatus {
            journal_degraded: true,
            ..MonitorStatus::default()
        };
        state = TrayState::from_core(degraded, true, false, true);
        state.keep_awake_toggle_failed = true;
        assert_eq!(state.badge, Badge::Error);
        assert_eq!(
            state.status_keys(),
            [
                Some("tray-status-journal-degraded"),
                Some("tray-status-keep-awake-toggle-failed"),
                Some("tray-status-keep-awake-release-pending"),
            ]
        );
        for locale in ["en", "fr"] {
            let text =
                |key: &str| crate::i18n::tray_text(key, Some(locale), |_, code| panic!("{code}"));
            let expected = std::iter::once("tray-product")
                .chain(state.status_keys().into_iter().flatten())
                .map(text)
                .collect::<Vec<_>>()
                .join("\n");
            let tip = state.tooltip(text);
            let end = tip.iter().position(|&unit| unit == 0).unwrap();
            assert_eq!(String::from_utf16(&tip[..end]).unwrap(), expected);
        }
    }

    #[derive(Default)]
    struct FakeShell {
        calls: RefCell<Vec<&'static str>>,
        add_fails: Cell<bool>,
        modify_fails: Cell<bool>,
    }

    impl Shell for FakeShell {
        type Icon = TrayState;

        fn render(&self, state: TrayState) -> Result<TrayState, Failure> {
            self.calls.borrow_mut().push("render");
            Ok(state)
        }

        fn add(&self, _icon: &TrayState) -> Result<(), Failure> {
            self.calls.borrow_mut().push("add");
            if self.add_fails.get() {
                return Err(Failure {
                    stage: "icon_add",
                    error_code: 0,
                });
            }
            Ok(())
        }

        fn modify(&self, _icon: &TrayState) -> Result<(), Failure> {
            self.calls.borrow_mut().push("modify");
            if self.modify_fails.get() {
                return Err(Failure {
                    stage: "icon_modify",
                    error_code: 0,
                });
            }
            Ok(())
        }

        fn set_version(&self) -> Result<(), Failure> {
            self.calls.borrow_mut().push("version");
            Ok(())
        }

        fn remove(&self) -> Result<(), Failure> {
            self.calls.borrow_mut().push("delete");
            Ok(())
        }
    }

    #[test]
    fn taskbar_created_readds_and_sets_version_even_with_the_same_state() {
        let logger = Logger::open_or_degraded(None);
        let shell = FakeShell::default();
        let presenter = Presentation::default();
        let state = TrayState::from_core(MonitorStatus::default(), false, false, true);

        presenter.refresh(&shell, &logger, state, Refresh::StateChanged);
        presenter.refresh(&shell, &logger, state, Refresh::StateChanged);
        presenter.refresh(&shell, &logger, state, Refresh::AppearanceChanged);
        let event = Refresh::for_observation(Observation::TaskbarCreated, false).unwrap();
        presenter.refresh(&shell, &logger, state, event);
        presenter.remove(&shell, &logger);
        assert_eq!(
            shell.calls.into_inner(),
            [
                "render", "add", "version", "render", "modify", "render", "add", "version",
                "delete"
            ]
        );
    }

    #[test]
    fn failed_initial_add_tries_modify_once_and_retries_on_the_next_event() {
        let logger = Logger::open_or_degraded(None);
        let shell = FakeShell::default();
        let presenter = Presentation::default();
        let state = TrayState::from_core(MonitorStatus::default(), false, false, true);
        shell.add_fails.set(true);
        shell.modify_fails.set(true);

        presenter.refresh(&shell, &logger, state, Refresh::StateChanged);
        assert_eq!(*shell.calls.borrow(), ["render", "add", "modify"]);
        shell.calls.borrow_mut().clear();
        shell.modify_fails.set(false);
        presenter.refresh(&shell, &logger, state, Refresh::StateChanged);
        presenter.refresh(&shell, &logger, state, Refresh::StateChanged);
        assert_eq!(
            shell.calls.into_inner(),
            ["render", "add", "modify", "version"]
        );
    }
}
