//! The Win32 notification icon and context menu.

mod image;
mod menu;

use menu::model::{Item, MenuNotices};

use crate::log::{FieldValue, Logger};
use crate::platform::messages::WM_TRAY_CALLBACK;
use crate::tray::render::{Palette, Rgb, icon_size};
use crate::tray::{AutostartItem, Failure, MenuAction, Shell, TrayState, tray_utf16};
use std::cell::Cell;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{
    GetLastError, HWND, LPARAM, POINT, RECT, SetLastError, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{COLOR_WINDOWTEXT, GetSysColor};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RegGetValueW,
};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_APPS, VK_F10, VK_SHIFT};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_STATE, NIF_TIP, NIIF_ERROR, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NIM_SETFOCUS, NIM_SETVERSION, NIN_BALLOONHIDE, NIN_BALLOONTIMEOUT,
    NIN_BALLOONUSERCLICK, NIN_SELECT, NIS_HIDDEN, NOTIFY_ICON_MESSAGE, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect, Shell_NotifyIconW,
    ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, EndMenu, FindWindowW, GetCursorPos, HMENU,
    MF_CHECKED, MF_GRAYED, MF_STRING, PostMessageW, SPI_GETHIGHCONTRAST, SW_SHOWNORMAL,
    SetForegroundWindow, SystemParametersInfoW, TPM_BOTTOMALIGN, TPM_CENTERALIGN, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenu, WM_CONTEXTMENU, WM_NULL,
};
use windows_sys::w;

const ICON_ID: u16 = 1;
#[cfg(powertamer_mock)]
const MOCK_ICON_ID: u16 = 2;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

/// # Safety
/// The lParam must be null or point to the terminated UTF-16 string from WM_SETTINGCHANGE.
pub(crate) unsafe fn is_immersive_color_set(lparam: LPARAM) -> bool {
    if lparam == 0 {
        return false;
    }
    let value = lparam as *const u16;
    "ImmersiveColorSet"
        .encode_utf16()
        .chain([0])
        .enumerate()
        .all(|(index, ch)| {
            // SAFETY: Compare only through the terminator or first mismatch.
            unsafe { *value.add(index) == ch }
        })
}

pub fn opens_menu(lparam: LPARAM) -> bool {
    opens_menu_for(lparam, ICON_ID)
}

#[cfg(powertamer_mock)]
pub fn opens_mock_menu(lparam: LPARAM) -> bool {
    opens_menu_for(lparam, MOCK_ICON_ID)
}

fn opens_menu_for(lparam: LPARAM, icon_id: u16) -> bool {
    (lparam >> 16) as u16 == icon_id
        && matches!(u32::from(lparam as u16), WM_CONTEXTMENU | NIN_KEYSELECT)
}

pub fn activates_icon(lparam: LPARAM) -> bool {
    activates_icon_for(lparam, ICON_ID)
}

#[cfg(powertamer_mock)]
pub fn activates_mock_icon(lparam: LPARAM) -> bool {
    activates_icon_for(lparam, MOCK_ICON_ID)
}

fn activates_icon_for(lparam: LPARAM, icon_id: u16) -> bool {
    (lparam >> 16) as u16 == icon_id && u32::from(lparam as u16) == NIN_SELECT
}

pub fn finished_balloon_id(lparam: LPARAM) -> Option<u16> {
    matches!(
        u32::from(lparam as u16),
        NIN_BALLOONHIDE | NIN_BALLOONTIMEOUT | NIN_BALLOONUSERCLICK
    )
    .then_some((lparam >> 16) as u16)
}

fn callback_point(wparam: WPARAM) -> POINT {
    // The v4 callback carries signed screen coordinates in the two words.
    POINT {
        x: i32::from(wparam as i16),
        y: i32::from((wparam >> 16) as i16),
    }
}

/// Windows 11 centers tray menus on the icon and opens them above it. A point on the
/// icon moves to the middle of its top edge, on the taskbar and in its overflow flyout
/// alike; the menu placement then keeps a gap and clamps to the screen edges.
fn anchor_on_icon(anchor: POINT, icon: RECT) -> POINT {
    if (icon.left..icon.right).contains(&anchor.x) && (icon.top..icon.bottom).contains(&anchor.y) {
        POINT {
            x: icon.left + (icon.right - icon.left) / 2,
            y: icon.top,
        }
    } else {
        anchor
    }
}

