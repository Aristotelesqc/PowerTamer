use crate::tray::{AutostartItem, MenuAction, TrayState};

#[derive(Clone, PartialEq, Eq)]
pub(in crate::platform::tray) struct Item {
    pub(in crate::platform::tray) label: String,
    pub(in crate::platform::tray) action: Option<MenuAction>,
    pub(in crate::platform::tray) enabled: bool,
    pub(in crate::platform::tray) checked: Option<bool>,
    /// The icon shown before the label.
    pub(in crate::platform::tray) icon: Option<Icon>,
}

impl Item {
    pub(in crate::platform::tray) fn selection(&self) -> Option<MenuAction> {
        self.action.filter(|_| self.enabled)
    }
}

/// Menu icons, by ADR 0017's source order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::platform::tray) enum Icon {
    /// A Segoe Fluent Icons glyph, also present in Segoe MDL2 Assets.
    Glyph(u16),
    /// Fluent UI System Icons `drink_coffee`, a pre-rendered mask (owner decision on #63).
    Coffee,
}

fn icon(action: MenuAction) -> Icon {
    match action {
        MenuAction::OpenApp => Icon::Glyph(0xE8A7), // OpenInNewWindow.
        MenuAction::SetKeepAwake(_) => Icon::Coffee,
        MenuAction::OpenLogs => Icon::Glyph(0xE838), // FolderOpen.
        MenuAction::ToggleAutostart => Icon::Glyph(0xE7E8), // PowerButton: starts with Windows.
        MenuAction::Quit => Icon::Glyph(0xE711),     // Cancel, as in Windows 11 "Close window".
        #[cfg(powertamer_mock)]
        MenuAction::LaunchMockConformance => Icon::Glyph(0xE943), // Code.
        #[cfg(powertamer_mock)]
        MenuAction::LaunchMockExploratory => Icon::Glyph(0xE890), // View.
        #[cfg(powertamer_mock)]
        MenuAction::MockTogglePause => Icon::Glyph(0xE769), // Pause.
        #[cfg(powertamer_mock)]
        MenuAction::MockToggleAway => Icon::Glyph(0xE708), // QuietHours (Moon).
        #[cfg(powertamer_mock)]
        MenuAction::MockToggleDrowsy => Icon::Glyph(0xEBB8), // MobBatterySaver2.
        #[cfg(powertamer_mock)]
        MenuAction::MockSwitchLocale => Icon::Glyph(0xE774), // Globe.
        #[cfg(powertamer_mock)]
        MenuAction::MockOpenSettings => Icon::Glyph(0xE713), // Settings.
    }
}

/// Status rows that only restate what the menu already shows: the core is running,
/// and the keep-awake check mark. The tooltip keeps them, since it has no check mark.
const CONFIRMATION_ONLY: [&str; 2] = ["tray-status-ready", "tray-status-keep-awake"];

#[derive(Clone, Copy, Default)]
pub(in crate::platform::tray) struct MenuNotices<'a> {
    pub(in crate::platform::tray) autostart: Option<&'a str>,
    pub(in crate::platform::tray) ui: Option<&'a str>,
    pub(in crate::platform::tray) mock: Option<&'a str>,
}

