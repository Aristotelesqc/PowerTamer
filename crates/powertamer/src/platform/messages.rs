//! Private messages for the core window and its shell callbacks.

use windows_sys::Win32::UI::WindowsAndMessaging::WM_APP;

pub const WM_APP_SYNC_LOCK_TIMER: u32 = WM_APP + 1;
// Offset 2 is reserved for the monitor restore timer in #96.
pub const WM_APP_TRAY_STATUS: u32 = WM_APP + 3;
pub const WM_APP_TRAY_APPEARANCE: u32 = WM_APP + 4;
pub const WM_APP_TRAY_MENU_READY: u32 = WM_APP + 5;
pub const WM_APP_KEEP_AWAKE_LANGUAGE: u32 = WM_APP + 6;
pub const WM_TRAY_CALLBACK: u32 = WM_APP + 7;
pub const WM_APP_AUTOSTART_CHANGED: u32 = WM_APP + 8;

// Win32 one-shot timer IDs owned by the hidden core window.
pub const TIMER_ID_LOCK_DEADLINE: usize = 1;
pub const TIMER_ID_STARTUP_RECONCILE: usize = 2;
pub const TIMER_ID_LEASE_STABILIZE: usize = 3;
// ID 4 is reserved for the monitor restore follow-up in #96.
pub const TIMER_ID_TRAY_MENU: usize = 5;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn private_message_ids_are_unique_including_reserved_ids() {
        let ids = [
            WM_APP_SYNC_LOCK_TIMER,
            WM_APP + 2,
            WM_APP_TRAY_STATUS,
            WM_APP_TRAY_APPEARANCE,
            WM_APP_TRAY_MENU_READY,
            WM_APP_KEEP_AWAKE_LANGUAGE,
            WM_TRAY_CALLBACK,
            WM_APP_AUTOSTART_CHANGED,
        ];
        assert_eq!(ids.into_iter().collect::<HashSet<_>>().len(), ids.len());
    }

    #[test]
    fn timer_ids_are_unique_including_reserved_ids() {
        let ids = [
            TIMER_ID_LOCK_DEADLINE,
            TIMER_ID_STARTUP_RECONCILE,
            TIMER_ID_LEASE_STABILIZE,
            4, // Restore follow-up (#96).
            TIMER_ID_TRAY_MENU,
        ];
        assert_eq!(ids.into_iter().collect::<HashSet<_>>().len(), ids.len());
    }
}
