//! Renders a configured page: a grid of tiles, each tile one widget kind
//! (CPU, GPU, memory, disks, network, frequency, clock, hostname, any LHM
//! sensor). Styled after Task Manager's Performance tab.

use crate::config::{Kind, Page, Tile};
use crate::render::{self, Fit};
use crate::stats::Stats;
use ab_glyph::{FontArc, PxScale};
use anyhow::{Context, Result};
use image::{Rgb, RgbImage};
use imageproc::drawing::{draw_filled_rect_mut, draw_text_mut, text_size};
use imageproc::rect::Rect;
use std::collections::{HashMap, VecDeque};
use std::path::Path;

const FG: Rgb<u8> = Rgb([236, 238, 244]);
const DIM: Rgb<u8> = Rgb([150, 156, 170]);
const TRACK: Rgb<u8> = Rgb([48, 52, 62]);
const CARD: Rgb<u8> = Rgb([28, 30, 36]);
const BG: Rgb<u8> = Rgb([14, 15, 19]);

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
    background: Option<(String, u32, u32, Option<RgbImage>)>,
    /// When set, rendering does not add samples to the graph history
    /// (re-drawing the same reading, e.g. while a layout is edited).
    pub hold: bool,
}

/// Pixel rectangle of a tile plus the font reference size.
#[derive(Clone, Copy)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    /// Reference size for fonts: one grid cell's height (capped by width),
    /// so a tile spanning several cells keeps the same text size.
    u: f32,
    translucent: bool,
}

impl Area {
    fn pad(&self) -> i32 {
        (self.u * 0.07) as i32
    }
    fn inner(&self) -> i32 {
        self.w - 2 * self.pad()
    }
}

impl Renderer {
    /// Clear graph history (e.g. after the layout changed).
    pub fn reset(&mut self) {
        self.history.clear();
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

    fn background(&mut self, path: &str, w: u32, h: u32) -> Option<RgbImage> {
        if path.is_empty() {
            return None;
        }
        let stale = !matches!(&self.background, Some((p, bw, bh, _)) if p == path && *bw == w && *bh == h);
        if stale {
            let img = image::open(path).ok().map(|i| render::fit(&i, w, h, Fit::Cover));
            if img.is_none() {
                eprintln!("warning: cannot open background image {path}");
            }
            self.background = Some((path.to_string(), w, h, img));
        }
        self.background.as_ref().and_then(|b| b.3.clone())
    }

    /// Draw `page` on a `w` x `h` canvas. `key` keeps graph histories of
    /// different pages apart.
    pub fn render(&mut self, page: &Page, key: usize, w: u32, h: u32, fonts: &Fonts, s: &Stats) -> RgbImage {
        let bg = self.background(&page.background, w, h);
        let translucent = bg.is_some();
        let mut canvas = bg.unwrap_or_else(|| RgbImage::from_pixel(w, h, BG));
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
            let (tc, tr) = (t.col as i32, t.row as i32);
            let (tw, th) = (t.w.max(1) as i32, t.h.max(1) as i32);
            let area = Area {
                x: gap + tc * (cell_w + gap),
                y: gap + tr * (cell_h + gap),
                w: tw * cell_w + (tw - 1) * gap,
                h: th * cell_h + (th - 1) * gap,
                u,
                translucent,
            };
            let hkey = format!("{key}:{i}:{}", t.kind.id());
            self.draw_tile(&mut canvas, fonts, s, t, area, &hkey);
        }
        canvas
    }

