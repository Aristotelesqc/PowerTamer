use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::sync::Arc;

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;

const BUNDLED_FONTS: &[&str] = &["selawk.ttf", "selawksb.ttf", "selawkb.ttf"];
const BUNDLED_FAMILY: &str = "Selawik";
const ICON_PLACEHOLDER_ID: &str = "pt-app-icon";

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

struct AppIconTemplate {
    root_fill: Option<String>,
    inner: String,
}

pub fn build_brand_assets(
    brand_dir: &Path,
    app_icon_path: &Path,
) -> Result<BrandBuildOutput, String> {
    let app_icon = load_app_icon_template(app_icon_path)?;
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
            let stem = spec.source.strip_suffix(".svg").unwrap_or(spec.source);
            let id_prefix = format!("{stem}-icon-");
            let assembled_svg = inject_app_icon(&svg, &source_path, &app_icon, &id_prefix)?;
            slot.insert(parse_brand_svg(&assembled_svg, &source_path, &fontdb)?);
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
    // Load only the bundled Selawik files from the repository, never system fonts.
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

fn load_app_icon_template(path: &Path) -> Result<AppIconTemplate, String> {
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("{}: failed to read app icon SVG: {err}", path.display()))?;
    let (open_start, open_end) = find_svg_open_tag(&raw)
        .ok_or_else(|| format!("{}: missing <svg ...> opening tag", path.display()))?;
    let open_tag = &raw[open_start..open_end];
    if open_tag.ends_with("/>") {
        return Err(format!(
            "{}: app icon <svg/> element has no body",
            path.display()
        ));
    }
    let close_start = raw
        .rfind("</svg>")
        .ok_or_else(|| format!("{}: missing </svg> closing tag", path.display()))?;
    if close_start < open_end {
        return Err(format!(
            "{}: malformed <svg>...</svg> structure",
            path.display()
        ));
    }

    let root_fill = extract_attr(open_tag, "fill").map(str::to_string);
    let inner = raw[open_end..close_start].trim().to_string();
    if inner.is_empty() {
        return Err(format!("{}: app icon SVG body is empty", path.display()));
    }

    Ok(AppIconTemplate { root_fill, inner })
}

fn inject_app_icon(
    brand_svg: &str,
    brand_path: &Path,
    icon: &AppIconTemplate,
    id_prefix: &str,
) -> Result<String, String> {
    let (tag_start, tag_end) = find_placeholder_span(brand_svg, brand_path)?;
    let placeholder_tag = &brand_svg[tag_start..tag_end];
    let prefix_tag = brand_svg[tag_start..tag_end - 2].trim_end();
    let fill_attr = match icon.root_fill.as_deref() {
        Some(fill) if extract_attr(placeholder_tag, "fill").is_none() => {
            format!(" fill=\"{fill}\"")
        }
        _ => String::new(),
    };

    let prefixed = prefix_icon_ids(&icon.inner, id_prefix);
    let (icon_defs, icon_body) = split_defs_and_body(&prefixed, brand_path)?;

    let mut with_body = String::with_capacity(brand_svg.len() + icon_body.len() + 32);
    with_body.push_str(&brand_svg[..tag_start]);
    with_body.push_str(prefix_tag);
    with_body.push_str(&fill_attr);
    with_body.push_str(">\n");
    with_body.push_str(&icon_body);
    with_body.push_str("\n</g>");
    with_body.push_str(&brand_svg[tag_end..]);

    insert_into_defs(&with_body, &icon_defs, brand_path)
}

