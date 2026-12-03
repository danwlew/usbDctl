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
    /// Frames per second sent to the panel (1-20). Above 1, gauges move
    /// smoothly and clock hands sweep; the panel accepts about 12-15.
    pub fps: u32,
    /// JPEG quality of the frames (30-100).
    pub quality: u8,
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
    /// The user's skin from the `skins` folder (by name); empty = the built-in `style`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub skin: String,
    /// Desktop overlay (OSD) showing a page over other windows.
    pub osd: Osd,
    /// Measure game frame rate with PresentMon.
    pub game_fps: bool,
    /// PresentMon console exe; empty = search the program folder.
    pub presentmon: String,
    /// Which GPU and which sensors the screens use.
    pub sensors: SensorChoice,
    /// DeepCool CH-series case display (segment display next to the panel).
    pub deepcool: crate::deepcool::DeepCool,
    #[serde(rename = "page")]
    pub pages: Vec<Page>,
}

/// Which GPU the screens show and, optionally, which LibreHardwareMonitor sensor
/// gives each main reading. Empty = automatic.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SensorChoice {
    /// Part of the GPU's name (as Windows reports it); empty = the graphics card
    /// with the most dedicated memory (a discrete card before an integrated one).
    pub gpu: String,
    /// LHM sensor ids (`usbdctl sensors --lhm`); empty = automatic.
    pub cpu_temp: String,
    pub cpu_power: String,
    pub gpu_temp: String,
    pub gpu_power: String,
    pub gpu_clock: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            interval_ms: 1000,
            fps: 10,
            quality: 85,
            rotate: 0,
            brightness: 100,
            lhm_url: "http://127.0.0.1:8085/data.json".into(),
            font: String::new(),
            style: Style::Modern,
            skin: String::new(),
            osd: Osd::default(),
            game_fps: false,
            presentmon: String::new(),
            sensors: SensorChoice::default(),
            deepcool: Default::default(),
            pages: Vec::new(),
        }
    }
}

/// Desktop overlay settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Osd {
    pub enabled: bool,
    /// Page shown: 0 = whatever the panel shows, n = page n.
    pub page: usize,
    /// Corner (or edge centre) of the screen the overlay sticks to.
    pub anchor: Anchor,
    /// Distance from that corner in screen pixels (x right/left, y down/up).
    pub x: i32,
    pub y: i32,
    /// Monitor: 0 = primary, n = n-th monitor.
    pub monitor: usize,
    /// Size the window to what is drawn (not the whole panel picture).
    pub crop: bool,
    /// Size relative to the panel picture (0.1-2.0).
    pub scale: f32,
    /// 10-100 %.
    pub opacity: u8,
    /// Mouse clicks pass through to the windows below.
    pub click_through: bool,
    /// No page background: only the cards and elements are drawn.
    pub transparent: bool,
    /// Global shortcut that shows/hides the overlay, e.g. "Ctrl+Shift+O".
    pub hotkey: String,
}

impl Default for Osd {
    fn default() -> Self {
        Self {
            enabled: false,
            page: 0,
            anchor: Anchor::TopLeft,
            x: 40,
            y: 40,
            monitor: 0,
            crop: true,
            scale: 0.5,
            opacity: 90,
            click_through: true,
            transparent: true,
            hotkey: "Ctrl+Shift+O".into(),
        }
    }
}

/// Where a page appears.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ShowOn {
    /// On the panel (in its page rotation) and in the overlay.
    #[default]
    Both,
    /// Only on the panel.
    Panel,
    /// Only in the desktop overlay (skipped by the panel).
    Osd,
}

impl ShowOn {
    fn is_both(&self) -> bool {
        *self == ShowOn::Both
    }
}

impl Config {
    /// Pages the panel cycles through (all of them if every page is overlay-only).
    pub fn panel_pages(&self) -> Vec<usize> {
        let v: Vec<usize> = (0..self.pages.len()).filter(|&i| self.pages[i].show_on != ShowOn::Osd).collect();
        if v.is_empty() { (0..self.pages.len()).collect() } else { v }
    }

