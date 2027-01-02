//! Error categories and exit codes for `pt-build`.
//!
//! Exit codes:
//! - `0`: success.
//! - `1`: refusal or ordinary failure.
//! - `2`: invalid command-line usage.
//! - `4`: `AppData` virtualization probe failed or detected redirection (ADR 0047 §5).
//! - `5`: Windows blocked a program needed by the build (ADR 0046 §2).

use std::fmt;
use std::io;
use std::process::{ExitCode, ExitStatus};

pub(crate) type BuildResult<T> = std::result::Result<T, Failure>;

/// Exit code when the `AppData` virtualization probe refuses to continue.
pub(crate) const EXIT_APPDATA: u8 = 4;
/// Exit code when Windows blocks a program needed by `pt-build` or one of its children.
pub(crate) const EXIT_BLOCKED: u8 = 5;

/// Win32 error codes returned when Windows blocks executing or opening a program by policy,
/// code integrity, or antimalware scanning. Ordinary errors such as `ERROR_FILE_NOT_FOUND` (2) or
/// `ERROR_ACCESS_DENIED` (5) are deliberately excluded.
pub(crate) const BLOCKED_WIN32_CODES: &[(i32, &str)] = &[
    (225, "ERROR_VIRUS_INFECTED"),
    (226, "ERROR_VIRUS_DELETED"),
    (577, "ERROR_INVALID_IMAGE_HASH"),
    (786, "ERROR_ACCESS_DISABLED_NO_SAFER_UI_BY_POLICY"),
    (1260, "ERROR_ACCESS_DISABLED_BY_POLICY"),
    (4551, "ERROR_SYSTEM_INTEGRITY_POLICY_VIOLATION"),
];

/// HRESULT / NTSTATUS values reported when Windows blocks a program from running or loading.
const BLOCKED_HEX_CODES: &[(i32, &str)] = &[
    (0x8007_00E1_u32 as i32, "0x800700e1"),
    (0x8007_00E2_u32 as i32, "0x800700e2"),
    (0x8007_0241_u32 as i32, "0x80070241"),
    (0x8007_0312_u32 as i32, "0x80070312"),
    (0x8007_04EC_u32 as i32, "0x800704ec"),
    (0x8007_11C7_u32 as i32, "0x800711c7"),
    (0xC000_0428_u32 as i32, "0xc0000428"),
];

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    Refused(String),
    AppData(&'static str),
    Blocked(String),
}

impl Failure {
    pub(crate) fn exit_code(&self) -> ExitCode {
        match self {
            Self::Refused(_) => ExitCode::from(1),
            Self::AppData(_) => ExitCode::from(EXIT_APPDATA),
            Self::Blocked(_) => ExitCode::from(EXIT_BLOCKED),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(reason) => f.write_str(reason),
            Self::AppData(code) => write!(
                f,
                "cannot verify a real AppData folder ({code}). Run this outside a packaged or redirected app host."
            ),
            Self::Blocked(detail) => write!(
                f,
                "Windows blocked a program needed for this build ({detail}). PowerTamer cannot run it when Windows security policies (such as Smart App Control or application control) block the file."
            ),
        }
    }
}

impl From<String> for Failure {
    fn from(reason: String) -> Self {
        Self::Refused(reason)
    }
}

impl From<&str> for Failure {
    fn from(reason: &str) -> Self {
        Self::Refused(reason.to_owned())
    }
}

/// Returns the matching Win32 code and constant name if `error` is a Windows policy/integrity/
/// antimalware execution block.
pub(crate) fn blocked_io_error(error: &io::Error) -> Option<(i32, &'static str)> {
    let raw = error.raw_os_error()?;
    BLOCKED_WIN32_CODES
        .iter()
        .copied()
        .find(|(code, _)| *code == raw)
}

/// Returns the matching hex code label if a process exit status is a blocked NTSTATUS/HRESULT.
pub(crate) fn blocked_exit_code(code: Option<i32>) -> Option<&'static str> {
    let code = code?;
    BLOCKED_HEX_CODES
        .iter()
        .find_map(|(known, label)| (*known == code).then_some(*label))
}

/// Scans child output for structured OS error markers emitted when a nested process (such as a
/// Cargo build script or proc-macro) is blocked by Windows.
pub(crate) fn blocked_in_text(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    for (code, label) in BLOCKED_WIN32_CODES {
        let marker = format!("(os error {code})");
        if lower.contains(&marker) {
            return Some(format!("{label} ({code})"));
        }
    }
    for (_, hex) in BLOCKED_HEX_CODES {
        if contains_bounded_hex(&lower, hex) {
            return Some((*hex).to_owned());
        }
    }
    None
}

