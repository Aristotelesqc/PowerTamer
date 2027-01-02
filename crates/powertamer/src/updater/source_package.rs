//! Caller-agnostic verification of a `pt-build` source package (ADR 0044 §1, ADR 0046 §1).
//!
//! This module reads, validates, and copies a local source package folder without trusting its
//! presence and without modifying or deleting the caller's source folder on success or failure.
//!
//! ## Manifest extensibility policy (`schema_version == 1`)
//!
//! - Required security and identity fields (`schema_version`, `channel`, `arch`, `version`,
//!   `commit`, `source_digest`, `recipe_digest`, `recipe.identity.commit`, `schema_ceilings`,
//!   `source_install`, `files`) are strictly validated.
//! - Closed inner structures (`files[]` and `schema_ceilings`) carry
//!   `#[serde(deny_unknown_fields)]` so unexpected fields in security-critical records are
//!   refused.
//! - The top-level manifest and `recipe` wrapper intentionally omit `deny_unknown_fields` so
//!   optional display metadata (such as `commit_date`, `commit_count`, `commit_subject`, or future
//!   additions) can be added under `schema_version == 1` without breaking older parsers.
//!   When `commit_date` or `commit_count` are absent at the top level, they are derived from
//!   `recipe.identity.epoch` (UTC ISO-8601) and `recipe.identity.merges`, matching current
//!   `tools/pt-build/src/package.rs` output without changing `pt-build`.

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

use super::check::MANIFEST_MAX_BYTES;
use super::install_env::path_is_inside;
use super::manifest::{CLI_PATH, SchemaCeilings, UpdateError, valid_sha256, valid_timestamp};
use super::schemas::DiskSchemas;
use super::semver::SemVer;
use super::sha256::{self, Sha256};
use super::stage::is_symlink_or_reparse;
use super::tx::join_rel;

/// Only source package manifest schema accepted by this build.
pub(crate) const SOURCE_PACKAGE_SCHEMA_VERSION: u32 = 1;
/// Only channel accepted for a source package (ADR 0044 §1).
pub(crate) const SOURCE_PACKAGE_CHANNEL: &str = "local";
/// Only architecture accepted for a source package.
pub(crate) const SOURCE_PACKAGE_ARCH: &str = "x64";
/// Oldest source-install path version whose build can read the transaction of its own install.
/// `pt-build` writes 0 until #300 slice 5 completes the path, so every package is refused until
/// then.
pub(crate) const MIN_SOURCE_INSTALL: u32 = 1;
/// Maximum character length allowed for human-facing `commit_subject` display metadata.
const MAX_COMMIT_SUBJECT_CHARS: usize = 200;
/// Exact allowlist of required payload files (ADR 0034 §2, ADR 0035 §11, `tools/pt-build/src/package.rs`).
pub(crate) const ALLOWED_FILES: [&str; 3] = ["powertamer.exe", "powertamer-ui.exe", CLI_PATH];
/// Optional bundled build tool inside `local` source packages (ADR 0047 §1).
/// Every running build accepts it in a verified `local` source package regardless of the running
/// build's channel.
pub(crate) const PT_BUILD_PATH: &str = "tools/pt-build.exe";
/// Expected `recipe.target` when present in `manifest.json`.
const EXPECTED_RECIPE_TARGET: &str = "x86_64-pc-windows-msvc";
const MANIFEST_NAME: &str = "manifest.json";
const CLI_DIR_NAME: &str = "cli";
const CLI_FILE_NAME: &str = "pwrtmr.exe";
const TOOLS_DIR_NAME: &str = "tools";
const PT_BUILD_FILE_NAME: &str = "pt-build.exe";

/// Bound identity that a caller approves before replacing the installed core (ADR 0044 §2,
/// ADR 0046 §1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExpectedSourceIdentity {
    /// Full 40-character lowercase hexadecimal Git commit SHA.
    pub(crate) commit: String,
    /// Full 64-character lowercase hexadecimal SHA-256 of the sealed source tree.
    pub(crate) source_digest: String,
}

impl ExpectedSourceIdentity {
    /// Validates canonical lowercase hex formatting for both bound identity values.
    pub(crate) fn validate(&self) -> Result<(), SourcePackageError> {
        if !valid_sha40(&self.commit) {
            return Err(SourcePackageError::InvalidIdentityFormat {
                field: "expected_commit",
            });
        }
        if !valid_sha256(&self.source_digest) {
            return Err(SourcePackageError::InvalidIdentityFormat {
                field: "expected_source_digest",
            });
        }
        Ok(())
    }
}

/// One verified executable entry from a source package's `files[]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VerifiedSourceFile {
    pub(crate) path: String,
    pub(crate) size_bytes: u64,
    pub(crate) sha256: String,
}

/// Metadata and verified hashes of a source package folder.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "Optional display metadata fields are exposed for future UI and pre-check callers"
)]
pub(crate) struct VerifiedSourcePackage {
    pub(crate) schema_version: u32,
    pub(crate) channel: String,
    pub(crate) arch: String,
    pub(crate) version: String,
    pub(crate) commit: String,
    pub(crate) source_digest: String,
    pub(crate) recipe_digest: String,
    /// SHA-256 (64 lowercase hex) of the raw `manifest.json` bytes, matching `pt-build`.
    pub(crate) package_digest: String,
    /// Optional UTC ISO-8601 commit date (`YYYY-MM-DDTHH:MM:SSZ`), read from top-level
    /// `commit_date` when present or formatted from `recipe.identity.epoch`.
    pub(crate) commit_date: Option<String>,
    /// Optional first-parent commit count, read from top-level `commit_count` when present or
    /// `recipe.identity.merges`.
    pub(crate) commit_count: Option<u64>,
    /// Optional commit subject display metadata for future `pt-build` manifests.
    pub(crate) commit_subject: Option<String>,
    pub(crate) schema_ceilings: SchemaCeilings,
    pub(crate) source_install: u32,
    pub(crate) files: Vec<VerifiedSourceFile>,
}

impl VerifiedSourcePackage {
    /// Ensures this package can read the config and journal schema versions currently on disk
    /// (ADR 0009 §3, ADR 0044 §1).
    pub(crate) fn check_schema_compatibility(
        &self,
        disk: &DiskSchemas,
    ) -> Result<(), SourcePackageError> {
        if self.schema_ceilings.reads_disk(*disk) {
            Ok(())
        } else {
            Err(SourcePackageError::SchemaCeilingExceeded {
                package_config: self.schema_ceilings.config,
                package_journal: self.schema_ceilings.journal,
                disk_config: disk.config,
                disk_journal: disk.journal,
            })
        }
    }
}

/// Typed failure returned while inspecting, verifying, or copying a source package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SourcePackageError {
    /// `manifest.json` does not exist in `package_dir`.
    ManifestMissing,
    /// `manifest.json` exceeds [`MANIFEST_MAX_BYTES`].
    ManifestOversized { max_bytes: u64 },
    /// `manifest.json` is not valid UTF-8/JSON or violates required structure/consistency.
    ManifestMalformed(String),
    /// `schema_version` is not supported (only `1` is accepted).
    UnsupportedSchemaVersion(u32),
    /// `channel` is not `"local"`.
    UnsupportedChannel(String),
    /// `arch` is not `"x64"`.
    UnsupportedArch(String),
    /// The packaged build does not know the source-install path, so its first start would fail.
    UnsupportedSourceInstall(u32),
    /// A commit SHA-40 or SHA-256 digest (manifest or expected identity) is malformed.
    InvalidIdentityFormat { field: &'static str },
    /// Package `commit` or `source_digest` does not match [`ExpectedSourceIdentity`].
    IdentityMismatch {
        field: &'static str,
        expected: String,
        actual: String,
    },
    /// Package path or layout violates the strict allowlist (missing, extra, duplicate, wrong
    /// casing, traversal, backslash, unexpected directory, or non-regular file).
    InvalidLayout(String),
    /// A symlink, junction, reparse point, or alternate data stream (ADS) was refused.
    UnsafeFilesystemEntry(String),
    /// A file's byte size or SHA-256 differs from `manifest.json` (or copy digest differs).
    ChecksumMismatch { path: String },
    /// On-disk config or journal schema version exceeds the package's `schema_ceilings`.
    SchemaCeilingExceeded {
        package_config: u32,
        package_journal: u32,
        disk_config: u32,
        disk_journal: u32,
    },
    /// Local filesystem I/O failure.
    Io {
        kind: io::ErrorKind,
        message: String,
    },
}

impl SourcePackageError {
    /// Maps this error onto the shared ADR 0009 §3 / ADR 0036 §4 updater error code.
    pub(crate) fn update_error(&self) -> UpdateError {
        match self {
            Self::ChecksumMismatch { .. } => UpdateError::ChecksumMismatch,
            Self::Io {
                kind: io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded,
                ..
            } => UpdateError::DiskFull,
            Self::Io { .. } => UpdateError::FileError,
            Self::ManifestMissing
            | Self::ManifestOversized { .. }
            | Self::ManifestMalformed(_)
            | Self::UnsupportedSchemaVersion(_)
            | Self::UnsupportedChannel(_)
            | Self::UnsupportedArch(_)
            | Self::UnsupportedSourceInstall(_)
            | Self::InvalidIdentityFormat { .. }
            | Self::IdentityMismatch { .. }
            | Self::InvalidLayout(_)
            | Self::UnsafeFilesystemEntry(_)
            | Self::SchemaCeilingExceeded { .. } => UpdateError::ArchiveInvalid,
        }
    }

