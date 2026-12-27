//! The schema versions of the data on disk, which a target build must be able to read
//! (ADR 0009 §3, "Universal schema compatibility checks").

use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;

use super::manifest::UpdateError;

/// The highest config schema version this build reads: the `schema_ceilings.config` of its manifest.
/// `compatibility.json` repeats it for the tools that write a manifest without running the build.
///
/// One number covers every file of `config\`, and one every file of `journal\`. So the files of a
/// folder share one sequence: a file whose format changes takes a number above all the others, and
/// raises this constant. Two files that counted on their own could hide a file that a build
/// cannot read behind another that it can.
pub(crate) const CONFIG: u32 = 1;
/// The same for `journal\`: `schema_ceilings.journal`.
pub(crate) const JOURNAL: u32 = 1;

/// The highest config and journal schema versions currently present on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DiskSchemas {
    pub(crate) config: u32,
    pub(crate) journal: u32,
}

impl DiskSchemas {
    #[allow(
        dead_code,
        reason = "Consumed by #300 slice 4 (updates.install_source)"
    )]
    pub(crate) fn read(data_dir: &Path) -> Result<Self, UpdateError> {
        let (config, journal) = on_disk(data_dir)?;
        Ok(Self { config, journal })
    }
}

/// The highest config and journal schema versions found under `data_dir`, in that order.
///
/// Every `*.json` directly in `config\` and `journal\` counts, so the journals of all sessions do
/// (ADR 0016). A quarantined file has another suffix, and no build reads it again. A file without a
/// readable version counts as none: the running build cannot use it either, and an update leaves it
/// as it is. A file that cannot be opened stops the update instead, since its version is unknown.
pub(crate) fn on_disk(data_dir: &Path) -> Result<(u32, u32), UpdateError> {
    let highest = |folder| highest_in(&data_dir.join(folder)).map_err(|_| UpdateError::FileError);
    Ok((highest("config")?, highest("journal")?))
}

fn highest_in(folder: &Path) -> io::Result<u32> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(err) => return Err(err),
    };
    let mut highest = 0;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir()
            || !path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
        {
            continue;
        }
        match fs::read(&path) {
            Ok(bytes) => highest = highest.max(version_of(&bytes)),
            // Deleted since the folder was listed, as a finished session's journal is.
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
    }
    Ok(highest)
}

fn version_of(bytes: &[u8]) -> u32 {
    #[derive(Deserialize)]
    struct Header {
        schema_version: u64,
    }
    // Some editors add a byte order mark.
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    serde_json::from_slice::<Header>(bytes).map_or(0, |header| {
        u32::try_from(header.schema_version).unwrap_or(u32::MAX)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Data(PathBuf);

    impl Data {
        fn new(name: &str) -> Self {
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "powertamer-schemas-{name}-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir_all(path.join("config")).unwrap();
            fs::create_dir_all(path.join("journal")).unwrap();
            Self(path)
        }

        fn write(&self, file: &str, text: &str) {
            fs::write(self.0.join(file), text).unwrap();
        }
    }

    impl Drop for Data {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_highest_version_of_every_file_counts() {
        let data = Data::new("highest");
        assert_eq!(on_disk(&data.0), Ok((0, 0)));
        assert_eq!(on_disk(&data.0.join("missing")), Ok((0, 0)));

        data.write(
            "config/general.json",
            r#"{"schema_version":1,"settings":{}}"#,
        );
        data.write("config/monitors.json", "\u{feff}{\"schema_version\":3}");
        data.write(
            "journal/session-1.json",
            r#"{"schema_version":1,"entries":[]}"#,
        );
        // Another session of the same account, whose journal a newer build wrote.
        data.write(
            "journal/session-7.json",
            r#"{"entries":[],"schema_version":2}"#,
        );
        assert_eq!(on_disk(&data.0), Ok((3, 2)));

        data.write("config/tiers.json", r#"{"schema_version":99999999999}"#);
        assert_eq!(on_disk(&data.0), Ok((u32::MAX, 2)));
    }

    #[test]
    fn files_that_no_build_reads_do_not_count() {
        let data = Data::new("ignored");
        for (file, text) in [
            ("config/general.json", "{broken"),
            ("config/tiers.json", r#"{"schema_version":"9"}"#),
            ("config/monitors.json", r#"{"instances":[]}"#),
            (
                "config/general.json.corrupt-20261224",
                r#"{"schema_version":9}"#,
            ),
            (
                "journal/session-1.json.unsupported-v9-1",
                r#"{"schema_version":9}"#,
            ),
            ("journal/monitor.lock", ""),
        ] {
            data.write(file, text);
        }
        assert_eq!(on_disk(&data.0), Ok((0, 0)));
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_cannot_be_opened_stops_the_update() {
        use std::os::windows::fs::OpenOptionsExt;
        let data = Data::new("unreadable");
        fs::create_dir(data.0.join("config").join("folder.json")).unwrap();
        data.write("config/general.json", r#"{"schema_version":1}"#);
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(data.0.join("config").join("general.json"))
            .unwrap();
        assert_eq!(on_disk(&data.0), Err(UpdateError::FileError));
        drop(held);
        assert_eq!(on_disk(&data.0), Ok((1, 0)));
    }

    #[cfg(windows)]
    #[test]
    fn the_declared_versions_are_the_highest_that_the_readers_accept() {
        let config = [
            u64::from(crate::pipe::real::SECTION_SCHEMA_VERSION),
            crate::keep_awake::config::SCHEMA_VERSION,
            crate::monitors::config::MONITORS_CONFIG_SCHEMA_VERSION,
            crate::monitors::salt::SCHEMA_VERSION,
        ];
        let journal = [
            crate::journal::model::JOURNAL_SCHEMA_VERSION,
            u64::from(crate::lighting::runtime::STATE_SCHEMA),
        ];
        assert_eq!(config.iter().max(), Some(&u64::from(CONFIG)));
        assert_eq!(journal.iter().max(), Some(&u64::from(JOURNAL)));
    }

    /// `pt-build` copies this file into the manifest of a source package (ADR 0044 §1). Its
    /// `source_install` is the version of the source install that a build supports. It stays 0 until
    /// the whole path is there (#300).
    #[test]
    fn the_compatibility_file_says_what_the_build_does() {
        let file: serde_json::Value =
            serde_json::from_str(include_str!("../../compatibility.json")).unwrap();
        let expected = serde_json::json!({
            "schema_ceilings": { "config": CONFIG, "journal": JOURNAL },
            "source_install": 0,
        });
        assert_eq!(file, expected);
    }

    /// Fails on purpose when a schema is raised. Before the change is merged, the update must back
    /// up the config that it converts, so that a rollback finds it again (ADR 0009 §3).
    #[test]
    fn raising_a_schema_needs_a_config_backup() {
        assert_eq!((CONFIG, JOURNAL), (1, 1));
    }
}
