use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;

use crate::ico;

pub const APP_SIZES: &[u32] = &[16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256];

pub struct AppBuildOutput {
    pub files: BTreeMap<String, Vec<u8>>,
    pub manifest_entries: Vec<(u32, String)>,
}

/// Selects the exact matching source size or the smallest larger source size.
pub fn select_source_size(target: u32, available: &[u32]) -> Option<u32> {
    available.iter().copied().filter(|&s| s >= target).min()
}

pub fn build_app_icons(app_dir: &Path) -> Result<AppBuildOutput, String> {
    build_icon_set(app_dir, "app-", "app", "powertamer.ico")
}

pub fn build_mock_app_icons(app_dir: &Path) -> Result<AppBuildOutput, String> {
    build_icon_set(app_dir, "app-mock-", "app-mock", "powertamer-mock.ico")
}

fn build_icon_set(
    app_dir: &Path,
    svg_prefix: &str,
    out_dir: &str,
    ico_name: &str,
) -> Result<AppBuildOutput, String> {
    let sources = discover_app_sources(app_dir, svg_prefix)?;
    if sources.is_empty() {
        return Err(format!(
            "{}: no {svg_prefix}*.svg source files found",
            app_dir.display()
        ));
    }

    let available: Vec<u32> = sources.keys().copied().collect();
    let mut trees: BTreeMap<u32, usvg::Tree> = BTreeMap::new();
    let mut files = BTreeMap::new();
    let mut ico_pngs: Vec<(u32, Vec<u8>)> = Vec::with_capacity(APP_SIZES.len());
    let mut manifest_entries = Vec::with_capacity(APP_SIZES.len());

    for &target_size in APP_SIZES {
        let source_size = select_source_size(target_size, &available).ok_or_else(|| {
            format!(
                "{}: no source SVG large enough for target size {target_size}",
                app_dir.display()
            )
        })?;
        let (source_name, source_path) = &sources[&source_size];
        if let std::collections::btree_map::Entry::Vacant(slot) = trees.entry(source_size) {
            slot.insert(load_svg_tree(source_path)?);
        }
        let tree = &trees[&source_size];

        let png = render_app_png(tree, target_size, source_path)?;
        files.insert(
            format!("{out_dir}/{svg_prefix}{target_size}.png"),
            png.clone(),
        );
        ico_pngs.push((target_size, png));
        manifest_entries.push((target_size, source_name.clone()));
    }

    let ico_refs: Vec<(u32, &[u8])> = ico_pngs
        .iter()
        .map(|(size, bytes)| (*size, bytes.as_slice()))
        .collect();
    let ico_bytes = ico::build_ico(&ico_refs)
        .map_err(|err| format!("{}: failed to build {ico_name}: {err}", app_dir.display()))?;
    files.insert(format!("{out_dir}/{ico_name}"), ico_bytes);

    Ok(AppBuildOutput {
        files,
        manifest_entries,
    })
}

fn discover_app_sources(
    app_dir: &Path,
    svg_prefix: &str,
) -> Result<BTreeMap<u32, (String, PathBuf)>, String> {
    let read_dir = fs::read_dir(app_dir)
        .map_err(|err| format!("{}: failed to read directory: {err}", app_dir.display()))?;

    let mut sources = BTreeMap::new();
    for entry in read_dir {
        let entry = entry.map_err(|err| {
            format!(
                "{}: failed to read directory entry: {err}",
                app_dir.display()
            )
        })?;
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("svg") {
            continue;
        }
        let file_name = entry
            .file_name()
            .into_string()
            .map_err(|_| format!("{}: non-UTF-8 SVG file name", path.display()))?;
        let size = parse_app_svg_size(&file_name, svg_prefix, &path)?;
        if sources.insert(size, (file_name, path.clone())).is_some() {
            return Err(format!(
                "{}: duplicate app source size {size}",
                path.display()
            ));
        }
    }

    Ok(sources)
}

