//! Tray menu rendered with Windows.UI.Composition (issue #206).
//!
//! A `WS_EX_NOREDIRECTIONBITMAP` popup with a desktop window target, built like a windowed WinUI
//! `MenuFlyout`: the WinUI acrylic recipe over the host backdrop (luminosity blend, then color
//! blend), clipped 1 epx inside the menu with a 7.5 epx radius; the WinUI directional shadow in
//! transparent insets; a translucent 1 epx stroke in the ring the backdrop leaves free; and
//! Direct2D/DirectWrite content. It shows over a plain background, captures the screen and prints
//! edge and shadow profiles.
//!
//! Usage: `tray-composition-probe <flags> [out-dir] [key=value...]`, flags joined with `+`:
//! `dark` or `light`, `text` (menu rows), `bg25` / `darkbg` (dark backgrounds), `noshadow`,
//! `solid` (the #171 opaque tint instead of acrylic), `nobg` (no background window: measure over
//! whatever is behind), `extend`, `activate`, `slide` (slide from behind the taskbar and save
//! every changed frame). Options: `at=X,Y` and `size=W,H` (menu content rect, physical px),
//! `hold=MS` (time shown before the capture), `blur=EPX` (shadow blur radius).
#![allow(static_mut_refs)]
mod effects;
use std::time::{Duration, Instant};
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;
use windows_numerics::{Vector2, Vector3};

unsafe extern "system" fn bg_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(hwnd, &mut r);
                let b = CreateSolidBrush(COLORREF(BG_COLOR));
                FillRect(dc, &r, b);
                let _ = DeleteObject(b.into());
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
unsafe extern "system" fn menu_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

