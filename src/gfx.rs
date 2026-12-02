//! 2D drawing on top of tiny-skia: anti-aliased shapes, gradients (linear and
//! sweep), smooth curves, alpha-blended text and a frosted-glass blur.
//!
//! Coordinates are pixels as f32; colours are straight (not premultiplied)
//! RGBA `[r, g, b, a]`.

use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use image::{Rgb, RgbImage};
use std::f32::consts::PI;
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint, Path, PathBuilder, Pixmap,
    Point, Rect, Shader, SpreadMode, Stroke, SweepGradient, Transform,
};

pub type Rgba = [u8; 4];

pub fn rgba(c: Rgb<u8>, a: u8) -> Rgba {
    [c.0[0], c.0[1], c.0[2], a]
}

fn color(c: Rgba) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], c[3])
}

/// How a shape is filled (or stroked).
#[derive(Clone, Debug)]
pub enum Fill {
    Solid(Rgba),
    /// Colour stops (0..1) along the line `from` -> `to`.
    Linear { from: (f32, f32), to: (f32, f32), stops: Vec<(f32, Rgba)> },
    /// Colour stops (0..1) around `center`, from `start_deg` to `end_deg`
    /// (clockwise on screen, 0° = 3 o'clock).
    Sweep { center: (f32, f32), start_deg: f32, end_deg: f32, stops: Vec<(f32, Rgba)> },
}

impl Fill {
    fn shader(&self) -> Shader<'static> {
        let stops = |s: &[(f32, Rgba)]| s.iter().map(|(p, c)| GradientStop::new(p.clamp(0.0, 1.0), color(*c))).collect();
        let solid = |s: &[(f32, Rgba)]| Shader::SolidColor(color(s.first().map(|x| x.1).unwrap_or([0, 0, 0, 0])));
        match self {
            Fill::Solid(c) => Shader::SolidColor(color(*c)),
            Fill::Linear { from, to, stops: s } => LinearGradient::new(
                Point::from_xy(from.0, from.1),
                Point::from_xy(to.0, to.1),
                stops(s),
                SpreadMode::Pad,
                Transform::identity(),
            )
            .unwrap_or_else(|| solid(s)),
            Fill::Sweep { center, start_deg, end_deg, stops: s } => {
                // tiny-skia 0.12 ignores a partial angle range (it always spreads
                // the stops over 360°), so scale the stop positions into the
                // fraction of the circle we sweep and rotate `start_deg` to 0.
                let frac = ((end_deg - start_deg) / 360.0).clamp(0.001, 1.0);
                let scaled: Vec<(f32, Rgba)> = s.iter().map(|(p, c)| (p.clamp(0.0, 1.0) * frac, *c)).collect();
                let rot = Transform::from_rotate_at(*start_deg, center.0, center.1);
                SweepGradient::new(Point::from_xy(center.0, center.1), 0.0, 360.0, stops(&scaled), SpreadMode::Pad, rot)
                    .unwrap_or_else(|| solid(s))
            }
        }
    }

    fn paint(&self) -> Paint<'static> {
        Paint { shader: self.shader(), anti_alias: true, ..Paint::default() }
    }
}

impl From<Rgba> for Fill {
    fn from(c: Rgba) -> Self {
        Fill::Solid(c)
    }
}

// ---- paths ------------------------------------------------------------------

/// Rounded rectangle (radius clamped to half the shorter side).
pub fn round_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = r.clamp(0.0, w.min(h) / 2.0);
    if r < 0.01 {
        return Some(PathBuilder::from_rect(Rect::from_xywh(x, y, w, h)?));
    }
    // Cubic approximation of a quarter circle.
    let k = r * 0.552_284_8;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// Circular arc from `start_deg`, sweeping `sweep_deg` clockwise on screen
