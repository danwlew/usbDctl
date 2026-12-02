//! Właściwa praca instalatora: pliki, skróty, wpisy w rejestrze HKCU, odinstalowanie.
//! Wszystkie ścieżki systemowe są w `Sys`, więc testy działają na kluczach i folderach testowych.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;

/// Pliki programu wbudowane w instalator (folder z nimi wskazuje DEEPCTL_PAYLOAD przy budowaniu).
pub const FILES: &[(&str, &[u8])] = &[
    ("deepctl-app.exe", include_bytes!(concat!(env!("DEEPCTL_PAYLOAD"), "/deepctl-app.exe"))),
    ("deepctl.exe", include_bytes!(concat!(env!("DEEPCTL_PAYLOAD"), "/deepctl.exe"))),
    ("deepctl-bg.exe", include_bytes!(concat!(env!("DEEPCTL_PAYLOAD"), "/deepctl-bg.exe"))),
    ("deepctl-sensors.exe", include_bytes!(concat!(env!("DEEPCTL_PAYLOAD"), "/deepctl-sensors.exe"))),
    ("README.md", include_bytes!(concat!(env!("DEEPCTL_PAYLOAD"), "/README.md"))),
    ("README.pl.md", include_bytes!(concat!(env!("DEEPCTL_PAYLOAD"), "/README.pl.md"))),
    ("LICENSE.txt", include_bytes!(concat!(env!("DEEPCTL_PAYLOAD"), "/LICENSE.txt"))),
    ("PawnIO-modules-LICENSE.txt", include_bytes!(concat!(env!("DEEPCTL_PAYLOAD"), "/PawnIO-modules-LICENSE.txt"))),
];
pub const APP_EXE: &str = "deepctl-app.exe";
pub const UNINSTALL_EXE: &str = "uninstall.exe";
/// Pliki tworzone przez program w czasie pracy (usuwane zawsze) i ustawienia (usuwane na życzenie).
const RUNTIME_FILES: &[&str] = &["deepctl.lock", "deepctl.log", "deepctl-sensors.log"];
const SETTINGS_FILES: &[&str] = &["config.toml", "gui.toml"];
const SHORTCUT: &str = "DeepCool CH270.lnk";
/// Ta sama nazwa i postać wpisu, co pole „Uruchamiaj z Windows” w aplikacji.
const RUN_VALUE: &str = "deepctl";

pub struct Sys {
    pub run_key: String,
    pub uninstall_key: String,
    pub start_menu: PathBuf,
    pub desktop: PathBuf,
}

impl Sys {
    pub fn real() -> Sys {
        let appdata = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
        let desktop = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders")
            .and_then(|k| k.get_value::<String, _>("Desktop"))
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Desktop"));
        Sys {
            run_key: r"Software\Microsoft\Windows\CurrentVersion\Run".into(),
            uninstall_key: r"Software\Microsoft\Windows\CurrentVersion\Uninstall\deepctl".into(),
            start_menu: appdata.join(r"Microsoft\Windows\Start Menu\Programs"),
            desktop,
        }
    }

    /// Istniejąca instalacja (folder, wersja) według wpisu w „Aplikacje zainstalowane”.
    pub fn existing_install(&self) -> Option<(PathBuf, String)> {
        let k = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(&self.uninstall_key, KEY_READ).ok()?;
        let dir = PathBuf::from(k.get_value::<String, _>("InstallLocation").ok()?);
        let ver = k.get_value::<String, _>("DisplayVersion").unwrap_or_default();
        dir.join(APP_EXE).exists().then_some((dir, ver))
    }
}

#[derive(Clone, Debug)]
pub struct Options {
    pub dir: PathBuf,
    pub portable: bool,
    pub desktop: bool,
    pub autostart: bool,
    pub launch: bool,
}

/// Wersja 0.5 nazywała się „deepcool-ctl”: (folder, jej uninstall.exe), jeśli nadal jest zainstalowana.
pub fn old_install() -> Option<(PathBuf, PathBuf)> {
    let k = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\deepcool-ctl", KEY_READ)
        .ok()?;
    let dir = PathBuf::from(k.get_value::<String, _>("InstallLocation").ok()?);
    let un = dir.join(UNINSTALL_EXE);
    un.is_file().then_some((dir, un))
}

pub fn default_install_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\"));
    base.join("Programs").join("deepctl")
}

/// Portable: obok instalatora (np. na pendrive), w podfolderze.
pub fn default_portable_dir() -> PathBuf {
    self_dir().join("deepctl")
}