    fn draw_tile(&mut self, c: &mut RgbImage, f: &Fonts, s: &Stats, t: &Tile, a: Area, key: &str) {
        card(c, a, t.color());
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
                None => draw_value(c, f, t, a, t.title(), "n/a", FG, "no GPU found", None),
            },
            Kind::Memory => {
                let pct = if s.mem_total_gib > 0.0 { s.mem_used_gib / s.mem_total_gib * 100.0 } else { 0.0 };
                let hist = self.push(key, pct);
                let value = if t.shows("percent") { format!("{pct:.0}%") } else { String::new() };
                let detail = if t.shows("used") { fmt_gb(s.mem_used_gib, s.mem_total_gib) } else { String::new() };
                let graph = t.shows("graph").then_some((hist.as_slice(), 100.0));
                draw_value(c, f, t, a, t.title(), &value, FG, &detail, graph)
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
                        draw_value(c, f, t, a, &title, &value, FG, &detail, graph)
                    }
                    None => draw_value(c, f, t, a, t.title(), "—", DIM, "not connected", None),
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
            Kind::Hostname => {
                let detail = if t.shows("uptime") { format!("up {}", fmt_uptime(s.uptime_secs)) } else { String::new() };
                draw_value(c, f, t, a, t.title(), &s.hostname, FG, &detail, None)
            }
            Kind::Sensor => match s.sensor(&t.sensor) {
                Some(x) => {
                    let hist = self.push(key, x.value);
                    let title = t.title.clone().unwrap_or_else(|| x.name.clone());
                    let digits = if x.value.abs() >= 100.0 || x.unit == "RPM" { 0 } else { 1 };
                    let value = format!("{:.*} {}", digits, x.value, x.unit);
                    let color = if x.unit.contains('C') && x.unit.contains('°') { heat(x.value) } else { FG };
                    let max = t.max.unwrap_or(if x.unit == "%" {
                        100.0
                    } else {
                        hist.iter().copied().fold(0.0, f32::max) * 1.15
                    });
                    let graph = t.shows("graph").then_some((hist.as_slice(), max));
                    draw_value(c, f, t, a, &title, &value, color, &x.hardware, graph)
                }
                None => {
                    let why = if t.sensor.is_empty() {
                        "no sensor chosen"
                    } else if s.lhm {
                        "sensor not found"
                    } else {
                        "LibreHardwareMonitor not running"
                    };
                    draw_value(c, f, t, a, t.title(), "—", DIM, why, None)
                }
            },
        }
    }
}

// ---- formatting -----------------------------------------------------------

/// Temperature colour: green, amber, red.
fn heat(t: f32) -> Rgb<u8> {
    if t < 60.0 {
        Rgb([96, 214, 140])
    } else if t < 80.0 {
        Rgb([255, 190, 70])
    } else {
        Rgb([255, 90, 90])
    }
}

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

fn card(c: &mut RgbImage, a: Area, accent: Rgb<u8>) {
    if a.translucent {
        for yy in a.y.max(0)..(a.y + a.h).min(c.height() as i32) {
            for xx in a.x.max(0)..(a.x + a.w).min(c.width() as i32) {
                let p = c.get_pixel_mut(xx as u32, yy as u32);
                for ch in p.0.iter_mut() {
                    *ch /= 3;
                }
            }
        }
    } else {
        draw_filled_rect_mut(c, Rect::at(a.x, a.y).of_size(a.w as u32, a.h as u32), CARD);
    }
    // Colour stripe like Task Manager's graph thumbnail.
    draw_filled_rect_mut(c, Rect::at(a.x, a.y).of_size(4, a.h as u32), accent);
}

fn blend(a: Rgb<u8>, b: Rgb<u8>, k: f32) -> Rgb<u8> {
    Rgb(std::array::from_fn(|i| (a.0[i] as f32 * (1.0 - k) + b.0[i] as f32 * k) as u8))
}

/// Filled area graph, newest sample on the right.
#[allow(clippy::too_many_arguments)]
fn graph(c: &mut RgbImage, hist: &[f32], max: f32, color: Rgb<u8>, x: i32, y: i32, w: i32, h: i32) {
    if w <= 2 || h <= 2 || hist.is_empty() {
        return;
    }
    let fill = blend(CARD, color, 0.35);
    let step = w as f32 / (HISTORY - 1) as f32;
    let start = HISTORY - hist.len();
    let max = max.max(1e-6);
    for px in 0..w {
        let pos = px as f32 / step;
        let i0 = pos.floor() as usize;
        if i0 < start {
            continue;
        }
        let a = hist[(i0 - start).min(hist.len() - 1)];
        let b = hist[(i0 + 1 - start).min(hist.len() - 1)];
        let v = a + (b - a) * (pos - i0 as f32);
        let bar = ((v / max).clamp(0.0, 1.0) * h as f32).round() as i32;
        let top = y + h - bar;
        for py in top..y + h {
            if py >= 0 && (py as u32) < c.height() && x + px >= 0 && ((x + px) as u32) < c.width() {
                let col = if py <= top + 1 { color } else { fill };
                c.put_pixel((x + px) as u32, py as u32, col);
            }
        }
    }
}