/// (0° = 3 o'clock, 90° = 6 o'clock).
pub fn arc(cx: f32, cy: f32, r: f32, start_deg: f32, sweep_deg: f32) -> Option<Path> {
    if r <= 0.0 || sweep_deg.abs() < 0.01 {
        return None;
    }
    let segments = (sweep_deg.abs() / 90.0).ceil().max(1.0) as usize;
    let step = sweep_deg.to_radians() / segments as f32;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let mut a = start_deg.to_radians();
    let mut pb = PathBuilder::new();
    pb.move_to(cx + r * a.cos(), cy + r * a.sin());
    for _ in 0..segments {
        let b = a + step;
        let (ca, sa, cb, sb) = (a.cos(), a.sin(), b.cos(), b.sin());
        pb.cubic_to(
            cx + r * (ca - k * sa),
            cy + r * (sa + k * ca),
            cx + r * (cb + k * sb),
            cy + r * (sb - k * cb),
            cx + r * cb,
            cy + r * sb,
        );
        a = b;
    }
    pb.finish()
}

pub fn polyline(points: &[(f32, f32)]) -> Option<Path> {
    let (first, rest) = points.split_first()?;
    let mut pb = PathBuilder::new();
    pb.move_to(first.0, first.1);
    for p in rest {
        pb.line_to(p.0, p.1);
    }
    pb.finish()
}

/// Catmull-Rom spline through `points` (`steps` points per segment).
pub fn smooth(points: &[(f32, f32)], steps: usize) -> Vec<(f32, f32)> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut pts = Vec::with_capacity(points.len() + 2);
    pts.push(points[0]);
    pts.extend_from_slice(points);
    pts.push(points[points.len() - 1]);
    let mut out = Vec::with_capacity(points.len() * steps);
    for i in 1..pts.len() - 2 {
        let (p0, p1, p2, p3) = (pts[i - 1], pts[i], pts[i + 1], pts[i + 2]);
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            let (t2, t3) = (t * t, t * t * t);
            let f = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b + (-a + c) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (-a + 3.0 * b - 3.0 * c + d) * t3)
            };
            out.push((f(p0.0, p1.0, p2.0, p3.0), f(p0.1, p1.1, p2.1, p3.1)));
        }
    }
    out.push(pts[pts.len() - 2]);
    out
}

// ---- canvas -----------------------------------------------------------------

#[derive(Clone)]
pub struct Canvas {
    pm: Pixmap,
}

impl Canvas {
    pub fn new(w: u32, h: u32, bg: Rgb<u8>) -> Self {
        let mut pm = Pixmap::new(w.max(1), h.max(1)).expect("canvas size");
        pm.fill(Color::from_rgba8(bg.0[0], bg.0[1], bg.0[2], 255));
        Self { pm }
    }

    /// A fully transparent canvas.
    pub fn transparent(w: u32, h: u32) -> Self {
        Self { pm: Pixmap::new(w.max(1), h.max(1)).expect("canvas size") }
    }

    /// Premultiplied BGRA rows (top-down), as Windows layered windows expect.
    pub fn to_bgra_premultiplied(&self) -> Vec<u8> {
        let mut out = self.pm.data().to_vec();
        for px in out.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        out
    }

