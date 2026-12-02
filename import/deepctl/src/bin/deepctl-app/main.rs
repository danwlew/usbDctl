//! deepctl-app.exe — aplikacja z oknem: steruje ekranem w tle, konfiguruje rotację,
//! chowa się do zasobnika, może startować z Windows. Ustawienia: config.toml i gui.toml obok exe.
//!
//!     deepctl-app.exe [--tray] [ścieżka\config.toml]
//!     --tray  start schowany w zasobniku (tak uruchamia autostart)
#![windows_subsystem = "windows"]

mod i18n;
mod lhmctl;
mod prefs;
mod tempicons;
mod tray;

use deepctl::config::{Config, SourceKind, Step, DEFAULT_TOML};
use deepctl::protocol::{Mode, Readings};
use deepctl::sensors::FanSensor;
use deepctl::{display_connected, error, exe_dir, last_log, log_to_file, rotation, run, sensors, RunOptions};
use eframe::egui::{self, Align2, Color32, FontId, RichText, Sense, Stroke, Vec2};
use i18n::{t, Lang, T};
use prefs::{exe_path, Prefs, AUTOSTART};
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempicons::IconsCfg;
use tray::{Hwnd, Tray};

const MODES: [Mode; 4] = [Mode::Cpu, Mode::CpuFan, Mode::Gpu, Mode::Test];

fn mode_color(m: Mode) -> Color32 {
    match m {
        Mode::Cpu => Color32::from_rgb(52, 120, 198),
        Mode::CpuFan => Color32::from_rgb(28, 150, 140),
        Mode::Gpu => Color32::from_rgb(70, 150, 60),
        Mode::Test => Color32::from_rgb(120, 120, 120),
    }
}

fn fmt_readings(t: &T, r: &Readings) -> String {
    fn f(v: Option<f64>, unit: &str, nd: usize) -> String {
        v.map_or("—".into(), |v| format!("{v:.nd$}{unit}"))
    }
    format!(
        "CPU {} {} {} {} {} {} | GPU {} {} {} {}",
        f(r.cpu_temp, "°C", 1), f(r.cpu_power, "W", 0), f(r.cpu_usage, "%", 0), f(r.cpu_freq, "MHz", 0),
        t.fan, f(r.cpu_fan, "rpm", 0), f(r.gpu_temp, "°C", 1), f(r.gpu_power, "W", 0),
        f(r.gpu_usage, "%", 0), f(r.gpu_freq, "MHz", 0)
    )
}

// ---------- wątki: odczyty do podglądu i właściwe sterowanie ----------

struct Live {
    cfg: Config,
    generation: u64,
    readings: Option<Readings>,
    source: &'static str,
    fans: Vec<FanSensor>,
}

