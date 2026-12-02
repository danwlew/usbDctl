//! Panel models: the PM / SUB bytes from a handshake to resolution, pixel
//! format and the rotation the firmware expects. From the public protocol
//! notes of the thermalright-trcc-linux project (decompiled TRCC tables),
//! re-implemented here. Everything but the two Trofeo Vision panels is beta.

/// Frame format the panel takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Jpeg,
    /// Raw RGB565 of the pre-rotated frame, row by row.
    Rgb565 {
        big_endian: bool,
        /// Rows are padded to this many pixels, centred (640x172 panels: 176).
        row_px: Option<u32>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    pub width: u32,
    pub height: u32,
    pub encoding: Encoding,
    /// Rotation (degrees clockwise) applied before encoding.
    pub base_rotation: u32,
}

/// PM -> FBL ("frame buffer layout") as TRCC maps it; unknown PMs map to themselves.
fn pm_to_fbl(pm: u8, sub: u8) -> Option<u32> {
    match (pm, sub) {
        (1, 48) => return Some(114),
        (1, 49) => return Some(192),
        _ => {}
    }
    Some(match pm {
        5 | 50 => 50,
        7 | 14 => 64,
        9 | 10 | 11 | 12 | 13 | 15 | 16 | 17 | 18 | 20 => 224,
        32 => 100,
        63 | 64 => 114,
        65 | 66 | 68 | 69 => 192,
        _ => return None,
    })
}

fn size(fbl: u32, pm: u8) -> Option<(u32, u32)> {
    Some(match fbl {
        36 | 37 => (240, 240),
        49..=53 | 58 => (320, 240),
        54 => (360, 360),
        59 => (640, 172),
        60 => (320, 176),
        64 => (640, 480),
        72 | 129 => (480, 480),
        100..=102 => (320, 320),
        114 => (1600, 720),
        128 => (1280, 480),
        192 => match pm {
            68 => (1280, 480),
            69 => (1920, 440),
            _ => (1920, 462),
        },
        224 => match pm {
            10 | 16 => (960, 540),
            12 => (800, 480),
            13 | 17 | 18 => (960, 320),
            15 => (640, 172),
            _ => (854, 480),
        },
        _ => return None,
    })
}

/// Rotation before encoding, per resolution and format (TRCC's table).
pub fn base_rotation(w: u32, h: u32, jpeg: bool, sub: u8) -> u32 {
    match ((w, h), jpeg) {
        ((1600, 720), true) => if sub == 3 { 0 } else { 180 },
        ((1280, 480), true) => if sub == 2 { 90 } else { 0 },
        ((960, 320), true) => if sub <= 4 { 0 } else { 180 },
        ((960, 540), true) => if sub == 5 || sub == 7 { 180 } else { 0 },
        ((1920, 462) | (1920, 440), true) => if (2..=4).contains(&sub) { 0 } else { 180 },
        (_, true) => 0,
        ((240, 240) | (320, 320) | (360, 360) | (480, 480), false) => 0,
        ((640, 172), false) => if sub == 5 { 90 } else { 270 },
        (_, false) => 90,
    }
}

fn profile(fbl: u32, pm: u8, sub: u8) -> Profile {
    let (width, height) = size(fbl, pm).unwrap_or((320, 320));
    let known = size(fbl, pm).is_some();
    let jpeg = matches!(fbl, 114 | 128 | 192 | 224) || (fbl == 54 && sub != 4) || (fbl != 59 && width * height > 320 * 320);
    let encoding = if jpeg {
        Encoding::Jpeg
    } else {
        Encoding::Rgb565 {
            big_endian: fbl == 49 || (100..=102).contains(&fbl) || !known,
            row_px: (fbl == 59).then_some(176),
        }
    };
    Profile { width, height, encoding, base_rotation: base_rotation(width, height, jpeg, sub) }
}

/// HID 0416:5302 panels: PM / SUB from the handshake.
pub fn hid_profile(pm: u8, sub: u8) -> Profile {
    profile(pm_to_fbl(pm, sub).unwrap_or(pm as u32), pm, sub)
}