fn find_placeholder_span(brand_svg: &str, brand_path: &Path) -> Result<(usize, usize), String> {
    let bytes = brand_svg.as_bytes();
    let mut idx = 0;
    let mut found: Option<(usize, usize)> = None;

    while idx < bytes.len() {
        if brand_svg[idx..].starts_with("<!--") {
            let Some(end_rel) = brand_svg[idx + 4..].find("-->") else {
                break;
            };
            idx += 4 + end_rel + 3;
            continue;
        }
        if brand_svg[idx..].starts_with("<g")
            && bytes.get(idx + 2).is_some_and(u8::is_ascii_whitespace)
        {
            let tag_end = find_tag_end(brand_svg, idx).ok_or_else(|| {
                format!(
                    "{}: unterminated <g> tag near byte {idx}",
                    brand_path.display()
                )
            })?;
            let tag = &brand_svg[idx..tag_end];
            if extract_attr(tag, "id") == Some(ICON_PLACEHOLDER_ID) {
                if !tag.ends_with("/>") {
                    return Err(format!(
                        "{}: placeholder \"{ICON_PLACEHOLDER_ID}\" must be self-closing (<g .../>)",
                        brand_path.display()
                    ));
                }
                if found.is_some() {
                    return Err(format!(
                        "{}: duplicate placeholder \"{ICON_PLACEHOLDER_ID}\"",
                        brand_path.display()
                    ));
                }
                found = Some((idx, tag_end));
            }
            idx = tag_end;
            continue;
        }
        idx += next_char_len(brand_svg, idx);
    }

    found.ok_or_else(|| {
        format!(
            "{}: missing <g id=\"{ICON_PLACEHOLDER_ID}\" .../> placeholder",
            brand_path.display()
        )
    })
}

fn find_svg_open_tag(svg: &str) -> Option<(usize, usize)> {
    let bytes = svg.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() {
        if svg[idx..].starts_with("<!--") {
            let end_rel = svg[idx + 4..].find("-->")?;
            idx += 4 + end_rel + 3;
            continue;
        }
        if svg[idx..].starts_with("<svg")
            && bytes
                .get(idx + 4)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
        {
            let tag_end = find_tag_end(svg, idx)?;
            return Some((idx, tag_end));
        }
        idx += next_char_len(svg, idx);
    }
    None
}

fn find_tag_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut idx = start;
    let mut quote: Option<u8> = None;

    while idx < bytes.len() {
        let b = bytes[idx];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(idx + 1),
            None => {}
        }
        idx += 1;
    }

    None
}

fn extract_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let bytes = tag.as_bytes();
    let mut idx = 0;
    let mut quote: Option<u8> = None;

    while idx < bytes.len() {
        let b = bytes[idx];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            idx += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            quote = Some(b);
            idx += 1;
            continue;
        }
        if tag[idx..].starts_with(name)
            && idx > 0
            && bytes[idx - 1].is_ascii_whitespace()
            && bytes.get(idx + name.len()) == Some(&b'=')
        {
            let after_eq = idx + name.len() + 1;
            let q = *bytes.get(after_eq)?;
            if q != b'"' && q != b'\'' {
                idx += name.len();
                continue;
            }
            let val_start = after_eq + 1;
            let rel_end = tag[val_start..].find(q as char)?;
            return Some(&tag[val_start..val_start + rel_end]);
        }
        idx += next_char_len(tag, idx);
    }

    None
}