fn spawn_live(live: Arc<Mutex<Live>>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let mut seen = u64::MAX;
        let mut src: Option<Box<dyn sensors::Source>> = None;
        loop {
            let (cfg, generation) = {
                let l = live.lock().unwrap();
                (l.cfg.clone(), l.generation)
            };
            if generation != seen {
                src = Some(sensors::make_source(&cfg));
                seen = generation;
            }
            let s = src.as_mut().unwrap();
            let r = s.read().ok();
            {
                let mut l = live.lock().unwrap();
                l.readings = r;
                l.source = s.name();
                l.fans = s.fans();
            }
            ctx.request_repaint();
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

fn spawn_controller(path: PathBuf, alive: Arc<AtomicBool>) {
    alive.store(true, Ordering::Relaxed);
    std::thread::spawn(move || {
        if let Err(e) = run(RunOptions { config: path, dry_run: false }) {
            error!("{e}");
        }
        alive.store(false, Ordering::Relaxed);
    });
}

// ---------- pasek stanu (tekst powstaje w bieżącym języku) ----------

enum Status {
    Loaded(PathBuf),
    NoFile,
    FileError(String),
    Saved,
    NotSaved(String),
    Error(String),
}

impl Status {
    fn text(&self, t: &T) -> String {
        match self {
            Status::Loaded(p) => format!("{} {}", t.loaded, p.display()),
            Status::NoFile => t.no_file.into(),
            Status::FileError(e) => format!("{}: {e}", t.file_error),
            Status::Saved => t.saved.into(),
            Status::NotSaved(e) => format!("{}: {e}", t.not_saved),
            Status::Error(e) => format!("{}: {e}", t.error_prefix),
        }
    }

    fn is_err(&self) -> bool {
        matches!(self, Status::FileError(_) | Status::NotSaved(_) | Status::Error(_))
    }
}

/// Komunikaty pętli sterowania są po polsku; najczęstsze tłumaczymy na angielski.
fn controller_message(lang: Lang, msg: &str) -> String {
    if lang == Lang::Pl {
        return msg.to_string();
    }
    const MAP: [(&str, &str); 6] = [
        ("nie znaleziono ekranu DeepCool", "DeepCool display not found (VID 3633) — is the case USB cable connected to the motherboard header? Retrying every 3 s"),
        ("ekran połączony: ", "display connected: "),
        ("nie można otworzyć ekranu", "cannot open the display (in use by DeepCool software?)"),
        ("zapis do ekranu nieudany", "write to the display failed (disconnected?) — retrying every 3 s"),
        ("deepctl już działa", "deepctl is already running (another copy holds the display)"),
        ("ustawienia przeładowane", "settings reloaded"),
    ];
    for (pl, en) in MAP {
        if let Some(rest) = msg.strip_prefix(pl) {
            return if en.ends_with(": ") { format!("{en}{rest}") } else { en.to_string() };
        }
    }
    if let Some(m) = msg.strip_prefix("tryb: ") {
        return format!("mode: {m}");
    }
    if let Some(s) = msg.strip_prefix("źródło odczytów: ") {
        return format!("sensor source: {s}");
    }
    msg.to_string()
}

// ---------- aplikacja ----------

struct App {
    path: PathBuf,
    cfg: Config,
    saved: Config,
    status: Status,
    live: Arc<Mutex<Live>>,
    use_live: bool,
    sim_cpu: f64,
    sim_gpu: f64,
    prefs: Prefs,
    prefs_path: PathBuf,
    autostart: bool,
    ctl_alive: Arc<AtomicBool>,
    tray: Option<Tray>,
    hwnd: Hwnd,
    start_hidden: bool,
    first_frame: bool,
    started: std::time::Instant,
    icons: Arc<Mutex<IconsCfg>>,
    lhm: Arc<Mutex<lhmctl::Shared>>,
}

impl App {
    fn new(cc: &eframe::CreationContext, path: PathBuf, start_hidden: bool) -> Self {
        let prefs_path = exe_dir().join("gui.toml");
        let prefs = Prefs::load(&prefs_path);
        let tx = t(prefs.language);
        if !path.exists() {
            let _ = std::fs::write(&path, DEFAULT_TOML);
        }
        let (cfg, status) = match Config::load(&path) {
            Ok(c) if path.exists() => (c, Status::Loaded(path.clone())),
            Ok(c) => (c, Status::NoFile),
            Err(e) => (Config::default(), Status::FileError(e)),
        };
        let live = Arc::new(Mutex::new(Live { cfg: cfg.clone(), generation: 0, readings: None, source: "", fans: vec![] }));
        spawn_live(live.clone(), cc.egui_ctx.clone());
        let icons = Arc::new(Mutex::new(icons_cfg(&prefs)));
        let l2 = live.clone();
        tempicons::spawn(icons.clone(), move || l2.lock().unwrap().readings.clone());
        let lhm = lhmctl::Shared::new(cfg.lhm_url.clone(), cfg.source, prefs.lhm_auto && !start_hidden);
        lhmctl::spawn(lhm.clone(), exe_dir(), cc.egui_ctx.clone());
        let ctl_alive = Arc::new(AtomicBool::new(false));
        spawn_controller(path.clone(), ctl_alive.clone());

        let hwnd: Hwnd = Arc::new(AtomicIsize::new(0));
        let tray = match Tray::new(tx, hwnd.clone(), cc.egui_ctx.clone()) {
            Ok(tr) => Some(tr),
            Err(e) => {
                error!("zasobnik: {e}");
                None
            }
        };
        App {
            path,
            saved: cfg.clone(),
            cfg,
            status,
            live,
            use_live: true,
            sim_cpu: 30.0,
            sim_gpu: 0.0,
            prefs,
            prefs_path,
            autostart: AUTOSTART.is_enabled(&exe_path()),
            ctl_alive,
            tray,
            hwnd,
            start_hidden,
            first_frame: true,
            started: std::time::Instant::now(),
            icons,
            lhm,
        }
    }

    /// Pasek o źródle odczytów: LibreHardwareMonitor (do ustawienia / w trakcie / błąd)
    /// albo tryb zapasowy PawnIO, gdy LHM nie ma.
    fn lhm_banner(&mut self, ui: &mut egui::Ui) {
        let tx = self.t();
        let (state, fb) = {
            let l = self.lhm.lock().unwrap();
            (l.state.clone(), l.fallback.clone())
        };
        let warn = ui.visuals().warn_fg_color;
        let err = ui.visuals().error_fg_color;
        let normal = ui.visuals().text_color();
        #[derive(Clone, Copy, PartialEq)]
        enum B { LhmSetup, LhmRetry, FbSetup, FbRetry, PawnIo, LhmDownload, Folder }
        let lhm_missing = matches!(state, lhmctl::State::NotFound);
        let (title, text, color, buttons): (&str, String, Color32, Vec<B>) = match (&state, &fb) {
            (lhmctl::State::NeedsSetup(p), _) => (tx.lhm_title, tx.lhm_found.replace("{path}", &p.display().to_string()), warn, vec![B::LhmSetup]),
            (lhmctl::State::SettingUp, _) => (tx.lhm_title, tx.lhm_setting_up.into(), warn, vec![]),
            (lhmctl::State::Starting, _) => (tx.lhm_title, tx.lhm_starting.into(), normal, vec![]),
            (lhmctl::State::Error(e), _) => (tx.lhm_title, format!("{}: {e}", tx.error_prefix), err, vec![B::LhmRetry]),
            (_, lhmctl::Fallback::Running) if lhm_missing => (tx.fb_title, tx.fb_running.into(), normal, vec![B::LhmDownload, B::Folder]),
            (_, lhmctl::Fallback::Running) => return,
            (_, lhmctl::Fallback::NoPawnIo) => (tx.fb_title, tx.fb_no_pawnio.into(), warn, vec![B::PawnIo, B::LhmDownload, B::Folder]),
            (_, lhmctl::Fallback::NeedsSetup) => (tx.fb_title, tx.fb_needs_setup.into(), warn, vec![B::FbSetup, B::LhmDownload]),
            (_, lhmctl::Fallback::SettingUp) => (tx.fb_title, tx.fb_setting_up.into(), warn, vec![]),
            (_, lhmctl::Fallback::Starting) => (tx.fb_title, tx.fb_starting.into(), normal, vec![]),
            (_, lhmctl::Fallback::Error(e)) => (tx.fb_title, format!("{}: {e}", tx.error_prefix), err, vec![B::FbRetry, B::LhmDownload]),
            (lhmctl::State::NotFound, lhmctl::Fallback::NotNeeded) => (tx.lhm_title, tx.lhm_missing.into(), warn, vec![B::LhmDownload, B::Folder]),
            _ => return,
        };
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).strong());
            ui.colored_label(color, text);
            ui.horizontal(|ui| {
                for b in buttons {
                    let (label, strong) = match b {
                        B::LhmSetup => (tx.lhm_setup, true),
                        B::LhmRetry | B::FbRetry => (tx.lhm_retry, false),
                        B::FbSetup => (tx.fb_setup, true),
                        B::PawnIo => (tx.pawnio_page, false),
                        B::LhmDownload => (tx.lhm_download, false),
                        B::Folder => (tx.open_folder, false),
                    };
                    let text = if strong { RichText::new(label).strong() } else { RichText::new(label) };
                    if ui.button(text).clicked() {
                        match b {
                            B::LhmSetup | B::LhmRetry => self.lhm.lock().unwrap().req.setup_lhm = true,
                            B::FbSetup | B::FbRetry => self.lhm.lock().unwrap().req.setup_fallback = true,
                            B::PawnIo => open_url("https://pawnio.eu/"),
                            B::LhmDownload => open_url("https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases/latest"),
                            B::Folder => {
                                let _ = std::process::Command::new("explorer").arg(exe_dir()).spawn();
                            }
                        }
                    }
                }
            });
        });
        ui.add_space(6.0);
    }

    fn t(&self) -> &'static T {
        t(self.prefs.language)
    }

    fn save(&mut self) {
        let text = self.cfg.to_toml();
        let res = Config::parse(&text).and_then(|_| std::fs::write(&self.path, text).map_err(|e| e.to_string()));
        match res {
            Ok(()) => {
                self.saved = self.cfg.clone();
                self.status = Status::Saved;
            }
            Err(e) => self.status = Status::NotSaved(e),
        }
    }

    fn save_prefs(&mut self) {
        *self.icons.lock().unwrap() = icons_cfg(&self.prefs);
        if let Err(e) = self.prefs.save(&self.prefs_path) {
            self.status = Status::Error(format!("gui.toml: {e}"));
        }
    }

    fn sync_live_source(&self) {
        let mut l = self.live.lock().unwrap();
        let c = &self.cfg;
        if (l.cfg.source, &l.cfg.lhm_url, &l.cfg.gpu_match, &l.cfg.cpu_fan_match, &l.cfg.cpu_fan_sensor)
            != (c.source, &c.lhm_url, &c.gpu_match, &c.cpu_fan_match, &c.cpu_fan_sensor)
        {
            l.cfg = c.clone();
            l.generation += 1;
        }
    }

    fn steps_ui(&mut self, ui: &mut egui::Ui) {
        let tx = self.t();
        let n = self.cfg.rotation.len();
        let mut action: Option<(usize, i32)> = None; // (krok, -1 w górę / +1 w dół / 0 usuń)
        egui::Grid::new("steps").num_columns(5).spacing([10.0, 8.0]).striped(true).show(ui, |ui| {
            ui.label(RichText::new("#").strong());
            ui.label(RichText::new(tx.col_what).strong());
            ui.label(RichText::new(tx.col_how_long).strong());
            ui.label(RichText::new(tx.col_when).strong());
            ui.label("");
            ui.end_row();
            for (i, s) in self.cfg.rotation.iter_mut().enumerate() {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(22.0, 18.0), Sense::hover());
                ui.painter().rect_filled(rect, 3.0, mode_color(s.mode));
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, format!("{}", i + 1),
                                  FontId::proportional(12.0), Color32::WHITE);

                egui::ComboBox::from_id_salt(("mode", i))
                    .width(250.0)
                    .selected_text(tx.mode(s.mode))
                    .show_ui(ui, |ui| {
                        for m in MODES {
                            ui.selectable_value(&mut s.mode, m, tx.mode(m));
                        }
                    });

                ui.add(egui::DragValue::new(&mut s.seconds).range(1.0..=3600.0).speed(0.5).suffix(" s"));

                ui.horizontal(|ui| {
                    let mut cond = s.min_usage.is_some();
                    let what = if s.mode == Mode::Gpu { "GPU" } else { "CPU" };
                    if ui.checkbox(&mut cond, tx.only_when.replace("{x}", what)).changed() {
                        s.min_usage = cond.then_some(20.0);
                    }
                    match &mut s.min_usage {
                        Some(v) => {
                            ui.add(egui::Slider::new(v, 1.0..=100.0).suffix(" %").integer());
                        }
                        None => {
                            ui.weak(tx.always);
                        }
                    }
                });

                ui.horizontal(|ui| {
                    if ui.add_enabled(i > 0, egui::Button::new("⬆")).on_hover_text(tx.up).clicked() {
                        action = Some((i, -1));
                    }
                    if ui.add_enabled(i + 1 < n, egui::Button::new("⬇")).on_hover_text(tx.down).clicked() {
                        action = Some((i, 1));
                    }
                    if ui.add_enabled(n > 1, egui::Button::new("🗑")).on_hover_text(tx.remove).clicked() {
                        action = Some((i, 0));
                    }
                });
                ui.end_row();
            }
        });
        match action {
            Some((i, 0)) => {
                self.cfg.rotation.remove(i);
            }
            Some((i, d)) => self.cfg.rotation.swap(i, (i as i64 + d as i64) as usize),
            None => {}
        }
        ui.add_space(4.0);
        if ui.button(tx.add_step).clicked() {
            self.cfg.rotation.push(Step { mode: Mode::Cpu, seconds: 10.0, min_usage: None });
        }
    }

    fn timeline_ui(&mut self, ui: &mut egui::Ui, live: Option<&Readings>) {
        let tx = self.t();
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.use_live, tx.use_live);
            if !self.use_live || live.is_none() {
                ui.separator();
                ui.label(tx.sim_cpu);
                ui.add(egui::Slider::new(&mut self.sim_cpu, 0.0..=100.0).suffix(" %").integer());
                ui.label("GPU");
                ui.add(egui::Slider::new(&mut self.sim_gpu, 0.0..=100.0).suffix(" %").integer());
            }
        });
        let r = match live {
            Some(r) if self.use_live => r.clone(),
            _ => Readings { cpu_usage: Some(self.sim_cpu), gpu_usage: Some(self.sim_gpu), ..Default::default() },
        };
        let steps = &self.cfg.rotation;
        let cycle: f64 = steps.iter().map(|s| s.seconds).sum();
        let horizon = (cycle * 2.0).clamp(30.0, 3600.0);
        let tl = rotation::timeline(steps, &r, horizon);

        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::hover());
        let p = ui.painter_at(rect.expand(1.0));
        p.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
        let x = |t: f64| rect.left() + (t / horizon) as f32 * rect.width();
        let mut hovered = None;
        for &(i, start, len) in &tl {
            let seg = egui::Rect::from_min_max(egui::pos2(x(start), rect.top()), egui::pos2(x(start + len), rect.bottom()));
            let m = steps[i].mode;
            p.rect_filled(seg.shrink2(Vec2::new(0.5, 0.0)), 3.0, mode_color(m));
            if seg.width() > 46.0 {
                p.text(seg.center(), Align2::CENTER_CENTER, format!("{} {}", i + 1, tx.mode_short(m)),
                       FontId::proportional(12.5), Color32::WHITE);
            }
            if resp.hover_pos().is_some_and(|h| seg.contains(h)) {
                hovered = Some((i, start, len));
            }
        }
        if let Some((i, start, len)) = hovered {
            resp.on_hover_text(
                tx.step_tip
                    .replace("{n}", &(i + 1).to_string())
                    .replace("{mode}", tx.mode(steps[i].mode))
                    .replace("{start}", &format!("{start:.0}"))
                    .replace("{len}", &format!("{len:.0}")),
            );
        }
        // podziałka
        let (axis, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::hover());
        let tick = [5.0, 10.0, 30.0, 60.0, 120.0, 300.0, 600.0].into_iter().find(|t| horizon / t <= 12.0).unwrap_or(600.0);
        let pa = ui.painter();
        let mut t = 0.0;
        while t <= horizon + 0.01 {
            let xx = axis.left() + (t / horizon) as f32 * axis.width();
            pa.line_segment([egui::pos2(xx, axis.top()), egui::pos2(xx, axis.top() + 4.0)],
                            Stroke::new(1.0_f32, ui.visuals().weak_text_color()));
            let align = if t == 0.0 { Align2::LEFT_TOP } else if t + tick > horizon + 0.01 { Align2::RIGHT_TOP } else { Align2::CENTER_TOP };
            pa.text(egui::pos2(xx, axis.top() + 4.0), align, format!("{t:.0} s"), FontId::proportional(11.0),
                    ui.visuals().weak_text_color());
            t += tick;
        }

        let shown: Vec<String> = steps
            .iter()
            .enumerate()
            .filter(|(i, _)| tl.iter().any(|(j, _, _)| j == i))
            .map(|(i, s)| format!("{} {} {:.0} s", i + 1, tx.mode_short(s.mode), s.seconds))
            .collect();
        let skipped: Vec<String> = (0..steps.len())
            .filter(|i| !tl.iter().any(|(j, _, _)| j == i))
            .map(|i| format!("{}", i + 1))
            .collect();
        let mut msg = format!("{}: {}", tx.shown, shown.join(", "));
        if !skipped.is_empty() {
            msg += &format!("   ·   {}: {}", tx.skipped, skipped.join(", "));
        }
        ui.label(msg);
    }

    fn general_ui(&mut self, ui: &mut egui::Ui, fans: &[FanSensor]) {
        let tx = self.t();
        egui::Grid::new("general").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label(tx.refresh);
            let mut ms = self.cfg.interval_ms as f64;
            if ui.add(egui::Slider::new(&mut ms, 200.0..=5000.0).step_by(100.0).suffix(" ms")).changed() {
                self.cfg.interval_ms = ms as u64;
            }
            ui.end_row();
            ui.label(tx.temp_unit);
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.cfg.fahrenheit, false, "°C");
                ui.radio_value(&mut self.cfg.fahrenheit, true, "°F");
            });
            ui.end_row();
            ui.label(tx.source);
            let label = |s: SourceKind| match s {
                SourceKind::Auto => tx.src_auto,
                SourceKind::Lhm => tx.src_lhm,
                SourceKind::Fallback => tx.src_fallback,
            };
            egui::ComboBox::from_id_salt("source")
                .width(300.0)
                .selected_text(label(self.cfg.source))
                .show_ui(ui, |ui| {
                    for s in [SourceKind::Auto, SourceKind::Lhm, SourceKind::Fallback] {
                        ui.selectable_value(&mut self.cfg.source, s, label(s));
                    }
                });
            ui.end_row();
            ui.label(tx.lhm_addr);
            ui.add(egui::TextEdit::singleline(&mut self.cfg.lhm_url).desired_width(300.0));
            ui.end_row();
            ui.label(tx.gpu_name);
            ui.add(egui::TextEdit::singleline(&mut self.cfg.gpu_match).hint_text(tx.gpu_hint).desired_width(300.0));
            ui.end_row();
            ui.label(tx.lhm_title);
            self.lhm_status_ui(ui);
            ui.end_row();
            ui.label(tx.fb_title);
            self.fallback_status_ui(ui);
            ui.end_row();
            ui.label(tx.fan_name);
            self.fan_ui(ui, fans);
            ui.end_row();
            if self.cfg.cpu_fan_sensor.is_empty() {
                ui.label(tx.fan_match);
                ui.add(egui::TextEdit::singleline(&mut self.cfg.cpu_fan_match).desired_width(300.0));
                ui.end_row();
            }
        });
    }

    fn lhm_status_ui(&mut self, ui: &mut egui::Ui) {
        let tx = self.t();
        let state = self.lhm.lock().unwrap().state.clone();
        ui.horizontal(|ui| {
            match state {
                lhmctl::State::Running { managed: true } => {
                    ui.colored_label(Color32::from_rgb(70, 170, 70), tx.lhm_running_managed);
                }
                lhmctl::State::Running { managed: false } | lhmctl::State::Remote => {
                    ui.colored_label(Color32::from_rgb(70, 170, 70), tx.lhm_running);
                }
                _ => {
                    ui.weak("—");
                }
            }
            if self.lhm.lock().unwrap().task
                && ui.button(tx.lhm_remove).on_hover_text(tx.lhm_remove_tip).clicked()
            {
                self.lhm.lock().unwrap().req.remove_lhm = true;
            }
        });
    }

    fn fallback_status_ui(&mut self, ui: &mut egui::Ui) {
        let tx = self.t();
        let (fb, has_task) = {
            let l = self.lhm.lock().unwrap();
            (l.fallback.clone(), l.fallback_task)
        };
        ui.horizontal(|ui| {
            match fb {
                lhmctl::Fallback::Running => {
                    ui.colored_label(Color32::from_rgb(70, 170, 70), tx.fb_status_running);
                }
                lhmctl::Fallback::NotNeeded => {
                    ui.weak(tx.fb_status_idle);
                }
                lhmctl::Fallback::NoPawnIo => {
                    ui.weak(tx.fb_status_no_pawnio);
                }
                _ => {
                    ui.weak("—");
                }
            }
            if has_task && ui.button(tx.fb_remove).on_hover_text(tx.fb_remove_tip).clicked() {
                self.lhm.lock().unwrap().req.remove_fallback = true;
            }
        });
    }

    /// Wybór konkretnego czujnika obrotów (lista z LHM) albo „automatycznie” po nazwie.
    fn fan_ui(&mut self, ui: &mut egui::Ui, fans: &[FanSensor]) {
        let tx = self.t();
        let item = |f: &FanSensor| match f.rpm {
            Some(v) => format!("{}   {v:.0} rpm", f.label()),
            None => f.label(),
        };
        let sel = &mut self.cfg.cpu_fan_sensor;
        let selected = if sel.is_empty() {
            tx.fan_auto.to_string()
        } else {
            fans.iter().find(|f| f.id == *sel).map(item).unwrap_or_else(|| format!("{sel}  ({})", tx.fan_missing))
        };
        ui.vertical(|ui| {
            egui::ComboBox::from_id_salt("fan").width(420.0).selected_text(selected).show_ui(ui, |ui| {
                ui.selectable_value(sel, String::new(), tx.fan_auto);
                for f in fans {
                    ui.selectable_value(sel, f.id.clone(), item(f)).on_hover_text(&f.id);
                }
            });
            if fans.is_empty() {
                ui.weak(tx.fan_need_lhm);
            }
        });
    }

    /// Ustawienia aplikacji — zapisywane od razu, bez przycisku „Zapisz”.
    fn app_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let tx = self.t();
        egui::Grid::new("app").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label(tx.language);
            ui.horizontal(|ui| {
                let before = self.prefs.language;
                ui.selectable_value(&mut self.prefs.language, Lang::Pl, "Polski");
                ui.selectable_value(&mut self.prefs.language, Lang::En, "English");
                if self.prefs.language != before {
                    let tx = self.t();
                    *self.icons.lock().unwrap() = icons_cfg(&self.prefs);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Title(tx.window_title.into()));
                    if let Some(tr) = &self.tray {
                        tr.set_texts(tx);
                    }
                    self.save_prefs();
                }
            });
            ui.end_row();
            ui.label("");
            let mut on = self.autostart;
            if ui.checkbox(&mut on, tx.autostart).on_hover_text(tx.autostart_tip).changed() {
                match AUTOSTART.set(&exe_path(), on) {
                    Ok(()) => self.autostart = AUTOSTART.is_enabled(&exe_path()),
                    Err(e) => self.status = Status::Error(format!("autostart: {e}")),
                }
            }
            ui.end_row();
            ui.label("");
            if ui.add_enabled(self.tray.is_some(), egui::Checkbox::new(&mut self.prefs.close_to_tray, tx.close_to_tray)).changed() {
                self.save_prefs();
            }
            ui.end_row();
            ui.label(tx.tray_temps);
            let mut changed = false;
            ui.vertical(|ui| {
                for (name, ic) in [(tx.tray_temp_cpu, &mut self.prefs.tray_cpu), (tx.tray_temp_gpu, &mut self.prefs.tray_gpu)] {
                    ui.horizontal(|ui| {
                        changed |= ui.checkbox(&mut ic.show, name).changed();
                        ui.add_enabled_ui(ic.show, |ui| {
                            changed |= ui.color_edit_button_srgb(&mut ic.color).changed();
                            ui.weak(tx.tray_color);
                        });
                    });
                }
                ui.weak(tx.tray_temps_hint);
            });
            if changed {
                self.save_prefs();
            }
            ui.end_row();
        });
    }

    fn window_events(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.hwnd.load(Ordering::Relaxed) == 0 {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = frame.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    self.hwnd.store(w.hwnd.get(), Ordering::Relaxed);
                }
            }
        }
        let to_tray = self.tray.is_some() && self.prefs.close_to_tray;
        // eframe pokazuje okno po pierwszej klatce (epi_integration: set_visible(true)),
        // więc przy starcie schowanym chowamy je w każdej klatce przez pierwsze 1,5 s.
        if self.start_hidden && self.tray.is_some() {
            if self.first_frame {
                self.first_frame = false;
                self.started = std::time::Instant::now();
            }
            if self.started.elapsed() < Duration::from_millis(1500) {
                tray::hide_window(&self.hwnd);
                ctx.request_repaint_after(Duration::from_millis(50));
            } else {
                self.start_hidden = false;
                deepctl::info!("okno schowane w zasobniku (start z --tray)");
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) && to_tray {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            tray::hide_window(&self.hwnd);
        }
        if to_tray && ctx.input(|i| i.viewport().minimized == Some(true)) {
            tray::hide_window(&self.hwnd);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.window_events(ctx, frame);
        self.sync_live_source();
        let tx = self.t();
        let (readings, source, fans) = {
            let l = self.live.lock().unwrap();
            (l.readings.clone(), l.source, l.fans.clone())
        };
        {
            let mut l = self.lhm.lock().unwrap();
            l.lhm_url = self.saved.lhm_url.clone();
            l.source = self.saved.source;
            l.lhm_answers = readings.is_some() && source == "LibreHardwareMonitor";
            if l.declined {
                l.declined = false;
                l.auto_setup = false;
                drop(l);
                if self.prefs.lhm_auto {
                    self.prefs.lhm_auto = false;
                    self.save_prefs();
                }
            }
        }
        let dirty = self.cfg != self.saved;
        let alive = self.ctl_alive.load(Ordering::Relaxed);

        egui::TopBottomPanel::bottom("bar").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(dirty, egui::Button::new(RichText::new(tx.save).strong())).clicked() {
                    self.save();
                }
                if ui.add_enabled(dirty, egui::Button::new(tx.revert)).clicked() {
                    self.cfg = self.saved.clone();
                }
                if ui.button(tx.defaults).on_hover_text(tx.defaults_tip).clicked() {
                    self.cfg = Config::parse(DEFAULT_TOML).unwrap_or_default();
                }
                ui.separator();
                if dirty {
                    ui.colored_label(ui.visuals().warn_fg_color, tx.unsaved);
                } else {
                    let c = if self.status.is_err() { ui.visuals().error_fg_color } else { ui.visuals().text_color() };
                    ui.colored_label(c, self.status.text(tx));
                }
            });
            ui.add_space(6.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(tx.heading);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (color, text) = if !alive {
                            if ui.button(tx.restart).clicked() {
                                spawn_controller(self.path.clone(), self.ctl_alive.clone());
                            }
                            (ui.visuals().error_fg_color, tx.ctl_stopped)
                        } else if display_connected() {
                            (Color32::from_rgb(70, 170, 70), tx.ctl_running)
                        } else {
                            (ui.visuals().warn_fg_color, tx.ctl_waiting)
                        };
                        ui.colored_label(color, text);
                        let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                        ui.painter().circle_filled(dot.center(), 5.0, color);
                    });
                });
                // ostatni komunikat sterowania (np. „ekran połączony…”, „nie znaleziono ekranu…”)
                ui.weak(controller_message(self.prefs.language, &last_log()));
                ui.add_space(4.0);
                self.lhm_banner(ui);
                ui.label(tx.intro);
                ui.add_space(8.0);
                self.steps_ui(ui);

                ui.add_space(14.0);
                ui.heading(tx.cycle_heading);
                self.timeline_ui(ui, readings.as_ref());

                ui.add_space(14.0);
                ui.heading(tx.readings_heading);
                match &readings {
                    Some(r) => ui.label(format!("[{source}]  {}", fmt_readings(tx, r))),
                    None => ui.weak(tx.waiting),
                };

                ui.add_space(14.0);
                egui::CollapsingHeader::new(RichText::new(tx.app_heading).heading())
                    .default_open(true)
                    .show(ui, |ui| self.app_ui(ui, ctx));
                egui::CollapsingHeader::new(RichText::new(tx.general_heading).heading())
                    .default_open(false)
                    .show(ui, |ui| self.general_ui(ui, &fans));
            });
        });
    }
}

