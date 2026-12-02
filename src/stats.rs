//! System readings, matching what Task Manager's Performance tab shows.
//!
//! Everything comes from Windows itself (PDH counters + D3DKMT), so no admin
//! rights or helper programs are needed. If LibreHardwareMonitor's web server
//! is running, its CPU temperature and package power are added on top.

use crate::winperf::{self, Pdh, d3dkmt};
use serde_json::Value;
use std::time::{Duration, Instant};
use sysinfo::{MemoryRefreshKind, System};

const GIB: f32 = 1024.0 * 1024.0 * 1024.0;

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub cpu_load: f32,
    pub cpu_ghz: Option<f32>,
    /// Utilisation of each active logical processor (thread): P cores first.
    pub cpu_threads: Vec<f32>,
    /// Parallel to `cpu_threads`: true for efficiency (E) core threads.
    /// Empty or all false on CPUs with one kind of core.
    pub cpu_thread_e: Vec<bool>,
    /// LibreHardwareMonitor's Tctl/Tdie when available, else PawnIO (helper), else the ACPI thermal zone.
    pub cpu_temp: Option<f32>,
    pub cpu_temp_source: &'static str,
    pub cpu_power_w: Option<f32>,
    pub mem_used_gib: f32,
    pub mem_total_gib: f32,
    pub disks: Vec<Disk>,
    pub nets: Vec<Net>,
    /// The GPU the screens show ([`crate::config::SensorChoice::gpu`]).
    pub gpu: Option<Gpu>,
    /// Every GPU, in a stable order (the chosen one is also in `gpu`).
    pub gpus: Vec<Gpu>,
    pub npu: Option<Npu>,
    pub lhm: bool,
    /// Every LibreHardwareMonitor sensor (empty without LHM).
    pub lhm_sensors: Vec<LhmSensor>,
    pub hostname: String,
    pub uptime_secs: u64,
    /// Game frame rate (PresentMon), when enabled and a game presents frames.
    pub fps: Option<crate::fps::FpsStats>,
}

#[derive(Debug, Clone)]
pub struct LhmSensor {
    /// Stable id, e.g. "/amdcpu/0/temperature/2" (hardware/group/name path on old LHM).
    pub id: String,
    pub hardware: String,
    /// LHM sensor type: Temperature, Load, Power, Clock, Fan, ...
    pub kind: String,
    pub name: String,
    pub value: f32,
    /// Unit as LHM prints it ("°C", "%", "W", "MHz", "RPM"...).
    pub unit: String,
}

impl Stats {
    pub fn sensor(&self, id: &str) -> Option<&LhmSensor> {
        self.lhm_sensors.iter().find(|s| s.id == id)
    }

    /// The GPU whose name contains `name` (case-insensitive); empty = the chosen one.
    pub fn gpu_named(&self, name: &str) -> Option<&Gpu> {
        if name.is_empty() {
            return self.gpu.as_ref();
        }
        let n = name.to_lowercase();
        self.gpus.iter().find(|g| g.name.to_lowercase().contains(&n))
    }

    /// Pick the GPU and apply the chosen sensors.
    pub fn apply_choice(&mut self, c: &crate::config::SensorChoice) {
        self.gpu = pick_gpu(&self.gpus, &c.gpu).cloned();
        let val = |s: &Stats, id: &str| if id.is_empty() { None } else { s.sensor(id).map(|x| x.value) };
        if let Some(v) = val(self, &c.cpu_temp) {
            self.cpu_temp = Some(v);
            self.cpu_temp_source = "lhm";
        }
        if let Some(v) = val(self, &c.cpu_power) {
            self.cpu_power_w = Some(v);
        }
        let (t, p, k) = (val(self, &c.gpu_temp), val(self, &c.gpu_power), val(self, &c.gpu_clock));
        if let Some(g) = self.gpu.as_mut() {
            g.temp = t.or(g.temp);
            g.power_w = p.or(g.power_w);
            g.clock_mhz = k.or(g.clock_mhz);
        }
    }
}