fn prefix_icon_ids(markup: &str, id_prefix: &str) -> String {
    let ids = collect_declared_ids(markup);
    if ids.is_empty() {
        return markup.to_string();
    }

    let bytes = markup.as_bytes();
    let mut out = String::with_capacity(markup.len() + ids.len() * id_prefix.len() * 2);
    let mut idx = 0;

    while idx < bytes.len() {
        if markup[idx..].starts_with("id=")
            && (idx == 0 || bytes[idx - 1].is_ascii_whitespace())
            && let Some((quote, val_start, val_end)) = read_quoted_value(markup, idx + 3)
        {
            let id = &markup[val_start..val_end];
            if ids.contains(id) {
                out.push_str("id=");
                out.push(quote);
                out.push_str(id_prefix);
                out.push_str(id);
                out.push(quote);
                idx = val_end + 1;
                continue;
            }
        }

        if markup[idx..].starts_with("url(")
            && let Some(close_rel) = markup[idx + 4..].find(')')
        {
            let inner = &markup[idx + 4..idx + 4 + close_rel];
            if let Some((lead, id, trail)) = match_hash_ref(inner)
                && ids.contains(id)
            {
                out.push_str("url(");
                out.push_str(lead);
                out.push('#');
                out.push_str(id_prefix);
                out.push_str(id);
                out.push_str(trail);
                out.push(')');
                idx += 4 + close_rel + 1;
                continue;
            }
        }

        if markup[idx..].starts_with("href=")
            && (idx == 0 || bytes[idx - 1].is_ascii_whitespace() || bytes[idx - 1] == b':')
            && let Some((quote, val_start, val_end)) = read_quoted_value(markup, idx + 5)
            && let Some(id) = markup[val_start..val_end].strip_prefix('#')
            && ids.contains(id)
        {
            out.push_str("href=");
            out.push(quote);
            out.push('#');
            out.push_str(id_prefix);
            out.push_str(id);
            out.push(quote);
            idx = val_end + 1;
            continue;
        }

        let step = next_char_len(markup, idx);
        out.push_str(&markup[idx..idx + step]);
        idx += step;
    }

    out
}

fn collect_declared_ids(markup: &str) -> BTreeSet<String> {
    let bytes = markup.as_bytes();
    let mut ids = BTreeSet::new();
    let mut idx = 0;

    while idx < bytes.len() {
        if markup[idx..].starts_with("<!--") {
            let Some(end_rel) = markup[idx + 4..].find("-->") else {
                break;
            };
            idx += 4 + end_rel + 3;
            continue;
        }
        if markup[idx..].starts_with("id=")
            && (idx == 0 || bytes[idx - 1].is_ascii_whitespace())
            && let Some((_, val_start, val_end)) = read_quoted_value(markup, idx + 3)
        {
            let id = &markup[val_start..val_end];
            if !id.is_empty() {
                ids.insert(id.to_string());
            }
            idx = val_end + 1;
            continue;
        }
        idx += next_char_len(markup, idx);
    }

    ids
}

fn read_quoted_value(text: &str, quote_pos: usize) -> Option<(char, usize, usize)> {
    let quote = text[quote_pos..].chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let val_start = quote_pos + 1;
    let rel_end = text[val_start..].find(quote)?;
    Some((quote, val_start, val_start + rel_end))
}

fn match_hash_ref(inner: &str) -> Option<(&str, &str, &str)> {
    let trimmed = inner.trim();
    if let Some(id) = trimmed.strip_prefix('#') {
        return Some(("", id, ""));
    }
    if let Some(quoted) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
        && let Some(id) = quoted.strip_prefix('#')
    {
        return Some(("\"", id, "\""));
    }
    if let Some(quoted) = trimmed
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        && let Some(id) = quoted.strip_prefix('#')
    {
        return Some(("'", id, "'"));
    }
    None
}

fn split_defs_and_body(markup: &str, path: &Path) -> Result<(String, String), String> {
    let mut defs = String::new();
    let mut body = String::new();
    let mut rest = markup;

    while let Some(defs_rel) = find_defs_open(rest) {
        body.push_str(&rest[..defs_rel]);
        let after_open_start = defs_rel;
        let open_end_abs = find_tag_end(rest, after_open_start)
            .ok_or_else(|| format!("{}: unterminated <defs> tag in app icon", path.display()))?;
        let open_tag = &rest[after_open_start..open_end_abs];
        if open_tag.ends_with("/>") {
            rest = &rest[open_end_abs..];
            continue;
        }
        let close_rel = rest[open_end_abs..]
            .find("</defs>")
            .ok_or_else(|| format!("{}: missing </defs> in app icon", path.display()))?;
        let inner = rest[open_end_abs..open_end_abs + close_rel].trim();
        if !inner.is_empty() {
            if !defs.is_empty() {
                defs.push('\n');
            }
            defs.push_str(inner);
        }
        rest = &rest[open_end_abs + close_rel + "</defs>".len()..];
    }

    body.push_str(rest);
    Ok((defs, body.trim().to_string()))
}

