#[path = "../powertamer/src/build_info/environment.rs"]
mod environment;
#[path = "../powertamer/src/build_info/identity.rs"]
mod identity;

fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    for file in [
        "build.rs",
        "../powertamer/src/build_info/environment.rs",
        "../powertamer/src/build_info/identity.rs",
    ] {
        environment::watch(std::path::Path::new(file));
    }
    let (version, git) = environment::resolve(root, env!("CARGO_PKG_VERSION"));
    if let Some(git) = git {
        println!("cargo:rustc-env=POWERTAMER_COMMIT_SHA={}", git.sha);
    }
    println!("cargo:rustc-env=POWERTAMER_DIRTY={}", version.dirty);
    println!("cargo:rustc-env=POWERTAMER_SEMVER={}", version.semver);
    println!("cargo:rustc-env=POWERTAMER_BUILD_LABEL={}", version.label);
}
