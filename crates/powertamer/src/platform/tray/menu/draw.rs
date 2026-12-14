use super::super::image::{Mask, coffee_mask};
use super::super::{high_contrast, last_failure, registry};
use super::model::{Icon, Item};
use crate::tray::Failure;
use crate::tray::render::Rgb;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_BORDER_COLOR, DWMWA_CLOAK,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_MENU, COLOR_MENUTEXT,
    COLOR_WINDOWTEXT, CreateFontIndirectW, CreateSolidBrush, DT_CALCRECT, DT_CENTER,
    DT_END_ELLIPSIS, DT_HIDEPREFIX, DT_NOCLIP, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    DeleteObject, DrawTextW, EndPaint, FillRect, GetDC, GetSysColor, GetTextFaceW, HDC, HFONT,
    LOGFONTW, PAINTSTRUCT, ReleaseDC, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::Registry::RRF_RT_REG_DWORD;
use windows_sys::Win32::UI::Controls::{
    BPBF_TOPDOWNDIB, BeginBufferedPaint, BufferedPaintInit, BufferedPaintUnInit, EndBufferedPaint,
    GetBufferedPaintBits, MARGINS,
};
use windows_sys::Win32::UI::HiDpi::SystemParametersInfoForDpi;
use windows_sys::Win32::UI::WindowsAndMessaging::{NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS};
use windows_sys::w;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Colors {
    surface: Rgb,
    text: Rgb,
    /// Status rows: informative, but not commands.
    secondary: Rgb,
    disabled: Rgb,
    highlight: Rgb,
    highlight_text: Rgb,
    divider: Rgb,
    /// The 1 px outline DWM draws around the popup.
    stroke: Rgb,
}

impl Colors {
    fn select(light: bool, system: Self, high_contrast: bool) -> Self {
        if high_contrast {
            return system;
        }
        // Classic menu colors predate the Windows 11 menus and have no dark equivalents.
        // Both themes use WinUI's menu flyout roles: the AcrylicInAppFillColorDefault
        // fallback surface, SubtleFillColorSecondary hover, TextFillColorSecondary for
        // status rows, TextFillColorDisabled for unavailable commands and
        // DividerStrokeColorDefault, each as a share of the text color over the surface.
        let (surface, text) = if light {
            ([0xf9; 3], system.text)
        } else {
            ([0x2c; 3], [0xff; 3])
        };
        let blend = |weight: u16| {
            std::array::from_fn(|i| {
                ((u16::from(surface[i]) * (100 - weight) + u16::from(text[i]) * weight + 50) / 100)
                    as u8
            })
        };
        let highlight = if light { blend(4) } else { blend(6) };
        // SurfaceStrokeColorFlyout, the presenter's border brush, is black at alpha 0x0F
        // in light and 0x33 in dark. DWM takes an opaque color, so it is laid over the
        // fallback surface.
        let alpha = if light { 0x0f } else { 0x33 };
        let stroke = surface.map(|c| ((u16::from(c) * (255 - alpha) + 127) / 255) as u8);
        Self {
            surface,
            text,
            secondary: if light { blend(62) } else { blend(77) },
            disabled: if light { system.disabled } else { blend(36) },
            highlight,
            highlight_text: text,
            divider: if light { blend(6) } else { blend(8) },
            stroke,
        }
    }
}

/// Opacity of the WinUI in-app acrylic tint over the transient backdrop.
/// Without it the raw backdrop reads lighter than Windows 11 menus.
fn tint_alpha(light: bool) -> u8 {
    if light { 0xd9 } else { 0xf6 }
}

/// DWM composes the extended frame from premultiplied BGRA pixels.
fn premultiply(channel: u8, alpha: u8) -> u8 {
    ((u16::from(channel) * u16::from(alpha) + 127) / 255) as u8
}

pub(super) struct Appearance {
    colors: Colors,
    /// The tint opacity when the acrylic backdrop is active.
    acrylic: Option<u8>,
}

