//! Turning arbitrary images into frames the panel accepts.

use crate::device::{MAX_JPEG, PanelInfo};
use anyhow::{Result, bail};
use clap::ValueEnum;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{DynamicImage, RgbImage};

#[derive(Debug, Clone, Copy, ValueEnum, Default)]
pub enum Fit {
    /// Fill the screen, cropping the overflow.
    #[default]
    Cover,
    /// Show the whole image, letterboxed in black.
    Contain,
    /// Stretch to the screen, ignoring aspect ratio.
    Stretch,
}

/// How frames are oriented and adjusted before they go over the wire.
#[derive(Debug, Clone, Copy)]
pub struct Output {
    /// Mounting orientation chosen by the user, degrees clockwise (0/90/180/270).
    pub rotation: u32,
    /// 0-100 %, applied in software (the firmware has no known brightness command).
    pub brightness: u8,
}

impl Output {
    /// Size of the canvas callers should draw on, as seen by the viewer.
    pub fn canvas(&self, info: &PanelInfo) -> (u32, u32) {
        if self.rotation % 180 == 90 {
            (info.height, info.width)
        } else {
            (info.width, info.height)
        }
    }

    /// Rotate/dim a canvas-sized image and encode it. Returns (jpeg, w, h).
    pub fn encode(&self, info: &PanelInfo, img: &RgbImage) -> Result<(Vec<u8>, u32, u32)> {
        self.encode_with_quality(info, img, 90)
    }

    /// Like [`encode`](Self::encode) with a starting JPEG quality (1-100); the
    /// quality drops further only if the frame would exceed the panel limit.
    pub fn encode_with_quality(&self, info: &PanelInfo, img: &RgbImage, quality: u8) -> Result<(Vec<u8>, u32, u32)> {
        let wire = (info.base_rotation + 360 - self.rotation % 360) % 360;
        let mut img = match wire {
            90 => imageops::rotate90(img),
            180 => imageops::rotate180(img),
            270 => imageops::rotate270(img),
            _ => img.clone(),
        };
        if self.brightness < 100 {
            let f = self.brightness as u32;
            for p in img.pixels_mut() {
                for c in p.0.iter_mut() {
                    *c = (*c as u32 * f / 100) as u8;
                }
            }
        }
        let (w, h) = img.dimensions();
        let start = quality.clamp(1, 100);
        for q in [start, start.min(80), start.min(70), start.min(60), start.min(50), start.min(40)] {
            let mut out = Vec::with_capacity(200_000);
            JpegEncoder::new_with_quality(&mut out, q).encode_image(&img)?;
            if out.len() < MAX_JPEG {
                return Ok((out, w, h));
            }
        }
        bail!("could not get the JPEG under {MAX_JPEG} bytes");
    }
}

/// Scale an image onto a `w` x `h` canvas.
pub fn fit(img: &DynamicImage, w: u32, h: u32, mode: Fit) -> RgbImage {
    let filter = FilterType::Lanczos3;
    match mode {
        Fit::Stretch => img.resize_exact(w, h, filter).to_rgb8(),
        Fit::Cover => img.resize_to_fill(w, h, filter).to_rgb8(),
        Fit::Contain => {
            let scaled = img.resize(w, h, filter).to_rgb8();
            let mut canvas = RgbImage::new(w, h);
            let x = (w - scaled.width()) / 2;
            let y = (h - scaled.height()) / 2;
            imageops::overlay(&mut canvas, &scaled, x as i64, y as i64);
            canvas
        }
    }
}
