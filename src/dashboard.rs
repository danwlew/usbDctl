//! Live stats screen laid out like Task Manager's Performance tab:
//! small tiles (CPU, Memory, Disks, Network, NPU) with history graphs, plus a
//! tall GPU tile with utilisation, temperature and GPU memory.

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

const C_CPU: Rgb<u8> = Rgb([58, 160, 224]);
const C_MEM: Rgb<u8> = Rgb([168, 104, 232]);
const C_DISK: Rgb<u8> = Rgb([125, 192, 42]);
const C_NET: Rgb<u8> = Rgb([232, 120, 64]);
const C_GPU: Rgb<u8> = Rgb([214, 84, 196]);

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

/// Keeps graph history between frames.
#[derive(Default)]
pub struct Dashboard {
    history: HashMap<String, VecDeque<f32>>,
    /// Highest CPU clock seen, used as the frequency bar's full scale.
    cpu_max_ghz: f32,
}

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

struct Tile {
    key: String,
    title: String,
    value: String,
    value_color: Rgb<u8>,
    detail: String,
    color: Rgb<u8>,
    sample: f32,
    /// None = 0..100 %, Some = auto-scale (network).
    autoscale: bool,
    /// Labelled horizontal bars drawn instead of value + graph:
    /// (label, fill 0..1, value text).
    bars: Vec<(String, f32, String)>,
}

fn small_tiles(s: &Stats, cpu_max_ghz: f32) -> Vec<Tile> {
    let mut v = Vec::new();
    let mem_pct = if s.mem_total_gib > 0.0 { s.mem_used_gib / s.mem_total_gib * 100.0 } else { 0.0 };
    v.push(Tile {
        key: "mem".into(),
        title: "Memory".into(),
        value: format!("{mem_pct:.0}%"),
        value_color: FG,
        detail: fmt_gb(s.mem_used_gib, s.mem_total_gib),
        color: C_MEM,
        sample: mem_pct,
        autoscale: false,
        bars: Vec::new(),
    });

    if !s.disks.is_empty() {
        v.push(Tile {
            key: "disks".into(),
            title: "Disks".into(),
            value: String::new(),
            value_color: FG,
            detail: String::new(),
            color: C_DISK,
            sample: 0.0,
            autoscale: false,
            bars: s
                .disks
                .iter()
                .map(|d| (format!("Disk {} ({})", d.index, d.letters), d.active / 100.0, format!("{:.0}%", d.active)))
                .collect(),
        });
    }

    for (i, n) in s.nets.iter().enumerate() {
        v.push(Tile {
            key: format!("net{i}"),
            title: n.label.clone(),
            value: format!("R: {}", fmt_bps(n.recv_bps)),
            value_color: FG,
            detail: format!("S: {}", fmt_bps(n.send_bps)),
            color: C_NET,
            sample: n.recv_bps.max(n.send_bps) as f32,
            autoscale: true,
            bars: Vec::new(),
        });
    }

    let mut freq = Vec::new();
    if let Some(g) = s.cpu_ghz {
        freq.push(("CPU".to_string(), g / cpu_max_ghz.max(g).max(0.1), format!("{g:.2} GHz")));
    }
    if let Some(gpu) = &s.gpu {
        if let Some(c) = gpu.clock_mhz {
            let max = gpu.clock_max_mhz.unwrap_or(c).max(c).max(1.0);
            freq.push(("GPU".to_string(), c / max, format!("{:.2} GHz", c / 1000.0)));
        }
    }
    if !freq.is_empty() {
        v.push(Tile {
            key: "freq".into(),
            title: "Frequency".into(),
            value: String::new(),
            value_color: FG,
            detail: String::new(),
            color: Rgb([240, 200, 80]),
            sample: 0.0,
            autoscale: false,
            bars: freq,
        });
    }
    v
}

impl Dashboard {
    fn push(&mut self, key: &str, v: f32) -> Vec<f32> {
        let h = self.history.entry(key.to_string()).or_default();
        h.push_back(v);
        while h.len() > HISTORY {
            h.pop_front();
        }
        h.iter().copied().collect()
    }