    /// Page for the overlay: its own choice, else the panel's page unless that
    /// one is panel-only (then the first page meant for the overlay).
    pub fn osd_page(&self, panel_page: usize) -> Option<usize> {
        if self.osd.page > 0 {
            return (self.osd.page <= self.pages.len()).then(|| self.osd.page - 1);
        }
        match self.pages.get(panel_page) {
            Some(p) if p.show_on != ShowOn::Panel => Some(panel_page),
            _ => (0..self.pages.len())
                .find(|&i| self.pages[i].show_on == ShowOn::Osd)
                .or_else(|| (0..self.pages.len()).find(|&i| self.pages[i].show_on == ShowOn::Both)),
        }
    }
}

/// Where on the screen the overlay is anchored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    #[default]
    TopLeft,
    TopCenter,
    TopRight,
    MiddleLeft,
    Center,
    MiddleRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl Anchor {
    /// Row by row, as a 3x3 picker shows them.
    pub const GRID: [Anchor; 9] = [
        Anchor::TopLeft,
        Anchor::TopCenter,
        Anchor::TopRight,
        Anchor::MiddleLeft,
        Anchor::Center,
        Anchor::MiddleRight,
        Anchor::BottomLeft,
        Anchor::BottomCenter,
        Anchor::BottomRight,
    ];

    /// (horizontal, vertical) as -1 = left/top, 0 = centre, 1 = right/bottom.
    pub fn sides(self) -> (i32, i32) {
        let i = Anchor::GRID.iter().position(|a| *a == self).unwrap() as i32;
        (i % 3 - 1, i / 3 - 1)
    }

    /// Window position for a `w` x `h` overlay in the work area
    /// (left, top, right, bottom) with margins (mx, my).
    pub fn place(self, area: (i32, i32, i32, i32), w: i32, h: i32, mx: i32, my: i32) -> (i32, i32) {
        let (l, t, r, b) = area;
        let (sx, sy) = self.sides();
        let x = match sx {
            -1 => l + mx,
            1 => r - w - mx,
            _ => l + (r - l - w) / 2 + mx,
        };
        let y = match sy {
            -1 => t + my,
            1 => b - h - my,
            _ => t + (b - t - h) / 2 + my,
        };
        (x, y)
    }

    /// Margins that put a `w` x `h` window at (x, y) - the inverse of `place`.
    pub fn margins(self, area: (i32, i32, i32, i32), w: i32, h: i32, x: i32, y: i32) -> (i32, i32) {
        let (l, t, r, b) = area;
        let (sx, sy) = self.sides();
        let mx = match sx {
            -1 => x - l,
            1 => r - w - x,
            _ => x - (l + (r - l - w) / 2),
        };
        let my = match sy {
            -1 => y - t,
            1 => b - h - y,
            _ => y - (t + (b - t - h) / 2),
        };
        (mx, my)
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
    /// White cards on light grey.
    Light,
    /// Deep navy blue.
    Midnight,
    /// Black with glowing card edges in the accent colour.
    Neon,
    /// Warm sepia on aged paper with a brass edge and a serif font.
    Retro,
    /// Old instruments: wood, brass bezels and rivets, needle meters.
    Brass,
    /// Classical: marble, gold ornaments, Palatino, ivory meters.
    Antique,
    /// Green phosphor terminal with scanlines.
    Pipboy,
    /// Casino marquee: burgundy, gold, light bulbs.
    Vegas,
    /// Material Design: white cards with shadows.
    Material,
    /// Windows 2000 windows on a teal desktop.
    Win2000,
    /// KDE Plasma Breeze Dark on a blue wallpaper.
    Plasma,
}

impl Style {
    pub const ALL: [Style; 13] = [
        Style::Modern,
        Style::Classic,
        Style::Light,
        Style::Midnight,
        Style::Neon,
        Style::Retro,
        Style::Brass,
        Style::Antique,
        Style::Pipboy,
        Style::Vegas,
        Style::Material,
        Style::Win2000,
        Style::Plasma,
    ];
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Page {
    pub name: String,
    /// How long the page stays on screen when there are several.
    pub seconds: f64,
    pub cols: u32,
    pub rows: u32,
    /// Where the page is shown: panel and overlay, panel only, overlay only.
    #[serde(skip_serializing_if = "ShowOn::is_both")]
    pub show_on: ShowOn,
    /// Background image; empty = plain background colour.
    pub background: String,
    /// Background colour "#rrggbb" (omitted = the default dark grey).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(rename = "tile")]
    pub tiles: Vec<Tile>,
    /// Free-placed elements, drawn over the tiles (first = bottom).
    #[serde(rename = "element", skip_serializing_if = "Vec::is_empty")]
    pub elements: Vec<Element>,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            name: "Main".into(),
            seconds: 15.0,
            cols: 4,
            rows: 2,
            show_on: ShowOn::Both,
            background: String::new(),
            color: None,
            tiles: Vec::new(),
            elements: Vec::new(),
        }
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
    /// Game frame rate (PresentMon): FPS, 1% low, frame time, frame-time graph.
    Fps,
}

impl Kind {
    pub const ALL: [Kind; 10] = [
        Kind::Cpu,
        Kind::Gpu,
        Kind::Memory,
        Kind::Disks,
        Kind::Network,
        Kind::Frequency,
        Kind::Clock,
        Kind::Hostname,
        Kind::Sensor,
        Kind::Fps,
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
            Kind::Fps => "fps",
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
            Kind::Fps => "FPS",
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
            Kind::Fps => [96, 214, 120],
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
            Kind::Fps => &[
                ("app", "Game name", true),
                ("fps", "FPS", true),
                ("low", "1% low", true),
                ("frametime", "Frame time", true),
                ("graph", "Frame-time graph", true),
            ],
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
    /// `sensor`: LibreHardwareMonitor SensorId (see `usbdctl sensors --lhm`).
    /// `network`: part of the adapter name; empty = first connected.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sensor: String,
    /// `sensor`: full scale for the graph; omitted = auto (100 for %).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f32>,
    /// Not drawn in the desktop overlay.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub osd_hide: bool,
}

fn one() -> u32 {
    1
}

impl Tile {
    pub fn new(kind: Kind, col: u32, row: u32, w: u32, h: u32) -> Self {
        Self { kind, col, row, w, h, title: None, color: None, show: None, sensor: String::new(), max: None, osd_hide: false }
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

// ---- free elements -------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElementKind {
    /// 270° circular gauge.
    Gauge,
    /// Horizontal bar gauge.
    Bar,
    /// History line chart.
    Chart,
    /// Analog clock face.
    Dial,
    /// Digital clock / date (strftime format in `text`).
    Clock,
    /// Static text or a reading (`{}` in `text` is replaced by the value).
    Text,
    /// Rectangle, optionally frosted glass.
    Rect,
    /// Picture or animated GIF.
    Image,
}

impl ElementKind {
    pub const ALL: [ElementKind; 8] = [
        ElementKind::Gauge,
        ElementKind::Bar,
        ElementKind::Chart,
        ElementKind::Dial,
        ElementKind::Clock,
        ElementKind::Text,
        ElementKind::Rect,
        ElementKind::Image,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ElementKind::Gauge => "gauge",
            ElementKind::Bar => "bar",
            ElementKind::Chart => "chart",
            ElementKind::Dial => "dial",
            ElementKind::Clock => "clock",
            ElementKind::Text => "text",
            ElementKind::Rect => "rect",
            ElementKind::Image => "image",
        }
    }

    /// Whether the element shows a reading (has a `metric`).
    pub fn uses_metric(self) -> bool {
        matches!(self, ElementKind::Gauge | ElementKind::Bar | ElementKind::Chart | ElementKind::Text)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

fn yes() -> bool {
    true
}
fn full() -> u8 {
    100
}
fn white() -> String {
    "#ffffff".into()
}
fn is_true(b: &bool) -> bool {
    *b
}
fn is_false(b: &bool) -> bool {
    !*b
}
fn is_full(v: &u8) -> bool {
    *v == 100
}
fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

/// A freely placed element. Position and size are canvas pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Element {
    pub kind: ElementKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Name in the layer list.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Reading to show (see `metrics`), e.g. "cpu.temp" or "lhm:/amdcpu/0/power/0".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub metric: String,
    /// Label (gauge, bar, chart), text (`{}` = value) or clock format.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Main colour "#rrggbb".
    #[serde(default = "white")]
    pub color: String,
    /// Second colour: makes fills a gradient from `color` to `color2`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color2: Option<String>,
    /// Track / face / box background.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// 0-100 %.
    #[serde(default = "full", skip_serializing_if = "is_full")]
    pub opacity: u8,
    /// Font family ("" = Segoe UI).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub font: String,
    /// Font size in px (0 = fit the box).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub size: f32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default)]
    pub align: Align,
    /// Scale minimum.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub min: f32,
    /// Scale maximum (omitted = the reading's natural scale, or automatic).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f32>,
    /// Line / arc / bar thickness in px (0 = automatic).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub thickness: f32,
    /// Corner radius in px (rect, bar; negative = fully rounded).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub radius: f32,
    /// Turn amber/red above warning thresholds.
    #[serde(default, skip_serializing_if = "is_false")]
    pub auto_color: bool,
    /// Rect: frosted glass (blurs what is underneath).
    #[serde(default, skip_serializing_if = "is_false")]
    pub glass: bool,
    /// Chart: smooth curve.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub smooth: bool,
    /// Show the label (`text`) of gauges, bars and charts.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub show_label: bool,
    /// Show the value of gauges, bars and charts.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub show_value: bool,
    /// Dial: second hand. Clock: append seconds when `text` is empty.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub seconds: bool,
    /// Variant: dial "ticks" | "numbers" | "roman" | "none";
    /// bar "above" | "inside" | "none".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub variant: String,
    /// Image: file path (PNG/JPG/GIF/WEBP...).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub image: String,
    /// Not drawn in the desktop overlay.
    #[serde(default, skip_serializing_if = "is_false")]
    pub osd_hide: bool,
}

impl Element {
    /// A new element of `kind` at (x, y) with sensible defaults.
    pub fn new(kind: ElementKind, x: f32, y: f32) -> Self {
        let mut e = Element {
            kind,
            x,
            y,
            w: 200.0,
            h: 200.0,
            name: String::new(),
            metric: String::new(),
            text: String::new(),
            color: white(),
            color2: None,
            background: None,
            opacity: 100,
            font: String::new(),
            size: 0.0,
            bold: false,
            italic: false,
            align: Align::Center,
            min: 0.0,
            max: None,
            thickness: 0.0,
            radius: 0.0,
            auto_color: false,
            glass: false,
            smooth: true,
            show_label: true,
            show_value: true,
            seconds: true,
            variant: String::new(),
            image: String::new(),
            osd_hide: false,
        };
        match kind {
            ElementKind::Gauge => {
                (e.metric, e.text, e.color, e.bold) = ("cpu.temp".into(), "CPU".into(), "#3aa0e0".into(), true);
                e.auto_color = true;
            }
            ElementKind::Bar => {
                (e.w, e.h) = (360.0, 70.0);
                (e.metric, e.text, e.color, e.radius) = ("cpu.load".into(), "CPU".into(), "#3aa0e0".into(), -1.0);
            }
            ElementKind::Chart => {
                (e.w, e.h) = (400.0, 140.0);
                (e.metric, e.text, e.color) = ("cpu.load".into(), "CPU".into(), "#3aa0e0".into());
            }
            ElementKind::Dial => e.variant = "ticks".into(),
            ElementKind::Clock => {
                (e.w, e.h, e.bold) = (300.0, 110.0, true);
                e.seconds = false;
            }
            ElementKind::Text => {
                (e.w, e.h) = (300.0, 80.0);
                e.text = "Text".into();
            }
            ElementKind::Rect => {
                (e.w, e.h, e.radius) = (300.0, 150.0, 12.0);
                e.color = "#1b1d24".into();
            }
            ElementKind::Image => {}
        }
        e
    }

    pub fn color(&self) -> Rgb<u8> {
        parse_hex(&self.color).unwrap_or(Rgb([255, 255, 255]))
    }

    pub fn color2(&self) -> Option<Rgb<u8>> {
        self.color2.as_deref().and_then(parse_hex)
    }

    pub fn background(&self) -> Option<Rgb<u8>> {
        self.background.as_deref().and_then(parse_hex)
    }

    /// Opacity as 0-255 alpha.
    pub fn alpha(&self) -> u8 {
        (self.opacity.min(100) as u32 * 255 / 100) as u8
    }

    pub fn label(&self) -> String {
        if self.name.is_empty() { self.kind.id().to_string() } else { self.name.clone() }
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
            "# usbdctl - settings for the Thermalright Trofeo Vision panel and the DeepCool case display.\n\
             # Changes apply immediately (the program reloads this file).\n\
             # Tile kinds: cpu, gpu, memory, disks, network, frequency, clock, hostname, sensor.\n\
             # [[deepcool.step]] modes: cpu, cpu_fan, gpu, fps (game in the PSU section), test;\n\
             # min_usage = show only while CPU (GPU for gpu/fps) load is at least this [%].\n\n{body}"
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
        if !(1..=20).contains(&self.fps) {
            bail!("fps must be 1-20");
        }
        if !(30..=100).contains(&self.quality) {
            bail!("quality must be 30-100");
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
        self.deepcool.validate().map_err(anyhow::Error::msg)?;
        if !(0.1..=2.0).contains(&self.osd.scale) || !(10..=100).contains(&self.osd.opacity) {
            bail!("osd: scale must be 0.1-2.0 and opacity 10-100");
        }
        if self.osd.page > self.pages.len() {
            bail!("osd: page {} does not exist", self.osd.page);
        }
        for (pi, p) in self.pages.iter().enumerate() {
            let name = if p.name.is_empty() { format!("page {}", pi + 1) } else { p.name.clone() };
            if p.cols == 0 || p.rows == 0 || p.cols > 12 || p.rows > 12 {
                bail!("{name}: cols/rows must be 1-12");
            }
            if p.seconds <= 0.0 {
                bail!("{name}: seconds must be > 0");
            }
            if let Some(c) = &p.color {
                if parse_hex(c).is_none() {
                    bail!("{name}: page colour {c:?} is not #rrggbb");
                }
            }
            for (ei, e) in p.elements.iter().enumerate() {
                if !(e.w > 0.0 && e.h > 0.0) || !e.x.is_finite() || !e.y.is_finite() {
                    bail!("{name}: element {} ({}) needs a positive size", ei + 1, e.kind.id());
                }
                for c in [Some(&e.color), e.color2.as_ref(), e.background.as_ref()].into_iter().flatten() {
                    if parse_hex(c).is_none() {
                        bail!("{name}: element {} colour {c:?} is not #rrggbb", ei + 1);
                    }
                }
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
    fn elements_round_trip_compactly() {
        let mut c = Config::default_config();
        for (i, k) in ElementKind::ALL.iter().enumerate() {
            c.pages[0].elements.push(Element::new(*k, 10.0 * i as f32, 5.0));
        }
        c.pages[0].elements[0].color2 = Some("#ff4040".into());
        let text = c.to_toml();
        assert_eq!(Config::parse(&text).unwrap(), c);
        // Element defaults are not written out.
        let elements = &text[text.find("[[page.element]]").unwrap()..];
        assert!(!elements.contains("show_label") && !elements.contains("opacity"));
        c.pages[0].elements[1].color = "red".into();
        assert!(c.validate().is_err());
    }

    #[test]
    fn page_targets() {
        let mut c = Config::default_config();
        let base = c.pages[0].clone();
        c.pages = vec![
            Page { show_on: ShowOn::Panel, ..base.clone() },
            Page { show_on: ShowOn::Osd, ..base.clone() },
            Page { show_on: ShowOn::Both, ..base.clone() },
        ];
        assert_eq!(c.panel_pages(), vec![0, 2]);
        // Following the panel: a panel-only page hands over to the overlay page.
        assert_eq!(c.osd_page(0), Some(1));
        assert_eq!(c.osd_page(2), Some(2));
        c.osd.page = 1;
        assert_eq!(c.osd_page(2), Some(0));
        // Round trip keeps the targets; "both" is not written.
        let text = c.to_toml();
        assert!(text.contains("show_on = \"osd\"") && !text.contains("show_on = \"both\""));
        assert_eq!(Config::parse(&text).unwrap(), c);
    }

    #[test]
    fn anchors_place_and_invert() {
        let area = (0, 0, 1920, 1040);
        assert_eq!(Anchor::TopLeft.place(area, 300, 100, 20, 10), (20, 10));
        assert_eq!(Anchor::BottomRight.place(area, 300, 100, 20, 10), (1600, 930));
        assert_eq!(Anchor::Center.place(area, 300, 100, 0, 0), (810, 470));
        for a in Anchor::GRID {
            let (x, y) = a.place(area, 300, 100, 15, 25);
            assert_eq!(a.margins(area, 300, 100, x, y), (15, 25), "{a:?}");
        }
        // Second monitor to the right.
        assert_eq!(Anchor::TopRight.place((1920, 0, 4480, 1400), 200, 50, 10, 10), (4270, 10));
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