fn contains_bounded_hex(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    let mut start = 0;
    while let Some(offset) = haystack[start..].find(needle) {
        let index = start + offset;
        let end = index + needle.len();
        let before_ok = index == 0 || !bytes[index - 1].is_ascii_hexdigit();
        let after_ok = end == bytes.len() || !bytes[end].is_ascii_hexdigit();
        if before_ok && after_ok {
            return true;
        }
        start = end;
    }
    false
}

/// Converts a failed process spawn/wait `io::Error` into `Failure::Blocked` or `Failure::Refused`.
pub(crate) fn spawn_error(name: &str, error: &io::Error) -> Failure {
    if let Some((code, label)) = blocked_io_error(error) {
        Failure::Blocked(format!("{name}: {label} ({code})"))
    } else {
        Failure::Refused(format!("{name} could not run: {error}"))
    }
}

/// Converts a non-zero child exit into `Failure::Blocked` or `Failure::Refused`.
pub(crate) fn exit_error(name: &str, status: ExitStatus, detail: &str) -> Failure {
    if let Some(label) = blocked_exit_code(status.code()) {
        return Failure::Blocked(format!("{name}: {label}"));
    }
    if let Some(label) = blocked_in_text(detail) {
        return Failure::Blocked(format!("{name}: {label}"));
    }
    let trimmed = detail.trim();
    if trimmed.is_empty() {
        Failure::Refused(format!("{name} failed ({status})"))
    } else {
        Failure::Refused(format!("{name} failed ({status}): {trimmed}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_only_policy_integrity_and_antimalware_codes() {
        for (code, label) in BLOCKED_WIN32_CODES {
            let err = io::Error::from_raw_os_error(*code);
            assert_eq!(blocked_io_error(&err), Some((*code, *label)));
            let failure = spawn_error("git", &err);
            assert!(matches!(failure, Failure::Blocked(_)), "{failure}");
            assert_eq!(failure.exit_code(), ExitCode::from(EXIT_BLOCKED));
        }
        for ordinary in [2, 3, 5, 32, 193] {
            let err = io::Error::from_raw_os_error(ordinary);
            assert_eq!(blocked_io_error(&err), None, "code {ordinary}");
            assert!(matches!(spawn_error("git", &err), Failure::Refused(_)));
        }
    }

    #[test]
    fn recognizes_structured_markers_without_false_positives() {
        assert_eq!(
            blocked_in_text(
                "error: could not execute process `build-script-build` (os error 4551)"
            ),
            Some("ERROR_SYSTEM_INTEGRITY_POLICY_VIOLATION (4551)".into())
        );
        assert_eq!(
            blocked_in_text("failed to load dll: (os error 1260)"),
            Some("ERROR_ACCESS_DISABLED_BY_POLICY (1260)".into())
        );
        assert_eq!(
            blocked_in_text("status 0xC0000428 while loading image"),
            Some("0xc0000428".into())
        );
        assert_eq!(
            blocked_in_text("hresult 0x800711C7"),
            Some("0x800711c7".into())
        );
        assert_eq!(
            blocked_exit_code(Some(0xC000_0428_u32 as i32)),
            Some("0xc0000428")
        );
        assert_eq!(blocked_exit_code(Some(1)), None);
        assert_eq!(blocked_exit_code(Some(101)), None);

        for innocent in [
            "error: expected `;` at line 4551",
            "issue #1260 is fixed",
            "note: (os error 45510)",
            "digest 0xc00004280abc",
            "not found (os error 2)",
            "access denied (os error 5)",
        ] {
            assert_eq!(blocked_in_text(innocent), None, "{innocent}");
        }
    }

    #[test]
    fn blocked_message_never_suggests_changing_smart_app_control() {
        let message =
            Failure::Blocked("cargo: ERROR_SYSTEM_INTEGRITY_POLICY_VIOLATION (4551)".to_owned())
                .to_string()
                .to_ascii_lowercase();
        assert!(message.contains("windows blocked a program"));
        for forbidden in [
            "disable",
            "turn off",
            "pause",
            "weaken",
            "bypass",
            "work around this",
            "change smart app control",
            "settings",
        ] {
            assert!(!message.contains(forbidden), "{forbidden} in {message}");
        }
    }

    #[test]
    fn appdata_message_is_path_free_and_names_appdata() {
        let message = Failure::AppData("root_mismatch").to_string();
        assert!(message.contains("AppData"));
        assert!(message.contains("root_mismatch"));
        assert_eq!(
            Failure::AppData("root_mismatch").exit_code(),
            ExitCode::from(EXIT_APPDATA)
        );
    }
}