#[derive(Clone, Copy)]
pub struct MenuRequest {
    pub(super) anchor: POINT,
    pub(super) keyboard: bool,
}

impl MenuRequest {
    pub fn from_callback(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> Self {
        Self::from_callback_for(hwnd, ICON_ID, wparam, lparam)
    }

    #[cfg(powertamer_mock)]
    pub fn from_mock_callback(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> Self {
        Self::from_callback_for(hwnd, MOCK_ICON_ID, wparam, lparam)
    }

    fn from_callback_for(hwnd: HWND, icon_id: u16, wparam: WPARAM, lparam: LPARAM) -> Self {
        let mut anchor = callback_point(wparam);
        let missing_point = anchor.x == -1 && anchor.y == -1;
        // SAFETY: Key state applies to this thread's input queue. Sample it before
        // waiting on the scheduler.
        let key_down = |key| unsafe { GetKeyState(i32::from(key)) < 0 };
        let mut keyboard = u32::from(lparam as u16) == NIN_KEYSELECT
            || missing_point
            || key_down(VK_APPS)
            || (key_down(VK_SHIFT) && key_down(VK_F10));
        if missing_point || !keyboard {
            let id = NOTIFYICONIDENTIFIER {
                cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: hwnd,
                uID: u32::from(icon_id),
                ..Default::default()
            };
            let mut icon = RECT::default();
            // SAFETY: The identifier names this notification icon and icon is an output rect.
            let has_icon = unsafe { Shell_NotifyIconGetRect(&id, &mut icon) } >= 0;
            if missing_point && has_icon {
                anchor = POINT {
                    x: icon.left + (icon.right - icon.left) / 2,
                    y: icon.top + (icon.bottom - icon.top) / 2,
                };
            } else if missing_point {
                // SAFETY: anchor is writable. Keep the shell point if the cursor is unavailable.
                unsafe { GetCursorPos(&mut anchor) };
            } else if has_icon && anchor.x == icon.left && anchor.y == icon.top {
                // The shell can use the icon corner for a keyboard-generated anchor.
                let mut cursor = POINT::default();
                // SAFETY: cursor is writable.
                keyboard = unsafe { GetCursorPos(&mut cursor) } != 0
                    && (cursor.x != anchor.x || cursor.y != anchor.y);
            }
            if has_icon {
                anchor = anchor_on_icon(anchor, icon);
            }
        }
        Self { anchor, keyboard }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tracking {
    Idle,
    Custom,
    Native,
    Cancelled,
}

thread_local! {
    static TRACKING: Cell<Tracking> = const { Cell::new(Tracking::Idle) };
}

struct MenuTracking;

impl MenuTracking {
    fn begin() -> Option<Self> {
        TRACKING.with(|tracking| {
            if tracking.get() != Tracking::Idle {
                return None;
            }
            tracking.set(Tracking::Custom);
            Some(Self)
        })
    }
}

impl Drop for MenuTracking {
    fn drop(&mut self) {
        TRACKING.with(|tracking| tracking.set(Tracking::Idle));
    }
}

fn menu_cancelled() -> bool {
    TRACKING.with(|tracking| tracking.get() == Tracking::Cancelled)
}

pub fn dismiss_menu(cancel_native: bool) {
    TRACKING.with(|tracking| match tracking.get() {
        Tracking::Custom => {
            tracking.set(Tracking::Cancelled);
            menu::dismiss();
        }
        Tracking::Native if cancel_native => {
            tracking.set(Tracking::Cancelled);
            // SAFETY: EndMenu cancels the classic menu on this thread.
            unsafe { EndMenu() };
        }
        _ => {}
    });
}

fn on_custom_failure(
    outcome: menu::Outcome,
    cancelled: bool,
    report: impl FnOnce(Failure),
    fallback: impl FnOnce() -> Result<Option<MenuAction>, Failure>,
) -> Result<Option<MenuAction>, Failure> {
    outcome.result.or_else(|failure| {
        report(failure);
        if cancelled || !outcome.retired {
            Ok(None)
        } else {
            fallback()
        }
    })
}

#[cfg(powertamer_mock)]
#[derive(Clone, Debug, PartialEq, Eq)]
struct MockIdentity {
    tag: String,
    exploratory: bool,
    tier_key: &'static str,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct MenuModel {
    locale: &'static str,
    items: Vec<Item>,
}

pub struct Adapter<'a> {
    hwnd: HWND,
    logger: &'a Logger,
    locale: &'static str,
    icon_id: u16,
    autostart_notice: Option<&'static str>,
    ui_notice: Option<&'static str>,
    #[cfg(powertamer_mock)]
    mock_notice: Option<&'static str>,
    #[cfg(powertamer_mock)]
    mock: Option<MockIdentity>,
}

pub struct RenderedIcon {
    icon: image::Icon,
    tooltip: [u16; 128],
}

impl<'a> Adapter<'a> {
    pub fn new(hwnd: HWND, logger: &'a Logger, locale: &'static str) -> Self {
        Self {
            hwnd,
            logger,
            locale,
            icon_id: ICON_ID,
            autostart_notice: None,
            ui_notice: None,
            #[cfg(powertamer_mock)]
            mock_notice: None,
            #[cfg(powertamer_mock)]
            mock: None,
        }
    }

    #[cfg(powertamer_mock)]
    pub fn new_mock(
        hwnd: HWND,
        logger: &'a Logger,
        locale: &'static str,
        tag: String,
        exploratory: bool,
        tier_key: &'static str,
    ) -> Self {
        Self {
            hwnd,
            logger,
            locale,
            icon_id: MOCK_ICON_ID,
            autostart_notice: None,
            ui_notice: None,
            mock_notice: None,
            mock: Some(MockIdentity {
                tag,
                exploratory,
                tier_key,
            }),
        }
    }

    pub fn with_autostart_notice(mut self, notice: Option<&'static str>) -> Self {
        self.autostart_notice = notice;
        self
    }

    pub fn with_ui_notice(mut self, notice: Option<&'static str>) -> Self {
        self.ui_notice = notice;
        self
    }

    #[cfg(powertamer_mock)]
    pub fn with_mock_notice(mut self, notice: Option<&'static str>) -> Self {
        self.mock_notice = notice;
        self
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: u32::from(self.icon_id),
            ..Default::default()
        }
    }

    fn icon_data(&self, rendered: &RenderedIcon) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: rendered.icon.0,
            szTip: rendered.tooltip,
            ..self.data()
        }
    }