fn parse_app_svg_size(file_name: &str, svg_prefix: &str, path: &Path) -> Result<u32, String> {
    let rest = file_name
        .strip_prefix(svg_prefix)
        .and_then(|s| s.strip_suffix(".svg"))
        .ok_or_else(|| format!("{}: expected {svg_prefix}<size>.svg", path.display()))?;
    let size = rest
        .parse::<u32>()
        .map_err(|_| format!("{}: invalid size in app SVG file name", path.display()))?;
    if size == 0 || format!("{svg_prefix}{size}.svg") != file_name {
        return Err(format!(
            "{}: non-canonical size in app SVG file name",
            path.display()
        ));
    }
    Ok(size)
}

fn load_svg_tree(path: &Path) -> Result<usvg::Tree, String> {
    let svg = fs::read_to_string(path)
        .map_err(|err| format!("{}: failed to read SVG: {err}", path.display()))?;
    parse_app_svg(&svg, path)
}

fn parse_app_svg(svg: &str, path: &Path) -> Result<usvg::Tree, String> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default())
        .map_err(|err| format!("{}: failed to parse SVG: {err}", path.display()))?;
    let svg_size = tree.size();
    let width = svg_size.width();
    let height = svg_size.height();
    if width <= 0.0 || height <= 0.0 {
        return Err(format!(
            "{}: SVG has non-positive dimensions",
            path.display()
        ));
    }
    if (width - height).abs() > 1e-3 {
        return Err(format!(
            "{}: expected square app SVG, got {width}x{height}",
            path.display()
        ));
    }
    Ok(tree)
}

fn render_app_png(
    tree: &usvg::Tree,
    target_size: u32,
    source_path: &Path,
) -> Result<Vec<u8>, String> {
    let mut pixmap = Pixmap::new(target_size, target_size).ok_or_else(|| {
        format!(
            "{}: failed to allocate {target_size}x{target_size} pixmap",
            source_path.display()
        )
    })?;
    let scale = target_size as f32 / tree.size().width();
    let transform = Transform::from_scale(scale, scale);
    resvg::render(tree, transform, &mut pixmap.as_mut());
    pixmap.encode_png().map_err(|err| {
        format!(
            "{}: failed to encode {target_size}px PNG: {err}",
            source_path.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{APP_SIZES, parse_app_svg, parse_app_svg_size, select_source_size};

    #[test]
    fn selects_exact_or_smallest_larger_source() {
        let base = [16, 24, 32, 48, 256];
        let expected = [
            (16, 16),
            (20, 24),
            (24, 24),
            (30, 32),
            (32, 32),
            (36, 48),
            (40, 48),
            (48, 48),
            (60, 256),
            (64, 256),
            (72, 256),
            (80, 256),
            (96, 256),
            (256, 256),
        ];
        assert_eq!(APP_SIZES.len(), expected.len());
        for (target, want) in expected {
            assert_eq!(select_source_size(target, &base), Some(want));
        }
    }

    #[test]
    fn picks_newly_added_hand_tuned_size_automatically() {
        let with_20 = [16, 20, 24, 32, 48, 256];
        assert_eq!(select_source_size(20, &with_20), Some(20));
        assert_eq!(select_source_size(24, &with_20), Some(24));
        assert_eq!(select_source_size(30, &with_20), Some(32));
    }

    #[test]
    fn returns_none_when_no_source_is_large_enough() {
        assert_eq!(select_source_size(512, &[16, 24, 32, 48, 256]), None);
        assert_eq!(select_source_size(16, &[]), None);
    }

    #[test]
    fn rejects_non_square_app_svg() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="24"/>"#;
        let Err(err) = parse_app_svg(svg, Path::new("app-48.svg")) else {
            panic!("expected non-square SVG to fail");
        };
        assert!(err.contains("app-48.svg"), "error was: {err}");

        let square = r#"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48"/>"#;
        assert!(parse_app_svg(square, Path::new("app-48.svg")).is_ok());
    }

    #[test]
    fn parses_mock_app_svg_names() {
        assert_eq!(
            parse_app_svg_size("app-mock-48.svg", "app-mock-", Path::new("app-mock-48.svg"))
                .expect("valid mock svg name"),
            48
        );
        assert!(parse_app_svg_size("app-48.svg", "app-mock-", Path::new("app-48.svg")).is_err());
    }
}
