//! The programs usbdctl replaces: trofeo (Trofeo Vision panel) and deepctl
//! (DeepCool display, called "deepcool-ctl" up to 0.5). Finds their installations
//! and carries their settings over into one `config.toml`.

use crate::config::Config;
use crate::deepcool::{DeepCool, Step};
use crate::deepcool::protocol::Mode;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// An installation of a replaced program, from its "Installed apps" entry.
#[derive(Debug, Clone)]
pub struct Legacy {
    /// "trofeo", "deepctl" or "deepcool-ctl".
    pub name: &'static str,
    pub dir: PathBuf,
    pub version: String,
    /// Command line of its uninstaller.
    pub uninstall: String,
}

pub const NAMES: [&str; 3] = ["trofeo", "deepctl", "deepcool-ctl"];

pub fn installs() -> Vec<Legacy> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
    let root = RegKey::predef(HKEY_CURRENT_USER);
    NAMES
        .iter()
        .filter_map(|&name| {
            let k = root
                .open_subkey_with_flags(format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{name}"), KEY_READ)
                .ok()?;
            let dir = PathBuf::from(k.get_value::<String, _>("InstallLocation").ok()?);
            Some(Legacy {
                name,
                version: k.get_value("DisplayVersion").unwrap_or_default(),
                uninstall: k.get_value("UninstallString").unwrap_or_default(),
                dir,
            })
        })
        .filter(|l| l.dir.is_dir())
        .collect()
}

/// `[deepcool]` from a deepctl `config.toml` (its top-level keys and `[[rotation]]`).
pub fn deepcool_from_deepctl(text: &str) -> Result<DeepCool> {
    let v: toml::Table = toml::from_str(text).context("not a deepctl config.toml")?;
    let mut d = DeepCool::default();
    if let Some(x) = v.get("interval_ms").and_then(|x| x.as_integer()) {
        d.interval_ms = (x as u64).clamp(200, 10_000);
    }
    if let Some(x) = v.get("fahrenheit").and_then(|x| x.as_bool()) {
        d.fahrenheit = x;
    }
    if let Some(x) = v.get("cpu_fan_match").and_then(|x| x.as_str()) {
        d.cpu_fan_match = x.into();
    }
    if let Some(x) = v.get("cpu_fan_sensor").and_then(|x| x.as_str()) {
        d.cpu_fan_sensor = x.into();
    }
    if let Some(steps) = v.get("rotation").and_then(|x| x.as_array()) {
        let num = |t: &toml::Value| t.as_float().or_else(|| t.as_integer().map(|i| i as f64));
        let parsed: Vec<Step> = steps
            .iter()
            .filter_map(|s| {
                Some(Step {
                    mode: Mode::parse(s.get("mode")?.as_str()?).ok()?,
                    seconds: s.get("seconds").and_then(num).filter(|s| *s > 0.0).unwrap_or(10.0),
                    min_usage: s.get("min_usage").and_then(num),
                    gpu: String::new(),
                })
            })
            .collect();
        if !parsed.is_empty() {
            d.rotation = parsed;
        }
    }
    Ok(d)
}

/// LHM address from a deepctl config, when it has one.
fn deepctl_lhm_url(text: &str) -> Option<String> {
    let v: toml::Table = toml::from_str(text).ok()?;
    v.get("lhm_url")?.as_str().map(str::to_string)
}

