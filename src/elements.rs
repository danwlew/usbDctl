//! Free-placed elements: circular and bar gauges, history charts, analog and
//! digital clocks, text, rectangles (frosted glass) and pictures / GIFs.

use crate::config::{Align, Element, ElementKind};
use crate::gfx::{self, Canvas, Fill, Rgba, rgba};
use crate::metrics::{self, Reading};
use crate::stats::Stats;
use ab_glyph::FontArc;
use chrono::{DateTime, Local, Timelike};
use image::imageops::FilterType;
use image::{AnimationDecoder, Rgb, RgbaImage};
use std::collections::HashMap;


/// Gauges sweep 270°, starting at 7:30 (135° from 3 o'clock).
const GAUGE_START: f32 = 135.0;
const GAUGE_SWEEP: f32 = 270.0;

/// What one element needs to draw itself.
pub struct Ctx<'a> {
    pub stats: &'a Stats,
    pub now: DateTime<Local>,
    /// Recent values of this element's metric (oldest first).
    pub history: &'a [f32],
    pub skin: &'static crate::skin::Skin,
    /// Eased value to show instead of the raw reading (gauges, bars).
    pub value: Option<f32>,
}

fn font(e: &Element, bold: bool) -> Option<FontArc> {
    let family = if e.font.is_empty() { "Segoe UI" } else { e.font.as_str() };
    crate::fonts::book().get(family, bold, e.italic)
}

fn with_alpha(c: Rgb<u8>, e: &Element) -> Rgba {
    rgba(c, e.alpha())
}

/// Amber/red when the reading crosses a warning threshold.
fn threshold_color(e: &Element, r: &Reading, cx: &Ctx) -> Rgb<u8> {
    if !e.auto_color {
        return e.color();
    }
    let (warn, hot) = if r.unit.contains('C') { (60.0, 80.0) } else { (70.0, 90.0) };
    if r.value >= hot {
        cx.skin.heat(100.0)
    } else if r.value >= warn {
        cx.skin.heat(70.0)
    } else {
        e.color()
    }
}

/// Text colours readable on what is already drawn in the box: (main, dimmed).
fn text_colors(c: &Canvas, x: f32, y: f32, w: f32, h: f32) -> (Rgb<u8>, Rgb<u8>) {
    crate::skin::text_on(c.luma(x, y, w, h))
}

/// Fraction of the scale for `r` (min..max; max from the element, the
/// reading's natural scale, or the history).
fn fraction(e: &Element, r: &Reading, history: &[f32]) -> f32 {
    let max = e
        .max
        .or(r.max)
        .unwrap_or_else(|| history.iter().copied().fold(r.value, f32::max) * 1.1)
        .max(e.min + 1e-6);
    ((r.value - e.min) / (max - e.min)).clamp(0.0, 1.0)
}

/// Text drawn in a box: largest size that fits (or `size`), aligned, vertically centred.
#[allow(clippy::too_many_arguments)]
fn boxed_text(c: &mut Canvas, f: &FontArc, text: &str, x: f32, y: f32, w: f32, h: f32, size: f32, align: Align, color: Rgba) {
    if text.is_empty() || w <= 0.0 || h <= 0.0 {
        return;
    }
    let mut px = if size > 0.0 { size } else { h * 0.78 };
    if size <= 0.0 {
        while px > 6.0 && gfx::text_size(f, px, text).0 > w {
            px *= 0.94;
        }
    }
    let (tw, th) = gfx::text_size(f, px, text);
    let tx = match align {
        Align::Left => x,
        Align::Center => x + (w - tw) / 2.0,
        Align::Right => x + w - tw,
    };
    c.text(f, px, tx, y + (h - th) / 2.0, color, text);
}

fn value_text(r: Option<&Reading>) -> String {
    r.map(metrics::format).unwrap_or_else(|| "—".into())
}

/// Draw one element.
pub fn draw(c: &mut Canvas, e: &Element, cx: &Ctx, media: &mut Media) {
    let mut r = metrics::read(cx.stats, &e.metric);
    if let (Some(r), Some(v), ElementKind::Gauge | ElementKind::Bar) = (r.as_mut(), cx.value, e.kind) {
        r.value = v;
    }
    match e.kind {
        ElementKind::Gauge => gauge(c, e, r.as_ref(), cx),
        ElementKind::Bar => bar(c, e, r.as_ref(), cx),
        ElementKind::Chart => chart(c, e, r.as_ref(), cx),
        ElementKind::Dial => dial(c, e, cx),
        ElementKind::Clock => clock(c, e, cx),
        ElementKind::Text => text(c, e, r.as_ref()),
        ElementKind::Rect => rect(c, e),
        ElementKind::Image => image(c, e, cx, media),
    }
}

