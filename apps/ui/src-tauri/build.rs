#[path = "../../../crates/powertamer/src/build_info/environment.rs"]
mod environment;
#[path = "../../../crates/powertamer/src/build_info/identity.rs"]
mod identity;

use std::env;
use std::path::{Path, PathBuf};

fn main() {
    for path in [
        "build.rs",
        "../../../crates/powertamer/src/build_info/environment.rs",
        "../../../crates/powertamer/src/build_info/identity.rs",
    ] {
        environment::watch(Path::new(path));
    }
    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let (version, _) =
        environment::resolve(&manifest_dir.join("../../.."), env!("CARGO_PKG_VERSION"));
    println!("cargo:rustc-env=POWERTAMER_SEMVER={}", version.semver);
    println!("cargo:rustc-env=POWERTAMER_BUILD_LABEL={}", version.label);
    println!("cargo:rustc-env=POWERTAMER_DIRTY={}", version.dirty);

    let manifest = tauri_build::AppManifest::new().commands(&[
        "get_shell_state",
        "finish_startup",
        "section_list",
        "section_get",
        "section_patch",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("failed to generate Tauri build metadata");
}
