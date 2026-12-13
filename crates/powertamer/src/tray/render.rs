//! Tint and composite white-alpha tray layers into premultiplied BGRA pixels.

pub type Rgb = [u8; 3];
type Pixel = [u8; 4];

#[cfg(any(powertamer_mock, test))]
pub const MOCK_FILL: Rgb = [0x74, 0x4d, 0xa9];
#[cfg(any(powertamer_mock, test))]
pub const MOCK_BOLT: Rgb = [0xfc, 0xe1, 0x00];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub line: Rgb,
    pub back_edges: Rgb,
    pub accent: Rgb,
    pub critical: Rgb,
    pub caution: Rgb,
}

impl Palette {
    pub const DARK_BACKGROUND: Rgb = [0x20; 3];
    pub const LIGHT_BACKGROUND: Rgb = [0xf3; 3];

    pub fn new(
        light: bool,
        background: Rgb,
        accent: Option<Rgb>,
        high_contrast: Option<Rgb>,
    ) -> Self {
        if let Some(color) = high_contrast {
            return Self {
                line: color,
                back_edges: color,
                accent: color,
                critical: color,
                caution: color,
            };
        }
        // Role colors match assets/icons/tray/themes.json.
        let mut palette = if light {
            Self {
                line: [0x1f; 3],
                back_edges: [0x94, 0x98, 0xa0],
                accent: [0x00, 0x78, 0xd4],
                critical: [0xc4, 0x2b, 0x1c],
                caution: [0x9d, 0x5d, 0x00],
            }
        } else {
            Self {
                line: [0xe5, 0xe7, 0xeb],
                back_edges: [0x5e, 0x62, 0x6a],
                accent: [0x60, 0xcd, 0xff],
                critical: [0xff, 0x99, 0xa4],
                caution: [0xfc, 0xe1, 0x00],
            }
        };
        if let Some(accent) = accent.filter(|&shade| contrast(shade, background) >= 3.0) {
            palette.accent = accent;
        }
        palette
    }

    #[cfg(any(powertamer_mock, test))]
    pub fn is_high_contrast(self) -> bool {
        self.line == self.caution && self.line == self.critical
    }
}

