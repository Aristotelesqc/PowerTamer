use std::ptr::null_mut;

use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

pub const MINIMUM: [u32; 4] = [135, 0, 0, 0];

pub fn is_supported(version: &str) -> bool {
    let mut segments = version.split_whitespace().next().unwrap_or("").split('.');
    let mut parts = [0; 4];
    for part in &mut parts {
        let Some(parsed) = segments.next().and_then(|segment| segment.parse().ok()) else {
            return false;
        };
        *part = parsed;
    }
    segments.next().is_none() && parts >= MINIMUM
}

pub fn show_error(title: &str, message: &str) {
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let message: Vec<u16> = message.encode_utf16().chain([0]).collect();
    // SAFETY: Both strings are NUL-terminated and live until the modal call returns.
    unsafe {
        MessageBoxW(
            null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        )
    };
}

#[cfg(test)]
mod tests {
    use super::is_supported;

    #[test]
    fn compares_the_runtime_against_the_floor() {
        assert!(!is_supported("134.9.9999.999"));
        assert!(is_supported("135.0.0.0"));
        assert!(is_supported("158.0.4370.45"));
    }

    #[test]
    fn rejects_unrecognized_versions() {
        for version in ["", "unknown", "135.0", "135.0.0.0.0", "135.a.0.0"] {
            assert!(!is_supported(version), "{version}");
        }
    }

    #[test]
    fn ignores_preview_channel_suffixes() {
        assert!(is_supported("135.0.0.0 beta"));
        assert!(is_supported(" 137.0.1.2 canary "));
        assert!(!is_supported("134.9.9999.999 dev"));
        assert!(!is_supported("135.0.0 beta"));
    }
}
