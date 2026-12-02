//! A common catalogue of readings that elements can show: built-in Windows
//! readings (`cpu.load`, `gpu.temp`, ...) and any LibreHardwareMonitor sensor
//! (`lhm:/amdcpu/0/temperature/2`).

use crate::stats::Stats;

#[derive(Debug, Clone, Copy)]
pub struct MetricInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub label_pl: &'static str,
    pub unit: &'static str,
    /// Natural full scale for gauges (0 = unknown, scale from the data).
    pub max: f32,
}

const fn m(id: &'static str, label: &'static str, label_pl: &'static str, unit: &'static str, max: f32) -> MetricInfo {
    MetricInfo { id, label, label_pl, unit, max }
}

pub const BUILTIN: &[MetricInfo] = &[
    m("cpu.load", "CPU utilization", "CPU - utylizacja", "%", 100.0),
    m("cpu.temp", "CPU temperature", "CPU - temperatura", "°C", 100.0),
    m("cpu.power", "CPU power", "CPU - moc", "W", 0.0),
    m("cpu.clock", "CPU clock", "CPU - zegar", "GHz", 0.0),
    m("cpu.p_load", "CPU P-core load", "CPU - rdzenie P", "%", 100.0),
    m("cpu.e_load", "CPU E-core load", "CPU - rdzenie E", "%", 100.0),
    m("gpu.load", "GPU utilization", "GPU - utylizacja", "%", 100.0),
    m("gpu.temp", "GPU temperature", "GPU - temperatura", "°C", 100.0),
    m("gpu.power", "GPU power", "GPU - moc", "W", 0.0),
    m("gpu.clock", "GPU clock", "GPU - zegar", "GHz", 0.0),
    m("gpu.mem", "GPU memory used", "GPU - zajęta pamięć", "%", 100.0),
    m("mem.load", "RAM used", "RAM - zajęta", "%", 100.0),
    m("mem.used", "RAM used (GB)", "RAM - zajęta (GB)", "GB", 0.0),
    m("net.recv", "Network download", "Sieć - pobieranie", "Mbps", 0.0),
    m("net.send", "Network upload", "Sieć - wysyłanie", "Mbps", 0.0),
    m("disk.max", "Busiest disk", "Najbardziej zajęty dysk", "%", 100.0),
    m("fps.fps", "Game FPS", "Gra - FPS", "FPS", 0.0),
    m("fps.frametime", "Game frame time", "Gra - czas klatki", "ms", 0.0),
    m("fps.low1", "Game 1% low FPS", "Gra - 1% low FPS", "FPS", 0.0),
];

pub const LHM_PREFIX: &str = "lhm:";

#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub value: f32,
    pub unit: String,
    /// Full scale if the metric has a natural one.
    pub max: Option<f32>,
}

pub fn info(id: &str) -> Option<&'static MetricInfo> {
    BUILTIN.iter().find(|m| m.id == id)
}

/// Current value of metric `id`, if available.
pub fn read(s: &Stats, id: &str) -> Option<Reading> {
    if let Some(sensor) = id.strip_prefix(LHM_PREFIX) {
        let x = s.sensor(sensor)?;
        return Some(Reading { value: x.value, unit: x.unit.clone(), max: (x.unit == "%").then_some(100.0) });
    }
    if let Some(n) = id.strip_prefix("disk").and_then(|r| r.strip_suffix(".active")) {
        let idx: u32 = n.parse().ok()?;
        let d = s.disks.iter().find(|d| d.index == idx)?;
        return Some(Reading { value: d.active, unit: "%".into(), max: Some(100.0) });
    }
    let gpu = s.gpu.as_ref();
    let value = match id {
        "cpu.load" => Some(s.cpu_load),
        "cpu.temp" => s.cpu_temp,
        "cpu.power" => s.cpu_power_w,
        "cpu.clock" => s.cpu_ghz,
        "cpu.p_load" | "cpu.e_load" => {
            let want_e = id == "cpu.e_load";
            let v: Vec<f32> = s
                .cpu_threads
                .iter()
                .enumerate()
                .filter(|(i, _)| s.cpu_thread_e.get(*i).copied().unwrap_or(false) == want_e)
                .map(|(_, v)| *v)
                .collect();
            (!v.is_empty()).then(|| v.iter().sum::<f32>() / v.len() as f32)
        }
        "gpu.load" => gpu.map(|g| g.load),
        "gpu.temp" => gpu.and_then(|g| g.temp),
        "gpu.power" => gpu.and_then(|g| g.power_w),
        "gpu.clock" => gpu.and_then(|g| g.clock_mhz).map(|m| m / 1000.0),
        "gpu.mem" => gpu.and_then(|g| {
            let total = g.dedicated_total_gib + g.shared_total_gib;
            (total > 0.0).then(|| (g.dedicated_used_gib + g.shared_used_gib) / total * 100.0)
        }),
        "mem.load" => (s.mem_total_gib > 0.0).then(|| s.mem_used_gib / s.mem_total_gib * 100.0),
        "mem.used" => Some(s.mem_used_gib),
        "net.recv" => s.nets.first().map(|n| (n.recv_bps / 1e6) as f32),
        "net.send" => s.nets.first().map(|n| (n.send_bps / 1e6) as f32),
        "disk.max" => s.disks.iter().map(|d| d.active).reduce(f32::max),
        "fps.fps" => s.fps.as_ref().map(|f| f.fps),
        "fps.frametime" => s.fps.as_ref().map(|f| f.frametime_ms),
        "fps.low1" => s.fps.as_ref().map(|f| f.low1),
        _ => None,
    }?;
    let info = info(id)?;
    Some(Reading { value, unit: info.unit.to_string(), max: (info.max > 0.0).then_some(info.max) })
}

