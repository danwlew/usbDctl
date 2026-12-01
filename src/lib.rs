//! Sterowanie ekranem DeepCool CH270 DIGITAL z auto-rotacją trybów.

pub mod config;
pub mod device;
pub mod helper;
pub mod icon;
pub mod lhm;
pub mod pawnio;
pub mod protocol;
pub mod rotation;
pub mod sensors;
pub mod task;

use config::Config;
use device::Display;
use protocol::{build_packet, Readings};
use rotation::Rotator;
use sensors::{make_source, Source};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

// ---------- dziennik ----------

static LOG_FILE: Mutex<Option<File>> = Mutex::new(None);

/// Kieruje dziennik do pliku (dla wersji bez okna). Plik > 1 MB zaczyna się od nowa.
pub fn log_to_file(path: &Path) -> std::io::Result<()> {
    let big = std::fs::metadata(path).map(|m| m.len() > 1_000_000).unwrap_or(false);
    let f = OpenOptions::new().create(true).append(!big).write(true).truncate(big).open(path)?;
    *LOG_FILE.lock().unwrap() = Some(f);
    Ok(())
}

static LAST_LOG: Mutex<String> = Mutex::new(String::new());
static DISPLAY_CONNECTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Czy pętla sterowania właśnie wysyła dane na ekran.
pub fn display_connected() -> bool {
    DISPLAY_CONNECTED.load(std::sync::atomic::Ordering::Relaxed)
}

fn set_connected(on: bool) {
    DISPLAY_CONNECTED.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Ostatni komunikat dziennika (bez znacznika czasu) — do pokazania w oknie.
pub fn last_log() -> String {
    LAST_LOG.lock().unwrap().clone()
}

pub fn log(level: &str, msg: &str) {
    *LAST_LOG.lock().unwrap() = msg.to_string();
    let line = format!("{} {level} {msg}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    match LOG_FILE.lock().unwrap().as_mut() {
        Some(f) => {
            let _ = writeln!(f, "{line}");
        }
        None => eprintln!("{line}"),
    }
}

#[macro_export]
macro_rules! info { ($($t:tt)*) => { $crate::log("INFO", &format!($($t)*)) } }
#[macro_export]
macro_rules! error { ($($t:tt)*) => { $crate::log("BŁĄD", &format!($($t)*)) } }

// ---------- pomocnicze ----------

/// Katalog z plikiem exe — tam domyślnie leżą config.toml, dziennik i blokada.
pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn fmt_readings(r: &Readings) -> String {
    fn f(v: Option<f64>, unit: &str, nd: usize) -> String {
        v.map_or("—".into(), |v| format!("{v:.nd$}{unit}"))
    }
    format!(
        "CPU {} {} {} {} wentylator {} | GPU {} {} {} {}",
        f(r.cpu_temp, "°C", 1), f(r.cpu_power, "W", 0), f(r.cpu_usage, "%", 0), f(r.cpu_freq, "MHz", 0),
        f(r.cpu_fan, "rpm", 0), f(r.gpu_temp, "°C", 1), f(r.gpu_power, "W", 0), f(r.gpu_usage, "%", 0),
        f(r.gpu_freq, "MHz", 0)
    )
}

fn read_safe(src: &mut dyn Source) -> Readings {
    src.read().unwrap_or_else(|e| {
        error!("błąd odczytu czujników: {e}");
        Readings::default()
    })
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

// ---------- pętla główna ----------

pub struct RunOptions {
    pub config: PathBuf,
    pub dry_run: bool,
}

/// Pętla z auto-rotacją. Wraca tylko przy błędzie startu.
pub fn run(opts: RunOptions) -> Result<(), String> {
    // jedna kopia naraz — dwie nadpisywałyby sobie ekran
    let lock_path = exe_dir().join("deepctl.lock");
    let lock = File::create(&lock_path).map_err(|e| format!("{}: {e}", lock_path.display()))?;
    if !opts.dry_run && lock.try_lock().is_err() {
        return Err("deepctl już działa (inna kopia trzyma ekran)".into());
    }

    if !opts.config.exists() {
        match std::fs::write(&opts.config, config::DEFAULT_TOML) {
            Ok(()) => info!("utworzono domyślne ustawienia: {}", opts.config.display()),
            Err(e) => error!("nie można zapisać {}: {e} — używam domyślnych", opts.config.display()),
        }
    }
    let mut cfg = Config::load(&opts.config)?;
    let mut stamp = mtime(&opts.config);
    let mut source = make_source(&cfg);
    let mut rot = Rotator::new(cfg.rotation.clone());
    let mut display = Display::new();
    info!("start: {}, {} kroków rotacji", opts.config.display(), cfg.rotation.len());

    let (mut last, mut last_mode, mut dev_ok, mut src_name) = (Instant::now(), None, None, "");
    loop {
        let tick = Instant::now();
        let now_stamp = mtime(&opts.config);
        if now_stamp.is_some() && now_stamp != stamp {
            stamp = now_stamp;
            match Config::load(&opts.config) {
                Ok(c) => {
                    cfg = c;
                    source = make_source(&cfg);
                    rot = Rotator::new(cfg.rotation.clone());
                    info!("ustawienia przeładowane");
                }
                Err(e) => error!("złe ustawienia, zostają poprzednie: {e}"),
            }
        }

        let r = read_safe(source.as_mut());
        if source.name() != src_name {
            src_name = source.name();
            info!("źródło odczytów: {src_name}");
        }
        let step = rot.current(&r, tick.duration_since(last).as_secs_f64()).clone();
        last = tick;
        if last_mode != Some(step.mode) {
            last_mode = Some(step.mode);
            info!("tryb: {}", step.mode.name());
        }
        let pkt = build_packet(step.mode, &r, cfg.fahrenheit);

        if opts.dry_run {
            let hex: Vec<String> = pkt[..42].iter().map(|b| format!("{b:02x}")).collect();
            println!("{:7} {}\n        {}", step.mode.name(), fmt_readings(&r), hex.join(" "));
        } else {
            match display.write(&pkt) {
                Ok(()) => {
                    if dev_ok != Some(true) {
                        info!("ekran połączony: {}", display.label);
                    }
                    dev_ok = Some(true);
                    set_connected(true);
                }
                Err(e) => {
                    set_connected(false);
                    if dev_ok != Some(false) {
                        error!("{e} — ponawiam co 3 s");
                    }
                    dev_ok = Some(false);
                    sleep(Duration::from_secs(3));
                    continue;
                }
            }
        }
        sleep(Duration::from_millis(cfg.interval_ms).saturating_sub(tick.elapsed()));
    }
}
