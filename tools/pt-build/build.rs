//! Embeds the commit that this tool was built from, so it can prove that it comes from merged code.

#[path = "../../crates/powertamer/src/build_info/environment.rs"]
mod environment;
#[allow(dead_code, reason = "This tool only needs the commit")]
#[path = "../../crates/powertamer/src/build_info/identity.rs"]
mod identity;

use std::path::Path;

fn main() {
    for path in [
        "build.rs",
        "../../crates/powertamer/src/build_info/environment.rs",
        "../../crates/powertamer/src/build_info/identity.rs",
    ] {
        environment::watch(Path::new(path));
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (version, git) = environment::resolve(&root, env!("CARGO_PKG_VERSION"));
    if let Some(git) = git
        && !version.dirty
    {
        println!("cargo:rustc-env=PT_BUILD_COMMIT={}", git.sha);
    }
}
