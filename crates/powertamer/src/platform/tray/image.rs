//! Decode the generated PNG layers with the Windows PNG codec and build an HICON.

#[cfg(powertamer_mock)]
use crate::tray::render::compose_mock;
use crate::tray::render::{Palette, Rgb, compose};
use crate::tray::{Badge, Failure, TrayState};
use std::ffi::c_void;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::SetLastError;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, HBITMAP,
};
use windows_sys::Win32::Graphics::GdiPlus::{
    BitmapData, GdipBitmapLockBits, GdipBitmapUnlockBits, GdipCreateBitmapFromStream,
    GdipDisposeImage, GdipGetImageHeight, GdipGetImageWidth, GdiplusShutdown, GdiplusStartup,
    GdiplusStartupInput, GpBitmap, ImageLockModeRead, Ok as GDI_OK, PixelFormatAlpha,
    PixelFormatCanonical, PixelFormatGDI, Rect, Status,
};
use windows_sys::Win32::UI::Shell::SHCreateMemStream;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, HICON, ICONINFO,
};
use windows_sys::core::IUnknown_Vtbl;

type Png = &'static [u8];

struct Assets {
    line: Png,
    accent: Png,
    back_edges: Option<Png>,
    ring: Png,
    badges: [Png; 5],
}

macro_rules! png {
    ($($part:literal),+) => {
        include_bytes!(concat!("../../../../../assets/icons/generated/tray/", $($part,)+ ".png"))
    };
}

macro_rules! assets {
    ($base:literal, $size:literal, $edges:expr) => {
        Assets {
            line: png!($base, "-", $size, ".line"),
            accent: png!($base, "-", $size, ".accent"),
            back_edges: $edges,
            ring: png!("badge-ring-", $size),
            badges: [
                png!("badge-error-", $size, ".critical"),
                png!("badge-warning-", $size, ".caution"),
                png!("badge-readonly-", $size, ".line"),
                png!("badge-paused-", $size, ".line"),
                png!("badge-keepawake-", $size, ".line"),
            ],
        }
    };
}

fn assets(size: u32, enabled: bool) -> Assets {
    macro_rules! glyph {
        ($base:literal) => {
            match size {
                16 => assets!($base, "16", None),
                20 => assets!($base, "20", None),
                24 => assets!($base, "24", Some(png!($base, "-24.backEdges"))),
                32 => assets!($base, "32", Some(png!($base, "-32.backEdges"))),
                _ => unreachable!("tray icon size"),
            }
        };
    }
    if enabled {
        glyph!("tray-enabled")
    } else {
        glyph!("tray-disabled")
    }
}

pub fn render(state: &TrayState, size: u32, palette: Palette) -> Result<Icon, Failure> {
    let pixels = render_pixels(state.tiers_enabled, state.badge, size, palette)?;
    Icon::new(size as i32, &pixels)
}

#[cfg(powertamer_mock)]
pub fn render_mock(state: &TrayState, size: u32, palette: Palette) -> Result<Icon, Failure> {
    let pixels = render_mock_pixels(state.tiers_enabled, state.badge, size, palette)?;
    Icon::new(size as i32, &pixels)
}

fn render_pixels(
    tiers_enabled: bool,
    badge: Badge,
    size: u32,
    palette: Palette,
) -> Result<Vec<[u8; 4]>, Failure> {
    let assets = assets(size, tiers_enabled);
    let decoder = PngDecoder::start()?;
    let line = decoder.alpha(assets.line, size)?;
    let accent = decoder.alpha(assets.accent, size)?;
    let back_edges = assets
        .back_edges
        .map(|png| decoder.alpha(png, size))
        .transpose()?;
    let mut layers: Vec<(&[u8], Rgb)> = Vec::with_capacity(3);
    if let Some(edges) = &back_edges {
        layers.push((edges, palette.back_edges));
    }
    layers.extend([(line.as_slice(), palette.line), (&accent, palette.accent)]);

    let badge_role = match badge {
        Badge::Error => Some((0, palette.critical)),
        Badge::Warning => Some((1, palette.caution)),
        Badge::Readonly => Some((2, palette.line)),
        Badge::Paused => Some((3, palette.line)),
        Badge::KeepAwake => Some((4, palette.line)),
        Badge::None => None,
    };
    let overlay = badge_role
        .map(|(index, color)| -> Result<_, Failure> {
            let ring = decoder.alpha(assets.ring, size)?;
            let mask = decoder.alpha(assets.badges[index], size)?;
            Ok((ring, mask, color))
        })
        .transpose()?;
    Ok(compose(
        (size * size) as usize,
        &layers,
        overlay
            .as_ref()
            .map(|(ring, mask, color)| (ring.as_slice(), mask.as_slice(), *color)),
    ))
}

