use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use resvg::tiny_skia::{Pixmap, PremultipliedColorU8, Transform};
use resvg::usvg;

use crate::json::{self, JsonValue};

const MAX_TINT_CHANNEL_DIFF: u8 = 2;
const MOCK_TRAY_PREFIX: &str = "tray-mock-";
const MOCK_BOLT_ROLE: &str = "mockBolt";
const MOCK_BOLT_HEX: &str = "#FCE100";
const MOCK_BOLT_PLACEHOLDER: &str = "__PT_MOCK_BOLT__";
const MOCK_BOLT_RGB: Rgb = Rgb {
    r: 0xFC,
    g: 0xE1,
    b: 0x00,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleDef {
    pub name: String,
    pub literal: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemesConfig {
    pub roles: Vec<RoleDef>,
    pub themes: BTreeMap<String, BTreeMap<String, Rgb>>,
}

pub struct TintCheckSummary {
    pub glyph_count: usize,
    pub theme_count: usize,
    pub max_diff: u8,
}

pub struct TrayBuildOutput {
    pub files: BTreeMap<String, Vec<u8>>,
    pub role_order: Vec<String>,
    pub tray_roles: BTreeMap<String, Vec<String>>,
    pub rings: Vec<String>,
    pub tint_summary: TintCheckSummary,
}

pub fn build_tray_icons(tray_dir: &Path) -> Result<TrayBuildOutput, String> {
    let themes_path = tray_dir.join("themes.json");
    let themes_raw = fs::read_to_string(&themes_path)
        .map_err(|err| format!("{}: failed to read: {err}", themes_path.display()))?;
    let config = parse_themes_json(&themes_raw)
        .map_err(|err| format!("{}: {err}", themes_path.display()))?;

    let (rings, glyphs) = discover_tray_sources(tray_dir)?;
    if glyphs.is_empty() {
        return Err(format!(
            "{}: no tray-* or badge-* SVG sources found",
            tray_dir.display()
        ));
    }

    let mut files = BTreeMap::new();
    let mut ring_paths = Vec::with_capacity(rings.len());
    for (stem, path) in &rings {
        let png = build_ring_png(path)?;
        let rel = format!("tray/{stem}.png");
        files.insert(rel.clone(), png);
        ring_paths.push(rel);
    }

    let mut tray_roles = BTreeMap::new();
    let mut max_diff = 0u8;
    for (stem, path) in &glyphs {
        let glyph_diff = build_glyph_layers(stem, path, &config, &mut files, &mut tray_roles)?;
        max_diff = max_diff.max(glyph_diff);
    }

    let role_order = config.roles.iter().map(|r| r.name.clone()).collect();
    Ok(TrayBuildOutput {
        files,
        role_order,
        tray_roles,
        rings: ring_paths,
        tint_summary: TintCheckSummary {
            glyph_count: glyphs.len(),
            theme_count: config.themes.len(),
            max_diff,
        },
    })
}

pub fn parse_themes_json(content: &str) -> Result<ThemesConfig, String> {
    let root = json::parse(content)?;
    let root_obj = root
        .as_object()
        .ok_or_else(|| "root JSON value must be an object".to_string())?;

    let roles_entries = find_object(root_obj, "roles")?;
    if roles_entries.is_empty() {
        return Err("\"roles\" must not be empty".to_string());
    }

    let mut roles = Vec::with_capacity(roles_entries.len());
    let mut seen_literals = BTreeSet::new();
    let mut role_names = BTreeSet::new();
    for (name, val) in roles_entries {
        let literal = val
            .as_str()
            .ok_or_else(|| format!("role \"{name}\" must map to a hex string"))?;
        parse_hex_rgb(literal).map_err(|err| format!("role \"{name}\": {err}"))?;
        if literal != literal.to_ascii_uppercase() {
            return Err(format!(
                "role \"{name}\" literal \"{literal}\" must be uppercase"
            ));
        }
        if !seen_literals.insert(literal.to_string()) {
            return Err(format!("duplicate role hex literal \"{literal}\""));
        }
        role_names.insert(name.clone());
        roles.push(RoleDef {
            name: name.clone(),
            literal: literal.to_string(),
        });
    }

    let themes_entries = find_object(root_obj, "themes")?;
    if themes_entries.is_empty() {
        return Err("\"themes\" must not be empty".to_string());
    }

    let mut themes = BTreeMap::new();
    for (theme_name, theme_val) in themes_entries {
        let theme_obj = theme_val
            .as_object()
            .ok_or_else(|| format!("theme \"{theme_name}\" must be an object"))?;
        let mut role_map = BTreeMap::new();
        for (role_name, color_val) in theme_obj {
            if !role_names.contains(role_name) {
                return Err(format!(
                    "theme \"{theme_name}\" defines unknown role \"{role_name}\""
                ));
            }
            let hex = color_val.as_str().ok_or_else(|| {
                format!("theme \"{theme_name}\" role \"{role_name}\" must be a hex string")
            })?;
            let rgb = parse_hex_rgb(hex)
                .map_err(|err| format!("theme \"{theme_name}\" role \"{role_name}\": {err}"))?;
            role_map.insert(role_name.clone(), rgb);
        }
        for role in &roles {
            if !role_map.contains_key(&role.name) {
                return Err(format!(
                    "theme \"{theme_name}\" is missing role \"{}\"",
                    role.name
                ));
            }
        }
        themes.insert(theme_name.clone(), role_map);
    }

    if let Some((_, source_val)) = root_obj.iter().find(|(k, _)| k == "source") {
        let source_name = source_val
            .as_str()
            .ok_or_else(|| "\"source\" must be a string".to_string())?;
        if !themes.contains_key(source_name) {
            return Err(format!(
                "\"source\" theme \"{source_name}\" is not defined in \"themes\""
            ));
        }
    }

    Ok(ThemesConfig { roles, themes })
}

fn find_object<'a>(
    entries: &'a [(String, JsonValue)],
    key: &str,
) -> Result<&'a [(String, JsonValue)], String> {
    let val = entries
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
        .ok_or_else(|| format!("missing \"{key}\" object"))?;
    val.as_object()
        .ok_or_else(|| format!("\"{key}\" must be an object"))
}

