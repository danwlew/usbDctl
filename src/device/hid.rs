//! 6.86" Trofeo Vision (0416:5302), "HID Type 2" protocol.
//!
//! Handshake: 512 bytes `DA DB DC DD | 00*8 | 01 00 00 00 | 0...`, reply has
//! the same magic, PM at [5], SUB at [4], serial at [20..36] when [16]==0x10.
//! Frame: 20-byte LE header + JPEG, zero-padded to a multiple of 512, written
//! as consecutive 512-byte output reports (one big write leaves the panel on
//! its boot logo).

use super::{PID_HID, Panel, PanelInfo, VID};
use anyhow::{Context, Result, bail};
use hidapi::{HidApi, HidDevice};
use std::thread::sleep;
use std::time::Duration;

const MAGIC: [u8; 4] = [0xDA, 0xDB, 0xDC, 0xDD];
const REPORT: usize = 512;

pub struct HidPanel {
    dev: HidDevice,
    info: PanelInfo,
    buf: Vec<u8>,
}

impl HidPanel {
    pub fn open() -> Result<Self> {
        let mut last_err = None;
        // Some firmware re-enumerates right after the init packet; retry.
        for attempt in 0..3 {
            if attempt > 0 {
                sleep(Duration::from_millis(500));
            }
            match Self::try_open() {
                Ok(p) => return Ok(p),
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap())
    }

    fn try_open() -> Result<Self> {
        let api = HidApi::new().context("hidapi init")?;
        let dev = api.open(VID, PID_HID).context(
            "cannot open the 6.86\" panel over HID - close TRCC / USBLCDNEW.exe if it is running",
        )?;

        let mut init = vec![0u8; REPORT + 1]; // [0] = report ID 0
        init[1..5].copy_from_slice(&MAGIC);
        init[13] = 0x01;
        sleep(Duration::from_millis(50));
        dev.write(&init).context("handshake write")?;
        sleep(Duration::from_millis(200));

        let mut resp = vec![0u8; REPORT + 1];
        let n = dev.read_timeout(&mut resp, 5000).context("handshake read")?;
        let mut r = &resp[..n];
        // Some backends keep the report-ID byte in front.
        if r.len() > 4 && r[0] == 0 && r[1..5] == MAGIC {
            r = &r[1..];
        }
        if r.len() < 6 || r[..4] != MAGIC {
            bail!("unexpected handshake reply ({n} bytes): {:02x?}", &r[..r.len().min(24)]);
        }
        if r.len() >= 20 && r[12] != 0x01 {
            bail!("handshake reply rejected: byte[12]={:#04x}", r[12]);
        }
        let sub = r[4];
        let pm = r[5];
        let serial = if r.len() >= 36 && r[16] == 0x10 {
            r[20..36].iter().map(|b| format!("{b:02X}")).collect()
        } else {
            String::new()
        };
        // PM 128 = Trofeo Vision 6.86"; other PMs (Frozen Warframe SE, Assassin Spirit
        // 120 Vision, ...) from TRCC's model table - beta.
        let p = super::models::hid_profile(pm, sub);
        let name = if pm == 128 {
            "Trofeo Vision 6.86\"".to_string()
        } else {
            format!("Thermalright LCD {}x{} (HID, PM {pm}) - beta", p.width, p.height)
        };
        let info = PanelInfo {
            name,
            pid: PID_HID,
            pm,
            sub,
            width: p.width,
            height: p.height,
            base_rotation: p.base_rotation,
            encoding: p.encoding,
            serial,
        };
        Ok(Self { dev, info, buf: Vec::new() })
    }
}

impl Panel for HidPanel {
    fn info(&self) -> &PanelInfo {
        &self.info
    }

    fn send_jpeg(&mut self, jpeg: &[u8], width: u32, height: u32) -> Result<()> {
        // RGB565 panels (beta): our JPEG decoded to raw pixels, format 1.
        let converted;
        let (payload, width, height, format) = match self.info.encoding {
            super::Encoding::Jpeg => (jpeg, width, height, 0u8),
            super::Encoding::Rgb565 { big_endian, row_px } => {
                let (px, w, h) = super::models::jpeg_to_rgb565(jpeg, big_endian, row_px)?;
                converted = px;
                (converted.as_slice(), w, h, 1)
            }
        };
        let b = &mut self.buf;
        b.clear();
        b.extend_from_slice(&MAGIC);
        b.extend_from_slice(&[0x02, 0x00]); // cmd = PICTURE
        b.extend_from_slice(&[format, 0x00]); // 0 = JPEG, 1 = RGB565
        b.extend_from_slice(&(width as u16).to_le_bytes());
        b.extend_from_slice(&(height as u16).to_le_bytes());
        b.extend_from_slice(&[0x02, 0x00, 0x00, 0x00]);
        b.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        b.extend_from_slice(payload);
        b.resize(b.len().div_ceil(REPORT) * REPORT, 0);

        let mut report = [0u8; REPORT + 1];
        for chunk in b.chunks(REPORT) {
            report[1..].copy_from_slice(chunk);
            let n = self.dev.write(&report).context("frame write (device unplugged?)")?;
            if n < REPORT {
                bail!("short HID write: {n} of {} bytes", REPORT + 1);
            }
        }
        sleep(Duration::from_millis(1));
        Ok(())
    }
}
