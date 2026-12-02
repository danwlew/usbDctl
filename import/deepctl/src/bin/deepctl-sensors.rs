//! deepctl-sensors.exe — pomocnik trybu zapasowego: temperatura i moc CPU przez PawnIO.
//! Uruchamiany z uprawnieniami administratora przez zadanie Harmonogramu („deepctl czujniki CPU”),
//! odpowiada tylko na 127.0.0.1:8086. Dziennik: deepctl-sensors.log obok exe.
#![windows_subsystem = "windows"]

use deepctl::helper::{self, Sample};
use deepctl::pawnio::CpuSensor;
use deepctl::{error, exe_dir, info, log_to_file};
use std::time::{Duration, Instant};

fn main() {
    let _ = log_to_file(&exe_dir().join("deepctl-sensors.log"));
    let mut sensor: Option<CpuSensor> = None;
    let mut retry_at = Instant::now();
    let mut last_err = String::new();
    let res = helper::serve(move || {
        if sensor.is_none() && Instant::now() >= retry_at {
            match CpuSensor::open() {
                Ok(s) => {
                    info!("PawnIO: odczyt CPU działa ({:?})", s.vendor());
                    sensor = Some(s);
                    last_err.clear();
                }
                Err(e) => {
                    if e != last_err {
                        error!("PawnIO: {e}");
                        last_err = e;
                    }
                    retry_at = Instant::now() + Duration::from_secs(30);
                }
            }
        }
        match sensor.as_mut() {
            Some(s) => {
                let temp = s.temperature();
                let power = s.power();
                let err = temp.as_ref().err().or(power.as_ref().err()).cloned();
                if let Some(e) = &err {
                    error!("PawnIO: {e}");
                    sensor = None; // otwórz ponownie przy następnej próbie
                    retry_at = Instant::now() + Duration::from_secs(5);
                }
                Sample { cpu_temp: temp.ok(), cpu_power: power.ok().flatten(), error: err }
            }
            None => Sample { error: Some(last_err.clone()), ..Default::default() },
        }
    });
    if let Err(e) = res {
        error!("{e}");
    }
}
