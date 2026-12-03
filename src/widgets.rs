//! Renders a configured page: a grid of tiles, each tile one widget kind
//! (CPU, GPU, memory, disks, network, frequency, clock, hostname, any LHM
//! sensor). Styled after Task Manager's Performance tab, drawn with the
//! anti-aliased `gfx` canvas.

use crate::config::{Kind, Page, Style, Tile};
use crate::gfx::{self, Canvas, Fill, Rgba, rgba};
use crate::render::{self, Fit};
use crate::stats::Stats;
use ab_glyph::FontArc;
use anyhow::{Context, Result};
use image::{Rgb, RgbImage};
use std::collections::{HashMap, VecDeque};
use std::path::Path;

use crate::skin::Skin;

const HISTORY: usize = 60;

pub struct Fonts {
    regular: FontArc,
    bold: FontArc,
}

impl Fonts {
    /// Load `custom` if given, else Segoe UI (falling back to Arial).
    pub fn load(custom: Option<&Path>) -> Result<Self> {
        let read = |p: &Path| -> Result<FontArc> {
            let bytes = std::fs::read(p).with_context(|| format!("read font {}", p.display()))?;
            FontArc::try_from_vec(bytes).with_context(|| format!("parse font {}", p.display()))
        };
        if let Some(p) = custom {
            let f = read(p)?;
            return Ok(Self { regular: f.clone(), bold: f });
        }
        let dir = Path::new(r"C:\Windows\Fonts");
        let regular = read(&dir.join("segoeui.ttf")).or_else(|_| read(&dir.join("arial.ttf")))?;
        let bold = read(&dir.join("segoeuisb.ttf"))
            .or_else(|_| read(&dir.join("segoeuib.ttf")))
            .or_else(|_| read(&dir.join("arialbd.ttf")))
            .unwrap_or_else(|_| regular.clone());
        Ok(Self { regular, bold })
    }
}

/// Keeps graph history and caches between frames.
#[derive(Default)]
pub struct Renderer {
    history: HashMap<String, VecDeque<f32>>,
    /// Highest CPU clock seen, used as the frequency bar's full scale.
    cpu_max_ghz: f32,
    /// (path, w, h, background, blurred background for glass cards)
    background: Option<(String, u32, u32, Option<(Canvas, Canvas)>)>,
    /// When set, rendering does not add samples to the graph history
    /// (re-drawing the same reading, e.g. while a layout is edited).
    pub hold: bool,
    /// Look of the tiles.
    pub style: Style,
    /// The user's skin by name (overrides `style` when it loads).
    pub custom_skin: String,
    /// Pictures and GIF frames used by image elements.
    media: crate::elements::Media,
    /// Eased values of gauges and bars, and when the last frame was drawn.
    eased: HashMap<String, f32>,
    last_frame: Option<std::time::Instant>,
    /// False while eased values are still moving towards their targets.
    pub settled: bool,
    /// Show readings at once, without easing (previews, thumbnails).
    pub instant: bool,
    /// Draw no page background (desktop overlay).
    pub transparent: bool,
    /// Drawing for the desktop overlay: tiles and elements marked
    /// `osd_hide` are left out.
    pub for_osd: bool,
    /// Skin textures for the current size: (skin, w, h, background, cards).
    skin_tex: Option<(&'static crate::skin::Skin, u32, u32, Option<Canvas>, Option<Canvas>)>,
}

/// How often a page's picture changes by itself (between readings).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Motion {
    /// Only when readings change.
    Static,
    /// A clock showing hours and minutes.
    PerMinute,
    /// A clock showing seconds or a ticking second hand.
    PerSecond,
    /// A sweeping second hand or an animated GIF.
    EveryFrame,
}

/// The fastest self-changing content on `page`.
pub fn motion(page: &Page) -> Motion {
    use crate::config::ElementKind as K;
    let tiles = page.tiles.iter().map(|t| match t.kind {
        // Frame times change between readings.
        Kind::Fps => Motion::PerSecond,
        Kind::Clock if t.shows("seconds") => Motion::PerSecond,
        Kind::Clock => Motion::PerMinute,
        Kind::Gpu if t.shows("time") => Motion::PerMinute,
        _ => Motion::Static,
    });
    let elements = page.elements.iter().map(|e| match e.kind {
        K::Dial if e.seconds && e.smooth => Motion::EveryFrame,
        K::Dial if e.seconds => Motion::PerSecond,
        K::Dial => Motion::PerMinute,
        K::Clock if e.text.contains("%S") || e.text.contains("%T") || (e.text.is_empty() && e.seconds) => Motion::PerSecond,
        K::Clock => Motion::PerMinute,
        K::Image if e.image.to_ascii_lowercase().ends_with(".gif") => Motion::EveryFrame,
        _ => Motion::Static,
    });
    tiles.chain(elements).max().unwrap_or(Motion::Static)
}

/// Pixel rectangle of a tile plus the font reference size.
#[derive(Clone, Copy)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    /// Reference size for fonts: one grid cell's height (capped by width),
    /// so a tile spanning several cells keeps the same text size.
    u: f32,
    translucent: bool,
    /// The original flat look.
    classic: bool,
    /// Colours of the current skin.
    sk: &'static Skin,
}

impl Area {
    fn pad(&self) -> f32 {
        (self.u * 0.07).round()
    }
    fn inner(&self) -> f32 {
        self.w - 2.0 * self.pad()
    }
    fn radius(&self) -> f32 {
        if self.classic { 0.0 } else { (self.u * 0.06).clamp(4.0, 14.0) }
    }
}

impl Renderer {
    /// Clear graph history (e.g. after the layout changed).
    pub fn reset(&mut self) {
        self.history.clear();
        self.eased.clear();
    }


    /// Record `v` for `key` once per frame and return the history.
    fn push(&mut self, key: &str, v: f32) -> Vec<f32> {
        let h = self.history.entry(key.to_string()).or_default();
        if self.hold && !h.is_empty() {
            return h.iter().copied().collect();
        }
        h.push_back(v);
        while h.len() > HISTORY {
            h.pop_front();
        }
        h.iter().copied().collect()
    }

