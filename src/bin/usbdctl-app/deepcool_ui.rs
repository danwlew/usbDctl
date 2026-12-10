//! The DeepCool tab (rotation editor, live readings, fan choice), the device
//! tabs on top of the window and the PawnIO part of the sensors section.

use crate::i18n::Lang;
use crate::lhmctl::Action;
use crate::{App, View};
use eframe::egui::{self, Color32, Sense, Vec2};
use std::sync::atomic::Ordering;
use usbdctl::deepcool::protocol::{Mode, Readings};
use usbdctl::deepcool::{self, GameValue, Step, rotation};
use usbdctl::stats::Stats;

const OK: Color32 = Color32::from_rgb(90, 200, 120);
const WARN: Color32 = Color32::from_rgb(240, 170, 60);
const BAD: Color32 = Color32::from_rgb(230, 90, 90);
const IDLE: Color32 = Color32::from_rgb(130, 130, 130);

const MODES: [Mode; 8] =
    [Mode::Cpu, Mode::CpuFan, Mode::CpuUsage, Mode::CpuPower, Mode::Gpu, Mode::GpuUsage, Mode::Fps, Mode::Test];

fn mode_name(lang: Lang, m: Mode) -> &'static str {
    let pl = lang == Lang::Pl;
    match m {
        Mode::Cpu => if pl { "CPU: temp., moc, użycie, zegar" } else { "CPU: temp, power, load, clock" },
        Mode::CpuFan => if pl { "CPU + wentylator" } else { "CPU + fan" },
        Mode::Gpu => if pl { "GPU: temp., moc, użycie, zegar" } else { "GPU: temp, power, load, clock" },
        Mode::Fps => if pl { "Gra w sekcji PSU" } else { "Game in the PSU section" },
        Mode::Test => if pl { "Test (wszystkie segmenty)" } else { "Test (all segments)" },
        Mode::CpuUsage => if pl { "CPU: użycie (beta: AK, AG, CH360…)" } else { "CPU: usage (beta: AK, AG, CH360…)" },
        Mode::CpuPower => if pl { "CPU: moc (beta: LS, LP)" } else { "CPU: power (beta: LS, LP)" },
        Mode::GpuUsage => if pl { "GPU: użycie (beta: AK, AG, CH360…)" } else { "GPU: usage (beta: AK, AG, CH360…)" },
    }
}

fn game_value_name(lang: Lang, v: GameValue) -> &'static str {
    let pl = lang == Lang::Pl;
    match v {
        GameValue::None => if pl { "— (puste)" } else { "— (empty)" },
        GameValue::Fps => "FPS",
        GameValue::Low1 => "FPS 1% low",
        GameValue::Frametime => if pl { "czas klatki [ms]" } else { "frame time [ms]" },
        GameValue::GpuBusy => "GPU Busy [ms]",
        GameValue::GpuBusyPct => if pl { "GPU Busy [% klatki]" } else { "GPU Busy [% of frame]" },
        GameValue::Clock => if pl { "aktualna godzina (GGMM, zawsze)" } else { "current time (HHMM, always)" },
    }
}

fn mode_color(m: Mode) -> Color32 {
    match m {
        Mode::Cpu => Color32::from_rgb(58, 160, 224),
        Mode::CpuFan => Color32::from_rgb(40, 190, 170),
        Mode::Gpu => Color32::from_rgb(125, 192, 42),
        Mode::Fps => Color32::from_rgb(214, 84, 196),
        Mode::Test => Color32::from_rgb(150, 150, 150),
        Mode::CpuUsage => Color32::from_rgb(90, 120, 230),
        Mode::CpuPower => Color32::from_rgb(230, 140, 60),
        Mode::GpuUsage => Color32::from_rgb(170, 210, 80),
    }
}

fn dot(ui: &mut egui::Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 5.0, color);
}