/// The named GPU, else the one with the most dedicated memory (a graphics card
/// before an integrated GPU; stable, unlike "the busiest"), then the busiest.
fn pick_gpu<'a>(gpus: &'a [Gpu], name: &str) -> Option<&'a Gpu> {
    let n = name.to_lowercase();
    if !n.is_empty() {
        if let Some(g) = gpus.iter().find(|g| g.name.to_lowercase().contains(&n)) {
            return Some(g);
        }
    }
    gpus.iter().max_by(|a, b| {
        let mem = |g: &Gpu| (g.dedicated_total_gib * 4.0).round() as i64;
        mem(a).cmp(&mem(b)).then(a.load.total_cmp(&b.load))
    })
}

#[derive(Debug, Clone)]
pub struct Disk {
    pub index: u32,
    pub letters: String,
    pub active: f32,
}

#[derive(Debug, Clone)]
pub struct Net {
    /// "Ethernet" / "Wi-Fi".
    pub label: String,
    /// Adapter name, e.g. "Realtek PCIe 2.5GbE Family Controller".
    pub name: String,
    pub send_bps: f64,
    pub recv_bps: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Gpu {
    #[allow(dead_code)] // shown by `usbdctl sensors`
    pub name: String,
    pub load: f32,
    pub temp: Option<f32>,
    /// From LibreHardwareMonitor only.
    pub power_w: Option<f32>,
    /// Current / maximum core clock in MHz.
    pub clock_mhz: Option<f32>,
    pub clock_max_mhz: Option<f32>,
    pub dedicated_used_gib: f32,
    pub dedicated_total_gib: f32,
    pub shared_used_gib: f32,
    pub shared_total_gib: f32,
}

#[derive(Debug, Clone)]
#[allow(dead_code)] // shown by `usbdctl sensors`, not on the panel
pub struct Npu {
    pub name: String,
    pub load: f32,
}

// Indices into the PDH counter list.
const CPU_UTIL: usize = 0;
const CPU_PERF: usize = 1;
const CPU_FREQ: usize = 2;
const DISK_IDLE: usize = 3;
const NET_SENT: usize = 4;
const NET_RECV: usize = 5;
const NET_BW: usize = 6;
const GPU_ENGINE: usize = 7;
const GPU_DEDICATED: usize = 8;
const GPU_SHARED: usize = 9;
const CPU_THREADS: usize = 10;
const THERMAL_ZONE: usize = 11;
const CPU_PARKED: usize = 12;

pub struct Collector {
    sys: System,
    pdh: Option<Pdh>,
    names: std::collections::HashMap<(u32, i32), Option<String>>,
    agent: ureq::Agent,
    lhm_url: String,
    lhm_retry_at: Instant,
    helper_retry_at: Instant,
    /// The elevated helper runs PresentMon (with GPU busy), so ours is not needed.
    helper_fps: bool,
    /// Which GPU and sensors to use (from config.toml `[sensors]`).
    pub choice: crate::config::SensorChoice,
    /// Efficiency class per logical CPU and the class of P cores.
    classes: std::collections::HashMap<(u16, u8), u8>,
    p_class: u8,
}

impl Collector {
    pub fn new(lhm_url: String) -> anyhow::Result<Self> {
        let sys = System::new().map_err(|e| anyhow::anyhow!("sysinfo: {e:?}"))?;
        let pdh = Pdh::new(&[
            r"\Processor Information(_Total)\% Processor Utility",
            r"\Processor Information(_Total)\% Processor Performance",
            r"\Processor Information(_Total)\Processor Frequency",
            r"\PhysicalDisk(*)\% Idle Time",
            r"\Network Interface(*)\Bytes Sent/sec",
            r"\Network Interface(*)\Bytes Received/sec",
            r"\Network Interface(*)\Current Bandwidth",
            r"\GPU Engine(*)\Utilization Percentage",
            r"\GPU Adapter Memory(*)\Dedicated Usage",
            r"\GPU Adapter Memory(*)\Shared Usage",
            r"\Processor Information(*)\% Processor Utility",
            r"\Thermal Zone Information(*)\High Precision Temperature",
            r"\Processor Information(*)\Parking Status",
        ]);
        if pdh.is_none() {
            eprintln!("warning: Windows performance counters unavailable");
        }
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_millis(400)))
            .build()
            .into();
        Ok(Self {
            sys,
            pdh,
            names: Default::default(),
            agent,
            lhm_url,
            lhm_retry_at: Instant::now(),
            helper_retry_at: Instant::now(),
            helper_fps: false,
            choice: Default::default(),
            p_class: 0,
            classes: {
                let c = crate::topology::efficiency_classes();
                if crate::topology::is_hybrid(&c) { c } else { Default::default() }
            },
        })
        .map(|mut c: Self| {
            c.p_class = c.classes.values().copied().max().unwrap_or(0);
            c
        })
    }

    /// Run our own PresentMon only while the helper does not provide game FPS.
    pub fn ensure_fps(&self, enabled: bool, exe: &str) {
        crate::fps::ensure(enabled && !self.helper_fps, exe);
    }

    fn adapter_name(&mut self, luid: (u32, i32), fallback: &str) -> String {
        self.names
            .entry(luid)
            .or_insert_with(|| d3dkmt::name(luid))
            .clone()
            .unwrap_or_else(|| fallback.to_string())
    }

    /// Rate counters need two samples; call at a steady interval (~1 s).
    pub fn sample(&mut self) -> Stats {
        self.sys.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        let mut s = Stats {
            mem_used_gib: self.sys.used_memory() as f32 / GIB,
            mem_total_gib: self.sys.total_memory() as f32 / GIB,
            hostname: System::host_name().unwrap_or_default(),
            fps: crate::fps::snapshot(),
            uptime_secs: System::uptime().unwrap_or(0),
            ..Default::default()
        };

        if let Some(mut pdh) = self.pdh.take() {
            pdh.collect();
            self.read_pdh(&pdh, &mut s);
            self.pdh = Some(pdh);
        }

        if Instant::now() >= self.lhm_retry_at {
            match self.fetch_lhm() {
                Some(tree) => {
                    apply_lhm(&tree, &mut s);
                    s.lhm = true;
                }
                // Don't stall every frame on a server that is not running.
                None => self.lhm_retry_at = Instant::now() + Duration::from_secs(10),
            }
        }
        // The elevated helper (usbdctl-sensors.exe, set up in the app), when it runs:
        // game FPS with GPU busy, and without LHM CPU temperature and power (PawnIO).
        self.helper_fps = false;
        if Instant::now() >= self.helper_retry_at {
            match crate::helper::query(Duration::from_millis(150)) {
                Ok(h) => {
                    if !s.lhm {
                        if let Some(t) = h.cpu_temp {
                            s.cpu_temp = Some(t as f32);
                            s.cpu_temp_source = "pawnio";
                        }
                        if let Some(p) = h.cpu_power {
                            s.cpu_power_w = Some(p as f32);
                        }
                    }
                    if h.fps_running {
                        self.helper_fps = true;
                        s.fps = h.fps;
                    }
                }
                Err(_) => self.helper_retry_at = Instant::now() + Duration::from_secs(10),
            }
        }
        s.apply_choice(&self.choice);
        s
    }

    fn read_pdh(&mut self, pdh: &Pdh, s: &mut Stats) {
        s.cpu_load = pdh.total(CPU_UTIL).unwrap_or(0.0).clamp(0.0, 100.0) as f32;
        if let (Some(perf), Some(freq)) = (pdh.total(CPU_PERF), pdh.total(CPU_FREQ)) {
            s.cpu_ghz = Some((perf / 100.0 * freq / 1000.0) as f32);
        }

        // ACPI thermal zones (tenths of Kelvin). On this APU the zone follows
        // the CPU closely; LibreHardwareMonitor overrides it when running.
        if let Some(t) = pdh
            .values(THERMAL_ZONE)
            .iter()
            .map(|(_, v)| (*v / 10.0 - 273.15) as f32)
            .filter(|t| (1.0..150.0).contains(t))
            .reduce(f32::max)
        {
            s.cpu_temp = Some(t);
            s.cpu_temp_source = "acpi";
        }

        // Instances are "group,index" plus "_Total" rows. Threads Windows has
        // parked (core parking) are left out, so the bars show active ones.
        let parked: std::collections::HashSet<String> = pdh
            .values(CPU_PARKED)
            .into_iter()
            .filter(|(_, v)| *v >= 0.5)
            .map(|(n, _)| n)
            .collect();
        // (is E core, group, index) -> utilisation; P cores sort first.
        let mut threads: Vec<((bool, u32, u32), f32)> = pdh
            .values(CPU_THREADS)
            .into_iter()
            .filter(|(name, _)| !parked.contains(name))
            .filter_map(|(name, v)| {
                let (g, i) = name.split_once(',')?;
                let (g, i): (u32, u32) = (g.parse().ok()?, i.parse().ok()?);
                let e = self.classes.get(&(g as u16, i as u8)).is_some_and(|c| *c < self.p_class);
                Some(((e, g, i), v.clamp(0.0, 100.0) as f32))
            })
            .collect();
        threads.sort_by_key(|t| t.0);
        s.cpu_thread_e = threads.iter().map(|t| t.0.0).collect();
        s.cpu_threads = threads.into_iter().map(|t| t.1).collect();

        // "0 C:" -> Disk 0 (C:)
        for (name, idle) in pdh.values(DISK_IDLE) {
            let Some((idx, letters)) = name.split_once(' ') else { continue };
            let Ok(index) = idx.parse() else { continue };
            s.disks.push(Disk {
                index,
                letters: letters.to_string(),
                active: (100.0 - idle).clamp(0.0, 100.0) as f32,
            });
        }
        s.disks.sort_by_key(|d| d.index);

        let sent = pdh.values(NET_SENT);
        let recv = pdh.values(NET_RECV);
        for (name, bw) in pdh.values(NET_BW) {
            if bw <= 0.0 {
                continue; // disconnected adapter, Task Manager hides these too
            }
            let get = |v: &[(String, f64)]| v.iter().find(|x| x.0 == name).map_or(0.0, |x| x.1);
            let lower = name.to_ascii_lowercase();
            let wifi = ["wi-fi", "wifi", "wireless", "802.11", "wlan"].iter().any(|k| lower.contains(k));
            s.nets.push(Net {
                label: if wifi { "Wi-Fi".into() } else { "Ethernet".into() },
                name: name.clone(),
                send_bps: get(&sent) * 8.0,
                recv_bps: get(&recv) * 8.0,
            });
        }

        let usage = winperf::engine_usage(&pdh.values(GPU_ENGINE));
        let mem_of = |idx: usize, luid: (u32, i32)| -> f32 {
            pdh.values(idx)
                .iter()
                .filter(|(n, _)| winperf::parse_luid(n) == Some(luid))
                .map(|(_, v)| *v as f32)
                .sum::<f32>()
                / GIB
        };
        for (&luid, u) in usage.iter().filter(|(_, u)| u.is_gpu()) {
            let seg = d3dkmt::segment_size(luid).unwrap_or_default();
            let clock = d3dkmt::node_clock(luid, 0);
            s.gpus.push(Gpu {
                name: self.adapter_name(luid, "GPU"),
                load: u.max as f32,
                temp: d3dkmt::temperature(luid),
                power_w: None,
                clock_mhz: clock.map(|c| c.0),
                clock_max_mhz: clock.map(|c| c.1).filter(|m| *m > 0.0),
                dedicated_used_gib: mem_of(GPU_DEDICATED, luid),
                dedicated_total_gib: seg.dedicated_video as f32 / GIB,
                shared_used_gib: mem_of(GPU_SHARED, luid),
                shared_total_gib: seg.shared_system as f32 / GIB,
            });
        }
        s.gpu = pick_gpu(&s.gpus, "").cloned();
        if let Some((&luid, u)) = usage.iter().find(|(_, u)| u.is_npu()) {
            s.npu = Some(Npu { name: self.adapter_name(luid, "NPU"), load: u.max as f32 });
        }
    }

    fn fetch_lhm(&self) -> Option<Value> {
        let body = self.agent.get(&self.lhm_url).call().ok()?.body_mut().read_to_string().ok()?;
        serde_json::from_str(&body).ok()
    }
}