fn parse_hex_rgb(s: &str) -> Result<Rgb, String> {
    let bytes = s.as_bytes();
    if bytes.len() != 7 || bytes[0] != b'#' || !bytes[1..].iter().all(u8::is_ascii_hexdigit) {
        return Err(format!("expected #RRGGBB hex color, got \"{s}\""));
    }
    let r = u8::from_str_radix(&s[1..3], 16)
        .map_err(|_| format!("invalid red hex digits in \"{s}\""))?;
    let g = u8::from_str_radix(&s[3..5], 16)
        .map_err(|_| format!("invalid green hex digits in \"{s}\""))?;
    let b = u8::from_str_radix(&s[5..7], 16)
        .map_err(|_| format!("invalid blue hex digits in \"{s}\""))?;
    Ok(Rgb { r, g, b })
}

type StemPaths = Vec<(String, PathBuf)>;

fn discover_tray_sources(tray_dir: &Path) -> Result<(StemPaths, StemPaths), String> {
    let read_dir = fs::read_dir(tray_dir)
        .map_err(|err| format!("{}: failed to read directory: {err}", tray_dir.display()))?;

    let mut all_svgs = Vec::new();
    for entry in read_dir {
        let entry = entry.map_err(|err| {
            format!(
                "{}: failed to read directory entry: {err}",
                tray_dir.display()
            )
        })?;
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("svg") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("{}: non-UTF-8 SVG file name", path.display()))?
            .to_string();
        all_svgs.push((stem, path));
    }

    // Sort deterministically by stem so outputs never depend on filesystem order.
    all_svgs.sort_by(|(a, _), (b, _)| a.cmp(b));

    let mut rings = Vec::new();
    let mut glyphs = Vec::new();
    for (stem, path) in all_svgs {
        if stem.starts_with("badge-ring-") {
            rings.push((stem, path));
        } else if stem.starts_with("tray-") || stem.starts_with("badge-") {
            glyphs.push((stem, path));
        } else {
            return Err(format!(
                "{}: unexpected SVG (expected tray-*, badge-*, or badge-ring-*)",
                path.display()
            ));
        }
    }

    Ok((rings, glyphs))
}

fn build_ring_png(path: &Path) -> Result<Vec<u8>, String> {
    let svg = fs::read_to_string(path)
        .map_err(|err| format!("{}: failed to read SVG: {err}", path.display()))?;
    let rendered = render_native_svg(&svg, path)?;

    let mut out = Pixmap::new(rendered.width(), rendered.height()).ok_or_else(|| {
        format!(
            "{}: failed to allocate {}x{} ring pixmap",
            path.display(),
            rendered.width(),
            rendered.height()
        )
    })?;
    for (dst, src) in out.pixels_mut().iter_mut().zip(rendered.pixels()) {
        let a = src.alpha();
        // Premultiplied white with alpha `a` always satisfies rgb <= a.
        *dst = PremultipliedColorU8::from_rgba(a, a, a, a)
            .unwrap_or(PremultipliedColorU8::TRANSPARENT);
    }

    out.encode_png()
        .map_err(|err| format!("{}: failed to encode ring PNG: {err}", path.display()))
}