fn gauge(c: &mut Canvas, e: &Element, r: Option<&Reading>, cx: &Ctx) {
    let rad = e.w.min(e.h) / 2.0;
    let (cxp, cyp) = (e.x + e.w / 2.0, e.y + e.h / 2.0);
    let t = if e.thickness > 0.0 { e.thickness } else { (rad * 0.13).max(3.0) };
    let ar = rad - t / 2.0;
    let round = !cx.skin.square;
    let track = e.background().unwrap_or(cx.skin.track);
    c.stroke_arc(cxp, cyp, ar, GAUGE_START, GAUGE_SWEEP, t, round, &Fill::Solid(with_alpha(track, e)));

    if let Some(r) = r {
        let frac = fraction(e, r, cx.history);
        if frac > 0.001 {
            let fill = match e.color2() {
                // The gradient spans the whole scale, so colour shows the level.
                // It starts a cap-width early so a round cap never picks up
                // the colour from the far end of the gradient.
                Some(c2) => {
                    let cap = if round { (t / 2.0 / ar).to_degrees() } else { 0.0 };
                    let span = GAUGE_SWEEP + 2.0 * cap;
                    let at = |p: f32| (cap + p * GAUGE_SWEEP) / span;
                    Fill::Sweep {
                        center: (cxp, cyp),
                        start_deg: GAUGE_START - cap,
                        end_deg: GAUGE_START + GAUGE_SWEEP + cap,
                        stops: vec![
                            (0.0, with_alpha(e.color(), e)),
                            (at(0.0), with_alpha(e.color(), e)),
                            (at(1.0), with_alpha(c2, e)),
                            (1.0, with_alpha(c2, e)),
                        ],
                    }
                }
                None => Fill::Solid(with_alpha(threshold_color(e, r, cx), e)),
            };
            c.stroke_arc(cxp, cyp, ar, GAUGE_START, GAUGE_SWEEP * frac, t, round, &fill);
        }
    }

    // Value in the middle, label below it, in colours that read on the face.
    let inner = (ar - t / 2.0) * 2.0 * 0.82;
    let (fg, dim) = text_colors(c, cxp - inner / 2.0, cyp - inner / 2.0, inner, inner);
    if e.show_value {
        if let Some(f) = font(e, true) {
            let size = if e.size > 0.0 { e.size } else { rad * 0.42 };
            let vh = size * 1.1;
            boxed_text(c, &f, &value_text(r), cxp - inner / 2.0, cyp - vh * 0.62, inner, vh, size_fit(&f, &value_text(r), size, inner), Align::Center, rgba(fg, e.alpha()));
        }
    }
    if e.show_label && !e.text.is_empty() {
        if let Some(f) = font(e, false) {
            let size = rad * 0.17;
            boxed_text(c, &f, &e.text, cxp - inner / 2.0, cyp + rad * 0.3, inner, size * 1.3, size_fit(&f, &e.text, size, inner), Align::Center, with_alpha(dim, e));
        }
    }
}

/// `size` shrunk until `text` fits `width`.
fn size_fit(f: &FontArc, text: &str, size: f32, width: f32) -> f32 {
    let mut s = size;
    while s > 6.0 && gfx::text_size(f, s, text).0 > width {
        s *= 0.94;
    }
    s
}