/// Plausible readings for second `i` of a minute (for screenshots and tests).
pub fn demo(i: usize) -> Stats {
    let t = i as f32;
    let wave = |period: f32, lo: f32, hi: f32| lo + (hi - lo) * (0.5 + 0.5 * (t / period * std::f32::consts::TAU).sin());
    let mut s = demo_stats(t, wave);
    s.gpus = s.gpu.clone().into_iter().collect();
    s
}

fn demo_stats(t: f32, wave: impl Fn(f32, f32, f32) -> f32) -> Stats {
    let _ = t;
    Stats {
        gpus: Vec::new(),
        cpu_load: wave(23.0, 8.0, 64.0),
        cpu_ghz: Some(wave(17.0, 2.9, 5.1)),
        // A hybrid CPU: 8 P cores with two threads each, then 8 E cores.
        cpu_threads: (0..24).map(|k| wave(7.0 + k as f32, 2.0, if k < 16 { 95.0 } else { 60.0 })).collect(),
        cpu_thread_e: (0..24).map(|k| k >= 16).collect(),
        cpu_temp: Some(wave(31.0, 52.0, 84.0)),
        cpu_temp_source: "demo",
        cpu_power_w: Some(wave(19.0, 35.0, 120.0)),
        mem_used_gib: wave(40.0, 30.0, 41.0),
        mem_total_gib: 63.6,
        disks: vec![
            Disk { index: 0, letters: "C:".into(), active: wave(9.0, 0.0, 70.0) },
            Disk { index: 1, letters: "D:".into(), active: wave(13.0, 0.0, 20.0) },
        ],
        nets: vec![Net {
            label: "Ethernet".into(),
            name: "Demo".into(),
            send_bps: wave(11.0, 2e4, 8e5) as f64,
            recv_bps: wave(7.0, 1e5, 2.4e7) as f64,
        }],
        gpu: Some(Gpu {
            name: "Demo GPU".into(),
            load: wave(27.0, 5.0, 98.0),
            temp: Some(wave(29.0, 40.0, 76.0)),
            power_w: Some(wave(27.0, 8.0, 95.0)),
            clock_mhz: Some(wave(27.0, 600.0, 2800.0)),
            clock_max_mhz: Some(2900.0),
            dedicated_used_gib: 21.4,
            dedicated_total_gib: 63.8,
            shared_used_gib: 9.1,
            shared_total_gib: 47.6,
        }),
        npu: None,
        lhm: true,
        lhm_sensors: Vec::new(),
        hostname: "AIBOX".into(),
        uptime_secs: 3 * 86_400 + 5 * 3600 + 17 * 60,
        fps: Some(crate::fps::FpsStats {
            app: "Demo Game".into(),
            pid: 1,
            fps: wave(9.0, 118.0, 144.0),
            frametime_ms: 1000.0 / wave(9.0, 118.0, 144.0),
            low1: wave(13.0, 82.0, 101.0),
            frametimes: (0..240).map(|k| 7.2 + (k as f32 * 0.37 + t).sin().abs() * 1.6 + if k % 47 == 0 { 6.0 } else { 0.0 }).collect(),
            gpu_busy_ms: Some(wave(11.0, 5.9, 7.6)),
        }),
    }
}

