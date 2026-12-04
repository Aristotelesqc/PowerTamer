//! Private messages for the core window and its shell callbacks.

use windows_sys::Win32::UI::WindowsAndMessaging::WM_APP;

pub const WM_APP_SYNC_LOCK_TIMER: u32 = WM_APP + 1;
pub const WM_APP_SYNC_RESTORE_TIMER: u32 = WM_APP + 2;
pub const WM_APP_TRAY_STATUS: u32 = WM_APP + 3;
pub const WM_APP_TRAY_APPEARANCE: u32 = WM_APP + 4;
// Offset 5 is reserved for the tray menu-ready message in #103.
pub const WM_APP_KEEP_AWAKE_LANGUAGE: u32 = WM_APP + 6;
pub const WM_TRAY_CALLBACK: u32 = WM_APP + 7;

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
            WM_APP + 5,
            WM_APP_KEEP_AWAKE_LANGUAGE,
            WM_TRAY_CALLBACK,
        ];
        assert_eq!(ids.into_iter().collect::<HashSet<_>>().len(), ids.len());
    }

    #[test]
    fn restore_message_uses_its_reserved_offset_and_timer_ids_are_unique() {
        use crate::platform::window::{
            TIMER_ID_LEASE_STABILIZE, TIMER_ID_LOCK_DEADLINE, TIMER_ID_RESTORE_FOLLOWUP,
            TIMER_ID_STARTUP_RECONCILE,
        };

        assert_eq!(WM_APP_SYNC_RESTORE_TIMER, WM_APP + 2);
        let ids = [
            TIMER_ID_LOCK_DEADLINE,
            TIMER_ID_STARTUP_RECONCILE,
            TIMER_ID_LEASE_STABILIZE,
            TIMER_ID_RESTORE_FOLLOWUP,
        ];
        assert_eq!(ids.into_iter().collect::<HashSet<_>>().len(), ids.len());
    }
}
