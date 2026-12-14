#![cfg(powertamer_mock)]

use tauri::{App, Manager, WebviewWindow};
use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, DestroyIcon, GetSystemMetrics, HICON, ICON_BIG, ICON_SMALL,
    LR_DEFAULTCOLOR, SM_CXICON, SM_CXSMICON, SendMessageW, WM_SETICON,
};

pub(crate) fn set_app_id(key: &str) -> Result<(), i32> {
    let app_id: Vec<u16> = key.encode_utf16().chain([0]).collect();
    // SAFETY: `app_id` is NUL-terminated UTF-16 and is set before creating any window.
    let status = unsafe { SetCurrentProcessExplicitAppUserModelID(app_id.as_ptr()) };
    if status < 0 { Err(status) } else { Ok(()) }
}

const APP_MOCK_SIZES: &[(i32, &[u8])] = &[
    (
        16,
        include_bytes!("../../../../assets/icons/generated/app-mock/app-mock-16.png"),
    ),
    (
        20,
        include_bytes!("../../../../assets/icons/generated/app-mock/app-mock-20.png"),
    ),
    (
        24,
        include_bytes!("../../../../assets/icons/generated/app-mock/app-mock-24.png"),
    ),
    (
        32,
        include_bytes!("../../../../assets/icons/generated/app-mock/app-mock-32.png"),
    ),
    (
        48,
        include_bytes!("../../../../assets/icons/generated/app-mock/app-mock-48.png"),
    ),
    (
        64,
        include_bytes!("../../../../assets/icons/generated/app-mock/app-mock-64.png"),
    ),
    (
        96,
        include_bytes!("../../../../assets/icons/generated/app-mock/app-mock-96.png"),
    ),
];

pub(crate) struct MockWindowIcons {
    small: HICON,
    big: HICON,
}

// SAFETY: `HICON` handles are immutable GDI user resources destroyed once on Drop.
unsafe impl Send for MockWindowIcons {}
// SAFETY: `HICON` handles are read-only once created.
unsafe impl Sync for MockWindowIcons {}

impl Drop for MockWindowIcons {
    fn drop(&mut self) {
        // SAFETY: Both handles were created via `CreateIconFromResourceEx`.
        unsafe {
            if !self.small.is_null() {
                DestroyIcon(self.small);
            }
            if !self.big.is_null() {
                DestroyIcon(self.big);
            }
        }
    }
}

fn select_mock_png(target: i32) -> (i32, &'static [u8]) {
    APP_MOCK_SIZES
        .iter()
        .copied()
        .find(|&(size, _)| size >= target)
        .unwrap_or_else(|| *APP_MOCK_SIZES.last().unwrap())
}

fn create_icon_from_png(size: i32, png: &[u8]) -> Result<HICON, &'static str> {
    // SAFETY: `png` points to static PNG bytes for `CreateIconFromResourceEx` (Vista+ PNG support).
    let icon = unsafe {
        CreateIconFromResourceEx(
            png.as_ptr(),
            png.len() as u32,
            1,
            0x0003_0000,
            size,
            size,
            LR_DEFAULTCOLOR,
        )
    };
    if icon.is_null() {
        Err("mock_icon_decode_failed")
    } else {
        Ok(icon)
    }
}

pub(crate) fn apply(app: &App, window: &WebviewWindow) -> Result<(), Box<dyn std::error::Error>> {
    let hwnd = window.hwnd()?.0 as HWND;
    // SAFETY: `GetSystemMetrics` reads current shell icon dimensions.
    let (small_target, big_target) =
        unsafe { (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CXICON)) };
    let (small_size, small_png) = select_mock_png(small_target.max(16));
    let (big_size, big_png) = select_mock_png(big_target.max(32));

    let small = create_icon_from_png(small_size, small_png)?;
    let big = match create_icon_from_png(big_size, big_png) {
        Ok(icon) => icon,
        Err(err) => {
            // SAFETY: Clean up `small` before returning if `big` fails.
            unsafe { DestroyIcon(small) };
            return Err(err.into());
        }
    };

    // SAFETY: `hwnd` is the live Tauri window; `WM_SETICON` expects `HICON` handles that stay
    // alive via `MockWindowIcons` managed by Tauri until shutdown.
    unsafe {
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, small as LPARAM);
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, big as LPARAM);
    }
    app.manage(MockWindowIcons { small, big });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_smallest_matching_or_larger_mock_png() {
        assert_eq!(select_mock_png(16).0, 16);
        assert_eq!(select_mock_png(24).0, 24);
        assert_eq!(select_mock_png(32).0, 32);
        assert_eq!(select_mock_png(48).0, 48);
        assert_eq!(select_mock_png(128).0, 96);
    }

    #[test]
    fn windows_decodes_embedded_mock_app_pngs_into_hicons() {
        for &(size, png) in APP_MOCK_SIZES {
            let icon = create_icon_from_png(size, png)
                .unwrap_or_else(|err| panic!("failed at {size}px: {err}"));
            assert!(!icon.is_null());
            // SAFETY: Test owns this temporary icon.
            unsafe { DestroyIcon(icon) };
        }
    }
}
