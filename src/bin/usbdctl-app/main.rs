//! usbdctl-app: settings window + tray app that also drives the Trofeo Vision
//! panel and the DeepCool case display.
//!
//! The panel loop (`usbdctl::runner::run`) runs on a thread of this process
//! and reloads `config.toml` whenever the app saves it. The preview renders
//! the *edited* (unsaved) layout with live readings.

#![windows_subsystem = "windows"]

mod arrange;
mod deepcool_ui;
mod editor;
mod elements_ui;
mod i18n;
mod lhmctl;
mod osd;
mod prefs;
mod tempicons;
mod tray;

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, pos2};
use editor::{Drag, Geometry};
use i18n::{Lang, T, element_name, kind_name, t};
use prefs::{AUTOSTART, Prefs, exe_path};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use usbdctl::config::{Config, Element, ElementKind, Kind, Page, ShowOn, Style, Tile, overlaps, to_hex};
use usbdctl::runner::{self, Status};
use usbdctl::stats::Stats;
use usbdctl::widgets::{Fonts, Renderer};

const DEFAULT_PANEL: (u32, u32) = (1920, 462);

/// An in-progress drag of free elements (canvas pixels).
#[derive(Clone)]
struct EDrag {
    idx: usize,
    resize: bool,
    start: Pos2,
    orig: (f32, f32, f32, f32),
    /// Elements moved together: (index, start x, start y).
    group: Vec<(usize, f32, f32)>,
}

/// State of the presets window.
struct PresetsUi {
    list: Vec<(usbdctl::presets::Source, usbdctl::presets::Preset)>,
    thumbs: Vec<Option<egui::TextureHandle>>,
    name: String,
    message: Option<(bool, String)>,
}

impl PresetsUi {
    fn load() -> Self {
        let list = usbdctl::presets::list();
        let thumbs = vec![None; list.len()];
        Self { list, thumbs, name: String::new(), message: None }
    }
}

/// Topmost element under a canvas point.
fn element_at(page: &Page, p: Pos2) -> Option<usize> {
    page.elements
        .iter()
        .enumerate()
        .rev()
        .find(|(_, e)| p.x >= e.x && p.x <= e.x + e.w && p.y >= e.y && p.y <= e.y + e.h)
        .map(|(i, _)| i)
}

/// Which display the window edits.
#[derive(Clone, Copy, PartialEq)]
enum View {
    Panel,
    DeepCool,
}

enum Note {
    Loaded,
    /// Settings carried over from trofeo / deepctl on the first start.
    Imported(Vec<String>),
    Saved,
    Error(String),
}

struct App {
    view: View,
    /// DeepCool timeline preview with simulated (CPU %, GPU %) load.
    dc_sim: Option<(f64, f64)>,
    cfg_path: PathBuf,
    cfg: Config,
    saved: Config,
    note: Note,

    page: usize,
    sel: Option<usize>,
    drag: Option<Drag>,
    add_kind: Kind,
    sensor_filter: String,
    /// Selected free element (exclusive with `sel`).
    esel: Option<usize>,
    /// Further selected elements (Ctrl+click), besides `esel`.
    extra: Vec<usize>,
    edrag: Option<EDrag>,
    add_ekind: ElementKind,
    metric_filter: String,
    guides: Vec<arrange::Guide>,
    clipboard: Vec<Element>,

    /// Undo history of the edited config.
    undo: Vec<Config>,
    redo: Vec<Config>,
    /// Last state recorded in the history.
    committed: Config,
    dirty_since: Option<Instant>,

    presets: Option<PresetsUi>,

    status: Arc<Status>,
    stop: Arc<AtomicBool>,
    ctl: Option<JoinHandle<()>>,

    renderer: Renderer,
    fonts: Option<Fonts>,
    fonts_for: Option<String>,
    tex: Option<egui::TextureHandle>,
    rendered: Option<(u64, Config, usize, (u32, u32))>,
    last_preview: Instant,
    canvas: (u32, u32),

    prefs: Prefs,
    prefs_path: PathBuf,
    autostart: bool,
    tray: Option<tray::Tray>,
    hwnd: tray::Hwnd,
    /// Outcome of the last skin export / import: (error, text).
    skin_msg: Option<(bool, String)>,
    start_hidden: bool,
    started: Option<Instant>,
    lhm: lhmctl::LhmCtl,
    icons: Arc<Mutex<tempicons::IconsCfg>>,
    /// Edited config shared with the overlay thread.
    osd_cfg: Arc<Mutex<Config>>,
    osd: Arc<osd::Shared>,
    /// Cached: user is in "Performance Log Users"; result of joining it.
    fps_access: bool,
    fps_join: Arc<Mutex<Option<Result<(), String>>>>,
}

impl App {
    fn new(cc: &eframe::CreationContext, cfg_path: PathBuf, start_hidden: bool) -> Self {
        let prefs_path = usbdctl::exe_dir().join("gui.toml");
        let prefs = Prefs::load(&prefs_path);
        let imported = usbdctl::legacy::import_installed(&cfg_path);
        let (cfg, note) = match Config::load_or_create(&cfg_path) {
            Ok(c) => match imported {
                Ok(files) if !files.is_empty() => (c, Note::Imported(files)),
                Err(e) => (c, Note::Error(format!("import: {e:#}"))),
                _ => (c, Note::Loaded),
            },
            Err(e) => (Config::default_config(), Note::Error(format!("{e:#}"))),
        };
        install_symbol_font(&cc.egui_ctx);
        let hwnd: tray::Hwnd = Arc::new(AtomicIsize::new(0));
        let tray = tray::Tray::new(t(prefs.language), hwnd.clone(), cc.egui_ctx.clone()).ok();
        let status = Arc::new(Status::default());
        let lhm = lhmctl::LhmCtl::spawn(status.clone(), prefs.lhm_path.clone(), cfg.lhm_url.clone());
        let icons = Arc::new(Mutex::new(icons_cfg(&prefs)));
        {
            let st = status.clone();
            tempicons::spawn(icons.clone(), move || {
                let s = st.stats.lock().ok().and_then(|s| s.clone());
                (
                    s.as_ref().and_then(|s| s.cpu_temp).map(f64::from),
                    s.as_ref().and_then(|s| s.gpu.as_ref()).and_then(|g| g.temp).map(f64::from),
                )
            });
        }
        let osd_cfg = Arc::new(Mutex::new(cfg.clone()));
        let osd = osd::spawn(status.clone(), osd_cfg.clone());
        let mut app = App {
            view: View::Panel,
            dc_sim: None,
            cfg_path,
            saved: cfg.clone(),
            cfg,
            note,
            page: 0,
            sel: None,
            drag: None,
            add_kind: Kind::Clock,
            sensor_filter: String::new(),
            esel: None,
            extra: Vec::new(),
            edrag: None,
            add_ekind: ElementKind::Gauge,
            metric_filter: String::new(),
            guides: Vec::new(),
            clipboard: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            committed: Config::default(),
            dirty_since: None,
            presets: None,
            status,
            stop: Arc::new(AtomicBool::new(false)),
            ctl: None,
            renderer: Renderer::default(),
            fonts: None,
            fonts_for: None,
            tex: None,
            rendered: None,
            last_preview: Instant::now(),
            canvas: DEFAULT_PANEL,
            autostart: AUTOSTART.is_enabled(&exe_path()),
            prefs,
            prefs_path,
            tray,
            hwnd,
            skin_msg: None,
            start_hidden,
            started: None,
            lhm,
            icons,
            osd_cfg,
            osd,
            fps_access: usbdctl::fps::has_access(),
            fps_join: Arc::new(Mutex::new(None)),
        };
        app.committed = app.cfg.clone();
        app.spawn_controller();
        app
    }

    /// Selected elements: the primary one first.
    fn selected(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self.esel.into_iter().collect();
        for &i in &self.extra {
            if !v.contains(&i) {
                v.push(i);
            }
        }
        v
    }

    /// Record pending edits in the undo history once the user pauses.
    fn track_history(&mut self, ctx: &egui::Context) {
        if self.cfg == self.committed {
            self.dirty_since = None;
            return;
        }
        let since = *self.dirty_since.get_or_insert_with(Instant::now);
        let busy = ctx.input(|i| i.pointer.any_down()) || (ctx.wants_keyboard_input() && since.elapsed() < Duration::from_millis(800));
        if !busy {
            self.commit();
        }
    }

