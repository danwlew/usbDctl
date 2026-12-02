//! Źródła odczytów: LibreHardwareMonitor (zalecane) i zapasowe sysinfo + nvidia-smi.
//!
//! LibreHardwareMonitor (LHM) ma sterownik do czujników CPU, więc daje temperaturę
//! i moc CPU, których zwykły program na Windows nie odczyta. Wymaga uruchomionego
//! LHM z włączonym „Options → Remote Web Server” (domyślnie port 8085).

use crate::config::{Config, SourceKind};
use crate::protocol::Readings;
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::Command;
use std::time::{Duration, Instant};

pub trait Source {
    fn read(&mut self) -> Result<Readings, String>;
    fn name(&self) -> &'static str;
    /// Wentylatory widoczne przy ostatnim odczycie (tylko LHM ma ich listę).
    fn fans(&self) -> Vec<FanSensor> {
        Vec::new()
    }
}

/// Jeden czujnik obrotów z LHM.
#[derive(Clone, Debug, PartialEq)]
pub struct FanSensor {
    /// stały identyfikator do config.toml: `SensorId` z LHM, a w starszych wersjach „sprzęt/czujnik”
    pub id: String,
    /// nazwa sprzętu, np. „Nuvoton NCT6799D”
    pub hardware: String,
    /// nazwa czujnika, np. „CPU Fan”
    pub name: String,
    pub rpm: Option<f64>,
}

impl FanSensor {
    pub fn label(&self) -> String {
        format!("{} — {}", self.hardware, self.name)
    }
}

/// Wszystkie czujniki z grup „Fans”, razem z nazwą sprzętu, do którego należą.
pub fn fans_from_lhm(root: &Value) -> Vec<FanSensor> {
    fn go(n: &Value, hw: &str, out: &mut Vec<FanSensor>) {
        let is_hw = !n["ImageURL"].as_str().unwrap_or("").is_empty();
        let hardware = if is_hw { text(n) } else { hw.to_string() };
        if text(n).eq_ignore_ascii_case("fans") {
            for s in children(n) {
                let name = text(s);
                let id = s["SensorId"]
                    .as_str()
                    .filter(|v| !v.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("{hardware}/{name}"));
                out.push(FanSensor { id, hardware: hardware.clone(), name, rpm: parse_num(&s["Value"]) });
            }
            return;
        }
        for c in children(n) {
            go(c, &hardware, out);
        }
    }
    let mut out = Vec::new();
    go(root, "", &mut out);
    out
}

/// Który wentylator pokazywać: konkretny czujnik albo pierwszy z pasującą nazwą.
#[derive(Clone, Copy)]
pub struct FanChoice<'a> {
    pub sensor: &'a str,
    pub name_match: &'a str,
}

pub fn pick_fan(fans: &[FanSensor], choice: FanChoice) -> Option<f64> {
    if !choice.sensor.is_empty() {
        // wybrany czujnik zniknął → brak odczytu, nie podstawiamy innego wentylatora
        return fans.iter().find(|f| f.id == choice.sensor).and_then(|f| f.rpm);
    }
    let m = choice.name_match.to_lowercase();
    fans.iter().filter(|f| f.name.to_lowercase().contains(&m)).find_map(|f| f.rpm)
}

pub fn make_source(cfg: &Config) -> Box<dyn Source> {
    let lhm = LhmSource::new(cfg);
    match cfg.source {
        SourceKind::Lhm => Box::new(lhm),
        SourceKind::Fallback => Box::new(FallbackSource::new()),
        SourceKind::Auto => Box::new(AutoSource::new(lhm)),
    }
}

/// Pierwsza liczba w tekście LHM, np. „4 850,2 MHz” → 4850.2 (polski format też).
pub fn parse_num(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        return Some(n);
    }
    let s: String = v.as_str()?.chars().filter(|c| !c.is_whitespace() && *c != '\u{a0}').collect();
    let start = s.find(|c: char| c.is_ascii_digit() || c == '-')?;
    let mut out = String::new();
    let mut sep = false;
    for (i, c) in s[start..].char_indices() {
        match c {
            '-' if i == 0 => out.push('-'),
            '0'..='9' => out.push(c),
            '.' | ',' if !sep => {
                sep = true;
                out.push('.')
            }
            _ => break,
        }
    }
    out.trim_end_matches('.').parse().ok()
}

fn text(n: &Value) -> String {
    n["Text"].as_str().unwrap_or("").to_string()
}

fn children(n: &Value) -> &[Value] {
    n["Children"].as_array().map(|v| v.as_slice()).unwrap_or(&[])
}

fn walk<'a>(n: &'a Value, out: &mut Vec<&'a Value>) {
    out.push(n);
    for c in children(n) {
        walk(c, out);
    }
}