static mut BG_COLOR: u32 = 0x00FFFFFF;

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color {
        A: a,
        R: r,
        G: g,
        B: b,
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let name = args.get(1).cloned().unwrap_or("dark".into());
    let has = |f: &str| name.split('+').any(|x| x == f);
    let out = args
        .get(2)
        .filter(|a| !a.contains('='))
        .cloned()
        .unwrap_or(".".into());
    let opt = |key: &str| -> Option<Vec<i32>> {
        args.iter()
            .find_map(|a| a.strip_prefix(key)?.strip_prefix('='))
            .map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect())
    };
    let light = has("light");
    unsafe {
        if has("darkbg") {
            BG_COLOR = 0x00202020;
        }
        if has("bg25") {
            BG_COLOR = 0x00191919;
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let dpi = GetDpiForSystem() as f32;
        let k = dpi / 96.0;
        let s = |v: f32| (v * k).round() as i32;
        let _dq = CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?;
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let (w, h) = match opt("size").as_deref() {
            Some([w, h]) => (*w, *h),
            _ if has("text") => (s(280.0), s(175.0)),
            _ => (s(300.0), s(220.0)),
        };
        let (il, it, ir, ib) = (s(10.0), s(2.0), s(10.0), s(18.0));
        let m = s(80.0);
        let (x, y) = match opt("at").as_deref() {
            Some([x, y]) => (*x, *y),
            _ => (work.right - w - s(260.0), work.bottom - h - s(140.0)),
        };
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let reg = |cls: PCWSTR, f: WNDPROC| {
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: f,
                hInstance: inst,
                lpszClassName: cls,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            RegisterClassExW(&wc);
        };
        reg(w!("CompProbeBg"), Some(bg_proc));
        reg(w!("CompProbeMenu"), Some(menu_proc));
        let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
        let bg = CreateWindowExW(
            ex,
            w!("CompProbeBg"),
            None,
            WS_POPUP,
            x - m,
            y - m,
            w + 2 * m,
            h + 2 * m,
            None,
            None,
            Some(inst),
            None,
        )?;
        let set = |hw: HWND, a: DWMWINDOWATTRIBUTE, v: i32| {
            DwmSetWindowAttribute(hw, a, (&v as *const i32).cast(), 4)
        };
        let _ = set(bg, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND.0);
        if !has("nobg") {
            let _ = ShowWindow(bg, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(bg);
        }

        let (ww, wh) = (w + il + ir, h + it + ib);
        let mex = if has("activate") {
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST
        } else {
            ex
        };
        let menu = CreateWindowExW(
            mex | WS_EX_NOREDIRECTIONBITMAP,
            w!("CompProbeMenu"),
            None,
            WS_POPUP,
            x - il,
            y - it,
            ww,
            wh,
            None,
            None,
            Some(inst),
            None,
        )?;
        let r_host = set(menu, DWMWINDOWATTRIBUTE(17), 1); // DWMWA_USE_HOSTBACKDROPBRUSH
        let r_corner = set(menu, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND.0);
        let _ = set(menu, DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(!light));
        if has("extend") {
            let mg = windows::Win32::UI::Controls::MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(menu, &mg);
        }

        let c = Compositor::new()?;
        let interop: ICompositorDesktopInterop = c.cast()?;
        let target = interop.CreateDesktopWindowTarget(menu, true)?;
        let root = c.CreateContainerVisual()?;
        root.SetSize(Vector2 {
            X: ww as f32,
            Y: wh as f32,
        })?;
        target.SetRoot(&root)?;
        TARGET_ROOT = Some(root.clone());
        let radius = 8.0 * k;
        let size = Vector2 {
            X: w as f32,
            Y: h as f32,
        };
        let at = Vector3 {
            X: il as f32,
            Y: it as f32,
            Z: 0.0,
        };
        // A rounded rectangle `inset` px inside the menu rect, with radius `r`.
        let rounded_in =
            |inset: f32, r: f32| -> Result<(CompositionGeometricClip, Vector2, Vector3)> {
                let sz = Vector2 {
                    X: size.X - 2.0 * inset,
                    Y: size.Y - 2.0 * inset,
                };
                let g = c.CreateRoundedRectangleGeometry()?;
                g.SetSize(sz)?;
                g.SetCornerRadius(Vector2 { X: r, Y: r })?;
                let off = Vector3 {
                    X: at.X + inset,
                    Y: at.Y + inset,
                    Z: 0.0,
                };
                Ok((c.CreateGeometricClipWithGeometry(&g)?, sz, off))
            };
        // Shadow (HWCompNodeWinRT::CreateDropShadowVisual): an opaque caster 1 epx inside the
        // menu on each side, radius 8, blur 16 + 1, offset (0, 8), alpha 0x42 Dark / 0x23 Light.
        // WinUI then punches the caster out of the shadow so it never shows through its
        // translucent backdrop; this acrylic is opaque and covers the caster, so no punch-out.
        if !has("noshadow") {
            let (_, csize, coff) = rounded_in(k, radius)?;
            // The caster is a Direct2D rounded rectangle; the shadow follows its alpha.
            let gd = graphics_device(&c)?;
            let caster = c.CreateSpriteVisual()?;
            caster.SetBrush(
                &c.CreateSurfaceBrushWithSurface(&rounded_surface(&gd, csize, radius)?)?,
            )?;
            caster.SetSize(csize)?;
            caster.SetOffset(coff)?;
            let shadow = c.CreateDropShadow()?;
            shadow.SetSourcePolicy(CompositionDropShadowSourcePolicy::InheritFromVisualContent)?;
            let blur = opt("blur")
                .and_then(|v| v.first().copied())
                .map(|v| v as f32)
                .unwrap_or(17.0);
            shadow.SetBlurRadius(blur * k)?;
            shadow.SetOffset(Vector3 {
                X: 0.0,
                Y: 8.0 * k,
                Z: 0.0,
            })?;
            shadow.SetColor(rgba(0, 0, 0, if light { 0x23 } else { 0x42 }))?;
            caster.SetShadow(&shadow)?;
            root.Children()?.InsertAtTop(&caster)?;
        }
        // Backdrop, clipped 1 epx inside the menu with radius 8 - 1/2 and a soft edge
        // (Popup.cpp ApplyRootRoundedCornerClipToSystemBackdrop).
        let (clip, bsize, boff) = rounded_in(k, radius - k / 2.0)?;
        let backdrop = c.CreateSpriteVisual()?;
        backdrop.SetSize(bsize)?;
        backdrop.SetOffset(boff)?;
        backdrop.SetClip(&clip)?;
        backdrop.SetBorderMode(CompositionBorderMode::Soft)?;
        if has("solid") {
            // The #171 material: one opaque tint, no backdrop.
            let (tc, ta) = if light { (0xf9, 0xd9) } else { (0x2c, 0xf6) };
            let sb = c.CreateHostBackdropBrush()?;
            let base = c.CreateSpriteVisual()?;
            base.SetBrush(&sb)?;
            base.SetSize(bsize)?;
            backdrop.Children()?.InsertAtTop(&base)?;
            let tint = c.CreateSpriteVisual()?;
            tint.SetBrush(&c.CreateColorBrushWithColor(rgba(tc, tc, tc, ta))?)?;
            tint.SetSize(bsize)?;
            backdrop.Children()?.InsertAtTop(&tint)?;
        } else {
            backdrop.SetBrush(&acrylic(&c, light)?)?;
        }
        root.Children()?.InsertAtTop(&backdrop)?;
        if has("text") {
            draw_items(&c, light, k, size, at)?;
        }
        // Stroke: SurfaceStrokeColorFlyout, translucent black, in the 1 epx ring the backdrop
        // leaves free, over the shadow and the desktop.
        let t = k;
        let sg = c.CreateRoundedRectangleGeometry()?;
        sg.SetOffset(Vector2 {
            X: t / 2.0,
            Y: t / 2.0,
        })?;
        sg.SetSize(Vector2 {
            X: w as f32 - t,
            Y: h as f32 - t,
        })?;
        sg.SetCornerRadius(Vector2 {
            X: radius - t / 2.0,
            Y: radius - t / 2.0,
        })?;
        let shape = c.CreateSpriteShapeWithGeometry(&sg)?;
        let sa = if light { 0x0f } else { 0x33 };
        shape.SetStrokeBrush(&c.CreateColorBrushWithColor(rgba(0, 0, 0, sa))?)?;
        shape.SetStrokeThickness(t)?;
        let sv = c.CreateShapeVisual()?;
        sv.SetSize(size)?;
        sv.SetOffset(at)?;
        sv.Shapes()?.Append(&shape)?;
        root.Children()?.InsertAtTop(&sv)?;

        if has("slide") {
            // Real placement: 12 epx above the taskbar, sliding up from behind it.
            let (fx, fy) = (x - il, work.bottom - s(12.0) - h - it);
            // MenuPopupThemeTransition: half the menu height, 250 ms, cubic-bezier(0, 0, 0, 1).
            let dist = h / 2;
            let tray = FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default();
            let cap_rect = (
                fx - s(20.0),
                fy - s(20.0),
                ww + s(40.0),
                wh + dist + s(60.0),
            );
            let _ = SetWindowPos(menu, Some(tray), fx, fy + dist, ww, wh, SWP_NOACTIVATE);
            let _ = DestroyWindow(bg);
            let pump = || {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            };
            let warm = Instant::now();
            while warm.elapsed() < Duration::from_millis(150) {
                pump();
                std::thread::sleep(Duration::from_millis(5));
            }
            let cap = std::thread::spawn(move || frames(cap_rect));
            std::thread::sleep(Duration::from_millis(120));
            let _ = ShowWindow(menu, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(menu, Some(tray), fx, fy + dist, ww, wh, SWP_NOACTIVATE);
            let start = Instant::now();
            loop {
                let t = (start.elapsed().as_secs_f32() / 0.25).min(1.0);
                // For cubic-bezier(0, 0, 0, 1), x(u) = u^3 and y(u) = 3u^2 - 2u^3.
                let u = t.cbrt();
                let eased = 3.0 * u * u - 2.0 * u * u * u;
                let off = (dist as f32 * (1.0 - eased)).round() as i32;
                let _ = SetWindowPos(menu, Some(tray), fx, fy + off, ww, wh, SWP_NOACTIVATE);
                pump();
                let _ = DwmFlush();
                if t >= 1.0 {
                    break;
                }
            }
            let tail = Instant::now();
            while tail.elapsed() < Duration::from_millis(400) {
                pump();
                std::thread::sleep(Duration::from_millis(5));
            }
            let fr = cap.join().unwrap();
            let _ = DestroyWindow(menu);
            let (cw, ch) = (cap_rect.2, cap_rect.3);
            for (i, f) in fr.iter().enumerate() {
                write_bmp(&format!("{out}/slide-{i:03}.bmp"), cw, ch, f);
            }
            println!("slide frames={}", fr.len());
            return Ok(());
        }
        if has("activate") {
            let _ = ShowWindow(menu, SW_SHOW);
            let _ = SetForegroundWindow(menu);
        } else {
            let _ = ShowWindow(menu, SW_SHOWNOACTIVATE);
        }
        let hold = opt("hold").and_then(|v| v.first().copied()).unwrap_or(800);
        let end = Instant::now() + Duration::from_millis(hold as u64);
        let mut msg = MSG::default();
        while Instant::now() < end {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = DwmFlush();
        let (cx, cy, cw, ch) = (x - m, y - m, w + 2 * m, h + 2 * m);
        let f = capture(cx, cy, cw, ch);
        let _ = DestroyWindow(menu);
        let _ = DestroyWindow(bg);
        let lum = |px: i32, py: i32| -> i32 {
            let i = (((py - cy) * cw + (px - cx)) * 4) as usize;
            (f[i] as i32 + f[i + 1] as i32 + f[i + 2] as i32) / 3
        };
        let bgl = lum(cx + 4, cy + 4);
        let (mx, my) = (x + w / 2, y + h / 2);
        let prof = |dx: i32, dy: i32, ox: i32, oy: i32| -> String {
            [1.0, 2.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0]
                .iter()
                .map(|d: &f32| format!("{:4}", bgl - lum(ox + dx * s(*d), oy + dy * s(*d))))
                .collect()
        };
        let edge = |pts: Vec<(i32, i32)>| {
            pts.iter()
                .map(|(a, b)| format!("{:4}", lum(*a, *b)))
                .collect::<String>()
        };
        println!(
            "== {name}  dpi={dpi} host_hr={:?} corner_hr={:?}",
            r_host.is_ok(),
            r_corner.is_ok()
        );
        println!("   bg={bgl} interior={}", lum(mx, my));
        println!(
            "   left edge x=-3..+3:   {}",
            edge((-3..=3).map(|d| (x + d, my)).collect())
        );
        println!(
            "   bottom edge y=-3..+3: {}",
            edge((-3..=3).map(|d| (mx, y + h - 1 + d)).collect())
        );
        println!("   shadow darkness at d=[1 2 4 6 8 12 16 24 32] epx");
        println!("   below {}", prof(0, 1, mx, y + h - 1));
        println!("   above {}", prof(0, -1, mx, y));
        println!(
            "   raw below px1..: {:?}",
            (1..30).map(|d| lum(mx, y + h - 1 + d)).collect::<Vec<_>>()
        );
        println!(
            "   raw left  px1..: {:?}",
            (1..16).map(|d| lum(x - d, my)).collect::<Vec<_>>()
        );
        println!("   left  {}", prof(-1, 0, x, my));
        write_bmp(&format!("{out}/{name}.bmp"), cw, ch, &f);
    }
    Ok(())
}

/// The WinUI acrylic recipe over the host backdrop (AcrylicBrush.cpp, luminosity version):
/// a luminosity blend with the luminosity color, then a color blend with the tint, no noise.
/// Values: `AcrylicBackgroundFillColorDefaultBrush`, Dark tint #2C2C2C at 0.15 with luminosity
/// opacity 0.96 (measured equal to the Dark MenuFlyout system backdrop), Light tint #FCFCFC at 0
/// with luminosity opacity 0.85 (not measured).
fn acrylic(c: &Compositor, light: bool) -> Result<CompositionEffectBrush> {
    use windows::Graphics::Effects::IGraphicsEffectSource;
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_BLEND_MODE_COLOR, D2D1_BLEND_MODE_LUMINOSITY,
    };
    let (v, tint_a, lum_a) = if light {
        (252.0 / 255.0, 0.0, 0.85)
    } else {
        (44.0 / 255.0, 0.15, 0.96)
    };
    let backdrop: IGraphicsEffectSource =
        CompositionEffectSourceParameter::Create(h!("Backdrop"))?.cast()?;
    let lum = effects::blend(
        D2D1_BLEND_MODE_LUMINOSITY.0,
        backdrop,
        effects::flood([v, v, v, lum_a])?,
    )?;
    let color = effects::blend(
        D2D1_BLEND_MODE_COLOR.0,
        lum.cast()?,
        effects::flood([v, v, v, tint_a])?,
    )?;
    let brush = c.CreateEffectFactory(&color)?.CreateBrush()?;
    brush.SetSourceParameter(h!("Backdrop"), &c.CreateHostBackdropBrush()?)?;
    Ok(brush)
}

/// A composition graphics device on a hardware D3D11/D2D device; kept alive in `KEEP`.
fn graphics_device(c: &Compositor) -> Result<CompositionGraphicsDevice> {
    use windows::Win32::Graphics::Direct2D::*;
    use windows::Win32::Graphics::Direct3D::*;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    use windows::Win32::System::WinRT::Composition::ICompositorInterop;
    unsafe {
        let mut d3d: Option<ID3D11Device> = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut d3d),
            None,
            None,
        )?;
        let dxgi: IDXGIDevice = d3d.unwrap().cast()?;
        let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let d2d = factory.CreateDevice(&dxgi)?;
        c.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&d2d)
    }
}

