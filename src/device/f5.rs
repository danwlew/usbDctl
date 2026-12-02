//! Beta: Thermalright LCDs with the "F5" bulk protocol: 0416:5406 (Elite Vision
//! 360 ARGB, Frozen Warframe 360 Pro, LC1/LC2/LC3/LC5), 0418:5303 and 0418:5304.
//!
//! Handshake: 1040 bytes `F5 00 01 00 BC FF B6 C8 | 00 00 00 00 | 00 04 00 00 | 0*1024`,
//! reply [0] = 0x36 (320x240) / 0x65 / 0x66 (320x320), serial at [10..14].
//! Frame: `F5 01 01 00 BC FF B6 C8 | 0 | length` + raw RGB565 in one write,
//! then a 16-byte ACK.
//!
//! From the public protocol notes of thermalright-trcc-linux, re-implemented;
//! untested on hardware. Needs the WinUSB driver (Zadig).

use super::models::{self, Encoding};
use super::{Panel, PanelInfo};
use anyhow::{Context, Result, bail};
use rusb::{DeviceHandle, GlobalContext};
use std::thread::sleep;
use std::time::Duration;

pub const IDS: [(u16, u16); 3] = [(0x0416, 0x5406), (0x0418, 0x5303), (0x0418, 0x5304)];
const SIG: [u8; 4] = [0xBC, 0xFF, 0xB6, 0xC8];

pub struct F5Panel {
    handle: DeviceHandle<GlobalContext>,
    ep_out: u8,
    ep_in: u8,
    info: PanelInfo,
    buf: Vec<u8>,
}

impl F5Panel {
    pub fn open(vid: u16, pid: u16) -> Result<Self> {
        let handle = rusb::open_device_with_vid_pid(vid, pid).with_context(|| {
            format!(
                "cannot open USB {vid:04x}:{pid:04x}. Install the WinUSB driver for it with Zadig \
                 (Options > List All Devices) and close TRCC"
            )
        })?;
        let (ep_out, ep_in) = super::ly::find_endpoints(&handle).unwrap_or((0x02, 0x81));
        let mut last = None;
        for attempt in 0..3 {
            if attempt > 0 {
                sleep(Duration::from_millis(500));
            }
            // TRCC configures and claims before every handshake attempt.
            let _ = handle.set_active_configuration(1);
            let _ = handle.claim_interface(0);
            sleep(Duration::from_millis(50));
            match handshake(&handle, ep_out, ep_in) {
                Ok((code, serial)) => {
                    let (w, h, big_endian) = match code {
                        0x36 => (320, 240, false),
                        _ => (320, 320, true),
                    };
                    let info = PanelInfo {
                        name: format!("Thermalright LCD {w}x{h} ({vid:04x}:{pid:04x}, F5) - beta"),
                        pid,
                        pm: code.wrapping_sub(1),
                        sub: 0,
                        width: w,
                        height: h,
                        base_rotation: models::base_rotation(w, h, false, 0),
                        encoding: Encoding::Rgb565 { big_endian, row_px: None },
                        serial,
                    };
                    return Ok(Self { handle, ep_out, ep_in, info, buf: Vec::new() });
                }
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap())
    }
}

fn handshake(h: &DeviceHandle<GlobalContext>, ep_out: u8, ep_in: u8) -> Result<(u8, String)> {
    let mut pkt = vec![0u8; 1040];
    pkt[..4].copy_from_slice(&[0xF5, 0x00, 0x01, 0x00]);
    pkt[4..8].copy_from_slice(&SIG);
    pkt[12..16].copy_from_slice(&1024u32.to_le_bytes());
    h.write_bulk(ep_out, &pkt, Duration::from_secs(1)).context("handshake write")?;
    let mut resp = [0u8; 1024];
    let n = h.read_bulk(ep_in, &mut resp, Duration::from_secs(1)).context("handshake read")?;
    if n < 14 || ![0x36, 0x65, 0x66].contains(&resp[0]) {
        bail!("unexpected handshake reply ({n} bytes): {:02x?}", &resp[..n.min(16)]);
    }
    Ok((resp[0], resp[10..14].iter().map(|b| format!("{b:02X}")).collect()))
}

impl Panel for F5Panel {
    fn info(&self) -> &PanelInfo {
        &self.info
    }

    fn send_jpeg(&mut self, jpeg: &[u8], _w: u32, _h: u32) -> Result<()> {
        let Encoding::Rgb565 { big_endian, row_px } = self.info.encoding else { unreachable!() };
        let (px, _, _) = models::jpeg_to_rgb565(jpeg, big_endian, row_px)?;
        let len = (self.info.width * self.info.height * 2) as usize;
        let b = &mut self.buf;
        b.clear();
        b.extend_from_slice(&[0xF5, 0x01, 0x01, 0x00]);
        b.extend_from_slice(&SIG);
        b.extend_from_slice(&[0; 4]);
        b.extend_from_slice(&(len as u32).to_le_bytes());
        b.extend_from_slice(&px[..px.len().min(len)]);
        b.resize(16 + len, 0);
        self.handle.write_bulk(self.ep_out, b, Duration::from_secs(5)).context("frame write (device unplugged?)")?;
        let mut ack = [0u8; 16];
        let _ = self.handle.read_bulk(self.ep_in, &mut ack, Duration::from_millis(100));
        Ok(())
    }
}

impl Drop for F5Panel {
    fn drop(&mut self) {
        let _ = self.handle.release_interface(0);
    }
}