fn build_glyph_layers(
    stem: &str,
    path: &Path,
    config: &ThemesConfig,
    files: &mut BTreeMap<String, Vec<u8>>,
    tray_roles: &mut BTreeMap<String, Vec<String>>,
) -> Result<u8, String> {
    if stem.starts_with(MOCK_TRAY_PREFIX) {
        return build_mock_glyph_layers(stem, path, config, files, tray_roles);
    }

    let svg = fs::read_to_string(path)
        .map_err(|err| format!("{}: failed to read SVG: {err}", path.display()))?;
    let tokenized = tokenize_roles(&svg, &config.roles, path)?;

    let mut layers: Vec<(String, Vec<u8>)> = Vec::new();
    let mut expected_dims: Option<(u32, u32)> = None;

    for role in &config.roles {
        let isolated_svg = apply_role_map(&tokenized, &config.roles, |name| {
            if name == role.name {
                "#FFFFFF"
            } else {
                "#000000"
            }
        });
        let rendered = render_native_svg(&isolated_svg, path)?;
        let dims = (rendered.width(), rendered.height());
        if let Some(prev) = expected_dims {
            if prev != dims {
                return Err(format!(
                    "{}: inconsistent render size {}x{} vs {}x{}",
                    path.display(),
                    dims.0,
                    dims.1,
                    prev.0,
                    prev.1
                ));
            }
        } else {
            expected_dims = Some(dims);
        }

        let mut layer_pixmap = Pixmap::new(dims.0, dims.1).ok_or_else(|| {
            format!(
                "{}: failed to allocate {}x{} layer pixmap",
                path.display(),
                dims.0,
                dims.1
            )
        })?;
        let mut alphas = Vec::with_capacity(rendered.pixels().len());
        let mut any_nonzero = false;

        for (dst, src) in layer_pixmap.pixels_mut().iter_mut().zip(rendered.pixels()) {
            // Premultiplied red holds the exact coverage of the #FFFFFF role against #000000.
            let a = src.red();
            if a > 0 {
                any_nonzero = true;
            }
            alphas.push(a);
            // Premultiplied white with alpha `a` always satisfies rgb <= a.
            *dst = PremultipliedColorU8::from_rgba(a, a, a, a)
                .unwrap_or(PremultipliedColorU8::TRANSPARENT);
        }

        if any_nonzero {
            let png = layer_pixmap.encode_png().map_err(|err| {
                format!(
                    "{}: failed to encode layer '{}' PNG: {err}",
                    path.display(),
                    role.name
                )
            })?;
            files.insert(format!("tray/{stem}.{}.png", role.name), png);
            layers.push((role.name.clone(), alphas));
        }
    }

    let present_roles: Vec<String> = layers.iter().map(|(name, _)| name.clone()).collect();
    tray_roles.insert(stem.to_string(), present_roles);

    let (width, height) =
        expected_dims.ok_or_else(|| format!("{}: no roles configured", path.display()))?;
    verify_tint_composition(path, &tokenized, config, &layers, width, height)
}