    pub(super) fn menu_model(
        &self,
        state: &TrayState,
        has_logs_path: bool,
        autostart: AutostartItem,
        developer_mode: bool,
    ) -> MenuModel {
        #[cfg(powertamer_mock)]
        let mock_notice = self.mock_notice;
        #[cfg(not(powertamer_mock))]
        let mock_notice = None;
        MenuModel {
            locale: self.locale,
            items: menu::model::items(
                state,
                has_logs_path,
                autostart,
                MenuNotices {
                    autostart: self.autostart_notice,
                    ui: self.ui_notice,
                    mock: mock_notice,
                },
                developer_mode,
                |key, monitor| self.text(key, monitor),
            ),
        }
    }

    #[cfg(powertamer_mock)]
    pub(crate) fn mock_menu_model(
        &self,
        state: &TrayState,
        paused: bool,
        override_away: bool,
        override_drowsy: bool,
        autostart_enabled: bool,
    ) -> MenuModel {
        let tier_key = self
            .mock
            .as_ref()
            .map_or("tray-mock-tier-active", |mock| mock.tier_key);
        MenuModel {
            locale: self.locale,
            items: menu::model::mock_items(
                state,
                paused,
                override_away,
                override_drowsy,
                autostart_enabled,
                tier_key,
                |key| self.text(key, None),
            ),
        }
    }

    pub(crate) fn show_menu(
        &self,
        model: &MenuModel,
        request: MenuRequest,
    ) -> Result<Option<MenuAction>, Failure> {
        let Some(_tracking) = MenuTracking::begin() else {
            return Ok(None);
        };
        let result = menu::show(
            self.hwnd,
            request.anchor,
            request.keyboard,
            &model.items,
            self.header_text(),
            self.logger,
        );
        let result = on_custom_failure(
            result,
            menu_cancelled(),
            |failure| failure.log(self.logger),
            || {
                if menu_cancelled() {
                    return Ok(None);
                }
                TRACKING.with(|tracking| tracking.set(Tracking::Native));
                self.show_native_menu(request.anchor, &model.items)
            },
        );
        if let Err(failure) = notify(NIM_SETFOCUS, &self.data(), "icon_focus") {
            failure.log(self.logger);
        }
        result
    }

