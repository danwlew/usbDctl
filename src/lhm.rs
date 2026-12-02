//! LibreHardwareMonitor: finding it, its settings (web server) and running it in the background.
//! (Adapted from the author's deepctl project; comments in Polish.)
//!
//! LHM musi działać jako administrator (sterownik czujników), więc uruchamia go zadanie
//! Harmonogramu zadań z najwyższymi uprawnieniami. Zadanie trzeba utworzyć raz, po jednym
//! pytaniu UAC. Potem `schtasks /Run` uruchamia LHM bez pytania, a przy logowaniu robi to samo zadanie.

use crate::task;
use std::path::{Path, PathBuf};

pub const EXE: &str = "LibreHardwareMonitor.exe";
pub const TASK_NAME: &str = "usbdctl LibreHardwareMonitor";

/// LibreHardwareMonitor.exe w folderze programu albo w jednym z jego podfolderów
/// (np. rozpakowany zip „LibreHardwareMonitor\”).
pub fn find(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join(EXE);
    if direct.is_file() {
        return Some(direct);
    }
    let mut subs: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path().join(EXE))
        .filter(|p| p.is_file())
        .collect();
    subs.sort();
    subs.into_iter().next()
}

/// Port z adresu LHM, gdy wskazuje ten komputer (127.0.0.1 / localhost); inaczej None —
/// wtedy LHM działa gdzie indziej i go nie ruszamy.
pub fn local_port(lhm_url: &str) -> Option<u16> {
    let rest = lhm_url.strip_prefix("http://")?;
    let host = rest.split('/').next()?;
    let (name, port) = match host.rsplit_once(':') {
        Some((n, p)) => (n, p.parse().ok()?),
        None => (host, 80),
    };
    matches!(name.to_ascii_lowercase().as_str(), "127.0.0.1" | "localhost").then_some(port)
}

// ---------- LibreHardwareMonitor.config (appSettings .NET) ----------

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn attr(tag: &str, name: &str) -> Option<String> {
    for q in ['"', '\''] {
        let pat = format!(" {name}={q}");
        if let Some(i) = tag.find(&pat) {
            let rest = &tag[i + pat.len()..];
            return rest.find(q).map(|j| unescape(&rest[..j]));
        }
    }
    None
}

/// Pary klucz–wartość z pliku ustawień LHM (w kolejności z pliku).
pub fn parse_config(xml: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<add") {
        rest = &rest[i + 4..];
        let end = rest.find('>').unwrap_or(rest.len());
        let tag = format!(" {}", &rest[..end]);
        if let (Some(k), Some(v)) = (attr(&tag, "key"), attr(&tag, "value")) {
            out.push((k, v));
        }
        rest = &rest[end..];
    }
    out
}

/// Ustawienia, które dokładamy: serwer WWW tylko na tym komputerze, bez hasła, start schowany w zasobniku.
pub fn wanted(port: u16) -> Vec<(&'static str, String)> {
    vec![
        ("runWebServerMenuItem", "true".into()),
        ("listenerIp", "127.0.0.1".into()),
        ("listenerPort", port.to_string()),
        ("authenticationEnabled", "false".into()),
        ("startMinMenuItem", "true".into()),
        ("minTrayMenuItem", "true".into()),
        ("minCloseMenuItem", "true".into()),
    ]
}

/// Nowa treść pliku: istniejące ustawienia LHM zostają, nasze nadpisują swoje klucze.
pub fn merged_config(existing: &str, port: u16) -> String {
    let mut pairs = parse_config(existing);
    for (k, v) in wanted(port) {
        match pairs.iter_mut().find(|(pk, _)| pk == k) {
            Some(p) => p.1 = v,
            None => pairs.push((k.to_string(), v)),
        }
    }
    let mut o = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<configuration>\r\n  <appSettings>\r\n");
    for (k, v) in pairs {
        o += &format!("    <add key=\"{}\" value=\"{}\" />\r\n", escape(&k), escape(&v));
    }
    o += "  </appSettings>\r\n</configuration>";
    o
}

/// Czy plik ustawień już ma wszystko, czego potrzebujemy.
pub fn config_ok(exe: &Path, port: u16) -> bool {
    let pairs = parse_config(&std::fs::read_to_string(exe.with_extension("config")).unwrap_or_default());
    wanted(port).iter().all(|(k, v)| pairs.iter().any(|(pk, pv)| pk == k && pv == v))
}

