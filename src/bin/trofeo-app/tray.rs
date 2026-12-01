//! Tray icon and showing/hiding the window (Win32).

use crate::i18n::T;
use eframe::egui;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow};

/// Window handle (HWND), captured in the first frame.
pub type Hwnd = Arc<AtomicIsize>;

pub fn show_window(hwnd: &Hwnd, ctx: &egui::Context) {
    let h = hwnd.load(Ordering::Relaxed);
    if h != 0 {
        unsafe {
            ShowWindow(h as _, SW_RESTORE);
            ShowWindow(h as _, SW_SHOW);
            SetForegroundWindow(h as _);
        }
    } else {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }
    ctx.request_repaint();
}

pub fn hide_window(hwnd: &Hwnd) {
    let h = hwnd.load(Ordering::Relaxed);
    if h != 0 {
        unsafe {
            ShowWindow(h as _, SW_HIDE);
        }
    }
}

/// 32x32 app icon: a dark panel with four coloured bars.
pub fn icon_rgba() -> (Vec<u8>, u32) {
    const N: u32 = 32;
    let mut px = vec![0u8; (N * N * 4) as usize];
    let bars: [([u8; 3], u32); 4] = [([58, 160, 224], 18), ([168, 104, 232], 11), ([125, 192, 42], 22), ([214, 84, 196], 14)];
    for y in 0..N {
        for x in 0..N {
            let i = ((y * N + x) * 4) as usize;
            // Rounded panel 2..30 x 6..26.
            let inside = (2..30).contains(&x) && (6..26).contains(&y);
            let corner = (x < 3 || x > 28) && (y < 7 || y > 24);
            if !inside || corner {
                continue;
            }
            let mut c = [24u8, 26, 32];
            let slot = (x as i32 - 5) / 6;
            if (0..4).contains(&slot) && (x as i32 - 5) % 6 < 4 {
                let (color, h) = bars[slot as usize];
                if y >= 24 - h.min(16) {
                    c = color;
                }
            }
            px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    (px, N)
}

pub struct Tray {
    icon: TrayIcon,
    show: MenuItem,
    quit: MenuItem,
}

impl Tray {
    pub fn new(t: &T, hwnd: Hwnd, ctx: egui::Context) -> Result<Tray, String> {
        let show = MenuItem::new(t.tray_show, true, None);
        let quit = MenuItem::new(t.tray_quit, true, None);
        let menu = Menu::new();
        menu.append_items(&[&show, &PredefinedMenuItem::separator(), &quit]).map_err(|e| e.to_string())?;
        let (rgba, n) = icon_rgba();
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(t.tray_tip)
            .with_icon(Icon::from_rgba(rgba, n, n).map_err(|e| e.to_string())?)
            .build()
            .map_err(|e| e.to_string())?;

        let (h1, c1) = (hwnd.clone(), ctx.clone());
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show_window(&h1, &c1);
            }
        }));
        let (show_id, quit_id): (MenuId, MenuId) = (show.id().clone(), quit.id().clone());
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            if e.id == show_id {
                show_window(&hwnd, &ctx);
            } else if e.id == quit_id {
                std::process::exit(0); // the OS releases the lock and the USB handle
            }
        }));
        Ok(Tray { icon, show, quit })
    }

    pub fn set_texts(&self, t: &T) {
        self.show.set_text(t.tray_show);
        self.quit.set_text(t.tray_quit);
        let _ = self.icon.set_tooltip(Some(t.tray_tip));
    }
}
