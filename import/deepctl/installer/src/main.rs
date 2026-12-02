//! deepctl-setup.exe — instalator i wersja portable w jednym pliku.
//!
//! Instalacja (bez uprawnień administratora, tylko dla bieżącego użytkownika):
//!   pliki do wybranego folderu, skrót w Menu Start, wpis w „Aplikacje zainstalowane”
//!   z deinstalatorem, opcjonalnie skrót na pulpicie i autostart.
//! Portable: same pliki w dowolnym folderze (np. na pendrive), bez wpisów w systemie.
//!
//!   deepctl-setup.exe                       okno instalatora
//!   deepctl-setup.exe --uninstall           okno deinstalacji (tak uruchamia go Windows)
//!   deepctl-setup.exe --silent --dir X [--portable] [--desktop] [--autostart] [--launch]
//!   deepctl-setup.exe --silent --uninstall [--dir X] [--remove-settings]
#![windows_subsystem = "windows"]

mod setup;

use eframe::egui::{self, RichText};
use setup::{Options, Sys};
use std::path::PathBuf;
use std::sync::Arc;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

struct App {
    sys: Sys,
    en: bool,
    uninstall_mode: bool,
    opts: Options,
    dir_text: String,
    dir_edited: bool,
    existing: Option<(PathBuf, String)>,
    remove_settings: bool,
    log: Vec<(bool, String)>, // (błąd?, tekst)
    done: bool,
}

impl App {
    fn new(uninstall_mode: bool) -> Self {
        let sys = Sys::real();
        let existing = sys.existing_install();
        let opts = Options {
            dir: existing.as_ref().map(|(d, _)| d.clone()).unwrap_or_else(setup::default_install_dir),
            portable: false,
            desktop: false,
            autostart: false,
            launch: true,
        };
        let dir_text = opts.dir.display().to_string();
        App {
            sys,
            en: false,
            uninstall_mode,
            opts,
            dir_text,
            dir_edited: false,
            existing,
            remove_settings: false,
            log: vec![],
            done: false,
        }
    }

    fn report(&mut self, res: Result<Vec<String>, String>) {
        match res {
            Ok(lines) => {
                self.log.extend(lines.into_iter().map(|l| (false, l)));
                self.done = true;
            }
            Err(e) => self.log.push((true, e)),
        }
    }