    /// Draw onto `canvas` (which may already hold a background image).
    pub fn draw(&mut self, canvas: &mut RgbImage, fonts: &Fonts, s: &Stats, has_background: bool) {
        let (w, h) = canvas.dimensions();
        if !has_background {
            for p in canvas.pixels_mut() {
                *p = BG;
            }
        }
        if let Some(g) = s.cpu_ghz {
            self.cpu_max_ghz = self.cpu_max_ghz.max(g);
        }
        let tiles = small_tiles(s, self.cpu_max_ghz);
        let has_gpu = s.gpu.is_some();
        let n = tiles.len() as u32;
        let landscape = w >= h;

        // Grid: a tall CPU tile first, small tiles in 2 rows (landscape) /
        // 2 columns (portrait), and a tall GPU tile last.
        let (cols, rows) = if landscape {
            (1 + n.div_ceil(2) + has_gpu as u32, 2)
        } else {
            (2, 2 + n.div_ceil(2) + 2 * has_gpu as u32)
        };
        let gap = (w.min(h) / 60).max(4) as i32;
        let cell_w = (w as i32 - gap * (cols as i32 + 1)) / cols as i32;
        let cell_h = (h as i32 - gap * (rows as i32 + 1)) / rows as i32;
        let cell = |c: i32, r: i32, cs: i32, rs: i32| {
            (
                gap + c * (cell_w + gap),
                gap + r * (cell_h + gap),
                cs * cell_w + (cs - 1) * gap,
                rs * cell_h + (rs - 1) * gap,
            )
        };

        let (x, y, tw, th) = if landscape { cell(0, 0, 1, 2) } else { cell(0, 0, 2, 2) };
        let hist = self.push("cpu", s.cpu_load);
        draw_cpu(canvas, fonts, s, &hist, x, y, tw, th, has_background);

        for (i, t) in tiles.iter().enumerate() {
            let i = i as i32;
            let (c, r) = if landscape { (1 + i / 2, i % 2) } else { (i % 2, 2 + i / 2) };
            let last_alone = n % 2 == 1 && i == n as i32 - 1;
            let (x, y, tw, th) = match (last_alone, landscape) {
                (true, true) => cell(c, 0, 1, 2),
                (true, false) => cell(0, r, 2, 1),
                _ => cell(c, r, 1, 1),
            };
            let hist = self.push(&t.key, t.sample);
            draw_small(canvas, fonts, t, &hist, x, y, tw, th, cell_h as f32, has_background);
        }

        if let Some(g) = &s.gpu {
            let (x, y, tw, th) = if landscape {
                cell(cols as i32 - 1, 0, 1, 2)
            } else {
                cell(0, rows as i32 - 2, 2, 2)
            };
            let hist = self.push("gpu", g.load);
            draw_gpu(canvas, fonts, g, &hist, x, y, tw, th, has_background);
        }
    }
}

fn card(c: &mut RgbImage, x: i32, y: i32, w: i32, h: i32, translucent: bool) {
    if translucent {
        for yy in y.max(0)..(y + h).min(c.height() as i32) {
            for xx in x.max(0)..(x + w).min(c.width() as i32) {
                let p = c.get_pixel_mut(xx as u32, yy as u32);
                for ch in p.0.iter_mut() {
                    *ch /= 3;
                }
            }
        }
    } else {
        draw_filled_rect_mut(c, Rect::at(x, y).of_size(w as u32, h as u32), CARD);
    }
}

fn blend(a: Rgb<u8>, b: Rgb<u8>, k: f32) -> Rgb<u8> {
    Rgb(std::array::from_fn(|i| (a.0[i] as f32 * (1.0 - k) + b.0[i] as f32 * k) as u8))
}