/// Average time of each part of a sample over `n` runs (diagnostics).
pub fn time_parts(c: &mut Collector, n: u32) -> String {
    let (mut sys, mut pdh, mut lhm) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    for _ in 0..n {
        let t0 = Instant::now();
        c.sys.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        let t1 = Instant::now();
        let mut s = Stats::default();
        if let Some(mut p) = c.pdh.take() {
            p.collect();
            c.read_pdh(&p, &mut s);
            c.pdh = Some(p);
        }
        let t2 = Instant::now();
        let _ = c.fetch_lhm().map(|t| apply_lhm(&t, &mut s));
        let t3 = Instant::now();
        sys += t1 - t0;
        pdh += t2 - t1;
        lhm += t3 - t2;
    }
    let ms = |d: Duration| d.as_secs_f64() * 1000.0 / n as f64;
    format!("sysinfo {:.1} ms, Windows counters {:.1} ms, LHM {:.1} ms", ms(sys), ms(pdh), ms(lhm))
}

// ---- optional LibreHardwareMonitor extras ---------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hw {
    Other,
    Cpu,
    Gpu,
}

#[derive(Debug, Clone)]
struct Sensor {
    hw: Hw,
    id: String,
    hardware: String,
    unit: String,
    group: String,
    name: String,
    value: f32,
}