fn find_defs_open(markup: &str) -> Option<usize> {
    let bytes = markup.as_bytes();
    let mut idx = 0;

    while idx < bytes.len() {
        if markup[idx..].starts_with("<!--") {
            let end_rel = markup[idx + 4..].find("-->")?;
            idx += 4 + end_rel + 3;
            continue;
        }
        if markup[idx..].starts_with("<defs")
            && bytes
                .get(idx + 5)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
        {
            return Some(idx);
        }
        idx += next_char_len(markup, idx);
    }

    None
}

fn insert_into_defs(svg: &str, icon_defs: &str, brand_path: &Path) -> Result<String, String> {
    if icon_defs.trim().is_empty() {
        return Ok(svg.to_string());
    }

    if let Some(close_defs) = find_outside_comments(svg, "</defs>") {
        let mut out = String::with_capacity(svg.len() + icon_defs.len() + 4);
        out.push_str(&svg[..close_defs]);
        if !svg[..close_defs].ends_with('\n') {
            out.push('\n');
        }
        out.push_str(icon_defs);
        out.push('\n');
        out.push_str(&svg[close_defs..]);
        return Ok(out);
    }

    let (_, svg_open_end) = find_svg_open_tag(svg)
        .ok_or_else(|| format!("{}: missing <svg ...> opening tag", brand_path.display()))?;
    let mut out = String::with_capacity(svg.len() + icon_defs.len() + 20);
    out.push_str(&svg[..svg_open_end]);
    out.push_str("\n<defs>\n");
    out.push_str(icon_defs);
    out.push_str("\n</defs>");
    out.push_str(&svg[svg_open_end..]);
    Ok(out)
}

fn find_outside_comments(svg: &str, needle: &str) -> Option<usize> {
    let bytes = svg.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() {
        if svg[idx..].starts_with("<!--") {
            let end_rel = svg[idx + 4..].find("-->")?;
            idx += 4 + end_rel + 3;
            continue;
        }
        if svg[idx..].starts_with(needle) {
            return Some(idx);
        }
        idx += next_char_len(svg, idx);
    }
    None
}

fn next_char_len(s: &str, idx: usize) -> usize {
    s[idx..].chars().next().map_or(1, char::len_utf8)
}

