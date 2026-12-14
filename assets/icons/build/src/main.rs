mod app;
mod brand;
mod ico;
mod json;
mod menu;
mod tray;

use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Generate,
    Check,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<(), String> {
    let mode = parse_args(env::args().skip(1))?;

    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let icons_dir = manifest_dir.parent().ok_or_else(|| {
        format!(
            "{}: CARGO_MANIFEST_DIR has no parent directory",
            manifest_dir.display()
        )
    })?;
    let assets_dir = icons_dir.parent().ok_or_else(|| {
        format!(
            "{}: icons directory has no parent directory",
            icons_dir.display()
        )
    })?;
    let app_dir = icons_dir.join("app");
    let app_mock_dir = icons_dir.join("app-mock");
    let brand_dir = assets_dir.join("brand");
    let tray_dir = icons_dir.join("tray");
    let menu_dir = icons_dir.join("menu");
    let generated_dir = icons_dir.join("generated");

    let app_out = app::build_app_icons(&app_dir)?;
    let app_mock_out = app::build_mock_app_icons(&app_mock_dir)?;
    let brand_out = brand::build_brand_assets(&brand_dir, &app_dir.join("app-256.svg"))?;
    let tray_out = tray::build_tray_icons(&tray_dir)?;
    let menu_out = menu::build_menu_icons(&menu_dir)?;

    let summary = &tray_out.tint_summary;
    println!(
        "Tint check passed: {} glyphs across {} themes checked (max channel diff: {}).",
        summary.glyph_count, summary.theme_count, summary.max_diff
    );
    println!(
        "Brand assets rendered: {} PNGs using {} bundled Selawik font faces.",
        brand_out.files.len(),
        brand_out.font_faces
    );

    let manifest = serialize_manifest(&app_out, &app_mock_out, &brand_out, &menu_out, &tray_out);
    let mut expected = BTreeMap::new();
    expected.extend(app_out.files);
    expected.extend(app_mock_out.files);
    expected.extend(brand_out.files);
    expected.extend(tray_out.files);
    expected.extend(menu_out.files);
    expected.insert("manifest.json".to_string(), manifest.into_bytes());

    match mode {
        Mode::Generate => write_generated(&generated_dir, &expected),
        Mode::Check => check_generated(&generated_dir, &expected),
    }
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Mode, String> {
    match (args.next(), args.next()) {
        (None, None) => Ok(Mode::Generate),
        (Some(flag), None) if flag == "--check" => Ok(Mode::Check),
        _ => Err("usage: powertamer-icon-build [--check]".to_string()),
    }
}

fn serialize_manifest(
    app_out: &app::AppBuildOutput,
    app_mock_out: &app::AppBuildOutput,
    brand_out: &brand::BrandBuildOutput,
    menu_out: &menu::MenuBuildOutput,
    tray_out: &tray::TrayBuildOutput,
) -> String {
    let mut out = String::new();
    out.push_str("{\n");

    // Top-level keys are written in alphabetical order: app, appMock, brand, menu, rings, roles, tray.
    out.push_str("  \"app\": [\n");
    for (idx, (size, source)) in app_out.manifest_entries.iter().enumerate() {
        let comma = if idx + 1 < app_out.manifest_entries.len() {
            ","
        } else {
            ""
        };
        // Writing to a String is infallible.
        let _ = writeln!(
            out,
            "    {{ \"size\": {size}, \"source\": {} }}{comma}",
            json::escape_string(source)
        );
    }
    out.push_str("  ],\n");

    out.push_str("  \"appMock\": [\n");
    for (idx, (size, source)) in app_mock_out.manifest_entries.iter().enumerate() {
        let comma = if idx + 1 < app_mock_out.manifest_entries.len() {
            ","
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "    {{ \"size\": {size}, \"source\": {} }}{comma}",
            json::escape_string(source)
        );
    }
    out.push_str("  ],\n");

    out.push_str("  \"brand\": [\n");
    for (idx, entry) in brand_out.manifest_entries.iter().enumerate() {
        let comma = if idx + 1 < brand_out.manifest_entries.len() {
            ","
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "    {{ \"output\": {}, \"width\": {}, \"height\": {}, \"source\": {} }}{comma}",
            json::escape_string(&entry.output),
            entry.width,
            entry.height,
            json::escape_string(&entry.source)
        );
    }
    out.push_str("  ],\n");

    out.push_str("  \"menu\": [\n");
    for (idx, (output, size, source)) in menu_out.manifest_entries.iter().enumerate() {
        let comma = if idx + 1 < menu_out.manifest_entries.len() {
            ","
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "    {{ \"output\": {}, \"size\": {size}, \"source\": {} }}{comma}",
            json::escape_string(output),
            json::escape_string(source)
        );
    }
    out.push_str("  ],\n");

    out.push_str("  \"rings\": [\n");
    for (idx, ring) in tray_out.rings.iter().enumerate() {
        let comma = if idx + 1 < tray_out.rings.len() {
            ","
        } else {
            ""
        };
        let _ = writeln!(out, "    {}{comma}", json::escape_string(ring));
    }
    out.push_str("  ],\n");

    out.push_str("  \"roles\": [\n");
    for (idx, role) in tray_out.role_order.iter().enumerate() {
        let comma = if idx + 1 < tray_out.role_order.len() {
            ","
        } else {
            ""
        };
        let _ = writeln!(out, "    {}{comma}", json::escape_string(role));
    }
    out.push_str("  ],\n");

    out.push_str("  \"tray\": {\n");
    let tray_count = tray_out.tray_roles.len();
    for (idx, (stem, roles)) in tray_out.tray_roles.iter().enumerate() {
        let comma = if idx + 1 < tray_count { "," } else { "" };
        let formatted_roles: Vec<String> = roles.iter().map(|r| json::escape_string(r)).collect();
        let _ = writeln!(
            out,
            "    {}: [{}]{comma}",
            json::escape_string(stem),
            formatted_roles.join(", ")
        );
    }
    out.push_str("  }\n");

    out.push_str("}\n");
    out
}

fn write_generated(generated_dir: &Path, files: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    if generated_dir.exists() {
        fs::remove_dir_all(generated_dir).map_err(|err| {
            format!(
                "{}: failed to remove directory: {err}",
                generated_dir.display()
            )
        })?;
    }
    fs::create_dir_all(generated_dir).map_err(|err| {
        format!(
            "{}: failed to create directory: {err}",
            generated_dir.display()
        )
    })?;

    for (rel_path, bytes) in files {
        let dest = generated_dir.join(rel_path);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|err| {
                format!("{}: failed to create directory: {err}", parent.display())
            })?;
        }
        fs::write(&dest, bytes)
            .map_err(|err| format!("{}: failed to write file: {err}", dest.display()))?;
    }

    Ok(())
}