impl Appearance {
    pub(super) fn read(hwnd: HWND) -> Self {
        let theme = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let enabled = |value| {
            registry::<4>(theme, value, RRF_RT_REG_DWORD)
                .is_none_or(|bytes| u32::from_le_bytes(bytes) != 0)
        };
        let light = enabled(w!("AppsUseLightTheme"));
        let high_contrast = high_contrast();
        // SAFETY: These are documented system color indices.
        let system_color = |index| {
            let [r, g, b, _] = unsafe { GetSysColor(index) }.to_le_bytes();
            [r, g, b]
        };
        let system = Colors {
            surface: system_color(COLOR_MENU),
            text: system_color(COLOR_MENUTEXT),
            secondary: system_color(COLOR_GRAYTEXT),
            disabled: system_color(COLOR_GRAYTEXT),
            highlight: system_color(COLOR_HIGHLIGHT),
            highlight_text: system_color(COLOR_HIGHLIGHTTEXT),
            divider: system_color(COLOR_GRAYTEXT),
            // WinUI's high contrast border is SystemColorWindowTextColor. DWM draws 1 px,
            // not WinUI's 2 px.
            stroke: system_color(COLOR_WINDOWTEXT),
        };
        let colors = Colors::select(light, system, high_contrast);
        let acrylic = configure_frame(
            hwnd,
            light,
            !high_contrast && enabled(w!("EnableTransparency")),
        )
        .then(|| tint_alpha(light));
        set_border(hwnd, colors.stroke);
        Self { colors, acrylic }
    }
}

/// Hides or reveals the popup in composition only. A cloaked window is still visible
/// to USER, so it receives WM_PAINT.
pub(super) fn cloak(hwnd: HWND, cloaked: bool) -> Result<(), Failure> {
    let value = i32::from(cloaked);
    // SAFETY: hwnd is the live popup and DWMWA_CLOAK takes a 32-bit BOOL.
    let hr = unsafe {
        DwmSetWindowAttribute(hwnd, DWMWA_CLOAK as u32, (&value as *const i32).cast(), 4)
    };
    if hr < 0 {
        Err(Failure {
            stage: if cloaked {
                "custom_menu_cloak"
            } else {
                "custom_menu_uncloak"
            },
            error_code: hr as u32,
        })
    } else {
        Ok(())
    }
}

/// Replaces DWM's default gray window outline with the menu flyout stroke, as in
/// WinUI's `MenuFlyoutPresenterBorderBrush`. `DWMWA_BORDER_COLOR` takes a COLORREF and
/// needs Windows 11; older systems keep the default outline.
fn set_border(hwnd: HWND, [r, g, b]: Rgb) -> bool {
    let color: COLORREF = u32::from_le_bytes([r, g, b, 0]);
    // SAFETY: hwnd is the live popup and DWMWA_BORDER_COLOR takes a 32-bit COLORREF.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            (&color as *const COLORREF).cast(),
            size_of::<COLORREF>() as u32,
        ) >= 0
    }
}

fn configure_frame(hwnd: HWND, light: bool, transparency: bool) -> bool {
    let set = |attribute, value: i32| {
        // SAFETY: hwnd is the live popup, with a 32-bit value for each of these attributes.
        unsafe {
            DwmSetWindowAttribute(hwnd, attribute as u32, (&value as *const i32).cast(), 4) >= 0
        }
    };
    set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
    // A dark app preference enables dark chrome. The composition attributes are optional.
    let themed = set(DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(!light));
    if transparency && themed && set(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW) {
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        // SAFETY: Negative margins extend the composition surface through the client area.
        if unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) } >= 0 {
            return true;
        }
        set(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE);
    }
    false
}

