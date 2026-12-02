//! Połączenie z ekranem przez HID (biblioteka hidapi).

use crate::protocol::{product_name, VENDOR_ID};
use hidapi::{HidApi, HidDevice};

pub struct FoundDevice {
    pub product_id: u16,
    pub name: &'static str,
    pub path: String,
}

pub fn find_devices(api: &HidApi) -> Vec<FoundDevice> {
    api.device_list()
        .filter(|d| d.vendor_id() == VENDOR_ID)
        .filter_map(|d| {
            product_name(d.product_id()).map(|name| FoundDevice {
                product_id: d.product_id(),
                name,
                path: d.path().to_string_lossy().into_owned(),
            })
        })
        .collect()
}

pub struct Display {
    api: Option<HidApi>,
    dev: Option<HidDevice>,
    pub label: String,
}

impl Display {
    pub fn new() -> Self {
        Display { api: None, dev: None, label: String::new() }
    }

    fn open(&mut self) -> Result<(), String> {
        let api = match &mut self.api {
            Some(api) => {
                api.refresh_devices().map_err(|e| e.to_string())?;
                api
            }
            None => self.api.insert(HidApi::new().map_err(|e| format!("HID: {e}"))?),
        };
        let found: Vec<_> = api
            .device_list()
            .filter(|d| d.vendor_id() == VENDOR_ID && product_name(d.product_id()).is_some())
            .map(|d| (d.product_id(), d.path().to_owned()))
            .collect();
        if found.is_empty() {
            return Err("nie znaleziono ekranu DeepCool (VID 3633) — czy kabel USB obudowy \
                        jest podłączony do złącza na płycie głównej?"
                .into());
        }
        let mut errors = Vec::new();
        // urządzenie może mieć kilka interfejsów; bierzemy pierwszy działający
        for (pid, path) in found {
            match api.open_path(&path) {
                Ok(dev) => {
                    self.dev = Some(dev);
                    self.label = format!("{} ({pid:04x})", product_name(pid).unwrap_or("?"));
                    return Ok(());
                }
                Err(e) => errors.push(e.to_string()),
            }
        }
        Err(format!("nie można otworzyć ekranu (zajęty przez program DeepCool?): {}", errors.join("; ")))
    }

    pub fn write(&mut self, packet: &[u8]) -> Result<(), String> {
        if self.dev.is_none() {
            self.open()?;
        }
        let res = self.dev.as_ref().map(|d| d.write(packet));
        match res {
            Some(Ok(_)) => Ok(()),
            Some(Err(e)) => {
                self.dev = None;
                Err(format!("zapis do ekranu nieudany (urządzenie odłączone?): {e}"))
            }
            None => Err("brak urządzenia".into()),
        }
    }
}

impl Default for Display {
    fn default() -> Self {
        Self::new()
    }
}