    /// Bounding box (x, y, w, h) of pixels that are not fully transparent.
    pub fn content_bounds(&self) -> Option<(u32, u32, u32, u32)> {
        let (w, h) = (self.pm.width() as usize, self.pm.height() as usize);
        let d = self.pm.data();
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
        for y in 0..h {
            let row = &d[y * w * 4..(y + 1) * w * 4];
            for x in 0..w {
                if row[x * 4 + 3] > 2 {
                    x0 = x0.min(x);
                    x1 = x1.max(x);
                    y0 = y0.min(y);
                    y1 = y1.max(y);
                }
            }
        }
        (x1 >= x0 && y1 >= y0).then(|| (x0 as u32, y0 as u32, (x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32))
    }

    /// A copy of the rectangle (x, y, w, h).
    pub fn crop(&self, x: u32, y: u32, w: u32, h: u32) -> Canvas {
        let mut out = Canvas::transparent(w, h);
        let src_w = self.pm.width() as usize;
        let (w, h) = (out.pm.width() as usize, out.pm.height() as usize);
        let (s, d) = (self.pm.data(), out.pm.data_mut());
        for row in 0..h.min(self.pm.height() as usize - y as usize) {
            let from = ((y as usize + row) * src_w + x as usize) * 4;
            let n = w.min(src_w - x as usize) * 4;
            d[row * w * 4..row * w * 4 + n].copy_from_slice(&s[from..from + n]);
        }
        out
    }

    /// Scaled copy (bilinear), keeping transparency.
    pub fn scaled(&self, w: u32, h: u32) -> Canvas {
        let mut out = Canvas::transparent(w, h);
        let sx = w as f32 / self.pm.width() as f32;
        let sy = h as f32 / self.pm.height() as f32;
        let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
        out.pm.draw_pixmap(0, 0, self.pm.as_ref(), &paint, Transform::from_scale(sx, sy), None);
        out
    }

    pub fn from_rgb(img: &RgbImage) -> Self {
        let (w, h) = img.dimensions();
        let mut pm = Pixmap::new(w.max(1), h.max(1)).expect("canvas size");
        for (dst, src) in pm.data_mut().chunks_exact_mut(4).zip(img.as_raw().chunks_exact(3)) {
            dst.copy_from_slice(&[src[0], src[1], src[2], 255]);
        }
        Self { pm }
    }

    pub fn width(&self) -> u32 {
        self.pm.width()
    }

    pub fn height(&self) -> u32 {
        self.pm.height()
    }

    /// Mean luminance (0-255) of a rectangle, for picking readable text colours.
    pub fn luma(&self, x: f32, y: f32, w: f32, h: f32) -> f32 {
        let (cw, ch) = (self.pm.width() as i32, self.pm.height() as i32);
        let (x0, y0) = ((x as i32).clamp(0, cw), (y as i32).clamp(0, ch));
        let (x1, y1) = (((x + w) as i32).clamp(0, cw), ((y + h) as i32).clamp(0, ch));
        if x1 <= x0 || y1 <= y0 {
            return 0.0;
        }
        let d = self.pm.data();
        let (mut sum, mut n) = (0u64, 0u64);
        // Every 4th pixel each way is plenty.
        for yy in (y0..y1).step_by(4) {
            for xx in (x0..x1).step_by(4) {
                let i = ((yy * cw + xx) * 4) as usize;
                sum += (d[i] as u64 * 299 + d[i + 1] as u64 * 587 + d[i + 2] as u64 * 114) / 1000;
                n += 1;
            }
        }
        if n == 0 { 0.0 } else { sum as f32 / n as f32 }
    }

    /// Monochrome phosphor screen: every pixel becomes a shade of `tint` by its
    /// brightness, and every third row is darker (scanlines).
    pub fn phosphor(&mut self, tint: Rgb<u8>) {
        let w = self.pm.width() as usize;
        for (i, px) in self.pm.data_mut().chunks_exact_mut(4).enumerate() {
            // Premultiplied, so the luma is already scaled by alpha.
            let l = (px[0] as f32 * 0.299 + px[1] as f32 * 0.587 + px[2] as f32 * 0.114) / 255.0;
            let scan = if (i / w) % 3 == 2 { 0.62 } else { 1.0 };
            let a = px[3] as f32;
            for k in 0..3 {
                // Bright parts bloom towards white.
                let c = tint.0[k] as f32 * l * 1.15 + 255.0 * (l - 0.75).max(0.0) * 1.2;
                px[k] = (c * scan).min(a).round() as u8;
            }
        }
    }

    /// The canvas as an opaque RGB image.
    pub fn to_rgb(&self) -> RgbImage {
        let (w, h) = (self.pm.width(), self.pm.height());
        let mut raw = Vec::with_capacity((w * h * 3) as usize);
        for px in self.pm.data().chunks_exact(4) {
            // The background is opaque, so premultiplied == straight here.
            raw.extend_from_slice(&px[..3]);
        }
        RgbImage::from_raw(w, h, raw).expect("buffer size")
    }

    pub fn fill_path(&mut self, path: &Path, fill: &Fill) {
        self.pm.fill_path(path, &fill.paint(), FillRule::Winding, Transform::identity(), None);
    }

    pub fn stroke_path(&mut self, path: &Path, fill: &Fill, width: f32, round: bool) {
        let stroke = Stroke {
            width,
            line_cap: if round { LineCap::Round } else { LineCap::Butt },
            line_join: if round { LineJoin::Round } else { LineJoin::Miter },
            ..Stroke::default()
        };
        self.pm.stroke_path(path, &fill.paint(), &stroke, Transform::identity(), None);
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, fill: impl Into<Fill>) {
        if let Some(p) = round_rect(x, y, w, h, 0.0) {
            self.fill_path(&p, &fill.into());
        }
    }

    pub fn fill_round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, fill: impl Into<Fill>) {
        if let Some(p) = round_rect(x, y, w, h, r) {
            self.fill_path(&p, &fill.into());
        }
    }