/// Zapisuje ustawienia obok LibreHardwareMonitor.exe. Działający LHM nadpisze je przy zamykaniu,
/// dlatego przed zapisem trzeba go zatrzymać (robi to `setup`).
pub fn write_config(exe: &Path, port: u16) -> Result<(), String> {
    let path = exe.with_extension("config");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    std::fs::write(&path, merged_config(&old, port)).map_err(|e| format!("{}: {e}", path.display()))
}

// ---------- zadanie Harmonogramu ----------

pub fn task_exists() -> bool {
    task::exists(TASK_NAME)
}

/// Uruchamia LHM przez zadanie (bez pytania UAC).
pub fn run_task() -> Result<(), String> {
    task::run(TASK_NAME)
}

pub fn is_process_running() -> bool {
    task::process_running(EXE)
}

/// Jednorazowa konfiguracja (pyta o UAC): zatrzymanie LHM, ustawienia, zadanie przy logowaniu, start.
/// Działający LHM nadpisałby ustawienia przy zamykaniu, dlatego skrypt kopiuje je dopiero po zatrzymaniu.
pub fn setup(exe: &Path, port: u16) -> Result<(), String> {
    let config = exe.with_extension("config");
    let old = std::fs::read_to_string(&config).unwrap_or_default();
    let src = std::env::temp_dir().join(format!("usbdctl-lhm-{}.config", std::process::id()));
    std::fs::write(&src, merged_config(&old, port)).map_err(|e| e.to_string())?;
    let r = task::register(&task::TaskSpec {
        name: TASK_NAME,
        exe,
        args: "",
        kill: Some("LibreHardwareMonitor"),
        copy: Some((&src, &config)),
    });
    let _ = std::fs::remove_file(&src);
    r
}

/// Usuwa zadanie i zatrzymuje LHM (pyta o UAC).
pub fn remove() -> Result<(), String> {
    task::remove(TASK_NAME, Some("LibreHardwareMonitor"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LHM_CONFIG: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<configuration>
  <appSettings>
    <add key="startMinMenuItem" value="false" />
    <add key="hiddenMenuItem" value="true" />
    <add key="/lpc/nct6799d/0/fan/1/name" value="Wentylator &quot;CPU&quot; &amp; pompa" />
    <add key="listenerPort" value="8085" />
  </appSettings>
</configuration>"#;

    #[test]
    fn merge_keeps_user_settings() {
        let out = merged_config(LHM_CONFIG, 8090);
        let p = parse_config(&out);
        let get = |k: &str| p.iter().find(|(pk, _)| pk == k).map(|(_, v)| v.as_str());
        assert_eq!(get("hiddenMenuItem"), Some("true"));
        assert_eq!(get("/lpc/nct6799d/0/fan/1/name"), Some("Wentylator \"CPU\" & pompa"));
        assert_eq!(get("startMinMenuItem"), Some("true"));
        assert_eq!(get("listenerPort"), Some("8090"));
        assert_eq!(get("runWebServerMenuItem"), Some("true"));
        assert_eq!(get("listenerIp"), Some("127.0.0.1"));
        assert_eq!(p.iter().filter(|(k, _)| k == "listenerPort").count(), 1);
        assert_eq!(parse_config(&merged_config("", 8085)).len(), wanted(8085).len());
    }

    #[test]
    fn config_check_and_write() {
        let dir = std::env::temp_dir().join("usbdctl-lhm-test");
        let _ = std::fs::remove_dir_all(&dir);
        let sub = dir.join("LibreHardwareMonitor");
        std::fs::create_dir_all(&sub).unwrap();
        assert_eq!(find(&dir), None);
        std::fs::write(sub.join(EXE), b"").unwrap();
        let exe = find(&dir).unwrap();
        assert_eq!(exe, sub.join(EXE));
        std::fs::write(exe.with_extension("config"), LHM_CONFIG).unwrap();
        assert!(!config_ok(&exe, 8085));
        write_config(&exe, 8085).unwrap();
        assert!(config_ok(&exe, 8085));
        assert!(!config_ok(&exe, 9000));
        std::fs::write(dir.join(EXE), b"").unwrap(); // bezpośrednio w folderze ma pierwszeństwo
        assert_eq!(find(&dir).unwrap(), dir.join(EXE));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ports() {
        assert_eq!(local_port("http://127.0.0.1:8085/data.json"), Some(8085));
        assert_eq!(local_port("http://localhost/data.json"), Some(80));
        assert_eq!(local_port("http://192.168.1.5:8085/data.json"), None);
        assert_eq!(local_port("https://127.0.0.1:8085/"), None);
    }
}
