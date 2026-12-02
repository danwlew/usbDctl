//! Settings of the app itself (gui.toml next to the exe) and Windows autostart.

use crate::i18n::Lang;
use crate::tempicons::TempIcon;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub language: Lang,
    pub close_to_tray: bool,
    /// Icon with the CPU temperature in the tray.
    pub tray_cpu: TempIcon,
    /// Icon with the GPU temperature in the tray.
    pub tray_gpu: TempIcon,
    /// LibreHardwareMonitor.exe chosen by the user; empty = search the program folder.
    pub lhm_path: String,
    /// Editor: guide grid over the preview.
    pub grid: bool,
    /// Grid spacing in canvas pixels.
    pub grid_step: u32,
    /// Snap element edges to the grid while dragging.
    pub snap_grid: bool,
    /// Show helper lines: canvas centre lines and snapping guides.
    pub helpers: bool,
    /// Snap to other elements' edges/centres and the canvas.
    pub snap_elements: bool,
    /// Snap to mirror positions across the canvas centre (symmetry).
    pub symmetry: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            language: Lang::Pl,
            close_to_tray: true,
            tray_cpu: TempIcon { show: false, color: [110, 190, 255] },
            tray_gpu: TempIcon { show: false, color: [214, 120, 210] },
            lhm_path: String::new(),
            grid: true,
            grid_step: 40,
            snap_grid: false,
            helpers: true,
            snap_elements: true,
            symmetry: true,
        }
    }
}

impl Prefs {
    pub fn load(path: &Path) -> Prefs {
        std::fs::read_to_string(path).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = toml::to_string(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }
}

/// HKCU Run entry (key and value are parameters so tests can use their own).
pub struct Autostart {
    pub key: &'static str,
    pub value: &'static str,
}

pub const AUTOSTART: Autostart =
    Autostart { key: r"Software\Microsoft\Windows\CurrentVersion\Run", value: "usbdctl" };

impl Autostart {
    pub fn command(exe: &Path) -> String {
        format!("\"{}\" --tray", exe.display())
    }

    /// Whether the entry exists and points at `exe`.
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
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("usbdctl-app.exe"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autostart_on_off() {
        // A test key of our own, not the real Run key.
        let a = Autostart { key: r"Software\usbdctl-test", value: "autostart" };
        let exe = Path::new(r"C:\Tools\tro feo\usbdctl-app.exe");
        a.set(exe, false).unwrap();
        assert!(!a.is_enabled(exe));
        a.set(exe, true).unwrap();
        assert!(a.is_enabled(exe));
        assert!(!a.is_enabled(Path::new(r"C:\other.exe")));
        a.set(exe, false).unwrap();
        assert!(!a.is_enabled(exe));
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey(a.key);
    }

    #[test]
    fn prefs_round_trip() {
        let p = Prefs { language: Lang::En, close_to_tray: false, lhm_path: r"C:\LHM\LibreHardwareMonitor.exe".into(), ..Prefs::default() };
        assert_eq!(toml::from_str::<Prefs>(&toml::to_string(&p).unwrap()).unwrap(), p);
        assert_eq!(toml::from_str::<Prefs>("").unwrap(), Prefs::default());
    }
}