    fn commit(&mut self) {
        if self.cfg != self.committed {
            self.undo.push(std::mem::replace(&mut self.committed, self.cfg.clone()));
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        self.dirty_since = None;
    }

    fn undo(&mut self) {
        self.commit();
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.cfg, prev));
            self.committed = self.cfg.clone();
            self.after_history_jump();
        }
    }

    fn redo(&mut self) {
        self.commit();
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.cfg, next));
            self.committed = self.cfg.clone();
            self.after_history_jump();
        }
    }

    fn after_history_jump(&mut self) {
        self.page = self.page.min(self.cfg.pages.len() - 1);
        let n = self.cfg.pages[self.page].elements.len();
        self.esel = self.esel.filter(|&i| i < n);
        self.extra.retain(|&i| i < n);
        self.sel = self.sel.filter(|&i| i < self.cfg.pages[self.page].tiles.len());
    }

    fn copy_selection(&mut self) {
        let page = &self.cfg.pages[self.page];
        let mut idx = self.selected();
        idx.sort_unstable();
        self.clipboard = idx.into_iter().filter_map(|i| page.elements.get(i).cloned()).collect();
    }

    /// Paste the clipboard (offset by 20 px) and select the pasted elements.
    fn paste(&mut self) {
        if self.clipboard.is_empty() {
            return;
        }
        let items: Vec<Element> = self.clipboard.iter().cloned().map(|mut e| {
            e.x += 20.0;
            e.y += 20.0;
            e
        }).collect();
        // Next paste lands another 20 px further.
        self.clipboard = items.clone();
        let page = self.page_mut();
        let start = page.elements.len();
        page.elements.extend(items);
        let end = page.elements.len();
        self.esel = Some(end - 1);
        self.extra = (start..end - 1).collect();
        self.sel = None;
    }

    fn delete_selection(&mut self) {
        let mut idx = self.selected();
        idx.sort_unstable_by(|a, b| b.cmp(a));
        let page = self.page_mut();
        for i in idx {
            if i < page.elements.len() {
                page.elements.remove(i);
            }
        }
        self.esel = None;
        self.extra.clear();
    }

    fn toolbar_ui(&mut self, ui: &mut egui::Ui) {
        let lang = self.prefs.language;
        let l = |pl: &'static str, en: &'static str| if lang == Lang::Pl { pl } else { en };
        let sel = self.selected();
        let canvas = (self.canvas.0 as f32, self.canvas.1 as f32);
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!self.undo.is_empty() || self.cfg != self.committed, egui::Button::new("↶")).on_hover_text(l("Cofnij (Ctrl+Z)", "Undo (Ctrl+Z)")).clicked() {
                self.undo();
            }
            if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("↷")).on_hover_text(l("Ponów (Ctrl+Y)", "Redo (Ctrl+Y)")).clicked() {
                self.redo();
            }
            ui.separator();
            let one = !sel.is_empty();
            let ops = [
                ("⇤", arrange::AlignOp::Left, l("Do lewej", "Align left")),
                ("⇹", arrange::AlignOp::CenterX, l("Wyśrodkuj w poziomie", "Centre horizontally")),
                ("⇥", arrange::AlignOp::Right, l("Do prawej", "Align right")),
                ("⤒", arrange::AlignOp::Top, l("Do góry", "Align top")),
                ("⇳", arrange::AlignOp::CenterY, l("Wyśrodkuj w pionie", "Centre vertically")),
                ("⤓", arrange::AlignOp::Bottom, l("Do dołu", "Align bottom")),
            ];
            for (icon, op, tip) in ops {
                let tip = if sel.len() == 1 { format!("{tip} {}", l("(do płótna)", "(to the canvas)")) } else { tip.to_string() };
                if ui.add_enabled(one, egui::Button::new(icon)).on_hover_text(tip).clicked() {
                    let page = self.page_mut();
                    arrange::align(&mut page.elements, &sel, op, canvas);
                }
            }
            ui.separator();
            let three = sel.len() >= 3;
            if ui.add_enabled(three, egui::Button::new("↔")).on_hover_text(l("Rozłóż równo w poziomie", "Distribute horizontally")).clicked() {
                arrange::distribute(&mut self.page_mut().elements, &sel, true);
            }
            if ui.add_enabled(three, egui::Button::new("↕")).on_hover_text(l("Rozłóż równo w pionie", "Distribute vertically")).clicked() {
                arrange::distribute(&mut self.page_mut().elements, &sel, false);
            }
            ui.separator();
            let mut changed = false;
            changed |= ui
                .checkbox(&mut self.prefs.helpers, l("Linie pomocnicze", "Helper lines"))
                .on_hover_text(l("Linie środka płótna i linie przyciągania", "Canvas centre lines and snapping guides"))
                .changed();
            changed |= ui
                .checkbox(&mut self.prefs.snap_elements, l("Przyciągaj", "Snap"))
                .on_hover_text(l("Do krawędzi i środków innych elementów oraz płótna. Alt podczas przeciągania wyłącza.", "To edges and centres of other elements and the canvas. Hold Alt while dragging to bypass."))
                .changed();
            changed |= ui
                .checkbox(&mut self.prefs.symmetry, l("Symetria", "Symmetry"))
                .on_hover_text(l("Przyciągaj do lustrzanego położenia innych elementów względem środka płótna", "Snap to the mirror position of other elements across the canvas centre"))
                .changed();
            ui.separator();
            changed |= ui.checkbox(&mut self.prefs.grid, l("Siatka", "Grid")).changed();
            ui.add_enabled_ui(self.prefs.grid || self.prefs.snap_grid, |ui| {
                changed |= ui
                    .add(egui::DragValue::new(&mut self.prefs.grid_step).range(5..=200).suffix(" px"))
                    .on_hover_text(l("Odstęp linii siatki", "Grid spacing"))
                    .changed();
            });
            changed |= ui.checkbox(&mut self.prefs.snap_grid, l("do siatki", "to grid")).on_hover_text(l("Przyciągaj krawędzie elementów do linii siatki", "Snap element edges to the grid")).changed();
            if changed {
                self.save_prefs();
            }
            if sel.len() > 1 {
                ui.weak(format!("{} {}", sel.len(), l("zaznaczonych", "selected")));
            }
            ui.separator();
            if ui.button(l("Presety…", "Presets…")).clicked() {
                self.presets = Some(PresetsUi::load());
            }
        });
    }

    /// The presets window: bundled and saved pages with thumbnails.
    fn presets_window(&mut self, ctx: &egui::Context) {
        let Some(mut st) = self.presets.take() else { return };
        let lang = self.prefs.language;
        let l = |pl: &'static str, en: &'static str| if lang == Lang::Pl { pl } else { en };
        let (cw, ch) = self.canvas;
        let mut open = true;
        let mut apply: Option<(usize, bool)> = None; // (index, as new page)
        let mut delete: Option<usize> = None;
        let mut refresh = false;

        // One thumbnail per frame keeps the window responsive.
        if let Some(i) = st.thumbs.iter().position(|t| t.is_none()) {
            if let Some(fonts) = &self.fonts {
                let mut r = Renderer::default();
                r.style = self.cfg.style;
                r.custom_skin = self.cfg.skin.clone();
                r.instant = true;
                let page = st.list[i].1.page_for(cw, ch);
                let mut img = None;
                for k in 0..30 {
                    img = Some(r.render(&page, 0, cw, ch, fonts, &usbdctl::stats::demo(k)));
                }
                let img = image::imageops::thumbnail(&img.unwrap(), 360, (360 * ch / cw).max(1));
                let color = egui::ColorImage::from_rgb([img.width() as usize, img.height() as usize], img.as_raw());
                st.thumbs[i] = Some(ctx.load_texture(format!("preset{i}"), color, egui::TextureOptions::LINEAR));
            }
            ctx.request_repaint();
        }

        egui::Window::new(l("Presety", "Presets")).open(&mut open).default_width(820.0).default_height(560.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(l("Zapisz bieżącą stronę jako", "Save the current page as"));
                ui.add(egui::TextEdit::singleline(&mut st.name).hint_text(l("nazwa presetu", "preset name")).desired_width(200.0));
                if ui.add_enabled(!st.name.trim().is_empty(), egui::Button::new(l("Zapisz", "Save"))).clicked() {
                    let page = &self.cfg.pages[self.page];
                    st.message = Some(match usbdctl::presets::save(&st.name, page, cw, ch) {
                        Ok(p) => (false, format!("{} {}", l("Zapisano", "Saved"), p.display())),
                        Err(e) => (true, format!("{e:#}")),
                    });
                    refresh = true;
                }
                ui.separator();
                if ui
                    .button(l("Importuj z JSON…", "Import from JSON…"))
                    .on_hover_text(l("Preset lub strona usbdctl albo motyw Thermal-Engine", "A usbdctl preset or page, or a Thermal-Engine theme"))
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                        let res = std::fs::read_to_string(&path).map_err(anyhow::Error::from).and_then(|t| usbdctl::import_json::import(&t, cw, ch));
                        st.message = Some(match res {
                            Ok((page, skipped)) => {
                                let name = page.name.clone();
                                self.cfg.pages.push(page);
                                self.page = self.cfg.pages.len() - 1;
                                self.esel = None;
                                self.extra.clear();
                                self.sel = None;
                                let note = if skipped > 0 { format!(" ({skipped} {})", l("elementów pominięto", "elements skipped")) } else { String::new() };
                                (false, format!("{} \"{name}\" {}{note}", l("Zaimportowano", "Imported"), l("jako nową stronę", "as a new page")))
                            }
                            Err(e) => (true, format!("{e:#}")),
                        });
                    }
                }
                if ui.button(l("Eksportuj stronę do JSON…", "Export page to JSON…")).clicked() {
                    let page = &self.cfg.pages[self.page];
                    if let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).set_file_name(format!("{}.json", page.name)).save_file() {
                        st.message = Some(match std::fs::write(&path, usbdctl::import_json::export(page, cw, ch)) {
                            Ok(()) => (false, format!("{} {}", l("Zapisano", "Saved"), path.display())),
                            Err(e) => (true, e.to_string()),
                        });
                    }
                }
                if ui.button(l("Otwórz folder", "Open folder")).clicked() {
                    let _ = std::fs::create_dir_all(usbdctl::presets::dir());
                    let _ = std::process::Command::new("explorer").arg(usbdctl::presets::dir()).spawn();
                }
            });
            if let Some((err, m)) = &st.message {
                if *err {
                    ui.colored_label(Color32::from_rgb(230, 90, 90), m);
                } else {
                    ui.colored_label(Color32::from_rgb(90, 200, 120), m);
                }
            }
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Grid::new("preset_grid").num_columns(2).spacing([16.0, 14.0]).show(ui, |ui| {
                    for (i, (src, preset)) in st.list.iter().enumerate() {
                        ui.vertical(|ui| {
                            let size = Vec2::new(360.0, 360.0 * ch as f32 / cw as f32);
                            match &st.thumbs[i] {
                                Some(t) => {
                                    ui.image((t.id(), size));
                                }
                                None => {
                                    ui.add_sized(size, egui::Spinner::new());
                                }
                            }
                            ui.horizontal(|ui| {
                                ui.strong(&preset.name);
                                let tag = match src {
                                    usbdctl::presets::Source::Bundled => l("wbudowany", "bundled"),
                                    usbdctl::presets::Source::File(_) => l("twój", "yours"),
                                };
                                ui.weak(tag);
                            });
                            ui.horizontal(|ui| {
                                if ui.button(l("Nowa strona", "New page")).clicked() {
                                    apply = Some((i, true));
                                }
                                if ui.button(l("Zastąp bieżącą", "Replace current")).clicked() {
                                    apply = Some((i, false));
                                }
                                if matches!(src, usbdctl::presets::Source::File(_)) && ui.button(l("Usuń", "Delete")).clicked() {
                                    delete = Some(i);
                                }
                            });
                        });
                        if i % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
            });
        });

        if let Some((i, new_page)) = apply {
            let page = st.list[i].1.page_for(cw, ch);
            if new_page {
                self.cfg.pages.push(page);
                self.page = self.cfg.pages.len() - 1;
            } else {
                self.cfg.pages[self.page] = page;
            }
            self.esel = None;
            self.extra.clear();
            self.sel = None;
            st.message = Some((false, l("Wczytano - kliknij Zapisz, by wysłać na panel.", "Loaded - click Save to send it to the panel.").into()));
        }
        if let Some(i) = delete {
            if let usbdctl::presets::Source::File(path) = &st.list[i].0 {
                st.message = Some(match std::fs::remove_file(path) {
                    Ok(()) => (false, format!("{} {}", l("Usunięto", "Deleted"), path.display())),
                    Err(e) => (true, e.to_string()),
                });
            }
            refresh = true;
        }
        if refresh {
            let msg = st.message.take();
            st = PresetsUi { name: std::mem::take(&mut st.name), message: msg, ..PresetsUi::load() };
        }
        if open {
            self.presets = Some(st);
        }
    }

    fn t(&self) -> &'static T {
        t(self.prefs.language)
    }

    fn spawn_controller(&mut self) {
        self.stop.store(false, Ordering::SeqCst);
        let (path, stop, status) = (self.cfg_path.clone(), self.stop.clone(), self.status.clone());
        self.ctl = Some(std::thread::spawn(move || {
            if let Err(e) = runner::run(&path, stop, status.clone()) {
                status.set_message(format!("{e:#}"));
            }
        }));
    }

    fn controller_alive(&self) -> bool {
        self.ctl.as_ref().is_some_and(|h| !h.is_finished())
    }

    fn stats(&self) -> Option<Stats> {
        self.status.stats.lock().ok().and_then(|s| s.clone())
    }

    fn page_mut(&mut self) -> &mut Page {
        let i = self.page.min(self.cfg.pages.len() - 1);
        &mut self.cfg.pages[i]
    }

    fn save(&mut self) {
        match self.cfg.save(&self.cfg_path) {
            Ok(()) => {
                self.saved = self.cfg.clone();
                self.note = Note::Saved;
            }
            Err(e) => self.note = Note::Error(format!("{e:#}")),
        }
    }

    fn save_prefs(&mut self) {
        let _ = self.prefs.save(&self.prefs_path);
    }

    // ---- preview ------------------------------------------------------------

    /// Re-render the preview when the readings or the edited layout change.
    fn refresh_preview(&mut self, ctx: &egui::Context) {
        let panel = self.status.panel_size.lock().ok().and_then(|p| *p).unwrap_or(DEFAULT_PANEL);
        self.canvas = if self.cfg.rotate % 180 == 90 { (panel.1, panel.0) } else { panel };
        let generation = self.status.stats_gen.load(Ordering::SeqCst);
        self.page = self.page.min(self.cfg.pages.len() - 1);
        // Pages with clocks, GIFs or gauges keep moving between readings.
        let moving = self.cfg.pages[self.page].elements.iter().any(|e| {
            matches!(e.kind, ElementKind::Dial | ElementKind::Clock | ElementKind::Image | ElementKind::Gauge | ElementKind::Bar)
        });
        let frame_due = moving && self.last_preview.elapsed() >= Duration::from_millis(1000 / self.cfg.fps.clamp(1, 20) as u64);
        let up_to_date = matches!(&self.rendered,
            Some((g, c, p, size)) if *g == generation && *c == self.cfg && *p == self.page && *size == self.canvas);
        if moving {
            ctx.request_repaint_after(Duration::from_millis(1000 / self.cfg.fps.clamp(1, 20) as u64));
        }
        if up_to_date && !frame_due {
            return;
        }
        self.last_preview = Instant::now();
        if self.fonts_for.as_deref() != Some(self.cfg.font.as_str()) {
            let custom = (!self.cfg.font.is_empty()).then(|| std::path::Path::new(&self.cfg.font));
            self.fonts = Fonts::load(custom).or_else(|_| Fonts::load(None)).ok();
            self.fonts_for = Some(self.cfg.font.clone());
        }
        let (Some(fonts), Some(stats)) = (&self.fonts, self.stats()) else { return };
        let (w, h) = self.canvas;
        // Only a new reading moves the graphs; layout edits just redraw.
        self.renderer.hold = matches!(&self.rendered, Some((g, ..)) if *g == generation);
        self.renderer.style = self.cfg.style;
        self.renderer.custom_skin = self.cfg.skin.clone();
        let img = self.renderer.render(&self.cfg.pages[self.page], self.page, w, h, fonts, &stats);
        let color = egui::ColorImage::from_rgb([w as usize, h as usize], img.as_raw());
        match &mut self.tex {
            Some(tex) => tex.set(color, egui::TextureOptions::LINEAR),
            None => self.tex = Some(ctx.load_texture("preview", color, egui::TextureOptions::LINEAR)),
        }
        self.rendered = Some((generation, self.cfg.clone(), self.page, self.canvas));
    }

    fn preview_ui(&mut self, ui: &mut egui::Ui) {
        let (cw, ch) = self.canvas;
        let avail = ui.available_width();
        let scale = (avail / cw as f32).min(1.0);
        let size = Vec2::new(cw as f32 * scale, ch as f32 * scale);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        match &self.tex {
            Some(tex) => {
                painter.image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                painter.rect_filled(rect, 0.0, Color32::from_rgb(14, 15, 19));
            }
        }

        let page_idx = self.page;
        let geo = Geometry::new(&self.cfg.pages[page_idx], cw, ch);
        let to_screen = |r: Rect| Rect::from_min_max(rect.min + r.min.to_vec2() * scale, rect.min + r.max.to_vec2() * scale);
        let to_canvas = |p: Pos2| pos2((p.x - rect.min.x) / scale, (p.y - rect.min.y) / scale);
        let handle = |r: Rect| Rect::from_center_size(r.max - Vec2::splat(7.0), Vec2::splat(14.0));

        let erect = |e: &Element| to_screen(Rect::from_min_size(pos2(e.x, e.y), Vec2::new(e.w, e.h)));

        // Interaction: free elements lie above the tiles, so they win.
        let mut took = false;
        let (ctrl, no_snap, shift) = ui.input(|i| (i.modifiers.command, i.modifiers.alt, i.modifiers.shift));
        if resp.drag_started() {
            if let Some(p) = resp.interact_pointer_pos() {
                let on_handle = self.esel.filter(|&i| {
                    self.cfg.pages[page_idx].elements.get(i).is_some_and(|e| handle(erect(e)).expand(4.0).contains(p))
                });
                if let Some(i) = on_handle.or_else(|| element_at(&self.cfg.pages[page_idx], to_canvas(p))) {
                    // Dragging an element outside the selection selects just it.
                    if !self.selected().contains(&i) {
                        self.esel = Some(i);
                        self.extra.clear();
                    } else if self.esel != Some(i) {
                        self.extra.retain(|&j| j != i);
                        self.extra.extend(self.esel);
                        self.esel = Some(i);
                    }
                    self.sel = None;
                    let page = &self.cfg.pages[page_idx];
                    let group = if on_handle.is_some() {
                        Vec::new()
                    } else {
                        self.selected().into_iter().map(|j| (j, page.elements[j].x, page.elements[j].y)).collect()
                    };
                    let e = &page.elements[i];
                    self.edrag = Some(EDrag { idx: i, resize: on_handle.is_some(), start: to_canvas(p), orig: (e.x, e.y, e.w, e.h), group });
                    took = true;
                }
            }
        }
        if let (Some(d), true, Some(p)) = (self.edrag.clone(), resp.dragged(), resp.interact_pointer_pos()) {
            let delta = to_canvas(p) - d.start;
            let (ox, oy, ow, oh) = d.orig;
            let opts = arrange::SnapOpts { elements: self.prefs.snap_elements, symmetry: self.prefs.symmetry };
            let snap_on = (opts.elements || opts.symmetry) && !no_snap;
            let page = &mut self.cfg.pages[page_idx];
            if d.resize {
                if let Some(e) = page.elements.get_mut(d.idx) {
                    e.w = (ow + delta.x).round().max(8.0);
                    e.h = (oh + delta.y).round().max(8.0);
                    if self.prefs.snap_grid && !no_snap && !shift {
                        let step = self.prefs.grid_step as f32;
                        e.w = (arrange::to_grid(e.x + e.w, step) - e.x).max(8.0);
                        e.h = (arrange::to_grid(e.y + e.h, step) - e.y).max(8.0);
                    }
                    if shift {
                        let k = (e.w / ow).max(e.h / oh);
                        (e.w, e.h) = ((ow * k).round(), (oh * k).round());
                    }
                }
            } else {
                let (mut nx, mut ny) = ((ox + delta.x).round(), (oy + delta.y).round());
                self.guides.clear();
                if snap_on {
                    let moving: Vec<usize> = d.group.iter().map(|g| g.0).collect();
                    let others: Vec<(f32, f32, f32, f32)> = page
                        .elements
                        .iter()
                        .enumerate()
                        .filter(|(j, _)| !moving.contains(j))
                        .map(|(_, e)| (e.x, e.y, e.w, e.h))
                        .collect();
                    let (sx, sy, g) = arrange::snap(nx, ny, ow, oh, &others, (cw as f32, ch as f32), 6.0 / scale, opts);
                    (nx, ny, self.guides) = (sx, sy, g);
                }
                if self.prefs.snap_grid && !no_snap {
                    let step = self.prefs.grid_step as f32;
                    if !self.guides.iter().any(|g| matches!(g, arrange::Guide::V(_))) {
                        nx = arrange::to_grid(nx, step);
                    }
                    if !self.guides.iter().any(|g| matches!(g, arrange::Guide::H(_))) {
                        ny = arrange::to_grid(ny, step);
                    }
                }
                let (dx, dy) = (nx - ox, ny - oy);
                for &(j, gx, gy) in &d.group {
                    if let Some(e) = page.elements.get_mut(j) {
                        e.x = gx + dx;
                        e.y = gy + dy;
                    }
                }
            }
            took = true;
        }
        if resp.drag_stopped() && self.edrag.take().is_some() {
            self.guides.clear();
            took = true;
        }
        if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                if let Some(i) = element_at(&self.cfg.pages[page_idx], to_canvas(p)) {
                    if ctrl {
                        // Ctrl+click toggles the element in the selection.
                        if self.esel == Some(i) {
                            self.esel = self.extra.pop();
                        } else if self.extra.contains(&i) {
                            self.extra.retain(|&j| j != i);
                        } else {
                            self.extra.extend(self.esel);
                            self.esel = Some(i);
                        }
                    } else {
                        self.esel = Some(i);
                        self.extra.clear();
                    }
                    self.sel = None;
                    took = true;
                } else if !ctrl {
                    self.esel = None;
                    self.extra.clear();
                }
            }
        }

        if !took && resp.drag_started() {
            if let Some(p) = resp.interact_pointer_pos() {
                let page = &self.cfg.pages[page_idx];
                let cell = geo.cell_at(to_canvas(p));
                // A grab on the selected tile's corner handle resizes it.
                let on_handle = self
                    .sel
                    .and_then(|i| page.tiles.get(i).map(|t| (i, t)))
                    .filter(|(_, t)| handle(to_screen(geo.tile(t))).expand(4.0).contains(p))
                    .map(|(i, _)| i);
                let target = on_handle.or_else(|| editor::tile_at(page, cell));
                if let Some(i) = target {
                    let t = &page.tiles[i];
                    self.sel = Some(i);
                    self.esel = None;
        self.extra.clear();
                    self.drag = Some(Drag { tile: i, resize: on_handle.is_some(), from: cell, orig: (t.col, t.row, t.w, t.h) });
                }
            }
        }
        if !took && resp.dragged() {
            if let (Some(d), Some(p)) = (self.drag, resp.interact_pointer_pos()) {
                let cell = geo.cell_at(to_canvas(p));
                d.apply(&mut self.cfg.pages[page_idx], cell);
            }
        }
        if resp.drag_stopped() {
            self.drag = None;
        }
        if !took && resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                self.sel = editor::tile_at(&self.cfg.pages[page_idx], geo.cell_at(to_canvas(p)));
            }
        }

        // Overlay: empty cells, overlaps, selection.
        let page = &self.cfg.pages[page_idx];
        let faint = Stroke::new(1.0_f32, Color32::from_white_alpha(40));
        // Empty grid cells are only worth showing on pages that use tiles.
        let show_cells = !page.tiles.is_empty() || page.elements.is_empty();
        for r in 0..page.rows {
            for c in 0..page.cols {
                if show_cells && editor::tile_at(page, (c, r)).is_none() {
                    painter.rect_stroke(to_screen(geo.span(c, r, 1, 1)), 4.0, faint, StrokeKind::Inside);
                }
            }
        }
        for (c, r) in overlaps(page) {
            painter.rect_filled(to_screen(geo.span(c, r, 1, 1)), 0.0, Color32::from_rgba_unmultiplied(255, 60, 60, 70));
        }
        if let Some(t) = self.sel.and_then(|i| page.tiles.get(i)) {
            let r = to_screen(geo.tile(t));
            painter.rect_stroke(r, 2.0, Stroke::new(2.5_f32, Color32::from_rgb(255, 210, 80)), StrokeKind::Inside);
            painter.rect_filled(handle(r), 2.0, Color32::from_rgb(255, 210, 80));
        }
        // The guide grid helps place free elements; tile pages have their own grid.
        if self.prefs.grid && !self.cfg.pages[page_idx].elements.is_empty() {
            let step = self.prefs.grid_step.max(4) as f32;
            let faint = Stroke::new(1.0_f32, Color32::from_white_alpha(10));
            let mut x = step;
            while x < cw as f32 {
                let sx = rect.min.x + x * scale;
                painter.line_segment([pos2(sx, rect.min.y), pos2(sx, rect.max.y)], faint);
                x += step;
            }
            let mut y = step;
            while y < ch as f32 {
                let sy = rect.min.y + y * scale;
                painter.line_segment([pos2(rect.min.x, sy), pos2(rect.max.x, sy)], faint);
                y += step;
            }
        }
        if self.prefs.helpers && !self.cfg.pages[page_idx].elements.is_empty() {
            // Canvas centre lines (axes of symmetry).
            let centre = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(120, 200, 255, 70));
            painter.line_segment([pos2(rect.center().x, rect.min.y), pos2(rect.center().x, rect.max.y)], centre);
            painter.line_segment([pos2(rect.min.x, rect.center().y), pos2(rect.max.x, rect.center().y)], centre);
        }
        let selected = self.selected();
        let page = &self.cfg.pages[page_idx];
        for g in self.guides.iter().filter(|_| self.prefs.helpers) {
            let line = match *g {
                arrange::Guide::V(x) => [pos2(rect.min.x + x * scale, rect.min.y), pos2(rect.min.x + x * scale, rect.max.y)],
                arrange::Guide::H(y) => [pos2(rect.min.x, rect.min.y + y * scale), pos2(rect.max.x, rect.min.y + y * scale)],
            };
            painter.line_segment(line, Stroke::new(1.0_f32, Color32::from_rgb(255, 80, 200)));
        }
        for (i, e) in page.elements.iter().enumerate() {
            let r = erect(e);
            if selected.contains(&i) && self.esel != Some(i) {
                painter.rect_stroke(r, 0.0, Stroke::new(1.5_f32, Color32::from_rgb(90, 200, 255)), StrokeKind::Outside);
            } else if self.esel == Some(i) {
                painter.rect_stroke(r, 0.0, Stroke::new(2.0_f32, Color32::from_rgb(90, 200, 255)), StrokeKind::Outside);
                painter.rect_filled(handle(r), 2.0, Color32::from_rgb(90, 200, 255));
            } else {
                painter.rect_stroke(r, 0.0, Stroke::new(1.0_f32, Color32::from_white_alpha(28)), StrokeKind::Outside);
            }
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(if self.drag.is_some() || self.edrag.is_some() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::PointingHand });
        }
    }

    // ---- central panel --------------------------------------------------------

    fn header_ui(&mut self, ui: &mut egui::Ui) {
        let tx = self.t();
        ui.horizontal(|ui| {
            ui.heading("Trofeo Vision");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (color, text) = if !self.controller_alive() {
                    (Color32::from_rgb(230, 80, 80), tx.stopped)
                } else if self.status.connected.load(Ordering::SeqCst) {
                    (Color32::from_rgb(90, 200, 120), tx.connected)
                } else {
                    (Color32::from_rgb(240, 170, 60), tx.waiting)
                };
                if !self.controller_alive() && ui.button(tx.restart).clicked() {
                    self.spawn_controller();
                }
                ui.label(text);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 5.0, color);
            });
        });
        ui.weak(i18n::driver_message(self.prefs.language, &self.status.message()));
    }

    fn pages_ui(&mut self, ui: &mut egui::Ui) {
        let tx = self.t();
        ui.horizontal_wrapped(|ui| {
            ui.label(tx.pages);
            for i in 0..self.cfg.pages.len() {
                let name = &self.cfg.pages[i].name;
                let tag = match self.cfg.pages[i].show_on {
                    ShowOn::Both => "",
                    ShowOn::Panel => " [panel]",
                    ShowOn::Osd => " [OSD]",
                };
                let label = if name.is_empty() { format!("{}{tag}", i + 1) } else { format!("{}. {name}{tag}", i + 1) };
                if ui.selectable_label(self.page == i, label).clicked() && self.page != i {
                    self.page = i;
                    self.sel = None;
                self.esel = None;
        self.extra.clear();
                }
            }
            if ui.button(tx.add_page).clicked() {
                let n = self.cfg.pages.len() + 1;
                self.cfg.pages.push(Page { name: format!("Page {n}"), ..Page::default() });
                self.page = self.cfg.pages.len() - 1;
                self.sel = None;
                self.esel = None;
        self.extra.clear();
            }
            if self.cfg.pages.len() > 1 && ui.button(tx.delete_page).clicked() {
                self.cfg.pages.remove(self.page);
                self.page = self.page.min(self.cfg.pages.len() - 1);
                self.sel = None;
                self.esel = None;
        self.extra.clear();
            }
        });

        let multi = self.cfg.pages.len() > 1;
        let page = self.page_mut();
        ui.horizontal_wrapped(|ui| {
            ui.label(tx.page_name);
            ui.add(egui::TextEdit::singleline(&mut page.name).desired_width(110.0));
            ui.separator();
            ui.label(tx.grid);
            let (mut cols, mut rows) = (page.cols, page.rows);
            let a = ui.add(egui::DragValue::new(&mut cols).range(1..=12).suffix(format!(" {}", tx.columns)));
            ui.label("×");
            let b = ui.add(egui::DragValue::new(&mut rows).range(1..=12).suffix(format!(" {}", tx.rows)));
            if a.changed() || b.changed() {
                editor::resize_grid(page, cols, rows);
            }
            ui.separator();
            ui.add_enabled_ui(multi, |ui| {
                ui.label(tx.page_seconds);
                ui.add(egui::DragValue::new(&mut page.seconds).range(1.0..=3600.0).speed(0.5))
                    .on_hover_text(tx.page_seconds_hint);
            });
        });
        let lang = self.prefs.language;
        ui.horizontal(|ui| {
            ui.label(if lang == Lang::Pl { "Wyświetlaj na" } else { "Show on" });
            let opts = if lang == Lang::Pl {
                [(ShowOn::Both, "panelu i w OSD"), (ShowOn::Panel, "tylko panelu"), (ShowOn::Osd, "tylko w OSD")]
            } else {
                [(ShowOn::Both, "panel and OSD"), (ShowOn::Panel, "panel only"), (ShowOn::Osd, "OSD only")]
            };
            for (v, label) in opts {
                ui.selectable_value(&mut self.cfg.pages[self.page].show_on, v, label);
            }
        });
        let page = self.page_mut();
        ui.horizontal(|ui| {
            ui.label(tx.background);
            if ui.button(tx.browse).clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("PNG / JPG / BMP / WEBP", &["png", "jpg", "jpeg", "bmp", "webp"])
                    .pick_file()
                {
                    page.background = p.display().to_string();
                }
            }
            if !page.background.is_empty() && ui.button(tx.clear).clicked() {
                page.background.clear();
            }
            ui.add(egui::TextEdit::singleline(&mut page.background).hint_text(tx.background_hint).desired_width(f32::INFINITY));
        });
    }

    fn add_tile_ui(&mut self, ui: &mut egui::Ui) {
        let (tx, lang) = (self.t(), self.prefs.language);
        ui.horizontal(|ui| {
            ui.label(tx.add_tile);
            egui::ComboBox::from_id_salt("add_kind").selected_text(kind_name(lang, self.add_kind)).show_ui(ui, |ui| {
                for k in Kind::ALL {
                    ui.selectable_value(&mut self.add_kind, k, kind_name(lang, k));
                }
            });
            let kind = self.add_kind;
            if ui.button(tx.add).clicked() {
                match editor::add_tile(self.page_mut(), kind) {
                    Some(i) => self.sel = Some(i),
                    None => self.note = Note::Error(tx.no_free_cell.into()),
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label(if lang == Lang::Pl { "Dodaj element" } else { "Add element" });
            egui::ComboBox::from_id_salt("add_ekind")
                .selected_text(elements_ui::kind_name(lang, self.add_ekind))
                .show_ui(ui, |ui| {
                    for k in ElementKind::ALL {
                        ui.selectable_value(&mut self.add_ekind, k, elements_ui::kind_name(lang, k));
                    }
                });
            if ui.button(tx.add).clicked() {
                let (cw, ch) = self.canvas;
                let mut e = Element::new(self.add_ekind, 0.0, 0.0);
                e.x = ((cw as f32 - e.w) / 2.0).round();
                e.y = ((ch as f32 - e.h) / 2.0).round();
                let page = self.page_mut();
                page.elements.push(e);
                self.esel = Some(page.elements.len() - 1);
                self.sel = None;
            }
        });
        ui.weak(tx.editor_hint);
        if !overlaps(&self.cfg.pages[self.page]).is_empty() {
            ui.colored_label(Color32::from_rgb(240, 110, 90), tx.overlap);
        }
    }

    // ---- inspector --------------------------------------------------------------

    /// Layer list and the inspector of the selected element.
    fn elements_panel(&mut self, ui: &mut egui::Ui, stats: &Option<Stats>) {
        let lang = self.prefs.language;
        let page_idx = self.page;
        let n = self.cfg.pages[page_idx].elements.len();
        if n > 0 {
            egui::CollapsingHeader::new(if lang == Lang::Pl { format!("Warstwy ({n})") } else { format!("Layers ({n})") })
                .id_salt("layers")
                .default_open(true)
                .show(ui, |ui| {
                    // Top of the stack first.
                    for i in (0..n).rev() {
                        let e = &self.cfg.pages[page_idx].elements[i];
                        let label = format!("{} - {}", e.label(), elements_ui::kind_name(lang, e.kind));
                        if ui.selectable_label(self.esel == Some(i), label).clicked() {
                            self.esel = Some(i);
                            self.sel = None;
                        }
                    }
                });
        }
        let Some(i) = self.esel.filter(|&i| i < n) else {
            self.esel = None;
        self.extra.clear();
            return;
        };
        ui.separator();
        let mut filter = std::mem::take(&mut self.metric_filter);
        let action = {
            let e = &mut self.cfg.pages[page_idx].elements[i];
            elements_ui::inspector(ui, lang, e, stats.as_ref(), &mut filter)
        };
        self.metric_filter = filter;
        let list = &mut self.cfg.pages[page_idx].elements;
        match action {
            elements_ui::Action::Delete => {
                list.remove(i);
                self.esel = None;
        self.extra.clear();
            }
            elements_ui::Action::Duplicate => {
                let mut copy = list[i].clone();
                copy.x += 20.0;
                copy.y += 20.0;
                list.push(copy);
                self.esel = Some(list.len() - 1);
            }
            elements_ui::Action::Raise if i + 1 < list.len() => {
                list.swap(i, i + 1);
                self.esel = Some(i + 1);
            }
            elements_ui::Action::Lower if i > 0 => {
                list.swap(i, i - 1);
                self.esel = Some(i - 1);
            }
            _ => {}
        }
    }

    fn tile_ui(&mut self, ui: &mut egui::Ui, stats: &Option<Stats>) {
        let (tx, lang) = (self.t(), self.prefs.language);
        ui.heading(tx.tile);
        let page_idx = self.page;
        let Some(i) = self.sel.filter(|&i| i < self.cfg.pages[page_idx].tiles.len()) else {
            ui.weak(tx.no_tile);
            return;
        };
        let (cols, rows) = (self.cfg.pages[page_idx].cols, self.cfg.pages[page_idx].rows);
        let mut delete = false;
        let mut duplicate = false;
        let t: &mut Tile = &mut self.cfg.pages[page_idx].tiles[i];

        egui::Grid::new("tile_grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label(tx.kind);
            let mut kind = t.kind;
            egui::ComboBox::from_id_salt("tile_kind").selected_text(kind_name(lang, kind)).show_ui(ui, |ui| {
                for k in Kind::ALL {
                    ui.selectable_value(&mut kind, k, kind_name(lang, k));
                }
            });
            if kind != t.kind {
                t.kind = kind;
                t.show = None;
            }
            ui.end_row();

            ui.label(tx.title);
            let mut title = t.title.clone().unwrap_or_default();
            if ui.add(egui::TextEdit::singleline(&mut title).hint_text(t.kind.default_title())).changed() {
                t.title = (!title.trim().is_empty()).then_some(title);
            }
            ui.end_row();

            ui.label(tx.color);
            ui.horizontal(|ui| {
                let mut rgb = t.color().0;
                if ui.color_edit_button_srgb(&mut rgb).changed() {
                    t.color = Some(to_hex(image::Rgb(rgb)));
                }
                if t.color.is_some() && ui.small_button(tx.reset).clicked() {
                    t.color = None;
                }
            });
            ui.end_row();

            ui.label(tx.position);
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut t.col).range(0..=cols - 1));
                ui.add(egui::DragValue::new(&mut t.row).range(0..=rows - 1));
            });
            ui.end_row();
            ui.label(tx.size);
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut t.w).range(1..=cols - t.col.min(cols - 1)));
                ui.add(egui::DragValue::new(&mut t.h).range(1..=rows - t.row.min(rows - 1)));
            });
            ui.end_row();
        });
        t.w = t.w.clamp(1, cols - t.col.min(cols - 1));
        t.h = t.h.clamp(1, rows - t.row.min(rows - 1));

        // Which parts to show.
        let elements = t.kind.elements();
        if !elements.is_empty() {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.strong(tx.show);
                if t.show.is_some() && ui.small_button(tx.defaults_short).clicked() {
                    t.show = None;
                }
            });
            for (id, label, _) in elements {
                let mut on = t.shows(id);
                if ui.checkbox(&mut on, element_name(lang, id, label)).changed() {
                    let mut list: Vec<String> =
                        elements.iter().filter(|(e, _, _)| t.shows(e)).map(|(e, _, _)| e.to_string()).collect();
                    if on {
                        list.push(id.to_string());
                    } else {
                        list.retain(|e| e != id);
                    }
                    t.show = Some(list);
                }
            }
        }

        ui.checkbox(&mut t.osd_hide, if lang == Lang::Pl { "Ukryj w OSD" } else { "Hide in the overlay" });

        if t.kind == Kind::Network {
            ui.add_space(4.0);
            ui.label(tx.adapter);
            let current = if t.sensor.is_empty() { tx.adapter_first.to_string() } else { t.sensor.clone() };
            egui::ComboBox::from_id_salt("net_adapter").selected_text(current).width(260.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut t.sensor, String::new(), tx.adapter_first);
                for n in stats.iter().flat_map(|s| &s.nets) {
                    ui.selectable_value(&mut t.sensor, n.name.clone(), &n.name);
                }
            });
        }

        if t.kind == Kind::Sensor {
            ui.add_space(4.0);
            ui.strong(tx.sensor);
            let sensors = stats.as_ref().map(|s| s.lhm_sensors.as_slice()).unwrap_or(&[]);
            match sensors.iter().find(|s| s.id == t.sensor) {
                Some(s) => ui.label(format!("{} - {:.1} {} ({})", s.name, s.value, s.unit, s.hardware)),
                None if t.sensor.is_empty() => ui.weak(tx.sensor_none),
                None => ui.weak(&t.sensor),
            };
            if sensors.is_empty() {
                ui.weak(tx.sensor_needs_lhm);
            } else {
                ui.add(egui::TextEdit::singleline(&mut self.sensor_filter).hint_text(tx.sensor_search));
                let f = self.sensor_filter.to_lowercase();
                // Grouped by device; a row shows just the sensor name and value.
                egui::ScrollArea::vertical().max_height(260.0).id_salt("sensors").show(ui, |ui| {
                    let mut hardware: Vec<&str> = Vec::new();
                    for s in sensors {
                        if !hardware.contains(&s.hardware.as_str()) {
                            hardware.push(&s.hardware);
                        }
                    }
                    for hw in hardware {
                        let rows: Vec<_> = sensors
                            .iter()
                            .filter(|s| s.hardware == hw)
                            .filter(|s| {
                                f.is_empty()
                                    || [&s.name, &s.hardware, &s.kind, &s.id].iter().any(|x| x.to_lowercase().contains(&f))
                            })
                            .collect();
                        if rows.is_empty() {
                            continue;
                        }
                        let has_selected = rows.iter().any(|s| s.id == t.sensor);
                        egui::CollapsingHeader::new(hw)
                            .id_salt(("hw", hw))
                            .default_open(has_selected)
                            .open((!f.is_empty()).then_some(true))
                            .show(ui, |ui| {
                                let mut kind = "";
                                for s in rows {
                                    if s.kind != kind {
                                        kind = &s.kind;
                                        ui.weak(kind);
                                    }
                                    let digits = if s.value.abs() >= 100.0 { 0 } else { 1 };
                                    let text = format!("{}   {:.*} {}", s.name, digits, s.value, s.unit);
                                    if ui.selectable_label(t.sensor == s.id, text).on_hover_text(&s.id).clicked() {
                                        t.sensor = s.id.clone();
                                    }
                                }
                            });
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label(tx.scale_max);
                let mut auto = t.max.is_none();
                if ui.checkbox(&mut auto, tx.auto).changed() {
                    t.max = if auto { None } else { Some(100.0) };
                }
                if let Some(m) = &mut t.max {
                    ui.add(egui::DragValue::new(m).range(0.1..=100_000.0).speed(1.0));
                }
            });
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            duplicate = ui.button(tx.duplicate).clicked();
            delete = ui.button(tx.delete_tile).clicked();
        });

        let page = &mut self.cfg.pages[page_idx];
        if duplicate {
            let mut copy = page.tiles[i].clone();
            if let Some((c, r)) = editor::free_cell(page) {
                (copy.col, copy.row, copy.w, copy.h) = (c, r, 1, 1);
                page.tiles.push(copy);
                self.sel = Some(page.tiles.len() - 1);
            } else {
                self.note = Note::Error(tx.no_free_cell.into());
            }
        }
        if delete {
            page.tiles.remove(i);
            self.sel = None;
                self.esel = None;
        self.extra.clear();
        }
    }

    fn general_ui(&mut self, ui: &mut egui::Ui, stats: &Option<Stats>) {
        let tx = self.t();
        let lang = self.prefs.language;
        let mut lhm_url_changed = false;
        let c = &mut self.cfg;
        egui::Grid::new("general").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label(tx.refresh);
            ui.add(egui::Slider::new(&mut c.interval_ms, 200..=5000).step_by(100.0));
            ui.end_row();
            ui.label(if lang == Lang::Pl { "Klatki/s" } else { "Frames/s" });
            ui.add(egui::Slider::new(&mut c.fps, 1..=20)).on_hover_text(if lang == Lang::Pl {
                "Płynność animacji (wskaźniki, sekundnik, GIF). Panel przyjmuje ok. 12-15 klatek/s."
            } else {
                "Animation smoothness (gauges, second hand, GIFs). The panel accepts about 12-15 frames/s."
            });
            ui.end_row();
            ui.label(if lang == Lang::Pl { "Jakość JPEG" } else { "JPEG quality" });
            ui.add(egui::Slider::new(&mut c.quality, 30..=100));
            ui.end_row();
            ui.label(tx.rotation);
            egui::ComboBox::from_id_salt("rotate").selected_text(format!("{}°", c.rotate)).show_ui(ui, |ui| {
                for r in [0u32, 90, 180, 270] {
                    ui.selectable_value(&mut c.rotate, r, format!("{r}°"));
                }
            });
            ui.end_row();
            ui.label(tx.brightness);
            ui.add(egui::Slider::new(&mut c.brightness, 0..=100));
            ui.end_row();
            ui.label(tx.style);
            ui.vertical(|ui| {
                let shown = if c.skin.is_empty() { i18n::style_name(lang, c.style).to_string() } else { format!("★ {}", c.skin) };
                egui::ComboBox::from_id_salt("skin").selected_text(shown).show_ui(ui, |ui| {
                    for st in Style::ALL {
                        if ui.selectable_label(c.skin.is_empty() && c.style == st, i18n::style_name(lang, st)).clicked() {
                            c.style = st;
                            c.skin.clear();
                        }
                    }
                    // The user's skins from the skins folder (read when the list opens).
                    let own = usbdctl::skin::list();
                    if !own.is_empty() {
                        ui.separator();
                    }
                    for (name, _) in own {
                        if ui.selectable_label(c.skin == name, format!("★ {name}")).clicked() {
                            c.skin = name;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    let pl = lang == Lang::Pl;
                    if ui
                        .small_button(if pl { "Eksportuj…" } else { "Export…" })
                        .on_hover_text(if pl {
                            "Zapisuje wybraną skórkę do pliku TOML: kolory, czcionkę, tekstury i dodatki. Zmień go w edytorze tekstu i zaimportuj jako nową skórkę."
                        } else {
                            "Saves the selected skin to a TOML file: colours, font, textures and extras. Edit it in a text editor and import it as a new skin."
                        })
                        .clicked()
                    {
                        let name = if c.skin.is_empty() { format!("{:?}", c.style).to_lowercase() } else { usbdctl::skin::file_stem(&c.skin) };
                        if let Some(p) = rfd::FileDialog::new().add_filter("usbdctl skin", &["toml"]).set_file_name(format!("{name}.toml")).save_file() {
                            self.skin_msg = Some(match usbdctl::skin::export(c.style, &c.skin, &p) {
                                Ok(()) => (false, format!("{} {}", if pl { "Zapisano" } else { "Saved" }, p.display())),
                                Err(e) => (true, e),
                            });
                        }
                    }
                    if ui
                        .small_button(if pl { "Importuj…" } else { "Import…" })
                        .on_hover_text(if pl {
                            "Sprawdza plik skórki (TOML), kopiuje go do folderu skins i wybiera tę skórkę."
                        } else {
                            "Checks a skin file (TOML), copies it to the skins folder and selects it."
                        })
                        .clicked()
                    {
                        if let Some(p) = rfd::FileDialog::new().add_filter("usbdctl skin", &["toml"]).pick_file() {
                            self.skin_msg = Some(match usbdctl::skin::import(&p) {
                                Ok(name) => {
                                    c.skin = name.clone();
                                    (false, format!("{} \"{name}\"", if pl { "Zaimportowano skórkę" } else { "Imported skin" }))
                                }
                                Err(e) => (true, e),
                            });
                        }
                    }
                    if ui.small_button(if pl { "Folder" } else { "Folder" }).on_hover_text(usbdctl::skin::dir().display().to_string()).clicked() {
                        let _ = std::fs::create_dir_all(usbdctl::skin::dir());
                        let _ = std::process::Command::new("explorer").arg(usbdctl::skin::dir()).spawn();
                    }
                });
                if let Some((err, m)) = &self.skin_msg {
                    let col = if *err { Color32::from_rgb(230, 90, 90) } else { Color32::from_rgb(90, 200, 120) };
                    ui.colored_label(col, m);
                }
            });
            ui.end_row();
            ui.label(tx.lhm_url);
            if ui.text_edit_singleline(&mut c.lhm_url).changed() {
                lhm_url_changed = true;
            }
            ui.end_row();
            ui.label(tx.font);
            ui.horizontal(|ui| {
                if ui.button(tx.browse).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("TTF / OTF", &["ttf", "otf", "ttc"]).pick_file() {
                        c.font = p.display().to_string();
                    }
                }
                ui.add(egui::TextEdit::singleline(&mut c.font).hint_text(tx.font_hint));
            });
            ui.end_row();
        });
        if lhm_url_changed {
            self.lhm.set_params(&self.prefs.lhm_path, &self.cfg.lhm_url);
        }
        ui.add_space(6.0);
        self.lhm_ui(ui, stats);
    }

    fn lhm_ui(&mut self, ui: &mut egui::Ui, stats: &Option<Stats>) {
        let tx = self.t();
        let st = self.lhm.state();
        let answering = stats.as_ref().is_some_and(|s| s.lhm);
        let (ok, warn, bad) =
            (Color32::from_rgb(90, 200, 120), Color32::from_rgb(240, 170, 60), Color32::from_rgb(230, 90, 90));
        ui.strong(tx.lhm_section);
        match stats {
            Some(s) if s.lhm => {
                ui.colored_label(ok, format!("{} ({})", tx.lhm_ok, s.lhm_sensors.len()));
            }
            _ => {
                ui.colored_label(warn, tx.lhm_missing);
            }
        }
        if !st.local {
            ui.weak(tx.lhm_remote);
            return;
        }
        match &st.exe {
            Some(p) => {
                ui.weak(p.display().to_string());
            }
            None => {
                ui.weak(tx.lhm_not_found);
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(tx.lhm_pick).clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("LibreHardwareMonitor", &["exe"]).pick_file() {
                    self.prefs.lhm_path = p.display().to_string();
                    self.save_prefs();
                    self.lhm.set_params(&self.prefs.lhm_path, &self.cfg.lhm_url);
                }
            }
            if st.exe.is_none() {
                ui.hyperlink_to(tx.lhm_download, "https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases");
            }
        });
        ui.label(if st.task { tx.lhm_task_on } else { tx.lhm_task_off });
        if st.exe.is_some() && !st.config_ok {
            ui.weak(tx.lhm_config_off);
        }
        if st.busy.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tx.lhm_busy);
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                if st.exe.is_some()
                    && (!st.task || !st.config_ok)
                    && ui.button(tx.lhm_setup).on_hover_text(tx.lhm_setup_hint).clicked()
                {
                    self.lhm.act(lhmctl::Action::Setup);
                }
                if st.task && !answering && ui.button(tx.lhm_run).clicked() {
                    self.lhm.act(lhmctl::Action::Run);
                }
                if st.task && ui.button(tx.lhm_remove).clicked() {
                    self.lhm.act(lhmctl::Action::Remove);
                }
            });
        }
        match &st.last {
            Some((_, Ok(()))) => {
                ui.colored_label(ok, tx.lhm_done);
            }
            Some((_, Err(e))) => {
                ui.colored_label(bad, format!("{}: {e}", tx.lhm_failed));
            }
            None => {}
        }
        self.sensor_choice_ui(ui, stats);
        self.pawnio_ui(ui, stats);
    }

    fn osd_ui(&mut self, ui: &mut egui::Ui) {
        let lang = self.prefs.language;
        let l = |pl: &'static str, en: &'static str| if lang == Lang::Pl { pl } else { en };
        let pages: Vec<String> = self.cfg.pages.iter().enumerate().map(|(i, p)| format!("{}. {}", i + 1, p.name)).collect();
        let o = &mut self.cfg.osd;
        ui.checkbox(&mut o.enabled, l("Pokazuj nakładkę na pulpicie", "Show the overlay on the desktop"));
        ui.add_enabled_ui(o.enabled, |ui| {
            egui::Grid::new("osd_grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label(l("Strona", "Page"));
                let current = if o.page == 0 { l("jak na panelu", "same as the panel").to_string() } else { pages.get(o.page - 1).cloned().unwrap_or_default() };
                egui::ComboBox::from_id_salt("osd_page").selected_text(current).show_ui(ui, |ui| {
                    ui.selectable_value(&mut o.page, 0, l("jak na panelu", "same as the panel"));
                    for (i, name) in pages.iter().enumerate() {
                        ui.selectable_value(&mut o.page, i + 1, name);
                    }
                });
                ui.end_row();
                ui.label(l("Skala", "Scale"));
                ui.vertical(|ui| {
                    ui.add(egui::Slider::new(&mut o.scale, 0.1..=2.0).step_by(0.05));
                    ui.horizontal(|ui| {
                        for pct in [25u32, 50, 75, 100, 150] {
                            if ui.small_button(format!("{pct}%")).clicked() {
                                o.scale = pct as f32 / 100.0;
                            }
                        }
                    });
                });
                ui.end_row();
                ui.label(l("Róg ekranu", "Screen corner"));
                ui.vertical(|ui| {
                    // 3x3 picker: corners, edge centres, centre.
                    let marks = ["↖", "↑", "↗", "←", "•", "→", "↙", "↓", "↘"];
                    for row in 0..3 {
                        ui.horizontal(|ui| {
                            for col in 0..3 {
                                let a = usbdctl::config::Anchor::GRID[row * 3 + col];
                                if ui.selectable_label(o.anchor == a, marks[row * 3 + col]).clicked() && o.anchor != a {
                                    o.anchor = a;
                                    (o.x, o.y) = (20, 20);
                                    if a.sides().0 == 0 {
                                        o.x = 0;
                                    }
                                    if a.sides().1 == 0 {
                                        o.y = 0;
                                    }
                                }
                            }
                        });
                    }
                });
                ui.end_row();
                ui.label(l("Monitor", "Monitor"));
                let mons = osd::monitors();
                let label = |i: usize| -> String {
                    if i == 0 {
                        l("główny", "primary").to_string()
                    } else {
                        mons.get(i - 1).map(|m| m.label(i)).unwrap_or_else(|| format!("{i}"))
                    }
                };
                egui::ComboBox::from_id_salt("osd_mon").selected_text(label(o.monitor)).show_ui(ui, |ui| {
                    for i in 0..=mons.len() {
                        ui.selectable_value(&mut o.monitor, i, label(i));
                    }
                });
                ui.end_row();
                ui.label(l("Krycie [%]", "Opacity [%]"));
                ui.add(egui::Slider::new(&mut o.opacity, 10..=100));
                ui.end_row();
                ui.label(l("Odstęp od rogu X, Y", "Offset from the corner X, Y"));
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut o.x).speed(2.0));
                    ui.add(egui::DragValue::new(&mut o.y).speed(2.0));
                });
                ui.end_row();
                ui.label(l("Skrót", "Shortcut"));
                ui.add(egui::TextEdit::singleline(&mut o.hotkey).hint_text("Ctrl+Shift+O").desired_width(140.0));
                ui.end_row();
            });
            ui.checkbox(&mut o.click_through, l("Kliknięcia przechodzą przez nakładkę", "Clicks pass through the overlay"))
                .on_hover_text(l("Wyłącz, żeby przeciągnąć nakładkę myszą w nowe miejsce.", "Turn off to drag the overlay with the mouse."));
            ui.checkbox(&mut o.transparent, l("Przezroczyste tło (tylko kafelki i elementy)", "Transparent background (tiles and elements only)"));
            ui.checkbox(&mut o.crop, l("Przytnij do zawartości (róg przylega do tego, co narysowane)", "Crop to content (the corner hugs what is drawn)"));
            ui.weak(l("Kółko myszy nad nakładką zmienia skalę (gdy kliknięcia nie przechodzą).", "Mouse wheel over the overlay changes the scale (when clicks don't pass through)."));
            if let Some(err) = self.osd.hotkey_error.lock().unwrap().clone() {
                ui.colored_label(Color32::from_rgb(230, 90, 90), err);
            } else if self.osd.hidden_by_hotkey.load(Ordering::SeqCst) {
                ui.weak(format!("{} {}", l("Ukryta skrótem - naciśnij", "Hidden by the shortcut - press"), o.hotkey));
            }
            ui.weak(l("Zmiany widać od razu; Zapisz, by zostały po restarcie.", "Changes show at once; Save to keep them."));
        });
    }

    fn fps_ui(&mut self, ui: &mut egui::Ui, stats: &Option<Stats>) {
        let lang = self.prefs.language;
        let l = |pl: &'static str, en: &'static str| if lang == Lang::Pl { pl } else { en };
        let (ok, warn, bad) = (Color32::from_rgb(90, 200, 120), Color32::from_rgb(240, 170, 60), Color32::from_rgb(230, 90, 90));
        // These two settings take effect at once: they go straight into the
        // saved config.toml (other unsaved edits stay unsaved).
        let (mut enabled, mut exe) = (self.cfg.game_fps, self.cfg.presentmon.clone());
        let mut changed = ui.checkbox(&mut enabled, l("Mierz FPS gier", "Measure game FPS")).changed();
        let found = if exe.is_empty() { usbdctl::fps::find(&usbdctl::exe_dir()) } else { Some(PathBuf::from(&exe)) };
        match &found {
            Some(p) if p.is_file() => {
                ui.weak(p.display().to_string());
            }
            _ => {
                ui.colored_label(warn, l("PresentMon nie znaleziony - wskaż PresentMon-x.y.z-x64.exe", "PresentMon not found - locate PresentMon-x.y.z-x64.exe"));
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(l("Wskaż PresentMon…", "Locate PresentMon…")).clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("PresentMon", &["exe"]).pick_file() {
                    exe = p.display().to_string();
                    changed = true;
                }
            }
            if !exe.is_empty() && ui.small_button(l("Szukaj automatycznie", "Find automatically")).clicked() {
                exe.clear();
                changed = true;
            }
            ui.hyperlink_to(l("Pobierz PresentMon", "Download PresentMon"), "https://github.com/GameTechDev/PresentMon/releases");
        });
        if let Some(name) = exe.rsplit(['\\', '/']).next().filter(|n| !n.is_empty() && !usbdctl::fps::is_console_exe(n)) {
            ui.colored_label(warn, format!("{name}: {}", l("to nie jest wersja konsolowa (potrzebny PresentMon-x.y.z-x64.exe)", "not the console app (PresentMon-x.y.z-x64.exe is needed)")));
        }
        if changed {
            self.cfg.game_fps = enabled;
            self.cfg.presentmon = exe.clone();
            self.saved.game_fps = enabled;
            self.saved.presentmon = exe;
            self.committed.game_fps = self.saved.game_fps;
            self.committed.presentmon = self.saved.presentmon.clone();
            if let Err(e) = self.saved.save(&self.cfg_path) {
                self.note = Note::Error(format!("{e:#}"));
            }
        }

        if self.fps_access {
            ui.colored_label(ok, l("Dostęp do pomiaru: jest (Performance Log Users)", "Access: granted (Performance Log Users)"));
        } else {
            ui.colored_label(warn, l("Konto nie należy do grupy „Performance Log Users” - PresentMon nie ruszy bez niej.", "Your account is not in \"Performance Log Users\" - PresentMon needs it."));
            let pending = self.fps_join.lock().unwrap().clone();
            match pending {
                Some(Ok(())) => {
                    ui.colored_label(ok, l("Dodano. Wyloguj się i zaloguj ponownie, by zadziałało.", "Added. Sign out and in again for it to take effect."));
                }
                Some(Err(e)) => {
                    ui.colored_label(bad, e);
                }
                None => {}
            }
            if ui.button(l("Nadaj dostęp (UAC)", "Grant access (UAC)")).clicked() {
                let slot = self.fps_join.clone();
                std::thread::spawn(move || {
                    *slot.lock().unwrap() = Some(usbdctl::task::join_perf_log_users());
                });
            }
        }

        let st = usbdctl::fps::status();
        if let Some(e) = &st.error {
            ui.colored_label(bad, e);
        }
        if self.cfg.game_fps {
            if st.running {
                ui.colored_label(ok, format!("{} - {} {}", l("PresentMon działa", "PresentMon is running"), st.frames, l("klatek odebrano", "frames received")));
                if st.apps.is_empty() {
                    ui.weak(l("Teraz nic nie renderuje klatek - uruchom grę.", "Nothing is presenting frames right now - start a game."));
                } else {
                    let list: Vec<String> = st.apps.iter().take(4).map(|(a, n)| format!("{a} {n}/s")).collect();
                    ui.weak(format!("{}: {}", l("Rysują", "Presenting"), list.join(", ")));
                }
                if let Some(f) = stats.as_ref().and_then(|s| s.fps.as_ref()) {
                    ui.colored_label(ok, format!("{} - {:.0} FPS, {:.1} ms, 1% low {:.0}", f.app, f.fps, f.frametime_ms, f.low1));
                }
            } else if st.exe.is_some() {
                ui.colored_label(warn, l("PresentMon uruchamia się albo się zakończył - ponawiam co 10 s.", "PresentMon is starting or has exited - retrying every 10 s."));
            }
        }
        ui.weak(l("Odczyty: Gra - FPS / czas klatki / 1% low; {app} w tekście = nazwa gry.", "Readings: Game FPS / frame time / 1% low; {app} in text = game name."));
    }

    fn app_ui(&mut self, ui: &mut egui::Ui) {
        let tx = self.t();
        ui.horizontal(|ui| {
            ui.label(tx.language);
            let mut lang = self.prefs.language;
            ui.selectable_value(&mut lang, Lang::Pl, "Polski");
            ui.selectable_value(&mut lang, Lang::En, "English");
            if lang != self.prefs.language {
                self.prefs.language = lang;
                if let Some(tr) = &self.tray {
                    tr.set_texts(t(lang));
                }
                *self.icons.lock().unwrap() = icons_cfg(&self.prefs);
                self.save_prefs();
            }
        });
        let mut auto = self.autostart;
        if ui.checkbox(&mut auto, tx.autostart).changed() {
            match AUTOSTART.set(&exe_path(), auto) {
                Ok(()) => self.autostart = auto,
                Err(e) => self.note = Note::Error(e),
            }
        }
        ui.add_enabled_ui(self.tray.is_some(), |ui| {
            if ui.checkbox(&mut self.prefs.close_to_tray, tx.close_to_tray).changed() {
                self.save_prefs();
            }
        });
        ui.add_space(4.0);
        ui.label(tx.tray_temps);
        let mut changed = false;
        for (name, ic) in [("CPU", &mut self.prefs.tray_cpu), ("GPU", &mut self.prefs.tray_gpu)] {
            ui.horizontal(|ui| {
                changed |= ui.checkbox(&mut ic.show, name).changed();
                ui.add_enabled_ui(ic.show, |ui| {
                    changed |= ui.color_edit_button_srgb(&mut ic.color).changed();
                });
            });
        }
        ui.weak(tx.tray_temps_hint);
        if changed {
            self.save_prefs();
            *self.icons.lock().unwrap() = icons_cfg(&self.prefs);
        }
        ui.add_space(4.0);
        if ui.button(tx.open_folder).clicked() {
            let _ = std::process::Command::new("explorer").arg(usbdctl::exe_dir()).spawn();
        }
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui) {
        let tx = self.t();
        let dirty = self.cfg != self.saved;
        ui.horizontal(|ui| {
            if ui.add_enabled(dirty, egui::Button::new(egui::RichText::new(tx.save).strong())).clicked() {
                self.save();
            }
            if ui.add_enabled(dirty, egui::Button::new(tx.revert)).clicked() {
                self.cfg = self.saved.clone();
                self.sel = None;
                self.esel = None;
        self.extra.clear();
                self.note = Note::Loaded;
            }
            if ui.button(tx.defaults).clicked() {
                self.cfg = Config::default_config();
                self.page = 0;
                self.sel = None;
                self.esel = None;
        self.extra.clear();
            }
            ui.separator();
            let warn = Color32::from_rgb(240, 170, 60);
            match (&self.note, dirty) {
                (Note::Error(e), _) => {
                    ui.colored_label(Color32::from_rgb(230, 90, 90), format!("{}: {e}", tx.save_failed));
                }
                (_, true) => {
                    ui.colored_label(warn, tx.unsaved);
                }
                (Note::Saved, false) => {
                    ui.label(tx.saved);
                }
                (Note::Imported(files), false) => {
                    let lang = self.prefs.language;
                    let head = if lang == Lang::Pl { "Przeniesiono ustawienia z" } else { "Settings carried over from" };
                    ui.colored_label(Color32::from_rgb(90, 200, 120), format!("{head}: {}", files.join(", ")));
                }
                (Note::Loaded, false) => {
                    ui.weak(format!("{} - {}", tx.loaded, self.cfg_path.display()));
                }
            }
        });
    }

    // ---- window / tray -----------------------------------------------------------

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
        // eframe shows the window after the first frame, so with --tray keep
        // hiding it for a moment.
        if self.start_hidden && self.tray.is_some() {
            let started = *self.started.get_or_insert_with(Instant::now);
            if started.elapsed() < Duration::from_millis(1500) {
                tray::hide_window(&self.hwnd);
                ctx.request_repaint_after(Duration::from_millis(50));
            } else {
                self.start_hidden = false;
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

/// Before the app exits: end the elevated helper and our own PresentMon, so
/// nothing keeps running after Quit. The helper comes back with its task at logon
/// or when the app starts again.
pub(crate) fn shutdown() {
    let _ = usbdctl::helper::stop(std::time::Duration::from_millis(500));
    usbdctl::fps::ensure_with(false, "", false);
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        shutdown();
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.window_events(ctx, frame);
        self.refresh_preview(ctx);
        let stats = self.stats();
        let tx = self.t();

        // Editing shortcuts (left to text fields while they have focus).
        if !ctx.wants_keyboard_input() {
            let (z, y, shift_z, c, v, d, del, dx, dy, big) = ctx.input(|i| {
                let cmd = i.modifiers.command;
                let k = |key| i.key_pressed(key);
                (
                    cmd && !i.modifiers.shift && k(egui::Key::Z),
                    cmd && k(egui::Key::Y),
                    cmd && i.modifiers.shift && k(egui::Key::Z),
                    cmd && k(egui::Key::C),
                    cmd && k(egui::Key::V),
                    cmd && k(egui::Key::D),
                    k(egui::Key::Delete),
                    k(egui::Key::ArrowRight) as i32 - k(egui::Key::ArrowLeft) as i32,
                    k(egui::Key::ArrowDown) as i32 - k(egui::Key::ArrowUp) as i32,
                    i.modifiers.shift,
                )
            });
            if z {
                self.undo();
            }
            if y || shift_z {
                self.redo();
            }
            if c && self.esel.is_some() {
                self.copy_selection();
            }
            if v {
                self.paste();
            }
            if d && self.esel.is_some() {
                self.copy_selection();
                self.paste();
            }
            if self.esel.is_some() {
                if del {
                    self.delete_selection();
                } else if dx != 0 || dy != 0 {
                    let step = if big { 10.0 } else { 1.0 };
                    let sel = self.selected();
                    let page = self.page_mut();
                    for i in sel {
                        if let Some(e) = page.elements.get_mut(i) {
                            e.x += dx as f32 * step;
                            e.y += dy as f32 * step;
                        }
                    }
                }
            }
        }
        // Delete key removes the selected tile.
        if self.sel.is_some() && !ctx.wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
            if let Some(i) = self.sel.take() {
                let page = self.page_mut();
                if i < page.tiles.len() {
                    page.tiles.remove(i);
                }
            }
        }

        egui::TopBottomPanel::bottom("bar").show(ctx, |ui| {
            ui.add_space(4.0);
            self.bottom_bar(ui);
            ui.add_space(2.0);
        });
        egui::TopBottomPanel::top("views").show(ctx, |ui| {
            ui.add_space(4.0);
            self.view_tabs(ui);
            ui.add_space(2.0);
        });
        egui::SidePanel::right("inspector").resizable(true).default_width(340.0).min_width(280.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(6.0);
                if self.view == View::Panel {
                    self.elements_panel(ui, &stats);
                    if self.esel.is_none() {
                        self.tile_ui(ui, &stats);
                    }
                    ui.add_space(10.0);
                }
                egui::CollapsingHeader::new(tx.general).default_open(true).show(ui, |ui| self.general_ui(ui, &stats));
                let lang = self.prefs.language;
                egui::CollapsingHeader::new(if lang == Lang::Pl { "Nakładka na pulpicie (OSD)" } else { "Desktop overlay (OSD)" })
                    .default_open(false)
                    .show(ui, |ui| self.osd_ui(ui));
                egui::CollapsingHeader::new(if lang == Lang::Pl { "FPS w grach (PresentMon)" } else { "Game FPS (PresentMon)" })
                    .default_open(false)
                    .show(ui, |ui| self.fps_ui(ui, &stats));
                egui::CollapsingHeader::new(tx.application).default_open(false).show(ui, |ui| self.app_ui(ui));
            });
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.view == View::DeepCool {
                self.deepcool_ui(ui, &stats);
                return;
            }
            self.header_ui(ui);
            ui.separator();
            self.pages_ui(ui);
            ui.add_space(4.0);
            self.toolbar_ui(ui);
            ui.add_space(4.0);
            self.preview_ui(ui);
            ui.add_space(6.0);
            self.add_tile_ui(ui);
        });

        self.presets_window(ctx);
        if let Some((x, y)) = self.osd.dragged_to.lock().unwrap().take() {
            (self.cfg.osd.x, self.cfg.osd.y) = (x, y);
        }
        let wheel = self.osd.wheel.swap(0, Ordering::SeqCst);
        if wheel != 0 {
            let s = self.cfg.osd.scale * 1.1f32.powi(wheel);
            self.cfg.osd.scale = (s.clamp(0.1, 2.0) * 100.0).round() / 100.0;
        }
        {
            let mut shared = self.osd_cfg.lock().unwrap();
            if *shared != self.cfg {
                *shared = self.cfg.clone();
            }
        }
        self.track_history(ctx);

        // Poll the controller for new readings / connection changes.
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

