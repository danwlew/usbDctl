//! `config.toml`: panel settings plus the tile layout.
//!
//! The screen is one or more pages. Each page is a grid (`cols` x `rows`)
//! and tiles occupy rectangles of cells (`col`, `row`, `w`, `h`). With more
//! than one page the panel cycles through them (`seconds` each).

use anyhow::{Context, Result, bail};
use image::Rgb;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const DEFAULT_TOML: &str = include_str!("../assets/default-config.toml");

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Refresh interval of the stats in milliseconds (200-10000).
    pub interval_ms: u64,
    /// Mounting orientation, degrees clockwise (0/90/180/270).
    pub rotate: u32,
    /// 0-100 %, applied in software.
    pub brightness: u8,
    /// LibreHardwareMonitor web-server JSON endpoint.
    pub lhm_url: String,
    /// TTF/OTF font file; empty = Segoe UI.
    pub font: String,
    /// Look of the tiles.
    pub style: Style,
    #[serde(rename = "page")]
    pub pages: Vec<Page>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            interval_ms: 1000,
            rotate: 0,
            brightness: 100,
            lhm_url: "http://127.0.0.1:8085/data.json".into(),
            font: String::new(),
            style: Style::Modern,
            pages: Vec::new(),
        }
    }
}

/// Visual style of the tiles (more skins can join later).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    /// Rounded cards, smooth gradient graphs, frosted glass over backgrounds.
    #[default]
    Modern,
    /// The original flat look: square cards, edge stripe, plain graphs.
    Classic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Page {
    pub name: String,
    /// How long the page stays on screen when there are several.
    pub seconds: f64,
    pub cols: u32,
    pub rows: u32,
    /// Background image; empty = plain dark background.
    pub background: String,
    #[serde(rename = "tile")]
    pub tiles: Vec<Tile>,
}

impl Default for Page {
    fn default() -> Self {
        Self { name: "Main".into(), seconds: 15.0, cols: 4, rows: 2, background: String::new(), tiles: Vec::new() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Cpu,
    Gpu,
    Memory,
    Disks,
    Network,
    Frequency,
    Clock,
    Hostname,
    /// Any LibreHardwareMonitor sensor, picked by `sensor` id.
    Sensor,
}

impl Kind {
    pub const ALL: [Kind; 9] = [
        Kind::Cpu,
        Kind::Gpu,
        Kind::Memory,
        Kind::Disks,
        Kind::Network,
        Kind::Frequency,
        Kind::Clock,
        Kind::Hostname,
        Kind::Sensor,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Kind::Cpu => "cpu",
            Kind::Gpu => "gpu",
            Kind::Memory => "memory",
            Kind::Disks => "disks",
            Kind::Network => "network",
            Kind::Frequency => "frequency",
            Kind::Clock => "clock",
            Kind::Hostname => "hostname",
            Kind::Sensor => "sensor",
        }
    }

    pub fn default_title(self) -> &'static str {
        match self {
            Kind::Cpu => "CPU",
            Kind::Gpu => "GPU 0",
            Kind::Memory => "Memory",
            Kind::Disks => "Disks",
            Kind::Network => "Ethernet",
            Kind::Frequency => "Frequency",
            Kind::Clock => "Clock",
            Kind::Hostname => "Host",
            Kind::Sensor => "Sensor",
        }
    }

    pub fn default_color(self) -> Rgb<u8> {
        Rgb(match self {
            Kind::Cpu => [58, 160, 224],
            Kind::Gpu => [214, 84, 196],
            Kind::Memory => [168, 104, 232],
            Kind::Disks => [125, 192, 42],
            Kind::Network => [232, 120, 64],
            Kind::Frequency => [240, 200, 80],
            Kind::Clock => [120, 200, 255],
            Kind::Hostname => [150, 156, 170],
            Kind::Sensor => [48, 196, 176],
        })
    }

    /// Parts a tile of this kind can show: (id, label, on by default).
    pub fn elements(self) -> &'static [(&'static str, &'static str, bool)] {
        match self {
            Kind::Cpu => &[
                ("load", "Utilization", true),
                ("power", "Power", true),
                ("temp", "Temperature", true),
                ("clock", "Frequency", true),
                ("threads", "Thread count", true),
                ("graph", "History graph", true),
                ("thread_bars", "Per-thread bars", true),
            ],
            Kind::Gpu => &[
                ("load", "Utilization", true),
                ("power", "Power", true),
                ("temp", "Temperature", true),
                ("time", "Time in header", true),
                ("graph", "History graph", true),
                ("dedicated", "Dedicated memory", true),
                ("shared", "Shared memory", true),
                ("total", "Total GPU memory", true),
            ],
            Kind::Memory => &[("percent", "Percent", true), ("used", "Used / total", true), ("graph", "History graph", true)],
            Kind::Disks => &[],
            Kind::Network => &[("recv", "Received", true), ("send", "Sent", true), ("graph", "History graph", true)],
            Kind::Frequency => &[("cpu", "CPU", true), ("gpu", "GPU", true)],
            Kind::Clock => &[("time", "Time", true), ("seconds", "Seconds", false), ("date", "Date", true)],
            Kind::Hostname => &[("uptime", "Uptime", true)],
            Kind::Sensor => &[("graph", "History graph", true)],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tile {
    pub kind: Kind,
    pub col: u32,
    pub row: u32,
    #[serde(default = "one")]
    pub w: u32,
    #[serde(default = "one")]
    pub h: u32,
    /// Header text; omitted = the kind's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Accent colour "#rrggbb"; omitted = the kind's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Parts to show (see `Kind::elements`); omitted = the defaults.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<Vec<String>>,
    /// `sensor`: LibreHardwareMonitor SensorId (see `trofeo sensors --lhm`).
    /// `network`: part of the adapter name; empty = first connected.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sensor: String,
    /// `sensor`: full scale for the graph; omitted = auto (100 for %).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f32>,
}

fn one() -> u32 {
    1
}

impl Tile {
    pub fn new(kind: Kind, col: u32, row: u32, w: u32, h: u32) -> Self {
        Self { kind, col, row, w, h, title: None, color: None, show: None, sensor: String::new(), max: None }
    }

    pub fn title(&self) -> &str {
        self.title.as_deref().unwrap_or(self.kind.default_title())
    }

    pub fn color(&self) -> Rgb<u8> {
        self.color.as_deref().and_then(parse_hex).unwrap_or(self.kind.default_color())
    }

    pub fn shows(&self, element: &str) -> bool {
        match &self.show {
            Some(list) => list.iter().any(|e| e == element),
            None => self.kind.elements().iter().any(|(id, _, on)| *id == element && *on),
        }
    }
}

pub fn parse_hex(s: &str) -> Option<Rgb<u8>> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(Rgb([(v >> 16) as u8, (v >> 8) as u8, v as u8]))
}

pub fn to_hex(c: Rgb<u8>) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0[0], c.0[1], c.0[2])
}