/// WinUI MenuFlyout metrics, in effective pixels, from the pinned
/// `MenuFlyout_themeresources.xaml`: presenter padding `0,2,0,2`, item margin `4,2,4,2`,
/// narrow item padding `11,4,11,5`, check placeholder `28`, 12 px check glyph,
/// 1 px separator with `1` padding, and `ControlCornerRadius` on the hover fill.
mod metric {
    pub(super) const PRESENTER_PADDING_Y: i32 = 2;
    pub(super) const ITEM_MARGIN_X: i32 = 4;
    pub(super) const ITEM_MARGIN_Y: i32 = 2;
    pub(super) const ITEM_PADDING_LEFT: i32 = 11;
    pub(super) const ITEM_PADDING_TOP: i32 = 4;
    pub(super) const ITEM_PADDING_RIGHT: i32 = 11;
    pub(super) const ITEM_PADDING_BOTTOM: i32 = 5;
    pub(super) const CHECK_PLACEHOLDER: i32 = 28;
    pub(super) const CHECK_GLYPH: i32 = 12;
    /// MenuFlyoutItem's IconRoot is 16 x 16; with a check column, the icon moves one
    /// placeholder right (`MenuFlyoutItemDoublePlaceholderThemeThickness`, 56).
    pub(super) const ICON_GLYPH: i32 = 16;
    pub(super) const SEPARATOR: i32 = 1;
    pub(super) const SEPARATOR_PADDING_Y: i32 = 1;
    pub(super) const CORNER_RADIUS: i32 = 4;
    /// `ControlContentThemeFontSize` (14) over the classic menu font size (12):
    /// keeps the user's text-size setting while matching WinUI's body size.
    pub(super) const FONT_SCALE: (i32, i32) = (7, 6);
    /// Body line height for 14 px text.
    pub(super) const LINE_HEIGHT: i32 = 20;
}

/// Preferred faces, matching WinUI's `ContentControlThemeFontFamily` and
/// `SymbolThemeFontFamily`. Each falls back when the face is not installed.
const TEXT_FACE: &str = "Segoe UI Variable Text";
const SYMBOL_FACES: [&str; 2] = ["Segoe Fluent Icons", "Segoe MDL2 Assets"];
/// `ToggleMenuFlyoutItem`'s CheckGlyph (`&#xE73E;`).
const CHECK_GLYPH: u16 = 0xE73E;

fn symbol_font(
    hwnd: HWND,
    mut font: LOGFONTW,
    size: i32,
    wanted: bool,
) -> Result<Option<Font>, Failure> {
    if !wanted {
        return Ok(None);
    }
    font.lfHeight = -size;
    font.lfWeight = 400;
    font.lfItalic = 0;
    create_font(hwnd, font, &SYMBOL_FACES)
}

pub(super) fn scale(epx: i32, dpi: u32) -> i32 {
    (epx * dpi as i32 + 48) / 96
}

pub(super) struct Layout {
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) rows: Vec<RECT>,
    dividers: Vec<RECT>,
    margin_y: i32,
    text_left: i32,
    text_right: i32,
    check_left: i32,
    check_size: i32,
    icon_left: i32,
    icon_size: i32,
    radius: i32,
    labels: Vec<Vec<u16>>,
    font: Font,
    symbols: Option<Font>,
    icons: Option<Font>,
    coffee: Option<Mask>,
}