pub(in crate::platform::tray) fn items(
    state: &TrayState,
    has_logs_path: bool,
    autostart: AutostartItem,
    notices: MenuNotices<'_>,
    developer_mode: bool,
    text: impl Fn(&str, Option<&str>) -> String,
) -> Vec<Item> {
    #[cfg(not(powertamer_mock))]
    let _ = developer_mode;

    let status = state
        .status_lines_where(&text, |key| !CONFIRMATION_ONLY.contains(&key))
        .into_iter()
        .map(|label| Item {
            label: label.replace('&', "&&"),
            action: None,
            enabled: false,
            checked: None,
            icon: None,
        });
    #[cfg(powertamer_mock)]
    let mock_status = notices.mock.filter(|_| developer_mode);
    #[cfg(not(powertamer_mock))]
    let mock_status: Option<&str> = {
        let _ = notices.mock;
        None
    };
    let autostart_status = notices
        .autostart
        .into_iter()
        .chain(autostart.status_key().filter(|key| {
            notices.autostart != Some("tray-status-autostart-pending")
                && notices.autostart != Some(*key)
        }))
        .chain(notices.ui)
        .chain(mock_status)
        .map(|key| Item {
            label: text(key, None),
            action: None,
            enabled: false,
            checked: None,
            icon: None,
        });
    let base = MenuAction::all(state.keep_awake_enabled);
    #[cfg(powertamer_mock)]
    let actions: Vec<MenuAction> = if developer_mode {
        base[..base.len() - 1]
            .iter()
            .copied()
            .chain(MenuAction::mock_launch_actions())
            .chain(std::iter::once(MenuAction::Quit))
            .collect()
    } else {
        base.to_vec()
    };
    #[cfg(not(powertamer_mock))]
    let actions = base;
    let commands = actions.into_iter().map(|action| {
        let (key, enabled, checked) = match action {
            MenuAction::OpenApp => (action.key(), true, None),
            MenuAction::SetKeepAwake(_) => (
                action.key(),
                state.can_toggle_keep_awake,
                Some(state.keep_awake_enabled),
            ),
            MenuAction::OpenLogs => (action.key(), has_logs_path, None),
            MenuAction::ToggleAutostart => (
                action.key(),
                autostart.action().is_some(),
                Some(autostart.checked()),
            ),
            #[cfg(powertamer_mock)]
            MenuAction::LaunchMockConformance | MenuAction::LaunchMockExploratory => {
                (action.key(), true, None)
            }
            MenuAction::Quit => (action.key(), true, None),
            #[cfg(powertamer_mock)]
            MenuAction::MockTogglePause
            | MenuAction::MockToggleAway
            | MenuAction::MockToggleDrowsy
            | MenuAction::MockSwitchLocale
            | MenuAction::MockOpenSettings => (action.key(), false, None),
        };
        Item {
            label: text(key, None),
            action: Some(action),
            enabled,
            checked,
            icon: Some(icon(action)),
        }
    });
    status.chain(autostart_status).chain(commands).collect()
}

#[cfg(powertamer_mock)]
pub(in crate::platform::tray) fn mock_items(
    state: &TrayState,
    paused: bool,
    override_away: bool,
    override_drowsy: bool,
    autostart_enabled: bool,
    tier_key: &'static str,
    text: impl Fn(&str) -> String,
) -> Vec<Item> {
    let tier_row = std::iter::once(Item {
        label: text(tier_key),
        action: None,
        enabled: false,
        checked: None,
        icon: None,
    });
    let status = state
        .status_keys()
        .into_iter()
        .flatten()
        .filter(|key| !CONFIRMATION_ONLY.contains(key))
        .map(|key| Item {
            label: text(key),
            action: None,
            enabled: false,
            checked: None,
            icon: None,
        });
    let commands = MenuAction::mock_all(state.keep_awake_enabled).map(|action| {
        let (enabled, checked) = match action {
            MenuAction::SetKeepAwake(_) => (true, Some(state.keep_awake_enabled)),
            MenuAction::MockTogglePause => (true, Some(paused)),
            MenuAction::MockToggleAway => (true, Some(override_away)),
            MenuAction::MockToggleDrowsy => (true, Some(override_drowsy)),
            MenuAction::MockSwitchLocale => (true, None),
            // Mock stays isolated from real logs on disk (ADR 0018 §4).
            MenuAction::OpenLogs => (false, None),
            MenuAction::ToggleAutostart => (true, Some(autostart_enabled)),
            MenuAction::MockOpenSettings | MenuAction::Quit => (true, None),
            MenuAction::OpenApp
            | MenuAction::LaunchMockConformance
            | MenuAction::LaunchMockExploratory => (false, None),
        };
        Item {
            label: text(action.key()),
            action: Some(action),
            enabled,
            checked,
            icon: Some(icon(action)),
        }
    });
    tier_row.chain(status).chain(commands).collect()
}

pub(in crate::platform::tray) enum Direction {
    Next,
    Previous,
    First,
    Last,
}

pub(in crate::platform::tray) fn navigate(
    items: &[Item],
    focused: Option<usize>,
    direction: Direction,
) -> Option<usize> {
    let len = items.len();
    if len == 0 {
        return None;
    }
    let (first, backward) = match direction {
        Direction::Next => (focused.map_or(0, |index| (index + 1) % len), false),
        Direction::Previous => (focused.map_or(len, |index| index + len) - 1, true),
        Direction::First => (0, false),
        Direction::Last => (len.saturating_sub(1), true),
    };
    (0..len)
        .map(|offset| {
            if backward {
                (first + len - offset) % len
            } else {
                (first + offset) % len
            }
        })
        .find(|&index| items[index].enabled)
}