fn parse_brand_svg(
    svg: &str,
    path: &Path,
    fontdb: &Arc<usvg::fontdb::Database>,
) -> Result<usvg::Tree, String> {
    let expected_texts = count_svg_text_elements(svg);
    let options = make_usvg_options(fontdb);

    let tree = usvg::Tree::from_str(svg, &options)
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

    use super::{
        build_brand_assets, inject_app_icon, load_app_icon_template, load_bundled_fonts,
        parse_brand_svg, render_brand_png,
    };

    fn test_assets_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("icons dir")
            .parent()
            .expect("assets dir")
            .to_path_buf()
    }

    fn test_brand_dir() -> PathBuf {
        test_assets_dir().join("brand")
    }

    fn test_fonts_dir() -> PathBuf {
        test_brand_dir().join("fonts")
    }

    fn test_app_icon_path() -> PathBuf {
        test_assets_dir()
            .join("icons")
            .join("app")
            .join("app-256.svg")
    }

    #[test]
    fn fails_clearly_when_no_bundled_font_matches_unknown_family() {
        let fontdb = load_bundled_fonts(&test_fonts_dir()).expect("bundled fonts load");
        let svg = r###"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 60" width="200" height="60">
  <text x="10" y="40" font-family="NoSuchFont" font-size="24">PowerTamer</text>
</svg>"###;

        let Err(err) = parse_brand_svg(svg, Path::new("test-brand.svg"), &fontdb) else {
            panic!("expected missing bundled font to fail");
        };
        assert!(err.contains("test-brand.svg"), "error was: {err}");
        assert!(err.contains("matched no bundled font"), "error was: {err}");
    }

    #[test]
    fn fails_clearly_when_font_database_is_empty() {
        let empty_db = Arc::new(usvg::fontdb::Database::new());
        let svg = r###"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 60" width="200" height="60">
  <text x="10" y="40" font-family="Selawik, sans-serif" font-size="24">PowerTamer</text>
</svg>"###;

        let Err(err) = parse_brand_svg(svg, Path::new("empty-db.svg"), &empty_db) else {
            panic!("expected empty font database to fail");
        };
        assert!(err.contains("empty-db.svg"), "error was: {err}");
        assert!(err.contains("matched no bundled font"), "error was: {err}");
    }

    #[test]
    fn fails_clearly_when_brand_svg_lacks_icon_placeholder() {
        let icon = load_app_icon_template(&test_app_icon_path()).expect("app icon loads");
        let svg = r###"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 120" width="400" height="120">
  <defs><linearGradient id="bg"/></defs>
  <rect width="400" height="120" fill="#F3F3F3"/>
</svg>"###;

        let path = Path::new("no-slot.svg");
        let Err(err) = inject_app_icon(svg, path, &icon, "test-") else {
            panic!("expected missing placeholder to fail");
        };
        assert!(err.contains("no-slot.svg"), "error was: {err}");
        assert!(err.contains("pt-app-icon"), "error was: {err}");
    }

    #[test]
    fn fails_clearly_when_app_icon_source_is_missing() {
        let missing_icon = Path::new("nonexistent/app-256.svg");
        let Err(err) = build_brand_assets(&test_brand_dir(), missing_icon) else {
            panic!("expected missing app icon source to fail");
        };
        assert!(err.contains("app-256.svg"), "error was: {err}");
    }

    #[test]
    fn injects_app_icon_with_prefixed_ids_and_renders() {
        let icon = load_app_icon_template(&test_app_icon_path()).expect("app icon loads");
        let fontdb = load_bundled_fonts(&test_fonts_dir()).expect("bundled fonts load");
        let template = r###"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1280 320" width="1280" height="320" fill="none">
<defs>
  <linearGradient id="bg-mica"><stop offset="0%" stop-color="#F3F3F3"/></linearGradient>
</defs>
<rect width="1280" height="320" fill="url(#bg-mica)"/>
<g id="pt-app-icon" transform="translate(68, 64) scale(0.75)"/>
<text x="320" y="132" font-family="Selawik, sans-serif" font-size="56" font-weight="700" fill="#1A1A1A">PowerTamer</text>
</svg>"###;

        let path = Path::new("sample.svg");
        let assembled = inject_app_icon(template, path, &icon, "id-").expect("icon injects");
        assert!(assembled.contains("id=\"id-clip\""));
        assert!(assembled.contains("url(#id-clip)"));
        assert!(!assembled.contains("url(#clip)"));

        let tree = parse_brand_svg(&assembled, path, &fontdb).expect("assembled SVG parses");
        let png = render_brand_png(&tree, 1280, 320, path).expect("PNG encodes");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn renders_three_selawik_weights_with_bundled_fonts() {
        let fontdb = load_bundled_fonts(&test_fonts_dir()).expect("bundled fonts load");
        let svg = r###"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 120" width="400" height="120">
  <text x="16" y="40" font-family="Selawik, sans-serif" font-size="28" font-weight="700" fill="#1A1A1A">PowerTamer</text>
  <text x="16" y="72" font-family="Selawik, sans-serif" font-size="18" font-weight="600" fill="#1A1A1A">Power management with a brain</text>
  <text x="16" y="100" font-family="Selawik, sans-serif" font-size="14" font-weight="400" fill="#636363">Deterministic control</text>
</svg>"###;

        let path = Path::new("weights.svg");
        let tree = parse_brand_svg(svg, path, &fontdb).expect("Selawik weights render");
        let png = render_brand_png(&tree, 400, 120, path).expect("PNG encodes");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}