impl App {
    /// "Trofeo Vision | DeepCool" with a status dot each.
    pub(crate) fn view_tabs(&mut self, ui: &mut egui::Ui) {
        let panel = if !self.controller_alive() {
            BAD
        } else if self.status.connected.load(Ordering::SeqCst) {
            OK
        } else {
            IDLE
        };
        let live = self.status.deepcool.lock().map(|l| l.clone()).unwrap_or_default();
        let dc = if !self.cfg.deepcool.enabled {
            IDLE
        } else if live.connected.is_some() {
            OK
        } else if !live.error.is_empty() {
            BAD
        } else {
            IDLE
        };
        ui.horizontal(|ui| {
            for (view, name, color) in [(View::Panel, "Trofeo Vision", panel), (View::DeepCool, "DeepCool", dc)] {
                dot(ui, color);
                let text = egui::RichText::new(name).size(16.0);
                if ui.selectable_label(self.view == view, text).clicked() {
                    self.view = view;
                }
                ui.add_space(12.0);
            }
        });
    }

    pub(crate) fn deepcool_ui(&mut self, ui: &mut egui::Ui, stats: &Option<Stats>) {
        let lang = self.prefs.language;
        let l = |pl: &'static str, en: &'static str| if lang == Lang::Pl { pl } else { en };
        let live = self.status.deepcool.lock().map(|l| l.clone()).unwrap_or_default();

        ui.horizontal(|ui| {
            ui.heading("DeepCool DIGITAL");
            let models: Vec<String> = deepcool::families::MODELS
                .iter()
                .map(|m| format!("{}{}", m.name, if m.family.beta() { "  (beta)" } else { "" }))
                .collect();
            ui.label(l("obsługiwane ekrany", "supported displays")).on_hover_text(models.join("
"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (color, text) = match (&live.connected, self.cfg.deepcool.enabled, live.error.is_empty()) {
                    (_, false, _) => (IDLE, l("wyłączony", "off")),
                    (Some(_), _, _) => (OK, l("połączony", "connected")),
                    (None, _, false) => (BAD, l("błąd", "error")),
                    (None, _, true) => (IDLE, l("nie podłączony", "not plugged in")),
                };
                ui.label(text);
                dot(ui, color);
            });
        });
        match (&live.connected, live.mode) {
            (Some(label), Some(m)) => {
                ui.weak(format!("{label} - {} {}: {}", l("krok", "step"), live.step + 1, mode_name(lang, m)));
                if live.beta {
                    ui.colored_label(WARN, l(
                        "Beta: ten ekran obsługujemy według publicznej dokumentacji protokołu, bez testu na sprzęcie. Daj znać, czy wszystko się zgadza.",
                        "Beta: this display is supported from public protocol documentation, untested on hardware. Please report whether it shows the right values.",
                    ));
                }
            }
            _ if !live.error.is_empty() => {
                ui.colored_label(BAD, &live.error);
            }
            _ => {
                ui.weak(l(
                    "Ekran obudowy łączy się kablem USB z płytą główną. Nie potrzebuje sterownika ani programu DeepCool (zamknij go).",
                    "The case display connects to a motherboard USB header. It needs no driver and no DeepCool software (close it).",
                ));
            }
        }
        ui.separator();