    /// Returns a stable snake_case reason code describing why verification or copying failed.
    pub(crate) fn reason_code(&self) -> &'static str {
        match self {
            Self::ManifestMissing => "manifest_missing",
            Self::ManifestOversized { .. } => "manifest_oversized",
            Self::ManifestMalformed(_) => "manifest_malformed",
            Self::UnsupportedSchemaVersion(_) => "unsupported_schema_version",
            Self::UnsupportedChannel(_) => "unsupported_channel",
            Self::UnsupportedArch(_) => "unsupported_arch",
            Self::UnsupportedSourceInstall(_) => "unsupported_source_install",
            Self::InvalidIdentityFormat { .. } => "invalid_identity_format",
            Self::IdentityMismatch { .. } => "identity_mismatch",
            Self::InvalidLayout(_) => "invalid_layout",
            Self::UnsafeFilesystemEntry(_) => "unsafe_filesystem_entry",
            Self::ChecksumMismatch { .. } => "checksum_mismatch",
            Self::SchemaCeilingExceeded { .. } => "newer_data_on_disk",
            Self::Io {
                kind: io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded,
                ..
            } => "disk_full",
            Self::Io { .. } => "io_error",
        }
    }

    fn io(error: io::Error) -> Self {
        Self::Io {
            kind: error.kind(),
            message: error.to_string(),
        }
    }
}

impl fmt::Display for SourcePackageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ManifestMissing => write!(f, "source package manifest.json is missing"),
            Self::ManifestOversized { max_bytes } => {
                write!(f, "source package manifest.json exceeds {max_bytes} bytes")
            }
            Self::ManifestMalformed(reason) => {
                write!(f, "source package manifest.json is malformed: {reason}")
            }
            Self::UnsupportedSchemaVersion(version) => {
                write!(f, "unsupported source package schema_version: {version}")
            }
            Self::UnsupportedChannel(channel) => {
                write!(f, "unsupported source package channel: {channel}")
            }
            Self::UnsupportedArch(arch) => {
                write!(f, "unsupported source package arch: {arch}")
            }
            Self::UnsupportedSourceInstall(version) => {
                write!(
                    f,
                    "unsupported source package source_install version: {version}"
                )
            }
            Self::InvalidIdentityFormat { field } => {
                write!(f, "invalid hexadecimal identity format for {field}")
            }
            Self::IdentityMismatch {
                field,
                expected,
                actual,
            } => write!(
                f,
                "source package {field} mismatch: expected {expected}, found {actual}"
            ),
            Self::InvalidLayout(reason) => write!(f, "invalid source package layout: {reason}"),
            Self::UnsafeFilesystemEntry(reason) => {
                write!(f, "unsafe source package filesystem entry: {reason}")
            }
            Self::ChecksumMismatch { path } => {
                write!(f, "source package checksum mismatch for {path}")
            }
            Self::SchemaCeilingExceeded {
                package_config,
                package_journal,
                disk_config,
                disk_journal,
            } => write!(
                f,
                "source package schema ceilings (config={package_config}, journal={package_journal}) cannot read on-disk data (config={disk_config}, journal={disk_journal})"
            ),
            Self::Io { message, .. } => write!(f, "source package I/O error: {message}"),
        }
    }
}

impl Error for SourcePackageError {}

