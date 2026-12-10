//! The installer's actual work: files, shortcuts, HKCU registry entries, uninstall.
//! All system locations live in `Sys`, so tests run against test keys and folders.
//! (Adapted from the author's deepctl installer.)

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};

/// Program files embedded in the installer (USBDCTL_PAYLOAD points at them at build time).
pub const FILES: &[(&str, &[u8])] = &[
    ("usbdctl-app.exe", include_bytes!(concat!(env!("USBDCTL_PAYLOAD"), "/usbdctl-app.exe"))),
    ("usbdctl.exe", include_bytes!(concat!(env!("USBDCTL_PAYLOAD"), "/usbdctl.exe"))),
    ("usbdctl-sensors.exe", include_bytes!(concat!(env!("USBDCTL_PAYLOAD"), "/usbdctl-sensors.exe"))),
    ("README.md", include_bytes!(concat!(env!("USBDCTL_PAYLOAD"), "/README.md"))),
];
pub const APP_EXE: &str = "usbdctl-app.exe";
pub const UNINSTALL_EXE: &str = "uninstall.exe";
/// Files the program creates while running (always removed) and settings (removed on request).
const RUNTIME_FILES: &[&str] = &["usbdctl.lock", "usbdctl-sensors.log"];
const SETTINGS_FILES: &[&str] = &["config.toml", "gui.toml"];
const SHORTCUT: &str = "usbdctl.lnk";
/// Same name and form as the app's "Start with Windows" option.
const RUN_VALUE: &str = "usbdctl";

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
            uninstall_key: r"Software\Microsoft\Windows\CurrentVersion\Uninstall\usbdctl".into(),
            start_menu: appdata.join(r"Microsoft\Windows\Start Menu\Programs"),
            desktop,
        }
    }

    /// Existing installation (folder, version) according to the "Installed apps" entry.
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

/// Straight on the system drive: C:\usbdctl (a user may create folders there).
pub fn default_install_dir() -> PathBuf {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    PathBuf::from(format!("{drive}\\")).join("usbdctl")
}

/// Where versions up to 0.4.1 installed by default; such an install moves to [`default_install_dir`].
pub fn old_default_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|b| PathBuf::from(b).join("Programs").join("usbdctl"))
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.display().to_string().trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}

/// Copy settings and presets of an old installation into the new folder (keeping what is already there).
fn carry_settings(old: &Path, dir: &Path) -> Vec<String> {
    let mut log = vec![];
    for n in SETTINGS_FILES {
        let (from, to) = (old.join(n), dir.join(n));
        if from.is_file() && !to.exists() && std::fs::copy(&from, &to).is_ok() {
            log.push(format!("carried over {n}"));
        }
    }
    for folder in ["presets", "skins"] {
        let (from, to) = (old.join(folder), dir.join(folder));
        if let Ok(entries) = std::fs::read_dir(&from) {
            let _ = std::fs::create_dir_all(&to);
            let mut n = 0;
            for e in entries.flatten() {
                let target = to.join(e.file_name());
                if e.path().is_file() && !target.exists() && std::fs::copy(e.path(), &target).is_ok() {
                    n += 1;
                }
            }
            if n > 0 {
                log.push(format!("carried over {n} {folder}"));
            }
        }
    }
    log
}

/// Remove the old installation folder after a move (only our files; the folder when empty).
fn remove_old(old: &Path) -> Vec<String> {
    let names = FILES.iter().map(|(n, _)| *n).chain(RUNTIME_FILES.iter().copied()).chain(SETTINGS_FILES.iter().copied()).chain([UNINSTALL_EXE]);
    for n in names {
        let _ = std::fs::remove_file(old.join(n));
    }
    let _ = std::fs::remove_dir_all(old.join("presets"));
    let _ = std::fs::remove_dir_all(old.join("skins"));
    match std::fs::remove_dir(old) {
        Ok(()) => vec![format!("removed the old folder {}", old.display())],
        Err(_) => vec![format!("old folder {} kept (it has other files)", old.display())],
    }
}

/// Portable: next to the installer (e.g. on a USB stick), in a subfolder.
pub fn default_portable_dir() -> PathBuf {
    self_dir().join("usbdctl")
}

pub fn self_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

