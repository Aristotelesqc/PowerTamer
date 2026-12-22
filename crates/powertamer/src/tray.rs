//! Language-neutral tray state and presentation lifecycle.

use crate::autostart::{self, Action, Status};
use crate::events::Observation;
use crate::journal::model::EntryPhase;
use crate::log::{FieldValue, Logger};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MonitorAlertKind {
    Lost,
    Failed,
    Unknown,
    RestoreUnverified,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorAlert {
    pub record_id: String,
    pub name: String,
    pub kind: MonitorAlertKind,
}

impl MonitorAlert {
    fn status_key(&self) -> &'static str {
        match self.kind {
            MonitorAlertKind::Lost => "tray-status-monitor-lost",
            MonitorAlertKind::Failed => "tray-status-monitor-failed",
            MonitorAlertKind::Unknown => "tray-status-monitor-unknown",
            MonitorAlertKind::RestoreUnverified => "tray-status-monitor-restore-unverified",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MonitorStatus {
    pub journal_degraded: bool,
    pub failed: bool,
    pub alerts: Vec<MonitorAlert>,
    pub notices: Vec<MonitorAlert>,
    pub readonly: bool,
}

impl MonitorStatus {
    pub fn from_journal(
        phases: impl IntoIterator<Item = EntryPhase>,
        journal_degraded: bool,
        yielded: bool,
    ) -> Self {
        let mut status = Self {
            journal_degraded,
            readonly: yielded,
            ..Self::default()
        };
        for phase in phases {
            status.readonly |= phase == EntryPhase::Relinquished;
            status.failed |= phase == EntryPhase::Failed;
        }
        status
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayState {
    pub tiers_enabled: bool,
    pub badge: Badge,
    pub keep_awake_active: bool,
    pub keep_awake_enabled: bool,
    pub can_toggle_keep_awake: bool,
    pub keep_awake_toggle_failed: bool,
    pub keep_awake_apply_failed: bool,
    journal_degraded: bool,
    alerts: Vec<MonitorAlert>,
    notices: Vec<MonitorAlert>,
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
                monitors.failed || monitors.journal_degraded || !monitors.alerts.is_empty(),
                false,
                monitors.readonly,
                false,
                keep_awake_active,
            ),
            keep_awake_active,
            keep_awake_enabled,
            can_toggle_keep_awake,
            keep_awake_toggle_failed: false,
            keep_awake_apply_failed: false,
            journal_degraded: monitors.journal_degraded,
            alerts: monitors.alerts,
            notices: monitors.notices,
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
            journal_degraded: false,
            alerts: Vec::new(),
            notices: Vec::new(),
        }
    }

    pub fn status_key(&self) -> &'static str {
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

    pub fn tooltip_with_notice(
        &self,
        text: impl Fn(&str, Option<&str>) -> String,
        notice: Option<&str>,
    ) -> [u16; 128] {
        let build = |product: String| {
            let mut lines = vec![product];
            if self.alerts.is_empty() && self.notices.is_empty() {
                lines.extend(notice.map(|key| text(key, None)));
            }
            lines.extend(self.status_lines(&text));
            if !self.alerts.is_empty() || !self.notices.is_empty() {
                lines.extend(notice.map(|key| text(key, None)));
            }
            lines.join("\n")
        };
        let product = text("tray-product", None);
        let identified = build(format!("{product} {}", crate::build_info::tray_identity()));
        // The notification area keeps 127 UTF-16 units. Status lines outrank the build identity.
        let fits = identified.encode_utf16().count() < 128;
        tray_utf16(&if fits { identified } else { build(product) })
    }

    #[cfg(powertamer_mock)]
    pub(crate) fn mock_tooltip(
        &self,
        header: &str,
        tier_key: &str,
        text: impl Fn(&str) -> String,
    ) -> [u16; 128] {
        let build = |first: String| {
            let mut tip = first;
            tip.push('\n');
            tip.push_str(&text(tier_key));
            for key in self.status_keys().into_iter().flatten() {
                tip.push('\n');
                tip.push_str(&text(key));
            }
            tip
        };
        let identified = build(format!("{header} {}", crate::build_info::tray_identity()));
        // Same rule as the real tooltip: status outranks the build identity when space runs out.
        let fits = identified.encode_utf16().count() < 128;
        tray_utf16(&if fits {
            identified
        } else {
            build(header.to_owned())
        })
    }

    pub fn status_lines(&self, text: impl Fn(&str, Option<&str>) -> String) -> Vec<String> {
        self.status_lines_where(text, |_| true)
    }

    /// Status lines whose static key passes `keep`. The first monitor status always stays.
    pub fn status_lines_where(
        &self,
        text: impl Fn(&str, Option<&str>) -> String,
        keep: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        let [primary, failure, keep_awake] = self.status_keys().map(|key| key.filter(|&k| keep(k)));
        let mut lines = Vec::new();
        let monitor = self.alerts.first().or_else(|| self.notices.first());
        if let Some(primary) = primary.filter(|_| {
            self.journal_degraded
                || self.alerts.is_empty() && (self.badge != Badge::None || monitor.is_none())
        }) {
            lines.push(text(primary, None));
        }
        if let Some(monitor) = monitor {
            lines.push(text(monitor.status_key(), Some(&monitor.name)));
        }
        lines.extend(
            [failure, keep_awake]
                .into_iter()
                .flatten()
                .map(|key| text(key, None)),
        );
        lines
    }

    pub(crate) fn status_keys(&self) -> [Option<&'static str>; 3] {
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

    fn same_icon_and_tooltip(&self, other: &Self) -> bool {
        self.tiers_enabled == other.tiers_enabled
            && self.badge == other.badge
            && self.status_keys() == other.status_keys()
            && self.alerts == other.alerts
            && self.notices == other.notices
    }
}

pub fn tray_utf16<const N: usize>(text: &str) -> [u16; N] {
    let mut tip = [0; N];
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
    OpenApp,
    SetKeepAwake(bool),
    OpenLogs,
    ToggleAutostart,
    Quit,
    #[cfg(powertamer_mock)]
    LaunchMockConformance,
    #[cfg(powertamer_mock)]
    LaunchMockExploratory,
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
            Self::OpenApp,
            Self::SetKeepAwake(!keep_awake_enabled),
            Self::OpenLogs,
            Self::ToggleAutostart,
            Self::Quit,
        ]
    }

    #[cfg(powertamer_mock)]
    pub const fn mock_launch_actions() -> [Self; 2] {
        [Self::LaunchMockConformance, Self::LaunchMockExploratory]
    }

    #[cfg(powertamer_mock)]
    pub const fn mock_all(keep_awake_enabled: bool) -> [Self; 9] {
        [
            Self::SetKeepAwake(!keep_awake_enabled),
            Self::OpenLogs,
            Self::ToggleAutostart,
            Self::MockOpenSettings,
            Self::MockTogglePause,
            Self::MockToggleAway,
            Self::MockToggleDrowsy,
            Self::MockSwitchLocale,
            Self::Quit,
        ]
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::OpenApp => "tray-open-app",
            Self::SetKeepAwake(_) => "tray-keep-awake",
            Self::OpenLogs => "tray-open-logs",
            Self::ToggleAutostart => "tray-autostart",
            Self::Quit => "tray-quit",
            #[cfg(powertamer_mock)]
            Self::LaunchMockConformance => "tray-mock-launch-conformance",
            #[cfg(powertamer_mock)]
            Self::LaunchMockExploratory => "tray-mock-launch-exploratory",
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
            Self::OpenApp => "open_app",
            Self::SetKeepAwake(_) => "toggle_keep_awake",
            Self::OpenLogs => "open_logs",
            Self::ToggleAutostart => "toggle_autostart",
            Self::Quit => "quit",
            #[cfg(powertamer_mock)]
            Self::LaunchMockConformance => "launch_mock_conformance",
            #[cfg(powertamer_mock)]
            Self::LaunchMockExploratory => "launch_mock_exploratory",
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

    fn render(&self, state: &TrayState) -> Result<Self::Icon, Failure>;
    fn add(&self, icon: &Self::Icon) -> Result<(), Failure>;
    fn modify(&self, icon: &Self::Icon) -> Result<(), Failure>;
    fn set_version(&self) -> Result<(), Failure>;
    fn remove(&self) -> Result<(), Failure>;
    fn show_monitor_balloon(&self, id: u16, name: &str) -> Result<(), Failure>;
    fn hide_monitor_balloon(&self, id: u16) -> Result<(), Failure>;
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
    shown: RefCell<Option<TrayState>>,
    notified: RefCell<HashSet<String>>,
    balloon: RefCell<Option<(u16, String)>>,
    last_balloon_id: Cell<u16>,
}

impl Presentation {
    pub fn refresh(&self, shell: &impl Shell, logger: &Logger, state: TrayState, cause: Refresh) {
        if cause == Refresh::TaskbarCreated {
            self.shown.take();
            if let Some((id, _)) = self.balloon.take() {
                // Explorer can also send TaskbarCreated on a DPI change.
                let _ = shell.hide_monitor_balloon(id);
            }
        }
        if cause == Refresh::StateChanged
            && self
                .shown
                .borrow()
                .as_ref()
                .is_some_and(|previous| state.same_icon_and_tooltip(previous))
        {
            self.sync_balloon(shell, logger, &state);
            return;
        }
        let result = shell.render(&state).and_then(|icon| {
            if self.shown.borrow().is_some() {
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
            Ok(()) => {
                self.shown.replace(Some(state.clone()));
                self.sync_balloon(shell, logger, &state);
            }
            Err(failure) => {
                failure.log(logger);
                if self.shown.borrow().is_some() {
                    self.sync_balloon(shell, logger, &state);
                }
            }
        }
    }

    fn sync_balloon(&self, shell: &impl Shell, logger: &Logger, state: &TrayState) {
        let lost = || {
            state
                .alerts
                .iter()
                .filter(|alert| alert.kind == MonitorAlertKind::Lost)
        };
        let balloon = self.balloon.borrow().clone();
        if let Some((id, record_id)) = balloon {
            if lost().any(|alert| alert.record_id == record_id) {
                return;
            }
            if let Err(failure) = shell.hide_monitor_balloon(id) {
                failure.log(logger);
                return;
            }
            self.balloon.take();
        }
        if let Some(alert) = lost().find(|alert| !self.notified.borrow().contains(&alert.record_id))
        {
            // The main tray icon uses ID 1. Never reuse a balloon ID in this session.
            let Some(id) = self.last_balloon_id.get().max(1).checked_add(1) else {
                return;
            };
            self.last_balloon_id.set(id);
            match shell.show_monitor_balloon(id, &alert.name) {
                Ok(()) => {
                    self.notified.borrow_mut().insert(alert.record_id.clone());
                    self.balloon.replace(Some((id, alert.record_id.clone())));
                }
                Err(failure) => failure.log(logger),
            }
        }
    }

    pub fn balloon_finished(&self, shell: &impl Shell, logger: &Logger, id: u16) -> bool {
        if !self
            .balloon
            .borrow()
            .as_ref()
            .is_some_and(|(active, _)| *active == id)
        {
            return false;
        }
        self.balloon.take();
        if let Err(failure) = shell.hide_monitor_balloon(id) {
            failure.log(logger);
        }
        true
    }

    pub fn remove(&self, shell: &impl Shell, logger: &Logger) {
        if let Some((id, _)) = self.balloon.take()
            && let Err(failure) = shell.hide_monitor_balloon(id)
        {
            failure.log(logger);
        }
        self.notified.borrow_mut().clear();
        if self.shown.take().is_some()
            && let Err(failure) = shell.remove()
        {
            failure.log(logger);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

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
        for (phases, degraded, yielded, expected) in [
            (&[][..], false, false, Badge::KeepAwake),
            (&[][..], true, false, Badge::Error),
            (&[][..], false, true, Badge::Readonly),
            (
                &[EntryPhase::Relinquished][..],
                false,
                false,
                Badge::Readonly,
            ),
            (
                &[EntryPhase::RecoveryOnly][..],
                false,
                false,
                Badge::KeepAwake,
            ),
            (
                &[EntryPhase::RestoreUnverified][..],
                false,
                false,
                Badge::KeepAwake,
            ),
            (
                &[EntryPhase::RestoreUnverified, EntryPhase::Failed][..],
                false,
                false,
                Badge::Error,
            ),
        ] {
            let monitors = MonitorStatus::from_journal(phases.iter().copied(), degraded, yielded);
            let state = TrayState::from_core(monitors, true, true, true);
            assert!(state.tiers_enabled);
            assert_eq!(state.badge, expected);
        }
        let rejected = TrayState::from_core(MonitorStatus::default(), false, true, true);
        assert_eq!(rejected.badge, Badge::None);
        assert!(rejected.keep_awake_enabled);
        assert!(!rejected.keep_awake_active);
    }

    #[test]
    fn tooltip_reserves_the_terminator_without_splitting_a_surrogate_pair() {
        let text = format!("{}🚀z", "é".repeat(126));
        let tip = tray_utf16::<128>(&text);
        assert_eq!(&tip[126..], &[0, 0]);
        assert_eq!(String::from_utf16(&tip[..126]).unwrap(), "é".repeat(126));

        let text = format!("{}🚀z", "é".repeat(125));
        let tip = tray_utf16::<128>(&text);
        assert_eq!(tip[127], 0);
        assert_eq!(
            String::from_utf16(&tip[..127]).unwrap(),
            format!("{}🚀", "é".repeat(125))
        );
        assert_eq!(tray_utf16::<128>("x\0hidden"), tray_utf16::<128>("x"));
    }

    #[test]
    fn long_tooltips_drop_the_build_identity_and_keep_every_status_line() {
        let state = TrayState::from_core(MonitorStatus::default(), true, true, true);
        let long = |key: &str, _: Option<&str>| match key {
            "tray-product" => "PowerTamer".to_owned(),
            _ => format!("{key}{}", "x".repeat(40)),
        };
        let units = |tip: [u16; 128]| {
            let end = tip.iter().position(|&unit| unit == 0).unwrap();
            String::from_utf16(&tip[..end]).unwrap()
        };
        let tip = units(state.tooltip_with_notice(long, Some("tray-autostart-notice")));
        assert!(tip.starts_with("PowerTamer\n"), "{tip}");
        assert!(!tip.contains(&crate::build_info::tray_identity()));
        let short = units(state.tooltip_with_notice(|_, _| "ok".to_owned(), None));
        assert!(
            short.contains(&crate::build_info::tray_identity()),
            "{short}"
        );
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn long_mock_tooltips_drop_the_build_identity() {
        let state = TrayState::for_mock(true, Badge::None, true);
        let units = |tip: [u16; 128]| {
            let end = tip.iter().position(|&unit| unit == 0).unwrap();
            String::from_utf16(&tip[..end]).unwrap()
        };
        let long =
            units(state.mock_tooltip("Mock", "tier", |key| format!("{key}{}", "x".repeat(40))));
        assert!(long.starts_with("Mock\n"), "{long}");
        let short = units(state.mock_tooltip("Mock", "tier", |_| "ok".to_owned()));
        assert!(
            short.contains(&crate::build_info::tray_identity()),
            "{short}"
        );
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
        for locale in crate::i18n::Catalog::all().map(crate::i18n::Catalog::tag) {
            let text =
                |key: &str| crate::i18n::tray_text(key, Some(locale), |_, code| panic!("{code}"));
            let lines = |product: String| {
                std::iter::once(product)
                    .chain(state.status_keys().into_iter().flatten().map(text))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let identified = lines(format!(
                "{} {}",
                text("tray-product"),
                crate::build_info::tray_identity()
            ));
            // When the identity does not fit (long French states), the status wins.
            let fits = identified.encode_utf16().count() < 128;
            let expected = if fits {
                identified
            } else {
                lines(text("tray-product"))
            };
            let tip = state.tooltip_with_notice(|key, _| text(key), None);
            let end = tip.iter().position(|&unit| unit == 0).unwrap();
            assert_eq!(String::from_utf16(&tip[..end]).unwrap(), expected);
        }
    }

    #[derive(Default)]
    pub(crate) struct FakeShell {
        pub(crate) calls: RefCell<Vec<&'static str>>,
        add_fails: Cell<bool>,
        modify_fails: Cell<bool>,
        hide_fails: Cell<bool>,
        pub(crate) balloon_ids: RefCell<Vec<u16>>,
    }

    impl Shell for FakeShell {
        type Icon = TrayState;

        fn render(&self, state: &TrayState) -> Result<TrayState, Failure> {
            self.calls.borrow_mut().push("render");
            Ok(state.clone())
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

        fn show_monitor_balloon(&self, id: u16, _name: &str) -> Result<(), Failure> {
            self.calls.borrow_mut().push("balloon");
            self.balloon_ids.borrow_mut().push(id);
            Ok(())
        }

        fn hide_monitor_balloon(&self, _id: u16) -> Result<(), Failure> {
            self.calls.borrow_mut().push("hide");
            if self.hide_fails.get() {
                return Err(Failure {
                    stage: "hide",
                    error_code: 1,
                });
            }
            Ok(())
        }
    }

    #[test]
    fn taskbar_created_readds_and_sets_version_even_with_the_same_state() {
        let logger = Logger::open_or_degraded(None);
        let shell = FakeShell::default();
        let presenter = Presentation::default();
        let state = TrayState::from_core(MonitorStatus::default(), false, false, true);

        presenter.refresh(&shell, &logger, state.clone(), Refresh::StateChanged);
        presenter.refresh(&shell, &logger, state.clone(), Refresh::StateChanged);
        presenter.refresh(&shell, &logger, state.clone(), Refresh::AppearanceChanged);
        let event = Refresh::for_observation(Observation::TaskbarCreated, false).unwrap();
        presenter.refresh(&shell, &logger, state.clone(), event);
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

        presenter.refresh(&shell, &logger, state.clone(), Refresh::StateChanged);
        assert_eq!(*shell.calls.borrow(), ["render", "add", "modify"]);
        shell.calls.borrow_mut().clear();
        shell.modify_fails.set(false);
        presenter.refresh(&shell, &logger, state.clone(), Refresh::StateChanged);
        presenter.refresh(&shell, &logger, state.clone(), Refresh::StateChanged);
        assert_eq!(
            shell.calls.into_inner(),
            ["render", "add", "modify", "version"]
        );
    }

    #[test]
    fn lost_monitor_balloon_is_shown_once_and_hidden_when_the_record_closes() {
        let logger = Logger::open_or_degraded(None);
        let shell = FakeShell::default();
        let presenter = Presentation::default();
        let ready = TrayState::from_core(MonitorStatus::default(), false, false, true);
        let lost = TrayState::from_core(
            MonitorStatus {
                alerts: vec![MonitorAlert {
                    record_id: "test-record".into(),
                    name: "Panel X".into(),
                    kind: MonitorAlertKind::Lost,
                }],
                ..MonitorStatus::default()
            },
            false,
            false,
            true,
        );
        assert_eq!(lost.badge, Badge::Error);
        assert_eq!(
            lost.status_lines(|key, name| crate::i18n::tray_text_with_monitor(
                key,
                Some("en"),
                name,
                |_, code| panic!("{code}")
            )),
            ["Panel X did not respond"]
        );
        presenter.refresh(&shell, &logger, ready.clone(), Refresh::StateChanged);
        presenter.refresh(&shell, &logger, lost.clone(), Refresh::StateChanged);
        presenter.refresh(&shell, &logger, lost.clone(), Refresh::StateChanged);
        presenter.refresh(&shell, &logger, lost, Refresh::AppearanceChanged);
        presenter.refresh(&shell, &logger, ready, Refresh::StateChanged);
        assert_eq!(
            *shell.calls.borrow(),
            [
                "render", "add", "version", "render", "modify", "balloon", "render", "modify",
                "render", "modify", "hide",
            ]
        );
    }

    fn lost_monitors(ids: &[&str]) -> TrayState {
        TrayState::from_core(
            MonitorStatus {
                alerts: ids
                    .iter()
                    .map(|&id| MonitorAlert {
                        record_id: id.into(),
                        name: id.into(),
                        kind: MonitorAlertKind::Lost,
                    })
                    .collect(),
                ..MonitorStatus::default()
            },
            false,
            false,
            true,
        )
    }

    #[test]
    fn simultaneous_balloons_advance_after_hide_or_timeout_and_ignore_stale_completion() {
        let logger = Logger::open_or_degraded(None);
        for timeout_first in [false, true] {
            let shell = FakeShell::default();
            let presenter = Presentation::default();
            let both = lost_monitors(&["first", "second"]);
            let second = lost_monitors(&["second"]);
            presenter.refresh(&shell, &logger, both.clone(), Refresh::StateChanged);
            let first_id = shell.balloon_ids.borrow()[0];
            if timeout_first {
                assert!(presenter.balloon_finished(&shell, &logger, first_id));
                presenter.refresh(&shell, &logger, both, Refresh::StateChanged);
            }
            presenter.refresh(&shell, &logger, second, Refresh::StateChanged);
            assert_eq!(*shell.balloon_ids.borrow(), [first_id, first_id + 1]);
            assert!(!presenter.balloon_finished(&shell, &logger, first_id));
            assert!(presenter.balloon_finished(&shell, &logger, first_id + 1));
        }
    }

    #[test]
    fn failed_hide_leaves_the_active_balloon_until_the_shell_completes_it() {
        let logger = Logger::open_or_degraded(None);
        let shell = FakeShell::default();
        let presenter = Presentation::default();
        presenter.refresh(
            &shell,
            &logger,
            lost_monitors(&["first", "second"]),
            Refresh::StateChanged,
        );
        let first_id = shell.balloon_ids.borrow()[0];
        shell.hide_fails.set(true);
        let second = lost_monitors(&["second"]);
        presenter.refresh(&shell, &logger, second.clone(), Refresh::StateChanged);
        assert_eq!(*shell.balloon_ids.borrow(), [first_id]);
        assert!(presenter.balloon_finished(&shell, &logger, first_id));
        presenter.refresh(&shell, &logger, second, Refresh::StateChanged);
        assert_eq!(*shell.balloon_ids.borrow(), [first_id, first_id + 1]);
    }

    #[test]
    fn transient_loss_alert_removal_does_not_replay_the_balloon() {
        let logger = Logger::open_or_degraded(None);
        let shell = FakeShell::default();
        let presenter = Presentation::default();
        let lost = lost_monitors(&["first"]);
        presenter.refresh(&shell, &logger, lost.clone(), Refresh::StateChanged);
        presenter.refresh(&shell, &logger, lost_monitors(&[]), Refresh::StateChanged);
        presenter.refresh(&shell, &logger, lost.clone(), Refresh::StateChanged);
        presenter.refresh(&shell, &logger, lost, Refresh::TaskbarCreated);
        assert_eq!(shell.balloon_ids.borrow().len(), 1);
    }
}