#[derive(Debug, Deserialize)]
struct RawSourceManifest {
    schema_version: u32,
    channel: String,
    arch: String,
    version: String,
    commit: String,
    source_digest: String,
    recipe_digest: String,
    recipe: RawRecipe,
    schema_ceilings: SchemaCeilings,
    source_install: u32,
    files: Vec<RawPackagedFile>,
    #[serde(default)]
    commit_date: Option<String>,
    #[serde(default)]
    commit_count: Option<u64>,
    #[serde(default)]
    commit_subject: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawRecipe {
    identity: RawRecipeIdentity,
    #[serde(default)]
    channel: Option<String>,
    #[serde(default)]
    target: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawRecipeIdentity {
    commit: String,
    #[serde(default)]
    epoch: Option<i64>,
    #[serde(default)]
    merges: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPackagedFile {
    path: String,
    size_bytes: u64,
    sha256: String,
}

/// Fully inspects and verifies every manifest field, allowlisted file, and SHA-256 hash inside
/// `package_dir` without checking against an expected commit or source digest.
///
/// Never modifies or deletes `package_dir`.
#[allow(dead_code, reason = "Consumed by #300 slice 5 read-only pre-check")]
pub(crate) fn inspect_source_package(
    package_dir: &Path,
) -> Result<VerifiedSourcePackage, SourcePackageError> {
    inspect_with_raw_manifest(package_dir).map(|(pkg, _)| pkg)
}

/// Verifies `package_dir` in full and requires exact canonical match on `expected.commit` and
/// `expected.source_digest`.
///
/// Never modifies or deletes `package_dir`.
pub(crate) fn verify_source_package(
    package_dir: &Path,
    expected: &ExpectedSourceIdentity,
) -> Result<VerifiedSourcePackage, SourcePackageError> {
    expected.validate()?;
    let (pkg, _) = inspect_with_raw_manifest(package_dir)?;
    check_expected_identity(&pkg, expected)?;
    Ok(pkg)
}

/// Verifies `package_dir` against `expected`, copies only `manifest.json` and the allowlisted
/// payload files into a newly created `dest_dir`, and re-verifies `dest_dir` in full.
///
/// On failure after creating `dest_dir`, only `dest_dir` is removed. `package_dir` is never
/// modified or deleted on success or any failure.
pub(crate) fn copy_and_verify_source_package(
    package_dir: &Path,
    dest_dir: &Path,
    expected: &ExpectedSourceIdentity,
) -> Result<VerifiedSourcePackage, SourcePackageError> {
    expected.validate()?;
    let clean_src = sanitize_dir_path(package_dir)?;
    let clean_dest = sanitize_dir_path(dest_dir)?;
    if path_is_inside(&clean_dest, &clean_src) || path_is_inside(&clean_src, &clean_dest) {
        return Err(SourcePackageError::InvalidLayout(
            "destination folder must be separate from source package folder".to_owned(),
        ));
    }

    let (source_pkg, raw_manifest) = inspect_with_raw_manifest(&clean_src)?;
    check_expected_identity(&source_pkg, expected)?;

    if fs::symlink_metadata(&clean_dest).is_ok() {
        return Err(SourcePackageError::InvalidLayout(
            "destination folder already exists".to_owned(),
        ));
    }
    if let Some(parent) = clean_dest.parent()
        && !parent.as_os_str().is_empty()
    {
        let parent_clean = sanitize_dir_path(parent)?;
        if let Ok(parent_meta) = fs::symlink_metadata(&parent_clean)
            && is_symlink_or_reparse(&parent_meta)
        {
            return Err(SourcePackageError::UnsafeFilesystemEntry(
                "destination parent folder is a symlink or reparse point".to_owned(),
            ));
        }
        fs::create_dir_all(&parent_clean).map_err(SourcePackageError::io)?;
    }

    // Created before anything inside can fail so cleanup only removes what this call created.
    fs::create_dir(&clean_dest).map_err(SourcePackageError::io)?;
    let result = (|| -> Result<VerifiedSourcePackage, SourcePackageError> {
        let dest_manifest = clean_dest.join(MANIFEST_NAME);
        write_synced_new(&dest_manifest, &raw_manifest)?;

        let dest_cli_dir = clean_dest.join(CLI_DIR_NAME);
        fs::create_dir(&dest_cli_dir).map_err(SourcePackageError::io)?;
        if source_pkg.files.iter().any(|f| f.path == PT_BUILD_PATH) {
            let dest_tools_dir = clean_dest.join(TOOLS_DIR_NAME);
            fs::create_dir(&dest_tools_dir).map_err(SourcePackageError::io)?;
        }

        for file in &source_pkg.files {
            let src_file = join_rel(&clean_src, &file.path);
            let src_meta = fs::symlink_metadata(&src_file).map_err(SourcePackageError::io)?;
            if is_symlink_or_reparse(&src_meta) {
                return Err(SourcePackageError::UnsafeFilesystemEntry(format!(
                    "{} is a symlink or reparse point",
                    file.path
                )));
            }
            if !src_meta.file_type().is_file() {
                return Err(SourcePackageError::InvalidLayout(format!(
                    "{} is not a regular file",
                    file.path
                )));
            }
            check_no_ads(&src_file)?;

            let dst_file = join_rel(&clean_dest, &file.path);
            copy_and_hash_new(
                &src_file,
                &dst_file,
                &file.path,
                file.size_bytes,
                &file.sha256,
            )?;
        }

        let (dest_pkg, _) = inspect_with_raw_manifest(&clean_dest)?;
        check_expected_identity(&dest_pkg, expected)?;
        if dest_pkg.package_digest != source_pkg.package_digest {
            return Err(SourcePackageError::ChecksumMismatch {
                path: MANIFEST_NAME.to_owned(),
            });
        }
        Ok(dest_pkg)
    })();

    if result.is_err() {
        let _ = fs::remove_dir_all(&clean_dest);
    }
    result
}

fn check_expected_identity(
    pkg: &VerifiedSourcePackage,
    expected: &ExpectedSourceIdentity,
) -> Result<(), SourcePackageError> {
    if pkg.commit != expected.commit {
        return Err(SourcePackageError::IdentityMismatch {
            field: "commit",
            expected: expected.commit.clone(),
            actual: pkg.commit.clone(),
        });
    }
    if pkg.source_digest != expected.source_digest {
        return Err(SourcePackageError::IdentityMismatch {
            field: "source_digest",
            expected: expected.source_digest.clone(),
            actual: pkg.source_digest.clone(),
        });
    }
    Ok(())
}

fn inspect_with_raw_manifest(
    package_dir: &Path,
) -> Result<(VerifiedSourcePackage, Vec<u8>), SourcePackageError> {
    let clean_dir = sanitize_dir_path(package_dir)?;
    let dir_meta = fs::symlink_metadata(&clean_dir).map_err(SourcePackageError::io)?;
    if is_symlink_or_reparse(&dir_meta) {
        return Err(SourcePackageError::UnsafeFilesystemEntry(
            "package root folder is a symlink or reparse point".to_owned(),
        ));
    }
    if !dir_meta.file_type().is_dir() {
        return Err(SourcePackageError::InvalidLayout(
            "package path is not a directory".to_owned(),
        ));
    }
    check_no_ads(&clean_dir)?;

    let manifest_path = clean_dir.join(MANIFEST_NAME);
    let raw_manifest = read_bounded_manifest(&manifest_path)?;
    let mut hasher = Sha256::new().map_err(SourcePackageError::io)?;
    hasher.update(&raw_manifest);
    let package_digest = sha256::to_hex(&hasher.finish());

    let parsed: RawSourceManifest = serde_json::from_slice(&raw_manifest)
        .map_err(|error| SourcePackageError::ManifestMalformed(error.to_string()))?;
    let pkg = validate_manifest_with(parsed, package_digest)?;

    let mut expected_files: HashMap<&str, (u64, &str)> = pkg
        .files
        .iter()
        .map(|file| (file.path.as_str(), (file.size_bytes, file.sha256.as_str())))
        .collect();
    verify_directory_layout(&clean_dir, &mut expected_files)?;

    Ok((pkg, raw_manifest))
}

fn read_bounded_manifest(path: &Path) -> Result<Vec<u8>, SourcePackageError> {
    let meta = fs::symlink_metadata(path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            SourcePackageError::ManifestMissing
        } else {
            SourcePackageError::io(error)
        }
    })?;
    if is_symlink_or_reparse(&meta) {
        return Err(SourcePackageError::UnsafeFilesystemEntry(
            "manifest.json is a symlink or reparse point".to_owned(),
        ));
    }
    if !meta.file_type().is_file() {
        return Err(SourcePackageError::InvalidLayout(
            "manifest.json is not a regular file".to_owned(),
        ));
    }
    check_no_ads(path)?;
    if meta.len() > MANIFEST_MAX_BYTES {
        return Err(SourcePackageError::ManifestOversized {
            max_bytes: MANIFEST_MAX_BYTES,
        });
    }
    let file = fs::File::open(path).map_err(SourcePackageError::io)?;
    let file_meta = file.metadata().map_err(SourcePackageError::io)?;
    if is_symlink_or_reparse(&file_meta) {
        return Err(SourcePackageError::UnsafeFilesystemEntry(
            "manifest.json is a symlink or reparse point".to_owned(),
        ));
    }
    let mut bytes = Vec::new();
    file.take(MANIFEST_MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(SourcePackageError::io)?;
    if bytes.len() as u64 > MANIFEST_MAX_BYTES {
        return Err(SourcePackageError::ManifestOversized {
            max_bytes: MANIFEST_MAX_BYTES,
        });
    }
    Ok(bytes)
}

fn validate_manifest_with(
    raw: RawSourceManifest,
    package_digest: String,
) -> Result<VerifiedSourcePackage, SourcePackageError> {
    if raw.schema_version != SOURCE_PACKAGE_SCHEMA_VERSION {
        return Err(SourcePackageError::UnsupportedSchemaVersion(
            raw.schema_version,
        ));
    }
    if raw.channel != SOURCE_PACKAGE_CHANNEL {
        return Err(SourcePackageError::UnsupportedChannel(raw.channel));
    }
    if raw.arch != SOURCE_PACKAGE_ARCH {
        return Err(SourcePackageError::UnsupportedArch(raw.arch));
    }
    if raw.source_install < MIN_SOURCE_INSTALL {
        return Err(SourcePackageError::UnsupportedSourceInstall(
            raw.source_install,
        ));
    }
    if SemVer::parse(&raw.version).is_none() {
        return Err(SourcePackageError::ManifestMalformed(
            "version is not a semantic version".to_owned(),
        ));
    }
    if !valid_sha40(&raw.commit) {
        return Err(SourcePackageError::InvalidIdentityFormat { field: "commit" });
    }
    if !valid_sha256(&raw.source_digest) {
        return Err(SourcePackageError::InvalidIdentityFormat {
            field: "source_digest",
        });
    }
    if !valid_sha256(&raw.recipe_digest) {
        return Err(SourcePackageError::InvalidIdentityFormat {
            field: "recipe_digest",
        });
    }
    if !valid_sha40(&raw.recipe.identity.commit) {
        return Err(SourcePackageError::InvalidIdentityFormat {
            field: "recipe.identity.commit",
        });
    }
    if raw.recipe.identity.commit != raw.commit {
        return Err(SourcePackageError::ManifestMalformed(
            "recipe.identity.commit does not match commit".to_owned(),
        ));
    }
    if let Some(channel) = raw.recipe.channel.as_deref()
        && channel != SOURCE_PACKAGE_CHANNEL
    {
        return Err(SourcePackageError::UnsupportedChannel(channel.to_owned()));
    }
    if let Some(target) = raw.recipe.target.as_deref()
        && target != EXPECTED_RECIPE_TARGET
    {
        return Err(SourcePackageError::UnsupportedArch(target.to_owned()));
    }

    let mut seen = HashSet::new();
    let mut files = Vec::with_capacity(raw.files.len());
    for entry in raw.files {
        let allowed = ALLOWED_FILES.contains(&entry.path.as_str()) || entry.path == PT_BUILD_PATH;
        if !allowed {
            return Err(SourcePackageError::InvalidLayout(format!(
                "disallowed manifest file entry: {}",
                entry.path
            )));
        }
        if !seen.insert(entry.path.clone()) {
            return Err(SourcePackageError::InvalidLayout(format!(
                "duplicate manifest file entry: {}",
                entry.path
            )));
        }
        if !valid_sha256(&entry.sha256) {
            return Err(SourcePackageError::InvalidIdentityFormat {
                field: "files[].sha256",
            });
        }
        files.push(VerifiedSourceFile {
            path: entry.path,
            size_bytes: entry.size_bytes,
            sha256: entry.sha256,
        });
    }
    let missing: Vec<&str> = ALLOWED_FILES
        .iter()
        .copied()
        .filter(|name| !seen.contains(*name))
        .collect();
    if !missing.is_empty() {
        return Err(SourcePackageError::InvalidLayout(format!(
            "missing required manifest file entries: {}",
            missing.join(", ")
        )));
    }

    if let Some(date) = raw.commit_date.as_deref()
        && !valid_timestamp(date)
    {
        return Err(SourcePackageError::ManifestMalformed(
            "commit_date must be strict UTC YYYY-MM-DDTHH:MM:SSZ".to_owned(),
        ));
    }
    if let Some(subject) = raw.commit_subject.as_deref() {
        validate_commit_subject(subject)?;
    }

    let commit_date = raw
        .commit_date
        .or_else(|| raw.recipe.identity.epoch.and_then(format_utc_epoch));
    let commit_count = raw.commit_count.or(raw.recipe.identity.merges);

    Ok(VerifiedSourcePackage {
        schema_version: raw.schema_version,
        channel: raw.channel,
        arch: raw.arch,
        version: raw.version,
        commit: raw.commit,
        source_digest: raw.source_digest,
        recipe_digest: raw.recipe_digest,
        package_digest,
        commit_date,
        commit_count,
        commit_subject: raw.commit_subject,
        schema_ceilings: raw.schema_ceilings,
        source_install: raw.source_install,
        files,
    })
}

fn verify_directory_layout(
    package_dir: &Path,
    expected: &mut HashMap<&str, (u64, &str)>,
) -> Result<(), SourcePackageError> {
    let mut seen_manifest = false;
    let mut seen_cli_dir = false;
    let mut seen_tools_dir = false;
    let expect_tools_dir = expected.contains_key(PT_BUILD_PATH);

    for entry in fs::read_dir(package_dir).map_err(SourcePackageError::io)? {
        let entry = entry.map_err(SourcePackageError::io)?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(SourcePackageError::io)?;
        if is_symlink_or_reparse(&meta) {
            return Err(SourcePackageError::UnsafeFilesystemEntry(format!(
                "{} is a symlink or reparse point",
                entry.file_name().to_string_lossy()
            )));
        }
        let name = entry.file_name().into_string().map_err(|_| {
            SourcePackageError::InvalidLayout("non-UTF-8 entry in package folder".to_owned())
        })?;
        let file_type = meta.file_type();
        if file_type.is_dir() {
            if name == CLI_DIR_NAME && !seen_cli_dir {
                seen_cli_dir = true;
                verify_single_file_subdir(&path, expected, CLI_DIR_NAME, CLI_FILE_NAME, CLI_PATH)?;
                continue;
            }
            if name == TOOLS_DIR_NAME && expect_tools_dir && !seen_tools_dir {
                seen_tools_dir = true;
                verify_single_file_subdir(
                    &path,
                    expected,
                    TOOLS_DIR_NAME,
                    PT_BUILD_FILE_NAME,
                    PT_BUILD_PATH,
                )?;
                continue;
            }
            return Err(SourcePackageError::InvalidLayout(format!(
                "unexpected directory in package folder: {name}"
            )));
        }
        if !file_type.is_file() {
            return Err(SourcePackageError::InvalidLayout(format!(
                "non-regular entry in package folder: {name}"
            )));
        }
        if name == MANIFEST_NAME {
            if seen_manifest {
                return Err(SourcePackageError::InvalidLayout(
                    "duplicate manifest.json entry".to_owned(),
                ));
            }
            seen_manifest = true;
            continue;
        }
        let Some((expected_size, expected_sha)) = expected.remove(name.as_str()) else {
            return Err(SourcePackageError::InvalidLayout(format!(
                "unexpected file in package folder: {name}"
            )));
        };
        verify_single_file(&path, &name, expected_size, expected_sha)?;
    }

    if !seen_manifest {
        return Err(SourcePackageError::ManifestMissing);
    }
    if !seen_cli_dir {
        return Err(SourcePackageError::InvalidLayout(format!(
            "missing required directory: {CLI_DIR_NAME}"
        )));
    }
    if expect_tools_dir && !seen_tools_dir {
        return Err(SourcePackageError::InvalidLayout(format!(
            "missing required directory: {TOOLS_DIR_NAME}"
        )));
    }
    if !expected.is_empty() {
        let mut missing: Vec<&str> = expected.keys().copied().collect();
        missing.sort_unstable();
        return Err(SourcePackageError::InvalidLayout(format!(
            "missing required files on disk: {}",
            missing.join(", ")
        )));
    }
    Ok(())
}

fn verify_single_file_subdir(
    subdir: &Path,
    expected: &mut HashMap<&str, (u64, &str)>,
    dir_name: &str,
    file_name: &str,
    rel_path: &str,
) -> Result<(), SourcePackageError> {
    check_no_ads(subdir)?;
    let mut found = false;
    for entry in fs::read_dir(subdir).map_err(SourcePackageError::io)? {
        let entry = entry.map_err(SourcePackageError::io)?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(SourcePackageError::io)?;
        if is_symlink_or_reparse(&meta) {
            return Err(SourcePackageError::UnsafeFilesystemEntry(format!(
                "{dir_name}/{} is a symlink or reparse point",
                entry.file_name().to_string_lossy()
            )));
        }
        let name = entry.file_name().into_string().map_err(|_| {
            SourcePackageError::InvalidLayout(format!("non-UTF-8 entry in {dir_name} folder"))
        })?;
        if !meta.file_type().is_file() {
            return Err(SourcePackageError::InvalidLayout(format!(
                "unexpected non-file entry in {dir_name}/: {name}"
            )));
        }
        if name != file_name || found {
            return Err(SourcePackageError::InvalidLayout(format!(
                "unexpected file in {dir_name}/: {name}"
            )));
        }
        let Some((expected_size, expected_sha)) = expected.remove(rel_path) else {
            return Err(SourcePackageError::InvalidLayout(format!(
                "unexpected file: {rel_path}"
            )));
        };
        verify_single_file(&path, rel_path, expected_size, expected_sha)?;
        found = true;
    }
    if found {
        Ok(())
    } else {
        Err(SourcePackageError::InvalidLayout(format!(
            "missing required file: {rel_path}"
        )))
    }
}

fn verify_single_file(
    path: &Path,
    display_path: &str,
    expected_size: u64,
    expected_sha: &str,
) -> Result<(), SourcePackageError> {
    let meta = fs::symlink_metadata(path).map_err(SourcePackageError::io)?;
    if is_symlink_or_reparse(&meta) {
        return Err(SourcePackageError::UnsafeFilesystemEntry(format!(
            "{display_path} is a symlink or reparse point"
        )));
    }
    if !meta.file_type().is_file() {
        return Err(SourcePackageError::InvalidLayout(format!(
            "{display_path} is not a regular file"
        )));
    }
    check_no_ads(path)?;
    let (actual_size, actual_sha) =
        sha256::file_size_and_sha256(path).map_err(SourcePackageError::io)?;
    if actual_size != expected_size || actual_sha != expected_sha {
        return Err(SourcePackageError::ChecksumMismatch {
            path: display_path.to_owned(),
        });
    }
    Ok(())
}

fn write_synced_new(path: &Path, bytes: &[u8]) -> Result<(), SourcePackageError> {
    let mut file = fs::File::create_new(path).map_err(SourcePackageError::io)?;
    file.write_all(bytes).map_err(SourcePackageError::io)?;
    file.sync_all().map_err(SourcePackageError::io)
}

fn copy_and_hash_new(
    src: &Path,
    dst: &Path,
    display_path: &str,
    expected_size: u64,
    expected_sha: &str,
) -> Result<(), SourcePackageError> {
    let mut input = fs::File::open(src).map_err(SourcePackageError::io)?;
    let in_meta = input.metadata().map_err(SourcePackageError::io)?;
    if is_symlink_or_reparse(&in_meta) {
        return Err(SourcePackageError::UnsafeFilesystemEntry(format!(
            "{display_path} is a symlink or reparse point"
        )));
    }
    let mut output = fs::File::create_new(dst).map_err(SourcePackageError::io)?;
    let mut hasher = Sha256::new().map_err(SourcePackageError::io)?;
    let mut buffer = vec![0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let read = input.read(&mut buffer).map_err(SourcePackageError::io)?;
        if read == 0 {
            break;
        }
        total += read as u64;
        if total > expected_size {
            return Err(SourcePackageError::ChecksumMismatch {
                path: display_path.to_owned(),
            });
        }
        hasher.update(&buffer[..read]);
        output
            .write_all(&buffer[..read])
            .map_err(SourcePackageError::io)?;
    }
    output.sync_all().map_err(SourcePackageError::io)?;
    if total != expected_size || sha256::to_hex(&hasher.finish()) != expected_sha {
        return Err(SourcePackageError::ChecksumMismatch {
            path: display_path.to_owned(),
        });
    }
    Ok(())
}

/// Validates and strips trailing separators from a directory path without collapsing drive roots,
/// so Windows `symlink_metadata` inspects a junction/symlink itself rather than its target.
fn sanitize_dir_path(path: &Path) -> Result<PathBuf, SourcePackageError> {
    if path.as_os_str().is_empty() {
        return Err(SourcePackageError::InvalidLayout(
            "package path is empty".to_owned(),
        ));
    }
    let text = path.to_string_lossy();
    if text.contains('\0') {
        return Err(SourcePackageError::UnsafeFilesystemEntry(
            "path contains a NUL byte".to_owned(),
        ));
    }
    if has_ads_colon(path) {
        return Err(SourcePackageError::UnsafeFilesystemEntry(
            "path contains an alternate data stream separator".to_owned(),
        ));
    }
    if path
        .components()
        .any(|component| component == Component::ParentDir)
    {
        return Err(SourcePackageError::InvalidLayout(
            "path must not contain '..' segments".to_owned(),
        ));
    }
    let stripped = strip_trailing_separators(path);
    if ends_with_cur_dir(&stripped) {
        return Err(SourcePackageError::UnsafeFilesystemEntry(
            "path must not end with '.'".to_owned(),
        ));
    }
    Ok(stripped)
}

/// Checks the raw path string for a trailing `.` segment because Rust's `Path::components()`
/// normalizes away trailing `CurDir` components on Windows, where `junction\.` still follows the
/// junction.
fn ends_with_cur_dir(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let units: Vec<u16> = path.as_os_str().encode_wide().collect();
        units == [u16::from(b'.')]
            || (units.len() >= 2
                && units[units.len() - 1] == u16::from(b'.')
                && matches!(units[units.len() - 2], 0x5c | 0x2f))
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::ffi::OsStrExt;
        let bytes = path.as_os_str().as_bytes();
        bytes == b"." || bytes.ends_with(b"/.")
    }
}

fn has_ads_colon(path: &Path) -> bool {
    let mut saw_prefix = false;
    for component in path.components() {
        match component {
            Component::Prefix(_) if !saw_prefix => {
                saw_prefix = true;
            }
            _ => {
                if component.as_os_str().to_string_lossy().contains(':') {
                    return true;
                }
            }
        }
    }
    false
}

fn strip_trailing_separators(path: &Path) -> PathBuf {
    let mut out = path.to_path_buf();
    #[cfg(windows)]
    {
        use std::ffi::OsString;
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        loop {
            if matches!(
                out.components().next_back(),
                Some(Component::Prefix(_) | Component::RootDir)
            ) {
                break;
            }
            let units: Vec<u16> = out.as_os_str().encode_wide().collect();
            if matches!(units.last().copied(), Some(0x5c | 0x2f)) {
                out = PathBuf::from(OsString::from_wide(&units[..units.len() - 1]));
            } else {
                break;
            }
        }
    }
    #[cfg(not(windows))]
    {
        use std::ffi::OsString;
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        let bytes = out.as_os_str().as_bytes();
        let mut end = bytes.len();
        while end > 1 && bytes[end - 1] == b'/' {
            end -= 1;
        }
        if end != bytes.len() {
            out = PathBuf::from(OsString::from_vec(bytes[..end].to_vec()));
        }
    }
    out
}

/// Refuses NTFS alternate data streams (anything other than the default `::$DATA` stream).
#[cfg(windows)]
fn check_no_ads(path: &Path) -> Result<(), SourcePackageError> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Foundation::{
        ERROR_HANDLE_EOF, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, ERROR_NOT_SUPPORTED,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FindClose, FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard,
        WIN32_FIND_STREAM_DATA,
    };

    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut data: WIN32_FIND_STREAM_DATA = unsafe { std::mem::zeroed() };
    // SAFETY: `wide` is nul-terminated and `data` is a writable `WIN32_FIND_STREAM_DATA`.
    let handle = unsafe {
        FindFirstStreamW(
            wide.as_ptr(),
            FindStreamInfoStandard,
            (&mut data as *mut WIN32_FIND_STREAM_DATA).cast(),
            0,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        let error = io::Error::last_os_error();
        return match error.raw_os_error().map(|code| code as u32) {
            Some(ERROR_HANDLE_EOF | ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED) => Ok(()),
            _ => Err(SourcePackageError::io(error)),
        };
    }

    let result = (|| -> Result<(), SourcePackageError> {
        loop {
            let len = data
                .cStreamName
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(data.cStreamName.len());
            let stream_name = OsString::from_wide(&data.cStreamName[..len])
                .to_string_lossy()
                .into_owned();
            if !stream_name.eq_ignore_ascii_case("::$DATA") {
                return Err(SourcePackageError::UnsafeFilesystemEntry(format!(
                    "alternate data stream {stream_name} is not allowed"
                )));
            }
            // SAFETY: `handle` is live and `data` is a writable `WIN32_FIND_STREAM_DATA`.
            if unsafe { FindNextStreamW(handle, (&mut data as *mut WIN32_FIND_STREAM_DATA).cast()) }
                == 0
            {
                let error = io::Error::last_os_error();
                return match error.raw_os_error().map(|code| code as u32) {
                    Some(ERROR_HANDLE_EOF | ERROR_NO_MORE_FILES) => Ok(()),
                    _ => Err(SourcePackageError::io(error)),
                };
            }
        }
    })();

    // SAFETY: `handle` was returned by `FindFirstStreamW` and is closed exactly once here.
    unsafe { FindClose(handle) };
    result
}

#[cfg(not(windows))]
fn check_no_ads(_path: &Path) -> Result<(), SourcePackageError> {
    Ok(())
}

/// Returns whether developer mode allows a source install over the currently running build
/// (ADR 0044 §3, ADR 0027 §1).
///
/// `dev` is always on; `local` and `pr` default on unless explicitly disabled; `stable` defaults
/// off unless explicitly enabled (once ADR 0027 persists `developer_mode`).
pub(crate) fn source_install_developer_mode(channel: &str, saved: Option<bool>) -> bool {
    match channel {
        "dev" => true,
        "local" | "pr" => saved.unwrap_or(true),
        "stable" => saved.unwrap_or(false),
        _ => false,
    }
}

pub(crate) fn valid_sha40(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Refuses text that could break the line, change its direction or carry invisible characters,
/// such as the tag characters from U+E0000, which can spell a hidden sentence. The zero-width
/// joiners U+200C and U+200D stay allowed: emoji and some scripts need them.
fn validate_commit_subject(subject: &str) -> Result<(), SourcePackageError> {
    if subject.chars().count() > MAX_COMMIT_SUBJECT_CHARS {
        return Err(SourcePackageError::ManifestMalformed(format!(
            "commit_subject exceeds {MAX_COMMIT_SUBJECT_CHARS} characters"
        )));
    }
    if subject.chars().any(|c| {
        c.is_control()
            || matches!(
                c,
                '\u{00AD}'
                    | '\u{061C}'
                    | '\u{180E}'
                    | '\u{200B}'
                    | '\u{200E}'..='\u{200F}'
                    | '\u{2028}'..='\u{202E}'
                    | '\u{2060}'..='\u{206F}'
                    | '\u{FEFF}'
                    | '\u{FFF9}'..='\u{FFFB}'
                    | '\u{E0000}'..='\u{E007F}'
            )
    }) {
        return Err(SourcePackageError::ManifestMalformed(
            "commit_subject must not contain control, line-breaking, invisible or direction characters"
                .to_owned(),
        ));
    }
    Ok(())
}

/// Formats a Unix timestamp in seconds as strict UTC `YYYY-MM-DDTHH:MM:SSZ`.
/// Returns `None` outside years `0000..=9999`.
fn format_utc_epoch(epoch: i64) -> Option<String> {
    let days = epoch.div_euclid(86_400);
    let secs_of_day = epoch.rem_euclid(86_400);
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;

    // Howard Hinnant's civil_from_days algorithm (days since 1970-01-01).
    let z = days.checked_add(719_468)?;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);
    if !(0..=9999).contains(&year) {
        return None;
    }
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z"
    ))
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_test_package(
    dir: &Path,
    version: &str,
    commit: &str,
    source_digest: &str,
    core_bytes: &[u8],
    ui_bytes: &[u8],
    cli_bytes: &[u8],
    schema_config: u32,
    schema_journal: u32,
) -> (ExpectedSourceIdentity, String) {
    fs::create_dir_all(dir.join(CLI_DIR_NAME)).unwrap();
    fs::write(dir.join("powertamer.exe"), core_bytes).unwrap();
    fs::write(dir.join("powertamer-ui.exe"), ui_bytes).unwrap();
    fs::write(dir.join(CLI_DIR_NAME).join(CLI_FILE_NAME), cli_bytes).unwrap();
    let manifest = serde_json::json!({
        "schema_version": SOURCE_PACKAGE_SCHEMA_VERSION,
        "channel": SOURCE_PACKAGE_CHANNEL,
        "arch": SOURCE_PACKAGE_ARCH,
        "version": version,
        "commit": commit,
        "source_digest": source_digest,
        "recipe_digest": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        "recipe": {
            "recipe_version": 2,
            "channel": SOURCE_PACKAGE_CHANNEL,
            "target": EXPECTED_RECIPE_TARGET,
            "identity": {
                "commit": commit,
                "epoch": 1_798_300_800i64,
                "merges": 42u64
            }
        },
        "schema_ceilings": { "config": schema_config, "journal": schema_journal },
        "source_install": 1,
        "files": [
            {
                "path": "powertamer.exe",
                "size_bytes": core_bytes.len() as u64,
                "sha256": sha256::to_hex(&sha256::digest(core_bytes)),
            },
            {
                "path": "powertamer-ui.exe",
                "size_bytes": ui_bytes.len() as u64,
                "sha256": sha256::to_hex(&sha256::digest(ui_bytes)),
            },
            {
                "path": CLI_PATH,
                "size_bytes": cli_bytes.len() as u64,
                "sha256": sha256::to_hex(&sha256::digest(cli_bytes)),
            },
        ]
    });
    let raw = serde_json::to_vec_pretty(&manifest).unwrap();
    fs::write(dir.join(MANIFEST_NAME), &raw).unwrap();
    let package_digest = sha256::to_hex(&sha256::digest(&raw));
    (
        ExpectedSourceIdentity {
            commit: commit.to_owned(),
            source_digest: source_digest.to_owned(),
        },
        package_digest,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const CORE_BYTES: &[u8] = b"core executable payload";
    const UI_BYTES: &[u8] = b"ui executable payload bytes";
    const CLI_BYTES: &[u8] = b"cli executable payload";
    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
    const SOURCE_DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const RECIPE_DIGEST: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "powertamer-source-package-{name}-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        sha256::to_hex(&sha256::digest(bytes))
    }

    fn expected_identity() -> ExpectedSourceIdentity {
        ExpectedSourceIdentity {
            commit: COMMIT.to_owned(),
            source_digest: SOURCE_DIGEST.to_owned(),
        }
    }

    fn sample_manifest_value() -> serde_json::Value {
        serde_json::json!({
            "schema_version": 1,
            "channel": "local",
            "arch": "x64",
            "version": "0.1.0-local",
            "commit": COMMIT,
            "source_digest": SOURCE_DIGEST,
            "recipe_digest": RECIPE_DIGEST,
            "recipe": {
                "recipe_version": 2,
                "identity": {
                    "commit": COMMIT,
                    "epoch": 1_798_300_800i64,
                    "merges": 42u64
                },
                "tool_commit": "1".repeat(40),
                "target": EXPECTED_RECIPE_TARGET,
                "profile": "release",
                "channel": "local",
                "future_recipe_field": true
            },
            "schema_ceilings": {
                "config": 1,
                "journal": 1
            },
            "source_install": 1,
            "files": [
                {
                    "path": "powertamer.exe",
                    "size_bytes": CORE_BYTES.len(),
                    "sha256": sha256_hex(CORE_BYTES)
                },
                {
                    "path": "powertamer-ui.exe",
                    "size_bytes": UI_BYTES.len(),
                    "sha256": sha256_hex(UI_BYTES)
                },
                {
                    "path": "cli/pwrtmr.exe",
                    "size_bytes": CLI_BYTES.len(),
                    "sha256": sha256_hex(CLI_BYTES)
                }
            ]
        })
    }

    fn write_valid_package(root: &Path, manifest: &serde_json::Value) -> (PathBuf, String) {
        let pkg = root.join("pkg");
        fs::create_dir_all(pkg.join(CLI_DIR_NAME)).unwrap();
        fs::write(pkg.join("powertamer.exe"), CORE_BYTES).unwrap();
        fs::write(pkg.join("powertamer-ui.exe"), UI_BYTES).unwrap();
        fs::write(pkg.join(CLI_DIR_NAME).join(CLI_FILE_NAME), CLI_BYTES).unwrap();
        let bytes = serde_json::to_vec(manifest).unwrap();
        let digest = sha256_hex(&bytes);
        fs::write(pkg.join(MANIFEST_NAME), &bytes).unwrap();
        (pkg, digest)
    }

    fn snapshot_tree(root: &Path) -> Vec<(String, Vec<u8>)> {
        fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
            for entry in fs::read_dir(dir).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                let rel = path
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if path.is_dir() {
                    walk(base, &path, out);
                } else {
                    out.push((rel, fs::read(&path).unwrap()));
                }
            }
        }
        let mut out = Vec::new();
        walk(root, root, &mut out);
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Consume the proposal and result printed by pt-build's end_to_end test, independently
    /// of the manifest. Only the temporary copy is modified.
    #[test]
    #[ignore = "Requires the real package produced by the Source build workflow"]
    fn verify_pt_build_output() {
        let cache = PathBuf::from(std::env::var_os("PT_BUILD_TEST_CACHE").unwrap());
        let log = fs::read_to_string(cache.with_extension("log")).unwrap();
        // Each pretty-printed JSON record starts with an unindented opening brace.
        let mut records = log
            .match_indices('{')
            .filter(|(i, _)| *i == 0 || log.as_bytes()[i - 1] == b'\n')
            .map(|(i, _)| {
                serde_json::Deserializer::from_str(&log[i..])
                    .into_iter::<serde_json::Value>()
                    .next()
                    .unwrap()
                    .unwrap()
            });
        let proposal = records.next().expect("pt-build proposal");
        let result = records.next().expect("pt-build result");
        let expected = ExpectedSourceIdentity {
            commit: std::env::var("GITHUB_SHA").unwrap(),
            source_digest: proposal["source_digest"].as_str().unwrap().to_owned(),
        };
        assert_eq!(proposal["commit"], expected.commit);
        assert_eq!(result["commit"], expected.commit);
        let digest = result["package_digest"].as_str().unwrap();
        assert!(valid_sha256(digest));
        let package = cache.join("packages").join(digest);
        assert_eq!(Path::new(result["folder"].as_str().unwrap()), package);

        let temp = TempDir::new("pt-build");
        let copy = temp.0.join("copy");
        let verified = copy_and_verify_source_package(&package, &copy, &expected).unwrap();
        assert_eq!(verified.package_digest, digest);
        assert_eq!(proposal["recipe_digest"], verified.recipe_digest);
        assert_eq!(result["version"], verified.version);

        let cli = copy.join(CLI_PATH);
        let mut bytes = fs::read(&cli).unwrap();
        bytes[0] ^= 1;
        fs::write(cli, bytes).unwrap();
        assert!(matches!(
            verify_source_package(&copy, &expected),
            Err(SourcePackageError::ChecksumMismatch { path }) if path == CLI_PATH
        ));
    }

    #[test]
    fn formats_utc_epoch_accurately() {
        assert_eq!(format_utc_epoch(0).as_deref(), Some("1970-01-01T00:00:00Z"));
        assert_eq!(
            format_utc_epoch(1_709_208_896).as_deref(),
            Some("2024-02-29T12:14:56Z")
        );
        assert_eq!(
            format_utc_epoch(1_798_300_800).as_deref(),
            Some("2026-12-26T16:00:00Z")
        );
        assert_eq!(
            format_utc_epoch(-1).as_deref(),
            Some("1969-12-31T23:59:59Z")
        );
        assert_eq!(format_utc_epoch(i64::MAX), None);
    }

    #[test]
    fn round_trips_valid_package_and_preserves_source_untouched() {
        let dir = TempDir::new("valid-roundtrip");
        let mut manifest = sample_manifest_value();
        manifest["commit_subject"] = serde_json::json!("feat(updater): verify source packages");
        manifest["future_display_note"] = serde_json::json!("ignored cleanly");
        let (pkg, expected_pkg_digest) = write_valid_package(&dir.0, &manifest);
        let before = snapshot_tree(&pkg);

        let inspected = inspect_source_package(&pkg).unwrap();
        assert_eq!(inspected.schema_version, 1);
        assert_eq!(inspected.channel, "local");
        assert_eq!(inspected.arch, "x64");
        assert_eq!(inspected.version, "0.1.0-local");
        assert_eq!(inspected.commit, COMMIT);
        assert_eq!(inspected.source_digest, SOURCE_DIGEST);
        assert_eq!(inspected.recipe_digest, RECIPE_DIGEST);
        assert_eq!(inspected.package_digest, expected_pkg_digest);
        assert_eq!(
            inspected.commit_date.as_deref(),
            Some("2026-12-26T16:00:00Z")
        );
        assert_eq!(inspected.commit_count, Some(42));
        assert_eq!(
            inspected.commit_subject.as_deref(),
            Some("feat(updater): verify source packages")
        );
        assert_eq!(
            inspected.schema_ceilings,
            SchemaCeilings {
                config: 1,
                journal: 1
            }
        );
        assert_eq!(inspected.source_install, 1);
        assert_eq!(inspected.files.len(), 3);
        assert_eq!(snapshot_tree(&pkg), before);

        let verified = verify_source_package(&pkg, &expected_identity()).unwrap();
        assert_eq!(verified, inspected);
        assert_eq!(snapshot_tree(&pkg), before);

        let dest = dir.0.join("copied").join(&expected_pkg_digest);
        let copied = copy_and_verify_source_package(&pkg, &dest, &expected_identity()).unwrap();
        assert_eq!(copied, inspected);
        assert_eq!(snapshot_tree(&dest), before);
        assert_eq!(snapshot_tree(&pkg), before);
    }

    #[test]
    fn explicit_display_metadata_overrides_recipe_fallbacks() {
        let dir = TempDir::new("explicit-display");
        let mut manifest = sample_manifest_value();
        manifest["commit_date"] = serde_json::json!("2026-12-26T17:00:00Z");
        manifest["commit_count"] = serde_json::json!(99);
        manifest["commit_subject"] = serde_json::json!("custom subject");
        let (pkg, _) = write_valid_package(&dir.0, &manifest);

        let verified = verify_source_package(&pkg, &expected_identity()).unwrap();
        assert_eq!(
            verified.commit_date.as_deref(),
            Some("2026-12-26T17:00:00Z")
        );
        assert_eq!(verified.commit_count, Some(99));
        assert_eq!(verified.commit_subject.as_deref(), Some("custom subject"));
    }

    #[test]
    fn rejects_wrong_schema_channel_and_arch() {
        let dir = TempDir::new("wrong-headers");
        let mut bad_schema = sample_manifest_value();
        bad_schema["schema_version"] = serde_json::json!(2);
        let (pkg, _) = write_valid_package(&dir.0, &bad_schema);
        assert_eq!(
            inspect_source_package(&pkg),
            Err(SourcePackageError::UnsupportedSchemaVersion(2))
        );

        for bad_channel in ["dev", "stable", "pr"] {
            let mut m = sample_manifest_value();
            m["channel"] = serde_json::json!(bad_channel);
            fs::write(pkg.join(MANIFEST_NAME), serde_json::to_vec(&m).unwrap()).unwrap();
            assert_eq!(
                inspect_source_package(&pkg),
                Err(SourcePackageError::UnsupportedChannel(
                    bad_channel.to_owned()
                ))
            );
        }

        let mut bad_arch = sample_manifest_value();
        bad_arch["arch"] = serde_json::json!("arm64");
        fs::write(
            pkg.join(MANIFEST_NAME),
            serde_json::to_vec(&bad_arch).unwrap(),
        )
        .unwrap();
        assert_eq!(
            inspect_source_package(&pkg),
            Err(SourcePackageError::UnsupportedArch("arm64".to_owned()))
        );
    }

    #[test]
    fn rejects_invalid_commit_and_digest_formats_and_mismatches() {
        let dir = TempDir::new("bad-identity");
        let (pkg, _) = write_valid_package(&dir.0, &sample_manifest_value());
        let before = snapshot_tree(&pkg);

        for bad_commit in [
            "0123456".to_owned(),
            COMMIT.to_ascii_uppercase(),
            format!("{}g", &COMMIT[..39]),
        ] {
            let mut m = sample_manifest_value();
            m["commit"] = serde_json::json!(bad_commit);
            m["recipe"]["identity"]["commit"] = serde_json::json!(bad_commit);
            let bad_dir = TempDir::new("bad-commit");
            let (bad_pkg, _) = write_valid_package(&bad_dir.0, &m);
            assert_eq!(
                inspect_source_package(&bad_pkg),
                Err(SourcePackageError::InvalidIdentityFormat { field: "commit" })
            );
        }

        for (field, bad_value) in [
            ("source_digest", "a".repeat(63)),
            ("source_digest", "A".repeat(64)),
            ("recipe_digest", "b".repeat(63)),
            ("recipe_digest", "B".repeat(64)),
        ] {
            let mut m = sample_manifest_value();
            m[field] = serde_json::json!(bad_value);
            let bad_dir = TempDir::new("bad-digest");
            let (bad_pkg, _) = write_valid_package(&bad_dir.0, &m);
            assert_eq!(
                inspect_source_package(&bad_pkg),
                Err(SourcePackageError::InvalidIdentityFormat { field })
            );
        }

        // Expected identity format checks and mismatch checks preserve package_dir.
        assert_eq!(
            verify_source_package(
                &pkg,
                &ExpectedSourceIdentity {
                    commit: "0123456".to_owned(),
                    source_digest: SOURCE_DIGEST.to_owned(),
                },
            ),
            Err(SourcePackageError::InvalidIdentityFormat {
                field: "expected_commit"
            })
        );
        assert_eq!(
            verify_source_package(
                &pkg,
                &ExpectedSourceIdentity {
                    commit: COMMIT.to_owned(),
                    source_digest: "A".repeat(64),
                },
            ),
            Err(SourcePackageError::InvalidIdentityFormat {
                field: "expected_source_digest"
            })
        );
        assert_eq!(
            verify_source_package(
                &pkg,
                &ExpectedSourceIdentity {
                    commit: "f".repeat(40),
                    source_digest: SOURCE_DIGEST.to_owned(),
                },
            ),
            Err(SourcePackageError::IdentityMismatch {
                field: "commit",
                expected: "f".repeat(40),
                actual: COMMIT.to_owned(),
            })
        );
        assert_eq!(
            verify_source_package(
                &pkg,
                &ExpectedSourceIdentity {
                    commit: COMMIT.to_owned(),
                    source_digest: "f".repeat(64),
                },
            ),
            Err(SourcePackageError::IdentityMismatch {
                field: "source_digest",
                expected: "f".repeat(64),
                actual: SOURCE_DIGEST.to_owned(),
            })
        );
        assert_eq!(snapshot_tree(&pkg), before);
    }

    #[test]
    fn rejects_manifest_missing_oversized_malformed_and_unknown_strict_fields() {
        let dir = TempDir::new("bad-manifest");
        let (pkg, _) = write_valid_package(&dir.0, &sample_manifest_value());

        // Malformed JSON
        fs::write(pkg.join(MANIFEST_NAME), b"{not json").unwrap();
        assert!(matches!(
            inspect_source_package(&pkg),
            Err(SourcePackageError::ManifestMalformed(_))
        ));

        // Unknown field inside closed `schema_ceilings` and `files[]`
        let mut extra_ceiling = sample_manifest_value();
        extra_ceiling["schema_ceilings"]["extra"] = serde_json::json!(1);
        fs::write(
            pkg.join(MANIFEST_NAME),
            serde_json::to_vec(&extra_ceiling).unwrap(),
        )
        .unwrap();
        assert!(matches!(
            inspect_source_package(&pkg),
            Err(SourcePackageError::ManifestMalformed(_))
        ));

        let mut extra_file_field = sample_manifest_value();
        extra_file_field["files"][0]["extra"] = serde_json::json!("no");
        fs::write(
            pkg.join(MANIFEST_NAME),
            serde_json::to_vec(&extra_file_field).unwrap(),
        )
        .unwrap();
        assert!(matches!(
            inspect_source_package(&pkg),
            Err(SourcePackageError::ManifestMalformed(_))
        ));

        // Oversized manifest
        let oversized = vec![b' '; (MANIFEST_MAX_BYTES + 1) as usize];
        fs::write(pkg.join(MANIFEST_NAME), &oversized).unwrap();
        assert_eq!(
            inspect_source_package(&pkg),
            Err(SourcePackageError::ManifestOversized {
                max_bytes: MANIFEST_MAX_BYTES
            })
        );

        // Missing manifest
        fs::remove_file(pkg.join(MANIFEST_NAME)).unwrap();
        assert_eq!(
            inspect_source_package(&pkg),
            Err(SourcePackageError::ManifestMissing)
        );
    }

    #[test]
    fn rejects_layout_violations_duplicates_traversal_casing_and_backslashes() {
        // Duplicate manifest entry
        {
            let dir = TempDir::new("dup-entry");
            let mut m = sample_manifest_value();
            let dup = m["files"][0].clone();
            m["files"].as_array_mut().unwrap().push(dup);
            let (pkg, _) = write_valid_package(&dir.0, &m);
            assert!(matches!(
                inspect_source_package(&pkg),
                Err(SourcePackageError::InvalidLayout(_))
            ));
        }

        // Disallowed paths: traversal, backslash, wrong casing, extra entry
        for bad_path in [
            "../powertamer.exe",
            "cli\\pwrtmr.exe",
            "CLI/pwrtmr.exe",
            "POWERTAMER.EXE",
            "cli/pwrtmr.exe:stream",
            "other.exe",
        ] {
            let dir = TempDir::new("bad-path");
            let mut m = sample_manifest_value();
            m["files"][2]["path"] = serde_json::json!(bad_path);
            let (pkg, _) = write_valid_package(&dir.0, &m);
            assert!(
                matches!(
                    inspect_source_package(&pkg),
                    Err(SourcePackageError::InvalidLayout(_))
                ),
                "expected InvalidLayout for {bad_path}"
            );
        }

        // Missing file entry in manifest
        {
            let dir = TempDir::new("missing-manifest-file");
            let mut m = sample_manifest_value();
            m["files"].as_array_mut().unwrap().pop();
            let (pkg, _) = write_valid_package(&dir.0, &m);
            assert!(matches!(
                inspect_source_package(&pkg),
                Err(SourcePackageError::InvalidLayout(_))
            ));
        }

        // Missing file on disk
        {
            let dir = TempDir::new("missing-disk-file");
            let (pkg, _) = write_valid_package(&dir.0, &sample_manifest_value());
            fs::remove_file(pkg.join("powertamer-ui.exe")).unwrap();
            let before = snapshot_tree(&pkg);
            assert!(matches!(
                inspect_source_package(&pkg),
                Err(SourcePackageError::InvalidLayout(_))
            ));
            assert_eq!(snapshot_tree(&pkg), before);
        }

        // Extra file on disk
        {
            let dir = TempDir::new("extra-disk-file");
            let (pkg, _) = write_valid_package(&dir.0, &sample_manifest_value());
            fs::write(pkg.join("extra.txt"), b"unexpected").unwrap();
            let before = snapshot_tree(&pkg);
            assert!(matches!(
                inspect_source_package(&pkg),
                Err(SourcePackageError::InvalidLayout(_))
            ));
            assert_eq!(snapshot_tree(&pkg), before);
        }

        // Extra subdirectory on disk
        {
            let dir = TempDir::new("extra-dir");
            let (pkg, _) = write_valid_package(&dir.0, &sample_manifest_value());
            fs::create_dir(pkg.join("bin")).unwrap();
            assert!(matches!(
                inspect_source_package(&pkg),
                Err(SourcePackageError::InvalidLayout(_))
            ));
        }

        // Extra file inside cli/
        {
            let dir = TempDir::new("extra-cli-file");
            let (pkg, _) = write_valid_package(&dir.0, &sample_manifest_value());
            fs::write(pkg.join(CLI_DIR_NAME).join("other.exe"), b"x").unwrap();
            assert!(matches!(
                inspect_source_package(&pkg),
                Err(SourcePackageError::InvalidLayout(_))
            ));
        }
    }

    #[test]
    fn rejects_size_and_sha256_mismatches_without_touching_source() {
        let dir = TempDir::new("checksum-mismatch");
        let (pkg, _) = write_valid_package(&dir.0, &sample_manifest_value());

        // Same size, wrong bytes -> SHA-256 mismatch
        let mut flipped = CORE_BYTES.to_vec();
        flipped[0] ^= 0xFF;
        fs::write(pkg.join("powertamer.exe"), &flipped).unwrap();
        let before = snapshot_tree(&pkg);
        assert_eq!(
            inspect_source_package(&pkg),
            Err(SourcePackageError::ChecksumMismatch {
                path: "powertamer.exe".to_owned()
            })
        );
        assert_eq!(snapshot_tree(&pkg), before);

        // Wrong size
        let mut shorter = UI_BYTES.to_vec();
        shorter.pop();
        fs::write(pkg.join("powertamer.exe"), CORE_BYTES).unwrap();
        fs::write(pkg.join("powertamer-ui.exe"), &shorter).unwrap();
        let before = snapshot_tree(&pkg);
        assert_eq!(
            inspect_source_package(&pkg),
            Err(SourcePackageError::ChecksumMismatch {
                path: "powertamer-ui.exe".to_owned()
            })
        );
        assert_eq!(snapshot_tree(&pkg), before);
    }

    #[test]
    fn enforces_schema_ceilings_against_on_disk_schemas() {
        let dir = TempDir::new("schema-ceilings");
        let (pkg, _) = write_valid_package(&dir.0, &sample_manifest_value());
        let verified = inspect_source_package(&pkg).unwrap();

        assert!(
            verified
                .check_schema_compatibility(&DiskSchemas {
                    config: 0,
                    journal: 0
                })
                .is_ok()
        );
        assert!(
            verified
                .check_schema_compatibility(&DiskSchemas {
                    config: 1,
                    journal: 1
                })
                .is_ok()
        );
        assert_eq!(
            verified.check_schema_compatibility(&DiskSchemas {
                config: 2,
                journal: 1
            }),
            Err(SourcePackageError::SchemaCeilingExceeded {
                package_config: 1,
                package_journal: 1,
                disk_config: 2,
                disk_journal: 1,
            })
        );
        assert_eq!(
            verified.check_schema_compatibility(&DiskSchemas {
                config: 1,
                journal: 2
            }),
            Err(SourcePackageError::SchemaCeilingExceeded {
                package_config: 1,
                package_journal: 1,
                disk_config: 1,
                disk_journal: 2,
            })
        );

        // Verify integration with schemas::DiskSchemas::read
        let data = TempDir::new("disk-schemas");
        fs::create_dir_all(data.0.join("config")).unwrap();
        fs::write(
            data.0.join("config").join("general.json"),
            r#"{"schema_version":2}"#,
        )
        .unwrap();
        let disk = DiskSchemas::read(&data.0).unwrap();
        assert_eq!(
            disk,
            DiskSchemas {
                config: 2,
                journal: 0
            }
        );
        assert!(matches!(
            verified.check_schema_compatibility(&disk),
            Err(SourcePackageError::SchemaCeilingExceeded { .. })
        ));
    }

    #[test]
    fn copy_failure_cleans_only_dest_and_preserves_source() {
        let dir = TempDir::new("copy-fail");
        let (pkg, _) = write_valid_package(&dir.0, &sample_manifest_value());
        let before = snapshot_tree(&pkg);
        let dest = dir.0.join("dest");

        let wrong = ExpectedSourceIdentity {
            commit: "9".repeat(40),
            source_digest: SOURCE_DIGEST.to_owned(),
        };
        assert!(matches!(
            copy_and_verify_source_package(&pkg, &dest, &wrong),
            Err(SourcePackageError::IdentityMismatch { .. })
        ));
        assert!(!dest.exists());
        assert_eq!(snapshot_tree(&pkg), before);

        // Pre-existing dest is refused without deleting it.
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("keep.txt"), b"keep").unwrap();
        assert!(matches!(
            copy_and_verify_source_package(&pkg, &dest, &expected_identity()),
            Err(SourcePackageError::InvalidLayout(_))
        ));
        assert_eq!(fs::read(dest.join("keep.txt")).unwrap(), b"keep");
        assert_eq!(snapshot_tree(&pkg), before);
    }

    #[test]
    fn refuses_ads_and_trailing_dot_and_parent_traversal_paths() {
        let dir = TempDir::new("path-safety");
        assert!(matches!(
            sanitize_dir_path(Path::new("pkg/../other")),
            Err(SourcePackageError::InvalidLayout(_))
        ));
        assert!(matches!(
            sanitize_dir_path(Path::new("pkg/.")),
            Err(SourcePackageError::UnsafeFilesystemEntry(_))
        ));
        assert!(matches!(
            inspect_source_package(Path::new(r"pkg:stream")),
            Err(SourcePackageError::UnsafeFilesystemEntry(_))
        ));
        let (pkg, _) = write_valid_package(&dir.0, &sample_manifest_value());
        let trailing = PathBuf::from(format!("{}{}", pkg.display(), std::path::MAIN_SEPARATOR));
        assert_eq!(strip_trailing_separators(&trailing), pkg);
    }

    #[cfg(windows)]
    #[test]
    fn refuses_windows_junction_root_with_trailing_separator_and_child_junction_and_ads() {
        use std::process::Command;

        let dir = TempDir::new("win-reparse");
        let (pkg, _) = write_valid_package(&dir.0, &sample_manifest_value());
        let before = snapshot_tree(&pkg);

        // Root junction (both without and with trailing backslash) must be refused.
        let root_junction = dir.0.join("pkg-junction");
        let status = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&root_junction)
            .arg(&pkg)
            .status()
            .unwrap();
        assert!(status.success(), "mklink /J failed");

        assert!(matches!(
            inspect_source_package(&root_junction),
            Err(SourcePackageError::UnsafeFilesystemEntry(_))
        ));
        let with_trailing = PathBuf::from(format!(r"{}\", root_junction.display()));
        assert!(matches!(
            inspect_source_package(&with_trailing),
            Err(SourcePackageError::UnsafeFilesystemEntry(_))
        ));
        let with_trailing_slash = PathBuf::from(format!("{}/", root_junction.display()));
        assert!(matches!(
            inspect_source_package(&with_trailing_slash),
            Err(SourcePackageError::UnsafeFilesystemEntry(_))
        ));
        let with_trailing_dot = PathBuf::from(format!(r"{}\.", root_junction.display()));
        assert!(matches!(
            inspect_source_package(&with_trailing_dot),
            Err(SourcePackageError::UnsafeFilesystemEntry(_))
        ));
        // Original package directory remains untouched.
        assert_eq!(snapshot_tree(&pkg), before);

        // Clean up junction without deleting target.
        fs::remove_dir(&root_junction).unwrap();

        // Child junction for `cli/` must be refused.
        let real_cli = dir.0.join("real-cli");
        fs::create_dir_all(&real_cli).unwrap();
        fs::write(real_cli.join(CLI_FILE_NAME), CLI_BYTES).unwrap();
        let pkg_cli = pkg.join(CLI_DIR_NAME);
        fs::remove_dir_all(&pkg_cli).unwrap();
        let status = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&pkg_cli)
            .arg(&real_cli)
            .status()
            .unwrap();
        assert!(status.success(), "child mklink /J failed");
        assert!(matches!(
            inspect_source_package(&pkg),
            Err(SourcePackageError::UnsafeFilesystemEntry(_))
        ));
        fs::remove_dir(&pkg_cli).unwrap();
        fs::create_dir_all(&pkg_cli).unwrap();
        fs::write(pkg_cli.join(CLI_FILE_NAME), CLI_BYTES).unwrap();

        // Alternate data stream on a payload file must be refused.
        let ads_path = format!("{}:evil", pkg.join("powertamer.exe").display());
        fs::write(&ads_path, b"hidden").unwrap();
        assert!(matches!(
            inspect_source_package(&pkg),
            Err(SourcePackageError::UnsafeFilesystemEntry(_))
        ));
        fs::remove_file(&ads_path).unwrap();
        assert!(inspect_source_package(&pkg).is_ok());

        // Drive root trailing separator must be preserved.
        assert_eq!(
            strip_trailing_separators(Path::new(r"C:\")),
            Path::new(r"C:\")
        );
        assert_eq!(
            strip_trailing_separators(Path::new(r"\\?\C:\")),
            Path::new(r"\\?\C:\")
        );
        assert_eq!(
            strip_trailing_separators(Path::new(r"\\?\C:\a\b\")),
            Path::new(r"\\?\C:\a\b")
        );
    }

    #[test]
    fn rejects_a_package_whose_build_does_not_know_the_source_install_path() {
        let temp = TempDir::new("path-version");
        let mut manifest = sample_manifest_value();
        manifest["source_install"] = serde_json::json!(0);
        let (package, _) = write_valid_package(&temp.0, &manifest);
        assert_eq!(
            verify_source_package(&package, &expected_identity()).unwrap_err(),
            SourcePackageError::UnsupportedSourceInstall(0)
        );
        assert!(package.is_dir());
    }

    #[test]
    fn validates_semver_and_human_facing_display_metadata() {
        let temp = TempDir::new("display-meta");

        let mut bad_version = sample_manifest_value();
        bad_version["version"] = serde_json::json!("not-a-semver");
        let (package, _) = write_valid_package(&temp.0.join("v"), &bad_version);
        assert!(matches!(
            verify_source_package(&package, &expected_identity()),
            Err(SourcePackageError::ManifestMalformed(_))
        ));

        let mut bad_date = sample_manifest_value();
        bad_date["commit_date"] = serde_json::json!("2026-12-26 16:00:00");
        let (package, _) = write_valid_package(&temp.0.join("d"), &bad_date);
        assert!(matches!(
            verify_source_package(&package, &expected_identity()),
            Err(SourcePackageError::ManifestMalformed(_))
        ));

        for (label, subject) in [
            ("ctl", "fix\nspoof".to_owned()),
            ("bidi", "fix\u{202E}exe".to_owned()),
            ("line", "fix\u{2028}spoof".to_owned()),
            ("para", "fix\u{2029}spoof".to_owned()),
            ("zwsp", "fix\u{200B}spoof".to_owned()),
            ("wj", "fix\u{2060}spoof".to_owned()),
            ("bom", "fix\u{FEFF}spoof".to_owned()),
            ("shy", "fix\u{00AD}spoof".to_owned()),
            ("tag", "fix\u{E0068}\u{E0069}".to_owned()),
            ("long", "a".repeat(MAX_COMMIT_SUBJECT_CHARS + 1)),
        ] {
            let mut bad_subject = sample_manifest_value();
            bad_subject["commit_subject"] = serde_json::json!(subject);
            let (package, _) = write_valid_package(&temp.0.join(label), &bad_subject);
            assert!(
                matches!(
                    verify_source_package(&package, &expected_identity()),
                    Err(SourcePackageError::ManifestMalformed(_))
                ),
                "expected refusal for {label}"
            );
        }

        let mut ok_meta = sample_manifest_value();
        ok_meta["commit_date"] = serde_json::json!("2026-12-26T16:00:00Z");
        ok_meta["commit_subject"] = serde_json::json!(
            // An emoji joined with U+200D (3 characters), then the longest accepted text.
            format!("👩\u{200D}💻{}", "é".repeat(MAX_COMMIT_SUBJECT_CHARS - 3))
        );
        let (package, _) = write_valid_package(&temp.0.join("ok"), &ok_meta);
        let verified = verify_source_package(&package, &expected_identity()).unwrap();
        assert_eq!(
            verified.commit_date.as_deref(),
            Some("2026-12-26T16:00:00Z")
        );
        assert_eq!(
            verified
                .commit_subject
                .as_deref()
                .map(|s| s.chars().count()),
            Some(MAX_COMMIT_SUBJECT_CHARS)
        );
    }

    #[test]
    fn optional_pt_build_is_verified_and_copied_for_local_packages() {
        const PT_BUILD_BYTES: &[u8] = b"pt-build executable payload";

        let dir = TempDir::new("pt-build-opt");
        let mut manifest = sample_manifest_value();
        manifest["files"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "path": PT_BUILD_PATH,
                "size_bytes": PT_BUILD_BYTES.len(),
                "sha256": sha256_hex(PT_BUILD_BYTES)
            }));
        let (pkg, pkg_digest) = write_valid_package(&dir.0, &manifest);
        fs::create_dir_all(pkg.join(TOOLS_DIR_NAME)).unwrap();
        fs::write(
            pkg.join(TOOLS_DIR_NAME).join(PT_BUILD_FILE_NAME),
            PT_BUILD_BYTES,
        )
        .unwrap();
        let before = snapshot_tree(&pkg);

        // Accepted and copied intact for a `local` source package regardless of running build.
        let (inspected, _) = inspect_with_raw_manifest(&pkg).unwrap();
        assert_eq!(inspected.package_digest, pkg_digest);
        assert_eq!(inspected.files.len(), 4);
        assert!(inspected.files.iter().any(|f| f.path == PT_BUILD_PATH));

        let dest = dir.0.join("copied-with-pt-build");
        let copied = copy_and_verify_source_package(&pkg, &dest, &expected_identity()).unwrap();
        assert_eq!(copied, inspected);
        assert_eq!(
            fs::read(dest.join(TOOLS_DIR_NAME).join(PT_BUILD_FILE_NAME)).unwrap(),
            PT_BUILD_BYTES
        );

        // Extra file under tools/ is rejected.
        fs::write(pkg.join(TOOLS_DIR_NAME).join("other.exe"), b"nope").unwrap();
        assert!(matches!(
            inspect_with_raw_manifest(&pkg),
            Err(SourcePackageError::InvalidLayout(_))
        ));
        fs::remove_file(pkg.join(TOOLS_DIR_NAME).join("other.exe")).unwrap();

        // Tampered digest is rejected.
        let mut tampered = PT_BUILD_BYTES.to_vec();
        tampered[0] ^= 0xAA;
        fs::write(pkg.join(TOOLS_DIR_NAME).join(PT_BUILD_FILE_NAME), &tampered).unwrap();
        assert_eq!(
            inspect_with_raw_manifest(&pkg),
            Err(SourcePackageError::ChecksumMismatch {
                path: PT_BUILD_PATH.to_owned()
            })
        );
        fs::write(
            pkg.join(TOOLS_DIR_NAME).join(PT_BUILD_FILE_NAME),
            PT_BUILD_BYTES,
        )
        .unwrap();
        assert_eq!(snapshot_tree(&pkg), before);

        // Missing tools/ directory when listed in manifest is rejected.
        fs::remove_dir_all(pkg.join(TOOLS_DIR_NAME)).unwrap();
        assert!(matches!(
            inspect_with_raw_manifest(&pkg),
            Err(SourcePackageError::InvalidLayout(_))
        ));

        // Unexpected tools/ directory when omitted from manifest is rejected.
        let no_tools_dir = TempDir::new("unexpected-tools-dir");
        let (no_tools_pkg, _) = write_valid_package(&no_tools_dir.0, &sample_manifest_value());
        fs::create_dir_all(no_tools_pkg.join(TOOLS_DIR_NAME)).unwrap();
        fs::write(
            no_tools_pkg.join(TOOLS_DIR_NAME).join(PT_BUILD_FILE_NAME),
            PT_BUILD_BYTES,
        )
        .unwrap();
        assert!(matches!(
            inspect_with_raw_manifest(&no_tools_pkg),
            Err(SourcePackageError::InvalidLayout(_))
        ));

        // Disallowed tools/* path in manifest is rejected.
        let bad_tools_dir = TempDir::new("bad-tools-entry");
        let mut bad_m = sample_manifest_value();
        bad_m["files"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "path": "tools/other.exe",
                "size_bytes": 1,
                "sha256": sha256_hex(b"x")
            }));
        let (bad_pkg, _) = write_valid_package(&bad_tools_dir.0, &bad_m);
        assert!(matches!(
            inspect_with_raw_manifest(&bad_pkg),
            Err(SourcePackageError::InvalidLayout(_))
        ));

        // Wrong casing / backslash for tools/pt-build.exe is rejected.
        for bad_path in [
            "TOOLS/pt-build.exe",
            "tools\\pt-build.exe",
            "tools/pt-build.exe:ads",
        ] {
            let case_dir = TempDir::new("bad-tools-path");
            let mut case_m = sample_manifest_value();
            case_m["files"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({
                    "path": bad_path,
                    "size_bytes": PT_BUILD_BYTES.len(),
                    "sha256": sha256_hex(PT_BUILD_BYTES)
                }));
            let (case_pkg, _) = write_valid_package(&case_dir.0, &case_m);
            assert!(
                matches!(
                    inspect_with_raw_manifest(&case_pkg),
                    Err(SourcePackageError::InvalidLayout(_))
                ),
                "expected InvalidLayout for {bad_path}"
            );
        }
    }
}