pub fn self_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

/// Czy w tym folderze działa sterowanie (aplikacja, -bg albo konsola trzyma blokadę ekranu).
pub fn is_running(dir: &Path) -> bool {
    match File::options().write(true).open(dir.join("deepctl.lock")) {
        Ok(f) => match f.try_lock() {
            Ok(()) => {
                let _ = f.unlock();
                false
            }
            Err(_) => true,
        },
        Err(_) => false,
    }
}

fn hidden(cmd: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
}

/// Zamyka programy deepctl uruchomione z tego folderu (i tylko z niego).
pub fn stop_running(dir: &Path) {
    let _ = hidden(Command::new("powershell").args([
        "-NoProfile",
        "-Command",
        "Get-Process deepctl* | Where-Object { $_.Path -and $_.Path.StartsWith($env:DC_DIR + '\\', 'OrdinalIgnoreCase') } | Stop-Process -Force",
    ]))
    .env("DC_DIR", dir.as_os_str())
    .status();
    std::thread::sleep(std::time::Duration::from_millis(500));
}

/// Skrót .lnk przez WScript.Shell (ścieżki w zmiennych środowiskowych — bez kłopotów z cudzysłowami).
fn make_shortcut(lnk: &Path, target: &Path, dir: &Path) -> Result<(), String> {
    if let Some(parent) = lnk.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let ok = hidden(Command::new("powershell").args([
        "-NoProfile",
        "-Command",
        "$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:DC_LNK); $s.TargetPath = $env:DC_TARGET; \
         $s.WorkingDirectory = $env:DC_DIR; $s.Description = 'DeepCool CH270 - sterowanie ekranem'; $s.Save()",
    ]))
    .env("DC_LNK", lnk.as_os_str())
    .env("DC_TARGET", target.as_os_str())
    .env("DC_DIR", dir.as_os_str())
    .status()
    .map(|s| s.success())
    .unwrap_or(false);
    if ok && lnk.exists() { Ok(()) } else { Err(format!("nie udało się utworzyć skrótu {}", lnk.display())) }
}

fn run_command(dir: &Path) -> String {
    format!("\"{}\" --tray", dir.join(APP_EXE).display())
}

pub fn install(o: &Options, sys: &Sys) -> Result<Vec<String>, String> {
    let dir = &o.dir;
    if dir.as_os_str().is_empty() || !dir.is_absolute() {
        return Err("Podaj pełną ścieżkę folderu, np. C:\\Tools\\deepctl".into());
    }
    if is_running(dir) {
        return Err("deepctl działa z tego folderu. Zamknij go (ikona w zasobniku → Zakończ) \
                    albo użyj przycisku poniżej, i spróbuj ponownie."
            .into());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut log = vec![format!("folder: {}", dir.display())];

    for (name, data) in FILES {
        let tmp = dir.join(format!("{name}.new"));
        std::fs::write(&tmp, data)
            .and_then(|_| std::fs::rename(&tmp, dir.join(name)))
            .map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                format!("{name}: {e} (plik w użyciu? zamknij deepctl)")
            })?;
    }
    log.push(format!("skopiowano pliki programu ({})", FILES.len()));

    if !o.portable {
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        let un = dir.join(UNINSTALL_EXE);
        if me != un {
            std::fs::copy(&me, &un).map_err(|e| format!("{UNINSTALL_EXE}: {e}"))?;
        }
        let size_kb: u64 = FILES.iter().map(|(_, d)| d.len() as u64).sum::<u64>() / 1024;
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&sys.uninstall_key).map_err(|e| e.to_string())?;
        let set = |n: &str, v: &str| k.set_value(n, &v.to_string()).map_err(|e| e.to_string());
        set("DisplayName", "DeepCool CH270 — deepctl")?;
        set("DisplayVersion", crate::VERSION)?;
        set("Publisher", "deepctl")?;
        set("InstallLocation", &dir.display().to_string())?;
        set("DisplayIcon", &dir.join(APP_EXE).display().to_string())?;
        set("UninstallString", &format!("\"{}\" --uninstall", un.display()))?;
        set("QuietUninstallString", &format!("\"{}\" --silent --uninstall", un.display()))?;
        for n in ["NoModify", "NoRepair"] {
            k.set_value(n, &1u32).map_err(|e| e.to_string())?;
        }
        k.set_value("EstimatedSize", &(size_kb as u32)).map_err(|e| e.to_string())?;
        log.push("wpis w „Aplikacje zainstalowane” (z odinstalowaniem)".into());

        make_shortcut(&sys.start_menu.join(SHORTCUT), &dir.join(APP_EXE), dir)?;
        log.push("skrót w Menu Start".into());
        if o.desktop {
            make_shortcut(&sys.desktop.join(SHORTCUT), &dir.join(APP_EXE), dir)?;
            log.push("skrót na pulpicie".into());
        }
        if o.autostart {
            let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&sys.run_key).map_err(|e| e.to_string())?;
            k.set_value(RUN_VALUE, &run_command(dir)).map_err(|e| e.to_string())?;
            log.push("autostart z Windows (schowany w zasobniku)".into());
        }
    } else {
        log.push("portable: bez skrótów i wpisów w systemie".into());
    }

    if o.launch {
        Command::new(dir.join(APP_EXE)).current_dir(dir).spawn().map_err(|e| format!("uruchomienie: {e}"))?;
        log.push("uruchomiono deepctl".into());
    }
    Ok(log)
}