    fn show_native_menu(
        &self,
        anchor: POINT,
        items: &[Item],
    ) -> Result<Option<MenuAction>, Failure> {
        // SAFETY: CreatePopupMenu has no inputs. The guard destroys the owned menu.
        let menu = unsafe {
            SetLastError(0);
            CreatePopupMenu()
        };
        if menu.is_null() {
            return Err(last_failure("create_menu"));
        }
        let menu = Menu(menu);
        for (index, item) in items.iter().enumerate() {
            let flags = MF_STRING
                | if item.enabled { 0 } else { MF_GRAYED }
                | if item.checked == Some(true) {
                    MF_CHECKED
                } else {
                    0
                };
            menu.append(flags, index + 1, &item.label)?;
        }
        let alignment = match menu::work_area(anchor) {
            // A top taskbar opens downward; otherwise the menu opens above the icon.
            Ok(info) if anchor.y < info.rcWork.top => 0, // TPM_TOPALIGN
            _ => TPM_BOTTOMALIGN,
        };
        // SAFETY: hwnd belongs to this thread and the menu lives through the modal loop.
        // The caller holds no mutable borrow of core state during that loop.
        let (command, error) = unsafe {
            SetForegroundWindow(self.hwnd);
            if menu_cancelled() {
                return Ok(None);
            }
            SetLastError(0);
            let command = TrackPopupMenu(
                menu.0,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_CENTERALIGN | alignment,
                anchor.x,
                anchor.y,
                0,
                self.hwnd,
                null(),
            );
            let error = GetLastError();
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            (command, error)
        };
        if menu_cancelled() {
            return Ok(None);
        }
        if command == 0 {
            // TPM_RETURNCMD uses zero for both cancellation and failure.
            return if error == 0 {
                Ok(None)
            } else {
                Err(Failure {
                    stage: "track_menu",
                    error_code: error,
                })
            };
        }
        Ok(items.get(command as usize - 1).and_then(Item::selection))
    }

    pub(super) fn text(&self, key: &str, monitor: Option<&str>) -> String {
        let report = |catalog: &str, code: &str| {
            self.logger.warn(
                "message_fallback",
                &[
                    ("key", FieldValue::Str(key)),
                    ("locale", FieldValue::Str(catalog)),
                    ("reason", FieldValue::Str(code)),
                ],
            );
        };
        #[cfg(powertamer_mock)]
        if key.starts_with("tray-mock-") {
            return crate::i18n::tray_mock_text(key, Some(self.locale), report);
        }
        crate::i18n::tray_text_with_monitor(key, Some(self.locale), monitor, report)
    }

    fn header_text(&self) -> String {
        #[cfg(powertamer_mock)]
        if let Some(mock) = &self.mock {
            if mock.tag != "default" {
                return crate::i18n::tray_mock_product_tagged(
                    mock.exploratory,
                    &mock.tag,
                    Some(self.locale),
                    |catalog, code| {
                        self.logger.warn(
                            "message_fallback",
                            &[
                                ("key", FieldValue::Str("tray-mock-product-tagged")),
                                ("locale", FieldValue::Str(catalog)),
                                ("reason", FieldValue::Str(code)),
                            ],
                        );
                    },
                );
            }
            return self.text(
                if mock.exploratory {
                    "tray-mock-product-exploratory"
                } else {
                    "tray-mock-product"
                },
                None,
            );
        }
        self.text("tray-product", None)
    }

    pub fn open_logs(&self, path: &Path) -> Result<(), Failure> {
        let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: The message loop owns the thread's COM initialization, and the path is
        // terminated UTF-16 and remains live through ShellExecuteW.
        unsafe {
            SetLastError(0);
            let result = ShellExecuteW(
                self.hwnd,
                w!("open"),
                path.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            ) as isize;
            if result <= 32 {
                return Err(last_failure("open_logs"));
            }
            Ok(())
        }
    }
}

