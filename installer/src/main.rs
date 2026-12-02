//! usbdctl-setup.exe - installer and portable package in one file.
//!
//! Install (no administrator rights, current user only): files into the chosen
//! folder, Start menu shortcut, an "Installed apps" entry with uninstall,
//! optional desktop shortcut and autostart.
//! Portable: just the files in any folder (e.g. a USB stick), nothing registered.
//!
//!   usbdctl-setup.exe                       installer window
//!   usbdctl-setup.exe --uninstall           uninstall window (Windows starts it so)
//!   usbdctl-setup.exe --silent --dir X [--portable] [--desktop] [--autostart] [--launch]
//!   usbdctl-setup.exe --silent --uninstall [--dir X] [--remove-settings]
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
    /// trofeo / deepctl installations (their settings are carried over).
    legacy: Vec<usbdctl::legacy::Legacy>,
    remove_settings: bool,
    log: Vec<(bool, String)>, // (error?, text)
    done: bool,
}

impl App {
    fn new(uninstall_mode: bool) -> Self {
        let sys = Sys::real();
        let existing = sys.existing_install();
        let opts = Options {
            // An install in the old default folder moves to the new default (C:\usbdctl).
            dir: existing
                .as_ref()
                .map(|(d, _)| d.clone())
                .filter(|d| setup::old_default_dir().is_none_or(|old| *d != old))
                .unwrap_or_else(setup::default_install_dir),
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
            legacy: usbdctl::legacy::installs(),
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
            "Program steruje ekranami Thermalright Trofeo Vision (6,86\" i 9,16\") zamiast TRCC oraz \
             ekranem obudowy DeepCool CH270 / CH170 / CH690 DIGITAL zamiast programu DeepCool. \
             Łączy dawne programy trofeo i deepctl. Nie wymaga uprawnień administratora.",
            "Drives Thermalright Trofeo Vision displays (6.86\" and 9.16\") instead of TRCC and the \
             DeepCool CH270 / CH170 / CH690 DIGITAL case display instead of DeepCool's software. \
             Replaces the trofeo and deepctl programs. No administrator rights needed.",
        ));
        ui.add_space(4.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(RichText::new(s("Zanim zaczniesz", "Before you start")).strong());
            ui.label(s(
                "• Zamknij TRCC i program DeepCool - dwa programy naraz walczą o ekran.\n\
                 • Ekran DeepCool nie potrzebuje sterownika (wbudowany sterownik HID Windows).\n\
                 • Panel 9,16\" potrzebuje sterownika WinUSB (Zadig → Options → List All Devices → \
                 USBDISPLAY 0416:5408 → WinUSB). Panel 6,86\" działa bez instalowania sterownika.\n\
                 • Temperatura i moc CPU/GPU oraz dowolne czujniki: LibreHardwareMonitor. Aplikacja sama \
                 włączy w nim serwer WWW i autostart (jedno pytanie o zgodę administratora).\n\
                 • Bez LHM: temperatura i moc CPU przez sterownik PawnIO (pawnio.eu), do włączenia w aplikacji.\n\
                 • FPS w grach: PresentMon (Intel) - aplikacja znajdzie go po instalacji MSI albo w swoim folderze.",
                "• Close TRCC and DeepCool's software - two programs at once fight over a display.\n\
                 • The DeepCool display needs no driver (Windows' built-in HID driver).\n\
                 • The 9.16\" panel needs the WinUSB driver (Zadig → Options → List All Devices → \
                 USBDISPLAY 0416:5408 → WinUSB). The 6.86\" panel works without installing a driver.\n\
                 • CPU/GPU temperature and power plus any sensor: LibreHardwareMonitor. The app enables \
                 its web server and autostart for you (one administrator prompt).\n\
                 • Without LHM: CPU temperature and power through the PawnIO driver (pawnio.eu), enabled in the app.\n\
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
        self.legacy_ui(ui);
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
                let r = setup::install(&o, &self.sys, VERSION).and_then(|mut log| {
                    log.extend(setup::import_legacy(&o.dir, &self.legacy)?);
                    Ok(log)
                });
                self.report(r);
            }
            if self.log.last().is_some_and(|(err, _)| *err)
                && setup::is_running(&self.opts.dir)
                && ui.button(s("Zamknij działający usbdctl", "Close the running usbdctl")).clicked()
            {
                setup::stop_running(&self.opts.dir);
                self.log.push((false, s("Zamknięto. Kliknij ponownie „Zainstaluj”.", "Closed. Click “Install” again.").into()));
            }
            if self.done && ui.button(s("Otwórz folder", "Open folder")).clicked() {
                let _ = std::process::Command::new("explorer").arg(&self.opts.dir).spawn();
            }
        });
    }

    /// Installed trofeo / deepctl: they would fight usbdctl over the displays.
    fn legacy_ui(&mut self, ui: &mut egui::Ui) {
        if self.legacy.is_empty() {
            return;
        }
        let en = self.en;
        let s = move |pl: &'static str, e: &'static str| if en { e } else { pl };
        ui.add_space(4.0);
        let mut chosen = None;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                s(
                    "Znaleziono programy, które usbdctl zastępuje. Działające razem z nim walczyłyby o ekrany. \
                     Ich ustawienia przejdą do usbdctl przy instalacji - potem odinstaluj je (ustawienia mogą zostać).",
                    "Found programs usbdctl replaces. Running next to it, they would fight over the displays. \
                     Their settings are carried over when you install - then uninstall them (settings may stay).",
                ),
            );
            for (i, l) in self.legacy.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(format!("{} {} - {}", l.name, l.version, l.dir.display()));
                    if !l.uninstall.is_empty() && ui.button(s("Odinstaluj", "Uninstall")).clicked() {
                        chosen = Some(i);
                    }
                });
            }
        });
        if let Some(i) = chosen {
            let name = self.legacy[i].name;
            match setup::run_uninstaller(&self.legacy[i].uninstall) {
                Ok(()) => self.log.push((false, format!("{name}: {}", s("odinstalowany", "uninstalled")))),
                Err(e) => self.log.push((true, format!("{name}: {e}"))),
            }
            // Gone from "Installed apps": hide its button, keep its folder for the settings import.
            if !usbdctl::legacy::installs().iter().any(|x| x.name == name) {
                self.legacy[i].uninstall.clear();
            }
        }
    }

    fn uninstall_ui(&mut self, ui: &mut egui::Ui) {
        let en = self.en;
        let s = move |pl: &'static str, e: &'static str| if en { e } else { pl };
        let dir = setup::self_dir();
        ui.label(format!("{} {}", s("Odinstalowanie usbdctl z folderu", "Uninstall usbdctl from"), dir.display()));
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
                ui.heading(format!("usbdctl {VERSION}"));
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
        setup::install(&o, &sys, VERSION).and_then(|log| {
            setup::import_legacy(&o.dir, &usbdctl::legacy::installs())?;
            Ok(log)
        })
    };
    if res.is_ok() { 0 } else { 1 }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--silent") {
        std::process::exit(silent(&args));
    }
    let uninstall = args.iter().any(|a| a == "--uninstall");
    let (rgba, n) = usbdctl::icon_rgba();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if uninstall { "usbdctl - odinstalowanie / uninstall" } else { "usbdctl - instalacja / setup" })
            .with_icon(Arc::new(egui::IconData { rgba, width: n, height: n }))
            .with_inner_size([680.0, 680.0])
            .with_resizable(false),
        ..Default::default()
    };
    eframe::run_native("usbdctl-setup", options, Box::new(move |_| Ok(Box::new(App::new(uninstall)))))
}