fn parse_value(v: &str) -> Option<f32> {
    let num: String = v
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))
        .map(|c| if c == ',' { '.' } else { c })
        .collect();
    num.parse().ok()
}

fn walk(node: &Value, hw: Hw, hardware: &str, group: &str, out: &mut Vec<Sensor>) {
    let text = node.get("Text").and_then(Value::as_str).unwrap_or("");
    let hardware = if node.get("HardwareId").is_some() { text } else { hardware };
    let img = node.get("ImageURL").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    let hw = if img.contains("cpu.png") {
        Hw::Cpu
    } else if ["ati.png", "amd.png", "nvidia.png", "intel.png"].iter().any(|k| img.contains(k)) {
        Hw::Gpu
    } else {
        hw
    };
    match node.get("Children").and_then(Value::as_array) {
        Some(ch) if !ch.is_empty() => {
            for c in ch {
                walk(c, hw, hardware, text, out);
            }
        }
        _ => {
            let raw = node.get("Value").and_then(Value::as_str).unwrap_or("");
            if let Some(v) = parse_value(raw) {
                let group = node.get("Type").and_then(Value::as_str).unwrap_or(group);
                let id = node
                    .get("SensorId")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("{hardware}/{group}/{text}"));
                let unit = raw.trim().trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'));
                out.push(Sensor {
                    hw,
                    id,
                    hardware: hardware.to_string(),
                    unit: unit.trim().to_string(),
                    group: group.to_string(),
                    name: text.to_string(),
                    value: v,
                });
            }
        }
    }
}

