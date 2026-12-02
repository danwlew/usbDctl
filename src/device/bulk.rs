//! Beta: Thermalright "ChiZhu" LCDs on raw bulk USB 87AD:70DB (Grand Vision,
//! Mjolnir / Hyper / Peerless Vision 360, Wonder Vision Pro, Frozen Warframe Pro,
//! Phantom Spirit 120 Vision EVO, Levita Vision, AI HydroNous R1, ...).
//!
//! Handshake: 64 bytes `12 34 56 78 | 0.. | [56]=01`, reply up to 1024 bytes with
//! PM at [24] and SUB at [36]. Frame: 64-byte little-endian header (magic, cmd
//! 2 = JPEG / 3 = RGB565, width, height, [56]=2, [60]=length) and the payload in
//! 16 KiB writes, a zero-length packet when the total is a multiple of 512. The
//! panel falls back to its logo ~2 s after the last frame.
//!
//! From the public protocol notes of thermalright-trcc-linux, re-implemented;
//! untested on hardware. Needs the WinUSB driver (Zadig), like the 9.16" panel.

use super::models::{self, Encoding};
use super::{Panel, PanelInfo};
use anyhow::{Context, Result, bail};
use rusb::{DeviceHandle, GlobalContext};
use std::thread::sleep;
use std::time::Duration;

pub const VID: u16 = 0x87AD;
pub const PID: u16 = 0x70DB;
const MAGIC: [u8; 4] = [0x12, 0x34, 0x56, 0x78];
const CHUNK: usize = 16 * 1024;

pub struct BulkPanel {
    handle: DeviceHandle<GlobalContext>,
    ep_out: u8,
    info: PanelInfo,
    buf: Vec<u8>,
}

impl BulkPanel {
    pub fn open() -> Result<Self> {
        let handle = rusb::open_device_with_vid_pid(VID, PID).with_context(|| {
            format!(
                "cannot open USB {VID:04x}:{PID:04x}. Install the WinUSB driver for it with Zadig \
                 (Options > List All Devices) and close TRCC"
            )
        })?;
        let _ = handle.set_active_configuration(1);
        handle.claim_interface(0).context("claim interface 0 (device busy - is TRCC running?)")?;
        let (ep_out, ep_in) = super::ly::find_endpoints(&handle).unwrap_or((0x01, 0x81));

        let mut last = None;
        for attempt in 0..3 {
            if attempt > 0 {
                sleep(Duration::from_millis(500));
            }
            match handshake(&handle, ep_out, ep_in) {
                Ok((pm, sub)) => {
                    let p = models::bulk_profile(pm, sub);
                    let info = PanelInfo {
                        name: format!("Thermalright LCD {}x{} (87ad:70db, PM {pm}) - beta", p.width, p.height),
                        pid: PID,
                        pm,
                        sub,
                        width: p.width,
                        height: p.height,
                        base_rotation: p.base_rotation,
                        encoding: p.encoding,
                        serial: String::new(),
                    };
                    return Ok(Self { handle, ep_out, info, buf: Vec::new() });
                }
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap())
    }
}

fn handshake(h: &DeviceHandle<GlobalContext>, ep_out: u8, ep_in: u8) -> Result<(u8, u8)> {
    let mut pkt = [0u8; 64];
    pkt[..4].copy_from_slice(&MAGIC);
    pkt[56] = 0x01;
    sleep(Duration::from_millis(50));
    h.write_bulk(ep_out, &pkt, Duration::from_secs(1)).context("handshake write")?;
    sleep(Duration::from_millis(200));
    let mut resp = [0u8; 1024];
    let n = h.read_bulk(ep_in, &mut resp, Duration::from_secs(1)).context("handshake read")?;
    if n < 41 || resp[24] == 0 {
        bail!("unexpected handshake reply ({n} bytes): {:02x?}", &resp[..n.min(48)]);
    }
    Ok((resp[24], resp[36]))
}

/// The 64-byte frame header.
pub fn header(rgb565: bool, w: u32, h: u32, len: usize) -> [u8; 64] {
    let mut d = [0u8; 64];
    d[..4].copy_from_slice(&MAGIC);
    d[4..8].copy_from_slice(&(if rgb565 { 3u32 } else { 2 }).to_le_bytes());
    d[8..12].copy_from_slice(&w.to_le_bytes());
    d[12..16].copy_from_slice(&h.to_le_bytes());
    d[56..60].copy_from_slice(&2u32.to_le_bytes());
    d[60..64].copy_from_slice(&(len as u32).to_le_bytes());
    d
}

impl Panel for BulkPanel {
    fn info(&self) -> &PanelInfo {
        &self.info
    }

    fn send_jpeg(&mut self, jpeg: &[u8], width: u32, height: u32) -> Result<()> {
        let converted;
        let (payload, w, h, raw) = match self.info.encoding {
            Encoding::Jpeg => (jpeg, width, height, false),
            Encoding::Rgb565 { big_endian, row_px } => {
                let (px, w, h) = models::jpeg_to_rgb565(jpeg, big_endian, row_px)?;
                converted = px;
                (converted.as_slice(), w, h, true)
            }
        };
        let b = &mut self.buf;
        b.clear();
        b.extend_from_slice(&header(raw, w, h, payload.len()));
        b.extend_from_slice(payload);
        let timeout = Duration::from_secs(5);
        for chunk in b.chunks(CHUNK) {
            self.handle.write_bulk(self.ep_out, chunk, timeout).context("frame write (device unplugged?)")?;
        }
        if b.len() % 512 == 0 {
            let _ = self.handle.write_bulk(self.ep_out, &[], timeout);
        }
        sleep(Duration::from_millis(15));
        Ok(())
    }
}

impl Drop for BulkPanel {
    fn drop(&mut self) {
        let _ = self.handle.release_interface(0);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn header_layout() {
        let h = super::header(false, 960, 320, 12345);
        assert_eq!(&h[..8], &[0x12, 0x34, 0x56, 0x78, 2, 0, 0, 0]);
        assert_eq!(&h[8..16], &[0xC0, 3, 0, 0, 0x40, 1, 0, 0]);
        assert_eq!((h[56], u32::from_le_bytes(h[60..64].try_into().unwrap())), (2, 12345));
        assert_eq!(super::header(true, 1, 1, 0)[4], 3);
    }
}
