use super::super::{accent_shade, high_contrast, last_failure, registry};
use super::model::Item;
use crate::tray::Failure;
use crate::tray::render::{Rgb, contrast};
use std::mem::size_of;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUNDSMALL, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_MENU, COLOR_MENUTEXT,
    CreateFontIndirectW, CreateSolidBrush, DT_CALCRECT, DT_END_ELLIPSIS, DT_HIDEPREFIX,
    DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FillRect, GetDC, GetSysColor,
    HDC, HFONT, PAINTSTRUCT, ReleaseDC, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::Registry::RRF_RT_REG_DWORD;
use windows_sys::Win32::UI::Controls::{
    BPBF_TOPDOWNDIB, BeginBufferedPaint, BufferedPaintInit, BufferedPaintUnInit, EndBufferedPaint,
    GetBufferedPaintBits, MARGINS,
};
use windows_sys::Win32::UI::HiDpi::{GetSystemMetricsForDpi, SystemParametersInfoForDpi};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    NONCLIENTMETRICSW, SM_CXEDGE, SM_CXMENUCHECK, SM_CYEDGE, SM_CYMENU, SM_CYMENUCHECK,
    SPI_GETNONCLIENTMETRICS,
};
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
    accent: Rgb,
    divider: Rgb,
}

impl Colors {
    fn select(light: bool, system: Self, high_contrast: bool, accent: Option<Rgb>) -> Self {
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
        Self {
            surface,
            text,
            secondary: if light { blend(62) } else { blend(77) },
            disabled: if light { system.disabled } else { blend(36) },
            highlight,
            highlight_text: text,
            accent: accent
                .filter(|&rgb| contrast(rgb, highlight) >= 3.0)
                .unwrap_or(text),
            divider: if light { blend(6) } else { blend(8) },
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
    high_contrast: bool,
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
        let accent = if high_contrast {
            None
        } else {
            accent_shade(light)
        };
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
            accent: system_color(COLOR_HIGHLIGHTTEXT),
            divider: system_color(COLOR_GRAYTEXT),
        };
        let colors = Colors::select(light, system, high_contrast, accent);
        let acrylic = configure_frame(
            hwnd,
            light,
            !high_contrast && enabled(w!("EnableTransparency")),
        )
        .then(|| tint_alpha(light));
        Self {
            colors,
            acrylic,
            high_contrast,
        }
    }
}

fn configure_frame(hwnd: HWND, light: bool, transparency: bool) -> bool {
    let set = |attribute, value: i32| {
        // SAFETY: hwnd is the live popup, with a 32-bit value for each of these attributes.
        unsafe {
            DwmSetWindowAttribute(hwnd, attribute as u32, (&value as *const i32).cast(), 4) >= 0
        }
    };
    set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUNDSMALL);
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

pub(super) struct Layout {
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) rows: Vec<RECT>,
    dividers: Vec<RECT>,
    padding: i32,
    check: POINT,
    labels: Vec<Vec<u16>>,
    font: Font,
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
        // SAFETY: lfMenuFont is populated by Windows.
        let font = Font(unsafe { CreateFontIndirectW(&metrics.lfMenuFont) });
        if font.0.is_null() {
            return Err(last_failure("custom_menu_font"));
        }
        let labels: Vec<Vec<_>> = items
            .iter()
            .map(|item| item.label.encode_utf16().collect())
            .collect();
        let label_size = measure_labels(hwnd, &font, &labels)?;
        // SAFETY: These metrics are expressed in pixels for the window's DPI.
        let metric = |index| unsafe { GetSystemMetricsForDpi(index, dpi) }.max(1);
        let padding = metric(SM_CXEDGE) * 2;
        let inset_y = metric(SM_CYEDGE);
        let check = POINT {
            x: metric(SM_CXMENUCHECK),
            y: metric(SM_CYMENUCHECK),
        };
        let row_height = metric(SM_CYMENU).max(label_size.y.max(check.y) + 2 * inset_y);
        let width = (label_size.x + check.x + 5 * padding).min(work.right - work.left);
        let mut y = inset_y;
        let mut rows = Vec::with_capacity(items.len());
        let mut dividers = Vec::new();
        for (index, item) in items.iter().enumerate() {
            if index > 0
                && (item.action == Some(crate::tray::MenuAction::Quit)
                    || (item.action.is_some() && items[index - 1].action.is_none()))
            {
                dividers.push(RECT {
                    left: 2 * padding,
                    top: y + inset_y,
                    right: width - 2 * padding,
                    bottom: y + 2 * inset_y,
                });
                y += 3 * inset_y;
            }
            rows.push(RECT {
                left: padding,
                top: y,
                right: width - padding,
                bottom: y + row_height,
            });
            y += row_height;
        }
        let height = y + inset_y;
        if width <= check.x + 5 * padding || height > work.bottom - work.top {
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
            padding,
            check,
            labels,
            font,
        })
    }

    pub(super) fn hit(&self, point: POINT) -> Option<usize> {
        self.rows.iter().position(|row| {
            point.x >= row.left && point.x < row.right && point.y >= row.top && point.y < row.bottom
        })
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
                if highlighted {
                    let stripe = RECT {
                        right: row.left + (layout.padding / 2).max(1),
                        ..row
                    };
                    if !fill(dc, &row, colors.highlight)
                        || (!appearance.high_contrast && !fill(dc, &stripe, colors.accent))
                    {
                        return false;
                    }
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
                    left: row.left + 2 * layout.padding + layout.check.x,
                    right: row.right - layout.padding,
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
                if item.checked == Some(true) {
                    let mark = if appearance.high_contrast || !item.enabled {
                        text
                    } else {
                        colors.accent
                    };
                    return draw_check(dc, &row, layout, mark);
                }
                true
            });
        SelectObject(dc, previous);
        drawn
    }
}