fn verify_tint_composition(
    path: &Path,
    tokenized: &str,
    config: &ThemesConfig,
    layers: &[(String, Vec<u8>)],
    width: u32,
    height: u32,
) -> Result<u8, String> {
    let pixel_count = (width as usize) * (height as usize);
    let mut max_diff = 0u8;

    for (theme_name, theme_colors) in &config.themes {
        let hex_by_role: BTreeMap<&str, String> = theme_colors
            .iter()
            .map(|(name, rgb)| {
                (
                    name.as_str(),
                    format!("#{:02X}{:02X}{:02X}", rgb.r, rgb.g, rgb.b),
                )
            })
            .collect();
        let themed_svg = apply_role_map(tokenized, &config.roles, |name| {
            hex_by_role.get(name).map_or("#000000", String::as_str)
        });
        let direct = render_native_svg(&themed_svg, path)?;
        if direct.width() != width || direct.height() != height {
            return Err(format!(
                "{}: theme \"{theme_name}\" rendered as {}x{} instead of {width}x{height}",
                path.display(),
                direct.width(),
                direct.height()
            ));
        }

        let mut theme_max_diff = 0u8;
        let direct_pixels = direct.pixels();
        for i in 0..pixel_count {
            let mut sum_r = 0u32;
            let mut sum_g = 0u32;
            let mut sum_b = 0u32;
            let mut sum_a = 0u32;

            for (role_name, alphas) in layers {
                let a = u32::from(alphas[i]);
                if a == 0 {
                    continue;
                }
                let rgb = theme_colors.get(role_name).ok_or_else(|| {
                    format!(
                        "{}: theme \"{theme_name}\" missing role \"{role_name}\"",
                        path.display()
                    )
                })?;
                sum_r += a * u32::from(rgb.r);
                sum_g += a * u32::from(rgb.g);
                sum_b += a * u32::from(rgb.b);
                sum_a += a;
            }

            let comp_r = ((sum_r + 127) / 255).min(255) as u8;
            let comp_g = ((sum_g + 127) / 255).min(255) as u8;
            let comp_b = ((sum_b + 127) / 255).min(255) as u8;
            let comp_a = sum_a.min(255) as u8;

            let p = direct_pixels[i];
            let pixel_diff = comp_r
                .abs_diff(p.red())
                .max(comp_g.abs_diff(p.green()))
                .max(comp_b.abs_diff(p.blue()))
                .max(comp_a.abs_diff(p.alpha()));
            theme_max_diff = theme_max_diff.max(pixel_diff);
        }

        if theme_max_diff > MAX_TINT_CHANNEL_DIFF {
            return Err(format!(
                "{}: tint check failed for theme \"{theme_name}\": max channel diff {theme_max_diff} exceeds {MAX_TINT_CHANNEL_DIFF}",
                path.display()
            ));
        }
        max_diff = max_diff.max(theme_max_diff);
    }

    Ok(max_diff)
}

fn build_mock_glyph_layers(
    stem: &str,
    path: &Path,
    config: &ThemesConfig,
    files: &mut BTreeMap<String, Vec<u8>>,
    tray_roles: &mut BTreeMap<String, Vec<String>>,
) -> Result<u8, String> {
    let svg = fs::read_to_string(path)
        .map_err(|err| format!("{}: failed to read SVG: {err}", path.display()))?;
    let tokenized = tokenize_mock_roles(&svg, &config.roles, path)?;

    let mut role_names: Vec<&str> = config.roles.iter().map(|r| r.name.as_str()).collect();
    role_names.push(MOCK_BOLT_ROLE);

    let mut layers: Vec<(String, Vec<u8>)> = Vec::new();
    let mut expected_dims: Option<(u32, u32)> = None;

    for &role_name in &role_names {
        let isolated_svg = apply_mock_role_map(&tokenized, &config.roles, |name| {
            if name == role_name {
                "#FFFFFF"
            } else {
                "#000000"
            }
        });
        let rendered = render_native_svg(&isolated_svg, path)?;
        let dims = (rendered.width(), rendered.height());
        if let Some(prev) = expected_dims {
            if prev != dims {
                return Err(format!(
                    "{}: inconsistent render size {}x{} vs {}x{}",
                    path.display(),
                    dims.0,
                    dims.1,
                    prev.0,
                    prev.1
                ));
            }
        } else {
            expected_dims = Some(dims);
        }

        let mut layer_pixmap = Pixmap::new(dims.0, dims.1).ok_or_else(|| {
            format!(
                "{}: failed to allocate {}x{} layer pixmap",
                path.display(),
                dims.0,
                dims.1
            )
        })?;
        let mut alphas = Vec::with_capacity(rendered.pixels().len());
        let mut any_nonzero = false;

        for (dst, src) in layer_pixmap.pixels_mut().iter_mut().zip(rendered.pixels()) {
            // Premultiplied red holds the occluded coverage of the #FFFFFF role against #000000.
            let a = src.red();
            if a > 0 {
                any_nonzero = true;
            }
            alphas.push(a);
            *dst = PremultipliedColorU8::from_rgba(a, a, a, a)
                .unwrap_or(PremultipliedColorU8::TRANSPARENT);
        }

        if any_nonzero {
            let png = layer_pixmap.encode_png().map_err(|err| {
                format!(
                    "{}: failed to encode layer '{}' PNG: {err}",
                    path.display(),
                    role_name
                )
            })?;
            files.insert(format!("tray/{stem}.{role_name}.png"), png);
            layers.push((role_name.to_string(), alphas));
        }
    }

    let present_roles: Vec<String> = layers.iter().map(|(name, _)| name.clone()).collect();
    tray_roles.insert(stem.to_string(), present_roles);

    let (width, height) =
        expected_dims.ok_or_else(|| format!("{}: no roles configured", path.display()))?;
    // Rasterize the Contrast Themes silhouette separately so the bolt can clear the badge
    // halo while the regular color layers keep the original artwork.
    let hc_svg = apply_mock_role_map(
        &tokenized.replace(" data-hc-transform=", " transform="),
        &config.roles,
        |name| match name {
            "mockFill" | "line" => "#FFFFFF",
            _ => "#000000",
        },
    );
    let mut hc = render_native_svg(&hc_svg, path)?;
    for pixel in hc.pixels_mut() {
        // White coverage excludes the black bolt, which becomes a transparent cutout.
        let alpha = pixel.red();
        *pixel = PremultipliedColorU8::from_rgba(alpha, alpha, alpha, alpha)
            .expect("valid white alpha mask");
    }
    let hc_png = hc.encode_png().map_err(|err| {
        format!(
            "{}: failed to encode high-contrast PNG: {err}",
            path.display()
        )
    })?;
    files.insert(format!("tray/{stem}.hc.png"), hc_png);

    verify_mock_tint_composition(path, &tokenized, config, &layers, width, height)
}