/// An opaque black rounded rectangle filling a surface of `size`.
fn rounded_surface(
    gd: &CompositionGraphicsDevice,
    size: Vector2,
    radius: f32,
) -> Result<CompositionDrawingSurface> {
    use windows::Foundation::Size;
    use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
    use windows::Win32::Graphics::Direct2D::Common::*;
    use windows::Win32::Graphics::Direct2D::*;
    use windows::Win32::System::WinRT::Composition::ICompositionDrawingSurfaceInterop;
    unsafe {
        let surf = gd.CreateDrawingSurface(
            Size {
                Width: size.X,
                Height: size.Y,
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let si: ICompositionDrawingSurfaceInterop = surf.cast()?;
        let mut off = POINT::default();
        let dc: ID2D1DeviceContext = si.BeginDraw(None, &mut off)?;
        dc.SetDpi(96.0, 96.0);
        dc.Clear(Some(&D2D1_COLOR_F::default()));
        let black = dc.CreateSolidColorBrush(
            &D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            },
            None,
        )?;
        let (x, y) = (off.x as f32, off.y as f32);
        dc.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + size.X,
                    bottom: y + size.Y,
                },
                radiusX: radius,
                radiusY: radius,
            },
            &black,
        );
        si.EndDraw()?;
        KEEP.push((gd.cast()?, surf.cast()?));
        Ok(surf)
    }
}

