//! usbdctl - drive USB case displays without vendor software: Thermalright
//! Trofeo Vision LCD panels (instead of TRCC) and DeepCool CH-series digital
//! displays (instead of DeepCool's software).

pub mod config;
pub mod deepcool;
pub mod device;
pub mod elements;
pub mod fonts;
pub mod fps;
pub mod gfx;
pub mod helper;
pub mod import_json;
pub mod legacy;
pub mod lhm;
pub mod metrics;
pub mod pawnio;
pub mod presets;
pub mod render;
pub mod runner;
pub mod skin;
pub mod stats;
pub mod task;
pub mod textures;
pub mod topology;
pub mod widgets;
pub mod winperf;

/// Folder of the running executable (config.toml lives there).
pub fn exe_dir() -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| ".".into())
}

/// 32x32 app icon: a dark panel with four coloured bars.
pub fn icon_rgba() -> (Vec<u8>, u32) {
    const N: u32 = 32;
    let mut px = vec![0u8; (N * N * 4) as usize];
    let bars: [([u8; 3], u32); 4] = [([58, 160, 224], 18), ([168, 104, 232], 11), ([125, 192, 42], 22), ([214, 84, 196], 14)];
    for y in 0..N {
        for x in 0..N {
            let i = ((y * N + x) * 4) as usize;
            // Rounded panel 2..30 x 6..26.
            let inside = (2..30).contains(&x) && (6..26).contains(&y);
            let corner = (x < 3 || x > 28) && (y < 7 || y > 24);
            if !inside || corner {
                continue;
            }
            let mut c = [24u8, 26, 32];
            let slot = (x as i32 - 5) / 6;
            if (0..4).contains(&slot) && (x as i32 - 5) % 6 < 4 {
                let (color, h) = bars[slot as usize];
                if y >= 24 - h.min(16) {
                    c = color;
                }
            }
            px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    (px, N)
}
