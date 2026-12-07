//! Tray menu command icons: monochrome SVGs rendered as white alpha masks.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use resvg::tiny_skia::{Pixmap, PremultipliedColorU8, Transform};
use resvg::usvg;

/// Menu icon sizes: the 16 px WinUI icon slot at 100, 125, 150, 175 and 200 % scaling.
pub const MENU_SIZES: &[u32] = &[16, 20, 24, 28, 32];

pub struct MenuBuildOutput {
    pub files: BTreeMap<String, Vec<u8>>,
    /// `(output, size, source)` for each rendered mask.
    pub manifest_entries: Vec<(String, u32, String)>,
}

pub fn build_menu_icons(menu_dir: &Path) -> Result<MenuBuildOutput, String> {
    let icons = discover_menu_sources(menu_dir)?;
    if icons.is_empty() {
        return Err(format!(
            "{}: no <name>_<size>_regular.svg source files found",
            menu_dir.display()
        ));
    }
    let mut files = BTreeMap::new();
    let mut manifest_entries = Vec::new();
    for (name, sources) in &icons {
        let available: Vec<u32> = sources.keys().copied().collect();
        for &target in MENU_SIZES {
            let source_size = select_source_size(target, &available);
            let (file_name, path) = &sources[&source_size];
            let png = render_mask(path, target)?;
            let output = format!("menu/{name}-{target}.png");
            files.insert(output.clone(), png);
            manifest_entries.push((output, target, file_name.clone()));
        }
    }
    Ok(MenuBuildOutput {
        files,
        manifest_entries,
    })
}

/// The exact source size, else the smallest larger one, else the largest source.
fn select_source_size(target: u32, available: &[u32]) -> u32 {
    available
        .iter()
        .copied()
        .filter(|&size| size >= target)
        .min()
        .or_else(|| available.iter().copied().max())
        .expect("at least one source size")
}

type Sources = BTreeMap<String, BTreeMap<u32, (String, PathBuf)>>;

fn discover_menu_sources(menu_dir: &Path) -> Result<Sources, String> {
    let entries = fs::read_dir(menu_dir)
        .map_err(|err| format!("{}: failed to read directory: {err}", menu_dir.display()))?;
    let mut icons = Sources::new();
    for entry in entries {
        let entry =
            entry.map_err(|err| format!("{}: failed to read entry: {err}", menu_dir.display()))?;
        let path = entry.path();
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(stem) = file_name.strip_suffix("_regular.svg") else {
            continue;
        };
        let (name, size) = parse_source_stem(stem)
            .ok_or_else(|| format!("{}: expected <name>_<size>_regular.svg", path.display()))?;
        icons
            .entry(name.replace('_', "-"))
            .or_default()
            .insert(size, (file_name.to_owned(), path.clone()));
    }
    Ok(icons)
}

fn parse_source_stem(stem: &str) -> Option<(&str, u32)> {
    let (name, size) = stem.rsplit_once('_')?;
    let size = size.parse().ok().filter(|&size| size > 0)?;
    (!name.is_empty()).then_some((name, size))
}

fn render_mask(path: &Path, target: u32) -> Result<Vec<u8>, String> {
    let svg = fs::read_to_string(path)
        .map_err(|err| format!("{}: failed to read SVG: {err}", path.display()))?;
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default())
        .map_err(|err| format!("{}: failed to parse SVG: {err}", path.display()))?;
    let size = tree.size();
    if (size.width() - size.height()).abs() > 1e-3 || size.width() <= 0.0 {
        return Err(format!(
            "{}: expected a square SVG, got {}x{}",
            path.display(),
            size.width(),
            size.height()
        ));
    }
    let mut rendered = Pixmap::new(target, target).ok_or_else(|| {
        format!(
            "{}: failed to allocate {target}x{target} pixmap",
            path.display()
        )
    })?;
    let scale = target as f32 / size.width();
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut rendered.as_mut(),
    );
    let mut out = Pixmap::new(target, target).ok_or_else(|| {
        format!(
            "{}: failed to allocate {target}x{target} mask",
            path.display()
        )
    })?;
    for (dst, src) in out.pixels_mut().iter_mut().zip(rendered.pixels()) {
        let a = src.alpha();
        // Premultiplied white with alpha `a` always satisfies rgb <= a.
        *dst = PremultipliedColorU8::from_rgba(a, a, a, a)
            .unwrap_or(PremultipliedColorU8::TRANSPARENT);
    }
    out.encode_png().map_err(|err| {
        format!(
            "{}: failed to encode {target}px mask: {err}",
            path.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{parse_source_stem, select_source_size};

    #[test]
    fn parses_fluent_source_names() {
        assert_eq!(
            parse_source_stem("drink_coffee_20"),
            Some(("drink_coffee", 20))
        );
        assert_eq!(parse_source_stem("drink_coffee"), None);
        assert_eq!(parse_source_stem("_16"), None);
    }

    #[test]
    fn selects_exact_then_larger_then_largest_source() {
        let available = [16, 20, 24];
        assert_eq!(select_source_size(20, &available), 20);
        assert_eq!(select_source_size(18, &available), 20);
        assert_eq!(select_source_size(32, &available), 24);
    }
}
