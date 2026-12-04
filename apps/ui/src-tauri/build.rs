fn main() {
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
