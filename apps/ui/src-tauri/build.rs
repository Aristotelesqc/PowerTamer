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
    let (version, git) =
        environment::resolve(&manifest_dir.join("../../.."), env!("CARGO_PKG_VERSION"));
    println!("cargo:rustc-env=POWERTAMER_SEMVER={}", version.semver);
    println!("cargo:rustc-env=POWERTAMER_BUILD_LABEL={}", version.label);
    println!("cargo:rustc-env=POWERTAMER_DIRTY={}", version.dirty);
    if let Some(git) = git {
        println!("cargo:rustc-env=POWERTAMER_COMMIT_SHA7={}", &git.sha[..7]);
    }

    // Exploration commands and their capability exist only in mock-capable builds (ADR 0022).
    // The stable build never reads `capabilities-mock/`, so its bundle has no trace of them.
    const COMMANDS: &[&str] = &[
        "get_shell_state",
        "finish_startup",
        "section_list",
        "section_get",
        "section_patch",
        "identify_monitors",
        "open_display_settings",
        "section_action",
    ];
    const MOCK_COMMANDS: &[&str] = &[
        "get_shell_state",
        "finish_startup",
        "section_list",
        "section_get",
        "section_patch",
        "identify_monitors",
        "open_display_settings",
        "section_action",
        "exploration_admission",
        "exploration_get",
        "exploration_set",
    ];
    let (commands, pattern) = if version.allows_mock() {
        (MOCK_COMMANDS, "capabilities*/*.json")
    } else {
        (COMMANDS, "capabilities/*.json")
    };
    let manifest = tauri_build::AppManifest::new().commands(commands);
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(manifest)
            .capabilities_path_pattern(pattern),
    )
    .expect("failed to generate Tauri build metadata");
}
