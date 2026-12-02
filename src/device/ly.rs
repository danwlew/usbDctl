//! 9.16" Trofeo Vision (0416:5408 "LY" / 0416:5409 "LY1"), vendor bulk.
//!
//! Handshake: 2048 bytes `02 FF 00.. | [8]=01 | 0...`, reply 512 bytes with
//! [0]=03 [1]=FF [8]=01|02; PM = 64+[20] (LY), SUB = [22]+1.
//! Frame: the raw JPEG split in 512-byte packets (16-byte header + 496 data),
//! written in 4096-byte transfers, followed by a 512-byte ACK read.
//!
//! Needs the WinUSB (or libusbK) driver bound to the device, e.g. via Zadig.

use super::{PID_LY, PID_LY1, Panel, PanelInfo, VID};
use anyhow::{Context, Result, bail};
use rusb::{DeviceHandle, Direction, GlobalContext, TransferType};
use std::thread::sleep;
use std::time::Duration;

const PACKET: usize = 512;
const PACKET_HDR: usize = 16;
const PACKET_DATA: usize = PACKET - PACKET_HDR;
const USB_WRITE: usize = 4096;

pub struct LyPanel {
    handle: DeviceHandle<GlobalContext>,
    ep_out: u8,
    ep_in: u8,
    info: PanelInfo,
    buf: Vec<u8>,
    needs_handshake: bool,
}

impl LyPanel {
    pub fn open(pid: u16) -> Result<Self> {
        let handle = rusb::open_device_with_vid_pid(VID, pid).with_context(|| {
            format!(
                "cannot open USB {VID:04x}:{pid:04x}. Install the WinUSB driver for it with Zadig \
                 (Options > List All Devices) and close TRCC / USBLCDNEW.exe"
            )
        })?;
        let _ = handle.set_active_configuration(1);
        handle
            .claim_interface(0)
            .context("claim interface 0 (device busy - is TRCC running?)")?;

        let (ep_out, ep_in) = find_endpoints(&handle).unwrap_or((
            if pid == PID_LY1 { 0x02 } else { 0x01 },
            0x81,
        ));

        let mut panel = Self {
            handle,
            ep_out,
            ep_in,
            info: PanelInfo {
                name: "Trofeo Vision 9.16\"".into(),
                pid,
                pm: 0,
                sub: 0,
                width: 1920,
                height: 462,
                base_rotation: 180,
                encoding: super::Encoding::Jpeg,
                serial: String::new(),
            },
            buf: Vec::new(),
            needs_handshake: true,
        };
        panel.handshake()?;
        Ok(panel)
    }

    fn handshake(&mut self) -> Result<()> {
        let mut pkt = vec![0u8; 2048];
        pkt[0] = 0x02;
        pkt[1] = 0xFF;
        pkt[8] = 0x01;
        sleep(Duration::from_millis(50));
        self.handle
            .write_bulk(self.ep_out, &pkt, Duration::from_secs(1))
            .context("handshake write")?;
        sleep(Duration::from_millis(200));
        let mut resp = [0u8; PACKET];
        let n = self
            .handle
            .read_bulk(self.ep_in, &mut resp, Duration::from_secs(1))
            .context("handshake read")?;
        let r = &resp[..n];
        if r.len() < 23 || r[0] != 0x03 || r[1] != 0xFF || !(r[8] == 1 || r[8] == 2) {
            bail!("unexpected handshake reply ({n} bytes): {:02x?}", &r[..r.len().min(24)]);
        }
        let (pm, sub) = if self.info.pid == PID_LY {
            let raw = if r[20] <= 3 { 1 } else { r[20] };
            (64u8.wrapping_add(raw), r[22].wrapping_add(1))
        } else {
            (49u8.wrapping_add(r[20]), r[22])
        };
        // PM 65/66 = 1920x462 (Trofeo Vision 9.16"); 68 = 1280x480 and 69 = 1920x440 (beta).
        let p = if matches!(pm, 68 | 69) { super::models::hid_profile(pm, sub) } else { super::models::hid_profile(65, sub) };
        if !matches!(pm, 65 | 66) {
            self.info.name = format!("Thermalright LCD {}x{} (LY, PM {pm}) - beta", p.width, p.height);
        }
        self.info.pm = pm;
        self.info.sub = sub;
        (self.info.width, self.info.height) = (p.width, p.height);
        self.info.base_rotation = p.base_rotation;
        self.needs_handshake = false;
        Ok(())
    }
}

pub(super) fn find_endpoints(h: &DeviceHandle<GlobalContext>) -> Option<(u8, u8)> {
    let cfg = h.device().active_config_descriptor().ok()?;
    let iface = cfg.interfaces().find(|i| i.number() == 0)?;
    let alt = iface.descriptors().next()?;
    let bulk = |dir| {
        alt.endpoint_descriptors()
            .find(|e| e.direction() == dir && e.transfer_type() == TransferType::Bulk)
            .map(|e| e.address())
    };
    Some((bulk(Direction::Out)?, bulk(Direction::In)?))
}

impl Panel for LyPanel {
    fn info(&self) -> &PanelInfo {
        &self.info
    }

    fn send_jpeg(&mut self, jpeg: &[u8], _w: u32, _h: u32) -> Result<()> {
        if self.needs_handshake {
            self.handshake()?;
        }
        let is_ly = self.info.pid == PID_LY;
        let total = jpeg.len();
        // Vendor formula: an exact multiple of 496 still gets an empty tail packet.
        let count = total / PACKET_DATA + 1;
        let padded = if is_ly { count.div_ceil(4) * 4 } else { count };

        let b = &mut self.buf;
        b.clear();
        b.resize(padded * PACKET, 0);
        for i in 0..count {
            let p = &mut b[i * PACKET..(i + 1) * PACKET];
            let start = i * PACKET_DATA;
            let len = if i == count - 1 { total % PACKET_DATA } else { PACKET_DATA };
            p[0] = 0x01;
            p[1] = 0xFF;
            p[2..6].copy_from_slice(&(total as u32).to_le_bytes());
            p[6..8].copy_from_slice(&(len as u16).to_le_bytes());
            p[8] = if is_ly { 0x01 } else { 0x02 };
            p[9..11].copy_from_slice(&(count as u16).to_le_bytes());
            p[11..13].copy_from_slice(&(i as u16).to_le_bytes());
            p[PACKET_HDR..PACKET_HDR + len].copy_from_slice(&jpeg[start..start + len]);
        }

        let timeout = Duration::from_secs(5);
        for chunk in b.chunks(USB_WRITE) {
            self.handle
                .write_bulk(self.ep_out, chunk, timeout)
                .context("frame write (device unplugged?)")?;
        }

        let mut ack = [0u8; PACKET];
        let ack_len = if is_ly { PACKET } else { PACKET - 1 };
        if let Err(e) = self
            .handle
            .read_bulk(self.ep_in, &mut ack[..ack_len], Duration::from_secs(1))
        {
            // TRCC re-handshakes when the ACK does not arrive.
            self.needs_handshake = true;
            if e != rusb::Error::Timeout {
                return Err(e).context("frame ACK read");
            }
        }
        Ok(())
    }
}

impl Drop for LyPanel {
    fn drop(&mut self) {
        let _ = self.handle.release_interface(0);
    }
}