    pub fn stroke_round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, fill: impl Into<Fill>) {
        if let Some(p) = round_rect(x, y, w, h, r) {
            self.stroke_path(&p, &fill.into(), width, false);
        }
    }

    /// Stroke an arc (see [`arc`]) with optional round end caps.
    #[allow(clippy::too_many_arguments)]
    pub fn stroke_arc(&mut self, cx: f32, cy: f32, r: f32, start_deg: f32, sweep_deg: f32, width: f32, round: bool, fill: &Fill) {
        if let Some(p) = arc(cx, cy, r, start_deg, sweep_deg) {
            self.stroke_path(&p, fill, width, round);
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, fill: impl Into<Fill>) {
        if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
            self.fill_path(&p, &fill.into());
        }
    }

    pub fn line(&mut self, points: &[(f32, f32)], width: f32, fill: impl Into<Fill>) {
        if let Some(p) = polyline(points) {
            self.stroke_path(&p, &fill.into(), width, true);
        }
    }

    /// Fill the area between a curve and the horizontal line `base_y`.
    pub fn fill_under(&mut self, points: &[(f32, f32)], base_y: f32, fill: &Fill) {
        if points.len() < 2 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(points[0].0, base_y);
        for p in points {
            pb.line_to(p.0, p.1);
        }
        pb.line_to(points[points.len() - 1].0, base_y);
        pb.close();
        if let Some(p) = pb.finish() {
            self.fill_path(&p, fill);
        }
    }

    // ---- text -----------------------------------------------------------------

    /// Draw `text` with its top at `y` (baseline = y + ascent). Returns the width.
    pub fn text(&mut self, font: &FontArc, px: f32, x: f32, y: f32, c: Rgba, text: &str) -> f32 {
        let scale = PxScale::from(px);
        let sf = font.as_scaled(scale);
        let baseline = y + sf.ascent();
        let (w, h) = (self.pm.width() as i32, self.pm.height() as i32);
        let data = self.pm.data_mut();
        let mut caret = x;
        let mut prev = None;
        for ch in text.chars() {
            let id = font.glyph_id(ch);
            if let Some(p) = prev {
                caret += sf.kern(p, id);
            }
            let glyph = id.with_scale_and_position(scale, point(caret, baseline));
            caret += sf.h_advance(id);
            prev = Some(id);
            let Some(outline) = font.outline_glyph(glyph) else { continue };
            let b = outline.px_bounds();
            outline.draw(|gx, gy, cov| {
                let (px_x, px_y) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if px_x >= 0 && px_y >= 0 && px_x < w && px_y < h {
                    let i = ((px_y * w + px_x) * 4) as usize;
                    blend(&mut data[i..i + 4], c, cov);
                }
            });
        }
        caret - x
    }

    /// Draw a straight-alpha RGBA image with its top-left at (x, y).
    pub fn draw_rgba(&mut self, img: &image::RgbaImage, x: f32, y: f32, alpha: u8) {
        let (w, h) = img.dimensions();
        let Some(size) = tiny_skia::IntSize::from_wh(w, h) else { return };
        let mut data = img.as_raw().clone();
        for px in data.chunks_exact_mut(4) {
            let a = px[3] as u32;
            for k in 0..3 {
                px[k] = (px[k] as u32 * a / 255) as u8;
            }
        }
        let Some(pm) = Pixmap::from_vec(data, size) else { return };
        let paint = tiny_skia::PixmapPaint { opacity: alpha as f32 / 255.0, ..Default::default() };
        self.pm.draw_pixmap(x.round() as i32, y.round() as i32, pm.as_ref(), &paint, Transform::identity(), None);
    }

    // ---- effects ----------------------------------------------------------------

    /// A blurred copy of the whole canvas (for static frosted-glass backdrops).
    pub fn blurred(&self, radius: u32) -> Canvas {
        let mut out = Canvas { pm: self.pm.clone() };
        let (w, h) = (out.pm.width() as usize, out.pm.height() as usize);
        let r = (radius as f32 / 1.7).ceil().max(1.0) as usize;
        for _ in 0..3 {
            box_blur(out.pm.data_mut(), w, h, r);
        }
        out
    }

    /// Copy `src` (same size) into this canvas through the shape `path`.
    pub fn paste_under(&mut self, src: &Canvas, path: &Path) {
        if src.pm.width() != self.pm.width() || src.pm.height() != self.pm.height() {
            return;
        }
        let cw = self.pm.width() as usize;
        let Some(mut mask) = Mask::new(self.pm.width(), self.pm.height()) else { return };
        mask.fill_path(path, FillRule::Winding, true, Transform::identity());
        let b = path.bounds();
        let (x0, y0) = (b.left().max(0.0) as usize, b.top().max(0.0) as usize);
        let x1 = (b.right().ceil() as usize).min(cw);
        let y1 = (b.bottom().ceil() as usize).min(self.pm.height() as usize);
        let (m, s, d) = (mask.data(), src.pm.data(), self.pm.data_mut());
        for y in y0..y1 {
            for x in x0..x1 {
                let cov = m[y * cw + x] as u32;
                if cov == 0 {
                    continue;
                }
                let i = (y * cw + x) * 4;
                for k in 0..4 {
                    d[i + k] = ((s[i + k] as u32 * cov + d[i + k] as u32 * (255 - cov)) / 255) as u8;
                }
            }
        }
    }

    /// Frosted glass: blur what is under `path` (within its bounds) by `radius` px.
    pub fn blur_under(&mut self, path: &Path, radius: u32) {
        if radius == 0 {
            return;
        }
        let (cw, ch) = (self.pm.width() as i32, self.pm.height() as i32);
        let b = path.bounds();
        let pad = radius as i32 * 2;
        let x0 = (b.left() as i32 - pad).max(0);
        let y0 = (b.top() as i32 - pad).max(0);
        let x1 = (b.right().ceil() as i32 + pad).min(cw);
        let y1 = (b.bottom().ceil() as i32 + pad).min(ch);
        let (rw, rh) = ((x1 - x0) as usize, (y1 - y0) as usize);
        if rw == 0 || rh == 0 {
            return;
        }
        let Some(mut mask) = Mask::new(cw as u32, ch as u32) else { return };
        mask.fill_path(path, FillRule::Winding, true, Transform::identity());

        // Copy the region, blur it (3 box passes ~ gaussian), blend back through the mask.
        let data = self.pm.data_mut();
        let mut region = vec![0u8; rw * rh * 4];
        for row in 0..rh {
            let src = ((y0 as usize + row) * cw as usize + x0 as usize) * 4;
            region[row * rw * 4..(row + 1) * rw * 4].copy_from_slice(&data[src..src + rw * 4]);
        }
        let r = (radius as f32 / 1.7).ceil().max(1.0) as usize;
        for _ in 0..3 {
            box_blur(&mut region, rw, rh, r);
        }
        let m = mask.data();
        for row in 0..rh {
            for col in 0..rw {
                let (gx, gy) = (x0 as usize + col, y0 as usize + row);
                let cov = m[gy * cw as usize + gx] as u32;
                if cov == 0 {
                    continue;
                }
                let d = (gy * cw as usize + gx) * 4;
                let s = (row * rw + col) * 4;
                for k in 0..4 {
                    data[d + k] = ((region[s + k] as u32 * cov + data[d + k] as u32 * (255 - cov)) / 255) as u8;
                }
            }
        }
    }
}