fn draw_check(dc: HDC, row: &RECT, layout: &Layout, color: Rgb) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{CreatePen, LineTo, MoveToEx, PS_SOLID};
    let x = row.left + layout.padding;
    let y = (row.top + row.bottom) / 2;
    let size = layout.check.x.min(layout.check.y);
    // The points define the check's shape within Windows' menu-check metric.
    // SAFETY: The pen is deselected before deletion.
    unsafe {
        let pen = CreatePen(
            PS_SOLID,
            layout.padding.div_euclid(2).max(1),
            colorref(color),
        );
        if pen.is_null() {
            return false;
        }
        let old = SelectObject(dc, pen);
        let drawn = !old.is_null()
            && MoveToEx(dc, x + size / 4, y, null_mut()) != 0
            && LineTo(dc, x + size / 2, y + size / 4) != 0
            && LineTo(dc, x + size, y - size / 4) != 0;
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
    fn high_contrast_uses_system_colors_and_ignores_theme_and_accent() {
        let system = Colors {
            surface: [11; 3],
            text: [22; 3],
            secondary: [22; 3],
            disabled: [33; 3],
            highlight: [44; 3],
            highlight_text: [55; 3],
            accent: [55; 3],
            divider: [33; 3],
        };
        for light in [false, true] {
            assert_eq!(Colors::select(light, system, true, Some([66; 3])), system);
        }
    }

    #[test]
    fn app_theme_selects_surface_and_checks_accent_contrast() {
        let system = Colors {
            surface: [245; 3],
            text: [10; 3],
            secondary: [10; 3],
            disabled: [106; 3],
            highlight: [80; 3],
            highlight_text: [255; 3],
            accent: [255; 3],
            divider: [106; 3],
        };
        let dark = Colors::select(false, system, false, Some([240; 3]));
        let light = Colors::select(true, system, false, Some([240; 3]));
        assert_eq!(dark.surface, [0x2c; 3]);
        assert_eq!(dark.accent, [240; 3]);
        assert_eq!(light.surface, [0xf9; 3]);
        assert_eq!(light.accent, system.text);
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
            accent: [255; 3],
            divider: [109; 3],
        };
        let dark = Colors::select(false, system, false, None);
        // White at 6 %, 36 % and 8 % over #2C2C2C.
        assert_eq!(dark.highlight, [0x39; 3]);
        assert_eq!(dark.disabled, [0x78; 3]);
        assert_eq!(dark.secondary, [0xce; 3]);
        assert_eq!(dark.divider, [0x3d; 3]);
        assert_eq!(dark.text, [0xff; 3]);
    }

    #[test]
    fn acrylic_tint_is_nearly_opaque_and_premultiplied() {
        assert_eq!(tint_alpha(false), 0xf6);
        assert_eq!(premultiply(0x2c, tint_alpha(false)), 0x2a);
        assert_eq!(premultiply(0xff, 0xff), 0xff);
        assert_eq!(premultiply(0xff, 0), 0);
    }
}