impl Layout {
    pub(super) fn measure(
        hwnd: HWND,
        dpi: u32,
        work: RECT,
        items: &[Item],
    ) -> Result<Self, Failure> {
        let metrics = &mut NONCLIENTMETRICSW {
            cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        // SAFETY: The output struct and its size match SPI_GETNONCLIENTMETRICS.
        if unsafe {
            SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS,
                metrics.cbSize,
                (metrics as *mut NONCLIENTMETRICSW).cast(),
                0,
                dpi,
            )
        } == 0
        {
            return Err(last_failure("custom_menu_metrics"));
        }
        let px = |epx| scale(epx, dpi);
        let mut text_font = metrics.lfMenuFont;
        let (num, den) = metric::FONT_SCALE;
        text_font.lfHeight =
            (text_font.lfHeight * num + text_font.lfHeight.signum() * den / 2) / den;
        let font = match create_font(hwnd, text_font, &[TEXT_FACE])? {
            Some(font) => font,
            None => create_font(hwnd, text_font, &[])?
                .ok_or_else(|| last_failure("custom_menu_font"))?,
        };
        let has_checks = items.iter().any(|item| item.checked.is_some());
        let symbols = symbol_font(
            hwnd,
            metrics.lfMenuFont,
            px(metric::CHECK_GLYPH),
            has_checks,
        )?;
        // Without a symbol font or mask, rows keep their text and the icon column closes.
        let icons = symbol_font(
            hwnd,
            metrics.lfMenuFont,
            px(metric::ICON_GLYPH),
            items
                .iter()
                .any(|item| matches!(item.icon, Some(Icon::Glyph(_)))),
        )?;
        // A mask that fails to decode leaves its row without an icon.
        let coffee = items
            .iter()
            .any(|item| item.icon == Some(Icon::Coffee))
            .then(|| coffee_mask(px(metric::ICON_GLYPH)).ok())
            .flatten();
        let labels: Vec<Vec<_>> = items
            .iter()
            .map(|item| item.label.encode_utf16().collect())
            .collect();
        let label_size = measure_labels(hwnd, &font, &labels)?;
        let margin_x = px(metric::ITEM_MARGIN_X);
        let margin_y = px(metric::ITEM_MARGIN_Y);
        let check_left = margin_x + px(metric::ITEM_PADDING_LEFT);
        let placeholder = |present: bool| {
            if present {
                px(metric::CHECK_PLACEHOLDER)
            } else {
                0
            }
        };
        let icon_left = check_left + placeholder(has_checks);
        let text_left = icon_left + placeholder(icons.is_some() || coffee.is_some());
        let text_right = px(metric::ITEM_PADDING_RIGHT) + margin_x;
        let row_height = px(metric::ITEM_PADDING_TOP)
            + label_size.y.max(px(metric::LINE_HEIGHT))
            + px(metric::ITEM_PADDING_BOTTOM);
        let width = (text_left + label_size.x + text_right).min(work.right - work.left);
        let separator = px(metric::SEPARATOR).max(1);
        let separator_padding = px(metric::SEPARATOR_PADDING_Y);
        let mut y = px(metric::PRESENTER_PADDING_Y);
        let mut rows = Vec::with_capacity(items.len());
        let mut dividers = Vec::new();
        for (index, item) in items.iter().enumerate() {
            // The mock's simulation controls form their own group after the product commands.
            #[cfg(powertamer_mock)]
            let starts_simulation = item.action == Some(crate::tray::MenuAction::MockTogglePause);
            #[cfg(not(powertamer_mock))]
            let starts_simulation = false;
            if index > 0
                && (starts_simulation
                    || item.action == Some(crate::tray::MenuAction::Quit)
                    || (item.action.is_some() && items[index - 1].action.is_none()))
            {
                dividers.push(RECT {
                    left: 0,
                    top: y + separator_padding,
                    right: width,
                    bottom: y + separator_padding + separator,
                });
                y += 2 * separator_padding + separator;
            }
            y += margin_y;
            rows.push(RECT {
                left: margin_x,
                top: y,
                right: width - margin_x,
                bottom: y + row_height,
            });
            y += row_height + margin_y;
        }
        let height = y + px(metric::PRESENTER_PADDING_Y);
        if width <= text_left + text_right || height > work.bottom - work.top {
            // The classic menu can scroll on work areas too short for the full list.
            return Err(Failure {
                stage: "custom_menu_work_area",
                error_code: 0,
            });
        }
        Ok(Self {
            width,
            height,
            rows,
            dividers,
            margin_y,
            text_left,
            text_right,
            check_left,
            check_size: px(metric::CHECK_GLYPH),
            icon_left,
            icon_size: px(metric::ICON_GLYPH),
            radius: px(metric::CORNER_RADIUS),
            labels,
            font,
            symbols,
            icons,
            coffee,
        })
    }

    /// Rows own their margins too, so the pointer never falls between two rows.
    pub(super) fn hit(&self, point: POINT) -> Option<usize> {
        (point.x >= 0 && point.x < self.width).then_some(())?;
        self.rows.iter().position(|row| {
            point.y >= row.top - self.margin_y && point.y < row.bottom + self.margin_y
        })
    }
}

/// Creates the font with the first installed face of `faces`, or with the face already
/// in `font` when `faces` is empty. Returns `None` when no listed face is installed.
fn create_font(hwnd: HWND, mut font: LOGFONTW, faces: &[&str]) -> Result<Option<Font>, Failure> {
    let wanted: Vec<Vec<u16>> = if faces.is_empty() {
        vec![
            font.lfFaceName
                .iter()
                .copied()
                .take_while(|&unit| unit != 0)
                .collect(),
        ]
    } else {
        faces
            .iter()
            .map(|face| face.encode_utf16().collect())
            .collect()
    };
    for face in wanted {
        if face.len() >= font.lfFaceName.len() {
            continue;
        }
        font.lfFaceName = [0; 32];
        font.lfFaceName[..face.len()].copy_from_slice(&face);
        // SAFETY: font is a complete LOGFONTW with a NUL-terminated face name.
        let created = Font(unsafe { CreateFontIndirectW(&font) });
        if created.0.is_null() {
            return Err(last_failure("custom_menu_font"));
        }
        // GDI silently substitutes a missing face, so compare the face it selected.
        if faces.is_empty() || selected_face(hwnd, &created)? == face {
            return Ok(Some(created));
        }
    }
    Ok(None)
}

