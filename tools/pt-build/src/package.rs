//! The finished package: the executables beside each other, and a manifest that names them.

use crate::Result;
use crate::cache::{Cache, failed, remove_dir};
use crate::prepare::{Prepared, to_json};
use crate::recipe::Recipe;
use crate::sha256;
use crate::source::{Listing, new_hasher};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const CORE: &str = "powertamer.exe";
pub(crate) const CLIENT: &str = "pwrtmr.exe";
/// Where each program goes in the package, and its name in the build folder. Only files that the
/// installer installs, at the same place (ADR 0034 §2, ADR 0035 §11).
pub(crate) const FILES: [(&str, &str); 3] = [
    (CORE, CORE),
    ("powertamer-ui.exe", "powertamer-ui.exe"),
    ("cli/pwrtmr.exe", CLIENT),
];
const MANIFEST: &str = "manifest.json";
const COMPATIBILITY: &str = "crates/powertamer/compatibility.json";

/// What the installed core must know before it accepts a source package (ADR 0044 §1). It comes from
/// the sealed copy, because this tool may be from another commit.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Compatibility {
    schema_ceilings: SchemaCeilings,
    /// The version of the source install that the build supports, or 0.
    source_install: u32,
}

/// The highest data versions that the build reads (ADR 0009 §3).
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SchemaCeilings {
    config: u32,
    journal: u32,
}

impl Compatibility {
    pub(crate) fn read(source: &Path, listing: &Listing) -> Result<Self> {
        if listing.sha256(COMPATIBILITY).is_err() {
            return Err(
                "this commit is too old: it does not say which settings and data it can read"
                    .into(),
            );
        }
        let path = source.join(COMPATIBILITY);
        let text = fs::read_to_string(&path).map_err(|error| failed("read", &path, &error))?;
        serde_json::from_str(&text).map_err(|error| {
            format!(
                "{COMPATIBILITY} of this commit is not what this pt-build knows. Build pt-build from a newer commit: {error}"
            )
        })
    }
}

/// Its hashes prove that the files are intact, not who made them (ADR 0029 §2).
#[derive(Serialize)]
struct Manifest<'a> {
    schema_version: u32,
    channel: &'static str,
    arch: &'static str,
    version: &'a str,
    commit: &'a str,
    source_digest: String,
    recipe_digest: String,
    recipe: &'a Recipe,
    #[serde(flatten)]
    compatibility: &'a Compatibility,
    files: Vec<PackagedFile>,
}

#[derive(Serialize)]
struct PackagedFile {
    path: &'static str,
    size_bytes: u64,
    sha256: String,
}

/// What `compile` prints.
#[derive(Serialize)]
struct Finished<'a> {
    folder: &'a Path,
    package_digest: &'a str,
    version: &'a str,
    commit: &'a str,
}

/// Copies the executables of `built` into a folder named by the digest of its manifest, then deletes
/// the package it replaces. A file of the old one that is still open does not lose the new one.
pub(crate) fn store(
    cache: &Cache,
    built: &Path,
    version: &str,
    prepared: &Prepared,
    compatibility: &Compatibility,
) -> Result<String> {
    let packages = cache.packages();
    fs::create_dir_all(&packages).map_err(|error| failed("create", &packages, &error))?;
    let draft = packages.join("new");
    remove_dir(&draft)?;
    fs::create_dir(&draft).map_err(|error| failed("create", &draft, &error))?;
    let mut files = Vec::new();
    for (path, name) in FILES {
        let copy = draft.join(path);
        if let Some(folder) = copy.parent() {
            fs::create_dir_all(folder).map_err(|error| failed("create", folder, &error))?;
        }
        let program = built.join(name);
        fs::copy(&program, &copy).map_err(|error| failed("copy", &program, &error))?;
        let (size_bytes, sha256) =
            sha256::file_size_and_sha256(&copy).map_err(|error| failed("read", &copy, &error))?;
        files.push(PackagedFile {
            path,
            size_bytes,
            sha256,
        });
    }
    let commit = prepared.recipe.identity.commit.as_str();
    let manifest = to_json(&Manifest {
        schema_version: 1,
        channel: "local",
        arch: "x64",
        version,
        commit,
        source_digest: prepared.source.digest()?,
        recipe_digest: prepared.recipe.digest()?,
        recipe: &prepared.recipe,
        compatibility,
        files,
    })?;
    let path = draft.join(MANIFEST);
    fs::write(&path, &manifest).map_err(|error| failed("write", &path, &error))?;
    let mut hasher = new_hasher()?;
    hasher.update(manifest.as_bytes());
    let digest = sha256::to_hex(&hasher.finish());

    let folder = packages.join(&digest);
    remove_dir(&folder)?;
    fs::rename(&draft, &folder).map_err(|error| failed("rename", &draft, &error))?;
    for old in others(&packages, &folder)? {
        if let Err(reason) = remove_dir(&old) {
            eprintln!("pt-build: the last package stays until the next build: {reason}");
        }
    }
    to_json(&Finished {
        folder: &folder,
        package_digest: &digest,
        version,
        commit,
    })
}

fn others(packages: &Path, kept: &Path) -> Result<Vec<PathBuf>> {
    let entries = fs::read_dir(packages).map_err(|error| failed("read", packages, &error))?;
    let mut others = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|error| failed("read", packages, &error))?
            .path();
        if path != kept {
            others.push(path);
        }
    }
    Ok(others)
}