fn bar(c: &mut Canvas, e: &Element, r: Option<&Reading>, cx: &Ctx) {
    // Text above the bar by default; "inside" draws it over the bar.
    let above = e.variant.is_empty() || e.variant == "above";
    let inside = e.variant == "inside";
    let has_text = (e.show_label && !e.text.is_empty()) || e.show_value;
    let text_h = if above && has_text { (e.h * 0.55).min(e.h - 4.0) } else { 0.0 };
    let bh = if e.thickness > 0.0 { e.thickness.min(e.h - text_h) } else { e.h - text_h };
    let by = e.y + e.h - bh;
    let radius = if cx.skin.square { 0.0 } else if e.radius < 0.0 { bh / 2.0 } else { e.radius };
    let track = e.background().unwrap_or(cx.skin.track);
    c.fill_round_rect(e.x, by, e.w, bh, radius, with_alpha(track, e));

    if let Some(r) = r {
        let frac = fraction(e, r, cx.history);
        if frac > 0.002 {
            let fw = (frac * e.w).max(if radius > 0.0 { radius * 2.0 } else { 0.0 }).min(e.w);
            let fill = match e.color2() {
                Some(c2) => Fill::Linear {
                    from: (e.x, 0.0),
                    to: (e.x + e.w, 0.0),
                    stops: vec![(0.0, with_alpha(e.color(), e)), (1.0, with_alpha(c2, e))],
                },
                None => Fill::Solid(with_alpha(threshold_color(e, r, cx), e)),
            };
            if let Some(p) = gfx::round_rect(e.x, by, fw, bh, radius) {
                c.fill_path(&p, &fill);
            }
        }
    }

    if !has_text || e.variant == "none" {
        return;
    }
    let (ty, th) = if inside { (by, bh) } else { (e.y, text_h) };
    let pad = if inside { bh * 0.35 } else { 0.0 };
    let (fgc, dimc) = text_colors(c, e.x, ty, e.w, th);
    let fg = rgba(fgc, e.alpha());
    let size = if e.size > 0.0 { e.size } else { th * 0.8 };
    if e.show_label && !e.text.is_empty() {
        if let Some(f) = font(e, false) {
            boxed_text(c, &f, &e.text, e.x + pad, ty, e.w * 0.6 - pad, th, size_fit(&f, &e.text, size, e.w * 0.6), Align::Left, if inside { fg } else { with_alpha(dimc, e) });
        }
    }
    if e.show_value {
        if let Some(f) = font(e, true) {
            let v = value_text(r);
            boxed_text(c, &f, &v, e.x + e.w * 0.4, ty, e.w * 0.6 - pad, th, size_fit(&f, &v, size, e.w * 0.6), Align::Right, fg);
        }
    }
}

fn chart(c: &mut Canvas, e: &Element, r: Option<&Reading>, cx: &Ctx) {
    let radius = if cx.skin.square { 0.0 } else { (e.h * 0.06).clamp(0.0, 12.0) };
    if let Some(bg) = e.background() {
        c.fill_round_rect(e.x, e.y, e.w, e.h, radius, with_alpha(bg, e));
    }
    let header = if (e.show_label && !e.text.is_empty()) || e.show_value { (e.h * 0.22).clamp(12.0, 40.0) } else { 0.0 };
    let pad = (e.h * 0.04).max(2.0);
    let (gx, gy, gw, gh) = (e.x + pad, e.y + header + pad, e.w - 2.0 * pad, e.h - header - 2.0 * pad);
    let hist = cx.history;
    if hist.len() >= 2 && gw > 4.0 && gh > 4.0 {
        let max = e.max.or(r.and_then(|r| r.max)).unwrap_or_else(|| hist.iter().copied().fold(0.0, f32::max) * 1.15).max(e.min + 1e-6);
        let step = gw / (hist.len() - 1).max(1) as f32;
        let line_w = if e.thickness > 0.0 { e.thickness } else { (gh * 0.025).clamp(1.5, 4.0) };
        let (top, bottom) = (gy + line_w, gy + gh);
        let pts: Vec<(f32, f32)> = hist
            .iter()
            .enumerate()
            .map(|(i, v)| (gx + step * i as f32, bottom - ((v - e.min) / (max - e.min)).clamp(0.0, 1.0) * (bottom - top)))
            .collect();
        let pts = if e.smooth && !cx.skin.square { gfx::smooth(&pts, 6) } else { pts };
        let pts: Vec<(f32, f32)> = pts.into_iter().map(|(x, y)| (x, y.clamp(top, bottom))).collect();
        let col = e.color();
        let a = e.alpha() as f32 / 255.0;
        let under = Fill::Linear {
            from: (0.0, top),
            to: (0.0, bottom),
            stops: vec![(0.0, rgba(col, (110.0 * a) as u8)), (1.0, rgba(col, (8.0 * a) as u8))],
        };
        c.fill_under(&pts, bottom, &under);
        c.line(&pts, line_w, with_alpha(col, e));
        if let Some(last) = pts.last() {
            c.fill_circle(last.0, last.1, line_w * 1.6, with_alpha(col, e));
        }
    }
    if header > 0.0 {
        let (fgc, dimc) = text_colors(c, e.x, e.y, e.w, header);
        let fg = rgba(fgc, e.alpha());
        let size = if e.size > 0.0 { e.size } else { header * 0.8 };
        if e.show_label && !e.text.is_empty() {
            if let Some(f) = font(e, false) {
                boxed_text(c, &f, &e.text, e.x + pad * 2.0, e.y + pad, e.w * 0.55, header, size_fit(&f, &e.text, size, e.w * 0.55), Align::Left, with_alpha(dimc, e));
            }
        }
        if e.show_value {
            if let Some(f) = font(e, true) {
                let v = value_text(r);
                boxed_text(c, &f, &v, e.x + e.w * 0.45 - pad * 2.0, e.y + pad, e.w * 0.55, header, size_fit(&f, &v, size, e.w * 0.55), Align::Right, fg);
            }
        }
    }
}