fn selected_face(hwnd: HWND, font: &Font) -> Result<Vec<u16>, Failure> {
    // SAFETY: The DC and font are live for the duration of the query.
    unsafe {
        let dc = GetDC(hwnd);
        if dc.is_null() {
            return Err(last_failure("custom_menu_measure_dc"));
        }
        let previous = SelectObject(dc, font.0);
        let mut face = [0u16; 32];
        let len = if previous.is_null() {
            0
        } else {
            let len = GetTextFaceW(dc, face.len() as i32, face.as_mut_ptr());
            SelectObject(dc, previous);
            len
        };
        ReleaseDC(hwnd, dc);
        Ok(face[..usize::try_from(len).unwrap_or(0).min(face.len())]
            .iter()
            .copied()
            .take_while(|&unit| unit != 0)
            .collect())
    }
}

struct Font(HFONT);

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: The font is no longer selected into any DC owned by this module.
        unsafe { DeleteObject(self.0) };
    }
}

fn measure_labels(hwnd: HWND, font: &Font, labels: &[Vec<u16>]) -> Result<POINT, Failure> {
    // SAFETY: The DC and font are live for the duration of the measurement.
    unsafe {
        let dc = GetDC(hwnd);
        if dc.is_null() {
            return Err(last_failure("custom_menu_measure_dc"));
        }
        let previous = SelectObject(dc, font.0);
        let result = if previous.is_null() {
            Err(last_failure("custom_menu_measure_font"))
        } else {
            let mut size = POINT::default();
            let mut result = Ok(());
            for label in labels {
                let mut rect = RECT::default();
                if DrawTextW(
                    dc,
                    label.as_ptr(),
                    label.len() as i32,
                    &mut rect,
                    DT_SINGLELINE | DT_CALCRECT,
                ) == 0
                {
                    result = Err(last_failure("custom_menu_measure_text"));
                    break;
                }
                size.x = size.x.max(rect.right);
                size.y = size.y.max(rect.bottom);
            }
            SelectObject(dc, previous);
            result.map(|()| size)
        };
        ReleaseDC(hwnd, dc);
        result
    }
}

pub(super) struct PaintBuffer;

impl PaintBuffer {
    pub(super) fn init() -> Result<Self, Failure> {
        // SAFETY: Initialized on the popup thread and paired with UnInit in Drop.
        if unsafe { BufferedPaintInit() } < 0 {
            return Err(last_failure("custom_menu_paint_init"));
        }
        Ok(Self)
    }
}

impl Drop for PaintBuffer {
    fn drop(&mut self) {
        // SAFETY: All paint operations have finished on the initializing thread.
        unsafe { BufferedPaintUnInit() };
    }
}

pub(super) fn paint(
    hwnd: HWND,
    layout: &Layout,
    appearance: &Appearance,
    items: &[Item],
    selected: Option<usize>,
    keyboard_open: bool,
) -> Result<(), Failure> {
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: Only called for WM_PAINT on the window thread, with a matching EndPaint.
    let dc = unsafe { BeginPaint(hwnd, &mut ps) };
    let result = if dc.is_null() {
        Err(last_failure("custom_menu_paint_dc"))
    } else {
        paint_buffer(dc, layout, appearance, items, selected, keyboard_open)
    };
    // SAFETY: Ends this window's paint operation.
    unsafe { EndPaint(hwnd, &ps) };
    result
}