fn pick(sensors: &[Sensor], hw: Hw, group: &str, preferred: &[&str]) -> Option<f32> {
    let g: Vec<&Sensor> = sensors.iter().filter(|s| s.hw == hw && s.group.to_ascii_lowercase().starts_with(group)).collect();
    preferred
        .iter()
        .find_map(|p| g.iter().find(|s| s.name.contains(p)))
        .or(g.first())
        .map(|s| s.value)
}

/// LHM sensors of the GPU Windows reports on (by name), so an integrated GPU's
/// readings don't end up on the graphics card's tile; all GPU sensors when no name matches.
fn gpu_sensors(sensors: &[Sensor], adapter: &str) -> Vec<Sensor> {
    let norm = |s: &str| s.to_ascii_lowercase().replace("(tm)", "").replace("(r)", "").split_whitespace().collect::<Vec<_>>().join(" ");
    let want = norm(adapter);
    let all = sensors.iter().filter(|s| s.hw == Hw::Gpu);
    let same = |h: &str| {
        let h = norm(h);
        !h.is_empty() && !want.is_empty() && (h.contains(&want) || want.contains(&h))
    };
    let mine: Vec<Sensor> = all.clone().filter(|s| same(&s.hardware)).cloned().collect();
    if mine.is_empty() { all.cloned().collect() } else { mine }
}