const ROMAN: [&str; 12] = ["XII", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI"];

fn dial(c: &mut Canvas, e: &Element, cx: &Ctx) {
    let rad = e.w.min(e.h) / 2.0;
    let (x, y) = (e.x + e.w / 2.0, e.y + e.h / 2.0);
    let col = with_alpha(e.color(), e);
    if let Some(bg) = e.background() {
        c.fill_circle(x, y, rad, with_alpha(bg, e));
    }
    let ring = (rad * 0.025).max(1.5);
    c.stroke_arc(x, y, rad - ring / 2.0, 0.0, 360.0, ring, false, &Fill::Solid(rgba(e.color(), e.alpha() / 2)));

    match e.variant.as_str() {
        "numbers" | "roman" => {
            if let Some(f) = font(e, e.bold) {
                let size = if e.size > 0.0 { e.size } else { rad * if e.variant == "roman" { 0.17 } else { 0.2 } };
                for i in 0..12 {
                    let label = if e.variant == "roman" { ROMAN[i].to_string() } else { if i == 0 { 12 } else { i }.to_string() };
                    let (px, py) = gfx::deg_to_point(x, y, rad * 0.78, gfx::clock_deg(i as f32 * 30.0));
                    let (tw, th) = gfx::text_size(&f, size, &label);
                    c.text(&f, size, px - tw / 2.0, py - th / 2.0, col, &label);
                }
            }
        }
        "none" => {}
        _ => {
            for i in 0..60 {
                let major = i % 5 == 0;
                let a = gfx::clock_deg(i as f32 * 6.0);
                let (inner, w) = if major { (rad * 0.80, (rad * 0.03).max(2.0)) } else { (rad * 0.88, (rad * 0.012).max(1.0)) };
                let p1 = gfx::deg_to_point(x, y, inner, a);
                let p2 = gfx::deg_to_point(x, y, rad * 0.93, a);
                let c_tick = if major { col } else { rgba(e.color(), e.alpha() / 2) };
                c.line(&[p1, p2], w, c_tick);
            }
        }
    }

    let now = cx.now;
    let secs = now.second() as f32 + now.nanosecond() as f32 / 1e9;
    let mins = now.minute() as f32 + secs / 60.0;
    let hours = (now.hour() % 12) as f32 + mins / 60.0;
    let hand = |c: &mut Canvas, deg: f32, len: f32, w: f32, color: Rgba| {
        let a = gfx::clock_deg(deg);
        let tail = gfx::deg_to_point(x, y, len * 0.15, a + 180.0);
        let tip = gfx::deg_to_point(x, y, len, a);
        c.line(&[tail, tip], w, color);
    };
    hand(c, hours * 30.0, rad * 0.5, (rad * 0.05).max(3.0), col);
    hand(c, mins * 6.0, rad * 0.75, (rad * 0.035).max(2.0), col);
    if e.seconds {
        let sec_col = with_alpha(e.color2().unwrap_or(Rgb([255, 80, 80])), e);
        // A sweeping second hand (smooth) or one that ticks.
        let s_deg = if e.smooth { secs * 6.0 } else { now.second() as f32 * 6.0 };
        hand(c, s_deg, rad * 0.85, (rad * 0.015).max(1.2), sec_col);
        c.fill_circle(x, y, (rad * 0.035).max(3.0), sec_col);
    } else {
        c.fill_circle(x, y, (rad * 0.04).max(3.0), col);
    }
}

fn clock(c: &mut Canvas, e: &Element, cx: &Ctx) {
    let fmt = if !e.text.is_empty() {
        e.text.as_str()
    } else if e.seconds {
        "%H:%M:%S"
    } else {
        "%H:%M"
    };
    // Guard against invalid strftime patterns (chrono panics while formatting them).
    let mut s = String::new();
    use std::fmt::Write;
    if write!(s, "{}", cx.now.format(fmt)).is_err() {
        s = "??".into();
    }
    if let Some(f) = font(e, e.bold) {
        boxed_text(c, &f, &s, e.x, e.y, e.w, e.h, e.size, e.align, with_alpha(e.color(), e));
    }
}

fn text(c: &mut Canvas, e: &Element, r: Option<&Reading>) {
    let s = if e.metric.is_empty() {
        e.text.clone()
    } else {
        let v = value_text(r);
        if e.text.contains("{}") {
            e.text.replace("{}", &v)
        } else if e.text.is_empty() {
            v
        } else {
            format!("{} {v}", e.text)
        }
    };
    if let Some(f) = font(e, e.bold) {
        boxed_text(c, &f, &s, e.x, e.y, e.w, e.h, e.size, e.align, with_alpha(e.color(), e));
    }
}

fn rect(c: &mut Canvas, e: &Element) {
    let radius = if e.radius < 0.0 { e.w.min(e.h) / 2.0 } else { e.radius };
    let Some(shape) = gfx::round_rect(e.x, e.y, e.w, e.h, radius) else { return };
    if e.glass {
        c.blur_under(&shape, (e.w.min(e.h) * 0.08).clamp(4.0, 30.0) as u32);
    }
    let fill = match e.color2() {
        Some(c2) => Fill::Linear {
            from: (0.0, e.y),
            to: (0.0, e.y + e.h),
            stops: vec![(0.0, with_alpha(e.color(), e)), (1.0, with_alpha(c2, e))],
        },
        None => Fill::Solid(with_alpha(e.color(), e)),
    };
    c.fill_path(&shape, &fill);
    if e.glass {
        c.stroke_round_rect(e.x + 0.5, e.y + 0.5, e.w - 1.0, e.h - 1.0, radius, 1.0, [255, 255, 255, 40]);
    }
}

// ---- pictures and GIFs --------------------------------------------------------

/// Decoded pictures and their scaled copies, kept between frames.
#[derive(Default)]
pub struct Media {
    /// path -> frames (image, delay ms); None = could not be loaded.
    files: HashMap<String, Option<Vec<(RgbaImage, u32)>>>,
    /// (path, frame, w, h, variant) -> scaled frame.
    scaled: HashMap<(String, usize, u32, u32, String), RgbaImage>,
}

fn load_frames(path: &str) -> Option<Vec<(RgbaImage, u32)>> {
    if path.to_ascii_lowercase().ends_with(".gif") {
        let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
        let frames = image::codecs::gif::GifDecoder::new(file).ok()?.into_frames().collect_frames().ok()?;
        let out: Vec<(RgbaImage, u32)> = frames
            .into_iter()
            .map(|f| {
                let (n, d) = f.delay().numer_denom_ms();
                let ms = if d == 0 { 100 } else { n / d };
                (f.into_buffer(), if ms < 20 { 100 } else { ms })
            })
            .collect();
        if !out.is_empty() {
            return Some(out);
        }
    }
    Some(vec![(image::open(path).ok()?.to_rgba8(), 0)])
}

fn image(c: &mut Canvas, e: &Element, cx: &Ctx, media: &mut Media) {
    if e.image.is_empty() {
        c.stroke_round_rect(e.x + 0.5, e.y + 0.5, e.w - 1.0, e.h - 1.0, 6.0, 1.0, [150, 156, 170, 120]);
        return;
    }
    media.files.entry(e.image.clone()).or_insert_with(|| load_frames(&e.image));
    let Some(frames) = media.files.get(&e.image).and_then(|f| f.as_ref()) else {
        c.stroke_round_rect(e.x + 0.5, e.y + 0.5, e.w - 1.0, e.h - 1.0, 6.0, 1.5, [255, 90, 90, 200]);
        return;
    };
    // Current GIF frame from the wall clock.
    let total: u64 = frames.iter().map(|f| f.1 as u64).sum();
    let idx = if total == 0 {
        0
    } else {
        let mut t = (cx.now.timestamp_millis() as u64) % total;
        frames.iter().position(|f| {
            if t < f.1 as u64 {
                true
            } else {
                t -= f.1 as u64;
                false
            }
        })
        .unwrap_or(0)
    };
    let (w, h) = (e.w.round().max(1.0) as u32, e.h.round().max(1.0) as u32);
    let key = (e.image.clone(), idx, w, h, e.variant.clone());
    if !media.scaled.contains_key(&key) {
        let src = &frames[idx].0;
        let scaled = match e.variant.as_str() {
            "stretch" => image::imageops::resize(src, w, h, FilterType::Triangle),
            "cover" => {
                let d = image::DynamicImage::ImageRgba8(src.clone());
                d.resize_to_fill(w, h, FilterType::Triangle).to_rgba8()
            }
            _ => {
                let d = image::DynamicImage::ImageRgba8(src.clone());
                d.resize(w, h, FilterType::Triangle).to_rgba8()
            }
        };
        if media.scaled.len() > 400 {
            media.scaled.clear();
        }
        media.scaled.insert(key.clone(), scaled);
    }
    let img = &media.scaled[&key];
    let ox = e.x + (e.w - img.width() as f32) / 2.0;
    let oy = e.y + (e.h - img.height() as f32) / 2.0;
    c.draw_rgba(img, ox, oy, e.alpha());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Element;

    fn ctx(stats: &Stats) -> Ctx<'_> {
        Ctx { stats, now: Local::now(), history: &[], skin: &crate::skin::MODERN, value: None }
    }

    fn lit(c: &Canvas, x0: u32, y0: u32, x1: u32, y1: u32) -> usize {
        let img = c.to_rgb();
        let mut n = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                if img.get_pixel(x, y).0.iter().any(|&v| v > 60) {
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn gauge_fills_in_proportion() {
        let s = Stats { cpu_load: 50.0, ..Default::default() };
        let mut e = Element::new(ElementKind::Gauge, 0.0, 0.0);
        (e.metric, e.color, e.show_value, e.show_label) = ("cpu.load".into(), "#ff0000".into(), false, false);
        e.background = Some("#000000".into());
        let mut c = Canvas::new(200, 200, Rgb([0, 0, 0]));
        draw(&mut c, &e, &ctx(&s), &mut Media::default());
        let img = c.to_rgb();
        // 50% of a 270° sweep from 7:30 ends at 12 o'clock: left side red, right side not.
        assert!(img.get_pixel(7, 100).0[0] > 150, "9 o'clock filled");
        assert!(img.get_pixel(193, 100).0[0] < 50, "3 o'clock empty");
    }

    #[test]
    fn bar_text_and_fill() {
        let s = Stats { cpu_load: 25.0, ..Default::default() };
        let mut e = Element::new(ElementKind::Bar, 0.0, 0.0);
        (e.w, e.h, e.color) = (400.0, 80.0, "#00ff00".into());
        let mut c = Canvas::new(400, 80, Rgb([0, 0, 0]));
        draw(&mut c, &e, &ctx(&s), &mut Media::default());
        let img = c.to_rgb();
        let bar_y = 70;
        assert!(img.get_pixel(60, bar_y).0[1] > 200, "filled part");
        assert!(img.get_pixel(300, bar_y).0[1] < 100, "track part");
        assert!(lit(&c, 0, 0, 400, 40) > 50, "label/value text drawn above");
    }

    #[test]
    fn text_replaces_placeholder_and_clock_survives_bad_format() {
        let s = Stats { cpu_temp: Some(61.0), ..Default::default() };
        let mut e = Element::new(ElementKind::Text, 0.0, 0.0);
        (e.metric, e.text) = ("cpu.temp".into(), "CPU {}".into());
        let mut c = Canvas::new(300, 80, Rgb([0, 0, 0]));
        draw(&mut c, &e, &ctx(&s), &mut Media::default());
        assert!(lit(&c, 0, 0, 300, 80) > 100);

        let mut k = Element::new(ElementKind::Clock, 0.0, 0.0);
        k.text = "%Q%!".into();
        draw(&mut c, &k, &ctx(&s), &mut Media::default());
    }

    #[test]
    fn every_kind_draws_without_panicking() {
        let s = Stats::default();
        let mut c = Canvas::new(400, 300, Rgb([0, 0, 0]));
        for k in ElementKind::ALL {
            let mut e = Element::new(k, 10.0, 10.0);
            e.image = "does-not-exist.png".into();
            draw(&mut c, &e, &Ctx { stats: &s, now: Local::now(), history: &[1.0, 5.0, 3.0], skin: &crate::skin::CLASSIC, value: None }, &mut Media::default());
            draw(&mut c, &e, &ctx(&s), &mut Media::default());
        }
    }
}