/// Source-over blend of straight colour `c` with `coverage` onto a premultiplied pixel.
fn blend(px: &mut [u8], c: Rgba, coverage: f32) {
    let a = (c[3] as f32 / 255.0) * coverage.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let inv = 1.0 - a;
    for k in 0..3 {
        px[k] = (c[k] as f32 * a + px[k] as f32 * inv).round() as u8;
    }
    px[3] = (255.0 * a + px[3] as f32 * inv).round() as u8;
}

/// One horizontal + vertical box-blur pass with radius `r` (RGBA rows).
fn box_blur(buf: &mut [u8], w: usize, h: usize, r: usize) {
    let mut tmp = vec![0u8; buf.len()];
    let div = (2 * r + 1) as u32;
    for y in 0..h {
        for k in 0..4 {
            let at = |x: usize| buf[(y * w + x.min(w - 1)) * 4 + k] as u32;
            let mut sum: u32 = (0..=r).map(at).sum::<u32>() + at(0) * r as u32;
            for x in 0..w {
                tmp[(y * w + x) * 4 + k] = (sum / div) as u8;
                let add = at(x + r + 1);
                let sub = at(x.saturating_sub(r));
                sum = sum + add - sub;
            }
        }
    }
    for x in 0..w {
        for k in 0..4 {
            let at = |y: usize| tmp[(y.min(h - 1) * w + x) * 4 + k] as u32;
            let mut sum: u32 = (0..=r).map(at).sum::<u32>() + at(0) * r as u32;
            for y in 0..h {
                buf[(y * w + x) * 4 + k] = (sum / div) as u8;
                let add = at(y + r + 1);
                let sub = at(y.saturating_sub(r));
                sum = sum + add - sub;
            }
        }
    }
}