fn paint_buffer(
    target: HDC,
    layout: &Layout,
    appearance: &Appearance,
    items: &[Item],
    selected: Option<usize>,
    keyboard_open: bool,
) -> Result<(), Failure> {
    let rect = RECT {
        right: layout.width,
        bottom: layout.height,
        ..Default::default()
    };
    let mut dc = null_mut();
    // SAFETY: The buffer belongs to the live paint DC and stays live until EndBufferedPaint.
    let buffer = unsafe { BeginBufferedPaint(target, &rect, BPBF_TOPDOWNDIB, null(), &mut dc) };
    if buffer == 0 {
        return Err(last_failure("custom_menu_paint_buffer"));
    }
    let colors = appearance.colors;
    let drawn = fill(dc, &rect, colors.surface)
        && draw_rows(dc, layout, appearance, items, selected, keyboard_open);

    // GDI draws RGB channels. Set alpha explicitly for the extended DWM frame.
    // The surface color on unpainted pixels is the key for the tinted acrylic backdrop.
    let composited = if drawn && let Some(alpha) = appearance.acrylic {
        let mut bits = null_mut();
        let mut stride = 0;
        // SAFETY: These outputs describe the owned top-down 32-bpp buffer.
        if unsafe { GetBufferedPaintBits(buffer, &mut bits, &mut stride) } < 0
            || bits.is_null()
            || stride < layout.width
        {
            false
        } else {
            let [r, g, b] = colors.surface;
            for y in 0..layout.height as usize {
                // SAFETY: Each row contains at least width RGBQUAD pixels.
                let row = unsafe {
                    std::slice::from_raw_parts_mut(
                        bits.add(y * stride as usize),
                        layout.width as usize,
                    )
                };
                for pixel in row {
                    let surface = [pixel.rgbRed, pixel.rgbGreen, pixel.rgbBlue] == [r, g, b];
                    pixel.rgbReserved = if surface { alpha } else { 255 };
                    if surface {
                        pixel.rgbRed = premultiply(r, alpha);
                        pixel.rgbGreen = premultiply(g, alpha);
                        pixel.rgbBlue = premultiply(b, alpha);
                    }
                }
            }
            true
        }
    } else {
        drawn
    };
    // SAFETY: Releases the buffer on both success and failure.
    if unsafe { EndBufferedPaint(buffer, i32::from(composited)) } < 0 || !composited {
        return Err(last_failure("custom_menu_draw"));
    }
    Ok(())
}

fn fill(dc: HDC, rect: &RECT, color: Rgb) -> bool {
    // SAFETY: The brush is owned here and FillRect uses it only for the call.
    unsafe {
        let brush = CreateSolidBrush(colorref(color));
        if brush.is_null() {
            return false;
        }
        let filled = FillRect(dc, rect, brush) != 0;
        DeleteObject(brush);
        filled
    }
}

fn colorref([r, g, b]: Rgb) -> COLORREF {
    u32::from_le_bytes([r, g, b, 0])
}

fn draw_rows(
    dc: HDC,
    layout: &Layout,
    appearance: &Appearance,
    items: &[Item],
    selected: Option<usize>,
    keyboard_open: bool,
) -> bool {
    // SAFETY: dc and the font are both live. EndBufferedPaint releases the DC.
    unsafe {
        let previous = SelectObject(dc, layout.font.0);
        if previous.is_null() {
            return false;
        }
        SetBkMode(dc, TRANSPARENT as i32);
        let colors = appearance.colors;
        let drawn = layout
            .dividers
            .iter()
            .all(|rect| fill(dc, rect, colors.divider))
            && items.iter().enumerate().all(|(index, item)| {
                let row = layout.rows[index];
                let highlighted = selected == Some(index);
                if highlighted && !fill_rounded(dc, &row, layout.radius, colors.highlight) {
                    return false;
                }
                let text = if item.action.is_none() {
                    colors.secondary
                } else if !item.enabled {
                    colors.disabled
                } else if highlighted {
                    colors.highlight_text
                } else {
                    colors.text
                };
                let mut label_rect = RECT {
                    left: layout.text_left,
                    right: layout.width - layout.text_right,
                    ..row
                };
                SetTextColor(dc, colorref(text));
                let flags = DT_SINGLELINE
                    | DT_VCENTER
                    | DT_END_ELLIPSIS
                    | if keyboard_open { 0 } else { DT_HIDEPREFIX };
                let label = &layout.labels[index];
                if DrawTextW(
                    dc,
                    label.as_ptr(),
                    label.len() as i32,
                    &mut label_rect,
                    flags,
                ) == 0
                {
                    return false;
                }
                let cell = RECT {
                    left: layout.icon_left,
                    right: layout.icon_left + layout.icon_size,
                    ..row
                };
                let icon_drawn = match (item.icon, &layout.icons, &layout.coffee) {
                    (Some(Icon::Glyph(glyph)), Some(icons), _) => {
                        draw_glyph(dc, icons, glyph, cell)
                    }
                    (Some(Icon::Coffee), _, Some(mask)) => draw_mask(dc, mask, cell, text),
                    _ => true,
                };
                if !icon_drawn {
                    return false;
                }
                if item.checked == Some(true) {
                    return draw_check(dc, &row, layout);
                }
                true
            });
        SelectObject(dc, previous);
        drawn
    }
}