impl Shell for Adapter<'_> {
    type Icon = RenderedIcon;

    fn render(&self, state: &TrayState) -> Result<RenderedIcon, Failure> {
        let text = |key: &str, monitor: Option<&str>| self.text(key, monitor);
        #[cfg(powertamer_mock)]
        if let Some(mock) = &self.mock {
            let header = self.header_text();
            let tooltip = state.mock_tooltip(&header, mock.tier_key, |key| self.text(key, None));
            let icon = image::render_mock(state, icon_size(taskbar_dpi()), read_palette())?;
            return Ok(RenderedIcon { icon, tooltip });
        }
        let tooltip = state.tooltip_with_notice(text, self.autostart_notice);
        let icon = image::render(state, icon_size(taskbar_dpi()), read_palette())?;
        Ok(RenderedIcon { icon, tooltip })
    }

    fn add(&self, icon: &RenderedIcon) -> Result<(), Failure> {
        notify(NIM_ADD, &self.icon_data(icon), "icon_add")
    }

    fn modify(&self, icon: &RenderedIcon) -> Result<(), Failure> {
        notify(NIM_MODIFY, &self.icon_data(icon), "icon_modify")
    }

    fn set_version(&self) -> Result<(), Failure> {
        let mut data = self.data();
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        notify(NIM_SETVERSION, &data, "icon_set_version")
    }

    fn remove(&self) -> Result<(), Failure> {
        notify(NIM_DELETE, &self.data(), "icon_delete")
    }

    fn show_monitor_balloon(&self, id: u16, name: &str) -> Result<(), Failure> {
        // Version 4 reports the shell icon ID in balloon callbacks. A hidden icon
        // per submission carries its own ID and leaves the interactive icon in place.
        let registration = NOTIFYICONDATAW {
            uID: u32::from(id),
            uFlags: NIF_MESSAGE | NIF_STATE,
            uCallbackMessage: WM_TRAY_CALLBACK,
            dwState: NIS_HIDDEN,
            dwStateMask: NIS_HIDDEN,
            ..self.data()
        };
        notify(NIM_ADD, &registration, "monitor_balloon_add")?;
        let mut version = registration;
        version.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let data = NOTIFYICONDATAW {
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_ERROR,
            szInfoTitle: tray_utf16(&self.header_text()),
            szInfo: tray_utf16(&self.text("tray-balloon-monitor-lost", Some(name))),
            ..registration
        };
        let result = notify(NIM_SETVERSION, &version, "monitor_balloon_set_version")
            .and_then(|()| notify(NIM_MODIFY, &data, "monitor_balloon_show"));
        if result.is_err()
            && let Err(failure) = self.hide_monitor_balloon(id)
        {
            failure.log(self.logger);
        }
        result
    }

    fn hide_monitor_balloon(&self, id: u16) -> Result<(), Failure> {
        let data = NOTIFYICONDATAW {
            uID: u32::from(id),
            ..self.data()
        };
        notify(NIM_DELETE, &data, "monitor_balloon_hide")
    }
}

fn notify(
    message: NOTIFY_ICON_MESSAGE,
    data: &NOTIFYICONDATAW,
    stage: &'static str,
) -> Result<(), Failure> {
    // SAFETY: data is a valid NOTIFYICONDATAW and any HICON stays live through the call.
    unsafe {
        SetLastError(0);
        if Shell_NotifyIconW(message, data) == 0 {
            return Err(last_failure(stage));
        }
    }
    Ok(())
}

fn last_failure(stage: &'static str) -> Failure {
    // SAFETY: GetLastError returns the calling thread's last error code.
    Failure {
        stage,
        error_code: unsafe { GetLastError() },
    }
}

struct Menu(HMENU);

impl Menu {
    fn append(&self, flags: u32, command: usize, text: &str) -> Result<(), Failure> {
        let wide: Vec<_> = text.encode_utf16().chain([0]).collect();
        // SAFETY: The menu is live and the text is terminated UTF-16.
        unsafe {
            SetLastError(0);
            if AppendMenuW(self.0, flags, command, wide.as_ptr()) == 0 {
                return Err(last_failure("append_menu_item"));
            }
        }
        Ok(())
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: This guard owns the menu and the modal menu loop has returned.
        unsafe { DestroyMenu(self.0) };
    }
}