    fn install_ui(&mut self, ui: &mut egui::Ui) {
        let en = self.en;
        let s = move |pl: &'static str, e: &'static str| if en { e } else { pl };
        ui.label(s(
            "Program steruje ekranem obudowy DeepCool CH270 / CH170 / CH690 DIGITAL. Nie wymaga uprawnień administratora.",
            "Controls the display of DeepCool CH270 / CH170 / CH690 DIGITAL cases. No administrator rights needed.",
        ));
        ui.add_space(4.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(RichText::new(s("Odczyty czujników", "Sensor readings")).strong());
            ui.label(s(
                "Temperaturę i moc CPU oraz obroty wentylatorów Windows udostępnia tylko przez sterownik. Dwie drogi:\n\
                 • LibreHardwareMonitor (zalecane, wszystkie odczyty): rozpakuj go do folderu programu — \
                 aplikacja sama go ustawi i uruchomi w tle.\n\
                 • Tryb zapasowy: sam sterownik PawnIO (pawnio.eu) — temperatura i moc CPU, bez wentylatorów.\n\
                 W obu przypadkach aplikacja raz zapyta o zgodę administratora.",
                "Windows exposes CPU temperature, CPU power and fan speeds only through a driver. Two ways:\n\
                 • LibreHardwareMonitor (recommended, all readings): extract it into the program folder — \
                 the app sets it up and runs it in the background.\n\
                 • Fallback: just the PawnIO driver (pawnio.eu) — CPU temperature and power, no fans.\n\
                 Either way the app asks for administrator approval once.",
            ));
            if ui.link(s("Strona pobierania LibreHardwareMonitor", "LibreHardwareMonitor download page")).clicked() {
                let _ = std::process::Command::new("explorer")
                    .arg("https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases/latest")
                    .spawn();
            }
            if ui.link(s("Strona PawnIO (tryb zapasowy)", "PawnIO page (fallback)")).clicked() {
                let _ = std::process::Command::new("explorer").arg("https://pawnio.eu/").spawn();
            }
        });
        // poprzednia wersja pod starą nazwą „deepcool-ctl” (0.5) — obie naraz walczyłyby o ekran
        let old = setup::old_install();
        if let Some((d, un)) = &old {
            ui.add_space(4.0);
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.colored_label(ui.visuals().warn_fg_color, format!(
                    "{} {}. {}",
                    s("Znaleziono poprzednią wersję pod starą nazwą „deepcool-ctl” w", "Found the previous version under the old name “deepcool-ctl” in"),
                    d.display(),
                    s("Odinstaluj ją najpierw (ustawienia możesz potem skopiować: config.toml, gui.toml).",
                      "Uninstall it first (you can copy the settings afterwards: config.toml, gui.toml)."),
                ));
                if ui.button(s("Odinstaluj starą wersję", "Uninstall the old version")).clicked() {
                    let _ = std::process::Command::new(un).arg("--uninstall").spawn();
                }
            });
        }
        if let Some((d, v)) = &self.existing {
            ui.add_space(4.0);
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{} {} ({}). {}", s("Znaleziono wersję", "Found version"), v, d.display(),
                        s("Instalacja ją zaktualizuje; ustawienia zostaną.", "Installing updates it; settings are kept.")),
            );
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let before = self.opts.portable;
            ui.radio_value(&mut self.opts.portable, false, RichText::new(s("Instalacja", "Install")).strong());
            ui.radio_value(&mut self.opts.portable, true, RichText::new("Portable").strong());
            if self.opts.portable != before && !self.dir_edited {
                self.opts.dir = if self.opts.portable { setup::default_portable_dir() } else { setup::default_install_dir() };
                self.dir_text = self.opts.dir.display().to_string();
            }
        });
        ui.weak(if self.opts.portable {
            s("Same pliki w wybranym folderze (np. na pendrive). Bez skrótów i bez wpisów w systemie — \
                    żeby usunąć, wystarczy skasować folder.",
                   "Just the files in the chosen folder (e.g. a USB stick). No shortcuts, nothing registered — \
                    delete the folder to remove it.")
        } else {
            s("Skrót w Menu Start i wpis w „Aplikacje zainstalowane” (z odinstalowaniem).",
                   "Start menu shortcut and an entry in “Installed apps” (with uninstall).")
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(s("Folder:", "Folder:"));
            if ui.add(egui::TextEdit::singleline(&mut self.dir_text).desired_width(430.0)).changed() {
                self.dir_edited = true;
                self.opts.dir = PathBuf::from(self.dir_text.trim());
            }
        });
        ui.add_space(6.0);
        ui.add_enabled_ui(!self.opts.portable, |ui| {
            ui.checkbox(&mut self.opts.desktop, s("Skrót na pulpicie", "Desktop shortcut"));
            ui.checkbox(&mut self.opts.autostart, s("Uruchamiaj z Windows (schowany w zasobniku)",
                                                         "Start with Windows (hidden in the tray)"));
        });
        ui.checkbox(&mut self.opts.launch, s("Uruchom po zakończeniu", "Launch when finished"));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let label = if self.opts.portable { s("Rozpakuj", "Extract") } else { s("Zainstaluj", "Install") };
            if ui.add_enabled(!self.done && old.is_none(), egui::Button::new(RichText::new(label).strong())).clicked() {
                self.log.clear();
                let o = Options { dir: PathBuf::from(self.dir_text.trim()), ..self.opts.clone() };
                let r = setup::install(&o, &self.sys);
                self.report(r);
            }
            if self.log.last().is_some_and(|(err, _)| *err) && setup::is_running(&self.opts.dir)
                && ui.button(s("Zamknij działający deepctl", "Close the running deepctl")).clicked()
            {
                setup::stop_running(&self.opts.dir);
                self.log.push((false, s("Zamknięto. Kliknij ponownie „Zainstaluj”.",
                                             "Closed. Click “Install” again.").into()));
            }
            if self.done && ui.button(s("Otwórz folder", "Open folder")).clicked() {
                let _ = std::process::Command::new("explorer").arg(&self.opts.dir).spawn();
            }
        });
    }

    fn uninstall_ui(&mut self, ui: &mut egui::Ui) {
        let en = self.en;
        let s = move |pl: &'static str, e: &'static str| if en { e } else { pl };
        let dir = setup::self_dir();
        ui.label(format!("{} {}", s("Odinstalowanie deepctl z folderu", "Uninstall deepctl from"), dir.display()));
        ui.add_space(6.0);
        ui.checkbox(&mut self.remove_settings, s("Usuń też ustawienia (config.toml, gui.toml)",
                                                      "Also remove settings (config.toml, gui.toml)"));
        ui.add_space(10.0);
        if ui.add_enabled(!self.done, egui::Button::new(RichText::new(s("Odinstaluj", "Uninstall")).strong())).clicked() {
            self.log.clear();
            let r = setup::uninstall(&dir, self.remove_settings, &self.sys);
            self.report(r);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let en = self.en;
        let s = move |pl: &'static str, e: &'static str| if en { e } else { pl };
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(format!("deepctl {VERSION}"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.selectable_value(&mut self.en, true, "English");
                    ui.selectable_value(&mut self.en, false, "Polski");
                });
            });
            ui.separator();
            if self.uninstall_mode {
                self.uninstall_ui(ui);
            } else {
                self.install_ui(ui);
            }
            ui.add_space(8.0);
            egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                for (err, l) in &self.log {
                    if *err {
                        ui.colored_label(ui.visuals().error_fg_color, l);
                    } else {
                        ui.label(format!("✔ {l}"));
                    }
                }
                if self.done {
                    ui.add_space(4.0);
                    ui.label(RichText::new(s("Gotowe — możesz zamknąć to okno.", "Done — you can close this window.")).strong());
                }
            });
        });
    }
}

fn silent(args: &[String]) -> i32 {
    let has = |f: &str| args.iter().any(|a| a == f);
    let dir = args.iter().position(|a| a == "--dir").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    let sys = Sys::real();
    let res = if has("--uninstall") {
        setup::uninstall(&dir.unwrap_or_else(setup::self_dir), has("--remove-settings"), &sys)
    } else {
        let o = Options {
            dir: dir.unwrap_or_else(setup::default_install_dir),
            portable: has("--portable"),
            desktop: has("--desktop"),
            autostart: has("--autostart"),
            launch: has("--launch"),
        };
        setup::install(&o, &sys)
    };
    match res {
        Ok(_) => 0,
        Err(_) => 1,
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--silent") {
        std::process::exit(silent(&args));
    }
    let uninstall = args.iter().any(|a| a == "--uninstall");
    let (rgba, n) = deepctl::icon::icon_rgba();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if uninstall { "deepctl — odinstalowanie" } else { "deepctl — instalacja" })
            .with_icon(Arc::new(egui::IconData { rgba, width: n, height: n }))
            .with_inner_size([640.0, 540.0])
            .with_resizable(false),
        ..Default::default()
    };
    eframe::run_native("deepctl-setup", options, Box::new(move |_| Ok(Box::new(App::new(uninstall)))))
}