/// Largest scale <= `max` at which `text` fits in `width`.
fn fit_scale(f: &FontArc, text: &str, max: f32, width: i32) -> PxScale {
    let mut s = max;
    while s > 8.0 && text_size(PxScale::from(s), f, text).0 as i32 > width {
        s *= 0.93;
    }
    PxScale::from(s)
}

fn truncate_to(f: &FontArc, scale: PxScale, text: &str, width: i32) -> String {
    if text_size(scale, f, text).0 as i32 <= width {
        return text.to_string();
    }
    let mut t: String = text.to_string();
    while !t.is_empty() && text_size(scale, f, &format!("{t}…")).0 as i32 > width {
        t.pop();
    }
    format!("{}…", t.trim_end())
}

fn draw_title(c: &mut RgbImage, f: &Fonts, a: Area, title: &str) {
    let s = fit_scale(&f.regular, title, a.u * 0.19, a.inner());
    draw_text_mut(c, DIM, a.x + a.pad(), a.y + a.pad() / 2, s, &f.regular, title);
}

/// Title, one big value, a detail line and an optional history graph.
#[allow(clippy::too_many_arguments)]
fn draw_value(
    c: &mut RgbImage,
    f: &Fonts,
    t: &Tile,
    a: Area,
    title: &str,
    value: &str,
    value_color: Rgb<u8>,
    detail: &str,
    graph_data: Option<(&[f32], f32)>,
) {
    let (pad, inner, u) = (a.pad(), a.inner(), a.u);
    if let Some((hist, max)) = graph_data {
        let gh = (a.h as f32 * 0.30) as i32;
        graph(c, hist, max, t.color(), a.x + 4, a.y + a.h - gh, a.w - 4, gh);
    }
    draw_title(c, f, a, title);
    let vy = a.y + pad / 2 + (u * 0.21) as i32;
    let mut dy = vy;
    if !value.is_empty() {
        let vs = fit_scale(&f.bold, value, u * 0.34, inner);
        draw_text_mut(c, value_color, a.x + pad, vy, vs, &f.bold, value);
        dy = vy + (vs.y * 1.05) as i32;
    }
    if !detail.is_empty() {
        let ds = PxScale::from(u * 0.15);
        let txt = truncate_to(&f.regular, ds, detail, inner);
        draw_text_mut(c, FG, a.x + pad, dy, ds, &f.regular, &txt);
    }
}

/// Labelled rows: label left, value right (large), bar underneath.
fn draw_bars(c: &mut RgbImage, f: &Fonts, t: &Tile, a: Area, bars: &[(String, f32, String)]) {
    let (pad, inner) = (a.pad(), a.inner());
    draw_title(c, f, a, t.title());
    if bars.is_empty() {
        return;
    }
    let top = a.y + pad / 2 + (a.u * 0.25) as i32;
    let slot = (a.y + a.h - pad / 2 - top) / bars.len() as i32;
    let value_s = PxScale::from((slot as f32 * 0.6).min(a.u * 0.3));
    let label_s = PxScale::from(value_s.y * 0.78);
    let bar_h = ((slot as f32 * 0.12).max(4.0)) as u32;
    for (i, (label, v, txt)) in bars.iter().enumerate() {
        let sy = top + i as i32 * slot;
        let ly = sy + ((value_s.y - label_s.y) * 0.8) as i32;
        draw_text_mut(c, FG, a.x + pad, ly, label_s, &f.regular, label);
        let (pw, _) = text_size(value_s, &f.bold, txt);
        draw_text_mut(c, FG, a.x + a.w - pad - pw as i32, sy, value_s, &f.bold, txt);
        let by = sy + (value_s.y * 1.1) as i32;
        draw_filled_rect_mut(c, Rect::at(a.x + pad, by).of_size(inner as u32, bar_h), TRACK);
        let fill = (v.clamp(0.0, 1.0) * inner as f32) as u32;
        if fill > 0 {
            draw_filled_rect_mut(c, Rect::at(a.x + pad, by).of_size(fill, bar_h), t.color());
        }
    }
}

