use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;

const BUNDLED_FONTS: &[&str] = &["selawk.ttf", "selawksb.ttf", "selawkb.ttf"];
const BUNDLED_FAMILY: &str = "Selawik";
const ALIASED_FAMILIES: &[&str] = &[
    "Segoe UI Variable Display",
    "Segoe UI Variable Text",
    "Segoe UI",
];

struct BrandSpec {
    source: &'static str,
    output: &'static str,
    width: u32,
    height: u32,
}

const BRAND_SPECS: &[BrandSpec] = &[
    BrandSpec {
        source: "banner-dark.svg",
        output: "brand/banner-dark.png",
        width: 1280,
        height: 320,
    },
    BrandSpec {
        source: "banner-dark.svg",
        output: "brand/banner-dark@2x.png",
        width: 2560,
        height: 640,
    },
    BrandSpec {
        source: "banner-light.svg",
        output: "brand/banner-light.png",
        width: 1280,
        height: 320,
    },
    BrandSpec {
        source: "banner-light.svg",
        output: "brand/banner-light@2x.png",
        width: 2560,
        height: 640,
    },
    BrandSpec {
        source: "social-preview.svg",
        output: "brand/social-preview.png",
        width: 1280,
        height: 640,
    },
];

pub struct BrandManifestEntry {
    pub output: String,
    pub width: u32,
    pub height: u32,
    pub source: String,
}

pub struct BrandBuildOutput {
    pub files: BTreeMap<String, Vec<u8>>,
    pub manifest_entries: Vec<BrandManifestEntry>,
    pub font_faces: usize,
}

pub fn build_brand_assets(brand_dir: &Path) -> Result<BrandBuildOutput, String> {
    let fonts_dir = brand_dir.join("fonts");
    let fontdb = load_bundled_fonts(&fonts_dir)?;
    let font_faces = fontdb.len();

    let mut trees: BTreeMap<&'static str, usvg::Tree> = BTreeMap::new();
    let mut files = BTreeMap::new();
    let mut manifest_entries = Vec::with_capacity(BRAND_SPECS.len());

    for spec in BRAND_SPECS {
        let source_path = brand_dir.join(spec.source);
        if let std::collections::btree_map::Entry::Vacant(slot) = trees.entry(spec.source) {
            let svg = fs::read_to_string(&source_path)
                .map_err(|err| format!("{}: failed to read SVG: {err}", source_path.display()))?;
            slot.insert(parse_brand_svg(&svg, &source_path, &fontdb)?);
        }
        let tree = &trees[spec.source];

        let png = render_brand_png(tree, spec.width, spec.height, &source_path)?;
        files.insert(spec.output.to_string(), png);
        manifest_entries.push(BrandManifestEntry {
            output: spec.output.to_string(),
            width: spec.width,
            height: spec.height,
            source: spec.source.to_string(),
        });
    }

    Ok(BrandBuildOutput {
        files,
        manifest_entries,
        font_faces,
    })
}

fn load_bundled_fonts(fonts_dir: &Path) -> Result<Arc<usvg::fontdb::Database>, String> {
    // Start with an empty database and never load system fonts so renders stay identical across machines.
    let mut db = usvg::fontdb::Database::new();

    for file_name in BUNDLED_FONTS {
        let font_path = fonts_dir.join(file_name);
        let bytes = fs::read(&font_path).map_err(|err| {
            format!(
                "{}: failed to read bundled font: {err}",
                font_path.display()
            )
        })?;
        let before = db.len();
        db.load_font_data(bytes);
        if db.len() == before {
            return Err(format!(
                "{}: bundled font file produced no loadable faces",
                font_path.display()
            ));
        }
    }

    db.set_sans_serif_family(BUNDLED_FAMILY);
    Ok(Arc::new(db))
}

