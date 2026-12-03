//! Desktop overlay (OSD): a transparent, always-on-top window showing a
//! page, optionally click-through, toggled by a global hotkey.
//!
//! Runs on its own thread with a Win32 message loop and draws through
//! `UpdateLayeredWindow` (per-pixel alpha), so it keeps updating while the
//! settings window is hidden in the tray.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use usbdctl::config::{Anchor, Config};
use usbdctl::runner::Status;
use usbdctl::widgets::{Fonts, Renderer};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
    ReleaseDC, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// State shared between the overlay thread and the settings window.
#[derive(Default)]
pub struct Shared {
    /// Shown/hidden by the hotkey (starts shown).
    pub hidden_by_hotkey: AtomicBool,
    /// Margins from the anchor after the user dragged the overlay, if they did.
    pub dragged_to: Mutex<Option<(i32, i32)>>,
    /// Mouse-wheel steps over the overlay (+ = bigger), for the scale.
    pub wheel: AtomicI32,
    /// Hotkey that could not be registered (taken by another program).
    pub hotkey_error: Mutex<Option<String>>,
}

/// "Ctrl+Shift+O" -> (modifiers, virtual key).
pub fn parse_hotkey(s: &str) -> Option<(u32, u32)> {
    let mut mods = 0u32;
    let mut key = None;
    for part in s.split('+').map(|p| p.trim().to_ascii_lowercase()) {
        match part.as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "shift" => mods |= MOD_SHIFT,
            "alt" => mods |= MOD_ALT,
            "win" | "super" => mods |= MOD_WIN,
            p if p.len() == 1 && p.chars().all(|c| c.is_ascii_alphanumeric()) => {
                key = Some(p.to_ascii_uppercase().as_bytes()[0] as u32);
            }
            p if p.starts_with('f') && p[1..].parse::<u32>().is_ok_and(|n| (1..=24).contains(&n)) => {
                key = Some(0x70 + p[1..].parse::<u32>().unwrap() - 1);
            }
            _ => return None,
        }
    }
    key.map(|k| (mods, k))
}

const HOTKEY_ID: i32 = 0x7f01;

/// A monitor: label and work area (left, top, right, bottom) without the taskbar.
#[derive(Debug, Clone)]
pub struct Monitor {
    pub primary: bool,
    pub work: (i32, i32, i32, i32),
}

impl Monitor {
    pub fn label(&self, n: usize) -> String {
        let (l, t, r, b) = self.work;
        format!("{n}: {}x{}{}", r - l, b - t, if self.primary { " *" } else { "" })
    }
}

unsafe extern "system" fn monitor_cb(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
    let list = unsafe { &mut *(data as *mut Vec<Monitor>) };
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if unsafe { GetMonitorInfoW(m, &mut info) } != 0 {
        let w = info.rcWork;
        list.push(Monitor { primary: info.dwFlags & 1 != 0, work: (w.left, w.top, w.right, w.bottom) });
    }
    1
}

/// Monitors in system order.
pub fn monitors() -> Vec<Monitor> {
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(monitor_cb), &mut list as *mut _ as LPARAM);
    }
    list
}

/// Work area for the setting (0 = primary, n = n-th monitor).
fn work_area(monitor: usize) -> (i32, i32, i32, i32) {
    let list = monitors();
    let pick = if monitor == 0 { list.iter().find(|m| m.primary) } else { list.get(monitor - 1) };
    pick.or(list.first()).map(|m| m.work).unwrap_or((0, 0, 1920, 1080))
}

/// What the window procedure needs to turn a drag into margins.
#[derive(Clone, Copy)]
struct Placement {
    anchor: Anchor,
    area: (i32, i32, i32, i32),
    size: (i32, i32),
}