/// Build `target` (config.toml) from a trofeo and/or deepctl folder. Also copies
/// trofeo's `gui.toml` when the target folder has none. Returns what was taken.
pub fn import(trofeo: Option<&Path>, deepctl: Option<&Path>, target: &Path) -> Result<Vec<String>> {
    let mut done = Vec::new();
    let mut cfg = None;
    if let Some(dir) = trofeo {
        let p = dir.join("config.toml");
        if p.is_file() {
            let mut c = Config::load(&p)?;
            c.deepcool = DeepCool::default();
            cfg = Some(c);
            done.push(p.display().to_string());
            let gui = dir.join("gui.toml");
            let gui_target = target.with_file_name("gui.toml");
            if gui.is_file() && !gui_target.exists() {
                std::fs::copy(&gui, &gui_target).with_context(|| format!("copy {}", gui.display()))?;
                done.push(gui.display().to_string());
            }
        }
    }
    if let Some(dir) = deepctl {
        let p = dir.join("config.toml");
        if p.is_file() {
            let text = std::fs::read_to_string(&p).with_context(|| format!("read {}", p.display()))?;
            let c = cfg.get_or_insert_with(|| {
                let mut c = Config::default_config();
                if let Some(u) = deepctl_lhm_url(&text) {
                    c.lhm_url = u;
                }
                c
            });
            c.deepcool = deepcool_from_deepctl(&text).with_context(|| p.display().to_string())?;
            done.push(p.display().to_string());
        }
    }
    if let Some(c) = cfg {
        c.save(target)?;
    }
    Ok(done)
}

/// First start: no `config.toml` yet, so take the settings of installed trofeo / deepctl.
pub fn import_installed(target: &Path) -> Result<Vec<String>> {
    if target.exists() {
        return Ok(Vec::new());
    }
    let found = installs();
    let dir = |names: &[&str]| found.iter().find(|l| names.contains(&l.name)).map(|l| l.dir.clone());
    let (t, d) = (dir(&["trofeo"]), dir(&["deepctl", "deepcool-ctl"]));
    if t.is_none() && d.is_none() {
        return Ok(Vec::new());
    }
    import(t.as_deref(), d.as_deref(), target)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEEPCTL: &str = r#"
interval_ms = 500
fahrenheit = true
source = "auto"
lhm_url = "http://127.0.0.1:8090/data.json"
gpu_match = "RTX"
cpu_fan_match = "pump"
cpu_fan_sensor = "/lpc/nct6799d/fan/1"

[[rotation]]
mode = "cpu_fan"
seconds = 4

[[rotation]]
mode = "gpu"
seconds = 2.5
min_usage = 30
"#;

    #[test]
    fn converts_deepctl_settings() {
        let d = deepcool_from_deepctl(DEEPCTL).unwrap();
        assert_eq!((d.interval_ms, d.fahrenheit), (500, true));
        assert_eq!((d.cpu_fan_match.as_str(), d.cpu_fan_sensor.as_str()), ("pump", "/lpc/nct6799d/fan/1"));
        assert_eq!(d.rotation, vec![
            Step { mode: Mode::CpuFan, seconds: 4.0, min_usage: None, gpu: String::new() },
            Step { mode: Mode::Gpu, seconds: 2.5, min_usage: Some(30.0), gpu: String::new() },
        ]);
        assert!(d.validate().is_ok());
    }

    #[test]
    fn imports_both_folders() {
        let base = std::env::temp_dir().join(format!("usbdctl-legacy-{}", std::process::id()));
        let (t, d, out) = (base.join("trofeo"), base.join("deepctl"), base.join("new"));
        for p in [&t, &d, &out] {
            std::fs::create_dir_all(p).unwrap();
        }
        let mut tc = Config::default_config();
        tc.brightness = 42;
        std::fs::write(t.join("config.toml"), tc.to_toml()).unwrap();
        std::fs::write(t.join("gui.toml"), "language = \"en\"\n").unwrap();
        std::fs::write(d.join("config.toml"), DEEPCTL).unwrap();

        let target = out.join("config.toml");
        let done = import(Some(&t), Some(&d), &target).unwrap();
        assert_eq!(done.len(), 3);
        let c = Config::load(&target).unwrap();
        assert_eq!(c.brightness, 42);
        assert_eq!(c.deepcool.rotation.len(), 2);
        assert!(out.join("gui.toml").is_file());

        // deepctl alone: default panel layout, its LHM address.
        let only = out.join("only.toml");
        import(None, Some(&d), &only).unwrap();
        let c = Config::load(&only).unwrap();
        assert_eq!(c.lhm_url, "http://127.0.0.1:8090/data.json");
        assert_eq!(c.deepcool.interval_ms, 500);
        let _ = std::fs::remove_dir_all(&base);
    }
}