fn fill_rounded(dc: HDC, rect: &RECT, radius: i32, color: Rgb) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{GetStockObject, NULL_PEN, RoundRect};
    // SAFETY: The brush is owned here and deselected before deletion; the pen is stock.
    unsafe {
        let brush = CreateSolidBrush(colorref(color));
        if brush.is_null() {
            return false;
        }
        let old_brush = SelectObject(dc, brush);
        let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
        // With a null pen, RoundRect fills up to but excluding the right and bottom edges.
        let drawn = !old_brush.is_null()
            && !old_pen.is_null()
            && RoundRect(
                dc,
                rect.left,
                rect.top,
                rect.right + 1,
                rect.bottom + 1,
                2 * radius,
                2 * radius,
            ) != 0;
        if !old_pen.is_null() {
            SelectObject(dc, old_pen);
        }
        if !old_brush.is_null() {
            SelectObject(dc, old_brush);
        }
        DeleteObject(brush);
        drawn
    }
}

/// Draws the check in the row's text color, as WinUI's ToggleMenuFlyoutItem does.
/// The text color is already selected into the DC.
fn draw_check(dc: HDC, row: &RECT, layout: &Layout) -> bool {
    let cell = RECT {
        left: layout.check_left,
        right: layout.check_left + layout.check_size,
        ..*row
    };
    match &layout.symbols {
        Some(symbols) => draw_glyph(dc, symbols, CHECK_GLYPH, cell),
        None => draw_check_lines(dc, &cell, layout.check_size),
    }
}

/// Draws an alpha mask centered in `cell`, tinted with `color`.
fn draw_mask(dc: HDC, mask: &Mask, cell: RECT, color: Rgb) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, AlphaBlend, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
        CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    };
    let size = mask.size;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let [r, g, b] = color;
    // SAFETY: The DIB, its bits and the memory DC are owned here and released before return.
    unsafe {
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() || bits.is_null() {
            return false;
        }
        // AlphaBlend takes premultiplied BGRA.
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), mask.alpha.len());
        for (pixel, &alpha) in pixels.iter_mut().zip(&mask.alpha) {
            *pixel = [
                premultiply(b, alpha),
                premultiply(g, alpha),
                premultiply(r, alpha),
                alpha,
            ];
        }
        let source = CreateCompatibleDC(dc);
        let previous = if source.is_null() {
            null_mut()
        } else {
            SelectObject(source, bitmap)
        };
        let drawn = !previous.is_null()
            && AlphaBlend(
                dc,
                cell.left + (cell.right - cell.left - size) / 2,
                cell.top + (cell.bottom - cell.top - size) / 2,
                size,
                size,
                source,
                0,
                0,
                size,
                size,
                BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                },
            ) != 0;
        if !previous.is_null() {
            SelectObject(source, previous);
        }
        if !source.is_null() {
            DeleteDC(source);
        }
        DeleteObject(bitmap);
        drawn
    }
}

/// Draws one symbol glyph centered in `cell`, in the DC's current text color.
fn draw_glyph(dc: HDC, font: &Font, glyph: u16, mut cell: RECT) -> bool {
    // SAFETY: dc and the symbol font are live; the previous font is restored afterwards.
    unsafe {
        let previous = SelectObject(dc, font.0);
        if previous.is_null() {
            return false;
        }
        let drawn = DrawTextW(
            dc,
            &glyph,
            1,
            &mut cell,
            DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOCLIP | DT_NOPREFIX,
        ) != 0;
        SelectObject(dc, previous);
        drawn
    }
}