#[cfg(powertamer_mock)]
struct MockAssets {
    fill: Png,
    line: Png,
    bolt: Png,
    high_contrast: Png,
    ring: Png,
    badges: [Png; 5],
}

#[cfg(powertamer_mock)]
macro_rules! mock_assets {
    ($base:literal, $size:literal) => {
        MockAssets {
            fill: png!($base, "-", $size, ".mockFill"),
            line: png!($base, "-", $size, ".line"),
            bolt: png!($base, "-", $size, ".mockBolt"),
            high_contrast: png!($base, "-", $size, ".hc"),
            ring: png!("badge-ring-", $size),
            badges: [
                png!("badge-error-", $size, ".critical"),
                png!("badge-warning-", $size, ".caution"),
                png!("badge-readonly-", $size, ".line"),
                png!("badge-paused-", $size, ".line"),
                png!("badge-keepawake-", $size, ".line"),
            ],
        }
    };
}

#[cfg(powertamer_mock)]
fn mock_assets(size: u32, enabled: bool) -> MockAssets {
    macro_rules! glyph {
        ($base:literal) => {
            match size {
                16 => mock_assets!($base, "16"),
                20 => mock_assets!($base, "20"),
                24 => mock_assets!($base, "24"),
                32 => mock_assets!($base, "32"),
                _ => unreachable!("tray icon size"),
            }
        };
    }
    if enabled {
        glyph!("tray-mock-enabled")
    } else {
        glyph!("tray-mock-disabled")
    }
}

#[cfg(powertamer_mock)]
fn render_mock_pixels(
    tiers_enabled: bool,
    badge: Badge,
    size: u32,
    palette: Palette,
) -> Result<Vec<[u8; 4]>, Failure> {
    let assets = mock_assets(size, tiers_enabled);
    let decoder = PngDecoder::start()?;
    let badge_role = match badge {
        Badge::Error => Some((0, palette.critical)),
        Badge::Warning => Some((1, palette.caution)),
        Badge::Readonly => Some((2, palette.line)),
        Badge::Paused => Some((3, palette.line)),
        Badge::KeepAwake => Some((4, palette.line)),
        Badge::None => None,
    };
    let overlay = badge_role
        .map(|(index, color)| -> Result<_, Failure> {
            let ring = decoder.alpha(assets.ring, size)?;
            let mask = decoder.alpha(assets.badges[index], size)?;
            Ok((ring, mask, color))
        })
        .transpose()?;
    let overlay = overlay
        .as_ref()
        .map(|(ring, mask, color)| (ring.as_slice(), mask.as_slice(), *color));
    let pixel_count = (size * size) as usize;
    if palette.is_high_contrast() {
        let silhouette = decoder.alpha(assets.high_contrast, size)?;
        Ok(compose(
            pixel_count,
            &[(&silhouette, palette.line)],
            overlay,
        ))
    } else {
        let fill = decoder.alpha(assets.fill, size)?;
        let line = decoder.alpha(assets.line, size)?;
        let bolt = decoder.alpha(assets.bolt, size)?;
        Ok(compose_mock(
            pixel_count,
            palette.line,
            &fill,
            &line,
            &bolt,
            overlay,
        ))
    }
}