impl Config {
    pub fn parse(text: &str) -> Result<Self> {
        let cfg: Config = toml::from_str(text)?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn default_config() -> Self {
        Self::parse(DEFAULT_TOML).expect("built-in config.toml is valid")
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("invalid {}", path.display()))
    }

    /// Load `path`, writing the default config there first if it is missing.
    pub fn load_or_create(path: &Path) -> Result<Self> {
        if !path.exists() {
            std::fs::write(path, DEFAULT_TOML).with_context(|| format!("write {}", path.display()))?;
        }
        Self::load(path)
    }

    pub fn to_toml(&self) -> String {
        let body = toml::to_string_pretty(self).expect("config serializes");
        format!(
            "# trofeo - Thermalright Trofeo Vision settings.\n\
             # Changes apply immediately (the program reloads this file).\n\
             # Tile kinds: cpu, gpu, memory, disks, network, frequency, clock, hostname, sensor.\n\n{body}"
        )
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        std::fs::write(path, self.to_toml()).with_context(|| format!("write {}", path.display()))
    }

    pub fn validate(&self) -> Result<()> {
        if !(200..=10_000).contains(&self.interval_ms) {
            bail!("interval_ms must be 200-10000");
        }
        if ![0, 90, 180, 270].contains(&self.rotate) {
            bail!("rotate must be 0, 90, 180 or 270");
        }
        if self.brightness > 100 {
            bail!("brightness must be 0-100");
        }
        if self.pages.is_empty() {
            bail!("at least one [[page]] is required");
        }
        for (pi, p) in self.pages.iter().enumerate() {
            let name = if p.name.is_empty() { format!("page {}", pi + 1) } else { p.name.clone() };
            if p.cols == 0 || p.rows == 0 || p.cols > 12 || p.rows > 12 {
                bail!("{name}: cols/rows must be 1-12");
            }
            if p.seconds <= 0.0 {
                bail!("{name}: seconds must be > 0");
            }
            for (ti, t) in p.tiles.iter().enumerate() {
                if t.w == 0 || t.h == 0 || t.col + t.w > p.cols || t.row + t.h > p.rows {
                    bail!("{name}: tile {} ({}) does not fit the {}x{} grid", ti + 1, t.kind.id(), p.cols, p.rows);
                }
                if let Some(c) = &t.color {
                    if parse_hex(c).is_none() {
                        bail!("{name}: tile {} colour {c:?} is not #rrggbb", ti + 1);
                    }
                }
            }
        }
        Ok(())
    }
}

/// Cells covered by more than one tile: (page index, col, row).
pub fn overlaps(page: &Page) -> Vec<(u32, u32)> {
    let mut grid = vec![0u8; (page.cols * page.rows) as usize];
    let mut out = Vec::new();
    for t in &page.tiles {
        for r in t.row..(t.row + t.h).min(page.rows) {
            for c in t.col..(t.col + t.w).min(page.cols) {
                let i = (r * page.cols + c) as usize;
                grid[i] += 1;
                if grid[i] == 2 {
                    out.push((c, r));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid_and_round_trips() {
        let c = Config::default_config();
        assert_eq!(c.pages[0].tiles.len(), 6);
        assert!(overlaps(&c.pages[0]).is_empty());
        let again = Config::parse(&c.to_toml()).unwrap();
        assert_eq!(c, again);
    }

    #[test]
    fn rejects_tiles_outside_grid() {
        let mut c = Config::default_config();
        c.pages[0].tiles[0].col = 4;
        assert!(c.validate().is_err());
    }

    #[test]
    fn show_defaults_and_overrides() {
        let mut t = Tile::new(Kind::Clock, 0, 0, 1, 1);
        assert!(t.shows("time") && !t.shows("seconds"));
        t.show = Some(vec!["seconds".into()]);
        assert!(!t.shows("time") && t.shows("seconds"));
    }
}