fn verify_mock_tint_composition(
    path: &Path,
    tokenized: &str,
    config: &ThemesConfig,
    layers: &[(String, Vec<u8>)],
    width: u32,
    height: u32,
) -> Result<u8, String> {
    let find_layer = |name: &str| -> Result<&[u8], String> {
        layers
            .iter()
            .find(|(role, _)| role == name)
            .map(|(_, alphas)| alphas.as_slice())
            .ok_or_else(|| format!("{}: missing required mock layer \"{name}\"", path.display()))
    };
    let fill_layer = find_layer("mockFill")?;
    let line_layer = find_layer("line")?;
    let bolt_layer = find_layer(MOCK_BOLT_ROLE)?;

    let pixel_count = (width as usize) * (height as usize);
    let mut max_diff = 0u8;

    for (theme_name, theme_colors) in &config.themes {
        let fill_rgb = *theme_colors.get("mockFill").ok_or_else(|| {
            format!(
                "{}: theme \"{theme_name}\" missing role \"mockFill\"",
                path.display()
            )
        })?;
        let line_rgb = *theme_colors.get("line").ok_or_else(|| {
            format!(
                "{}: theme \"{theme_name}\" missing role \"line\"",
                path.display()
            )
        })?;

        let mut theme_max_diff = 0u8;
        if theme_name.starts_with("hc-") || fill_rgb == line_rgb {
            let hc_ref_svg = apply_mock_role_map(tokenized, &config.roles, |name| {
                if name == "mockFill" || name == "line" {
                    "#FFFFFF"
                } else {
                    "#000000"
                }
            });
            let direct_hc = render_native_svg(&hc_ref_svg, path)?;
            let mut cutout_pixels = 0usize;
            let mut solid_fill_pixels = 0usize;

            for i in 0..pixel_count {
                let comp = compose_mock_additive_hc_pixel(
                    fill_layer[i],
                    fill_rgb,
                    line_layer[i],
                    line_rgb,
                );
                let ref_alpha = direct_hc.pixels()[i].red();
                let ref_comp = premul_pixel(ref_alpha, line_rgb);
                if bolt_layer[i] == 255 && comp[3] == 0 {
                    cutout_pixels += 1;
                }
                if fill_layer[i] == 255 && comp[3] == 255 {
                    solid_fill_pixels += 1;
                }
                let pixel_diff = comp[0]
                    .abs_diff(ref_comp[0])
                    .max(comp[1].abs_diff(ref_comp[1]))
                    .max(comp[2].abs_diff(ref_comp[2]))
                    .max(comp[3].abs_diff(ref_comp[3]));
                theme_max_diff = theme_max_diff.max(pixel_diff);
            }

            if cutout_pixels == 0 || solid_fill_pixels == 0 {
                return Err(format!(
                    "{}: high-contrast cutout check failed for theme \"{theme_name}\" (cutout={cutout_pixels}, solid={solid_fill_pixels})",
                    path.display()
                ));
            }
        } else {
            let hex_by_role: BTreeMap<&str, String> = theme_colors
                .iter()
                .map(|(name, rgb)| {
                    (
                        name.as_str(),
                        format!("#{:02X}{:02X}{:02X}", rgb.r, rgb.g, rgb.b),
                    )
                })
                .collect();
            let themed_svg = apply_mock_role_map(tokenized, &config.roles, |name| {
                if name == MOCK_BOLT_ROLE {
                    MOCK_BOLT_HEX
                } else {
                    hex_by_role.get(name).map_or("#000000", String::as_str)
                }
            });
            let direct = render_native_svg(&themed_svg, path)?;
            if direct.width() != width || direct.height() != height {
                return Err(format!(
                    "{}: theme \"{theme_name}\" rendered as {}x{} instead of {width}x{height}",
                    path.display(),
                    direct.width(),
                    direct.height()
                ));
            }

            let direct_pixels = direct.pixels();
            for i in 0..pixel_count {
                let comp = compose_additive_pixel(&[
                    (fill_layer[i], fill_rgb),
                    (line_layer[i], line_rgb),
                    (bolt_layer[i], MOCK_BOLT_RGB),
                ]);

                let p = direct_pixels[i];
                let pixel_diff = comp[0]
                    .abs_diff(p.red())
                    .max(comp[1].abs_diff(p.green()))
                    .max(comp[2].abs_diff(p.blue()))
                    .max(comp[3].abs_diff(p.alpha()));
                theme_max_diff = theme_max_diff.max(pixel_diff);
            }
        }

        if theme_max_diff > MAX_TINT_CHANNEL_DIFF {
            return Err(format!(
                "{}: tint check failed for theme \"{theme_name}\": max channel diff {theme_max_diff} exceeds {MAX_TINT_CHANNEL_DIFF}",
                path.display()
            ));
        }
        max_diff = max_diff.max(theme_max_diff);
    }

    Ok(max_diff)
}