    /// The page background and its blurred copy (computed once per image/size).
    fn background(&mut self, path: &str, w: u32, h: u32) -> Option<&(Canvas, Canvas)> {
        if path.is_empty() {
            return None;
        }
        let stale = !matches!(&self.background, Some((p, bw, bh, _)) if p == path && *bw == w && *bh == h);
        if stale {
            let img = image::open(path).ok().map(|i| {
                let c = Canvas::from_rgb(&render::fit(&i, w, h, Fit::Cover));
                let blurred = c.blurred((w.min(h) as f32 * 0.04) as u32);
                (c, blurred)
            });
            if img.is_none() {
                eprintln!("warning: cannot open background image {path}");
            }
            self.background = Some((path.to_string(), w, h, img));
        }
        self.background.as_ref().and_then(|b| b.3.as_ref())
    }

    /// Draw `page` on a `w` x `h` canvas. `key` keeps graph histories of
    /// different pages apart.
    pub fn render(&mut self, page: &Page, key: usize, w: u32, h: u32, fonts: &Fonts, s: &Stats) -> RgbImage {
        self.render_canvas(page, key, w, h, fonts, s).to_rgb()
    }

    /// Like [`render`](Self::render), returning the canvas (keeps transparency
    /// when `transparent` is set).
    pub fn render_canvas(&mut self, page: &Page, key: usize, w: u32, h: u32, fonts: &Fonts, s: &Stats) -> Canvas {
        let sk = crate::skin::resolve(self.style, &self.custom_skin);
        // A skin may bring its own font family.
        let skin_fonts;
        let fonts = match sk.font.and_then(|fam| {
            let book = crate::fonts::book();
            Some(Fonts { regular: book.get(fam, false, false)?, bold: book.get(fam, true, false)? })
        }) {
            Some(f) => {
                skin_fonts = f;
                &skin_fonts
            }
            None => fonts,
        };
        // Skin textures, generated once per skin and size.
        let stale = !matches!(&self.skin_tex, Some((st, tw, th, _, _)) if std::ptr::eq(*st, sk) && *tw == w && *th == h);
        if stale {
            let make = |t: Option<(crate::textures::Texture, Rgb<u8>)>, base: Rgb<u8>| {
                t.map(|(kind, accent)| Canvas::from_rgb(&crate::textures::generate(kind, w, h, base, accent)))
            };
            self.skin_tex = Some((sk, w, h, make(sk.bg_texture, sk.bg), make(sk.card_texture, sk.card)));
        }
        let (bg_tex, card_tex) = match &self.skin_tex {
            Some((_, _, _, b, c)) => (b.clone(), c.clone()),
            None => (None, None),
        };
        let page_color = page.color.as_deref().and_then(crate::config::parse_hex);
        let (mut canvas, glass) = if self.transparent {
            (Canvas::transparent(w, h), None)
        } else {
            match self.background(&page.background, w, h) {
            Some((bg, blurred)) => (bg.clone(), Some(blurred.clone())),
            None => match (&bg_tex, page_color) {
                (Some(t), None) => (t.clone(), None),
                _ => (Canvas::new(w, h, page_color.unwrap_or(sk.bg)), None),
            },
            }
        };
        let translucent = glass.is_some();
        if let Some(g) = s.cpu_ghz {
            self.cpu_max_ghz = self.cpu_max_ghz.max(g);
        }

        let cols = page.cols.max(1) as i32;
        let rows = page.rows.max(1) as i32;
        let gap = (w.min(h) / 60).max(4) as i32;
        let cell_w = (w as i32 - gap * (cols + 1)) / cols;
        let cell_h = (h as i32 - gap * (rows + 1)) / rows;
        let u = (cell_h as f32).min(cell_w as f32 * 0.6);

        for (i, t) in page.tiles.iter().enumerate() {
            if self.for_osd && t.osd_hide {
                continue;
            }
            let (tc, tr) = (t.col as i32, t.row as i32);
            let (tw, th) = (t.w.max(1) as i32, t.h.max(1) as i32);
            let area = Area {
                x: (gap + tc * (cell_w + gap)) as f32,
                y: (gap + tr * (cell_h + gap)) as f32,
                w: (tw * cell_w + (tw - 1) * gap) as f32,
                h: (th * cell_h + (th - 1) * gap) as f32,
                u,
                translucent,
                classic: sk.square,
                sk,
            };
            let hkey = format!("{key}:{i}:{}", t.kind.id());
            self.draw_tile(&mut canvas, fonts, s, t, area, &hkey, cell_h as f32, glass.as_ref(), card_tex.as_ref());
        }

        // Free elements on top, first in the list at the bottom.
        let now = chrono::Local::now();
        let tick = std::time::Instant::now();
        let dt = self.last_frame.map(|t| (tick - t).as_secs_f32()).unwrap_or(1.0).min(1.0);
        self.last_frame = Some(tick);
        self.settled = true;
        for (i, e) in page.elements.iter().enumerate() {
            if self.for_osd && e.osd_hide {
                continue;
            }
            let reading = crate::metrics::read(s, &e.metric);
            let history = match &reading {
                Some(r) if e.kind.uses_metric() => self.push(&format!("{key}:e{i}:{}", e.metric), r.value),
                _ => Vec::new(),
            };
            // Gauges and bars glide to a new value (about 0.4 s).
            let value = match (&reading, e.kind) {
                (Some(r), crate::config::ElementKind::Gauge | crate::config::ElementKind::Bar) => {
                    let v = self.eased.entry(format!("{key}:a{i}:{}", e.metric)).or_insert(r.value);
                    *v += (r.value - *v) * if self.instant { 1.0 } else { 1.0 - (-dt * 7.0).exp() };
                    if (r.value - *v).abs() < 0.01 {
                        *v = r.value;
                    } else {
                        self.settled = false;
                    }
                    Some(*v)
                }
                _ => None,
            };
            let cx = crate::elements::Ctx { stats: s, now, history: &history, skin: sk, value };
            crate::elements::draw(&mut canvas, e, &cx, &mut self.media);
        }
        if let Some(tint) = sk.phosphor {
            canvas.phosphor(tint);
        }
        canvas
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tile(
        &mut self,
        c: &mut Canvas,
        f: &Fonts,
        s: &Stats,
        t: &Tile,
        a: Area,
        key: &str,
        cell_h: f32,
        glass: Option<&Canvas>,
        card_tex: Option<&Canvas>,
    ) {
        card(c, a, a.sk.tint(t.color()), glass, card_tex);
        match t.kind {
            Kind::Cpu => {
                let hist = self.push(key, s.cpu_load);
                draw_cpu(c, f, s, t, a, &hist)
            }
            Kind::Gpu => match &s.gpu {
                Some(g) => {
                    let hist = self.push(key, g.load);
                    draw_gpu(c, f, g, t, a, &hist)
                }
                None => draw_value(c, f, t, a, cell_h, t.title(), "n/a", a.sk.fg, "no GPU found", None),
            },
            Kind::Memory => {
                let pct = if s.mem_total_gib > 0.0 { s.mem_used_gib / s.mem_total_gib * 100.0 } else { 0.0 };
                let hist = self.push(key, pct);
                let value = if t.shows("percent") { format!("{pct:.0}%") } else { String::new() };
                let detail = if t.shows("used") { fmt_gb(s.mem_used_gib, s.mem_total_gib) } else { String::new() };
                let graph = t.shows("graph").then_some((hist.as_slice(), 100.0));
                draw_value(c, f, t, a, cell_h, t.title(), &value, a.sk.fg, &detail, graph)
            }
            Kind::Network => {
                let filter = t.sensor.to_ascii_lowercase();
                let net = s.nets.iter().find(|n| filter.is_empty() || n.name.to_ascii_lowercase().contains(&filter));
                match net {
                    Some(n) => {
                        let hist = self.push(key, n.recv_bps.max(n.send_bps) as f32);
                        let title = t.title.clone().unwrap_or_else(|| n.label.clone());
                        let value = if t.shows("recv") { format!("R: {}", fmt_bps(n.recv_bps)) } else { String::new() };
                        let detail = if t.shows("send") { format!("S: {}", fmt_bps(n.send_bps)) } else { String::new() };
                        let max = hist.iter().copied().fold(0.0, f32::max) * 1.15;
                        let graph = t.shows("graph").then_some((hist.as_slice(), max));
                        draw_value(c, f, t, a, cell_h, &title, &value, a.sk.fg, &detail, graph)
                    }
                    None => draw_value(c, f, t, a, cell_h, t.title(), "—", a.sk.dim, "not connected", None),
                }
            }
            Kind::Disks => {
                let bars: Vec<(String, f32, String)> = s
                    .disks
                    .iter()
                    .map(|d| (format!("Disk {} ({})", d.index, d.letters), d.active / 100.0, format!("{:.0}%", d.active)))
                    .collect();
                draw_bars(c, f, t, a, &bars)
            }
            Kind::Frequency => {
                let mut bars = Vec::new();
                if let (true, Some(g)) = (t.shows("cpu"), s.cpu_ghz) {
                    bars.push(("CPU".to_string(), g / self.cpu_max_ghz.max(g).max(0.1), format!("{g:.2} GHz")));
                }
                if let (true, Some(gpu)) = (t.shows("gpu"), &s.gpu) {
                    if let Some(mhz) = gpu.clock_mhz {
                        let max = gpu.clock_max_mhz.unwrap_or(mhz).max(mhz).max(1.0);
                        bars.push(("GPU".to_string(), mhz / max, format!("{:.2} GHz", mhz / 1000.0)));
                    }
                }
                draw_bars(c, f, t, a, &bars)
            }
            Kind::Clock => draw_clock(c, f, t, a),
            Kind::Fps => draw_fps(c, f, s, t, a),
            Kind::Hostname => {
                let detail = if t.shows("uptime") { format!("up {}", fmt_uptime(s.uptime_secs)) } else { String::new() };
                draw_value(c, f, t, a, cell_h, t.title(), &s.hostname, a.sk.fg, &detail, None)
            }
            Kind::Sensor => match s.sensor(&t.sensor) {
                Some(x) => {
                    let hist = self.push(key, x.value);
                    let title = t.title.clone().unwrap_or_else(|| x.name.clone());
                    let digits = if x.value.abs() >= 100.0 || x.unit == "RPM" { 0 } else { 1 };
                    let value = format!("{:.*} {}", digits, x.value, x.unit);
                    let color = if x.unit.contains('C') && x.unit.contains('°') { a.sk.heat(x.value) } else { a.sk.fg };
                    let max = t.max.unwrap_or(if x.unit == "%" {
                        100.0
                    } else {
                        hist.iter().copied().fold(0.0, f32::max) * 1.15
                    });
                    let graph = t.shows("graph").then_some((hist.as_slice(), max));
                    draw_value(c, f, t, a, cell_h, &title, &value, color, &x.hardware, graph)
                }
                None => {
                    let why = if t.sensor.is_empty() {
                        "no sensor chosen"
                    } else if s.lhm {
                        "sensor not found"
                    } else {
                        "LibreHardwareMonitor not running"
                    };
                    draw_value(c, f, t, a, cell_h, t.title(), "—", a.sk.dim, why, None)
                }
            },
        }
    }
}

// ---- formatting -----------------------------------------------------------


/// Bits per second the way Task Manager prints them.
pub fn fmt_bps(bps: f64) -> String {
    let (v, unit) = if bps >= 1e9 {
        (bps / 1e9, "Gbps")
    } else if bps >= 1e6 {
        (bps / 1e6, "Mbps")
    } else {
        (bps / 1e3, "Kbps")
    };
    if v == 0.0 || v >= 100.0 { format!("{v:.0} {unit}") } else { format!("{v:.1} {unit}") }
}

fn fmt_gb(used: f32, total: f32) -> String {
    let t = if total >= 100.0 { format!("{total:.0}") } else { format!("{total:.1}") };
    let u = if used >= 100.0 { format!("{used:.0}") } else { format!("{used:.1}") };
    format!("{u}/{t} GB")
}

fn fmt_uptime(secs: u64) -> String {
    let (d, h, m) = (secs / 86_400, secs / 3600 % 24, secs / 60 % 60);
    if d > 0 { format!("{d}d {h}h {m}m") } else { format!("{h}h {m}m") }
}

// ---- drawing primitives ---------------------------------------------------

fn solid(c: Rgb<u8>) -> Rgba {
    rgba(c, 255)
}

/// Rounded card; over a background image it becomes frosted glass
/// (`glass` is the pre-blurred background).
fn card(c: &mut Canvas, a: Area, accent: Rgb<u8>, glass: Option<&Canvas>, texture: Option<&Canvas>) {
    if let Some(title) = a.sk.win_chrome {
        win_window(c, a, accent, title, glass.is_some());
        return;
    }
    if a.classic {
        // Flat card (darkened over a background) with a stripe on the left edge.
        if glass.is_some() {
            c.fill_rect(a.x, a.y, a.w, a.h, rgba(Rgb([0, 0, 0]), 170));
        } else {
            c.fill_rect(a.x, a.y, a.w, a.h, solid(a.sk.card));
        }
        c.fill_rect(a.x, a.y, 4.0, a.h, solid(accent));
        return;
    }
    let r = a.radius();
    if a.sk.shadow {
        // Material elevation: a few offset, widening translucent layers.
        for i in 1..=5 {
            let k = i as f32;
            c.fill_round_rect(a.x - k * 0.4, a.y + k * 0.9, a.w + k * 0.8, a.h + k * 0.6, r + k, [0, 0, 0, 9]);
        }
    }
    if a.sk.glow {
        // Soft halo in the accent colour (Neon).
        for (width, alpha) in [(10.0, 18), (5.0, 40)] {
            c.stroke_round_rect(a.x, a.y, a.w, a.h, r, width, rgba(accent, alpha));
        }
    }
    if let Some(shape) = gfx::round_rect(a.x, a.y, a.w, a.h, r) {
        if let Some(blurred) = glass {
            c.paste_under(blurred, &shape);
            c.fill_path(&shape, &Fill::Solid(rgba(a.sk.card, a.sk.glass_alpha)));
        } else if let Some(tex) = texture {
            c.paste_under(tex, &shape);
        } else {
            c.fill_path(&shape, &Fill::Solid(solid(a.sk.card)));
        }
    }
    vintage_frame(c, a);
    if let Some(bulb) = a.sk.bulbs {
        marquee(c, a, bulb);
    }
    if a.sk.glow {
        c.stroke_round_rect(a.x + 0.75, a.y + 0.75, a.w - 1.5, a.h - 1.5, r, 1.5, rgba(accent, 230));
    } else {
        // Hairline edge for depth.
        let alpha = if a.translucent { a.sk.edge_alpha.saturating_add(24) } else { a.sk.edge_alpha };
        if alpha > 0 {
            c.stroke_round_rect(a.x + 0.5, a.y + 0.5, a.w - 1.0, a.h - 1.0, r, 1.0, rgba(a.sk.edge, alpha));
        }
    }
    if a.sk.bulbs.is_some() {
        return; // the bulbs run along the left edge too
    }
    // Accent: a rounded pill along the left edge.
    let pw = (a.u * 0.018).clamp(3.0, 6.0);
    let inset = (r * 0.45).max(3.0);
    c.fill_round_rect(a.x + inset * 0.6, a.y + inset, pw, a.h - 2.0 * inset, pw / 2.0, solid(accent));
}

/// Height of the Windows 2000 title bar of a card.
fn win_title_h(a: Area) -> f32 {
    (a.pad() * 0.5 + a.u * 0.19 * 1.25).round()
}

/// Windows 2000 window: raised 3D border, title bar gradient, a button in the accent colour.
fn win_window(c: &mut Canvas, a: Area, accent: Rgb<u8>, (t1, t2): (Rgb<u8>, Rgb<u8>), over_image: bool) {
    let (x, y, w, h) = (a.x.round(), a.y.round(), a.w.round(), a.h.round());
    c.fill_rect(x, y, w, h, rgba(a.sk.card, if over_image { 235 } else { 255 }));
    let px = |c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, col: [u8; 3]| c.fill_rect(x, y, w, h, solid(Rgb(col)));
    // Raised edge: light top-left, dark bottom-right, two pixels each.
    px(c, x, y, w, 1.0, [212, 208, 200]);
    px(c, x, y, 1.0, h, [212, 208, 200]);
    px(c, x + 1.0, y + 1.0, w - 2.0, 1.0, [255, 255, 255]);
    px(c, x + 1.0, y + 1.0, 1.0, h - 2.0, [255, 255, 255]);
    px(c, x, y + h - 1.0, w, 1.0, [64, 64, 64]);
    px(c, x + w - 1.0, y, 1.0, h, [64, 64, 64]);
    px(c, x + 1.0, y + h - 2.0, w - 2.0, 1.0, [128, 128, 128]);
    px(c, x + w - 2.0, y + 1.0, 1.0, h - 2.0, [128, 128, 128]);
    // Title bar.
    let (bx, by, bw, bh) = (x + 3.0, y + 3.0, w - 6.0, win_title_h(a));
    c.fill_rect(bx, by, bw, bh, Fill::Linear { from: (bx, by), to: (bx + bw, by), stops: vec![(0.0, solid(t1)), (1.0, solid(t2))] });
    // Window icon on the left: a small raised square in the tile's accent colour
    // (the right side stays free for the clock some tiles show there).
    let s = (bh - 4.0).max(6.0);
    let (sx, sy) = (bx + 2.0, by + 2.0);
    px(c, sx, sy, s, s, [212, 208, 200]);
    px(c, sx, sy, s, 1.0, [255, 255, 255]);
    px(c, sx, sy, 1.0, s, [255, 255, 255]);
    px(c, sx, sy + s - 1.0, s, 1.0, [64, 64, 64]);
    px(c, sx + s - 1.0, sy, 1.0, s, [64, 64, 64]);
    let m = (s * 0.28).round();
    c.fill_rect(sx + m, sy + m, s - 2.0 * m, s - 2.0 * m, solid(accent));
}

/// Marquee light bulbs along the card edge (Vegas).
fn marquee(c: &mut Canvas, a: Area, bulb: Rgb<u8>) {
    // On the card's edge, so they stay clear of the text.
    let r = (a.u * 0.012).clamp(1.6, 3.5);
    let inset = r + 1.0;
    let (x0, y0, x1, y1) = (a.x + inset, a.y + inset, a.x + a.w - inset, a.y + a.h - inset);
    let step = r * 4.2;
    let mut spots = Vec::new();
    let n = ((x1 - x0) / step).floor().max(1.0);
    for i in 0..=n as i32 {
        let x = x0 + (x1 - x0) * i as f32 / n;
        spots.push((x, y0));
        spots.push((x, y1));
    }
    let n = ((y1 - y0) / step).floor().max(1.0);
    for i in 1..n as i32 {
        let y = y0 + (y1 - y0) * i as f32 / n;
        spots.push((x0, y));
        spots.push((x1, y));
    }
    for (x, y) in spots {
        c.fill_circle(x, y, r * 2.2, rgba(bulb, 34));
        c.fill_circle(x, y, r, solid(bulb));
        c.fill_circle(x - r * 0.3, y - r * 0.3, r * 0.45, [255, 255, 245, 230]);
    }
}

/// Bezel, rivets and ornaments of vintage skins.
fn vintage_frame(c: &mut Canvas, a: Area) {
    let sk = a.sk;
    let r = a.radius();
    if let Some((light, dark)) = sk.bezel {
        // Metal bezel: diagonal light/dark/light gradient, dark inner line.
        let bw = (a.u * 0.035).clamp(3.0, 8.0);
        let metal = Fill::Linear {
            from: (a.x, a.y),
            to: (a.x + a.w, a.y + a.h),
            stops: vec![(0.0, solid(light)), (0.45, solid(dark)), (0.7, solid(light)), (1.0, solid(dark))],
        };
        if let Some(p) = gfx::round_rect(a.x + bw / 2.0, a.y + bw / 2.0, a.w - bw, a.h - bw, (r - bw / 2.0).max(0.0)) {
            c.stroke_path(&p, &metal, bw, false);
        }
        c.stroke_round_rect(a.x + bw, a.y + bw, a.w - 2.0 * bw, a.h - 2.0 * bw, (r - bw).max(0.0), 1.0, [0, 0, 0, 150]);
        if sk.rivets {
            let rr = (bw * 0.62).max(2.0);
            let inset = bw * 2.4 + rr;
            for (x, y) in [(a.x + inset, a.y + inset), (a.x + a.w - inset, a.y + inset), (a.x + inset, a.y + a.h - inset), (a.x + a.w - inset, a.y + a.h - inset)] {
                c.fill_circle(x + 0.8, y + 0.8, rr, [0, 0, 0, 120]);
                c.fill_circle(x, y, rr, solid(dark));
                c.fill_circle(x - rr * 0.25, y - rr * 0.25, rr * 0.6, solid(light));
            }
        }
    }
    if let Some(gold) = sk.ornaments {
        // Inner frame line with concave corner flourishes and dots.
        let i = (a.u * 0.045).clamp(5.0, 12.0);
        let k = (a.u * 0.06).clamp(6.0, 14.0);
        let (x0, y0, x1, y1) = (a.x + i, a.y + i, a.x + a.w - i, a.y + a.h - i);
        let line = rgba(gold, 210);
        let w = 1.3;
        c.line(&[(x0 + k, y0), (x1 - k, y0)], w, line);
        c.line(&[(x0 + k, y1), (x1 - k, y1)], w, line);
        c.line(&[(x0, y0 + k), (x0, y1 - k)], w, line);
        c.line(&[(x1, y0 + k), (x1, y1 - k)], w, line);
        // Quarter arcs bowing inwards at each corner, and a dot.
        for (cx, cy, start) in [(x0, y0, 0.0), (x1, y0, 90.0), (x1, y1, 180.0), (x0, y1, 270.0)] {
            c.stroke_arc(cx, cy, k, start, 90.0, w, true, &Fill::Solid(line));
            let (dx, dy) = gfx::deg_to_point(cx, cy, k * 0.45, start + 45.0);
            c.fill_circle(dx, dy, w * 1.4, line);
        }
    }
}

/// Smooth area graph, newest sample on the right.
#[allow(clippy::too_many_arguments)]
fn graph(c: &mut Canvas, hist: &[f32], max: f32, color: Rgb<u8>, x: f32, y: f32, w: f32, h: f32, classic: bool) {
    if w <= 4.0 || h <= 4.0 || hist.len() < 2 {
        return;
    }
    let max = max.max(1e-6);
    let step = w / (HISTORY - 1) as f32;
    let x0 = x + w - step * (hist.len() - 1) as f32;
    let line_w = (h * 0.03).clamp(1.5, 3.0);
    let top = y + line_w;
    let bottom = y + h;
    let pts: Vec<(f32, f32)> = hist
        .iter()
        .enumerate()
        .map(|(i, v)| (x0 + step * i as f32, bottom - (v / max).clamp(0.0, 1.0) * (bottom - top)))
        .collect();
    if classic {
        // Original look: straight segments, flat translucent fill.
        c.fill_under(&pts, bottom, &Fill::Solid(rgba(color, 90)));
        c.line(&pts, 2.0, solid(color));
        return;
    }
    let pts = gfx::smooth(&pts, 6);
    // Keep the spline inside the box (it can overshoot between samples).
    let pts: Vec<(f32, f32)> = pts.into_iter().map(|(px, py)| (px, py.clamp(top, bottom))).collect();
    let fill = Fill::Linear {
        from: (0.0, top),
        to: (0.0, bottom),
        stops: vec![(0.0, rgba(color, 110)), (1.0, rgba(color, 8))],
    };
    c.fill_under(&pts, bottom, &fill);
    c.line(&pts, line_w, solid(color));
}

/// Largest size <= `max` at which `text` fits in `width`.
fn fit_px(f: &FontArc, text: &str, max: f32, width: f32) -> f32 {
    let mut s = max;
    while s > 8.0 && gfx::text_size(f, s, text).0 > width {
        s *= 0.93;
    }
    s
}

fn truncate_to(f: &FontArc, px: f32, text: &str, width: f32) -> String {
    if gfx::text_size(f, px, text).0 <= width {
        return text.to_string();
    }
    let mut t: String = text.to_string();
    while !t.is_empty() && gfx::text_size(f, px, &format!("{t}…")).0 > width {
        t.pop();
    }
    format!("{}…", t.trim_end())
}

fn draw_title(c: &mut Canvas, f: &Fonts, a: Area, title: &str) {
    if a.sk.win_chrome.is_some() {
        // White bold caption in the title bar, after the window icon.
        let bh = win_title_h(a);
        let px = fit_px(&f.bold, title, bh * 0.72, a.w - 12.0 - bh * 1.4);
        let ty = a.y + 3.0 + (bh - px * 1.2) / 2.0;
        c.text(&f.bold, px, a.x + 8.0 + bh, ty, [255, 255, 255, 255], title);
        return;
    }
    let px = fit_px(&f.regular, title, a.u * 0.19, a.inner());
    c.text(&f.regular, px, a.x + a.pad(), a.y + a.pad() / 2.0, solid(a.sk.dim), title);
}

/// Title, one big value, a detail line and an optional history graph.
#[allow(clippy::too_many_arguments)]
fn draw_value(
    c: &mut Canvas,
    f: &Fonts,
    t: &Tile,
    a: Area,
    cell_h: f32,
    title: &str,
    value: &str,
    value_color: Rgb<u8>,
    detail: &str,
    graph_data: Option<(&[f32], f32)>,
) {
    // Fonts follow a regular cell even when the tile spans several.
    let fh = a.h.min(a.w * 0.6).min(cell_h);
    let a = Area { u: fh, ..a };
    let (pad, inner) = (a.pad(), a.inner());
    let vy = a.y + pad / 2.0 + fh * 0.21;
    let vs = if value.is_empty() { 0.0 } else { fit_px(&f.bold, value, fh * 0.34, inner) };
    let dy = if value.is_empty() { vy } else { vy + vs * 1.05 };
    let ds = fh * 0.15;
    let text_bottom = if detail.is_empty() { dy } else { dy + ds * 1.2 };

    // The graph fills the space under the text; if that is too small it
    // takes the bottom quarter and runs behind the text.
    if let Some((hist, max)) = graph_data {
        let bottom = a.y + a.h - pad * 0.5;
        let top = (text_bottom + pad * 0.3).min(bottom - a.h * 0.25);
        graph(c, hist, max, a.sk.tint(t.color()), a.x + pad, top, a.w - 2.0 * pad, bottom - top, a.classic);
    }
    draw_title(c, f, a, title);
    if !value.is_empty() {
        c.text(&f.bold, vs, a.x + pad, vy, solid(value_color), value);
    }
    if !detail.is_empty() {
        let txt = truncate_to(&f.regular, ds, detail, inner);
        c.text(&f.regular, ds, a.x + pad, dy, solid(a.sk.fg), &txt);
    }
}

/// Pill-shaped progress bar.
#[allow(clippy::too_many_arguments)]
fn pill(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, frac: f32, color: Rgb<u8>, classic: bool, track: Rgb<u8>) {
    if classic {
        c.fill_rect(x, y, w, h, solid(track));
        let fw = frac.clamp(0.0, 1.0) * w;
        if fw > 0.5 {
            c.fill_rect(x, y, fw, h, solid(color));
        }
        return;
    }
    let r = h / 2.0;
    c.fill_round_rect(x, y, w, h, r, solid(track));
    if frac > 0.002 {
        // At least a full circle, so tiny values still read as a pill.
        let fw = (frac.clamp(0.0, 1.0) * w).max(h).min(w);
        c.fill_round_rect(x, y, fw, h, r, solid(color));
    }
}

/// Labelled rows: label left, value right (large), bar underneath.
fn draw_bars(c: &mut Canvas, f: &Fonts, t: &Tile, a: Area, bars: &[(String, f32, String)]) {
    let (pad, inner) = (a.pad(), a.inner());
    draw_title(c, f, a, t.title());
    if bars.is_empty() {
        return;
    }
    let top = a.y + pad / 2.0 + a.u * 0.25;
    let slot = (a.y + a.h - pad / 2.0 - top) / bars.len() as f32;
    let value_s = (slot * 0.6).min(a.u * 0.3);
    let label_s = value_s * 0.78;
    let bar_h = (slot * 0.12).max(4.0).round();
    for (i, (label, v, txt)) in bars.iter().enumerate() {
        let sy = top + i as f32 * slot;
        let ly = sy + (value_s - label_s) * 0.8;
        c.text(&f.regular, label_s, a.x + pad, ly, solid(a.sk.fg), label);
        let (pw, _) = gfx::text_size(&f.bold, value_s, txt);
        c.text(&f.bold, value_s, a.x + a.w - pad - pw, sy, solid(a.sk.fg), txt);
        let by = sy + value_s * 1.1;
        pill(c, a.x + pad, by, inner, bar_h, *v, a.sk.tint(t.color()), a.classic, a.sk.track);
    }
}

/// Big values spread across the tile: first left, last right, middle centred.
fn draw_triplet(c: &mut Canvas, f: &Fonts, cols: &[(String, Rgb<u8>)], a: Area, y: f32) {
    if cols.is_empty() {
        return;
    }
    let (pad, inner) = (a.pad(), a.inner());
    let slot = inner / cols.len() as f32;
    let mut big = a.u * 0.34;
    for (txt, _) in cols {
        big = big.min(fit_px(&f.bold, txt, big, slot - pad / 2.0));
    }
    let last = cols.len() - 1;
    for (i, (txt, color)) in cols.iter().enumerate() {
        let (tw, _) = gfx::text_size(&f.bold, big, txt);
        let tx = match i {
            0 => a.x + pad,
            i if i == last => a.x + a.w - pad - tw,
            _ => a.x + pad + slot * i as f32 + (slot - tw) / 2.0,
        };
        c.text(&f.bold, big, tx, y, solid(*color), txt);
    }
}

/// "12%", "85 W", "74°C" - whichever are enabled and known.
fn triplet(t: &Tile, sk: &Skin, load: f32, power: Option<f32>, temp: Option<f32>) -> Vec<(String, Rgb<u8>)> {
    let fg = sk.fg;
    let mut cols = Vec::new();
    if t.shows("load") {
        cols.push((format!("{load:.0}%"), fg));
    }
    if let (true, Some(p)) = (t.shows("power"), power) {
        cols.push((format!("{p:.0} W"), fg));
    }
    if let (true, Some(v)) = (t.shows("temp"), temp) {
        cols.push((format!("{v:.0}°C"), sk.heat(v)));
    }
    cols
}

// ---- widgets ----------------------------------------------------------------

fn draw_cpu(c: &mut Canvas, f: &Fonts, s: &Stats, t: &Tile, a: Area, hist: &[f32]) {
    let (pad, inner, u) = (a.pad(), a.inner(), a.u);
    let line = u * 0.14;
    draw_title(c, f, a, t.title());
    let mut cy = a.y + pad / 2.0 + u * 0.23;

    let cols = triplet(t, a.sk, s.cpu_load, s.cpu_power_w, s.cpu_temp);
    if !cols.is_empty() {
        draw_triplet(c, f, &cols, a, cy);
        cy += u * 0.39;
    }
    let mut detail = Vec::new();
    if let (true, Some(g)) = (t.shows("clock"), s.cpu_ghz) {
        detail.push(format!("{g:.2} GHz"));
    }
    let e_threads = s.cpu_thread_e.iter().filter(|e| **e).count();
    if t.shows("threads") {
        if e_threads > 0 {
            let p_threads = s.cpu_threads.len() - e_threads;
            detail.push(format!("{} threads ({p_threads}P · {e_threads}E)", s.cpu_threads.len()));
        } else {
            detail.push(format!("{} active threads", s.cpu_threads.len()));
        }
    }
    if !detail.is_empty() {
        let txt = truncate_to(&f.regular, line, &detail.join("   "), inner);
        c.text(&f.regular, line, a.x + pad, cy, solid(a.sk.fg), &txt);
        cy += line * 1.5;
    }

    let bottom = a.y + a.h - pad;
    let bars = t.shows("thread_bars") && !s.cpu_threads.is_empty();
    if t.shows("graph") {
        // Share the rest with the thread bars, or take it all.
        let gh = if bars { a.h * 0.16 } else { bottom - cy };
        graph(c, hist, 100.0, a.sk.tint(t.color()), a.x + pad, cy, inner, gh.min(bottom - cy), a.classic);
        cy += gh + pad;
    }
    if !bars || bottom - cy < 8.0 {
        return;
    }

    // One vertical bar per active logical processor. On hybrid CPUs the
    // E-core threads get their own colour and are set apart: a gap in one
    // row, or their own row when two rows are needed.
    let n = s.cpu_threads.len();
    let is_e = |i: usize| s.cpu_thread_e.get(i).copied().unwrap_or(false);
    let hybrid = e_threads > 0 && e_threads < n;
    let two_rows = inner / (n as f32) < 7.0 && n > 1;
    let rows: Vec<Vec<usize>> = if two_rows && hybrid {
        vec![(0..n).filter(|&i| !is_e(i)).collect(), (0..n).filter(|&i| is_e(i)).collect()]
    } else if two_rows {
        let half = n.div_ceil(2);
        vec![(0..half).collect(), (half..n).collect()]
    } else {
        vec![(0..n).collect()]
    };
    let row_gap = pad / 2.0;
    let row_h = (bottom - cy - row_gap * (rows.len() - 1) as f32) / rows.len() as f32;
    let accent = a.sk.tint(t.color());
    let e_color = a.sk.tint(Rgb([72, 204, 172]));
    for (r, row) in rows.iter().enumerate() {
        let count = row.len().max(1) as f32;
        let split_gap = if !two_rows && hybrid { pad * 0.8 } else { 0.0 };
        let gap = if inner / count >= 10.0 { 3.0 } else { 1.5 };
        let bar_w = ((inner - split_gap - gap * (count - 1.0)) / count).max(1.0);
        let radius = if a.classic { 0.0 } else { (bar_w / 2.0).min(4.0) };
        let by = cy + r as f32 * (row_h + row_gap);
        let mut bx = a.x + pad;
        for (k, &i) in row.iter().enumerate() {
            if k > 0 && is_e(i) && !is_e(row[k - 1]) {
                bx += split_gap;
            }
            let v = s.cpu_threads[i];
            c.fill_round_rect(bx, by, bar_w, row_h, radius, solid(a.sk.track));
            let fill = (v / 100.0).clamp(0.0, 1.0) * row_h;
            if fill > 0.5 {
                let color = if v >= 90.0 {
                    Rgb([255, 110, 80])
                } else if v >= 60.0 {
                    Rgb([255, 190, 70])
                } else if is_e(i) {
                    e_color
                } else {
                    accent
                };
                c.fill_round_rect(bx, by + row_h - fill, bar_w, fill, radius.min(fill / 2.0), solid(color));
            }
            bx += bar_w + gap;
        }
    }
}

fn draw_gpu(c: &mut Canvas, f: &Fonts, g: &crate::stats::Gpu, t: &Tile, a: Area, hist: &[f32]) {
    let (pad, inner, u) = (a.pad(), a.inner(), a.u);
    let line = u * 0.14;
    draw_title(c, f, a, t.title());
    if t.shows("time") {
        let px = u * 0.19;
        let clock = chrono::Local::now().format("%H:%M").to_string();
        let (cw, _) = gfx::text_size(&f.bold, px, &clock);
        c.text(&f.bold, px, a.x + a.w - pad - cw, a.y + pad / 2.0, solid(a.sk.fg), &clock);
    }
    let mut cy = a.y + pad / 2.0 + u * 0.23;

    let cols = triplet(t, a.sk, g.load, g.power_w, g.temp);
    if !cols.is_empty() {
        draw_triplet(c, f, &cols, a, cy);
        cy += u * 0.39;
    }

    let rows: Vec<(&str, f32, f32)> = [
        ("dedicated", "Dedicated", g.dedicated_used_gib, g.dedicated_total_gib),
        ("shared", "Shared", g.shared_used_gib, g.shared_total_gib),
        (
            "total",
            "GPU memory",
            g.dedicated_used_gib + g.shared_used_gib,
            g.dedicated_total_gib + g.shared_total_gib,
        ),
    ]
    .into_iter()
    .filter(|r| t.shows(r.0))
    .map(|r| (r.1, r.2, r.3))
    .collect();
    let bar_h = (line * 0.38).max(4.0).round();
    let row_h = line * 1.25 + bar_h + line * 0.45;
    let rows_h = row_h * rows.len() as f32;

    if t.shows("graph") {
        // The graph takes whatever the memory rows leave free.
        let gh = (a.y + a.h - pad - rows_h - cy - line * 0.6).max(0.0);
        graph(c, hist, 100.0, a.sk.tint(t.color()), a.x + pad, cy, inner, gh, a.classic);
        cy += gh + line * 0.6;
    } else {
        cy = cy.max(a.y + a.h - pad - rows_h);
    }

    for (label, used, total) in rows {
        if cy + row_h > a.y + a.h + 0.5 {
            break;
        }
        c.text(&f.regular, line, a.x + pad, cy, solid(a.sk.dim), label);
        let val = fmt_gb(used, total);
        let (vw, _) = gfx::text_size(&f.regular, line, &val);
        c.text(&f.regular, line, a.x + a.w - pad - vw, cy, solid(a.sk.fg), &val);
        let frac = if total > 0.0 { used / total } else { 0.0 };
        pill(c, a.x + pad, cy + line * 1.25, inner, bar_h, frac, a.sk.tint(t.color()), a.classic, a.sk.track);
        cy += row_h;
    }
}

/// FPS colour: green at 60+, amber from 30, red below.
fn fps_color(sk: &Skin, fps: f32) -> Rgb<u8> {
    sk.heat(if fps >= 60.0 { 40.0 } else if fps >= 30.0 { 70.0 } else { 90.0 })
}

fn draw_fps(c: &mut Canvas, f: &Fonts, s: &Stats, t: &Tile, a: Area) {
    let (pad, inner, u) = (a.pad(), a.inner(), a.u);
    let Some(fps) = &s.fps else {
        let hint = if crate::fps::status().running { "start a game" } else { "turn on Game FPS (PresentMon)" };
        draw_title(c, f, a, t.title());
        let vs = fit_px(&f.bold, "—", u * 0.34, inner);
        c.text(&f.bold, vs, a.x + pad, a.y + pad / 2.0 + u * 0.21, solid(a.sk.dim), "—");
        let ds = u * 0.13;
        c.text(&f.regular, ds, a.x + pad, a.y + pad / 2.0 + u * 0.21 + vs * 1.1, solid(a.sk.dim), &truncate_to(&f.regular, ds, hint, inner));
        return;
    };
    // Title: the game's name (or the tile title).
    let title = if t.shows("app") && t.title.is_none() { fps.app.clone() } else { t.title().to_string() };
    draw_title(c, f, a, &title);
    let mut cy = a.y + pad / 2.0 + u * 0.23;

    let mut cols: Vec<(String, Rgb<u8>)> = Vec::new();
    if t.shows("fps") {
        cols.push((format!("{:.0} FPS", fps.fps), fps_color(a.sk, fps.fps)));
    }
    if t.shows("low") {
        cols.push((format!("1% {:.0}", fps.low1), fps_color(a.sk, fps.low1)));
    }
    if t.shows("frametime") {
        cols.push((format!("{:.1} ms", fps.frametime_ms), a.sk.fg));
    }
    if !cols.is_empty() {
        draw_triplet(c, f, &cols, a, cy);
        cy += u * 0.42;
    }

    if !t.shows("graph") || fps.frametimes.len() < 2 {
        return;
    }
    let (gx, gw) = (a.x + pad, inner);
    let gb = a.y + a.h - pad * 0.7;
    let gh = gb - cy;
    if gh < 8.0 {
        return;
    }
    // Scale to the slowest frame, at least 33 ms so 60/30 FPS lines fit.
    let max = fps.frametimes.iter().copied().fold(33.4f32, f32::max) * 1.1;
    let y_of = |ms: f32| gb - (ms / max).clamp(0.0, 1.0) * gh;
    let lc = |alpha| rgba(a.sk.dim, alpha);
    if let Some(fl) = Some(&f.regular) {
        let ls = (u * 0.09).max(9.0);
        for (ms, label) in [(1000.0 / 60.0, "60"), (1000.0 / 30.0, "30")] {
            let y = y_of(ms);
            c.line(&[(gx, y), (gx + gw, y)], 1.0, lc(70));
            c.text(fl, ls, gx + gw - gfx::text_size(fl, ls, label).0, y - ls * 1.05, lc(160), label);
        }
    }
    let n = fps.frametimes.len();
    let step = gw / (n - 1) as f32;
    let pts: Vec<(f32, f32)> = fps.frametimes.iter().enumerate().map(|(i, &ms)| (gx + step * i as f32, y_of(ms))).collect();
    let col = a.sk.tint(t.color());
    c.fill_under(&pts, gb, &Fill::Linear { from: (0.0, cy), to: (0.0, gb), stops: vec![(0.0, rgba(col, 90)), (1.0, rgba(col, 6))] });
    c.line(&pts, (u * 0.012).clamp(1.2, 2.2), solid(col));
}

fn draw_clock(c: &mut Canvas, f: &Fonts, t: &Tile, a: Area) {
    let (pad, inner, u) = (a.pad(), a.inner(), a.u);
    let now = chrono::Local::now();
    let time_fmt = if t.shows("seconds") { "%H:%M:%S" } else { "%H:%M" };
    let time = now.format(time_fmt).to_string();
    let date = now.format("%a %d.%m.%Y").to_string();
    let show_time = t.shows("time");
    let show_date = t.shows("date");

    // Time as large as the tile allows; date underneath.
    let avail_h = a.h - pad * 2.0;
    let time_max = if show_date { avail_h * 0.62 } else { avail_h * 0.9 };
    let ts = fit_px(&f.bold, &time, time_max, inner);
    let ds = fit_px(&f.regular, &date, (u * 0.2).max(ts * 0.3), inner);
    let total = if show_time { ts } else { 0.0 } + if show_date { ds * 1.1 } else { 0.0 };
    let mut y = a.y + (a.h - total) / 2.0;
    if show_time {
        let (tw, _) = gfx::text_size(&f.bold, ts, &time);
        c.text(&f.bold, ts, a.x + (a.w - tw) / 2.0, y, solid(a.sk.fg), &time);
        y += ts;
    }
    if show_date {
        let (dw, _) = gfx::text_size(&f.regular, ds, &date);
        c.text(&f.regular, ds, a.x + (a.w - dw) / 2.0, y + ds * 0.1, solid(a.sk.dim), &date);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Element, ElementKind};

    #[test]
    fn page_motion() {
        let mut page = Page::default();
        assert_eq!(motion(&page), Motion::Static);
        page.tiles.push(Tile::new(Kind::Gpu, 0, 0, 1, 1));
        assert_eq!(motion(&page), Motion::PerMinute);
        let mut clock = Element::new(ElementKind::Clock, 0.0, 0.0);
        clock.text = "%H:%M:%S".into();
        page.elements.push(clock);
        assert_eq!(motion(&page), Motion::PerSecond);
        page.elements.push(Element::new(ElementKind::Dial, 0.0, 0.0));
        assert_eq!(motion(&page), Motion::EveryFrame);
    }
}