fn apply_lhm(tree: &Value, s: &mut Stats) {
    let mut sensors = Vec::new();
    walk(tree, Hw::Other, "", "", &mut sensors);
    if let Some(t) = pick(&sensors, Hw::Cpu, "temperature", &["Tctl", "Package", "Core (Tdie)", "Core Max"]) {
        s.cpu_temp = Some(t);
        s.cpu_temp_source = "lhm";
    }
    s.cpu_power_w = pick(&sensors, Hw::Cpu, "power", &["Package"]);
    for g in s.gpus.iter_mut().chain(s.gpu.as_mut()) {
        let gpu = gpu_sensors(&sensors, &g.name);
        g.power_w = pick(&gpu, Hw::Gpu, "power", &["GPU Package", "GPU Power", "GPU Core"]);
        if let Some(c) = pick(&gpu, Hw::Gpu, "clock", &["GPU Core"]) {
            g.clock_mhz = Some(c);
        }
        // Not every driver gives Windows a GPU temperature (Task Manager shows none
        // then either); LHM reads it from the card.
        if g.temp.is_none() {
            g.temp = pick(&gpu, Hw::Gpu, "temperature", &["GPU Core", "GPU Temperature", "Core"]);
        }
    }
    s.lhm_sensors = sensors
        .into_iter()
        .map(|x| LhmSensor { id: x.id, hardware: x.hardware, kind: x.group, name: x.name, value: x.value, unit: x.unit })
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lhm_values() {
        assert_eq!(parse_value("45,5 Â°C"), Some(45.5));
        assert_eq!(parse_value("12.0 %"), Some(12.0));
        assert_eq!(parse_value("-"), None);
    }

    #[test]
    fn picks_cpu_temp_from_lhm_tree() {
        let tree: Value = serde_json::from_str(
            r#"{"Text":"Sensor","Children":[{"Text":"PC","Children":[
              {"Text":"AMD Ryzen","ImageURL":"images_icon/cpu.png","Children":[
                {"Text":"Temperatures","Children":[{"Text":"Core (Tctl/Tdie)","Value":"61,3 Â°C","Children":[]}]},
                {"Text":"Powers","Children":[{"Text":"Package","Value":"45.0 W","Children":[]}]}]},
              {"Text":"AMD Radeon","ImageURL":"images_icon/ati.png","Children":[
                {"Text":"Temperatures","Children":[{"Text":"GPU Core","Value":"40 Â°C","Children":[]}]}]}]}]}"#,
        )
        .unwrap();
        let mut s = Stats::default();
        apply_lhm(&tree, &mut s);
        assert_eq!(s.cpu_temp, Some(61.3));
        assert_eq!(s.cpu_power_w, Some(45.0));
    }

    #[test]
    fn gpu_choice_and_sensor_overrides() {
        let g = |name: &str, ded: f32, load: f32| Gpu { name: name.into(), dedicated_total_gib: ded, load, ..Default::default() };
        let mut s = Stats {
            gpus: vec![g("AMD Radeon(TM) Graphics", 0.5, 90.0), g("NVIDIA GeForce RTX 4070", 12.0, 3.0)],
            lhm_sensors: vec![LhmSensor {
                id: "/gpu-nvidia/0/temperature/2".into(),
                hardware: "NVIDIA GeForce RTX 4070".into(),
                kind: "Temperature".into(),
                name: "GPU Hot Spot".into(),
                value: 77.0,
                unit: "°C".into(),
            }],
            ..Default::default()
        };
        s.apply_choice(&Default::default());
        assert_eq!(s.gpu.as_ref().unwrap().name, "NVIDIA GeForce RTX 4070", "the card, not the busier iGPU");
        let mut c = crate::config::SensorChoice { gpu: "radeon".into(), ..Default::default() };
        s.apply_choice(&c);
        assert_eq!(s.gpu.as_ref().unwrap().name, "AMD Radeon(TM) Graphics");
        c = crate::config::SensorChoice { gpu_temp: "/gpu-nvidia/0/temperature/2".into(), ..Default::default() };
        s.apply_choice(&c);
        assert_eq!(s.gpu.as_ref().unwrap().temp, Some(77.0));
        assert_eq!(s.gpu_named("rtx").unwrap().name, "NVIDIA GeForce RTX 4070");
    }

    #[test]
    fn gpu_temp_from_lhm_when_windows_has_none() {
        let tree: Value = serde_json::from_str(
            r#"{"Text":"Sensor","Children":[{"Text":"PC","Children":[
              {"Text":"Intel UHD Graphics 770","HardwareId":"/gpu-intel-integrated/0","ImageURL":"images_icon/intel.png","Children":[
                {"Text":"Temperatures","Children":[{"Text":"GPU Core","Value":"35 °C","Children":[]}]}]},
              {"Text":"NVIDIA GeForce RTX 4070","HardwareId":"/gpu-nvidia/0","ImageURL":"images_icon/nvidia.png","Children":[
                {"Text":"Temperatures","Children":[
                  {"Text":"GPU Hot Spot","Value":"71 °C","Children":[]},
                  {"Text":"GPU Core","Value":"62 °C","Children":[]}]},
                {"Text":"Powers","Children":[{"Text":"GPU Package","Value":"180 W","Children":[]}]}]}]}]}"#,
        )
        .unwrap();
        let gpu = |temp| Gpu { name: "NVIDIA GeForce RTX 4070".into(), load: 90.0, temp, ..Default::default() };
        let mut s = Stats { gpus: vec![gpu(None)], gpu: Some(gpu(None)), ..Default::default() };
        apply_lhm(&tree, &mut s);
        assert_eq!(s.gpus[0].temp, Some(62.0));
        let g = s.gpu.unwrap();
        assert_eq!((g.temp, g.power_w), (Some(62.0), Some(180.0)), "the card's core, not the iGPU or hot spot");
        // Windows' own reading stays.
        let mut s = Stats { gpu: Some(gpu(Some(60.0))), ..Default::default() };
        apply_lhm(&tree, &mut s);
        assert_eq!(s.gpu.unwrap().temp, Some(60.0));
    }
}