/// Big values spread across the tile: first left, last right, middle centred.
fn draw_triplet(c: &mut RgbImage, f: &Fonts, cols: &[(String, Rgb<u8>)], a: Area, y: i32) {
    if cols.is_empty() {
        return;
    }
    let (pad, inner) = (a.pad(), a.inner());
    let slot = inner / cols.len() as i32;
    let mut big = a.u * 0.34;
    for (txt, _) in cols {
        big = big.min(fit_scale(&f.bold, txt, big, slot - pad / 2).y);
    }
    let big = PxScale::from(big);
    let last = cols.len() - 1;
    for (i, (txt, color)) in cols.iter().enumerate() {
        let (tw, _) = text_size(big, &f.bold, txt);
        let tx = match i {
            0 => a.x + pad,
            i if i == last => a.x + a.w - pad - tw as i32,
            _ => a.x + pad + slot * i as i32 + (slot - tw as i32) / 2,
        };
        draw_text_mut(c, *color, tx, y, big, &f.bold, txt);
    }
}

/// "12%", "85 W", "74°C" - whichever are enabled and known.
fn triplet(t: &Tile, load: f32, power: Option<f32>, temp: Option<f32>) -> Vec<(String, Rgb<u8>)> {
    let mut cols = Vec::new();
    if t.shows("load") {
        cols.push((format!("{load:.0}%"), FG));
    }
    if let (true, Some(p)) = (t.shows("power"), power) {
        cols.push((format!("{p:.0} W"), FG));
    }
    if let (true, Some(v)) = (t.shows("temp"), temp) {
        cols.push((format!("{v:.0}°C"), heat(v)));
    }
    cols
}

// ---- widgets ----------------------------------------------------------------

fn draw_cpu(c: &mut RgbImage, f: &Fonts, s: &Stats, t: &Tile, a: Area, hist: &[f32]) {
    let (pad, inner, u) = (a.pad(), a.inner(), a.u);
    let line = u * 0.14;
    draw_title(c, f, a, t.title());
    let mut cy = a.y + pad / 2 + (u * 0.23) as i32;

    let cols = triplet(t, s.cpu_load, s.cpu_power_w, s.cpu_temp);
    if !cols.is_empty() {
        draw_triplet(c, f, &cols, a, cy);
        cy += (u * 0.39) as i32;
    }
    let mut detail = Vec::new();
    if let (true, Some(g)) = (t.shows("clock"), s.cpu_ghz) {
        detail.push(format!("{g:.2} GHz"));
    }
    if t.shows("threads") {
        detail.push(format!("{} active threads", s.cpu_threads.len()));
    }
    if !detail.is_empty() {
        let ds = PxScale::from(line);
        let txt = truncate_to(&f.regular, ds, &detail.join("   "), inner);
        draw_text_mut(c, FG, a.x + pad, cy, ds, &f.regular, &txt);
        cy += (line * 1.5) as i32;
    }

    let bottom = a.y + a.h - pad;
    let bars = t.shows("thread_bars") && !s.cpu_threads.is_empty();
    if t.shows("graph") {
        // Share the rest with the thread bars, or take it all.
        let gh = if bars { (a.h as f32 * 0.16) as i32 } else { bottom - cy };
        graph(c, hist, 100.0, t.color(), a.x + pad, cy, inner, gh.min(bottom - cy));
        cy += gh + pad;
    }
    if !bars || bottom - cy < 8 {
        return;
    }

    // One vertical bar per active logical processor.
    let n = s.cpu_threads.len() as i32;
    let rows = if inner / n < 7 && n > 1 { 2 } else { 1 };
    let per_row = (n + rows - 1) / rows;
    let gap = if inner / per_row >= 8 { 2 } else { 1 };
    let bar_w = ((inner - gap * (per_row - 1)) / per_row).max(1);
    let used_w = bar_w * per_row + gap * (per_row - 1);
    let bx0 = a.x + pad + (inner - used_w) / 2;
    let row_gap = pad / 2;
    let row_h = (bottom - cy - row_gap * (rows - 1)) / rows;
    for (i, &v) in s.cpu_threads.iter().enumerate() {
        let i = i as i32;
        let (r, k) = (i / per_row, i % per_row);
        let bx = bx0 + k * (bar_w + gap);
        let by = cy + r * (row_h + row_gap);
        draw_filled_rect_mut(c, Rect::at(bx, by).of_size(bar_w as u32, row_h as u32), TRACK);
        let fill = ((v / 100.0).clamp(0.0, 1.0) * row_h as f32).round() as i32;
        if fill > 0 {
            let color = if v >= 90.0 {
                Rgb([255, 110, 80])
            } else if v >= 60.0 {
                Rgb([255, 190, 70])
            } else {
                t.color()
            };
            draw_filled_rect_mut(c, Rect::at(bx, by + row_h - fill).of_size(bar_w as u32, fill as u32), color);
        }
    }
}

