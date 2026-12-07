//! Offline keep-awake preference stored under the core config lock.

use crate::clock::{Clock, SystemClock};
use crate::journal::codec::{CodecError, JsonValue, parse_json_document, req_bool, req_u64};
use crate::journal::store::{
    AtomicReplaceError, quarantine_path_for, temp_path_for, write_atomic_replace_file_tracked,
};
use std::io::{self, Write as _};
use std::path::Path;

const SCHEMA_VERSION: u64 = 1;
const UTF8_BOM: &[u8] = &[0xef, 0xbb, 0xbf];

pub fn load(path: &Path) -> io::Result<bool> {
    load_preference(path).map(Option::unwrap_or_default)
}

pub(crate) fn load_preference(path: &Path) -> io::Result<Option<bool>> {
    match std::fs::read(path) {
        Ok(bytes) => parse_bytes(&bytes)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err.as_str())),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

fn parse_bytes(bytes: &[u8]) -> Result<Option<bool>, CodecError> {
    let text = std::str::from_utf8(bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes))
        .map_err(|_| CodecError::Corrupt("invalid_utf8"))?;
    parse(text)
}

pub(crate) enum PrepareEditError {
    Read,
    UnsupportedVersion,
    Backup(io::Error),
}

/// Called with the exclusive config lock. Preserve the original bytes before any replacement.
pub(crate) fn backup_before_edit(path: &Path) -> Result<Option<String>, PrepareEditError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(PrepareEditError::Read),
    };
    match parse_bytes(&bytes) {
        Ok(_) if !bytes.starts_with(UTF8_BOM) => return Ok(None),
        Err(CodecError::UnsupportedVersion(_)) => return Err(PrepareEditError::UnsupportedVersion),
        _ => {}
    }
    write_backup(path, &bytes, &SystemClock::new().now_utc_compact())
        .map(Some)
        .map_err(PrepareEditError::Backup)
}

fn write_backup(path: &Path, bytes: &[u8], timestamp: &str) -> io::Result<String> {
    for index in 0..128 {
        let suffix = if index == 0 {
            timestamp.to_owned()
        } else {
            format!("{timestamp}-{index}")
        };
        let backup = quarantine_path_for(path, &CodecError::Corrupt("offline_repair"), &suffix);
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&backup)
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = std::fs::remove_file(&backup);
            return Err(error);
        }
        return Ok(suffix);
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "backup_name_exhausted",
    ))
}

fn parse(text: &str) -> Result<Option<bool>, CodecError> {
    let JsonValue::Object(fields) = parse_json_document(text)? else {
        return Err(CodecError::Corrupt("root_not_object"));
    };
    let version = req_u64(&fields, "schema_version")?;
    if version != SCHEMA_VERSION {
        return Err(CodecError::UnsupportedVersion(version));
    }
    let enabled = req_bool(&fields, "enabled")?;
    // Older readers ignore this marker and still read the disabled default.
    Ok(
        (enabled || !matches!(fields.get("inherited"), Some(JsonValue::Bool(true))))
            .then_some(enabled),
    )
}

pub fn save(path: &Path, enabled: bool) -> io::Result<()> {
    save_preference(path, Some(enabled), || Ok(())).map_err(Into::into)
}

pub(crate) fn save_preference(
    path: &Path,
    preference: Option<bool>,
    before_replace: impl FnOnce() -> io::Result<()>,
) -> Result<(), AtomicReplaceError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(AtomicReplaceError::BeforeReplace)?;
    }
    let json = match preference {
        Some(enabled) => format!(r#"{{"schema_version":{SCHEMA_VERSION},"enabled":{enabled}}}"#),
        None => {
            format!(r#"{{"schema_version":{SCHEMA_VERSION},"enabled":false,"inherited":true}}"#)
        }
    };
    write_atomic_replace_file_tracked(path, &temp_path_for(path), json.as_bytes(), before_replace)
}

/// The running core holds its shared config lease. This second lock serializes
/// read/modify/write among running sessions that share a configuration directory.
#[cfg(test)]
pub fn toggle_live(path: &Path, lock: &dyn crate::gate::ConfigLock) -> io::Result<bool> {
    let _lease = lock.try_acquire_exclusive().map_err(|error| match error {
        crate::gate::GateError::AlreadyHeld => io::Error::from(io::ErrorKind::WouldBlock),
        crate::gate::GateError::IoError { code } => io::Error::from_raw_os_error(code as i32),
    })?;
    let enabled = !load(path)?;
    save(path, enabled)?;
    Ok(enabled)
}
