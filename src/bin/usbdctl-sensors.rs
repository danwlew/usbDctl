//! usbdctl-sensors.exe - the elevated helper: CPU temperature and package power through
//! the PawnIO driver (for computers without LibreHardwareMonitor), and game FPS from
//! PresentMon with GPU tracking (GPU busy needs administrator rights). Started with
//! administrator rights by a Task Scheduler task (set up in the app), answers only on
//! 127.0.0.1:8086.
//! Log: usbdctl-sensors.log next to the exe.
#![windows_subsystem = "windows"]

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use usbdctl::exe_dir;
use usbdctl::helper::{self, Sample};
use usbdctl::pawnio::CpuSensor;

static LOG: Mutex<Option<File>> = Mutex::new(None);
/// Set when the app asked us to end; the reading thread then leaves PresentMon off.
static STOPPING: AtomicBool = AtomicBool::new(false);

fn log(msg: &str) {
    let line = format!("{} {msg}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    if let Some(f) = LOG.lock().unwrap().as_mut() {
        let _ = writeln!(f, "{line}");
    }
}

fn main() {
    let path = exe_dir().join("usbdctl-sensors.log");
    // Start over once the log passes 1 MB.
    let big = std::fs::metadata(&path).map(|m| m.len() > 1_000_000).unwrap_or(false);
    *LOG.lock().unwrap() = OpenOptions::new().create(true).append(!big).write(true).truncate(big).open(&path).ok();

    let mut sensor: Option<CpuSensor> = None;
    let mut retry_at = Instant::now();
    let mut last_err = String::new();
    let res = helper::serve(move || {
        // Game FPS with GPU busy, when game FPS is on in config.toml next to us.
        let cfg = usbdctl::config::Config::load(&exe_dir().join("config.toml")).ok();
        let on = cfg.as_ref().is_some_and(|c| c.game_fps) && !STOPPING.load(Ordering::SeqCst);
        usbdctl::fps::ensure_with(on, cfg.as_ref().map_or("", |c| c.presentmon.as_str()), true);
        let fps_running = on && usbdctl::fps::status().running;
        let fps = if fps_running { usbdctl::fps::snapshot() } else { None };
        let game = |s: Sample| Sample { fps_running, fps: fps.clone(), ..s };

        if sensor.is_none() && Instant::now() >= retry_at {
            match CpuSensor::open() {
                Ok(s) => {
                    log(&format!("PawnIO: reading the CPU ({:?})", s.vendor()));
                    sensor = Some(s);
                    last_err.clear();
                }
                Err(e) => {
                    if e != last_err {
                        log(&format!("PawnIO: {e}"));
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
                    log(&format!("PawnIO: {e}"));
                    sensor = None; // open again on the next try
                    retry_at = Instant::now() + Duration::from_secs(5);
                }
                game(Sample { cpu_temp: temp.ok(), cpu_power: power.ok().flatten(), error: err, ..Default::default() })
            }
            None => game(Sample { error: Some(last_err.clone()), ..Default::default() }),
        }
    });
    match res {
        Ok(()) => {
            // Graceful end, asked by the app: stop PresentMon (our child) and exit.
            STOPPING.store(true, Ordering::SeqCst);
            usbdctl::fps::ensure_with(false, "", true);
            log("stopped by the app");
        }
        Err(e) => log(&e),
    }
}
