//! USB drivers for Thermalright Trofeo Vision LCD panels.
//!
//! Two protocols exist (reverse-engineered by the trcc-linux project from
//! TRCC's `USBLCDNEW.dll`):
//! * 6.86" 1280x480 — VID 0416 / PID 5302, HID class ("HID Type 2").
//! * 9.16" 1920x462 — VID 0416 / PID 5408 (LY) or 5409 (LY1), vendor bulk.
//!
//! Both take a baseline JPEG under 450 000 bytes per frame and fall back to
//! their boot logo when frames stop arriving, so callers must keep resending.
//!
//! Beta (from public protocol notes, untested on hardware): other panels on
//! 0416:5302 (resolution and pixel format from the PM byte, see [`models`]),
//! "ChiZhu" bulk panels 87AD:70DB ([`bulk`]) and F5 panels 0416:5406 /
//! 0418:5303 / 0418:5304 ([`f5`]). Panels that take raw RGB565 get our JPEG
//! decoded and converted by their driver.

mod bulk;
mod f5;
mod hid;
mod ly;
pub mod models;

pub use models::Encoding;

use anyhow::{Result, bail};
use std::time::Duration;

pub const VID: u16 = 0x0416;
pub const PID_HID: u16 = 0x5302;
pub const PID_LY: u16 = 0x5408;
pub const PID_LY1: u16 = 0x5409;

/// Largest JPEG the firmware accepts; bigger frames are silently dropped.
pub const MAX_JPEG: usize = 450_000;

#[derive(Debug, Clone)]
pub struct PanelInfo {
    pub name: String,
    pub pid: u16,
    /// Panel-model byte from the handshake.
    pub pm: u8,
    /// Sub-model byte from the handshake.
    pub sub: u8,
    pub width: u32,
    pub height: u32,
    /// Rotation (degrees clockwise) the firmware expects frames to be
    /// pre-rotated by, before the user's own orientation is applied.
    pub base_rotation: u32,
    /// What the panel takes (our frames are JPEG; RGB565 panels convert them).
    pub encoding: Encoding,
    pub serial: String,
}

impl PanelInfo {
    /// How often to resend a frame even when nothing changed.
    pub fn keepalive(&self) -> Duration {
        match self.pid {
            PID_HID => Duration::from_millis(1000),
            // ChiZhu bulk panels show their logo ~2 s after the last frame.
            bulk::PID => Duration::from_millis(150),
            _ => Duration::from_millis(500),
        }
    }
}

pub trait Panel {
    fn info(&self) -> &PanelInfo;
    /// Send one JPEG frame (must start with FF D8 and be < MAX_JPEG bytes).
    /// `width`/`height` are the JPEG dimensions.
    fn send_jpeg(&mut self, jpeg: &[u8], width: u32, height: u32) -> Result<()>;
}

/// A matching device seen on the bus (not yet opened).
#[derive(Debug, Clone)]
pub struct Found {
    pub vid: u16,
    pub pid: u16,
    pub description: String,
}

/// List supported panels currently plugged in.
pub fn scan() -> Vec<Found> {
    let mut out = Vec::new();
    if let Ok(api) = hidapi::HidApi::new() {
        for d in api.device_list() {
            if d.vendor_id() == VID && d.product_id() == PID_HID {
                out.push(Found {
                    vid: VID,
                    pid: PID_HID,
                    description: format!(
                        "Trofeo Vision 6.86\" (HID {:04x}:{:04x}) {}",
                        VID,
                        PID_HID,
                        d.product_string().unwrap_or("")
                    ),
                });
            }
        }
    }
    if let Ok(devs) = rusb::devices() {
        for d in devs.iter() {
            if let Ok(desc) = d.device_descriptor() {
                if desc.vendor_id() == VID
                    && (desc.product_id() == PID_LY || desc.product_id() == PID_LY1)
                {
                    out.push(Found {
                        vid: VID,
                        pid: desc.product_id(),
                        description: format!(
                            "Trofeo Vision 9.16\" (bulk {:04x}:{:04x}, bus {} addr {})",
                            VID,
                            desc.product_id(),
                            d.bus_number(),
                            d.address()
                        ),
                    });
                }
                let id = (desc.vendor_id(), desc.product_id());
                let place = format!("bus {} addr {}", d.bus_number(), d.address());
                if id == (bulk::VID, bulk::PID) {
                    out.push(Found {
                        vid: id.0,
                        pid: id.1,
                        description: format!("Thermalright LCD (bulk {:04x}:{:04x}, {place}) - beta", id.0, id.1),
                    });
                }
                if f5::IDS.contains(&id) {
                    out.push(Found {
                        vid: id.0,
                        pid: id.1,
                        description: format!("Thermalright LCD (F5 {:04x}:{:04x}, {place}) - beta", id.0, id.1),
                    });
                }
            }
        }
    }
    // hidapi on Windows lists one entry per HID collection; keep the first.
    out.dedup_by(|a, b| a.pid == b.pid && a.pid == PID_HID);
    out
}

/// Open and handshake the first supported panel found.
pub fn open_first() -> Result<Box<dyn Panel>> {
    let found = scan();
    let Some(first) = found.first() else {
        bail!(
            "no Thermalright panel found (beta too: 87ad:70db, 0416:5406, 0418:5303/5304; looking for USB {VID:04x}:{PID_HID:04x}, \
             {VID:04x}:{PID_LY:04x} or {VID:04x}:{PID_LY1:04x}). Is it plugged in?"
        );
    };
    match (first.vid, first.pid) {
        (VID, PID_HID) => Ok(Box::new(hid::HidPanel::open()?)),
        (VID, PID_LY | PID_LY1) => Ok(Box::new(ly::LyPanel::open(first.pid)?)),
        (bulk::VID, bulk::PID) => Ok(Box::new(bulk::BulkPanel::open()?)),
        (vid, pid) => Ok(Box::new(f5::F5Panel::open(vid, pid)?)),
    }
}
