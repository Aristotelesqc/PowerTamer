#[path = "src/build_info/environment.rs"]
mod environment;
#[path = "src/build_info/identity.rs"]
mod identity;

use std::env;
use std::path::{Path, PathBuf};

fn main() {
    for path in [
        "build.rs",
        "powertamer.manifest",
        "src/build_info/identity.rs",
        "src/build_info/environment.rs",
    ] {
        environment::watch(Path::new(path));
    }

    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest_dir.parent().unwrap().parent().unwrap();
    let (version, git) = environment::resolve(root, env!("CARGO_PKG_VERSION"));

    println!("cargo:rustc-env=POWERTAMER_SEMVER={}", version.semver);
    println!("cargo:rustc-env=POWERTAMER_BUILD_LABEL={}", version.label);
    println!("cargo:rustc-env=POWERTAMER_DIRTY={}", version.dirty);
    if let Some(git) = git {
        println!("cargo:rustc-env=POWERTAMER_COMMIT_SHA={}", git.sha);
        println!("cargo:rustc-env=POWERTAMER_COMMIT_SHA7={}", &git.sha[..7]);
        println!("cargo:rustc-env=POWERTAMER_BUILD_EPOCH={}", git.epoch);
        if let Some(count) = git.merge_count {
            println!("cargo:rustc-env=POWERTAMER_MERGE_COUNT={count}");
        }
    }

    // Keep the metadata record in the PE even when only the CLI fields are read.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let prefix = if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86") {
            "_"
        } else {
            ""
        };
        println!("cargo:rustc-link-arg-bin=powertamer=/INCLUDE:{prefix}POWERTAMER_BUILD_INFO");

        if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let manifest = manifest_dir.join("powertamer.manifest");
            println!("cargo:rustc-link-arg-bin=powertamer=/MANIFEST:EMBED");
            println!("cargo:rustc-link-arg-bin=powertamer=/MANIFESTUAC:NO");
            println!(
                "cargo:rustc-link-arg-bin=powertamer=/MANIFESTINPUT:{}",
                manifest.display()
            );
        }
    }
}
