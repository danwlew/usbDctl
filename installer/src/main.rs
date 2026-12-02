//! trofeo-setup.exe - installer and portable package in one file.
//!
//! Install (no administrator rights, current user only): files into the chosen
//! folder, Start menu shortcut, an "Installed apps" entry with uninstall,
//! optional desktop shortcut and autostart.
//! Portable: just the files in any folder (e.g. a USB stick), nothing registered.
//!
//!   trofeo-setup.exe                       installer window
//!   trofeo-setup.exe --uninstall           uninstall window (Windows starts it so)
//!   trofeo-setup.exe --silent --dir X [--portable] [--desktop] [--autostart] [--launch]
//!   trofeo-setup.exe --silent --uninstall [--dir X] [--remove-settings]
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
    log: Vec<(bool, String)>, // (error?, text)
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
            autostart: true,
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
            "Program steruje ekranem Thermalright Trofeo Vision (6,86\" i 9,16\") zamiast TRCC. \
             Nie wymaga uprawnień administratora.",
            "Drives the Thermalright Trofeo Vision display (6.86\" and 9.16\") instead of TRCC. \
             No administrator rights needed.",
        ));
        ui.add_space(4.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(RichText::new(s("Zanim zaczniesz", "Before you start")).strong());
            ui.label(s(
                "• Zamknij TRCC - oba programy naraz walczą o ekran.\n\
                 • Panel 9,16\" potrzebuje sterownika WinUSB (Zadig → Options → List All Devices → \
                 USBDISPLAY 0416:5408 → WinUSB). Panel 6,86\" działa bez instalowania sterownika.\n\
                 • Temperatura i moc CPU/GPU oraz dowolne czujniki: LibreHardwareMonitor. Aplikacja sama \
                 włączy w nim serwer WWW i autostart (jedno pytanie o zgodę administratora).\n\
                 • FPS w grach: PresentMon (Intel) - aplikacja znajdzie go po instalacji MSI albo w swoim folderze.",
                "• Close TRCC - both programs at once fight over the display.\n\
                 • The 9.16\" panel needs the WinUSB driver (Zadig → Options → List All Devices → \
                 USBDISPLAY 0416:5408 → WinUSB). The 6.86\" panel works without installing a driver.\n\
                 • CPU/GPU temperature and power plus any sensor: LibreHardwareMonitor. The app enables \
                 its web server and autostart for you (one administrator prompt).\n\
                 • Game FPS: PresentMon (Intel) - the app finds it after the MSI install or in its folder.",
            ));
            ui.horizontal(|ui| {
                if ui.link(s("Pobierz LibreHardwareMonitor", "Download LibreHardwareMonitor")).clicked() {
                    let _ = std::process::Command::new("explorer")
                        .arg("https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases/latest")
                        .spawn();
                }
                if ui.link("PresentMon").clicked() {
                    let _ = std::process::Command::new("explorer")
                        .arg("https://github.com/GameTechDev/PresentMon/releases/latest")
                        .spawn();
                }
                if ui.link("Zadig").clicked() {
                    let _ = std::process::Command::new("explorer").arg("https://zadig.akeo.ie/").spawn();
                }
            });
        });
        if let Some((d, v)) = &self.existing {
            ui.add_space(4.0);
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "{} {} ({}). {}",
                    s("Znaleziono wersję", "Found version"),
                    v,
                    d.display(),
                    s("Instalacja ją zaktualizuje; ustawienia zostaną.", "Installing updates it; settings are kept.")
                ),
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
            s(
                "Same pliki w wybranym folderze (np. na pendrive). Bez skrótów i wpisów w systemie - \
                 żeby usunąć, wystarczy skasować folder.",
                "Just the files in the chosen folder (e.g. a USB stick). No shortcuts, nothing registered - \
                 delete the folder to remove it.",
            )
        } else {
            s(
                "Skrót w Menu Start i wpis w „Aplikacje zainstalowane” (z odinstalowaniem).",
                "Start menu shortcut and an entry in “Installed apps” (with uninstall).",
            )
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
            ui.checkbox(
                &mut self.opts.autostart,
                s("Uruchamiaj z Windows (schowany w zasobniku)", "Start with Windows (hidden in the tray)"),
            );
        });
        ui.checkbox(&mut self.opts.launch, s("Uruchom po zakończeniu", "Launch when finished"));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let label = if self.opts.portable { s("Rozpakuj", "Extract") } else { s("Zainstaluj", "Install") };
            if ui.add_enabled(!self.done, egui::Button::new(RichText::new(label).strong())).clicked() {
                self.log.clear();
                let o = Options { dir: PathBuf::from(self.dir_text.trim()), ..self.opts.clone() };
                let r = setup::install(&o, &self.sys, VERSION);
                self.report(r);
            }
            if self.log.last().is_some_and(|(err, _)| *err)
                && setup::is_running(&self.opts.dir)
                && ui.button(s("Zamknij działający trofeo", "Close the running trofeo")).clicked()
            {
                setup::stop_running(&self.opts.dir);
                self.log.push((false, s("Zamknięto. Kliknij ponownie „Zainstaluj”.", "Closed. Click “Install” again.").into()));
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
        ui.label(format!("{} {}", s("Odinstalowanie trofeo z folderu", "Uninstall trofeo from"), dir.display()));
        ui.add_space(6.0);
        ui.checkbox(
            &mut self.remove_settings,
            s("Usuń też ustawienia (config.toml, gui.toml)", "Also remove settings (config.toml, gui.toml)"),
        );
        ui.weak(s(
            "Jeśli aplikacja ustawiła autostart LibreHardwareMonitor, zostanie on usunięty (pytanie o zgodę \
             administratora). Pliki LHM zostają.",
            "If the app set up LibreHardwareMonitor autostart, it is removed (administrator prompt). \
             LHM's files stay.",
        ));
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
                ui.heading(format!("trofeo {VERSION}"));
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
                    ui.label(RichText::new(s("Gotowe - możesz zamknąć to okno.", "Done - you can close this window.")).strong());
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
        setup::install(&o, &sys, VERSION)
    };
    if res.is_ok() { 0 } else { 1 }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--silent") {
        std::process::exit(silent(&args));
    }
    let uninstall = args.iter().any(|a| a == "--uninstall");
    let (rgba, n) = trofeo::icon_rgba();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if uninstall { "trofeo - odinstalowanie / uninstall" } else { "trofeo - instalacja / setup" })
            .with_icon(Arc::new(egui::IconData { rgba, width: n, height: n }))
            .with_inner_size([660.0, 600.0])
            .with_resizable(false),
        ..Default::default()
    };
    eframe::run_native("trofeo-setup", options, Box::new(move |_| Ok(Box::new(App::new(uninstall)))))
}
