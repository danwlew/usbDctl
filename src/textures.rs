//! Procedural textures for vintage skins: wood, aged paper, marble and
//! brushed metal. Deterministic (same picture every time), generated once
//! per canvas size and cached by the renderer.

use image::{Rgb, RgbImage};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Texture {
    /// Dark wood with grain along x.
    Wood,
    /// Aged paper with fibres and a darker vignette.
    Paper,
    /// Light marble with soft veins.
    Marble,
    /// Brushed metal, streaks along x.
    Brushed,
    /// Smooth flowing waves with a light band (a KDE Plasma-like wallpaper).
    Plasma,
}

/// Integer hash -> 0..1.
fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ seed.wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Smooth value noise at (x, y), 0..1.
fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (smooth(x - xi as f32), smooth(y - yi as f32));
    let a = hash(xi, yi, seed);
    let b = hash(xi + 1, yi, seed);
    let c = hash(xi, yi + 1, seed);
    let d = hash(xi + 1, yi + 1, seed);
    let top = a + (b - a) * fx;
    let bottom = c + (d - c) * fx;
    top + (bottom - top) * fy
}

/// Fractal noise (sum of octaves), roughly 0..1.
fn fbm(x: f32, y: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut norm) = (0.0, 0.5, 1.0, 0.0);
    for o in 0..octaves {
        sum += amp * noise(x * freq, y * freq, seed + o * 17);
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm
}

fn mix(a: Rgb<u8>, b: Rgb<u8>, t: f32) -> Rgb<u8> {
    let t = t.clamp(0.0, 1.0);
    Rgb(std::array::from_fn(|i| (a.0[i] as f32 + (b.0[i] as f32 - a.0[i] as f32) * t).round() as u8))
}

fn shade(c: Rgb<u8>, k: f32) -> Rgb<u8> {
    Rgb(c.0.map(|v| (v as f32 * k).clamp(0.0, 255.0) as u8))
}

/// Render `kind` at `w` x `h` around the base colour `base` (and `accent`
/// for grain/veins).
pub fn generate(kind: Texture, w: u32, h: u32, base: Rgb<u8>, accent: Rgb<u8>) -> RgbImage {
    let (wf, hf) = (w.max(1) as f32, h.max(1) as f32);
    RgbImage::from_fn(w, h, |x, y| {
        let (xf, yf) = (x as f32, y as f32);
        match kind {
            Texture::Wood => {
                // Rings stretched along x, wobbled by low-frequency noise.
                let warp = fbm(xf / 420.0, yf / 60.0, 3, 1) * 9.0;
                let rings = ((yf / 9.0 + warp).sin() * 0.5 + 0.5).powf(1.6);
                let grain = fbm(xf / 6.0, yf / 1.2, 2, 2);
                let t = rings * 0.65 + grain * 0.35;
                mix(base, accent, t)
            }
            Texture::Paper => {
                let fibres = fbm(xf / 3.0, yf / 3.0, 3, 3) - 0.5;
                let blotch = fbm(xf / 160.0, yf / 160.0, 4, 4) - 0.5;
                // Darker towards the edges.
                let (dx, dy) = (xf / wf - 0.5, yf / hf - 0.5);
                let vignette = 1.0 - (dx * dx * 1.2 + dy * dy * 2.0).min(1.0) * 0.35;
                let c = mix(base, accent, (blotch * 0.9 + 0.25).clamp(0.0, 1.0));
                shade(c, vignette * (1.0 + fibres * 0.08))
            }
            Texture::Marble => {
                let turb = fbm(xf / 190.0, yf / 190.0, 5, 5);
                let vein = ((xf / 140.0 + yf / 260.0 + turb * 7.0).sin()).abs();
                let vein = (1.0 - vein).powf(9.0);
                let cloud = fbm(xf / 60.0, yf / 60.0, 4, 6) - 0.5;
                shade(mix(base, accent, vein * 0.8), 1.0 + cloud * 0.07)
            }
            Texture::Brushed => {
                let streak = fbm(xf / 220.0, yf * 1.7, 3, 7) - 0.5;
                let sheen = ((yf / hf) * std::f32::consts::PI).sin() * 0.12;
                shade(mix(base, accent, sheen + 0.2), 1.0 + streak * 0.16)
            }
            Texture::Plasma => {
                let (u, v) = (xf / wf, yf / hf);
                let n = fbm(xf / 340.0, yf / 340.0, 3, 8);
                let wave = (u * 2.4 + v * 1.6 + n * 3.0).sin() * 0.5 + 0.5;
                let band = (1.0 - (u * 1.7 - v * 2.3 + n * 2.2 + 0.8).sin().abs()).powf(7.0);
                let c = mix(base, accent, wave * 0.8);
                mix(c, shade(accent, 1.7), band * 0.45)
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_and_varied() {
        for kind in [Texture::Wood, Texture::Paper, Texture::Marble, Texture::Brushed, Texture::Plasma] {
            let a = generate(kind, 120, 60, Rgb([120, 90, 60]), Rgb([60, 40, 20]));
            let b = generate(kind, 120, 60, Rgb([120, 90, 60]), Rgb([60, 40, 20]));
            assert_eq!(a, b, "{kind:?} is deterministic");
            let lumas: Vec<u32> = a.pixels().map(|p| p.0.iter().map(|&v| v as u32).sum()).collect();
            let (min, max) = (lumas.iter().min().unwrap(), lumas.iter().max().unwrap());
            assert!(max - min > 15, "{kind:?} has visible structure ({min}..{max})");
        }
    }
}