/// Fallback when no symbol font is installed.
fn draw_check_lines(dc: HDC, cell: &RECT, size: i32) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{CreatePen, GetTextColor, LineTo, MoveToEx, PS_SOLID};
    let x = cell.left;
    let y = (cell.top + cell.bottom) / 2;
    // SAFETY: The pen is deselected before deletion.
    unsafe {
        let pen = CreatePen(PS_SOLID, (size / 8).max(1), GetTextColor(dc));
        if pen.is_null() {
            return false;
        }
        let old = SelectObject(dc, pen);
        let drawn = !old.is_null()
            && MoveToEx(dc, x, y, null_mut()) != 0
            && LineTo(dc, x + size / 3, y + size / 3) != 0
            && LineTo(dc, x + size, y - size / 3) != 0;
        if !old.is_null() {
            SelectObject(dc, old);
        }
        DeleteObject(pen);
        drawn
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_contrast_uses_system_colors_and_ignores_theme() {
        let system = Colors {
            surface: [11; 3],
            text: [22; 3],
            secondary: [22; 3],
            disabled: [33; 3],
            highlight: [44; 3],
            highlight_text: [55; 3],
            divider: [33; 3],
            stroke: [33; 3],
        };
        for light in [false, true] {
            assert_eq!(Colors::select(light, system, true), system);
        }
    }

    #[test]
    fn app_theme_selects_winui_menu_surface() {
        let system = Colors {
            surface: [245; 3],
            text: [10; 3],
            secondary: [10; 3],
            disabled: [106; 3],
            highlight: [80; 3],
            highlight_text: [255; 3],
            divider: [106; 3],
            stroke: [106; 3],
        };
        let dark = Colors::select(false, system, false);
        let light = Colors::select(true, system, false);
        assert_eq!(dark.surface, [0x2c; 3]);
        assert_eq!(light.surface, [0xf9; 3]);
    }

    #[test]
    fn dark_roles_follow_winui_menu_flyout_shares() {
        let system = Colors {
            surface: [240; 3],
            text: [0; 3],
            secondary: [0; 3],
            disabled: [109; 3],
            highlight: [0, 120, 215],
            highlight_text: [255; 3],
            divider: [109; 3],
            stroke: [109; 3],
        };
        let dark = Colors::select(false, system, false);
        // White at 6 %, 36 % and 8 % over #2C2C2C.
        assert_eq!(dark.highlight, [0x39; 3]);
        assert_eq!(dark.disabled, [0x78; 3]);
        assert_eq!(dark.secondary, [0xce; 3]);
        assert_eq!(dark.divider, [0x3d; 3]);
        assert_eq!(dark.text, [0xff; 3]);
        // SurfaceStrokeColorFlyout: black at 0x33 over #2C2C2C, and at 0x0F over #F9F9F9.
        assert_eq!(dark.stroke, [0x23; 3]);
        assert_eq!(Colors::select(true, system, false).stroke, [0xea; 3]);
    }

    #[test]
    fn winui_metrics_scale_with_dpi() {
        assert_eq!(scale(metric::ITEM_PADDING_LEFT, 96), 11);
        assert_eq!(scale(metric::ITEM_PADDING_LEFT, 144), 17);
        assert_eq!(scale(metric::ITEM_MARGIN_Y, 120), 3);
        assert_eq!(scale(metric::LINE_HEIGHT, 192), 40);
    }

    #[test]
    fn coffee_masks_decode_at_each_scale_and_pick_the_closest_size() {
        for (wanted, expected) in [(16, 16), (18, 16), (20, 20), (24, 24), (28, 28), (40, 32)] {
            let mask = coffee_mask(wanted).unwrap();
            assert_eq!(mask.size, expected);
            assert_eq!(mask.alpha.len(), (expected * expected) as usize);
            assert!(mask.alpha.contains(&255));
            assert!(mask.alpha.contains(&0));
        }
    }

    #[test]
    fn acrylic_tint_is_nearly_opaque_and_premultiplied() {
        assert_eq!(tint_alpha(false), 0xf6);
        assert_eq!(premultiply(0x2c, tint_alpha(false)), 0x2a);
        assert_eq!(premultiply(0xff, 0xff), 0xff);
        assert_eq!(premultiply(0xff, 0), 0);
    }
}