thread_local! {
    static SHARED: std::cell::RefCell<Option<Arc<Shared>>> = const { std::cell::RefCell::new(None) };
    static CLICK_THROUGH: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    static PLACEMENT: std::cell::Cell<Option<Placement>> = const { std::cell::Cell::new(None) };
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // Grabbing anywhere moves the window (only reachable when not click-through).
        WM_NCHITTEST if !CLICK_THROUGH.with(|c| c.get()) => HTCAPTION as LRESULT,
        WM_HOTKEY if wp as i32 == HOTKEY_ID => {
            SHARED.with(|s| {
                if let Some(s) = s.borrow().as_ref() {
                    s.hidden_by_hotkey.fetch_xor(true, Ordering::SeqCst);
                }
            });
            0
        }
        WM_EXITSIZEMOVE => {
            let mut r: RECT = unsafe { std::mem::zeroed() };
            unsafe { GetWindowRect(hwnd, &mut r) };
            // Store the new spot as margins from the anchor corner.
            if let Some(p) = PLACEMENT.with(|c| c.get()) {
                let m = p.anchor.margins(p.area, p.size.0, p.size.1, r.left, r.top);
                SHARED.with(|s| {
                    if let Some(s) = s.borrow().as_ref() {
                        *s.dragged_to.lock().unwrap() = Some(m);
                    }
                });
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp >> 16) & 0xffff) as u16 as i16 as i32;
            SHARED.with(|s| {
                if let Some(s) = s.borrow().as_ref() {
                    s.wheel.fetch_add(delta.signum(), Ordering::SeqCst);
                }
            });
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Put premultiplied BGRA pixels on the layered window.
fn present(hwnd: HWND, bgra: &[u8], w: i32, h: i32, opacity: u8) {
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let mem = CreateCompatibleDC(screen);
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(mem, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if !bmp.is_null() && !bits.is_null() {
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len().min((w * h * 4) as usize));
            let old = SelectObject(mem, bmp);
            let size = SIZE { cx: w, cy: h };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: (opacity as u32 * 255 / 100) as u8,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            // Null destination point: keep the window where it is.
            UpdateLayeredWindow(hwnd, screen, std::ptr::null(), &size, mem, &src, 0, &blend, ULW_ALPHA);
            SelectObject(mem, old);
            DeleteObject(bmp);
        }
        DeleteDC(mem);
        ReleaseDC(std::ptr::null_mut(), screen);
    }
}

/// Start the overlay thread. `config` is the edited configuration (so
/// changes to the overlay settings show at once).
pub fn spawn(status: Arc<Status>, config: Arc<Mutex<Config>>) -> Arc<Shared> {
    let shared = Arc::new(Shared::default());
    let sh = shared.clone();
    std::thread::spawn(move || run(status, config, sh));
    shared
}