/// Filled area graph, newest sample on the right.
fn graph(c: &mut RgbImage, hist: &[f32], max: f32, color: Rgb<u8>, x: i32, y: i32, w: i32, h: i32) {
    if w <= 2 || h <= 2 {
        return;
    }
    let fill = blend(CARD, color, 0.35);
    let step = w as f32 / (HISTORY - 1) as f32;
    let start = HISTORY - hist.len();
    let max = max.max(1e-6);
    for px in 0..w {
        // Sample value at this column (linear interpolation).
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
            if py >= 0 && (py as u32) < c.height() && ((x + px) as u32) < c.width() {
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

#[allow(clippy::too_many_arguments)]
fn draw_small(c: &mut RgbImage, f: &Fonts, t: &Tile, hist: &[f32], x: i32, y: i32, w: i32, h: i32, unit: f32, tr: bool) {
    card(c, x, y, w, h, tr);
    // Font sizes follow a regular cell even when the tile spans two.
    let fh = (h as f32).min(w as f32 * 0.6).min(unit);
    let pad = (fh * 0.07) as i32;
    let inner = w - 2 * pad;

    if !t.bars.is_empty() {
        draw_bars(c, f, t, x, y, w, h, fh, pad);
        return;
    }

    // Graph in the lower part, text above it.
    let graph_h = (h as f32 * 0.30) as i32;
    let max = if t.autoscale { hist.iter().copied().fold(0.0, f32::max) * 1.15 } else { 100.0 };
    graph(c, hist, max, t.color, x, y + h - graph_h, w, graph_h);

    let title_s = fit_scale(&f.regular, &t.title, fh * 0.19, inner);
    draw_text_mut(c, DIM, x + pad, y + pad / 2, title_s, &f.regular, &t.title);
    // Colour stripe like Task Manager's graph thumbnail.
    draw_filled_rect_mut(c, Rect::at(x, y).of_size(4, h as u32), t.color);

    let value_s = fit_scale(&f.bold, &t.value, fh * 0.34, inner);
    let vy = y + pad / 2 + (fh * 0.21) as i32;
    draw_text_mut(c, t.value_color, x + pad, vy, value_s, &f.bold, &t.value);

    if !t.detail.is_empty() {
        let ds = PxScale::from(fh * 0.15);
        let txt = truncate_to(&f.regular, ds, &t.detail, inner);
        draw_text_mut(c, FG, x + pad, vy + (value_s.y * 1.05) as i32, ds, &f.regular, &txt);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_bars(c: &mut RgbImage, f: &Fonts, t: &Tile, x: i32, y: i32, w: i32, h: i32, fh: f32, pad: i32) {
    draw_filled_rect_mut(c, Rect::at(x, y).of_size(4, h as u32), t.color);
    let inner = w - 2 * pad;
    let title_s = fit_scale(&f.regular, &t.title, fh * 0.19, inner);
    draw_text_mut(c, DIM, x + pad, y + pad / 2, title_s, &f.regular, &t.title);

    let top = y + pad / 2 + (fh * 0.25) as i32;
    let n = t.bars.len() as i32;
    let slot = (y + h - pad / 2 - top) / n;
    // Value large and bold on the right, label a bit smaller on the left.
    let value_s = PxScale::from((slot as f32 * 0.6).min(fh * 0.3));
    let label_s = PxScale::from(value_s.y * 0.78);
    let bar_h = ((slot as f32 * 0.12).max(4.0)) as u32;
    for (i, (label, v, pct)) in t.bars.iter().enumerate() {
        let sy = top + i as i32 * slot;
        let ly = sy + ((value_s.y - label_s.y) * 0.8) as i32;
        draw_text_mut(c, FG, x + pad, ly, label_s, &f.regular, label);
        let (pw, _) = text_size(value_s, &f.bold, pct);
        draw_text_mut(c, FG, x + w - pad - pw as i32, sy, value_s, &f.bold, pct);
        let by = sy + (value_s.y * 1.1) as i32;
        draw_filled_rect_mut(c, Rect::at(x + pad, by).of_size(inner as u32, bar_h), TRACK);
        let fill = (v.clamp(0.0, 1.0) * inner as f32) as u32;
        if fill > 0 {
            draw_filled_rect_mut(c, Rect::at(x + pad, by).of_size(fill, bar_h), t.color);
        }
    }
}

/// "12%", "85 W", "74°C" - whichever are known.
fn triplet(load: f32, power: Option<f32>, temp: Option<f32>) -> Vec<(String, Rgb<u8>)> {
    let mut cols = vec![(format!("{load:.0}%"), FG)];
    if let Some(p) = power {
        cols.push((format!("{p:.0} W"), FG));
    }
    if let Some(t) = temp {
        cols.push((format!("{t:.0}°C"), heat(t)));
    }
    cols
}

/// Big values spread across the tile: first left, last right, middle centred.
#[allow(clippy::too_many_arguments)]
fn draw_triplet(c: &mut RgbImage, f: &Fonts, cols: &[(String, Rgb<u8>)], x: i32, y: i32, w: i32, pad: i32, max: f32) {
    let inner = w - 2 * pad;
    let slot = inner / cols.len() as i32;
    let mut big = max;
    for (txt, _) in cols {
        big = big.min(fit_scale(&f.bold, txt, big, slot - pad / 2).y);
    }
    let big = PxScale::from(big);
    let last = cols.len() - 1;
    for (i, (txt, color)) in cols.iter().enumerate() {
        let (tw, _) = text_size(big, &f.bold, txt);
        let tx = match i {
            0 => x + pad,
            i if i == last => x + w - pad - tw as i32,
            _ => x + pad + slot * i as i32 + (slot - tw as i32) / 2,
        };
        draw_text_mut(c, *color, tx, y, big, &f.bold, txt);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_cpu(c: &mut RgbImage, f: &Fonts, s: &Stats, hist: &[f32], x: i32, y: i32, w: i32, h: i32, tr: bool) {
    card(c, x, y, w, h, tr);
    draw_filled_rect_mut(c, Rect::at(x, y).of_size(4, h as u32), C_CPU);
    let u = (h as f32 / 2.0).min(w as f32 * 0.6);
    let pad = (u * 0.07) as i32;
    let inner = w - 2 * pad;
    let line = u * 0.14;

    // Header: "CPU" + clock speed / temperature / power on the right.
    let title_s = PxScale::from(u * 0.19);
    draw_text_mut(c, DIM, x + pad, y + pad / 2, title_s, &f.regular, "CPU");
    let mut cy = y + pad / 2 + (u * 0.23) as i32;

    let cols = triplet(s.cpu_load, s.cpu_power_w, s.cpu_temp);
    draw_triplet(c, f, &cols, x, cy, w, pad, u * 0.34);
    cy += (u * 0.39) as i32;
    let mut detail = Vec::new();
    if let Some(g) = s.cpu_ghz {
        detail.push(format!("{g:.2} GHz"));
    }
    detail.push(format!("{} active threads", s.cpu_threads.len()));
    let ds = PxScale::from(line);
    let txt = truncate_to(&f.regular, ds, &detail.join("   "), inner);
    draw_text_mut(c, FG, x + pad, cy, ds, &f.regular, &txt);
    cy += (line * 1.5) as i32;

    // Total-load history.
    let graph_h = (h as f32 * 0.16) as i32;
    graph(c, hist, 100.0, C_CPU, x + pad, cy, inner, graph_h);
    cy += graph_h + pad;

    // One vertical bar per logical processor.
    let n = s.cpu_threads.len() as i32;
    let bottom = y + h - pad;
    if n == 0 || bottom - cy < 8 {
        return;
    }
    // Two rows when bars would get thinner than ~6 px.
    let rows = if inner / n < 7 && n > 1 { 2 } else { 1 };
    let per_row = (n + rows - 1) / rows;
    let gap = if inner / per_row >= 8 { 2 } else { 1 };
    let bar_w = ((inner - gap * (per_row - 1)) / per_row).max(1);
    let used_w = bar_w * per_row + gap * (per_row - 1);
    let bx0 = x + pad + (inner - used_w) / 2;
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
            let color = if v >= 90.0 { Rgb([255, 110, 80]) } else if v >= 60.0 { Rgb([255, 190, 70]) } else { C_CPU };
            draw_filled_rect_mut(c, Rect::at(bx, by + row_h - fill).of_size(bar_w as u32, fill as u32), color);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_gpu(c: &mut RgbImage, f: &Fonts, g: &crate::stats::Gpu, hist: &[f32], x: i32, y: i32, w: i32, h: i32, tr: bool) {
    card(c, x, y, w, h, tr);
    draw_filled_rect_mut(c, Rect::at(x, y).of_size(4, h as u32), C_GPU);
    let u = (h as f32 / 2.0).min(w as f32 * 0.6); // reference unit ~ small tile height
    let pad = (u * 0.07) as i32;
    let inner = w - 2 * pad;
    let line = u * 0.14;

    // Header: "GPU 0" + clock.
    let title_s = PxScale::from(u * 0.19);
    draw_text_mut(c, DIM, x + pad, y + pad / 2, title_s, &f.regular, "GPU 0");
    let clock = chrono::Local::now().format("%H:%M").to_string();
    let (cw, _) = text_size(title_s, &f.bold, &clock);
    draw_text_mut(c, FG, x + w - pad - cw as i32, y + pad / 2, title_s, &f.bold, &clock);
    let mut cy = y + pad / 2 + (u * 0.23) as i32;
    let name_s = PxScale::from(line);

    let cols = triplet(g.load, g.power_w, g.temp);
    draw_triplet(c, f, &cols, x, cy, w, pad, u * 0.34);
    cy += (u * 0.39) as i32;

    // Utilisation graph.
    let graph_h = (h as f32 * 0.12) as i32;
    graph(c, hist, 100.0, C_GPU, x + pad, cy, inner, graph_h);
    cy += graph_h + (line * 0.6) as i32;

    // Memory rows: label + value + bar.
    let rows = [
        ("Dedicated", g.dedicated_used_gib, g.dedicated_total_gib),
        ("Shared", g.shared_used_gib, g.shared_total_gib),
        (
            "GPU memory",
            g.dedicated_used_gib + g.shared_used_gib,
            g.dedicated_total_gib + g.shared_total_gib,
        ),
    ];
    let bar_h = (line * 0.35).max(3.0) as u32;
    let row_h = (line * 1.25) as i32 + bar_h as i32 + (line * 0.45) as i32;
    for (label, used, total) in rows {
        if cy + row_h > y + h {
            break;
        }
        draw_text_mut(c, DIM, x + pad, cy, name_s, &f.regular, label);
        let val = fmt_gb(used, total);
        let (vw, _) = text_size(name_s, &f.regular, &val);
        draw_text_mut(c, FG, x + w - pad - vw as i32, cy, name_s, &f.regular, &val);
        let by = cy + (line * 1.25) as i32;
        draw_filled_rect_mut(c, Rect::at(x + pad, by).of_size(inner as u32, bar_h), TRACK);
        if total > 0.0 {
            let fill = ((used / total).clamp(0.0, 1.0) * inner as f32) as u32;
            if fill > 0 {
                draw_filled_rect_mut(c, Rect::at(x + pad, by).of_size(fill, bar_h), C_GPU);
            }
        }
        cy += row_h;
    }
}