fn premul_pixel(alpha: u8, rgb: Rgb) -> [u8; 4] {
    let sa = u32::from(alpha);
    [
        ((u32::from(rgb.r) * sa + 127) / 255) as u8,
        ((u32::from(rgb.g) * sa + 127) / 255) as u8,
        ((u32::from(rgb.b) * sa + 127) / 255) as u8,
        alpha,
    ]
}

fn compose_additive_pixel(items: &[(u8, Rgb)]) -> [u8; 4] {
    let mut sum_r = 0u32;
    let mut sum_g = 0u32;
    let mut sum_b = 0u32;
    let mut sum_a = 0u32;
    for &(alpha, rgb) in items {
        let a = u32::from(alpha);
        if a == 0 {
            continue;
        }
        sum_r += a * u32::from(rgb.r);
        sum_g += a * u32::from(rgb.g);
        sum_b += a * u32::from(rgb.b);
        sum_a += a;
    }
    [
        ((sum_r + 127) / 255).min(255) as u8,
        ((sum_g + 127) / 255).min(255) as u8,
        ((sum_b + 127) / 255).min(255) as u8,
        sum_a.min(255) as u8,
    ]
}

fn compose_mock_additive_hc_pixel(fill_a: u8, fill_rgb: Rgb, line_a: u8, line_rgb: Rgb) -> [u8; 4] {
    compose_additive_pixel(&[(fill_a, fill_rgb), (line_a, line_rgb)])
}

fn tokenize_mock_roles(svg: &str, roles: &[RoleDef], path: &Path) -> Result<String, String> {
    if svg.contains(MOCK_BOLT_PLACEHOLDER) {
        return Err(format!(
            "{}: SVG contains reserved placeholder {MOCK_BOLT_PLACEHOLDER}",
            path.display()
        ));
    }
    let with_bolt = svg.replace(MOCK_BOLT_HEX, MOCK_BOLT_PLACEHOLDER);
    tokenize_roles(&with_bolt, roles, path)
}

fn apply_mock_role_map<'a>(
    tokenized: &str,
    roles: &[RoleDef],
    mut color_for: impl FnMut(&str) -> &'a str,
) -> String {
    let after_roles = apply_role_map(tokenized, roles, |name| color_for(name));
    after_roles.replace(MOCK_BOLT_PLACEHOLDER, color_for(MOCK_BOLT_ROLE))
}

/// Replaces every role literal with a collision-free placeholder before applying target colours.
fn tokenize_roles(svg: &str, roles: &[RoleDef], path: &Path) -> Result<String, String> {
    if svg.contains("__PT_ROLE_") {
        return Err(format!(
            "{}: SVG contains reserved placeholder prefix __PT_ROLE_",
            path.display()
        ));
    }
    let mut out = svg.to_string();
    for (idx, role) in roles.iter().enumerate() {
        let placeholder = format!("__PT_ROLE_{idx}__");
        out = out.replace(&role.literal, &placeholder);
    }
    Ok(out)
}