fn draw_items(c: &Compositor, light: bool, k: f32, size: Vector2, at: Vector3) -> Result<()> {
    use windows::Foundation::Size;
    use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
    use windows::Win32::Graphics::Direct2D::Common::*;
    use windows::Win32::Graphics::Direct2D::*;
    use windows::Win32::Graphics::DirectWrite::*;
    use windows::Win32::System::WinRT::Composition::ICompositionDrawingSurfaceInterop;
    unsafe {
        let e = |v: f32| v * k;
        // Hover fill behind the second command, ControlCornerRadius 4.
        let row = 33.0;
        let top = |i: f32, seps: f32| e(2.0 + i * row + seps * 3.0);
        let hover = c.CreateSpriteVisual()?;
        // SubtleFillColorSecondary: #09000000 Light, #0FFFFFFF Dark.
        let hc = if light {
            rgba(0, 0, 0, 0x09)
        } else {
            rgba(255, 255, 255, 0x0f)
        };
        hover.SetBrush(&c.CreateColorBrushWithColor(hc)?)?;
        let hsize = Vector2 {
            X: size.X - e(8.0),
            Y: e(29.0),
        };
        hover.SetSize(hsize)?;
        hover.SetOffset(Vector3 {
            X: at.X + e(4.0),
            Y: at.Y + top(2.0, 1.0) + e(2.0),
            Z: 0.0,
        })?;
        let g = c.CreateRoundedRectangleGeometry()?;
        g.SetSize(hsize)?;
        g.SetCornerRadius(Vector2 {
            X: e(4.0),
            Y: e(4.0),
        })?;
        hover.SetClip(&c.CreateGeometricClipWithGeometry(&g)?)?;
        let gd = graphics_device(c)?;
        let surf = gd.CreateDrawingSurface(
            Size {
                Width: size.X,
                Height: size.Y,
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let si: ICompositionDrawingSurfaceInterop = surf.cast()?;
        let mut off = POINT::default();
        let dc: ID2D1DeviceContext = si.BeginDraw(None, &mut off)?;
        dc.SetDpi(96.0, 96.0);
        dc.SetTransform(&windows_numerics::Matrix3x2 {
            M11: 1.0,
            M12: 0.0,
            M21: 0.0,
            M22: 1.0,
            M31: off.x as f32,
            M32: off.y as f32,
        });
        dc.Clear(Some(&D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let fmt = |family: PCWSTR, px: f32| -> Result<IDWriteTextFormat> {
            let f = dw.CreateTextFormat(
                family,
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                px,
                w!("en-us"),
            )?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            Ok(f)
        };
        let text = fmt(w!("Segoe UI Variable Text"), e(14.0))?;
        let icon = fmt(w!("Segoe Fluent Icons"), e(16.0))?;
        let check = fmt(w!("Segoe Fluent Icons"), e(12.0))?;
        // TextFillColorPrimary #E4000000 / #FFFFFF, TextFillColorSecondary #9E000000 / #C5FFFFFF.
        let fg = if light { 0.0 } else { 1.0 };
        let (pa, sa) = if light {
            (228.0 / 255.0, 158.0 / 255.0)
        } else {
            (1.0, 197.0 / 255.0)
        };
        let brush = |a: f32| {
            dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: fg,
                    g: fg,
                    b: fg,
                    a,
                },
                None,
            )
        };
        let fgb = brush(pa)?;
        let secb = brush(sa)?;
        let divb = dc.CreateSolidColorBrush(
            &D2D1_COLOR_F {
                r: fg,
                g: fg,
                b: fg,
                // DividerStrokeColorDefault: #0F000000 Light, #15FFFFFF Dark.
                a: if light { 15.0 / 255.0 } else { 21.0 / 255.0 },
            },
            None,
        )?;
        let draw =
            |f: &IDWriteTextFormat, s: &str, x: f32, y: f32, wdt: f32, b: &ID2D1SolidColorBrush| {
                let u: Vec<u16> = s.encode_utf16().collect();
                dc.DrawText(
                    &u,
                    f,
                    &D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + wdt,
                        bottom: y + e(29.0),
                    },
                    b,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            };
        let left = e(4.0 + 11.0);
        let rows: [(f32, f32, Option<&str>, &str, bool, bool); 5] = [
            (0.0, 0.0, None, "PowerTamer · Sleep blocked", false, true),
            (1.0, 1.0, Some("\u{E708}"), "Keep awake", true, false),
            (2.0, 1.0, Some("\u{E838}"), "Open logs folder", false, false),
            (
                3.0,
                1.0,
                Some("\u{E7E8}"),
                "Start with Windows",
                false,
                false,
            ),
            (4.0, 2.0, Some("\u{E711}"), "Quit", false, false),
        ];
        for (i, seps, glyph, label, checked, status) in rows {
            let y = top(i, seps) + e(2.0);
            if checked {
                draw(&check, "\u{E73E}", left, y, e(28.0), &secb);
            }
            let mut x = left + e(28.0);
            if let Some(gl) = glyph {
                draw(&icon, gl, x, y, e(16.0), &fgb);
                x += e(16.0 + 12.0);
            }
            if status {
                x = left;
            }
            draw(
                &text,
                label,
                x,
                y,
                size.X - x - e(15.0),
                if status { &secb } else { &fgb },
            );
        }
        for seps in [1.0, 2.0] {
            let y = top(if seps == 1.0 { 1.0 } else { 4.0 }, seps - 1.0) + e(1.0);
            dc.FillRectangle(
                &D2D_RECT_F {
                    left: 0.0,
                    top: y.round(),
                    right: size.X,
                    bottom: y.round() + k.round().max(1.0),
                },
                &divb,
            );
        }
        si.EndDraw()?;
        let content = c.CreateSpriteVisual()?;
        let sb = c.CreateSurfaceBrushWithSurface(&surf)?;
        content.SetBrush(&sb)?;
        content.SetSize(size)?;
        content.SetOffset(at)?;
        // Insert above the tint: the caller adds the stroke afterwards.
        let root: ContainerVisual = TARGET_ROOT.clone().unwrap();
        root.Children()?.InsertAtTop(&hover)?;
        root.Children()?.InsertAtTop(&content)?;
        KEEP.push((gd.cast()?, surf.cast()?));
    }
    Ok(())
}

static mut TARGET_ROOT: Option<ContainerVisual> = None;
static mut KEEP: Vec<(IInspectable, IInspectable)> = Vec::new();

fn frames(r: (i32, i32, i32, i32)) -> Vec<Vec<u8>> {
    let t0 = Instant::now();
    let mut out: Vec<Vec<u8>> = Vec::new();
    while t0.elapsed() < Duration::from_millis(700) {
        let f = unsafe { capture(r.0, r.1, r.2, r.3) };
        if out.last() != Some(&f) {
            out.push(f);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    out
}

unsafe fn capture(cx: i32, cy: i32, cw: i32, ch: i32) -> Vec<u8> {
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = cw;
        bmi.bmiHeader.biHeight = -ch;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        let mut bits = std::ptr::null_mut();
        let dib = CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        SelectObject(mem, dib.into());
        let _ = BitBlt(
            mem,
            0,
            0,
            cw,
            ch,
            Some(screen),
            cx,
            cy,
            SRCCOPY | CAPTUREBLT,
        );
        let v = std::slice::from_raw_parts(bits as *const u8, (cw * ch * 4) as usize).to_vec();
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        v
    }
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