        let shown = stats.as_ref().map(|s| deepcool::readings(s, &self.cfg.deepcool)).unwrap_or_default();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.columns(2, |cols| {
                self.dc_settings_ui(&mut cols[0], stats);
                readings_ui(&mut cols[1], lang, &shown, self.cfg.deepcool.fahrenheit);
            });
            ui.add_space(8.0);
            self.dc_rotation_ui(ui, &shown);
        });
    }

    fn dc_settings_ui(&mut self, ui: &mut egui::Ui, stats: &Option<Stats>) {
        let lang = self.prefs.language;
        let l = |pl: &'static str, en: &'static str| if lang == Lang::Pl { pl } else { en };
        let d = &mut self.cfg.deepcool;
        ui.strong(l("Ustawienia", "Settings"));
        ui.checkbox(&mut d.enabled, l("Steruj ekranem DeepCool", "Drive the DeepCool display"));
        ui.checkbox(&mut d.alarm, l("Alarm przy CPU ≥ 90 °C (beta: AK, AG, LS)", "Alarm at CPU ≥ 90 °C (beta: AK, AG, LS)"));
        egui::Grid::new("dc_settings").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label(l("Odświeżanie [ms]", "Refresh [ms]"));
            ui.add(egui::Slider::new(&mut d.interval_ms, 200..=5000).step_by(100.0));
            ui.end_row();
            ui.label(l("Jednostka", "Unit"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut d.fahrenheit, false, "°C");
                ui.selectable_value(&mut d.fahrenheit, true, "°F");
            });
            ui.end_row();
            ui.label(l("Wentylator CPU", "CPU fan"));
            let fans: Vec<(String, String, f32)> = stats
                .as_ref()
                .map(|s| deepcool::fans(s).into_iter().map(|f| (f.id.clone(), format!("{} - {}", f.hardware, f.name), f.value)).collect())
                .unwrap_or_default();
            let by_name = format!("{} \"{}\"", l("według nazwy", "by name"), d.cpu_fan_match);
            let current = if d.cpu_fan_sensor.is_empty() {
                by_name.clone()
            } else {
                fans.iter()
                    .find(|f| f.0 == d.cpu_fan_sensor)
                    .map(|f| f.1.clone())
                    .unwrap_or_else(|| format!("{} ({})", d.cpu_fan_sensor, l("brak odczytu", "no reading")))
            };
            egui::ComboBox::from_id_salt("dc_fan").selected_text(current).width(260.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut d.cpu_fan_sensor, String::new(), by_name);
                for (id, label, rpm) in &fans {
                    ui.selectable_value(&mut d.cpu_fan_sensor, id.clone(), format!("{label}  {rpm:.0} rpm"));
                }
            });
            ui.end_row();
            if d.cpu_fan_sensor.is_empty() {
                ui.label(l("Fragment nazwy", "Name contains"));
                ui.text_edit_singleline(&mut d.cpu_fan_match);
                ui.end_row();
            }
        });
        if stats.as_ref().is_some_and(|s| !s.lhm) {
            ui.weak(l(
                "Obroty wentylatorów podaje tylko LibreHardwareMonitor (sekcja Czujniki po prawej).",
                "Fan speeds come only from LibreHardwareMonitor (Sensors section on the right).",
            ));
        }
    }

    fn dc_rotation_ui(&mut self, ui: &mut egui::Ui, shown: &Readings) {
        let lang = self.prefs.language;
        let l = |pl: &'static str, en: &'static str| if lang == Lang::Pl { pl } else { en };
        ui.strong(l("Rotacja trybów", "Mode rotation"));
        ui.weak(l(
            "Kroki są pokazywane po kolei. Próg obciążenia: krok pojawia się tylko, gdy użycie CPU (dla GPU: użycie GPU) jest co najmniej takie.",
            "Steps are shown in turn. Load threshold: the step shows only while CPU usage (GPU usage for a GPU step) is at least this.",
        ));
        let steps = &mut self.cfg.deepcool.rotation;
        let gpu_names: Vec<String> = shown.gpus.iter().map(|g| g.name.clone()).collect();
        let gpu_col = gpu_names.len() > 1 || steps.iter().any(|s| !s.gpu.is_empty());
        let mut action: Option<(usize, i32)> = None; // (index, -1 up / 1 down / 0 delete)
        egui::Grid::new("dc_steps").num_columns(6).spacing([10.0, 6.0]).striped(true).show(ui, |ui| {
            ui.label("#");
            ui.label(l("Tryb", "Mode"));
            ui.label(l("Czas [s]", "Time [s]"));
            ui.label(l("Tylko przy obciążeniu", "Only under load"));
            if gpu_col {
                ui.label(l("Karta", "GPU")).on_hover_text(l(
                    "Kilka kroków GPU z różnymi kartami = sekwencja multi-GPU.",
                    "Several GPU steps with different GPUs = a multi-GPU sequence.",
                ));
            }
            ui.label("");
            ui.end_row();
            let n = steps.len();
            for (i, s) in steps.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(10.0, 14.0), Sense::hover());
                    ui.painter().rect_filled(r, 2.0, mode_color(s.mode));
                    ui.label(format!("{}", i + 1));
                });
                egui::ComboBox::from_id_salt(("dc_mode", i)).selected_text(mode_name(lang, s.mode)).width(230.0).show_ui(ui, |ui| {
                    for m in MODES {
                        ui.selectable_value(&mut s.mode, m, mode_name(lang, m));
                    }
                });
                ui.add(egui::DragValue::new(&mut s.seconds).range(0.5..=3600.0).speed(0.5).max_decimals(1));
                ui.horizontal(|ui| {
                    let mut on = s.min_usage.is_some();
                    let what = if matches!(s.mode, Mode::Gpu | Mode::GpuUsage | Mode::Fps) { "GPU" } else { "CPU" };
                    if ui.checkbox(&mut on, format!("{what} ≥")).changed() {
                        s.min_usage = on.then_some(20.0);
                    }
                    if let Some(v) = s.min_usage.as_mut() {
                        ui.add(egui::DragValue::new(v).range(1.0..=100.0).suffix(" %"));
                    }
                });
                if gpu_col {
                    if matches!(s.mode, Mode::Gpu | Mode::GpuUsage | Mode::Fps) {
                        let auto = l("wybrana (czujniki)", "chosen (sensors)");
                        let text = if s.gpu.is_empty() { auto.to_string() } else { s.gpu.clone() };
                        egui::ComboBox::from_id_salt(("dc_gpu", i)).selected_text(text).width(190.0).show_ui(ui, |ui| {
                            ui.selectable_value(&mut s.gpu, String::new(), auto);
                            for n in &gpu_names {
                                ui.selectable_value(&mut s.gpu, n.clone(), n);
                            }
                        });
                    } else {
                        ui.label("");
                    }
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(i > 0, egui::Button::new("⏶").small()).clicked() {
                        action = Some((i, -1));
                    }
                    if ui.add_enabled(i + 1 < n, egui::Button::new("⏷").small()).clicked() {
                        action = Some((i, 1));
                    }
                    if ui.add_enabled(n > 1, egui::Button::new("🗑").small()).on_hover_text(l("Usuń", "Remove")).clicked() {
                        action = Some((i, 0));
                    }
                });
                ui.end_row();
            }
        });
        match action {
            Some((i, 0)) => {
                steps.remove(i);
            }
            Some((i, -1)) => steps.swap(i, i - 1),
            Some((i, _)) => steps.swap(i, i + 1),
            None => {}
        }
        if self.cfg.deepcool.rotation.iter().any(|s| s.mode == Mode::Fps) {
            if self.cfg.game_fps {
                ui.weak(l(
                    "Krok gry pojawia się tylko wtedy, gdy PresentMon mierzy grę.",
                    "The game step shows only while PresentMon measures a game.",
                ));
            } else {
                ui.colored_label(WARN, l(
                    "Krok gry wymaga pomiaru FPS: włącz go w sekcji „FPS w grach (PresentMon)” po prawej.",
                    "The game step needs FPS measuring: turn it on in \"Game FPS (PresentMon)\" on the right.",
                ));
            }
        }
        let steps = &mut self.cfg.deepcool.rotation;
        if ui.button(l("+ Dodaj krok", "+ Add step")).clicked() {
            steps.push(Step { mode: Mode::Cpu, seconds: 10.0, min_usage: None, gpu: String::new() });
        }
        self.dc_game_fields_ui(ui);

        // Timeline of the next minute, from live readings or simulated load.
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.strong(l("Podgląd najbliższej minuty", "The next minute"));
            let mut sim = self.dc_sim.is_some();
            if ui.checkbox(&mut sim, l("symuluj obciążenie", "simulate load")).changed() {
                self.dc_sim = sim.then_some((50.0, 50.0));
            }
            if let Some((cpu, gpu)) = self.dc_sim.as_mut() {
                ui.add(egui::Slider::new(cpu, 0.0..=100.0).text("CPU %"));
                ui.add(egui::Slider::new(gpu, 0.0..=100.0).text("GPU %"));
            }
        });
        let r = match self.dc_sim {
            Some((cpu, gpu)) => {
                let mut r = Readings { cpu_usage: Some(cpu), gpu_usage: Some(gpu), ..shown.clone() };
                r.gpus.iter_mut().for_each(|g| g.usage = Some(gpu));
                r
            }
            None => shown.clone(),
        };
        let steps = &self.cfg.deepcool.rotation;
        let horizon = 60.0;
        let segs = rotation::timeline(steps, &r, horizon);
        let width = ui.available_width().min(900.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 3.0, ui.visuals().extreme_bg_color);
        let x = |t: f64| rect.left() + (t / horizon) as f32 * rect.width();
        let mut hover = None;
        for (i, start, len) in &segs {
            let seg = egui::Rect::from_min_max(egui::pos2(x(*start), rect.top()), egui::pos2(x(start + len), rect.bottom()));
            let m = steps[*i].mode;
            p.rect_filled(seg.shrink2(Vec2::new(0.5, 0.0)), 2.0, mode_color(m));
            if seg.width() > 18.0 {
                p.text(seg.center(), egui::Align2::CENTER_CENTER, format!("{}", i + 1), egui::FontId::proportional(13.0), Color32::BLACK);
            }
            if resp.hover_pos().is_some_and(|h| seg.contains(h)) {
                hover = Some(format!("{} {}: {} ({len:.0} s)", l("krok", "step"), i + 1, mode_name(lang, m)));
            }
        }
        if let Some(h) = hover {
            resp.on_hover_text(h);
        }
        ui.horizontal(|ui| {
            ui.weak("0 s");
            ui.add_space(width - 60.0);
            ui.weak("60 s");
        });
    }

    /// Which game reading goes into which field of the PSU section.
    fn dc_game_fields_ui(&mut self, ui: &mut egui::Ui) {
        let lang = self.prefs.language;
        let l = |pl: &'static str, en: &'static str| if lang == Lang::Pl { pl } else { en };
        ui.add_space(8.0);
        ui.strong(l("Sekcja PSU w kroku gry", "PSU section in the game step"));
        let g = &mut self.cfg.deepcool.game;
        let fields: [(&str, &str, &mut GameValue); 4] = [
            ("°C", l("pole temperatury, z ułamkiem", "temperature field, with a fraction"), &mut g.temp),
            ("W", l("pole mocy, liczba całkowita", "power field, whole number"), &mut g.power),
            ("%", l("pole użycia, 0–100", "usage field, 0-100"), &mut g.usage),
            ("RPM", l("pole wentylatora, liczba całkowita", "fan field, whole number"), &mut g.fan),
        ];
        egui::Grid::new("dc_game_fields").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            for (unit, hint, value) in fields {
                ui.label(unit).on_hover_text(hint);
                egui::ComboBox::from_id_salt(("dc_game", unit))
                    .selected_text(game_value_name(lang, *value))
                    .show_ui(ui, |ui| {
                        for v in GameValue::ALL {
                            ui.selectable_value(value, v, game_value_name(lang, v));
                        }
                    });
                ui.end_row();
            }
        });
        let g = self.cfg.deepcool.game;
        let busy = [g.temp, g.power, g.usage, g.fan].iter().any(|v| matches!(v, GameValue::GpuBusy | GameValue::GpuBusyPct));
        if busy && !self.lhm.state().helper_fps {
            ui.colored_label(WARN, l(
                "GPU Busy wymaga uprawnień administratora: włącz pomocnika administratora w sekcji czujników po prawej (bez niego pole jest puste).",
                "GPU Busy needs administrator rights: enable the administrator helper in the sensors section on the right (without it the field stays empty).",
            ));
        }
        ui.weak(l(
            "GPU Busy [% klatki] bliskie 100 znaczy, że grę ogranicza karta graficzna; niskie — procesor lub limit klatek.",
            "GPU Busy [% of frame] near 100 means the graphics card limits the game; low means the CPU or a frame cap.",
        ));
    }

    /// Which GPU the screens show, and which LHM sensor gives each main reading.
    pub(crate) fn sensor_choice_ui(&mut self, ui: &mut egui::Ui, stats: &Option<Stats>) {
        let lang = self.prefs.language;
        let l = |pl: &'static str, en: &'static str| if lang == Lang::Pl { pl } else { en };
        let Some(s) = stats.as_ref() else { return };
        ui.add_space(6.0);
        ui.strong(l("Karta graficzna i czujniki", "Graphics card and sensors"));
        let c = &mut self.cfg.sensors;
        ui.horizontal(|ui| {
            ui.label("GPU");
            let auto = l("auto (karta z największą pamięcią)", "auto (the card with the most memory)");
            let text = if c.gpu.is_empty() { auto.to_string() } else { c.gpu.clone() };
            egui::ComboBox::from_id_salt("sensors_gpu").selected_text(text).width(220.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut c.gpu, String::new(), auto);
                for g in &s.gpus {
                    let t = g.temp.map_or("—".into(), |t| format!("{t:.0} °C"));
                    ui.selectable_value(&mut c.gpu, g.name.clone(), format!("{}  ({:.0} %, {t})", g.name, g.load));
                }
            });
        });
        if let Some(g) = &s.gpu {
            if g.temp.is_none() {
                ui.colored_label(WARN, l(
                    "Ta karta nie podaje temperatury do Windows: uruchom LibreHardwareMonitor albo wskaż czujnik niżej.",
                    "This card gives Windows no temperature: run LibreHardwareMonitor or pick a sensor below.",
                ));
            }
        }
        egui::CollapsingHeader::new(l("Który czujnik to co", "Which sensor is what")).id_salt("sensor_map").show(ui, |ui| {
            if s.lhm_sensors.is_empty() {
                ui.weak(l("Wybór czujników wymaga LibreHardwareMonitor.", "Picking sensors needs LibreHardwareMonitor."));
                return;
            }
            let c = &mut self.cfg.sensors;
            let gpu = s.gpu.as_ref();
            let rows: [(&str, &str, &mut String, Option<f32>, &str); 5] = [
                (l("Temperatura CPU", "CPU temperature"), "temperature", &mut c.cpu_temp, s.cpu_temp, "°C"),
                (l("Moc CPU", "CPU power"), "power", &mut c.cpu_power, s.cpu_power_w, "W"),
                (l("Temperatura GPU", "GPU temperature"), "temperature", &mut c.gpu_temp, gpu.and_then(|g| g.temp), "°C"),
                (l("Moc GPU", "GPU power"), "power", &mut c.gpu_power, gpu.and_then(|g| g.power_w), "W"),
                (l("Zegar GPU", "GPU clock"), "clock", &mut c.gpu_clock, gpu.and_then(|g| g.clock_mhz), "MHz"),
            ];
            egui::Grid::new("sensor_map_grid").num_columns(3).spacing([8.0, 4.0]).show(ui, |ui| {
                for (label, kind, id, now, unit) in rows {
                    ui.label(label);
                    let auto = l("auto", "auto");
                    let text = match s.sensor(id) {
                        _ if id.is_empty() => auto.to_string(),
                        Some(x) => format!("{} › {}", x.hardware, x.name),
                        None => format!("{id} ({})", l("brak", "missing")),
                    };
                    egui::ComboBox::from_id_salt(("sensor_map", label)).selected_text(text).width(200.0).show_ui(ui, |ui| {
                        ui.selectable_value(id, String::new(), auto);
                        for x in s.lhm_sensors.iter().filter(|x| x.kind.eq_ignore_ascii_case(kind)) {
                            let t = format!("{} › {}  ({:.0} {})", x.hardware, x.name, x.value, x.unit);
                            ui.selectable_value(id, x.id.clone(), t);
                        }
                    });
                    ui.label(now.map_or("—".into(), |v| format!("{v:.0} {unit}")));
                    ui.end_row();
                }
            });
        });
    }

    /// The elevated helper: CPU temperature and power through PawnIO when
    /// LibreHardwareMonitor is not used, and GPU busy in games.
    pub(crate) fn pawnio_ui(&mut self, ui: &mut egui::Ui, stats: &Option<Stats>) {
        let lang = self.prefs.language;
        let l = |pl: &'static str, en: &'static str| if lang == Lang::Pl { pl } else { en };
        let st = self.lhm.state();
        ui.add_space(6.0);
        ui.strong(l("Pomocnik administratora (PawnIO, GPU Busy)", "Administrator helper (PawnIO, GPU Busy)"));
        ui.weak(l(
            "usbdctl-sensors.exe z uprawnieniami administratora: temperatura i moc CPU przez sterownik PawnIO, gdy LibreHardwareMonitor nie działa, oraz GPU Busy w grach.",
            "usbdctl-sensors.exe with administrator rights: CPU temperature and power through the PawnIO driver while LibreHardwareMonitor is not running, and GPU Busy in games.",
        ));
        if !st.pawnio {
            ui.label(l("Sterownik PawnIO nie jest zainstalowany (bez niego pomocnik daje tylko GPU Busy).", "The PawnIO driver is not installed (without it the helper gives GPU Busy only)."));
            ui.hyperlink_to(l("Pobierz PawnIO (pawnio.eu)", "Get PawnIO (pawnio.eu)"), "https://pawnio.eu/");
        }
        if st.helper_fps {
            ui.colored_label(OK, l("Pomocnik mierzy FPS z GPU Busy.", "The helper measures FPS with GPU Busy."));
        }
        let lhm_on = stats.as_ref().is_some_and(|s| s.lhm);
        match &st.pawnio_helper {
            Some(_) if !st.pawnio => {
                ui.colored_label(OK, l("Pomocnik działa.", "The helper is running."));
            }
            Some(Ok(true)) if lhm_on => {
                ui.colored_label(OK, l("Działa (teraz odczyty biorę z LHM).", "Running (readings come from LHM now)."));
            }
            Some(Ok(true)) => {
                ui.colored_label(OK, l("Działa: temperatura i moc CPU z PawnIO.", "Running: CPU temperature and power from PawnIO."));
            }
            Some(Ok(false)) => {
                ui.label(l("Pomocnik uruchamia się...", "The helper is starting..."));
            }
            Some(Err(e)) => {
                ui.colored_label(BAD, format!("PawnIO: {e}"));
            }
            None if st.helper_stopped => {
                ui.label(l("Pomocnik zatrzymany.", "The helper is stopped."));
            }
            None if st.pawnio_task => {
                ui.label(l("Zadanie w tle jest ustawione, pomocnik nie odpowiada.", "The background task is set up, the helper does not answer."));
            }
            None => {}
        }
        if st.busy.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(l("Czekam na zgodę administratora (UAC)...", "Waiting for administrator approval (UAC)..."));
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if !st.pawnio_task
                && ui
                    .button(l("Włącz pomocnika administratora", "Enable the administrator helper"))
                    .on_hover_text(l(
                        "Tworzy zadanie Harmonogramu uruchamiające usbdctl-sensors.exe z uprawnieniami administratora przy logowaniu (jedno pytanie UAC).",
                        "Creates a Task Scheduler task that runs usbdctl-sensors.exe with administrator rights at logon (one UAC prompt).",
                    ))
                    .clicked()
            {
                self.lhm.act(Action::PawnIoSetup);
            }
            // The task exists but the helper never answers, e.g. it points to a folder the app moved out of.
            if st.pawnio_task && st.pawnio_helper.is_some()
                && ui
                    .button(l("Zatrzymaj pomocnika", "Stop the helper"))
                    .on_hover_text(l(
                        "Kończy usbdctl-sensors.exe łagodnie (razem z jego PresentMonem). Zadanie zostaje: pomocnik wróci przy następnym logowaniu albo po „Uruchom pomocnika”.",
                        "Ends usbdctl-sensors.exe cleanly (with its PresentMon). The task stays: the helper comes back at the next logon or with \"Start the helper\".",
                    ))
                    .clicked()
            {
                self.lhm.act(Action::HelperStop);
            }
            if st.pawnio_task && st.pawnio_helper.is_none() && st.helper_stopped
                && ui.button(l("Uruchom pomocnika", "Start the helper")).clicked()
            {
                self.lhm.act(Action::HelperStart);
            }
            if st.pawnio_task
                && st.pawnio_helper.is_none()
                && !st.helper_stopped
                && ui
                    .button(l("Włącz pomocnika ponownie", "Enable the helper again"))
                    .on_hover_text(l(
                        "Zadanie jest, ale pomocnik nie odpowiada (np. po przeniesieniu programu do C:\\usbdctl). Ustawia zadanie od nowa (jedno pytanie UAC).",
                        "The task exists but the helper does not answer (e.g. after the program moved to C:\\usbdctl). Sets the task up again (one UAC prompt).",
                    ))
                    .clicked()
            {
                self.lhm.act(Action::PawnIoSetup);
            }
            if st.pawnio_task && ui.button(l("Wyłącz pomocnika administratora", "Disable the administrator helper")).clicked() {
                self.lhm.act(Action::PawnIoRemove);
            }
        });
    }
}

