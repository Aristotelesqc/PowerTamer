#![allow(static_mut_refs)]
//! Captures a real Win32 popup menu or a menu-like DWM popup over a white
//! backdrop and measures corners, the 1 px border and the shadow.
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static mut MENU: HWND = null_mut();
static mut SURFACE: (u8, u8) = (0x2c, 0x80);
static mut OUT: String = String::new();
static mut NAME: String = String::new();
static mut DPI: i32 = 96;
static mut BG: RECT = RECT {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};

fn pm(c: u8, a: u8) -> u8 {
    ((c as u16 * a as u16 + 127) / 255) as u8
}

unsafe fn fill(dc: HDC, w: i32, h: i32, c: u8, a: u8) {
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w;
    bmi.bmiHeader.biHeight = -h;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    let px: Vec<u8> = (0..w * h)
        .flat_map(|_| [pm(c, a), pm(c, a), pm(c, a), a])
        .collect();
    SetDIBitsToDevice(
        dc,
        0,
        0,
        w as u32,
        h as u32,
        0,
        0,
        0,
        h as u32,
        px.as_ptr().cast(),
        &bmi,
        DIB_RGB_COLORS,
    );
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut r);
            if hwnd == MENU {
                fill(dc, r.right, r.bottom, SURFACE.0, SURFACE.1)
            } else {
                fill(dc, r.right, r.bottom, 0xff, 0xff)
            }
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn native_tick(_: HWND, _: u32, _: usize, _: u32) {
    let cls: Vec<u16> = "#32768\0".encode_utf16().collect();
    let menu = FindWindowW(cls.as_ptr(), null());
    let mut r: RECT = std::mem::zeroed();
    GetWindowRect(menu, &mut r);
    DwmFlush();
    measure(r, &format!("hwnd={menu:?}"));
    EndMenu();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let name = args.get(1).cloned().unwrap_or("base".into());
    let has = |f: &str| name.split('+').any(|x| x == f);
    unsafe {
        OUT = args.get(2).cloned().unwrap_or(".".into());
        NAME = name.clone();
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        DPI = GetDpiForSystem() as i32;
        let s = |v: i32| v * DPI / 96;
        let mut work: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
        let (w, h) = (s(300), s(220));
        let m = s(80);
        let x = work.right - w - s(260);
        let y = work.bottom - h - s(140);
        BG = RECT {
            left: x - m,
            top: y - m,
            right: x + w + m,
            bottom: y + h + m,
        };
        let inst = GetModuleHandleW(null());
        let reg = |cls: &str, style: u32| {
            let n: Vec<u16> = format!("{cls}\0").encode_utf16().collect();
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style,
                lpfnWndProc: Some(proc_),
                hInstance: inst,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                lpszClassName: n.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassExW(&wc);
            n
        };
        let bg_cls = reg("ShadowProbeBg", 0);
        let menu_cls = reg("ShadowProbeMenu", 0);
        let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
        let bg = CreateWindowExW(
            ex,
            bg_cls.as_ptr(),
            null(),
            WS_POPUP,
            BG.left,
            BG.top,
            BG.right - BG.left,
            BG.bottom - BG.top,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        let v = |hw: HWND, a: i32, val: i32| {
            DwmSetWindowAttribute(hw, a as u32, (&val as *const i32).cast(), 4)
        };
        v(bg, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
        ShowWindow(bg, SW_SHOWNOACTIVATE);
        UpdateWindow(bg);
        if has("native") {
            let owner = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                menu_cls.as_ptr(),
                null(),
                WS_POPUP,
                x,
                y,
                1,
                1,
                null_mut(),
                null_mut(),
                inst,
                null(),
            );
            ShowWindow(owner, SW_SHOWNOACTIVATE);
            let menu = CreatePopupMenu();
            for (i, label) in [
                "Empêcher la mise en veille",
                "Ouvrir le dossier des logs",
                "Démarrer avec Windows",
                "Quitter",
            ]
            .iter()
            .enumerate()
            {
                let t: Vec<u16> = format!("{label}\0").encode_utf16().collect();
                AppendMenuW(menu, MF_STRING, i + 1, t.as_ptr());
            }
            SetForegroundWindow(owner);
            SetTimer(owner, 7, 700, Some(native_tick));
            TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD,
                x,
                y,
                0,
                owner,
                null(),
            );
            DestroyWindow(owner);
            DestroyWindow(bg);
            return;
        }
        let light = has("light");
        SURFACE = if has("opaque") {
            (if light { 0xf9 } else { 0x2c }, 0xff)
        } else {
            (0x2c, 0x80)
        };
        let menu = CreateWindowExW(
            ex,
            menu_cls.as_ptr(),
            null(),
            WS_POPUP,
            x,
            y,
            w,
            h,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        MENU = menu;
        let corner = if has("roundsmall") {
            DWMWCP_ROUNDSMALL
        } else {
            DWMWCP_ROUND
        };
        v(menu, DWMWA_WINDOW_CORNER_PREFERENCE, corner);
        v(menu, DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(!light));
        if !has("nobackdrop") {
            v(menu, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW);
            let mg = windows_sys::Win32::UI::Controls::MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            DwmExtendFrameIntoClientArea(menu, &mg);
        }
        if has("stroke") {
            let c: u32 = if light { 0x00EAEAEA } else { 0x00232323 };
            v(menu, DWMWA_BORDER_COLOR, c as i32);
        }
        ShowWindow(menu, SW_SHOWNOACTIVATE);
        UpdateWindow(menu);
        let end = Instant::now() + Duration::from_millis(600);
        let mut msg: MSG = std::mem::zeroed();
        while Instant::now() < end {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        DwmFlush();
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(menu, &mut r);
        measure(r, "");
        DestroyWindow(menu);
        DestroyWindow(bg);
    }
}

unsafe fn measure(r: RECT, note: &str) {
    let s = |v: i32| v * DPI / 96;
    let (cx, cy, cw, ch) = (BG.left, BG.top, BG.right - BG.left, BG.bottom - BG.top);
    let f = capture(cx, cy, cw, ch);
    let lum = |px: i32, py: i32| -> i32 {
        if px < cx || py < cy || px >= cx + cw || py >= cy + ch {
            return -1;
        }
        let i = (((py - cy) * cw + (px - cx)) * 4) as usize;
        (f[i] as i32 + f[i + 1] as i32 + f[i + 2] as i32) / 3
    };
    let (x, y, w, h) = (r.left, r.top, r.right - r.left, r.bottom - r.top);
    let (mx, my) = (x + w / 2, y + h / 2);
    let bgl = lum(cx + 4, cy + 4);
    let inner = lum(x + s(20), y + h - s(6));
    // Corner radius: walk the diagonal from the top-left corner until the pixel matches the interior.
    let mut rad = -1;
    for d in 0..s(20) {
        if (lum(x + d, y + d) - inner).abs() <= 6 {
            rad = d;
            break;
        }
    }
    let prof = |dx: i32, dy: i32, ox: i32, oy: i32| -> String {
        [1, 2, 4, 6, 8, 12, 16, 24, 32]
            .iter()
            .map(|d| format!("{:4}", bgl - lum(ox + dx * s(*d), oy + dy * s(*d))))
            .collect::<Vec<_>>()
            .join("")
    };
    let edge = |pts: Vec<(i32, i32)>| {
        pts.iter()
            .map(|(a, b)| format!("{:4}", lum(*a, *b)))
            .collect::<String>()
    };
    println!("== {}  dpi={} rect={}x{} {note}", NAME, DPI, w, h);
    println!(
        "   bg={bgl} interior={inner} corner_diag_px={rad} (~{:.1} epx)",
        rad as f32 * 96.0 / DPI as f32
    );
    println!(
        "   left edge, x=-3..+3 at mid height:   {}",
        edge((-3..=3).map(|d| (x + d, my)).collect())
    );
    println!(
        "   bottom edge, y=-3..+3 at mid width:  {}",
        edge((-3..=3).map(|d| (mx, y + h - 1 + d)).collect())
    );
    println!(
        "   top edge, y=-3..+3 at mid width:     {}",
        edge((-3..=3).map(|d| (mx, y + d)).collect())
    );
    println!("   shadow darkness at d=[1 2 4 6 8 12 16 24 32] epx");
    println!("   below {}", prof(0, 1, mx, y + h - 1));
    println!("   above {}", prof(0, -1, mx, y));
    println!("   left  {}", prof(-1, 0, x, my));
    write_bmp(&format!("{}/{}.bmp", OUT, NAME), cw, ch, &f);
}

unsafe fn capture(cx: i32, cy: i32, cw: i32, ch: i32) -> Vec<u8> {
    let screen = GetDC(null_mut());
    let mem = CreateCompatibleDC(screen);
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = cw;
    bmi.bmiHeader.biHeight = -ch;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    let mut bits = null_mut();
    let dib = CreateDIBSection(mem, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    SelectObject(mem, dib);
    BitBlt(mem, 0, 0, cw, ch, screen, cx, cy, SRCCOPY | CAPTUREBLT);
    let v = std::slice::from_raw_parts(bits as *const u8, (cw * ch * 4) as usize).to_vec();
    DeleteDC(mem);
    ReleaseDC(null_mut(), screen);
    v
}

fn write_bmp(path: &str, w: i32, h: i32, px: &[u8]) {
    let size = 54 + px.len() as u32;
    let mut b = Vec::with_capacity(size as usize);
    b.extend_from_slice(b"BM");
    b.extend_from_slice(&size.to_le_bytes());
    b.extend_from_slice(&[0; 4]);
    b.extend_from_slice(&54u32.to_le_bytes());
    b.extend_from_slice(&40u32.to_le_bytes());
    b.extend_from_slice(&w.to_le_bytes());
    b.extend_from_slice(&(-h).to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(&[0; 24]);
    b.extend_from_slice(px);
    std::fs::write(path, b).unwrap();
}