#[derive(PartialEq)]
enum Kind {
    Cpu,
    DGpu,
    IGpu,
}

fn kind(hw: &Value) -> Option<Kind> {
    let img = hw["ImageURL"].as_str().unwrap_or("").to_lowercase();
    if img.contains("cpu") {
        Some(Kind::Cpu)
    } else if img.contains("nvidia") || img.contains("ati") || img.contains("amd") {
        Some(Kind::DGpu)
    } else if img.contains("intel") && (img.contains("gpu") || text(hw).to_lowercase().contains("graphics")) {
        Some(Kind::IGpu)
    } else {
        None
    }
}

/// Czujniki z grupy (np. „Temperatures”) danego sprzętu: [(nazwa małymi literami, wartość)].
fn group(hw: &Value, name: &str) -> Vec<(String, f64)> {
    children(hw)
        .iter()
        .filter(|g| text(g).eq_ignore_ascii_case(name))
        .flat_map(|g| children(g).iter())
        .filter_map(|s| parse_num(&s["Value"]).map(|v| (text(s).to_lowercase(), v)))
        .collect()
}

fn pick(items: &[(String, f64)], prefer: &[&str]) -> Option<f64> {
    prefer
        .iter()
        .find_map(|w| items.iter().find(|(n, _)| n == w))
        .or_else(|| prefer.iter().find_map(|w| items.iter().find(|(n, _)| n.contains(w))))
        .map(|(_, v)| *v)
}

/// Odczyt z drzewa JSON LHM (`data.json`).
pub fn readings_from_lhm(root: &Value, gpu_match: &str, fan: FanChoice) -> Readings {
    let mut nodes = Vec::new();
    walk(root, &mut nodes);
    let mut r = Readings::default();

    if let Some(cpu) = nodes.iter().find(|n| kind(n) == Some(Kind::Cpu)) {
        let temps = group(cpu, "temperatures");
        r.cpu_temp = pick(&temps, &["cpu package", "core (tctl/tdie)", "tctl/tdie", "core (tctl)", "tdie", "package"])
            .or_else(|| temps.iter().map(|(_, v)| *v).reduce(f64::max));
        r.cpu_power = pick(&group(cpu, "powers"), &["cpu package", "package"]);
        r.cpu_usage = pick(&group(cpu, "load"), &["cpu total", "total"]);
        r.cpu_freq = group(cpu, "clocks")
            .into_iter()
            .filter(|(n, _)| {
                (n.starts_with("core") || n.starts_with("p-core") || n.starts_with("e-core")) && !n.contains("bus")
            })
            .map(|(_, v)| v)
            .reduce(f64::max);
    }

    r.cpu_fan = pick_fan(&fans_from_lhm(root), fan);

    let gm = gpu_match.to_lowercase();
    let mut gpus: Vec<&&Value> = nodes
        .iter()
        .filter(|n| matches!(kind(n), Some(Kind::DGpu | Kind::IGpu)))
        .filter(|n| gm.is_empty() || text(n).to_lowercase().contains(&gm))
        .collect();
    gpus.sort_by_key(|n| kind(n) != Some(Kind::DGpu)); // karta dedykowana przed zintegrowaną
    if let Some(gpu) = gpus.first() {
        r.gpu_temp = pick(&group(gpu, "temperatures"), &["gpu core", "gpu hot spot", "core"]);
        r.gpu_power = pick(&group(gpu, "powers"), &["gpu package", "gpu power", "gpu core", "package"]);
        r.gpu_usage = pick(&group(gpu, "load"), &["gpu core", "d3d 3d", "core"]);
        r.gpu_freq = pick(&group(gpu, "clocks"), &["gpu core", "core"]);
    }
    r
}

/// Proste HTTP GET (HTTP/1.0, bez dodatkowych bibliotek) — wystarcza do LHM na localhost.
fn http_get(url: &str, timeout: Duration) -> Result<String, String> {
    let rest = url.strip_prefix("http://").ok_or("lhm_url musi zaczynać się od http://")?;
    let (host, path) = rest.split_once('/').map(|(h, p)| (h, format!("/{p}"))).unwrap_or((rest, "/".into()));
    let addr = (if host.contains(':') { host.to_string() } else { format!("{host}:80") })
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .next()
        .ok_or("nieznany adres LHM")?;
    let mut s = TcpStream::connect_timeout(&addr, timeout).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(timeout)).ok();
    write!(s, "GET {path} HTTP/1.0\r\nHost: {host}\r\nConnection: close\r\n\r\n").map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    let resp = String::from_utf8_lossy(&buf);
    let (head, body) = resp.split_once("\r\n\r\n").ok_or("zła odpowiedź HTTP")?;
    if !head.lines().next().unwrap_or("").contains(" 200") {
        return Err(format!("LHM: {}", head.lines().next().unwrap_or("")));
    }
    Ok(body.to_string())
}