/// Number formatted for its unit ("4.21", "57", "3.4").
pub fn format_number(value: f32, unit: &str) -> String {
    let digits = match unit {
        "GHz" | "V" => 2,
        "Mbps" | "GB" | "ms" => 1,
        _ if value.abs() < 10.0 && value.fract().abs() > 0.05 => 1,
        _ => 0,
    };
    format!("{value:.digits$}")
}

/// "57°C", "85 W", "4.21 GHz", "12%".
pub fn format(r: &Reading) -> String {
    let n = format_number(r.value, &r.unit);
    match r.unit.as_str() {
        "%" | "°C" | "°F" => format!("{n}{}", r.unit),
        "" => n,
        u => format!("{n} {u}"),
    }
}

/// Built-in metrics plus one entry per disk: (id, label).
pub fn catalogue(s: Option<&Stats>, polish: bool) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> =
        BUILTIN.iter().map(|m| (m.id.to_string(), (if polish { m.label_pl } else { m.label }).to_string())).collect();
    if let Some(s) = s {
        for d in &s.disks {
            let label = if polish { format!("Dysk {} ({}) - aktywność", d.index, d.letters) } else { format!("Disk {} ({}) active", d.index, d.letters) };
            out.push((format!("disk{}.active", d.index), label));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::{Disk, LhmSensor};

    fn stats() -> Stats {
        Stats {
            cpu_load: 12.5,
            cpu_temp: Some(61.0),
            mem_used_gib: 16.0,
            mem_total_gib: 64.0,
            disks: vec![Disk { index: 1, letters: "D:".into(), active: 40.0 }],
            lhm_sensors: vec![LhmSensor {
                id: "/lpc/fan/1".into(),
                hardware: "Board".into(),
                kind: "Fan".into(),
                name: "Pump".into(),
                value: 2410.0,
                unit: "RPM".into(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn reads_builtin_disk_and_lhm() {
        let s = stats();
        assert_eq!(read(&s, "cpu.temp").unwrap().value, 61.0);
        assert_eq!(read(&s, "mem.load").unwrap().value, 25.0);
        assert_eq!(read(&s, "disk1.active").unwrap().max, Some(100.0));
        let fan = read(&s, "lhm:/lpc/fan/1").unwrap();
        assert_eq!((fan.value, fan.unit.as_str(), fan.max), (2410.0, "RPM", None));
        assert!(read(&s, "gpu.temp").is_none());
        assert!(read(&s, "nope").is_none());
    }

    #[test]
    fn formats_by_unit() {
        let r = |v: f32, u: &str| format(&Reading { value: v, unit: u.into(), max: None });
        assert_eq!(r(61.4, "°C"), "61°C");
        assert_eq!(r(4.214, "GHz"), "4.21 GHz");
        assert_eq!(r(85.0, "W"), "85 W");
        assert_eq!(r(2410.0, "RPM"), "2410 RPM");
        assert_eq!(r(3.4, "Mbps"), "3.4 Mbps");
    }
}