fn check_generated(
    generated_dir: &Path,
    expected: &BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let actual = collect_existing_files(generated_dir)?;
    let mut diffs = Vec::new();

    for (rel_path, expected_bytes) in expected {
        match actual.get(rel_path) {
            None => diffs.push(format!("missing: generated/{rel_path}")),
            Some(disk_path) => {
                let disk_bytes = fs::read(disk_path).map_err(|err| {
                    format!("{}: failed to read file: {err}", disk_path.display())
                })?;
                if &disk_bytes != expected_bytes {
                    diffs.push(format!("differs: generated/{rel_path}"));
                }
            }
        }
    }

    for rel_path in actual.keys() {
        if !expected.contains_key(rel_path) {
            diffs.push(format!("extra: generated/{rel_path}"));
        }
    }

    if !diffs.is_empty() {
        for line in &diffs {
            eprintln!("{line}");
        }
        return Err(format!(
            "{}: {} mismatch(es) found against generated outputs",
            generated_dir.display(),
            diffs.len()
        ));
    }

    Ok(())
}

fn collect_existing_files(root: &Path) -> Result<BTreeMap<String, PathBuf>, String> {
    let mut out = BTreeMap::new();
    if !root.exists() {
        return Ok(out);
    }
    walk_dir(root, root, &mut out)?;
    Ok(out)
}

fn walk_dir(
    root: &Path,
    current: &Path,
    out: &mut BTreeMap<String, PathBuf>,
) -> Result<(), String> {
    let read_dir = fs::read_dir(current)
        .map_err(|err| format!("{}: failed to read directory: {err}", current.display()))?;
    let mut entries = Vec::new();
    for entry in read_dir {
        let entry = entry.map_err(|err| {
            format!(
                "{}: failed to read directory entry: {err}",
                current.display()
            )
        })?;
        entries.push(entry.path());
    }
    entries.sort();

    for path in entries {
        if path.is_dir() {
            walk_dir(root, &path, out)?;
        } else {
            let rel = path.strip_prefix(root).map_err(|err| {
                format!("{}: failed to compute relative path: {err}", path.display())
            })?;
            let rel_str = rel
                .components()
                .map(|c| {
                    c.as_os_str()
                        .to_str()
                        .ok_or_else(|| format!("{}: non-UTF-8 path component", path.display()))
                })
                .collect::<Result<Vec<_>, _>>()?
                .join("/");
            out.insert(rel_str, path);
        }
    }
    Ok(())
}