pub(crate) fn contrast(a: Rgb, b: Rgb) -> f64 {
    fn luminance(rgb: Rgb) -> f64 {
        let [r, g, b] = rgb.map(|channel| {
            let value = f64::from(channel) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }
    let a = luminance(a);
    let b = luminance(b);
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub fn icon_size(dpi: u32) -> u32 {
    // Nearest of the four hand-tuned layers to the DPI-scaled 16 px.
    [16, 20, 24, 32]
        .into_iter()
        .min_by_key(|size: &u32| (*size * 96).abs_diff(dpi.saturating_mul(16)))
        .expect("four icon sizes")
}

fn scale(channel: u8, alpha: u8) -> u8 {
    ((u16::from(channel) * u16::from(alpha) + 127) / 255) as u8
}

fn tint([r, g, b]: Rgb, alpha: u8) -> Pixel {
    [scale(b, alpha), scale(g, alpha), scale(r, alpha), alpha]
}

pub fn compose(
    pixel_count: usize,
    layers: &[(&[u8], Rgb)],
    badge: Option<(&[u8], &[u8], Rgb)>,
) -> Vec<Pixel> {
    let mut pixels = vec![[0u8; 4]; pixel_count];
    for &(mask, color) in layers {
        for (pixel, &alpha) in pixels.iter_mut().zip(mask) {
            for (channel, value) in pixel.iter_mut().zip(tint(color, alpha)) {
                *channel = channel.saturating_add(value);
            }
        }
    }
    if let Some((ring, mask, color)) = badge {
        for ((pixel, &erase), &alpha) in pixels.iter_mut().zip(ring).zip(mask) {
            for (channel, overlay) in pixel.iter_mut().zip(tint(color, alpha)) {
                let base = scale(*channel, 255 - erase);
                *channel = overlay.saturating_add(scale(base, 255 - alpha));
            }
        }
    }
    pixels
}

#[cfg(any(powertamer_mock, test))]
pub fn compose_mock(
    pixel_count: usize,
    palette: Palette,
    fill: &[u8],
    line: &[u8],
    bolt: &[u8],
    badge: Option<(&[u8], &[u8], Rgb)>,
) -> Vec<Pixel> {
    // High contrast omits the bolt fill so the silhouette is a crisp cutout inside the solid cube.
    if palette.is_high_contrast() {
        compose(
            pixel_count,
            &[(fill, palette.line), (line, palette.line)],
            badge,
        )
    } else {
        compose(
            pixel_count,
            &[(fill, MOCK_FILL), (line, palette.line), (bolt, MOCK_BOLT)],
            badge,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tints_adds_coverage_erases_the_ring_and_overlays_the_badge() {
        let line = ([128, 255, 255, 0], [255, 0, 0]);
        let accent = ([127, 0, 0, 255], [0, 150, 255]);
        let ring = [0, 255, 128, 0];
        let badge = [0, 255, 0, 128];
        assert_eq!(
            compose(
                4,
                &[(&line.0, line.1), (&accent.0, accent.1)],
                Some((&ring, &badge, [0, 255, 0]))
            ),
            [
                [127, 75, 128, 255],
                [0, 255, 0, 255],
                [0, 0, 127, 127],
                [127, 203, 0, 255]
            ],
        );
        assert_eq!(
            compose(1, &[(&[255], [1, 2, 3])], Some((&[255], &[0], [0; 3]))),
            [[0; 4]]
        );
    }

    #[test]
    fn accent_falls_back_below_three_to_one_or_if_unavailable() {
        for (light, background, fallback, visible) in [
            (
                false,
                Palette::DARK_BACKGROUND,
                [0x60, 0xcd, 0xff],
                [255; 3],
            ),
            (true, Palette::LIGHT_BACKGROUND, [0x00, 0x78, 0xd4], [0; 3]),
        ] {
            assert_eq!(Palette::new(light, background, None, None).accent, fallback);
            assert_eq!(
                Palette::new(light, background, Some(background), None).accent,
                fallback
            );
            assert_eq!(
                Palette::new(light, background, Some(visible), None).accent,
                visible
            );
        }
        assert_eq!(
            Palette::new(false, [0; 3], Some([90; 3]), None).accent,
            [90; 3]
        );
        assert_eq!(
            Palette::new(false, [0; 3], Some([89; 3]), None).accent,
            [0x60, 0xcd, 0xff]
        );
    }

    #[test]
    fn every_high_contrast_layer_uses_the_system_foreground() {
        let foreground = [10, 190, 234];
        let palette = Palette::new(false, [0; 3], Some([255; 3]), Some(foreground));
        assert_eq!(
            [
                palette.line,
                palette.back_edges,
                palette.accent,
                palette.critical,
                palette.caution
            ],
            [foreground; 5]
        );
    }

    #[test]
    fn selects_the_hand_tuned_size_for_the_taskbar_dpi() {
        assert_eq!(
            [96, 120, 144, 168, 192, 240].map(icon_size),
            [16, 20, 24, 24, 32, 32]
        );
    }

    #[test]
    fn mock_composition_keeps_purple_fill_and_fixed_bolt_in_color_themes() {
        for light in [false, true] {
            let palette = Palette::new(light, Palette::DARK_BACKGROUND, None, None);
            assert!(!palette.is_high_contrast());
            let pixels = compose_mock(3, palette, &[255, 0, 0], &[0, 255, 0], &[0, 0, 255], None);
            assert_eq!(pixels[0], [MOCK_FILL[2], MOCK_FILL[1], MOCK_FILL[0], 255]);
            assert_eq!(
                pixels[1],
                [palette.line[2], palette.line[1], palette.line[0], 255]
            );
            assert_eq!(pixels[2], [MOCK_BOLT[2], MOCK_BOLT[1], MOCK_BOLT[0], 255]);
        }
    }

    #[test]
    fn mock_composition_cuts_out_bolt_in_high_contrast() {
        let fg = [255, 255, 255];
        let palette = Palette::new(false, [0; 3], None, Some(fg));
        assert!(palette.is_high_contrast());
        let pixels = compose_mock(3, palette, &[255, 0, 0], &[0, 255, 0], &[0, 0, 255], None);
        assert_eq!(pixels[0], [255, 255, 255, 255]);
        assert_eq!(pixels[1], [255, 255, 255, 255]);
        assert_eq!(pixels[2], [0, 0, 0, 0]);
    }
}
