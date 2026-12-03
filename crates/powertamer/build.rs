use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=powertamer.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
            .join("powertamer.manifest");
        println!("cargo:rustc-link-arg-bin=powertamer=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bin=powertamer=/MANIFESTUAC:NO");
        println!(
            "cargo:rustc-link-arg-bin=powertamer=/MANIFESTINPUT:{}",
            manifest.display()
        );
    }
}
