//! Install-local salt behind every serial, device path and EDID that PowerTamer stores
//! (ADR 0011 §2, storage and privacy).
//!
//! The salt is random, generated on this PC and never leaves it. Without it a stored hash matches
//! nothing, so losing the file makes stored evidence unusable rather than wrong. A file that
//! exists and cannot be read is left alone and reported: replacing it would silently drop
//! everything bound to it.

use crate::journal::codec::{CodecError, JsonValue, parse_json_document, req_str, req_u64};
use crate::journal::store::{temp_path_for, write_atomic_replace_file};
use crate::monitors::config::ConfigLoadError;
use crate::paths::monitors_salt_path;
use crate::updater::sha256::{Sha256, to_hex};
use std::io;
use std::path::Path;

pub(crate) const SCHEMA_VERSION: u64 = 1;

/// Random bytes mixed into every hash. Not `Debug`, so it cannot reach a log by accident.
#[derive(Clone)]
pub struct InstallSalt([u8; 32]);

/// A salted hash. It still links records of one install, so `{:?}` does not print it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SaltedHash([u8; 32]);

impl std::fmt::Debug for SaltedHash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SaltedHash(..)")
    }
}

impl InstallSalt {
    /// Reads the salt in `config_dir`, or creates it on first use. Call it only while holding the
    /// monitor-mutation gate (ADR 0011 §2): two concurrent first uses would create two salts.
    #[cfg(windows)]
    pub fn load_or_create(config_dir: &Path) -> Result<Self, ConfigLoadError> {
        Self::load_or_create_with(config_dir, system_random)
    }

    fn load_or_create_with(
        config_dir: &Path,
        random: impl FnOnce() -> io::Result<[u8; 32]>,
    ) -> Result<Self, ConfigLoadError> {
        let path = monitors_salt_path(config_dir);
        match std::fs::read_to_string(&path) {
            Ok(text) => return parse(&text).map(Self).map_err(ConfigLoadError::Corrupt),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_failure(&error)),
        }
        let create = || {
            let salt = random()?;
            std::fs::create_dir_all(config_dir)?;
            let text = format!(
                "{{\"schema_version\":{SCHEMA_VERSION},\"salt\":\"{}\"}}",
                to_hex(&salt)
            );
            write_atomic_replace_file(&path, &temp_path_for(&path), text.as_bytes())?;
            Ok(Self(salt))
        };
        create().map_err(|error| io_failure(&error))
    }

    #[cfg(test)]
    pub fn for_tests(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Hashes `parts` for one kind of value. The domain and the part lengths are hashed too, so
    /// values of different kinds, or split differently, never share a hash.
    pub fn hash(&self, domain: &str, parts: &[&[u8]]) -> io::Result<SaltedHash> {
        let mut hasher = Sha256::new()?;
        hasher.update(&self.0);
        for part in [domain.as_bytes()].iter().chain(parts) {
            hasher.update(&(part.len() as u64).to_le_bytes());
            hasher.update(part);
        }
        Ok(SaltedHash(hasher.finish()))
    }
}

fn io_failure(error: &io::Error) -> ConfigLoadError {
    ConfigLoadError::Io(error.raw_os_error().unwrap_or(-1))
}

fn parse(text: &str) -> Result<[u8; 32], CodecError> {
    let JsonValue::Object(root) = parse_json_document(text)? else {
        return Err(CodecError::Corrupt("root_not_object"));
    };
    let version = req_u64(&root, "schema_version")?;
    if version != SCHEMA_VERSION {
        return Err(CodecError::UnsupportedVersion(version));
    }
    let hex = req_str(&root, "salt")?;
    if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(CodecError::Corrupt("invalid_salt"));
    }
    let mut salt = [0; 32];
    for (byte, pair) in salt.iter_mut().zip(hex.as_bytes().as_chunks::<2>().0) {
        // Every pair holds two ASCII hex digits.
        *byte = pair.iter().fold(0, |value, &digit| {
            value << 4 | (digit as char).to_digit(16).unwrap_or(0) as u8
        });
    }
    Ok(salt)
}

#[cfg(windows)]
fn system_random() -> io::Result<[u8; 32]> {
    use windows_sys::Win32::Security::Cryptography::{
        BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
    };
    let mut bytes = [0u8; 32];
    // SAFETY: the buffer is writable for the length passed, and the system generator takes no
    // algorithm handle.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status < 0 {
        return Err(io::Error::other(format!(
            "BCryptGenRandom failed: {status:#x}"
        )));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "powertamer-monitor-salt-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn unused() -> io::Result<[u8; 32]> {
        panic!("an existing salt must be reused")
    }

    #[test]
    fn creates_the_salt_once_and_reuses_it() {
        let dir = temp_dir("reuse");
        let bytes: [u8; 32] = std::array::from_fn(|index| index as u8 * 7);
        let first = InstallSalt::load_or_create_with(&dir, || Ok(bytes)).unwrap();
        assert_eq!(first.0, bytes);
        let again = InstallSalt::load_or_create_with(&dir, unused).unwrap();
        assert_eq!(again.0, first.0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_damaged_or_newer_salt_file_is_reported_and_kept() {
        let dir = temp_dir("damaged");
        std::fs::create_dir_all(&dir).unwrap();
        let path = monitors_salt_path(&dir);
        let hex = "07".repeat(32);
        for text in [
            String::new(),
            format!(r#"{{"schema_version":2,"salt":"{hex}"}}"#),
            r#"{"schema_version":1}"#.to_string(),
            r#"{"schema_version":1,"salt":"0707"}"#.to_string(),
            format!(r#"{{"schema_version":1,"salt":"{}"}}"#, "zz".repeat(32)),
            format!(r#"{{"schema_version":1,"salt":"{}"}}"#, "+7".repeat(32)),
        ] {
            std::fs::write(&path, &text).unwrap();
            assert!(matches!(
                InstallSalt::load_or_create_with(&dir, unused),
                Err(ConfigLoadError::Corrupt(_))
            ));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failed_random_source_creates_nothing() {
        let dir = temp_dir("random");
        let result = InstallSalt::load_or_create_with(&dir, || Err(io::Error::other("no random")));
        assert!(matches!(result, Err(ConfigLoadError::Io(_))));
        assert!(!monitors_salt_path(&dir).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hashes_depend_on_the_salt_the_domain_and_the_split() {
        let salt = InstallSalt([1; 32]);
        let hash = |salt: &InstallSalt, domain, parts: &[&[u8]]| salt.hash(domain, parts).unwrap();
        let reference = hash(&salt, "serial", &[b"ab", b"c"]);
        assert!(reference == hash(&salt, "serial", &[b"ab", b"c"]));
        assert!(reference != hash(&InstallSalt([2; 32]), "serial", &[b"ab", b"c"]));
        assert!(reference != hash(&salt, "edid", &[b"ab", b"c"]));
        assert!(reference != hash(&salt, "serial", &[b"a", b"bc"]));
        assert_eq!(format!("{reference:?}"), "SaltedHash(..)");
    }

    #[cfg(windows)]
    #[test]
    fn windows_random_source_does_not_repeat() {
        assert_ne!(system_random().unwrap(), system_random().unwrap());
    }
}