fn run(status: Arc<Status>, config: Arc<Mutex<Config>>, shared: Arc<Shared>) {
    SHARED.with(|s| *s.borrow_mut() = Some(shared.clone()));
    let class = wide("usbdctl_osd");
    let hwnd = unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_SIZEALL),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            class.as_ptr(),
            wide("usbdctl OSD").as_ptr(),
            WS_POPUP,
            40,
            40,
            10,
            10,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        return;
    }

    let mut renderer = Renderer::default();
    let fonts = Fonts::load(None).ok();
    let mut shown = false;
    let mut applied_pos: Option<(i32, i32)> = None;
    let mut last_area_check = Instant::now() - Duration::from_secs(60);
    let mut area = (0, 0, 1920, 1080);
    let mut area_for = usize::MAX;
    let mut applied_click: Option<bool> = None;
    let mut applied_hotkey: Option<String> = None;
    let mut last_gen = u64::MAX;
    let mut next = Instant::now();

    loop {
        // Window messages (hotkey, dragging).
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if Instant::now() < next {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let cfg = config.lock().unwrap().clone();
        let osd = &cfg.osd;
        next = Instant::now() + Duration::from_millis(1000 / cfg.fps.clamp(1, 20) as u64);

        // Hotkey (re-registered when it changes).
        let want_hotkey = if osd.enabled { osd.hotkey.trim().to_string() } else { String::new() };
        if applied_hotkey.as_deref() != Some(want_hotkey.as_str()) {
            unsafe { UnregisterHotKey(hwnd, HOTKEY_ID) };
            let mut err = None;
            if !want_hotkey.is_empty() {
                match parse_hotkey(&want_hotkey) {
                    Some((mods, vk)) => {
                        if unsafe { RegisterHotKey(hwnd, HOTKEY_ID, mods | MOD_NOREPEAT, vk) } == 0 {
                            err = Some(format!("{want_hotkey}: already used by another program"));
                        }
                    }
                    None => err = Some(format!("{want_hotkey}: not a valid shortcut")),
                }
            }
            *shared.hotkey_error.lock().unwrap() = err;
            applied_hotkey = Some(want_hotkey);
        }

        let visible = osd.enabled && !shared.hidden_by_hotkey.load(Ordering::SeqCst);
        if !visible {
            if shown {
                unsafe { ShowWindow(hwnd, SW_HIDE) };
                shown = false;
            }
            continue;
        }

        // Click-through on/off.
        if applied_click != Some(osd.click_through) {
            CLICK_THROUGH.with(|c| c.set(osd.click_through));
            unsafe {
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                let t = WS_EX_TRANSPARENT as isize;
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, if osd.click_through { ex | t } else { ex & !t });
            }
            applied_click = Some(osd.click_through);
        }

        // Render the page on a transparent canvas, scaled.
        let Some(fonts) = &fonts else { continue };
        let Some(stats) = status.stats.lock().ok().and_then(|s| s.clone()) else { continue };
        let Some(page_idx) = cfg.osd_page(status.page.load(Ordering::SeqCst)) else {
            if shown {
                unsafe { ShowWindow(hwnd, SW_HIDE) };
                shown = false;
            }
            continue;
        };
        let Some(page) = cfg.pages.get(page_idx) else { continue };
        let panel = status.panel_size.lock().ok().and_then(|p| *p).unwrap_or((1920, 462));
        let (w, h) = if cfg.rotate % 180 == 90 { (panel.1, panel.0) } else { panel };
        let generation = status.stats_gen.load(Ordering::SeqCst);
        renderer.hold = generation == last_gen;
        last_gen = generation;
        renderer.style = cfg.style;
        renderer.custom_skin = cfg.skin.clone();
        renderer.transparent = osd.transparent;
        renderer.for_osd = true;
        let mut canvas = renderer.render_canvas(page, 1000 + page_idx, w, h, fonts, &stats);
        // Only what is drawn (a little padding), so corners hug the content.
        if osd.crop {
            if let Some((x, y, cw, ch)) = canvas.content_bounds() {
                let (x0, y0) = (x.saturating_sub(2), y.saturating_sub(2));
                let (x1, y1) = ((x + cw + 2).min(w), (y + ch + 2).min(h));
                canvas = canvas.crop(x0, y0, x1 - x0, y1 - y0);
            }
        }
        let (cw, ch) = (canvas.width(), canvas.height());
        let (sw, sh) = (((cw as f32 * osd.scale).round() as u32).max(1), ((ch as f32 * osd.scale).round() as u32).max(1));
        let scaled = canvas.scaled(sw, sh);

        // Place by the anchor on the chosen monitor (work areas are rechecked
        // every few seconds, e.g. after a monitor or taskbar change).
        if area_for != osd.monitor || last_area_check.elapsed() > Duration::from_secs(3) {
            area = work_area(osd.monitor);
            area_for = osd.monitor;
            last_area_check = Instant::now();
        }
        let pos = osd.anchor.place(area, sw as i32, sh as i32, osd.x, osd.y);
        PLACEMENT.with(|c| c.set(Some(Placement { anchor: osd.anchor, area, size: (sw as i32, sh as i32) })));
        if applied_pos != Some(pos) {
            unsafe { SetWindowPos(hwnd, HWND_TOPMOST, pos.0, pos.1, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE) };
            applied_pos = Some(pos);
        }
        present(hwnd, &scaled.to_bgra_premultiplied(), sw as i32, sh as i32, osd.opacity);
        if !shown {
            unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
            shown = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys() {
        assert_eq!(parse_hotkey("Ctrl+Shift+O"), Some((MOD_CONTROL | MOD_SHIFT, b'O' as u32)));
        assert_eq!(parse_hotkey("alt + f10"), Some((MOD_ALT, 0x70 + 9)));
        assert_eq!(parse_hotkey("Win+1"), Some((MOD_WIN, b'1' as u32)));
        assert_eq!(parse_hotkey("Ctrl+Shift"), None);
        assert_eq!(parse_hotkey("Ctrl+Space+X"), None);
    }
}