pub fn uninstall(dir: &Path, remove_settings: bool, sys: &Sys) -> Result<Vec<String>, String> {
    let mut log = vec![];
    if is_running(dir) {
        stop_running(dir);
        if is_running(dir) {
            return Err("Nie udało się zamknąć deepctl — zamknij go ręcznie (zasobnik → Zakończ).".into());
        }
        log.push("zamknięto działający deepctl".into());
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let in_dir = |v: &str| v.to_lowercase().contains(&dir.display().to_string().to_lowercase());

    // autostart — tylko jeśli wskazuje na ten folder
    if let Ok(k) = hkcu.open_subkey_with_flags(&sys.run_key, KEY_READ | KEY_SET_VALUE) {
        if k.get_value::<String, _>(RUN_VALUE).is_ok_and(|v| in_dir(&v)) {
            k.delete_value(RUN_VALUE).map_err(|e| e.to_string())?;
            log.push("usunięto autostart".into());
        }
    }
    // wpis „Aplikacje zainstalowane” — tylko jeśli dotyczy tego folderu
    let ours = hkcu
        .open_subkey_with_flags(&sys.uninstall_key, KEY_READ)
        .and_then(|k| k.get_value::<String, _>("InstallLocation"))
        .is_ok_and(|v| Path::new(&v) == dir);
    if ours {
        hkcu.delete_subkey(&sys.uninstall_key).map_err(|e| e.to_string())?;
        log.push("usunięto wpis z „Aplikacje zainstalowane”".into());
        for d in [&sys.start_menu, &sys.desktop] {
            if std::fs::remove_file(d.join(SHORTCUT)).is_ok() {
                log.push(format!("usunięto skrót {}", d.join(SHORTCUT).display()));
            }
        }
    }

    // pomocnik PawnIO działa z uprawnieniami — bez usunięcia zadania (UAC) nie da się skasować jego pliku
    if deepctl::task::exists(deepctl::helper::TASK_NAME) {
        match deepctl::task::remove(deepctl::helper::TASK_NAME, Some("deepctl-sensors")) {
            Ok(()) => log.push("usunięto odczyt CPU przez PawnIO z autostartu".into()),
            Err(e) => return Err(format!(
                "Nie usunięto zadania „{}” ({e}) — bez tego plik pomocnika zostaje zablokowany. Spróbuj ponownie.",
                deepctl::helper::TASK_NAME
            )),
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    // LibreHardwareMonitor wrzucony do folderu programu: zadanie w tle usuwamy (pyta o UAC), pliki LHM zostają
    if let Some(lhm_exe) = deepctl::lhm::find(dir) {
        if deepctl::lhm::task_exists() {
            match deepctl::lhm::remove() {
                Ok(()) => log.push("usunięto LibreHardwareMonitor z autostartu i zamknięto go".into()),
                Err(e) => log.push(format!(
                    "LibreHardwareMonitor nadal startuje w tle ({e}) — usuń zadanie „{}” w Harmonogramie zadań",
                    deepctl::lhm::TASK_NAME
                )),
            }
        }
        log.push(format!("pliki LibreHardwareMonitor zostały: {} — usuń je ręcznie, jeśli niepotrzebne",
                         lhm_exe.parent().unwrap_or(dir).display()));
    }

    let mut names: Vec<&str> = FILES.iter().map(|(n, _)| *n).chain(RUNTIME_FILES.iter().copied()).collect();
    if remove_settings {
        names.extend(SETTINGS_FILES);
    }
    for n in names {
        match std::fs::remove_file(dir.join(n)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{n}: {e}")),
            _ => {}
        }
    }
    log.push(if remove_settings { "usunięto pliki programu i ustawienia" } else { "usunięto pliki programu (ustawienia zostały)" }.into());

    // uninstall.exe: jeśli to my — kasujemy się po zakończeniu, razem z pustym folderem
    let un = dir.join(UNINSTALL_EXE);
    if std::env::current_exe().is_ok_and(|me| me == un) {
        let _ = hidden(Command::new("cmd").args(["/C", "ping -n 3 127.0.0.1 >nul & del /f /q \"%DC_UN%\" & rmdir \"%DC_DIR%\""]))
            .env("DC_UN", &un)
            .env("DC_DIR", dir)
            .spawn();
    } else {
        let _ = std::fs::remove_file(&un);
        let _ = std::fs::remove_dir(dir); // tylko gdy pusty
    }
    Ok(log)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_sys(root: &Path) -> Sys {
        Sys {
            run_key: r"Software\deepctl-setup-test\Run".into(),
            uninstall_key: r"Software\deepctl-setup-test\Uninstall".into(),
            start_menu: root.join("start"),
            desktop: root.join("desktop"),
        }
    }

    fn cleanup(root: &Path) {
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(r"Software\deepctl-setup-test");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn install_and_uninstall() {
        let root = std::env::temp_dir().join("deepctl-setup-test");
        cleanup(&root);
        let sys = test_sys(&root);
        let dir = root.join("app dir");
        let o = Options { dir: dir.clone(), portable: false, desktop: true, autostart: true, launch: false };
        install(&o, &sys).unwrap();
        for (n, d) in FILES {
            assert_eq!(std::fs::read(dir.join(n)).unwrap().len(), d.len());
        }
        assert!(dir.join(UNINSTALL_EXE).exists());
        assert!(sys.start_menu.join(SHORTCUT).exists() && sys.desktop.join(SHORTCUT).exists());
        let hk = RegKey::predef(HKEY_CURRENT_USER);
        let run: String = hk.open_subkey(&sys.run_key).unwrap().get_value(RUN_VALUE).unwrap();
        assert_eq!(run, run_command(&dir));
        assert_eq!(sys.existing_install().unwrap().0, dir);

        // ponowna instalacja (aktualizacja) nie rusza ustawień
        std::fs::write(dir.join("config.toml"), "x").unwrap();
        install(&o, &sys).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("config.toml")).unwrap(), "x");

        // obcy plik w folderze zostaje, ustawienia zostają bez --remove-settings
        std::fs::write(dir.join("moje.txt"), "y").unwrap();
        uninstall(&dir, false, &sys).unwrap();
        assert!(FILES.iter().all(|(n, _)| !dir.join(n).exists()));
        assert!(!dir.join(UNINSTALL_EXE).exists());
        assert!(dir.join("config.toml").exists() && dir.join("moje.txt").exists());
        assert!(!sys.start_menu.join(SHORTCUT).exists() && !sys.desktop.join(SHORTCUT).exists());
        assert!(hk.open_subkey(&sys.run_key).unwrap().get_value::<String, _>(RUN_VALUE).is_err());
        assert!(sys.existing_install().is_none());
        cleanup(&root);
    }

    #[test]
    fn portable_leaves_no_traces() {
        let root = std::env::temp_dir().join("deepctl-setup-test-portable");
        let _ = std::fs::remove_dir_all(&root);
        let sys = Sys {
            run_key: r"Software\deepctl-setup-test2\Run".into(),
            uninstall_key: r"Software\deepctl-setup-test2\Uninstall".into(),
            start_menu: root.join("start"),
            desktop: root.join("desktop"),
        };
        let dir = root.join("usb");
        let o = Options { dir: dir.clone(), portable: true, desktop: true, autostart: true, launch: false };
        install(&o, &sys).unwrap();
        assert!(dir.join(APP_EXE).exists() && !dir.join(UNINSTALL_EXE).exists());
        assert!(!sys.start_menu.exists() && !sys.desktop.exists());
        let hk = RegKey::predef(HKEY_CURRENT_USER);
        assert!(hk.open_subkey(r"Software\deepctl-setup-test2").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_relative_dir() {
        let sys = test_sys(Path::new(r"C:\nie-istnieje"));
        let o = Options { dir: PathBuf::from("wzgledna"), portable: true, desktop: false, autostart: false, launch: false };
        assert!(install(&o, &sys).is_err());
    }
}