fn parse_brand_svg(
    svg: &str,
    path: &Path,
    fontdb: &Arc<usvg::fontdb::Database>,
) -> Result<usvg::Tree, String> {
    let expected_texts = count_svg_text_elements(svg);
    let mapped_svg = map_svg_font_families(svg);
    let options = make_usvg_options(fontdb);

    let tree = usvg::Tree::from_str(&mapped_svg, &options)
        .map_err(|err| format!("{}: failed to parse SVG: {err}", path.display()))?;
    let svg_size = tree.size();
    if svg_size.width() <= 0.0 || svg_size.height() <= 0.0 {
        return Err(format!(
            "{}: SVG has non-positive dimensions",
            path.display()
        ));
    }

    let rendered_texts = count_rendered_text_nodes(tree.root());
    if expected_texts > 0 && rendered_texts < expected_texts {
        let missing = expected_texts - rendered_texts;
        return Err(format!(
            "{}: {missing} of {expected_texts} <text> element(s) matched no bundled font",
            path.display()
        ));
    }

    Ok(tree)
}

fn make_usvg_options(fontdb: &Arc<usvg::fontdb::Database>) -> usvg::Options<'static> {
    let mut options = usvg::Options::default();
    configure_font_options(&mut options, fontdb);
    options
}

fn configure_font_options(options: &mut usvg::Options<'_>, fontdb: &Arc<usvg::fontdb::Database>) {
    options.font_family.replace_range(.., BUNDLED_FAMILY);
    options.fontdb = Arc::clone(fontdb);
}

fn render_brand_png(
    tree: &usvg::Tree,
    width: u32,
    height: u32,
    source_path: &Path,
) -> Result<Vec<u8>, String> {
    let svg_size = tree.size();
    let scale_x = width as f32 / svg_size.width();
    let scale_y = height as f32 / svg_size.height();
    if (scale_x - scale_y).abs() > 1e-3 {
        return Err(format!(
            "{}: target size {width}x{height} does not match SVG aspect ratio {}x{}",
            source_path.display(),
            svg_size.width(),
            svg_size.height()
        ));
    }

    let mut pixmap = Pixmap::new(width, height).ok_or_else(|| {
        format!(
            "{}: failed to allocate {width}x{height} pixmap",
            source_path.display()
        )
    })?;
    let transform = Transform::from_scale(scale_x, scale_y);
    resvg::render(tree, transform, &mut pixmap.as_mut());
    pixmap.encode_png().map_err(|err| {
        format!(
            "{}: failed to encode {width}x{height} PNG: {err}",
            source_path.display()
        )
    })
}

fn map_svg_font_families(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;

    while let Some(pos) = rest.find("font-family=") {
        let after_eq = pos + "font-family=".len();
        out.push_str(&rest[..after_eq]);
        let remainder = &rest[after_eq..];
        let Some(quote) = remainder.chars().next().filter(|&c| c == '"' || c == '\'') else {
            rest = remainder;
            continue;
        };
        let value_start = quote.len_utf8();
        let Some(end_rel) = remainder[value_start..].find(quote) else {
            out.push_str(remainder);
            return out;
        };
        let raw_value = &remainder[value_start..value_start + end_rel];
        let mapped = map_font_family_list(raw_value);
        out.push(quote);
        out.push_str(&mapped);
        out.push(quote);
        rest = &remainder[value_start + end_rel + value_start..];
    }

    out.push_str(rest);
    out
}

fn map_font_family_list(value: &str) -> String {
    let mut mapped: Vec<&str> = Vec::new();
    for raw_part in value.split(',') {
        let trimmed = raw_part.trim();
        let unquoted = trimmed
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
            .or_else(|| trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')))
            .unwrap_or(trimmed);
        let resolved = if ALIASED_FAMILIES.contains(&unquoted) {
            BUNDLED_FAMILY
        } else {
            trimmed
        };
        if !resolved.is_empty() && !mapped.contains(&resolved) {
            mapped.push(resolved);
        }
    }
    mapped.join(", ")
}

fn count_svg_text_elements(svg: &str) -> usize {
    let without_comments = strip_xml_comments(svg);
    let bytes = without_comments.as_bytes();
    let needle = b"<text";
    let mut count = 0;
    let mut idx = 0;

    while idx + needle.len() < bytes.len() {
        if &bytes[idx..idx + needle.len()] == needle {
            let next = bytes[idx + needle.len()];
            if next.is_ascii_whitespace() || next == b'>' {
                count += 1;
            }
            idx += needle.len();
        } else {
            idx += 1;
        }
    }

    count
}

fn strip_xml_comments(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;

    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 4..];
        if let Some(end) = after_open.find("-->") {
            rest = &after_open[end + 3..];
        } else {
            return out;
        }
    }

    out.push_str(rest);
    out
}