/// egui's built-in fonts lack arrows and other symbols used on the toolbar;
/// add Segoe UI Symbol (and Segoe UI for wider Latin coverage) as fallbacks.
fn install_symbol_font(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    for (name, file) in [("segoe_ui", "segoeui.ttf"), ("segoe_symbol", "seguisym.ttf")] {
        let path = std::path::Path::new(r"C:\Windows\Fonts").join(file);
        if let Ok(bytes) = std::fs::read(&path) {
            defs.font_data.insert(name.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                defs.families.entry(family).or_default().push(name.to_owned());
            }
        }
    }
    ctx.set_fonts(defs);
}

fn icons_cfg(p: &Prefs) -> tempicons::IconsCfg {
    tempicons::IconsCfg { cpu: p.tray_cpu, gpu: p.tray_gpu, no_reading: t(p.language).no_reading }
}

/// If the app already runs, bring its window up and quit this copy.
fn activate_running_instance() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow};
    let w: Vec<u16> = i18n::PL.window_title.encode_utf16().chain(Some(0)).collect();
    let h = unsafe { FindWindowW(std::ptr::null(), w.as_ptr()) };
    if h.is_null() {
        return false;
    }
    unsafe {
        ShowWindow(h, SW_RESTORE);
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
    }
    true
}

fn main() -> eframe::Result {
    let mut start_hidden = false;
    let mut path = usbdctl::exe_dir().join("config.toml");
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
    let lang = Prefs::load(&usbdctl::exe_dir().join("gui.toml")).language;
    let (rgba, n) = tray::icon_rgba();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(t(lang).window_title)
            .with_icon(Arc::new(egui::IconData { rgba, width: n, height: n }))
            .with_inner_size([1280.0, 760.0])
            .with_min_inner_size([900.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native("usbdctl-app", options, Box::new(move |cc| Ok(Box::new(App::new(cc, path, start_hidden)))))
}
