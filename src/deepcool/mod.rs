//! DeepCool CH-series case displays (CH270 / CH170 / CH690 DIGITAL, USB 3633).
//!
//! These are segment displays, not pictures: every second they get one 64-byte
//! HID report with the numbers to show and a mode (CPU, CPU + fan, GPU, test).
//! The `fps` mode borrows the display's PSU section for game readings from
//! PresentMon; which value goes into which field is set in `[deepcool.game]`.
//! The mode follows a user-defined rotation ([`rotation::Rotator`]); a step can
//! be limited to times when CPU or GPU usage is above a threshold.
//!
//! The loop ([`run`]) does not read sensors itself: it takes the latest sample
//! the panel loop publishes in [`Status`], so both displays show the same
//! numbers and the sensors are read once.
//! (Ported from the author's deepctl project.)

pub mod device;
pub mod families;
pub mod protocol;
pub mod rotation;

use crate::runner::{Status, sleep_while};
use crate::stats::{LhmSensor, Stats};
use protocol::{Mode, Psu, Readings};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

// ---- settings ([deepcool] in config.toml) -----------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeepCool {
    /// Drive the display when one is plugged in.
    pub enabled: bool,
    /// How often to send the readings (200-10000 ms).
    pub interval_ms: u64,
    pub fahrenheit: bool,
    /// Alarm flag at CPU >= 90 °C (AK / LS / AG displays, beta).
    pub alarm: bool,
    /// Part of the LHM fan name to show as "CPU fan" (case-insensitive).
    pub cpu_fan_match: String,
    /// A specific LHM fan sensor id; empty = by `cpu_fan_match`.
    pub cpu_fan_sensor: String,
    /// What the PSU section shows in the `fps` mode.
    pub game: GameFields,
    /// Modes shown in turn.
    #[serde(rename = "step")]
    pub rotation: Vec<Step>,
}

/// The four fields of the PSU section in the `fps` mode.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GameFields {
    /// "W" field (whole number).
    pub power: GameValue,
    /// Temperature field.
    pub temp: GameValue,
    /// "%" field (0-100).
    pub usage: GameValue,
    /// "RPM" field (whole number).
    pub fan: GameValue,
}

impl Default for GameFields {
    fn default() -> Self {
        Self { power: GameValue::Fps, temp: GameValue::Low1, usage: GameValue::GpuBusy, fan: GameValue::Frametime }
    }
}

/// A game reading for one field of the PSU section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameValue {
    /// Field left empty (zeros).
    None,
    /// Frames per second.
    Fps,
    /// 1% low FPS.
    Low1,
    /// Average time between presents [ms].
    Frametime,
    /// Average GPU busy time [ms] (needs the elevated helper).
    GpuBusy,
    /// GPU busy as % of the frame time: ~100 = the GPU limits the game.
    GpuBusyPct,
    /// Current time as HHMM (21:34 -> 2134). Shown on every step, not only in games.
    Clock,
}

impl GameValue {
    pub const ALL: [GameValue; 7] = [
        GameValue::None,
        GameValue::Fps,
        GameValue::Low1,
        GameValue::Frametime,
        GameValue::GpuBusy,
        GameValue::GpuBusyPct,
        GameValue::Clock,
    ];

    pub fn value(self, f: &crate::fps::FpsStats) -> Option<f64> {
        let v = match self {
            GameValue::None | GameValue::Clock => return None,
            GameValue::Fps => f.fps,
            GameValue::Low1 => f.low1,
            GameValue::Frametime => f.frametime_ms,
            GameValue::GpuBusy => f.gpu_busy_ms?,
            GameValue::GpuBusyPct => f.gpu_busy_ms? / f.frametime_ms * 100.0,
        };
        v.is_finite().then_some(v as f64)
    }
}

impl Default for DeepCool {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_ms: 1000,
            fahrenheit: false,
            alarm: false,
            cpu_fan_match: "cpu".into(),
            cpu_fan_sensor: String::new(),
            game: GameFields::default(),
            rotation: vec![
                Step { mode: Mode::Cpu, seconds: 10.0, min_usage: None, gpu: String::new() },
                Step { mode: Mode::Gpu, seconds: 10.0, min_usage: Some(20.0), gpu: String::new() },
            ],
        }
    }
}