fn readings_ui(ui: &mut egui::Ui, lang: Lang, r: &Readings, fahrenheit: bool) {
    let l = |pl: &'static str, en: &'static str| if lang == Lang::Pl { pl } else { en };
    let temp = |v: Option<f64>| match v {
        Some(c) if fahrenheit => format!("{:.0} °F", c * 9.0 / 5.0 + 32.0),
        Some(c) => format!("{c:.0} °C"),
        None => "—".into(),
    };
    let num = |v: Option<f64>, unit: &str| v.map_or("—".into(), |v| format!("{v:.0} {unit}"));
    ui.strong(l("Co trafia na ekran", "What the display gets"));
    // Same layout as the display: temperature, power, usage, clock / fan; CPU, GPU, PSU (game step).
    let f = |v: Option<f64>, d: usize, unit: &str| v.map_or("—".into(), |v| format!("{v:.d$} {unit}"));
    let p = &r.psu;
    egui::Grid::new("dc_readings").num_columns(4).spacing([16.0, 4.0]).striped(true).show(ui, |ui| {
        ui.label("");
        ui.label("CPU");
        ui.label("GPU");
        ui.label(l("Gra (PSU)", "Game (PSU)"))
            .on_hover_text(l("Co dokładnie trafi w pola sekcji PSU w kroku gry.", "Exactly what goes into the PSU section fields in the game step."));
        ui.end_row();
        ui.label(l("Temperatura", "Temperature"));
        ui.label(temp(r.cpu_temp));
        ui.label(temp(r.gpu_temp));
        ui.label(f(p.temp, 1, "°C"));
        ui.end_row();
        ui.label(l("Moc", "Power"));
        ui.label(num(r.cpu_power, "W"));
        ui.label(num(r.gpu_power, "W"));
        ui.label(f(p.power, 0, "W"));
        ui.end_row();
        ui.label(l("Użycie", "Usage"));
        ui.label(num(r.cpu_usage, "%"));
        ui.label(num(r.gpu_usage, "%"));
        ui.label(f(p.usage, 0, "%"));
        ui.end_row();
        ui.label(l("Zegar / wentylator", "Clock / fan"));
        ui.label(num(r.cpu_freq, "MHz"))
            .on_hover_text(format!("{}: {}", l("Wentylator CPU", "CPU fan"), num(r.cpu_fan, "rpm")));
        ui.label(num(r.gpu_freq, "MHz"));
        ui.label(f(p.fan, 0, "RPM"));
        ui.end_row();
    });
    if r.cpu_temp.is_none() || r.cpu_power.is_none() {
        ui.weak(l(
            "Brak temperatury lub mocy CPU: uruchom LibreHardwareMonitor albo włącz odczyt przez PawnIO.",
            "No CPU temperature or power: run LibreHardwareMonitor or enable PawnIO readings.",
        ));
    }
}
