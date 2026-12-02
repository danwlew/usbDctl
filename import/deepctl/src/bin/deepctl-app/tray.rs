//! Ikona w zasobniku i chowanie/pokazywanie okna (Win32).

use crate::i18n::T;
use eframe::egui;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Arc;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::{SetForegroundWindow, ShowWindow, SW_HIDE, SW_RESTORE, SW_SHOW};

/// Uchwyt okna (HWND) — ustawiany w pierwszej klatce.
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
        // okno jeszcze nie narysowało pierwszej klatki — niech pokaże je egui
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

pub use deepctl::icon::icon_rgba;

pub struct Tray {
    _icon: TrayIcon,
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
                std::process::exit(0); // blokada i uchwyty zwalnia system
            }
        }));
        Ok(Tray { _icon: icon, show, quit })
    }

    pub fn set_texts(&self, t: &T) {
        self.show.set_text(t.tray_show);
        self.quit.set_text(t.tray_quit);
        let _ = self._icon.set_tooltip(Some(t.tray_tip));
    }
}