impl DeepCool {
    pub fn validate(&self) -> Result<(), String> {
        if !(200..=10_000).contains(&self.interval_ms) {
            return Err("deepcool.interval_ms must be 200-10000".into());
        }
        if self.rotation.is_empty() {
            return Err("deepcool needs at least one [[deepcool.step]]".into());
        }
        for (i, s) in self.rotation.iter().enumerate() {
            if !(s.seconds > 0.0) {
                return Err(format!("deepcool step {}: seconds must be > 0", i + 1));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub mode: Mode,
    #[serde(default = "ten")]
    pub seconds: f64,
    /// Show the step only while CPU (GPU for a `gpu` / `fps` step) usage is at least this [%].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_usage: Option<f64>,
    /// GPU steps: part of the GPU's name; empty = the GPU chosen in `[sensors]`.
    /// Several `gpu` steps with different GPUs make a multi-GPU sequence.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub gpu: String,
}

fn ten() -> f64 {
    10.0
}

impl Serialize for Mode {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for Mode {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Mode::parse(&String::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

// ---- readings -----------------------------------------------------------------------

/// Fan sensors reported by LibreHardwareMonitor.
pub fn fans(stats: &Stats) -> Vec<&LhmSensor> {
    stats.lhm_sensors.iter().filter(|s| s.kind.eq_ignore_ascii_case("fan")).collect()
}

/// The fan to show: the chosen sensor, else the first whose name contains `name_match`.
pub fn pick_fan(fans: &[&LhmSensor], sensor: &str, name_match: &str) -> Option<f64> {
    if !sensor.is_empty() {
        // The chosen sensor is gone: no reading rather than some other fan.
        return fans.iter().find(|f| f.id == sensor).map(|f| f.value as f64);
    }
    let m = name_match.to_lowercase();
    fans.iter().find(|f| f.name.to_lowercase().contains(&m)).map(|f| f.value as f64)
}

/// What the display shows, from the shared sample.
pub fn readings(stats: &Stats, cfg: &DeepCool) -> Readings {
    let gpu = stats.gpu.as_ref();
    Readings {
        cpu_temp: stats.cpu_temp.map(f64::from),
        cpu_power: stats.cpu_power_w.map(f64::from),
        cpu_usage: Some(stats.cpu_load as f64),
        cpu_freq: stats.cpu_ghz.map(|g| g as f64 * 1000.0),
        cpu_fan: pick_fan(&fans(stats), &cfg.cpu_fan_sensor, &cfg.cpu_fan_match),
        gpu_temp: gpu.and_then(|g| g.temp).map(f64::from),
        gpu_power: gpu.and_then(|g| g.power_w).map(f64::from),
        gpu_usage: gpu.map(|g| g.load as f64),
        gpu_freq: gpu.and_then(|g| g.clock_mhz).map(f64::from),
        gpus: stats
            .gpus
            .iter()
            .map(|g| protocol::GpuReadings {
                name: g.name.clone(),
                temp: g.temp.map(f64::from),
                power: g.power_w.map(f64::from),
                usage: Some(g.load as f64),
                freq: g.clock_mhz.map(f64::from),
            })
            .collect(),
        fps: stats.fps.as_ref().map(|f| f.fps as f64),
        psu: psu(stats.fps.as_ref(), cfg.game, chrono::Local::now().time()),
        psu_idle: psu(None, cfg.game, chrono::Local::now().time()),
    }
}

/// The PSU section: game readings while a game runs, and the time in fields set to `clock`.
fn psu(fps: Option<&crate::fps::FpsStats>, g: GameFields, now: chrono::NaiveTime) -> Psu {
    use chrono::Timelike;
    let field = |v: GameValue| match v {
        GameValue::Clock => Some((now.hour() * 100 + now.minute()) as f64),
        v => fps.and_then(|f| v.value(f)),
    };
    Psu { power: field(g.power), temp: field(g.temp), usage: field(g.usage), fan: field(g.fan) }
}

// ---- loop ---------------------------------------------------------------------------

/// Live state for a UI.
#[derive(Debug, Clone, Default)]
pub struct Live {
    /// "CH270 DIGITAL (0016)" while packets go through.
    pub connected: Option<String>,
    /// Mode on the display and the rotation step (from 0).
    pub mode: Option<Mode>,
    pub step: usize,
    /// Last problem (empty when fine or simply not plugged in).
    pub error: String,
    /// The connected display is supported in beta (written from public docs, untested).
    pub beta: bool,
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

fn load(path: &Path) -> Option<DeepCool> {
    crate::config::Config::load(path).ok().map(|c| c.deepcool)
}

/// Drive the DeepCool display until `stop` is set. Reloads `[deepcool]` when the
/// file changes; config errors are reported by the panel loop, which reads the same file.
pub fn run(config_path: &Path, stop: Arc<AtomicBool>, status: Arc<Status>) {
    let set = |f: &dyn Fn(&mut Live)| {
        if let Ok(mut l) = status.deepcool.lock() {
            f(&mut l)
        }
    };
    let mut stamp = mtime(config_path);
    let mut cfg = load(config_path).filter(|c| c.validate().is_ok()).unwrap_or_default();
    let mut rot = rotation::Rotator::new(cfg.rotation.clone());
    let mut display = device::Display::new();
    let mut last = Instant::now();
    let mut last_err = String::new();

    while !stop.load(Ordering::SeqCst) {
        let tick = Instant::now();
        let now = mtime(config_path);
        if now.is_some() && now != stamp {
            stamp = now;
            if let Some(c) = load(config_path).filter(|c| c.validate().is_ok()) {
                if c != cfg {
                    rot = rotation::Rotator::new(c.rotation.clone());
                    cfg = c;
                }
            }
        }
        if !cfg.enabled {
            display = device::Display::new(); // let go of the device
            set(&|l| *l = Live::default());
            sleep_while(Duration::from_secs(1), &stop);
            last = Instant::now();
            continue;
        }

        let stats = status.stats.lock().ok().and_then(|s| s.clone());
        let r = stats.as_ref().map(|s| readings(s, &cfg)).unwrap_or_default();
        let step = rot.current(&r, tick.duration_since(last).as_secs_f64()).clone();
        last = tick;
        let index = rot.index();
        let opts = families::Opts { fahrenheit: cfg.fahrenheit, alarm: cfg.alarm };
        match display.send(step.mode, &r.with_gpu(&step.gpu), opts) {
            Ok(()) => {
                if !last_err.is_empty() || status.deepcool.lock().is_ok_and(|l| l.connected.is_none()) {
                    status.set_message(format!("DeepCool display connected: {}", display.label));
                }
                last_err.clear();
                let (label, beta) = (display.label.clone(), display.beta);
                set(&|l| {
                    l.beta = beta;
                    l.connected = Some(label.clone());
                    l.mode = Some(step.mode);
                    l.step = index;
                    l.error.clear();
                });
            }
            Err(e) => {
                let absent = e == device::NOT_FOUND;
                if e != last_err && !absent {
                    status.set_message(format!("DeepCool: {e}"));
                }
                last_err = e.clone();
                set(&|l| {
                    *l = Live { error: if absent { String::new() } else { e.clone() }, ..Default::default() };
                });
                sleep_while(Duration::from_secs(3), &stop);
                continue;
            }
        }
        sleep_while(Duration::from_millis(cfg.interval_ms).saturating_sub(tick.elapsed()), &stop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::Gpu;

    fn sensor(id: &str, name: &str, kind: &str, value: f32) -> LhmSensor {
        LhmSensor {
            id: id.into(),
            hardware: "Nuvoton".into(),
            kind: kind.into(),
            name: name.into(),
            value,
            unit: "RPM".into(),
        }
    }

    fn stats() -> Stats {
        Stats {
            cpu_load: 23.5,
            cpu_ghz: Some(4.85),
            cpu_temp: Some(67.5),
            cpu_power_w: Some(71.0),
            gpu: Some(Gpu {
                name: "RTX".into(),
                load: 96.0,
                temp: Some(58.0),
                power_w: Some(185.0),
                clock_mhz: Some(2610.0),
                clock_max_mhz: None,
                dedicated_used_gib: 0.0,
                dedicated_total_gib: 0.0,
                shared_used_gib: 0.0,
                shared_total_gib: 0.0,
            }),
            lhm_sensors: vec![
                sensor("/lpc/nct/fan/0", "CPU Fan", "Fan", 1234.0),
                sensor("/lpc/nct/fan/1", "System Fan #1", "Fan", 800.0),
                sensor("/lpc/nct/temperature/0", "CPU Fan", "Temperature", 40.0),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn clock_in_psu_field() {
        let g = GameFields { fan: GameValue::Clock, ..GameFields::default() };
        let t = chrono::NaiveTime::from_hms_opt(21, 34, 59).unwrap();
        // no game: only the clock field is filled
        assert_eq!(psu(None, g, t), Psu { fan: Some(2134.0), ..Default::default() });
        let t = chrono::NaiveTime::from_hms_opt(9, 5, 0).unwrap();
        assert_eq!(psu(None, g, t).fan, Some(905.0));
        let f = crate::fps::FpsStats { fps: 120.0, frametime_ms: 8.3, low1: 90.0, ..Default::default() };
        let p = psu(Some(&f), g, t);
        assert_eq!((p.power, p.fan), (Some(120.0), Some(905.0)));
    }

    #[test]
    fn readings_from_shared_sample() {
        let r = readings(&stats(), &DeepCool::default());
        assert_eq!(r.cpu_temp, Some(67.5));
        assert_eq!(r.cpu_freq.map(|f| f.round()), Some(4850.0));
        assert_eq!(r.cpu_fan, Some(1234.0));
        assert_eq!((r.gpu_usage, r.gpu_freq), (Some(96.0), Some(2610.0)));
    }

    #[test]
    fn fan_choice() {
        let s = stats();
        let f = fans(&s);
        assert_eq!(f.len(), 2, "only Fan sensors");
        assert_eq!(pick_fan(&f, "/lpc/nct/fan/1", "cpu"), Some(800.0));
        assert_eq!(pick_fan(&f, "", "#1"), Some(800.0));
        assert_eq!(pick_fan(&f, "gone", "cpu"), None);
    }

    #[test]
    fn fps_from_shared_sample() {
        let mut s = stats();
        assert_eq!(readings(&s, &DeepCool::default()).fps, None);
        s.fps = Some(crate::fps::FpsStats { app: "game.exe".into(), fps: 143.6, frametime_ms: 6.96, low1: 98.0, ..Default::default() });
        let r = readings(&s, &DeepCool::default());
        // default: W = FPS, temp = 1% low, % = GPU busy (none without the helper), RPM = ms
        assert_eq!(r.psu, Psu { power: Some(143.6f32 as f64), temp: Some(98.0), usage: None, fan: Some(6.96f32 as f64) });
        s.fps.as_mut().unwrap().gpu_busy_ms = Some(6.264);
        let mut cfg = DeepCool::default();
        cfg.game = GameFields { power: GameValue::None, temp: GameValue::Frametime, usage: GameValue::GpuBusyPct, fan: GameValue::GpuBusy };
        let r = readings(&s, &cfg);
        assert_eq!(r.psu.power, None);
        assert_eq!(r.psu.usage.map(|u| u.round()), Some(90.0));
        assert_eq!(r.psu.fan.map(|u| (u * 1000.0).round()), Some(6264.0));
    }

    #[test]
    fn settings_round_trip() {
        let mut d = DeepCool::default();
        d.rotation.push(Step { mode: Mode::CpuFan, seconds: 2.5, min_usage: Some(55.0), gpu: String::new() });
        d.rotation.push(Step { mode: Mode::Fps, seconds: 8.0, min_usage: None, gpu: String::new() });
        let text = toml::to_string(&d).unwrap();
        assert!(text.contains("mode = \"cpu_fan\"") && text.contains("mode = \"fps\""), "{text}");
        assert!(text.contains("usage = \"gpu_busy\""), "{text}");
        assert_eq!(toml::from_str::<DeepCool>(&text).unwrap(), d);
        assert!(toml::from_str::<DeepCool>("[[step]]\nmode = \"psu\"").is_err());
        let bad = DeepCool { interval_ms: 50, ..Default::default() };
        assert!(bad.validate().is_err());
    }
}