/// Whether usbdctl drives the panel from this folder (the app or CLI holds the lock).
pub fn is_running(dir: &Path) -> bool {
    match File::options().write(true).open(dir.join("usbdctl.lock")) {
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

/// The administrator helper's exe in `dir` is running: a running exe cannot be
/// opened for writing.
fn helper_running(dir: &Path) -> bool {
    let exe = dir.join(usbdctl::helper::EXE);
    exe.is_file() && std::fs::OpenOptions::new().write(true).open(&exe).is_err()
}

/// End the administrator helper (usbdctl-sensors.exe) running from `dir`. It runs
/// elevated, so we cannot kill it: we ask it to end (it stops its PresentMon and
/// exits) and wait until its exe is free. Ok(true) = it was running and has ended.
pub fn stop_helper(dir: &Path) -> Result<bool, String> {
    if !helper_running(dir) {
        return Ok(false);
    }
    let _ = usbdctl::helper::stop(std::time::Duration::from_millis(500));
    for _ in 0..50 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if !helper_running(dir) {
            return Ok(true);
        }
    }
    Err(format!(
        "{} (administrator helper) is still running and did not end when asked. \
         Stop it in the app (\"Stop the helper\") or restart Windows, then install again. \
         / Pomocnik administratora nadal działa: zatrzymaj go w aplikacji („Zatrzymaj pomocnika”) \
         albo uruchom ponownie Windows i zainstaluj jeszcze raz.",
        usbdctl::helper::EXE
    ))
}

/// Close usbdctl programs started from this folder (and only from it), the
/// administrator helper included.
pub fn stop_running(dir: &Path) {
    let _ = stop_helper(dir);
    let _ = hidden(Command::new("powershell").args([
        "-NoProfile",
        "-Command",
        "Get-Process usbdctl* | Where-Object { $_.Path -and $_.Path.StartsWith($env:TR_DIR + '\\', 'OrdinalIgnoreCase') } | Stop-Process -Force",
    ]))
    .env("TR_DIR", dir.as_os_str())
    .status();
    std::thread::sleep(std::time::Duration::from_millis(500));
}

/// .lnk shortcut via WScript.Shell (paths in environment variables - no quoting trouble).
fn make_shortcut(lnk: &Path, target: &Path, dir: &Path) -> Result<(), String> {
    if let Some(parent) = lnk.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let ok = hidden(Command::new("powershell").args([
        "-NoProfile",
        "-Command",
        "$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:TR_LNK); $s.TargetPath = $env:TR_TARGET; \
         $s.WorkingDirectory = $env:TR_DIR; $s.Description = 'Trofeo Vision and DeepCool case displays'; $s.Save()",
    ]))
    .env("TR_LNK", lnk.as_os_str())
    .env("TR_TARGET", target.as_os_str())
    .env("TR_DIR", dir.as_os_str())
    .status()
    .map(|s| s.success())
    .unwrap_or(false);
    if ok && lnk.exists() { Ok(()) } else { Err(format!("could not create shortcut {}", lnk.display())) }
}

fn run_command(dir: &Path) -> String {
    format!("\"{}\" --tray", dir.join(APP_EXE).display())
}

pub fn install(o: &Options, sys: &Sys, version: &str) -> Result<Vec<String>, String> {
    let dir = &o.dir;
    if dir.as_os_str().is_empty() || !dir.is_absolute() {
        return Err("Podaj pełną ścieżkę folderu / Enter a full folder path, e.g. C:\\Tools\\usbdctl".into());
    }
    if is_running(dir) {
        return Err("usbdctl działa z tego folderu - zamknij go (zasobnik → Zakończ) albo użyj przycisku poniżej. \
                    / usbdctl is running from this folder - quit it (tray → Quit) or use the button below."
            .into());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut log = vec![format!("folder: {}", dir.display())];

    // The administrator helper keeps its exe in use: end it for the update and
    // start it again through its task afterwards.
    let helper_was_running = stop_helper(dir)?;
    if helper_was_running {
        log.push(format!("stopped {} for the update", usbdctl::helper::EXE));
    }

    // Moving an installation (e.g. from the old default under %LOCALAPPDATA%):
    // stop it, bring its settings along, and remove it once the new one is in place.
    let moved_from = if o.portable { None } else { sys.existing_install().map(|(d, _)| d).filter(|d| !same_dir(d, dir)) };
    if let Some(old) = &moved_from {
        if is_running(old) {
            stop_running(old);
        }
        if stop_helper(old)? {
            log.push(format!("stopped {} in the old folder", usbdctl::helper::EXE));
        }
        log.push(format!("moving from {}", old.display()));
        log.extend(carry_settings(old, dir));
    }

    for (name, data) in FILES {
        let tmp = dir.join(format!("{name}.new"));
        std::fs::write(&tmp, data).and_then(|_| std::fs::rename(&tmp, dir.join(name))).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("{name}: {e}")
        })?;
    }
    log.push(format!("program files ({})", FILES.len()));

    if !o.portable {
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        let un = dir.join(UNINSTALL_EXE);
        if me != un {
            std::fs::copy(&me, &un).map_err(|e| format!("{UNINSTALL_EXE}: {e}"))?;
        }
        let size_kb: u64 = FILES.iter().map(|(_, d)| d.len() as u64).sum::<u64>() / 1024;
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&sys.uninstall_key).map_err(|e| e.to_string())?;
        let set = |n: &str, v: &str| k.set_value(n, &v.to_string()).map_err(|e| e.to_string());
        set("DisplayName", "usbdctl — Trofeo Vision + DeepCool")?;
        set("DisplayVersion", version)?;
        set("Publisher", "usbdctl")?;
        set("InstallLocation", &dir.display().to_string())?;
        set("DisplayIcon", &dir.join(APP_EXE).display().to_string())?;
        set("UninstallString", &format!("\"{}\" --uninstall", un.display()))?;
        set("QuietUninstallString", &format!("\"{}\" --silent --uninstall", un.display()))?;
        for n in ["NoModify", "NoRepair"] {
            k.set_value(n, &1u32).map_err(|e| e.to_string())?;
        }
        k.set_value("EstimatedSize", &(size_kb as u32)).map_err(|e| e.to_string())?;
        log.push("\"Installed apps\" entry (with uninstall)".into());

        make_shortcut(&sys.start_menu.join(SHORTCUT), &dir.join(APP_EXE), dir)?;
        log.push("Start menu shortcut".into());
        if o.desktop {
            make_shortcut(&sys.desktop.join(SHORTCUT), &dir.join(APP_EXE), dir)?;
            log.push("desktop shortcut".into());
        }
        if o.autostart {
            let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&sys.run_key).map_err(|e| e.to_string())?;
            k.set_value(RUN_VALUE, &run_command(dir)).map_err(|e| e.to_string())?;
            log.push("start with Windows (in the tray)".into());
        }
    } else {
        log.push("portable: no shortcuts, nothing registered".into());
    }
    if let Some(old) = &moved_from {
        log.extend(remove_old(old));
        if usbdctl::task::exists(usbdctl::helper::TASK_NAME) {
            log.push("the administrator helper task still points to the old folder: enable it again in the app".into());
        }
    }

    if helper_was_running && usbdctl::task::exists(usbdctl::helper::TASK_NAME) {
        log.push(match usbdctl::task::run(usbdctl::helper::TASK_NAME) {
            Ok(()) => format!("started {} again", usbdctl::helper::EXE),
            Err(e) => format!("{} not started again ({e}): it starts at the next logon", usbdctl::helper::EXE),
        });
    }

    if o.launch {
        Command::new(dir.join(APP_EXE)).current_dir(dir).spawn().map_err(|e| format!("launch: {e}"))?;
        log.push("usbdctl started".into());
    }
    Ok(log)
}