fn count_rendered_text_nodes(group: &usvg::Group) -> usize {
    let mut count = 0;
    for node in group.children() {
        match node {
            usvg::Node::Text(text) => {
                if group_has_path(text.flattened()) {
                    count += 1;
                }
            }
            usvg::Node::Group(inner) => {
                count += count_rendered_text_nodes(inner);
            }
            usvg::Node::Path(_) | usvg::Node::Image(_) => {}
        }
    }
    count
}

fn group_has_path(group: &usvg::Group) -> bool {
    group.children().iter().any(|node| match node {
        usvg::Node::Path(_) => true,
        usvg::Node::Group(inner) => group_has_path(inner),
        usvg::Node::Text(inner) => group_has_path(inner.flattened()),
        usvg::Node::Image(_) => false,
    })
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use resvg::usvg;

    use super::{load_bundled_fonts, map_svg_font_families, parse_brand_svg, render_brand_png};

    fn test_fonts_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("icons dir")
            .parent()
            .expect("assets dir")
            .join("brand")
            .join("fonts")
    }

    #[test]
    fn fails_clearly_when_no_bundled_font_matches_unknown_family() {
        let fontdb = load_bundled_fonts(&test_fonts_dir()).expect("bundled fonts load");
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 60" width="200" height="60">
  <text x="10" y="40" font-family="NoSuchFont" font-size="24">PowerTamer</text>
</svg>"#;

        let Err(err) = parse_brand_svg(svg, Path::new("test-brand.svg"), &fontdb) else {
            panic!("expected missing bundled font to fail");
        };
        assert!(err.contains("test-brand.svg"), "error was: {err}");
        assert!(err.contains("matched no bundled font"), "error was: {err}");
    }

    #[test]
    fn fails_clearly_when_font_database_is_empty() {
        let empty_db = Arc::new(usvg::fontdb::Database::new());
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 60" width="200" height="60">
  <text x="10" y="40" font-family="Segoe UI Variable Display, Segoe UI, Selawik, sans-serif" font-size="24">PowerTamer</text>
</svg>"#;

        let Err(err) = parse_brand_svg(svg, Path::new("empty-db.svg"), &empty_db) else {
            panic!("expected empty font database to fail");
        };
        assert!(err.contains("empty-db.svg"), "error was: {err}");
        assert!(err.contains("matched no bundled font"), "error was: {err}");
    }

    #[test]
    fn maps_segoe_families_to_selawik_and_preserves_unknown() {
        let input = r#"<text font-family="Segoe UI Variable Display, Segoe UI Variable Text, Segoe UI, Selawik, sans-serif">Segoe UI</text><text font-family="NoSuchFont">x</text>"#;
        let mapped = map_svg_font_families(input);
        assert_eq!(
            mapped,
            r#"<text font-family="Selawik, sans-serif">Segoe UI</text><text font-family="NoSuchFont">x</text>"#
        );
    }

    #[test]
    fn renders_three_selawik_weights_with_bundled_fonts() {
        let fontdb = load_bundled_fonts(&test_fonts_dir()).expect("bundled fonts load");
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 120" width="400" height="120">
  <text x="16" y="40" font-family="Segoe UI Variable Display, Segoe UI Variable Text, Segoe UI, Selawik, sans-serif" font-size="28" font-weight="700" fill="#1A1A1A">PowerTamer</text>
  <text x="16" y="72" font-family="Segoe UI Variable Display, Segoe UI Variable Text, Segoe UI, Selawik, sans-serif" font-size="18" font-weight="600" fill="#1A1A1A">Power management with a brain</text>
  <text x="16" y="100" font-family="Segoe UI Variable Display, Segoe UI Variable Text, Segoe UI, Selawik, sans-serif" font-size="14" font-weight="400" fill="#636363">Deterministic control</text>
</svg>"##;

        let tree = parse_brand_svg(svg, Path::new("weights.svg"), &fontdb)
            .expect("bundled Selawik weights render");
        let png = render_brand_png(&tree, 400, 120, Path::new("weights.svg")).expect("PNG encodes");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}