pub struct LhmSource {
    url: String,
    gpu_match: String,
    cpu_fan_match: String,
    cpu_fan_sensor: String,
    fans: Vec<FanSensor>,
}

impl LhmSource {
    pub fn new(cfg: &Config) -> Self {
        LhmSource {
            url: cfg.lhm_url.clone(),
            gpu_match: cfg.gpu_match.clone(),
            cpu_fan_match: cfg.cpu_fan_match.clone(),
            cpu_fan_sensor: cfg.cpu_fan_sensor.clone(),
            fans: Vec::new(),
        }
    }
}

impl Source for LhmSource {
    fn read(&mut self) -> Result<Readings, String> {
        self.fans.clear();
        let body = http_get(&self.url, Duration::from_millis(1000))?;
        let root: Value = serde_json::from_str(body.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        self.fans = fans_from_lhm(&root);
        let fan = FanChoice { sensor: &self.cpu_fan_sensor, name_match: &self.cpu_fan_match };
        Ok(readings_from_lhm(&root, &self.gpu_match, fan))
    }
    fn name(&self) -> &'static str {
        "LibreHardwareMonitor"
    }
    fn fans(&self) -> Vec<FanSensor> {
        self.fans.clone()
    }
}

/// Bez LHM: użycie i zegar CPU z sysinfo, dane GPU NVIDIA z nvidia-smi,
/// temperatura i moc CPU z pomocnika PawnIO (`deepctl-sensors.exe`), gdy działa.
pub struct FallbackSource {
    sys: sysinfo::System,
    smi: bool,
    pawnio: bool,
}

impl FallbackSource {
    pub fn new() -> Self {
        let mut sys = sysinfo::System::new();
        sys.refresh_cpu_usage(); // pierwszy pomiar zeruje licznik
        FallbackSource { sys, smi: true, pawnio: false }
    }

    fn nvidia(&mut self, r: &mut Readings) {
        if !self.smi {
            return;
        }
        let mut cmd = Command::new("nvidia-smi");
        cmd.args(["--query-gpu=temperature.gpu,power.draw,utilization.gpu,clocks.gr", "--format=csv,noheader,nounits"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        match cmd.output() {
            Ok(out) => {
                let s = String::from_utf8_lossy(&out.stdout);
                let v: Vec<Option<f64>> = s
                    .lines()
                    .next()
                    .unwrap_or("")
                    .split(',')
                    .map(|x| parse_num(&Value::String(x.to_string())))
                    .collect();
                if v.len() == 4 {
                    (r.gpu_temp, r.gpu_power, r.gpu_usage, r.gpu_freq) = (v[0], v[1], v[2], v[3]);
                }
            }
            Err(_) => self.smi = false, // brak nvidia-smi — nie próbujemy więcej
        }
    }
}

impl Default for FallbackSource {
    fn default() -> Self {
        Self::new()
    }
}

impl Source for FallbackSource {
    fn read(&mut self) -> Result<Readings, String> {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_cpu_frequency();
        let mut r = Readings {
            cpu_usage: Some(self.sys.global_cpu_usage() as f64),
            cpu_freq: self.sys.cpus().iter().map(|c| c.frequency()).max().map(|f| f as f64),
            ..Default::default()
        };
        self.nvidia(&mut r);
        self.pawnio = false;
        if let Ok(s) = crate::helper::query(Duration::from_millis(300)) {
            if s.cpu_temp.is_some() || s.cpu_power.is_some() {
                (r.cpu_temp, r.cpu_power, self.pawnio) = (s.cpu_temp, s.cpu_power, true);
            }
        }
        Ok(r)
    }
    fn name(&self) -> &'static str {
        if self.pawnio { "sysinfo + nvidia-smi + PawnIO" } else { "sysinfo + nvidia-smi" }
    }
}

/// LHM, a gdy nie odpowiada — zapasowe źródło. Po awarii LHM ponowna próba co 30 s.
pub struct AutoSource {
    lhm: LhmSource,
    fallback: FallbackSource,
    retry_at: Option<Instant>,
}

impl AutoSource {
    pub fn new(lhm: LhmSource) -> Self {
        AutoSource { lhm, fallback: FallbackSource::new(), retry_at: None }
    }
}

impl Source for AutoSource {
    fn read(&mut self) -> Result<Readings, String> {
        if self.retry_at.is_none_or(|t| Instant::now() >= t) {
            match self.lhm.read() {
                Ok(r) => {
                    self.retry_at = None;
                    return Ok(r);
                }
                Err(_) => self.retry_at = Some(Instant::now() + Duration::from_secs(30)),
            }
        }
        self.fallback.read()
    }
    fn name(&self) -> &'static str {
        if self.retry_at.is_none() { self.lhm.name() } else { self.fallback.name() }
    }
    fn fans(&self) -> Vec<FanSensor> {
        self.lhm.fans()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(t: &str, v: &str, img: &str, ch: Vec<Value>) -> Value {
        json!({"Text": t, "Value": v, "ImageURL": img, "Children": ch})
    }
    fn s(t: &str, v: &str) -> Value {
        node(t, v, "", vec![])
    }
    fn g(t: &str, ch: Vec<Value>) -> Value {
        node(t, "", "", ch)
    }

    fn by_name(m: &str) -> FanChoice<'_> {
        FanChoice { sensor: "", name_match: m }
    }

