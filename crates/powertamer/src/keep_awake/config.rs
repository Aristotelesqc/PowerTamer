//! Offline keep-awake preference stored under the core config lock.

use crate::journal::codec::{CodecError, JsonValue, parse_json_document, req_bool, req_u64};
use crate::journal::store::{temp_path_for, write_atomic_replace_file};
use std::io;
use std::path::Path;

const SCHEMA_VERSION: u64 = 1;

pub fn load(path: &Path) -> io::Result<bool> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            parse(&text).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err.as_str()))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

fn parse(text: &str) -> Result<bool, CodecError> {
    let JsonValue::Object(fields) = parse_json_document(text)? else {
        return Err(CodecError::Corrupt("root_not_object"));
    };
    let version = req_u64(&fields, "schema_version")?;
    if version != SCHEMA_VERSION {
        return Err(CodecError::UnsupportedVersion(version));
    }
    req_bool(&fields, "enabled")
}

pub fn save(path: &Path, enabled: bool) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let json = format!(r#"{{"schema_version":{SCHEMA_VERSION},"enabled":{enabled}}}"#);
    write_atomic_replace_file(path, &temp_path_for(path), json.as_bytes())
}

/// The running core holds its shared config lease. This second lock serializes
/// read/modify/write among running sessions that share a configuration directory.
pub fn toggle_live(
    path: &Path,
    lock: &dyn crate::gate::ConfigLock,
    current: bool,
) -> io::Result<bool> {
    let _lease = lock.try_acquire_exclusive().map_err(|error| match error {
        crate::gate::GateError::AlreadyHeld => io::Error::from(io::ErrorKind::WouldBlock),
        crate::gate::GateError::IoError { code } => io::Error::from_raw_os_error(code as i32),
    })?;
    load(path)?;
    let enabled = !current;
    save(path, enabled)?;
    Ok(enabled)
}