/// A decoded menu icon: square alpha coverage, `size` pixels wide.
pub(super) struct Mask {
    pub(super) size: i32,
    pub(super) alpha: Vec<u8>,
}

macro_rules! menu_png {
    ($size:literal) => {
        (
            $size,
            include_bytes!(concat!(
                "../../../../../assets/icons/generated/menu/drink-coffee-",
                $size,
                ".png"
            ))
            .as_slice(),
        )
    };
}

/// The coffee cup mask whose size is closest to `size`, preferring the smaller on ties.
pub(super) fn coffee_mask(size: i32) -> Result<Mask, Failure> {
    const MASKS: [(u32, Png); 5] = [
        menu_png!(16),
        menu_png!(20),
        menu_png!(24),
        menu_png!(28),
        menu_png!(32),
    ];
    let (mask_size, png) = MASKS
        .into_iter()
        .min_by_key(|&(mask, _)| (mask as i32 - size).abs())
        .expect("menu masks");
    let alpha = PngDecoder::start()?.alpha(png, mask_size)?;
    Ok(Mask {
        size: mask_size as i32,
        alpha,
    })
}

struct PngDecoder(usize);

impl PngDecoder {
    fn start() -> Result<Self, Failure> {
        let mut token = 0;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        // SAFETY: The settings and token have the required layout and live through startup.
        check_status("png_startup", unsafe {
            GdiplusStartup(&mut token, &input, null_mut())
        })?;
        Ok(Self(token))
    }

    fn alpha(&self, png: Png, size: u32) -> Result<Vec<u8>, Failure> {
        // SAFETY: The embedded byte slice is readable for its entire length.
        let stream = Stream(unsafe {
            SetLastError(0);
            SHCreateMemStream(png.as_ptr(), png.len() as u32)
        });
        if stream.0.is_null() {
            return Err(super::last_failure("png_stream"));
        }
        let mut bitmap = Bitmap(null_mut());
        // SAFETY: The stream stays live until after the bitmap is disposed.
        check_status("png_decode", unsafe {
            GdipCreateBitmapFromStream(stream.0, &mut bitmap.0)
        })?;

        let (mut width, mut height) = (0, 0);
        // SAFETY: The decoded image is live and the out-pointers are writable.
        unsafe {
            check_status("png_width", GdipGetImageWidth(bitmap.0.cast(), &mut width))?;
            check_status(
                "png_height",
                GdipGetImageHeight(bitmap.0.cast(), &mut height),
            )?;
        }
        if (width, height) != (size, size) {
            return Err(Failure {
                stage: "png_dimensions",
                error_code: 0,
            });
        }

        // GDI+ PixelFormat32bppARGB (GdiplusPixelFormats.h).
        const BGRA: i32 =
            10 | (32 << 8) | (PixelFormatAlpha | PixelFormatCanonical | PixelFormatGDI) as i32;
        let rect = Rect {
            X: 0,
            Y: 0,
            Width: size as i32,
            Height: size as i32,
        };
        let mut data = BitmapData::default();
        // SAFETY: The image and lock rectangle were validated above, and the lock is
        // released before the bitmap and its backing stream go out of scope.
        unsafe {
            check_status(
                "png_lock",
                GdipBitmapLockBits(bitmap.0, &rect, ImageLockModeRead as u32, BGRA, &mut data),
            )?;
            let mut alpha = Vec::with_capacity((size * size) as usize);
            for y in 0..size as isize {
                let row = data.Scan0.cast::<u8>().offset(y * data.Stride as isize);
                let bytes = std::slice::from_raw_parts(row, size as usize * 4);
                alpha.extend(bytes.as_chunks::<4>().0.iter().map(|pixel| pixel[3]));
            }
            check_status("png_unlock", GdipBitmapUnlockBits(bitmap.0, &mut data))?;
            Ok(alpha)
        }
    }
}

impl Drop for PngDecoder {
    fn drop(&mut self) {
        // SAFETY: The token came from successful startup and all decoded bitmaps are gone.
        unsafe { GdiplusShutdown(self.0) };
    }
}

