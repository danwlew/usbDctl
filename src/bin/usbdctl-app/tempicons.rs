//! Tray icons showing the CPU and GPU temperature (°C), each in its own colour.
//!
//! They run on their own thread with a Win32 message loop, because the app
//! window hidden in the tray stops drawing frames. (From the author's deepctl.)

use ab_glyph::{point, Font, FontArc, PxScale, ScaleFont};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// Ustawienia jednej ikony (część gui.toml).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TempIcon {
    pub show: bool,
    pub color: [u8; 3],
}

impl Default for TempIcon {
    fn default() -> Self {
        TempIcon { show: true, color: [255, 255, 255] }
    }
}

/// Co wątek ikon ma pokazywać — aplikacja podmienia to przy każdej zmianie ustawień.
#[derive(Clone, Debug, PartialEq)]
pub struct IconsCfg {
    pub cpu: TempIcon,
    pub gpu: TempIcon,
    /// podpis w dymku, np. „CPU” / „GPU” i „brak odczytu” w bieżącym języku
    pub no_reading: &'static str,
}

/// Segoe UI Bold, falling back to Arial Bold.
fn load_font() -> Option<FontArc> {
    [r"C:\Windows\Fonts\segoeuib.ttf", r"C:\Windows\Fonts\arialbd.ttf"]
        .iter()
        .find_map(|p| std::fs::read(p).ok().and_then(|b| FontArc::try_from_vec(b).ok()))
}

/// Rozmiar małej ikony w zasobniku przy bieżącym DPI (16 px przy 100 %, 24 przy 150 %, 32 przy 200 %).
fn icon_size() -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
    let s = unsafe { GetSystemMetrics(SM_CXSMICON) };
    if (16..=64).contains(&s) { s as u32 } else { 16 }
}

/// Tekst ikony: zaokrąglona temperatura albo „--”.
pub fn icon_text(t: Option<f64>) -> String {
    match t {
        Some(v) if v.is_finite() => format!("{}", v.round().clamp(-99.0, 199.0) as i32),
        _ => "--".into(),
    }
}

/// Rysuje tekst możliwie dużą czcionką w kwadracie `size`×`size` (RGBA, przezroczyste tło).
pub fn render(font: &FontArc, text: &str, color: [u8; 3], size: u32) -> Vec<u8> {
    let mut px = vec![0u8; (size * size * 4) as usize];
    // dobór wielkości: od największej, aż tekst zmieści się w ikonie
    let mut layout = Vec::new();
    for h in (6..=(size * 2)).rev() {
        let sf = font.as_scaled(PxScale::from(h as f32));
        layout.clear();
        let mut x = 0.0;
        let tight = h as f32 * 0.06; // cyfry nieco ciaśniej niż w zwykłym tekście
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for c in text.chars() {
            let id = font.glyph_id(c);
            let g = id.with_scale_and_position(PxScale::from(h as f32), point(x, sf.ascent()));
            if let Some(o) = font.outline_glyph(g.clone()) {
                let b = o.px_bounds();
                (x0, y0, x1, y1) = (x0.min(b.min.x), y0.min(b.min.y), x1.max(b.max.x), y1.max(b.max.y));
            }
            layout.push(g);
            x += sf.h_advance(id) - tight;
        }
        if x1 - x0 <= size as f32 && y1 - y0 <= size as f32 || h == 6 {
            let dx = ((size as f32 - (x1 - x0)) / 2.0 - x0).round();
            let dy = ((size as f32 - (y1 - y0)) / 2.0 - y0).round();
            for g in layout.drain(..) {
                let mut g = g;
                g.position = point(g.position.x + dx, g.position.y + dy);
                if let Some(o) = font.outline_glyph(g) {
                    let b = o.px_bounds();
                    o.draw(|gx, gy, cov| {
                        let (x, y) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                        if (0..size as i32).contains(&x) && (0..size as i32).contains(&y) {
                            let i = ((y as u32 * size + x as u32) * 4) as usize;
                            let a = (cov.clamp(0.0, 1.0) * 255.0) as u8;
                            if a > px[i + 3] {
                                px[i..i + 4].copy_from_slice(&[color[0], color[1], color[2], a]);
                            }
                        }
                    });
                }
            }
            break;
        }
    }
    px
}

struct Slot {
    label: &'static str,
    icon: Option<TrayIcon>,
    shown: Option<(String, [u8; 3], &'static str)>,
}

impl Slot {
    fn update(&mut self, want: TempIcon, temp: Option<f64>, no_reading: &'static str, font: &FontArc, size: u32) {
        if !want.show {
            self.icon = None; // usunięcie TrayIcon zdejmuje ikonę z zasobnika
            self.shown = None;
            return;
        }
        let text = icon_text(temp);
        let key = (text.clone(), want.color, no_reading);
        if self.icon.is_some() && self.shown.as_ref() == Some(&key) {
            return;
        }
        let tip = match temp {
            Some(v) => format!("{} {v:.0} °C", self.label),
            None => format!("{} — {no_reading}", self.label),
        };
        let icon = match Icon::from_rgba(render(font, &text, want.color, size), size, size) {
            Ok(i) => i,
            Err(_) => return,
        };
        match &self.icon {
            Some(ti) => {
                let _ = ti.set_icon(Some(icon));
                let _ = ti.set_tooltip(Some(&tip));
            }
            None => {
                self.icon = TrayIconBuilder::new().with_icon(icon).with_tooltip(&tip).build().ok();
            }
        }
        self.shown = Some(key);
    }
}

/// Icon thread. `read` returns the current (CPU, GPU) temperatures.
pub fn spawn(cfg: Arc<Mutex<IconsCfg>>, read: impl Fn() -> (Option<f64>, Option<f64>) + Send + 'static) {
    std::thread::spawn(move || {
        use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE};
        let Some(font) = load_font() else { return };
        let mut cpu = Slot { label: "CPU", icon: None, shown: None };
        let mut gpu = Slot { label: "GPU", icon: None, shown: None };
        let mut next = Instant::now();
        loop {
            // komunikaty ukrytych okien ikon (kliknięcia, restart Eksploratora)
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if Instant::now() >= next {
                next = Instant::now() + Duration::from_millis(1000);
                let c = cfg.lock().unwrap().clone();
                let r = read();
                let size = icon_size();
                cpu.update(c.cpu, r.0, c.no_reading, &font, size);
                gpu.update(c.gpu, r.1, c.no_reading, &font, size);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text() {
        assert_eq!(icon_text(Some(54.4)), "54");
        assert_eq!(icon_text(Some(99.6)), "100");
        assert_eq!(icon_text(None), "--");
        assert_eq!(icon_text(Some(f64::NAN)), "--");
    }

    #[test]
    fn renders_in_color_and_fits() {
        let font = load_font().unwrap();
        for size in [16, 24, 32] {
            for t in ["7", "54", "100", "--"] {
                let px = render(&font, t, [10, 200, 30], size);
                let lit: Vec<_> = px.chunks(4).filter(|p| p[3] > 0).collect();
                assert!(lit.len() > (size * size / 12) as usize, "{t} @ {size}: za mało pikseli");
                assert!(lit.iter().all(|p| p[..3] == [10, 200, 30]));
            }
        }
    }
}