fn draw_gpu(c: &mut RgbImage, f: &Fonts, g: &crate::stats::Gpu, t: &Tile, a: Area, hist: &[f32]) {
    let (pad, inner, u) = (a.pad(), a.inner(), a.u);
    let line = u * 0.14;
    draw_title(c, f, a, t.title());
    if t.shows("time") {
        let title_s = PxScale::from(u * 0.19);
        let clock = chrono::Local::now().format("%H:%M").to_string();
        let (cw, _) = text_size(title_s, &f.bold, &clock);
        draw_text_mut(c, FG, a.x + a.w - pad - cw as i32, a.y + pad / 2, title_s, &f.bold, &clock);
    }
    let mut cy = a.y + pad / 2 + (u * 0.23) as i32;

    let cols = triplet(t, g.load, g.power_w, g.temp);
    if !cols.is_empty() {
        draw_triplet(c, f, &cols, a, cy);
        cy += (u * 0.39) as i32;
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
    let name_s = PxScale::from(line);
    let bar_h = (line * 0.35).max(3.0) as u32;
    let row_h = (line * 1.25) as i32 + bar_h as i32 + (line * 0.45) as i32;
    let rows_h = row_h * rows.len() as i32;

    if t.shows("graph") {
        // The graph takes whatever the memory rows leave free.
        let gh = (a.y + a.h - pad - rows_h - cy - (line * 0.6) as i32).max(0);
        graph(c, hist, 100.0, t.color(), a.x + pad, cy, inner, gh);
        cy += gh + (line * 0.6) as i32;
    } else {
        cy = cy.max(a.y + a.h - pad - rows_h);
    }

    for (label, used, total) in rows {
        if cy + row_h > a.y + a.h {
            break;
        }
        draw_text_mut(c, DIM, a.x + pad, cy, name_s, &f.regular, label);
        let val = fmt_gb(used, total);
        let (vw, _) = text_size(name_s, &f.regular, &val);
        draw_text_mut(c, FG, a.x + a.w - pad - vw as i32, cy, name_s, &f.regular, &val);
        let by = cy + (line * 1.25) as i32;
        draw_filled_rect_mut(c, Rect::at(a.x + pad, by).of_size(inner as u32, bar_h), TRACK);
        if total > 0.0 {
            let fill = ((used / total).clamp(0.0, 1.0) * inner as f32) as u32;
            if fill > 0 {
                draw_filled_rect_mut(c, Rect::at(a.x + pad, by).of_size(fill, bar_h), t.color());
            }
        }
        cy += row_h;
    }
}

fn draw_clock(c: &mut RgbImage, f: &Fonts, t: &Tile, a: Area) {
    let (pad, inner, u) = (a.pad(), a.inner(), a.u);
    let now = chrono::Local::now();
    let time_fmt = if t.shows("seconds") { "%H:%M:%S" } else { "%H:%M" };
    let time = now.format(time_fmt).to_string();
    let date = now.format("%a %d.%m.%Y").to_string();
    let show_time = t.shows("time");
    let show_date = t.shows("date");

    // Time as large as the tile allows; date underneath.
    let avail_h = a.h - pad * 2;
    let time_max = if show_date { avail_h as f32 * 0.62 } else { avail_h as f32 * 0.9 };
    let ts = fit_scale(&f.bold, &time, time_max, inner);
    let ds = fit_scale(&f.regular, &date, (u * 0.2).max(ts.y * 0.3), inner);
    let total = if show_time { ts.y } else { 0.0 } + if show_date { ds.y * 1.1 } else { 0.0 };
    let mut y = a.y + (a.h - total as i32) / 2;
    if show_time {
        let (tw, _) = text_size(ts, &f.bold, &time);
        draw_text_mut(c, FG, a.x + (a.w - tw as i32) / 2, y, ts, &f.bold, &time);
        y += ts.y as i32;
    }
    if show_date {
        let (dw, _) = text_size(ds, &f.regular, &date);
        draw_text_mut(c, DIM, a.x + (a.w - dw as i32) / 2, y + (ds.y * 0.1) as i32, ds, &f.regular, &date);
    }
}