pub fn uninstall(dir: &Path, remove_settings: bool, sys: &Sys) -> Result<Vec<String>, String> {
    let mut log = vec![];
    if is_running(dir) {
        stop_running(dir);
        if is_running(dir) {
            return Err("Could not close usbdctl - quit it from the tray and try again.".into());
        }
        log.push("closed the running usbdctl".into());
    }
    if stop_helper(dir)? {
        log.push(format!("stopped {}", usbdctl::helper::EXE));
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let in_dir = |v: &str| v.to_lowercase().contains(&dir.display().to_string().to_lowercase());

    // Autostart - only when it points into this folder.
    if let Ok(k) = hkcu.open_subkey_with_flags(&sys.run_key, KEY_READ | KEY_SET_VALUE) {
        if k.get_value::<String, _>(RUN_VALUE).is_ok_and(|v| in_dir(&v)) {
            k.delete_value(RUN_VALUE).map_err(|e| e.to_string())?;
            log.push("removed autostart".into());
        }
    }
    // "Installed apps" entry - only when it is about this folder.
    let ours = hkcu
        .open_subkey_with_flags(&sys.uninstall_key, KEY_READ)
        .and_then(|k| k.get_value::<String, _>("InstallLocation"))
        .is_ok_and(|v| Path::new(&v) == dir);
    if ours {
        hkcu.delete_subkey(&sys.uninstall_key).map_err(|e| e.to_string())?;
        log.push("removed the \"Installed apps\" entry".into());
        for d in [&sys.start_menu, &sys.desktop] {
            if std::fs::remove_file(d.join(SHORTCUT)).is_ok() {
                log.push(format!("removed shortcut {}", d.join(SHORTCUT).display()));
            }
        }
    }

    // Our LibreHardwareMonitor logon task (one UAC prompt); LHM's own files stay.
    if ours && usbdctl::lhm::task_exists() {
        match usbdctl::lhm::remove() {
            Ok(()) => log.push("removed LibreHardwareMonitor from autostart (its files were kept)".into()),
            Err(e) => log.push(format!(
                "LibreHardwareMonitor still starts at logon ({e}) - delete the task \"{}\" in Task Scheduler",
                usbdctl::lhm::TASK_NAME
            )),
        }
    }

    // The PawnIO helper's logon task (one UAC prompt).
    if ours && usbdctl::task::exists(usbdctl::helper::TASK_NAME) {
        match usbdctl::task::remove(usbdctl::helper::TASK_NAME, Some(usbdctl::helper::PROCESS)) {
            Ok(()) => log.push("removed the PawnIO helper from autostart".into()),
            Err(e) => log.push(format!(
                "the PawnIO helper still starts at logon ({e}) - delete the task \"{}\" in Task Scheduler",
                usbdctl::helper::TASK_NAME
            )),
        }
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
    log.push(if remove_settings { "removed program files and settings" } else { "removed program files (settings kept)" }.into());

    // uninstall.exe: if that is us, delete ourselves after exit, together with the empty folder.
    let un = dir.join(UNINSTALL_EXE);
    if std::env::current_exe().is_ok_and(|me| me == un) {
        let _ = hidden(Command::new("cmd").args(["/C", "ping -n 3 127.0.0.1 >nul & del /f /q \"%TR_UN%\" & rmdir \"%TR_DIR%\""]))
            .env("TR_UN", &un)
            .env("TR_DIR", dir)
            .spawn();
    } else {
        let _ = std::fs::remove_file(&un);
        let _ = std::fs::remove_dir(dir); // only when empty
    }
    Ok(log)
}

/// Carry trofeo / deepctl settings into a new installation (only when it has no config.toml yet).
pub fn import_legacy(dir: &Path, found: &[usbdctl::legacy::Legacy]) -> Result<Vec<String>, String> {
    let target = dir.join("config.toml");
    if target.exists() {
        return Ok(vec![]);
    }
    let pick = |names: &[&str]| found.iter().find(|l| names.contains(&l.name)).map(|l| l.dir.as_path());
    let done = usbdctl::legacy::import(pick(&["trofeo"]), pick(&["deepctl", "deepcool-ctl"]), &target)
        .map_err(|e| format!("{e:#}"))?;
    Ok(done.into_iter().map(|f| format!("settings carried over from {f}")).collect())
}

/// Start an old program's uninstaller (its "Installed apps" command line) and wait for it.
pub fn run_uninstaller(cmdline: &str) -> Result<(), String> {
    let line = cmdline.trim();
    let (exe, args) = match line.strip_prefix('"') {
        Some(rest) => rest.split_once('"').map(|(e, a)| (e, a.trim())).ok_or("bad uninstall command")?,
        None => line.split_once(' ').unwrap_or((line, "")),
    };
    let status = Command::new(exe).args(args.split_whitespace()).status().map_err(|e| format!("{exe}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{exe} ended with {status}")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_sys(root: &Path, key: &str) -> Sys {
        Sys {
            run_key: format!(r"Software\{key}\Run"),
            uninstall_key: format!(r"Software\{key}\Uninstall"),
            start_menu: root.join("start"),
            desktop: root.join("desktop"),
        }
    }

    #[test]
    fn stops_the_helper() {
        // Needs the helper's port free (no real helper running on this PC).
        if std::net::TcpListener::bind(("127.0.0.1", usbdctl::helper::PORT)).is_err() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("usbdctl-helper-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let data = FILES.iter().find(|(n, _)| *n == usbdctl::helper::EXE).unwrap().1;
        std::fs::write(dir.join(usbdctl::helper::EXE), data).unwrap();
        assert!(!helper_running(&dir));
        assert_eq!(stop_helper(&dir), Ok(false));
        let mut child = Command::new(dir.join(usbdctl::helper::EXE)).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert!(helper_running(&dir), "a running exe is locked");
        assert_eq!(stop_helper(&dir), Ok(true));
        assert!(!helper_running(&dir));
        assert!(child.wait().unwrap().success(), "ended by itself, exit code 0");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_and_uninstall() {
        let key = "usbdctl-setup-test";
        let root = std::env::temp_dir().join(key);
        let cleanup = || {
            let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(format!(r"Software\{key}"));
            let _ = std::fs::remove_dir_all(&root);
        };
        cleanup();
        let sys = test_sys(&root, key);
        let dir = root.join("app dir");
        let o = Options { dir: dir.clone(), portable: false, desktop: true, autostart: true, launch: false };
        install(&o, &sys, "9.9.9").unwrap();
        for (n, d) in FILES {
            assert_eq!(std::fs::read(dir.join(n)).unwrap().len(), d.len());
        }
        assert!(dir.join(UNINSTALL_EXE).exists());
        assert!(sys.start_menu.join(SHORTCUT).exists() && sys.desktop.join(SHORTCUT).exists());
        let hk = RegKey::predef(HKEY_CURRENT_USER);
        let run: String = hk.open_subkey(&sys.run_key).unwrap().get_value(RUN_VALUE).unwrap();
        assert_eq!(run, run_command(&dir));
        assert_eq!(sys.existing_install().unwrap(), (dir.clone(), "9.9.9".into()));

        // Reinstalling (update) keeps the settings.
        std::fs::write(dir.join("config.toml"), "x").unwrap();
        install(&o, &sys, "9.9.9").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("config.toml")).unwrap(), "x");

        // Foreign files and settings stay without remove_settings.
        std::fs::write(dir.join("mine.txt"), "y").unwrap();
        uninstall(&dir, false, &sys).unwrap();
        assert!(FILES.iter().all(|(n, _)| !dir.join(n).exists()));
        assert!(!dir.join(UNINSTALL_EXE).exists());
        assert!(dir.join("config.toml").exists() && dir.join("mine.txt").exists());
        assert!(!sys.start_menu.join(SHORTCUT).exists() && !sys.desktop.join(SHORTCUT).exists());
        assert!(hk.open_subkey(&sys.run_key).unwrap().get_value::<String, _>(RUN_VALUE).is_err());
        assert!(sys.existing_install().is_none());
        cleanup();
    }

    #[test]
    fn portable_leaves_no_traces() {
        let key = "usbdctl-setup-test2";
        let root = std::env::temp_dir().join(key);
        let _ = std::fs::remove_dir_all(&root);
        let sys = test_sys(&root, key);
        let dir = root.join("usb");
        let o = Options { dir: dir.clone(), portable: true, desktop: true, autostart: true, launch: false };
        install(&o, &sys, "9.9.9").unwrap();
        assert!(dir.join(APP_EXE).exists() && !dir.join(UNINSTALL_EXE).exists());
        assert!(!sys.start_menu.exists() && !sys.desktop.exists());
        assert!(RegKey::predef(HKEY_CURRENT_USER).open_subkey(format!(r"Software\{key}")).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_relative_dir() {
        let sys = test_sys(Path::new(r"C:\does-not-exist"), "usbdctl-setup-test3");
        let o = Options { dir: PathBuf::from("relative"), portable: true, desktop: false, autostart: false, launch: false };
        assert!(install(&o, &sys, "0").is_err());
    }
}