/// Raw bulk 87AD:70DB ("ChiZhu") panels: PMs outside TRCC's table are 480x480
/// JPEG; PM 32 and 50 take big-endian RGB565.
pub fn bulk_profile(pm: u8, sub: u8) -> Profile {
    let mut p = match pm_to_fbl(pm, sub) {
        Some(fbl) => profile(fbl, pm, sub),
        None => profile(72, pm, sub),
    };
    if pm == 32 || pm == 50 {
        p.encoding = Encoding::Rgb565 { big_endian: true, row_px: None };
    } else {
        p.encoding = Encoding::Jpeg;
        p.base_rotation = base_rotation(p.width, p.height, true, sub);
    }
    if pm == 6 {
        p.base_rotation = (p.base_rotation + 180) % 360;
    }
    p
}

/// A decoded, already rotated frame as RGB565 (with row padding when needed).
pub fn rgb565(img: &image::RgbImage, big_endian: bool, row_px: Option<u32>) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let row = row_px.unwrap_or(w).max(w);
    let pad = (row - w) / 2;
    let mut out = vec![0u8; (row * h * 2) as usize];
    for (x, y, p) in img.enumerate_pixels() {
        let [r, g, b] = p.0;
        let v = ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3);
        let i = ((y * row + x + pad) * 2) as usize;
        let bytes = if big_endian { v.to_be_bytes() } else { v.to_le_bytes() };
        out[i..i + 2].copy_from_slice(&bytes);
    }
    out
}

/// Decode our own JPEG frame (already rotated) to RGB565 for panels that take raw pixels.
pub fn jpeg_to_rgb565(jpeg: &[u8], big_endian: bool, row_px: Option<u32>) -> anyhow::Result<(Vec<u8>, u32, u32)> {
    let img = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)?.to_rgb8();
    let (w, h) = img.dimensions();
    Ok((rgb565(&img, big_endian, row_px), w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_panels() {
        // Trofeo Vision 6.86" keeps what we did before.
        assert_eq!(hid_profile(128, 0), Profile { width: 1280, height: 480, encoding: Encoding::Jpeg, base_rotation: 0 });
        assert_eq!(hid_profile(128, 2).base_rotation, 90);
        // Frozen Warframe SE: 320x240 RGB565, pre-rotated 90°.
        let p = hid_profile(58, 0);
        assert_eq!((p.width, p.height, p.base_rotation), (320, 240, 90));
        assert_eq!(p.encoding, Encoding::Rgb565 { big_endian: false, row_px: None });
        assert_eq!(hid_profile(49, 0).encoding, Encoding::Rgb565 { big_endian: true, row_px: None });
        let p = hid_profile(59, 0);
        assert_eq!((p.width, p.height, p.base_rotation), (640, 172, 270));
        assert_eq!(p.encoding, Encoding::Rgb565 { big_endian: false, row_px: Some(176) });
    }

    #[test]
    fn bulk_panels() {
        let p = bulk_profile(17, 0); // AI HydroNous R1
        assert_eq!((p.width, p.height, p.encoding, p.base_rotation), (960, 320, Encoding::Jpeg, 0));
        let p = bulk_profile(64, 0); // Levita Vision
        assert_eq!((p.width, p.height, p.base_rotation), (1600, 720, 180));
        let p = bulk_profile(3, 0); // anything else
        assert_eq!((p.width, p.height, p.encoding), (480, 480, Encoding::Jpeg));
        assert_eq!(bulk_profile(6, 0).base_rotation, 180);
        assert_eq!(bulk_profile(32, 0).encoding, Encoding::Rgb565 { big_endian: true, row_px: None });
        let p = bulk_profile(50, 0);
        assert_eq!((p.width, p.height, p.base_rotation), (320, 240, 90));
    }

    #[test]
    fn rgb565_bytes() {
        let mut img = image::RgbImage::new(2, 1);
        img.put_pixel(0, 0, image::Rgb([255, 0, 0]));
        img.put_pixel(1, 0, image::Rgb([0, 0, 255]));
        assert_eq!(rgb565(&img, false, None), vec![0x00, 0xF8, 0x1F, 0x00]);
        assert_eq!(rgb565(&img, true, None), vec![0xF8, 0x00, 0x00, 0x1F]);
        assert_eq!(rgb565(&img, false, Some(4)).len(), 8);
        assert_eq!(&rgb565(&img, false, Some(4))[2..4], &[0x00, 0xF8], "centred");
    }
}