    fn sample() -> Value {
        g("Sensor", vec![g("DESKTOP", vec![
            node("Gigabyte B650M", "", "images_icon/mainboard.png", vec![
                node("Nuvoton", "", "images_icon/chip.png", vec![
                    g("Fans", vec![s("CPU Fan", "1 234 RPM"), s("System Fan #1", "800 RPM"),
                                   json!({"Text": "Fan #3", "Value": "1 650 RPM", "SensorId": "/lpc/nct/fan/2",
                                          "ImageURL": "", "Children": []})])])]),
            node("AMD Ryzen 7 7800X3D", "", "images_icon/cpu.png", vec![
                g("Clocks", vec![s("Bus Speed", "100,0 MHz"), s("Core #1", "4 850,2 MHz"), s("Core #2", "4 700,0 MHz")]),
                g("Temperatures", vec![s("Core (Tctl/Tdie)", "67,4 °C"), s("CCD1 (Tdie)", "60,0 °C")]),
                g("Load", vec![s("CPU Total", "23,5 %"), s("CPU Core #1", "80,0 %")]),
                g("Powers", vec![s("Package", "71,2 W")])]),
            node("AMD Radeon(TM) Graphics", "", "images_icon/ati.png", vec![]),
            node("NVIDIA GeForce RTX 4070", "", "images_icon/nvidia.png", vec![
                g("Temperatures", vec![s("GPU Core", "58,0 °C"), s("GPU Hot Spot", "70,0 °C")]),
                g("Load", vec![s("GPU Core", "96,0 %")]),
                g("Clocks", vec![s("GPU Core", "2 610,0 MHz"), s("GPU Memory", "10 501,0 MHz")]),
                g("Powers", vec![s("GPU Package", "185,3 W")])]),
        ])])
    }

    #[test]
    fn parse_polish_locale() {
        let r = readings_from_lhm(&sample(), "rtx", by_name("cpu"));
        assert_eq!((r.cpu_temp, r.cpu_power, r.cpu_usage, r.cpu_freq),
                   (Some(67.4), Some(71.2), Some(23.5), Some(4850.2)));
        assert_eq!(r.cpu_fan, Some(1234.0));
        assert_eq!((r.gpu_temp, r.gpu_power, r.gpu_usage, r.gpu_freq),
                   (Some(58.0), Some(185.3), Some(96.0), Some(2610.0)));
    }

    #[test]
    fn gpu_match_selects_card() {
        assert_eq!(readings_from_lhm(&sample(), "radeon", by_name("cpu")).gpu_temp, None);
    }

    #[test]
    fn fans_listed_and_picked_by_id() {
        let fans = fans_from_lhm(&sample());
        assert_eq!(fans.len(), 3);
        assert_eq!(fans[0].id, "Nuvoton/CPU Fan");
        assert_eq!(fans[0].label(), "Nuvoton — CPU Fan");
        assert_eq!(fans[2].id, "/lpc/nct/fan/2");
        let pick = |id| readings_from_lhm(&sample(), "", FanChoice { sensor: id, name_match: "cpu" }).cpu_fan;
        assert_eq!(pick("/lpc/nct/fan/2"), Some(1650.0));
        assert_eq!(pick("Nuvoton/System Fan #1"), Some(800.0));
        assert_eq!(pick("nie ma takiego"), None);
        assert_eq!(readings_from_lhm(&sample(), "", by_name("#1")).cpu_fan, Some(800.0));
    }

    #[test]
    fn numbers() {
        assert_eq!(parse_num(&json!("-5,5 °C")), Some(-5.5));
        assert_eq!(parse_num(&json!(" 42 ")), Some(42.0));
        assert_eq!(parse_num(&json!("—")), None);
        assert_eq!(parse_num(&json!(3.5)), Some(3.5));
    }
}
