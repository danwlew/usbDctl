//! Ustawienia samej aplikacji (gui.toml obok exe) i autostart z Windows.

use crate::i18n::Lang;
use crate::tempicons::TempIcon;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub language: Lang,
    pub close_to_tray: bool,
    /// ikona z temperaturą CPU w zasobniku
    pub tray_cpu: TempIcon,
    /// ikona z temperaturą GPU w zasobniku
    pub tray_gpu: TempIcon,
    /// sama konfiguruje LibreHardwareMonitor z folderu programu (wyłączane, gdy odmówisz UAC)
    pub lhm_auto: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            language: Lang::Pl,
            close_to_tray: true,
            tray_cpu: TempIcon { show: true, color: [110, 190, 255] },
            tray_gpu: TempIcon { show: true, color: [130, 225, 120] },
            lhm_auto: true,
        }
    }
}

impl Prefs {
    pub fn load(path: &Path) -> Prefs {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = toml::to_string(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }
}

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE: &str = "deepctl";

/// Wpis autostartu w HKCU (klucz i nazwa jako parametry — testy używają własnego klucza).
pub struct Autostart {
    pub key: &'static str,
    pub value: &'static str,
}

pub const AUTOSTART: Autostart = Autostart { key: RUN_KEY, value: RUN_VALUE };

impl Autostart {
    pub fn command(exe: &Path) -> String {
        format!("\"{}\" --tray", exe.display())
    }

    /// Czy wpis istnieje i wskazuje na podany exe.
    pub fn is_enabled(&self, exe: &Path) -> bool {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(self.key, KEY_READ)
            .and_then(|k| k.get_value::<String, _>(self.value))
            .map(|v| v.eq_ignore_ascii_case(&Self::command(exe)))
            .unwrap_or(false)
    }

    pub fn set(&self, exe: &Path, on: bool) -> Result<(), String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if on {
            let (k, _) = hkcu.create_subkey(self.key).map_err(|e| e.to_string())?;
            k.set_value(self.value, &Self::command(exe)).map_err(|e| e.to_string())
        } else {
            match hkcu.open_subkey_with_flags(self.key, KEY_SET_VALUE) {
                Ok(k) => match k.delete_value(self.value) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                    _ => Ok(()),
                },
                Err(_) => Ok(()),
            }
        }
    }
}

pub fn exe_path() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("deepctl-app.exe"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autostart_on_off() {
        // własny klucz testowy, nie prawdziwy Run
        let a = Autostart { key: r"Software\deepctl-test", value: "autostart" };
        let exe = Path::new(r"C:\Tools\deep ctl\deepctl-app.exe");
        a.set(exe, false).unwrap();
        assert!(!a.is_enabled(exe));
        a.set(exe, true).unwrap();
        assert!(a.is_enabled(exe));
        assert!(!a.is_enabled(Path::new(r"C:\inny.exe")));
        a.set(exe, false).unwrap();
        assert!(!a.is_enabled(exe));
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey(a.key);
    }

    #[test]
    fn prefs_round_trip() {
        let p = Prefs {
            language: Lang::En,
            close_to_tray: false,
            tray_cpu: TempIcon { show: false, color: [1, 2, 3] },
            ..Prefs::default()
        };
        let text = toml::to_string(&p).unwrap();
        assert_eq!(toml::from_str::<Prefs>(&text).unwrap(), p);
        assert_eq!(toml::from_str::<Prefs>("").unwrap(), Prefs::default());
        // stary gui.toml (sprzed ikon temperatur) nadal się wczytuje
        let old = toml::from_str::<Prefs>("language = \"en\"\nclose_to_tray = false\n").unwrap();
        assert_eq!((old.language, old.tray_gpu), (Lang::En, Prefs::default().tray_gpu));
    }
}