fn open_url(url: &str) {
    let _ = std::process::Command::new("explorer").arg(url).spawn();
}

fn icons_cfg(p: &Prefs) -> IconsCfg {
    IconsCfg { cpu: p.tray_cpu, gpu: p.tray_gpu, no_reading: t(p.language).no_reading }
}

// ---------- start ----------

/// Gdy aplikacja już działa (trzyma blokadę), pokaż jej okno i zakończ tę kopię.
fn activate_running_instance() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW};
    let lock_path = exe_dir().join("deepctl.lock");
    let busy = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map(|f| match f.try_lock() {
            Ok(()) => {
                let _ = f.unlock();
                false
            }
            Err(_) => true,
        })
        .unwrap_or(false);
    if !busy {
        return false;
    }
    for title in [t(Lang::Pl).window_title, t(Lang::En).window_title] {
        let w: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        let h = unsafe { FindWindowW(std::ptr::null(), w.as_ptr()) };
        if !h.is_null() {
            unsafe {
                ShowWindow(h, SW_RESTORE);
                ShowWindow(h, SW_SHOW);
                SetForegroundWindow(h);
            }
            return true;
        }
    }
    false // blokadę trzyma deepctl-bg.exe lub konsola — okno pokaże ten stan
}

fn main() -> eframe::Result {
    let mut start_hidden = false;
    let mut path = exe_dir().join("config.toml");
    for a in std::env::args().skip(1) {
        if a == "--tray" {
            start_hidden = true;
        } else {
            path = PathBuf::from(a);
        }
    }
    if activate_running_instance() {
        return Ok(());
    }
    let _ = log_to_file(&exe_dir().join("deepctl.log"));

    let lang = Prefs::load(&exe_dir().join("gui.toml")).language;
    let (rgba, n) = tray::icon_rgba();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(t(lang).window_title)
            .with_icon(Arc::new(egui::IconData { rgba, width: n, height: n }))
            .with_inner_size([900.0, 700.0])
            .with_min_inner_size([700.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native("deepctl-app", options, Box::new(move |cc| Ok(Box::new(App::new(cc, path, start_hidden)))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_messages_translate() {
        assert_eq!(controller_message(Lang::En, "ekran połączony: CH270 DIGITAL (0016)"),
                   "display connected: CH270 DIGITAL (0016)");
        assert!(controller_message(Lang::En, "nie znaleziono ekranu DeepCool (VID 3633) — x").starts_with("DeepCool display not found"));
        assert_eq!(controller_message(Lang::En, "tryb: gpu"), "mode: gpu");
        assert_eq!(controller_message(Lang::Pl, "tryb: gpu"), "tryb: gpu");
        assert_eq!(controller_message(Lang::En, "coś innego"), "coś innego");
    }
}