/// Width and height (ascent - descent) of `text` at `px` pixels.
pub fn text_size(font: &FontArc, px: f32, text: &str) -> (f32, f32) {
    let sf = font.as_scaled(PxScale::from(px));
    let mut w = 0.0;
    let mut prev = None;
    for ch in text.chars() {
        let id = font.glyph_id(ch);
        if let Some(p) = prev {
            w += sf.kern(p, id);
        }
        w += sf.h_advance(id);
        prev = Some(id);
    }
    (w, sf.ascent() - sf.descent())
}

/// Angle helper: degrees clockwise from 12 o'clock -> tiny-skia/screen degrees.
pub fn clock_deg(deg_from_top: f32) -> f32 {
    deg_from_top - 90.0
}

pub fn deg_to_point(cx: f32, cy: f32, r: f32, deg: f32) -> (f32, f32) {
    let a = deg * PI / 180.0;
    (cx + r * a.cos(), cy + r * a.sin())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(c: &Canvas, x: u32, y: u32) -> [u8; 3] {
        let img = c.to_rgb();
        img.get_pixel(x, y).0
    }

    #[test]
    fn round_rect_has_rounded_corners() {
        let mut c = Canvas::new(100, 100, Rgb([0, 0, 0]));
        c.fill_round_rect(10.0, 10.0, 80.0, 80.0, 20.0, [255, 255, 255, 255]);
        assert_eq!(px(&c, 50, 50), [255, 255, 255]);
        assert_eq!(px(&c, 11, 11), [0, 0, 0]); // corner cut away
        assert_eq!(px(&c, 50, 11), [255, 255, 255]); // straight edge filled
    }

    #[test]
    fn arc_covers_only_its_sweep() {
        let mut c = Canvas::new(100, 100, Rgb([0, 0, 0]));
        // Quarter arc from 3 o'clock to 6 o'clock.
        c.stroke_arc(50.0, 50.0, 40.0, 0.0, 90.0, 6.0, false, &Fill::Solid([255, 0, 0, 255]));
        assert!(px(&c, 50, 90)[0] > 200); // 6 o'clock
        assert!(px(&c, 90, 50)[0] > 100); // 3 o'clock (end of stroke)
        assert_eq!(px(&c, 10, 50), [0, 0, 0]); // 9 o'clock untouched
        assert_eq!(px(&c, 50, 10), [0, 0, 0]); // 12 o'clock untouched
    }

    #[test]
    fn sweep_gradient_follows_angle() {
        let mut c = Canvas::new(100, 100, Rgb([0, 0, 0]));
        let fill = Fill::Sweep {
            center: (50.0, 50.0),
            start_deg: 0.0,
            end_deg: 180.0,
            stops: vec![(0.0, [255, 0, 0, 255]), (1.0, [0, 0, 255, 255])],
        };
        c.stroke_arc(50.0, 50.0, 40.0, 0.0, 180.0, 8.0, false, &fill);
        let start = px(&c, 89, 52); // just after 0°
        let end = px(&c, 11, 52); // just before 180°
        assert!(start[0] > start[2] && end[2] > end[0], "{start:?} {end:?}");
    }

    #[test]
    fn text_blends_with_alpha() {
        let font = FontArc::try_from_vec(std::fs::read(r"C:\Windows\Fonts\arialbd.ttf").unwrap()).unwrap();
        let mut c = Canvas::new(200, 60, Rgb([0, 0, 0]));
        let w = c.text(&font, 40.0, 5.0, 5.0, [255, 255, 255, 128], "HH");
        assert!((w - text_size(&font, 40.0, "HH").0).abs() < 0.01);
        let img = c.to_rgb();
        let max = img.pixels().map(|p| p.0[0]).max().unwrap();
        assert!((120..=135).contains(&max), "half-transparent white, got {max}");
    }

    #[test]
    fn blur_stays_inside_shape() {
        let mut c = Canvas::new(60, 60, Rgb([0, 0, 0]));
        c.fill_rect(30.0, 0.0, 30.0, 60.0, [255, 255, 255, 255]);
        let shape = round_rect(10.0, 10.0, 40.0, 40.0, 0.0).unwrap();
        c.blur_under(&shape, 8);
        let mid = px(&c, 30, 30)[0];
        assert!(mid > 60 && mid < 200, "edge softened, got {mid}");
        assert_eq!(px(&c, 5, 30), [0, 0, 0]); // outside the shape: unchanged
        assert_eq!(px(&c, 55, 30), [255, 255, 255]);
    }

    #[test]
    fn content_bounds_and_crop() {
        let mut c = Canvas::transparent(100, 50);
        assert_eq!(c.content_bounds(), None);
        c.fill_rect(10.0, 5.0, 20.0, 10.0, [255, 0, 0, 255]);
        assert_eq!(c.content_bounds(), Some((10, 5, 20, 10)));
        let part = c.crop(10, 5, 20, 10);
        assert_eq!((part.width(), part.height()), (20, 10));
        assert_eq!(part.content_bounds(), Some((0, 0, 20, 10)));
    }

    #[test]
    fn smooth_passes_through_points() {
        let pts = [(0.0, 0.0), (10.0, 10.0), (20.0, 0.0), (30.0, 10.0)];
        let s = smooth(&pts, 8);
        for p in pts {
            assert!(s.iter().any(|q| (q.0 - p.0).abs() < 1e-3 && (q.1 - p.1).abs() < 1e-3));
        }
    }
}
