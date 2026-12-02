//! Połączenie z ekranem przez HID (biblioteka hidapi).

use super::families::{self, Family, Model, Opts};
use super::protocol::{Mode, Readings};
use hidapi::{HidApi, HidDevice};

/// Error text when no display is plugged in (the loop treats it as "absent", not as a failure).
pub const NOT_FOUND: &str = "no DeepCool DIGITAL display found - is the USB cable plugged into a motherboard header?";

pub struct FoundDevice {
    pub vendor_id: u16,
    pub product_id: u16,
    pub name: &'static str,
    pub beta: bool,
    pub path: String,
}

pub fn find_devices(api: &HidApi) -> Vec<FoundDevice> {
    let mut out: Vec<FoundDevice> = api
        .device_list()
        .filter_map(|d| {
            families::model(d.vendor_id(), d.product_id()).map(|m| FoundDevice {
                vendor_id: m.vid,
                product_id: m.pid,
                name: m.name,
                beta: m.family.beta(),
                path: d.path().to_string_lossy().into_owned(),
            })
        })
        .collect();
    // one entry per device, not per HID collection
    out.dedup_by(|a, b| (a.vendor_id, a.product_id) == (b.vendor_id, b.product_id));
    out
}

pub struct Display {
    api: Option<HidApi>,
    dev: Option<HidDevice>,
    family: Family,
    /// The device's reports carry an ID byte; otherwise byte 0 is sent as 0 (hidapi drops it).
    report_ids: bool,
    pub label: String,
    pub beta: bool,
}

impl Display {
    pub fn new() -> Self {
        Display { api: None, dev: None, family: Family::ChGen2, report_ids: true, label: String::new(), beta: false }
    }

    fn open(&mut self) -> Result<(), String> {
        let api = match &mut self.api {
            Some(api) => {
                api.refresh_devices().map_err(|e| e.to_string())?;
                api
            }
            None => self.api.insert(HidApi::new().map_err(|e| format!("HID: {e}"))?),
        };
        let found: Vec<(&'static Model, std::ffi::CString)> = api
            .device_list()
            .filter_map(|d| families::model(d.vendor_id(), d.product_id()).map(|m| (m, d.path().to_owned())))
            .collect();
        if found.is_empty() {
            return Err(NOT_FOUND.into());
        }
        let mut errors = Vec::new();
        // urządzenie może mieć kilka interfejsów; bierzemy pierwszy działający
        for (m, path) in found {
            match api.open_path(&path) {
                Ok(dev) => {
                    let mut desc = [0u8; 4096];
                    self.report_ids = match dev.get_report_descriptor(&mut desc) {
                        Ok(n) if n > 0 => families::has_report_ids(&desc[..n]),
                        // AK "SE" models send without a report ID; they name themselves e.g. "A400"
                        _ => !(m.family == Family::Ak
                            && dev.get_product_string().ok().flatten().is_some_and(|s| !s.starts_with("AK"))),
                    };
                    self.family = m.family;
                    self.beta = m.family.beta();
                    let beta = if self.beta { " - beta" } else { "" };
                    self.label = format!("{} ({:04x}:{:04x}){beta}", m.name, m.vid, m.pid);
                    self.dev = Some(dev);
                    for p in families::init_packets(m.family) {
                        self.raw_write(&p)?;
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                    return Ok(());
                }
                Err(e) => errors.push(e.to_string()),
            }
        }
        Err(format!("cannot open the DeepCool display (is DeepCool software running?): {}", errors.join("; ")))
    }

    /// Frame a packet for hidapi: byte 0 is the report ID (or 0 when the device has none).
    fn frame(&self, packet: &[u8]) -> Vec<u8> {
        if self.family == Family::Ch510 {
            // ASCII line, UNVERIFIED framing: behind a 0 (no report IDs) or report ID 16
            let mut v = vec![if self.report_ids { families::REPORT_ID } else { 0 }];
            v.extend_from_slice(packet);
            return v;
        }
        let mut v = packet.to_vec();
        if !self.report_ids {
            v[0] = 0;
        }
        v
    }

    fn raw_write(&mut self, packet: &[u8]) -> Result<(), String> {
        let framed = self.frame(packet);
        let res = self.dev.as_ref().map(|d| d.write(&framed));
        match res {
            Some(Ok(_)) => Ok(()),
            Some(Err(e)) => {
                self.dev = None;
                Err(format!("writing to the DeepCool display failed (unplugged?): {e}"))
            }
            None => Err("no device".into()),
        }
    }

    /// Show one mode with these readings (opens the display when needed).
    pub fn send(&mut self, mode: Mode, r: &Readings, o: Opts) -> Result<(), String> {
        if self.dev.is_none() {
            self.open()?;
        }
        let packet = families::build(self.family, mode, r, o);
        self.raw_write(&packet)
    }

    /// Send a ready packet as is (diagnostics; opens the display when needed).
    pub fn write(&mut self, packet: &[u8]) -> Result<(), String> {
        if self.dev.is_none() {
            self.open()?;
        }
        self.raw_write(packet)
    }

    /// The packet the open display gets for this mode (CH gen2 when none is open).
    pub fn packet(&self, mode: Mode, r: &Readings, o: Opts) -> Vec<u8> {
        self.frame(&families::build(self.family, mode, r, o))
    }
}

impl Default for Display {
    fn default() -> Self {
        Self::new()
    }
}