struct Stream(*mut c_void);

impl Drop for Stream {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: SHCreateMemStream transferred one IStream reference. IUnknown is its
            // vtable prefix, and this drop releases exactly that reference.
            unsafe {
                let vtable = *self.0.cast::<*const IUnknown_Vtbl>();
                ((*vtable).Release)(self.0);
            }
        }
    }
}

struct Bitmap(*mut GpBitmap);

impl Drop for Bitmap {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: This is an owned GDI+ bitmap and the stream still exists.
            unsafe { GdipDisposeImage(self.0.cast()) };
        }
    }
}

fn check_status(stage: &'static str, status: Status) -> Result<(), Failure> {
    if status == GDI_OK {
        Ok(())
    } else {
        Err(Failure {
            stage,
            error_code: status as u32,
        })
    }
}

struct GdiBitmap(HBITMAP);

impl Drop for GdiBitmap {
    fn drop(&mut self) {
        // SAFETY: This is an owned bitmap and it is not selected into a device context.
        unsafe { DeleteObject(self.0) };
    }
}

pub struct Icon(pub HICON);

impl Icon {
    fn new(size: i32, pixels: &[[u8; 4]]) -> Result<Self, Failure> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut::<c_void>();
        // SAFETY: The header specifies a top-down BGRA DIB and bits is a writable out-pointer.
        let color = unsafe {
            SetLastError(0);
            CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0)
        };
        if color.is_null() {
            return Err(super::last_failure("icon_color_bitmap"));
        }
        let color = GdiBitmap(color);
        // SAFETY: The DIB has exactly size*size four-byte pixels with no row padding.
        unsafe {
            pixels
                .as_ptr()
                .copy_to_nonoverlapping(bits.cast(), pixels.len())
        };

        let width = size as usize;
        let mask_stride = width.div_ceil(16) * 2;
        let mut and_mask = vec![0u8; width * mask_stride];
        for (index, pixel) in pixels.iter().enumerate() {
            if pixel[3] == 0 {
                let (y, x) = (index / width, index % width);
                and_mask[y * mask_stride + x / 8] |= 0x80 >> (x % 8);
            }
        }
        // SAFETY: The one-bit rows in the AND mask are padded to word boundaries.
        let mask = unsafe {
            SetLastError(0);
            CreateBitmap(size, size, 1, 1, and_mask.as_ptr().cast())
        };
        if mask.is_null() {
            return Err(super::last_failure("icon_mask_bitmap"));
        }
        let mask = GdiBitmap(mask);
        // SAFETY: Both live bitmaps have matching dimensions; CreateIconIndirect copies them.
        let icon = unsafe {
            SetLastError(0);
            CreateIconIndirect(&ICONINFO {
                fIcon: 1,
                hbmMask: mask.0,
                hbmColor: color.0,
                ..Default::default()
            })
        };
        if icon.is_null() {
            return Err(super::last_failure("create_icon"));
        }
        Ok(Self(icon))
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: This icon came from CreateIconIndirect and is owned by this wrapper.
        unsafe { DestroyIcon(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_codec_renders_the_embedded_layers_at_each_size() {
        let color = [240, 200, 80];
        let palette = Palette::new(false, [0; 3], None, Some(color));
        for size in [16, 20, 24, 32] {
            for enabled in [false, true] {
                for badge in [
                    Badge::None,
                    Badge::Error,
                    Badge::Warning,
                    Badge::Readonly,
                    Badge::Paused,
                    Badge::KeepAwake,
                ] {
                    let pixels = render_pixels(enabled, badge, size, palette).unwrap();
                    assert_eq!(pixels.len(), (size * size) as usize);
                    assert!(pixels.contains(&[0; 4]));
                    assert!(pixels.contains(&[80, 200, 240, 255]));
                    assert!(Icon::new(size as i32, &pixels).is_ok());
                }
            }
        }
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn high_contrast_mock_bolt_cutout_stays_separate_from_every_badge_halo() {
        let decoder = PngDecoder::start().unwrap();
        let mut failures = Vec::new();
        for (theme, foreground) in [("hc-white", [255; 3]), ("hc-black", [0; 3])] {
            let palette = Palette::new(false, [0; 3], None, Some(foreground));
            for size in [16, 20, 24, 32] {
                let width = size as usize;
                for enabled in [false, true] {
                    let assets = mock_assets(size, enabled);
                    let fill = decoder.alpha(assets.fill, size).unwrap();
                    let line = decoder.alpha(assets.line, size).unwrap();
                    let bolt = decoder.alpha(assets.bolt, size).unwrap();
                    let ring = decoder.alpha(assets.ring, size).unwrap();
                    let solid = compose(
                        width * width,
                        &[
                            (&fill, foreground),
                            (&line, foreground),
                            (&bolt, foreground),
                        ],
                        None,
                    );
                    let plain = render_mock_pixels(enabled, Badge::None, size, palette).unwrap();
                    for badge in [
                        Badge::Error,
                        Badge::Warning,
                        Badge::Readonly,
                        Badge::Paused,
                        Badge::KeepAwake,
                    ] {
                        let pixels = render_mock_pixels(enabled, badge, size, palette).unwrap();
                        let mut has_cutout = false;
                        let mut touches_halo = false;
                        for (i, pixel) in pixels.iter().enumerate() {
                            // Role-layer rounding can differ by two from direct SVG rasterization.
                            if solid[i][3].saturating_sub(plain[i][3]) <= 2 {
                                continue;
                            }
                            let (x, y) = (i % width, i / width);
                            // Leave a pixel of clearance from the halo, including antialiasing.
                            let near_halo =
                                (y.saturating_sub(1)..=(y + 1).min(width - 1)).any(|row| {
                                    (x.saturating_sub(1)..=(x + 1).min(width - 1))
                                        .any(|col| ring[row * width + col] != 0)
                                });
                            touches_halo |= near_halo;
                            has_cutout |= !near_halo && solid[i][3] == 255 && pixel[3] == 0;
                        }
                        if touches_halo || !has_cutout {
                            failures.push(format!(
                                "{theme} {size}px enabled={enabled} {badge:?}: \
                                 touches_halo={touches_halo}, has_cutout={has_cutout}"
                            ));
                        }
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn windows_codec_renders_embedded_mock_layers_across_themes_and_badges() {
        use crate::tray::render::{MOCK_BOLT, MOCK_FILL};

        let palettes = [
            Palette::new(false, Palette::DARK_BACKGROUND, None, None),
            Palette::new(true, Palette::LIGHT_BACKGROUND, None, None),
            Palette::new(false, [0; 3], None, Some([255, 255, 255])),
            Palette::new(false, [0; 3], None, Some([1, 2, 3])),
        ];
        for palette in palettes {
            for size in [16, 20, 24, 32] {
                for enabled in [false, true] {
                    for badge in [
                        Badge::None,
                        Badge::Error,
                        Badge::Warning,
                        Badge::Readonly,
                        Badge::Paused,
                        Badge::KeepAwake,
                    ] {
                        let pixels = render_mock_pixels(enabled, badge, size, palette).unwrap();
                        assert_eq!(pixels.len(), (size * size) as usize);
                        assert!(pixels.contains(&[0; 4]));
                        if palette.is_high_contrast() {
                            assert!(pixels.contains(&[
                                palette.line[2],
                                palette.line[1],
                                palette.line[0],
                                255
                            ]));
                        } else {
                            assert!(pixels.contains(&[
                                MOCK_FILL[2],
                                MOCK_FILL[1],
                                MOCK_FILL[0],
                                255
                            ]));
                            assert!(pixels.contains(&[
                                MOCK_BOLT[2],
                                MOCK_BOLT[1],
                                MOCK_BOLT[0],
                                255
                            ]));
                        }
                        assert!(Icon::new(size as i32, &pixels).is_ok());
                    }
                }
            }
        }
    }
}