fn taskbar_dpi() -> u32 {
    // SAFETY: The class-name pointer is terminated UTF-16. If the shell window is
    // unavailable or disappears, fall back to the system DPI.
    let dpi = unsafe {
        let taskbar = FindWindowW(w!("Shell_TrayWnd"), null());
        if taskbar.is_null() {
            0
        } else {
            GetDpiForWindow(taskbar)
        }
    };
    if dpi == 0 {
        // SAFETY: GetDpiForSystem takes no arguments.
        unsafe { GetDpiForSystem() }
    } else {
        dpi
    }
}

fn read_palette() -> Palette {
    let high_contrast = high_contrast_color();
    if high_contrast.is_some() {
        return Palette::new(false, Palette::DARK_BACKGROUND, None, high_contrast);
    }
    let personalize = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let accent_key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent");
    let light = registry::<4>(personalize, w!("SystemUsesLightTheme"), RRF_RT_REG_DWORD)
        .is_some_and(|value| u32::from_le_bytes(value) == 1);
    let background = if light {
        Palette::LIGHT_BACKGROUND
    } else if registry::<4>(personalize, w!("ColorPrevalence"), RRF_RT_REG_DWORD)
        .is_some_and(|value| u32::from_le_bytes(value) == 1)
    {
        // StartColorMenu is the accent-backed shell surface color. Acrylic can
        // change the visible background; the RGB base is an estimate.
        registry::<4>(accent_key, w!("StartColorMenu"), RRF_RT_REG_DWORD)
            .map_or(Palette::DARK_BACKGROUND, |[r, g, b, _]| [r, g, b])
    } else {
        Palette::DARK_BACKGROUND
    };

    Palette::new(light, background, accent_shade(light), None)
}

fn accent_shade(light: bool) -> Option<Rgb> {
    registry::<32>(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent"),
        w!("AccentPalette"),
        RRF_RT_REG_BINARY,
    )
    .map(|palette| {
        // Explorer stores RGBA swatches from lightest through darkest.
        let offset = if light { 5 * 4 } else { 4 };
        [palette[offset], palette[offset + 1], palette[offset + 2]]
    })
}

fn high_contrast() -> bool {
    let mut contrast = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: contrast has the required size and points to writable storage.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            (&mut contrast as *mut HIGHCONTRASTW).cast(),
            0,
        )
    };
    ok != 0 && contrast.dwFlags & HCF_HIGHCONTRASTON != 0
}

fn high_contrast_color() -> Option<Rgb> {
    if !high_contrast() {
        return None;
    }
    // SAFETY: COLOR_WINDOWTEXT is a valid system-color index.
    let [r, g, b, _] = unsafe { GetSysColor(COLOR_WINDOWTEXT) }.to_le_bytes();
    Some([r, g, b])
}