fn apply_role_map<'a>(
    tokenized: &str,
    roles: &[RoleDef],
    mut color_for: impl FnMut(&str) -> &'a str,
) -> String {
    let mut out = tokenized.to_string();
    for (idx, role) in roles.iter().enumerate() {
        let placeholder = format!("__PT_ROLE_{idx}__");
        out = out.replace(&placeholder, color_for(&role.name));
    }
    out
}

fn render_native_svg(svg: &str, path: &Path) -> Result<Pixmap, String> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default())
        .map_err(|err| format!("{}: failed to parse SVG: {err}", path.display()))?;
    let svg_size = tree.size();
    let w_f = svg_size.width();
    let h_f = svg_size.height();
    let width = w_f.round() as u32;
    let height = h_f.round() as u32;
    if width == 0
        || height == 0
        || (w_f - width as f32).abs() > 1e-3
        || (h_f - height as f32).abs() > 1e-3
    {
        return Err(format!(
            "{}: expected integer SVG dimensions, got {w_f}x{h_f}",
            path.display()
        ));
    }

    let mut pixmap = Pixmap::new(width, height).ok_or_else(|| {
        format!(
            "{}: failed to allocate {width}x{height} pixmap",
            path.display()
        )
    })?;
    resvg::render(&tree, Transform::identity(), &mut pixmap.as_mut());
    Ok(pixmap)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Rgb, apply_role_map, parse_hex_rgb, parse_themes_json, tokenize_roles};

    const SAMPLE_THEMES: &str = r##"{
      "source": "dark",
      "roles": {
        "line": "#E5E7EB",
        "accent": "#60CDFF",
        "badgeSymbol": "#000000"
      },
      "themes": {
        "dark": {
          "line": "#E5E7EB",
          "accent": "#60CDFF",
          "badgeSymbol": "#000000"
        },
        "light": {
          "line": "#1F1F1F",
          "accent": "#0078D4",
          "badgeSymbol": "#FFFFFF"
        }
      }
    }"##;

    #[test]
    fn parses_valid_themes_json_preserving_role_order() {
        let cfg = parse_themes_json(SAMPLE_THEMES).expect("valid themes.json");
        let names: Vec<&str> = cfg.roles.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["line", "accent", "badgeSymbol"]);
        assert_eq!(
            cfg.themes["light"]["accent"],
            Rgb {
                r: 0x00,
                g: 0x78,
                b: 0xD4
            }
        );
    }

    #[test]
    fn rejects_invalid_themes_json() {
        let missing_role = r##"{
          "roles": { "line": "#E5E7EB", "accent": "#60CDFF" },
          "themes": { "dark": { "line": "#E5E7EB" } }
        }"##;
        assert!(parse_themes_json(missing_role).is_err());

        let unknown_role = r##"{
          "roles": { "line": "#E5E7EB" },
          "themes": { "dark": { "line": "#E5E7EB", "extra": "#FFFFFF" } }
        }"##;
        assert!(parse_themes_json(unknown_role).is_err());

        let lowercase_literal = r##"{
          "roles": { "line": "#e5e7eb" },
          "themes": { "dark": { "line": "#E5E7EB" } }
        }"##;
        assert!(parse_themes_json(lowercase_literal).is_err());

        let duplicate_literal = r##"{
          "roles": { "a": "#E5E7EB", "b": "#E5E7EB" },
          "themes": { "dark": { "a": "#E5E7EB", "b": "#E5E7EB" } }
        }"##;
        assert!(parse_themes_json(duplicate_literal).is_err());

        let bad_hex = r##"{
          "roles": { "line": "#E5E7EB" },
          "themes": { "dark": { "line": "white" } }
        }"##;
        assert!(parse_themes_json(bad_hex).is_err());
    }

    #[test]
    fn two_pass_role_substitution_avoids_collisions_and_keeps_mask_keywords() {
        let cfg = parse_themes_json(SAMPLE_THEMES).expect("valid themes.json");
        let svg = r##"<svg><rect fill="white"/><rect fill="black"/><path stroke="#E5E7EB" fill="#000000"/></svg>"##;
        let tokenized = tokenize_roles(svg, &cfg.roles, Path::new("test.svg")).expect("tokenized");
        let isolated_symbol = apply_role_map(&tokenized, &cfg.roles, |name| {
            if name == "badgeSymbol" {
                "#FFFFFF"
            } else {
                "#000000"
            }
        });
        assert_eq!(
            isolated_symbol,
            r##"<svg><rect fill="white"/><rect fill="black"/><path stroke="#000000" fill="#FFFFFF"/></svg>"##
        );
    }

    #[test]
    fn rejects_non_ascii_seven_byte_hex_without_panicking() {
        let input = "#aééa";
        assert_eq!(input.len(), 7);
        assert!(parse_hex_rgb(input).is_err());
    }

    fn srgb_channel_to_linear(channel: u8) -> f64 {
        let c = f64::from(channel) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn relative_luminance(rgb: Rgb) -> f64 {
        0.2126 * srgb_channel_to_linear(rgb.r)
            + 0.7152 * srgb_channel_to_linear(rgb.g)
            + 0.0722 * srgb_channel_to_linear(rgb.b)
    }

    fn wcag_contrast(a: Rgb, b: Rgb) -> f64 {
        let la = relative_luminance(a);
        let lb = relative_luminance(b);
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn mock_fill_and_bolt_meet_wcag_aa_contrast_in_both_themes() {
        let tray_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tray");
        let themes_raw =
            std::fs::read_to_string(tray_dir.join("themes.json")).expect("read themes.json");
        let cfg = parse_themes_json(&themes_raw).expect("parse themes.json");
        for theme_name in ["dark", "light"] {
            let fill = cfg.themes[theme_name]["mockFill"];
            let ratio = wcag_contrast(fill, super::MOCK_BOLT_RGB);
            assert!(
                ratio >= 4.5,
                "theme {theme_name} mockFill vs #FCE100 contrast {ratio:.2} < 4.5"
            );
        }
    }

    #[test]
    fn mock_16px_bolt_remains_separated_from_warning_badge() {
        let tray_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tray");
        let out = super::build_tray_icons(&tray_dir).expect("build tray icons");

        let bolt_svg = std::fs::read_to_string(tray_dir.join("tray-mock-enabled-16.svg"))
            .expect("read tray-mock-enabled-16");
        let themes_raw =
            std::fs::read_to_string(tray_dir.join("themes.json")).expect("read themes.json");
        let cfg = parse_themes_json(&themes_raw).expect("parse themes.json");
        let tokenized = super::tokenize_mock_roles(
            &bolt_svg,
            &cfg.roles,
            &tray_dir.join("tray-mock-enabled-16.svg"),
        )
        .expect("tokenize mock svg");
        let isolated_bolt = super::apply_mock_role_map(&tokenized, &cfg.roles, |name| {
            if name == super::MOCK_BOLT_ROLE {
                "#FFFFFF"
            } else {
                "#000000"
            }
        });
        let bolt_pix = super::render_native_svg(&isolated_bolt, Path::new("bolt")).unwrap();
        let ring_pix = super::render_native_svg(
            &std::fs::read_to_string(tray_dir.join("badge-ring-16.svg")).unwrap(),
            Path::new("ring"),
        )
        .unwrap();
        let warn_svg = std::fs::read_to_string(tray_dir.join("badge-warning-16.svg")).unwrap();
        let warn_pix = super::render_native_svg(&warn_svg, Path::new("warn")).unwrap();

        assert!(
            out.files
                .contains_key("tray/tray-mock-enabled-16.mockBolt.png")
        );

        // After subtracting badge-ring-16 from the 16 px mock glyph, opaque bolt pixels
        // must never overlap or orthogonally touch opaque Badge::Warning body pixels.
        let w = 16usize;
        for y in 0..w {
            for x in 0..w {
                let i = y * w + x;
                let bolt_after_ring = (u16::from(bolt_pix.pixels()[i].red())
                    * (255 - u16::from(ring_pix.pixels()[i].alpha()))
                    + 127)
                    / 255;
                if bolt_after_ring < 128 {
                    continue;
                }
                assert!(
                    warn_pix.pixels()[i].alpha() < 32,
                    "16px mock bolt overlaps Badge::Warning at ({x}, {y})"
                );
                for (dx, dy) in [(-1isize, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = x as isize + dx;
                    let ny = y as isize + dy;
                    if (0..w as isize).contains(&nx) && (0..w as isize).contains(&ny) {
                        let ni = ny as usize * w + nx as usize;
                        assert!(
                            warn_pix.pixels()[ni].alpha() < 128,
                            "16px mock bolt ({x},{y}) touches opaque Badge::Warning ({nx},{ny})"
                        );
                    }
                }
            }
        }
    }
}