/// Win32 ampersand syntax. Keep the raw string for DrawText and the native menu.
pub(in crate::platform::tray) fn label_parts(raw: &str) -> (String, Option<char>) {
    let mut name = String::new();
    let mut access_key = None;
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch != '&' {
            name.push(ch);
        } else if let Some(next) = chars.next() {
            if next != '&' && access_key.is_none() {
                access_key = Some(next);
            }
            name.push(next);
        }
    }
    (name, access_key)
}

pub(in crate::platform::tray) fn access_key(
    items: &[Item],
    focused: Option<usize>,
    key: char,
) -> Option<(usize, bool)> {
    let mut matches = items.iter().enumerate().filter(|(_, item)| {
        item.enabled
            && label_parts(&item.label)
                .1
                .is_some_and(|ch| ch.to_lowercase().eq(key.to_lowercase()))
    });
    let (first, _) = matches.next()?;
    let Some((second, _)) = matches.next() else {
        return Some((first, true));
    };
    // Duplicate mnemonics cycle among matches, leaving invocation to Enter or Space.
    let next = focused.map_or(first, |index| {
        [first, second]
            .into_iter()
            .chain(matches.map(|(index, _)| index))
            .find(|&candidate| candidate > index)
            .unwrap_or(first)
    });
    Some((next, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tray::MonitorStatus;

    #[cfg(powertamer_mock)]
    #[test]
    fn mock_menu_groups_simulation_after_product_commands_and_ends_with_quit() {
        let actions = MenuAction::mock_all(false);
        assert_eq!(
            actions[3..],
            [
                MenuAction::MockOpenSettings,
                MenuAction::MockTogglePause,
                MenuAction::MockToggleAway,
                MenuAction::MockToggleDrowsy,
                MenuAction::MockSwitchLocale,
                MenuAction::Quit,
            ]
        );
    }

    #[test]
    fn menu_preserves_status_order_actions_and_check_state() {
        let state = TrayState::from_core(MonitorStatus::default(), false, true, false);
        let unknown = AutostartItem::default();
        let rows = items(
            &state,
            false,
            unknown,
            MenuNotices {
                autostart: unknown.status_key(),
                ..MenuNotices::default()
            },
            false,
            |key, _| key.to_owned(),
        );
        assert_eq!(
            rows.iter()
                .take_while(|row| row.action.is_none())
                .map(|row| row.label.as_str())
                .collect::<Vec<_>>(),
            [
                "tray-status-keep-awake-inactive",
                "tray-status-autostart-unknown",
            ]
        );
        assert_eq!(
            rows.iter().filter_map(|row| row.action).collect::<Vec<_>>(),
            MenuAction::all(state.keep_awake_enabled)
        );
        assert!(rows[2].enabled);
        assert_eq!(rows[3].checked, Some(true));
        assert_eq!(rows[5].checked, Some(false));
        assert!(rows[..2].iter().all(|row| !row.enabled));
        assert!(rows[3..6].iter().all(|row| !row.enabled));
        assert!(rows[6].enabled);

        let degraded = TrayState::from_core(
            MonitorStatus {
                journal_degraded: true,
                ..MonitorStatus::default()
            },
            false,
            false,
            true,
        );
        let rows = items(
            &degraded,
            true,
            unknown,
            MenuNotices {
                autostart: Some("tray-status-autostart-pending"),
                ui: Some("tray-status-ui-launch-failed"),
                ..MenuNotices::default()
            },
            false,
            |key, _| key.to_owned(),
        );
        assert_eq!(rows[1].label, "tray-status-autostart-pending");
        assert_eq!(rows[2].label, "tray-status-ui-launch-failed");
        assert_eq!(rows[0].label, "tray-status-journal-degraded");
        assert_eq!(
            rows.iter()
                .skip(3)
                .map(|row| row.label.as_str())
                .collect::<Vec<_>>(),
            [
                "tray-open-app",
                "tray-keep-awake",
                "tray-open-logs",
                "tray-autostart",
                "tray-quit"
            ]
        );
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn developer_mode_gates_mock_launchers_in_real_menu() {
        let state = TrayState::from_core(MonitorStatus::default(), false, false, true);
        let unknown = AutostartItem::default();
        let without_dev = items(
            &state,
            false,
            unknown,
            MenuNotices {
                mock: Some("tray-mock-status-launch-failed"),
                ..MenuNotices::default()
            },
            false,
            |key, _| key.to_owned(),
        );
        assert!(
            !without_dev
                .iter()
                .any(|row| row.label == "tray-mock-status-launch-failed")
        );
        assert_eq!(
            without_dev
                .iter()
                .filter_map(|row| row.action)
                .collect::<Vec<_>>(),
            MenuAction::all(false)
        );
        let with_dev = items(
            &state,
            false,
            unknown,
            MenuNotices {
                mock: Some("tray-mock-status-launch-failed"),
                ..MenuNotices::default()
            },
            true,
            |key, _| key.to_owned(),
        );
        assert!(
            with_dev
                .iter()
                .any(|row| row.action.is_none() && row.label == "tray-mock-status-launch-failed")
        );
        let actions: Vec<_> = with_dev.iter().filter_map(|row| row.action).collect();
        assert_eq!(
            actions,
            [
                MenuAction::OpenApp,
                MenuAction::SetKeepAwake(true),
                MenuAction::OpenLogs,
                MenuAction::ToggleAutostart,
                MenuAction::LaunchMockConformance,
                MenuAction::LaunchMockExploratory,
                MenuAction::Quit,
            ]
        );
        let mut icons: Vec<_> = with_dev
            .iter()
            .filter_map(|row| row.action.and(row.icon))
            .collect();
        assert_eq!(icons.len(), actions.len());
        icons.sort_unstable();
        icons.dedup();
        assert_eq!(icons.len(), actions.len());
    }

    #[test]
    fn commands_have_distinct_icons_and_status_rows_have_none() {
        let state = TrayState::from_core(MonitorStatus::default(), false, true, false);
        let unknown = AutostartItem::default();
        let rows = items(
            &state,
            true,
            unknown,
            MenuNotices {
                autostart: unknown.status_key(),
                ..MenuNotices::default()
            },
            false,
            |key, _| key.to_owned(),
        );
        assert!(
            rows.iter()
                .filter(|row| row.action.is_none())
                .all(|row| row.icon.is_none())
        );
        let mut icons: Vec<_> = rows
            .iter()
            .filter_map(|row| row.action.and(row.icon))
            .collect();
        assert_eq!(icons.len(), MenuAction::all(false).len());
        icons.sort_unstable();
        icons.dedup();
        assert_eq!(icons.len(), MenuAction::all(false).len());
    }

    #[test]
    fn navigation_wraps_and_skips_disabled_items() {
        let state = TrayState::from_core(MonitorStatus::default(), false, false, true);
        let rows = items(
            &state,
            false,
            AutostartItem::default(),
            MenuNotices::default(),
            false,
            |key, _| key.to_owned(),
        );
        assert_eq!(navigate(&rows, None, Direction::First), Some(1));
        assert_eq!(navigate(&rows, None, Direction::Last), Some(5));
        assert_eq!(navigate(&rows, Some(5), Direction::Next), Some(1));
        assert_eq!(navigate(&rows, Some(1), Direction::Next), Some(2));
        assert_eq!(navigate(&rows, Some(2), Direction::Next), Some(5));
        assert_eq!(navigate(&rows, Some(1), Direction::Previous), Some(5));
        assert_eq!(navigate(&rows, None, Direction::Previous), Some(5));
        assert_eq!(navigate(&[], None, Direction::Next), None);
    }

    #[test]
    fn access_keys_ignore_escaped_ampersands_and_disabled_items() {
        let labels = ["&& &É", "&Encore", "&École", "&Étude"];
        let rows: Vec<_> = labels
            .into_iter()
            .enumerate()
            .map(|(index, label)| Item {
                label: label.to_owned(),
                action: Some(MenuAction::Quit),
                enabled: index != 2,
                checked: None,
                icon: None,
            })
            .collect();
        assert_eq!(label_parts(labels[0]), ("& É".to_owned(), Some('É')));
        assert_eq!(access_key(&rows, None, 'e'), Some((1, true)));
        assert_eq!(access_key(&rows, None, 'é'), Some((0, false)));
        assert_eq!(access_key(&rows, Some(0), 'é'), Some((3, false)));
        assert_eq!(access_key(&rows, Some(3), 'é'), Some((0, false)));
        assert_eq!(access_key(&rows[2..3], None, 'é'), None);
    }
}