fn registry<const N: usize>(
    key: windows_sys::core::PCWSTR,
    value: windows_sys::core::PCWSTR,
    kind: u32,
) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    let mut len = N as u32;
    // SAFETY: The callers use terminated Win32 strings and len describes the writable buffer.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            value,
            kind,
            null_mut(),
            bytes.as_mut_ptr().cast(),
            &mut len,
        )
    };
    (status == 0 && len == N as u32).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_four_balloon_callbacks_keep_the_submitted_icon_identity() {
        for event in [NIN_BALLOONHIDE, NIN_BALLOONTIMEOUT, NIN_BALLOONUSERCLICK] {
            assert_eq!(
                finished_balloon_id(((17 << 16) | event) as LPARAM),
                Some(17)
            );
        }
        assert_eq!(
            finished_balloon_id(((17 << 16) | WM_CONTEXTMENU) as LPARAM),
            None
        );
    }
    use windows_sys::Win32::UI::WindowsAndMessaging::WM_RBUTTONUP;

    #[test]
    fn version_four_menu_events_accept_context_and_keyboard_selection_for_our_icon() {
        let event = |id, message| ((id as LPARAM) << 16) | message as LPARAM;
        assert!(opens_menu(event(ICON_ID, WM_CONTEXTMENU)));
        assert!(opens_menu(event(ICON_ID, NIN_KEYSELECT)));
        assert!(!opens_menu(event(ICON_ID, WM_RBUTTONUP)));
        assert!(!opens_menu(event(ICON_ID + 1, WM_CONTEXTMENU)));
    }

    #[test]
    fn version_four_primary_click_activates_only_matching_icon() {
        let event = |id, message| ((id as LPARAM) << 16) | message as LPARAM;
        assert!(activates_icon(event(ICON_ID, NIN_SELECT)));
        assert!(!activates_icon(event(ICON_ID, NIN_KEYSELECT)));
        assert!(!activates_icon(event(ICON_ID, WM_CONTEXTMENU)));
        assert!(!activates_icon(event(ICON_ID + 1, NIN_SELECT)));
        #[cfg(powertamer_mock)]
        {
            assert!(activates_mock_icon(event(MOCK_ICON_ID, NIN_SELECT)));
            assert!(!activates_mock_icon(event(ICON_ID, NIN_SELECT)));
            assert!(!activates_mock_icon(event(MOCK_ICON_ID, NIN_KEYSELECT)));
        }
    }

    #[test]
    fn menu_anchor_moves_to_the_top_center_of_the_icon_it_falls_on() {
        let icon = RECT {
            left: 100,
            top: 1040,
            right: 132,
            bottom: 1080,
        };
        let on = anchor_on_icon(POINT { x: 104, y: 1070 }, icon);
        assert_eq!((on.x, on.y), (116, 1040));
        let off = anchor_on_icon(POINT { x: 90, y: 1070 }, icon);
        assert_eq!((off.x, off.y), (90, 1070));
    }

    #[test]
    fn version_four_menu_anchor_uses_signed_screen_coordinates() {
        let coordinates = (usize::from((-250i16) as u16) << 16) | usize::from((-1600i16) as u16);
        let point = callback_point(coordinates);
        assert_eq!((point.x, point.y), (-1600, -250));
    }

    #[cfg(powertamer_mock)]
    #[test]
    fn mock_menu_labels_are_translated_and_keep_access_keys() {
        let logger = Logger::mock_stderr();
        let state = TrayState::for_mock(true, crate::tray::Badge::None, false);
        for locale in crate::i18n::Catalog::all().map(crate::i18n::Catalog::tag) {
            let adapter = Adapter::new_mock(
                std::ptr::null_mut(),
                &logger,
                locale,
                "default".to_owned(),
                false,
                "tray-mock-tier-active",
            );
            let model = adapter.mock_menu_model(&state, false, false, false, false);
            for item in &model.items {
                assert!(!item.label.starts_with("tray-"), "{locale}: {}", item.label);
                assert!(
                    item.action.is_none() || item.label.contains('&'),
                    "{locale}: {}",
                    item.label
                );
            }
        }
    }

    #[test]
    fn only_custom_failure_uses_the_classic_menu() {
        for choice in [None, Some(MenuAction::Quit)] {
            assert_eq!(
                on_custom_failure(
                    menu::Outcome {
                        result: Ok(choice),
                        retired: true
                    },
                    false,
                    |_| panic!("logged a failure after success"),
                    || panic!("fallback after success"),
                )
                .unwrap(),
                choice
            );
        }
        let failure = Failure {
            stage: "custom_menu_draw",
            error_code: 7,
        };
        for cancelled in [false, true] {
            for retired in [false, true] {
                let selected = on_custom_failure(
                    menu::Outcome {
                        result: Err(failure),
                        retired,
                    },
                    cancelled,
                    |reported| assert_eq!(reported, failure),
                    || {
                        assert!(!cancelled && retired);
                        Ok(Some(MenuAction::OpenLogs))
                    },
                );
                assert_eq!(
                    selected.unwrap(),
                    (!cancelled && retired).then_some(MenuAction::OpenLogs)
                );
            }
        }
    }

    #[cfg(target_env = "msvc")]
    #[test]
    fn manifest_selects_per_monitor_v2_at_process_start() {
        use windows_sys::Win32::UI::HiDpi::{
            AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            GetThreadDpiAwarenessContext,
        };

        // SAFETY: The current thread's context and the predefined context are valid.
        let per_monitor_v2 = unsafe {
            AreDpiAwarenessContextsEqual(
                GetThreadDpiAwarenessContext(),
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            )
        };
        assert_ne!(per_monitor_v2, 0);
    }
}
