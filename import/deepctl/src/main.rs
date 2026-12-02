//! deepctl.exe — wersja konsolowa (polecenia, podgląd, diagnostyka).

use clap::{Parser, Subcommand};
use deepctl::{config::Config, device, error, exe_dir, fmt_readings, protocol, run, sensors, RunOptions};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

/// Sterowanie ekranem DeepCool CH270 DIGITAL z auto-rotacją trybów.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Plik ustawień (domyślnie config.toml obok exe)
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Pętla z auto-rotacją
    Run {
        /// Pokaż pakiety zamiast wysyłać
        #[arg(long)]
        dry_run: bool,
    },
    /// Pokaż bieżące odczyty i ich źródło
    Sensors,
    /// Znajdź ekran DeepCool
    List,
    /// Pokaż jeden tryb (cpu, cpu_fan, gpu, test) przez N sekund
    Show {
        mode: String,
        #[arg(short, long, default_value_t = 10.0)]
        seconds: f64,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let config = cli.config.unwrap_or_else(|| exe_dir().join("config.toml"));
    let res = match cli.cmd {
        Cmd::Run { dry_run } => run(RunOptions { config, dry_run }),
        Cmd::List => list(),
        Cmd::Sensors => Config::load(&config).and_then(|cfg| {
            let mut src = sensors::make_source(&cfg);
            let r = src.read()?;
            println!("[{}] {}", src.name(), fmt_readings(&r));
            let fans = src.fans();
            if !fans.is_empty() {
                println!("\nWentylatory (identyfikator do cpu_fan_sensor w config.toml):");
                for f in fans {
                    let rpm = f.rpm.map_or("—".into(), |v| format!("{v:.0} rpm"));
                    let mark = if f.id == cfg.cpu_fan_sensor { "   <- wybrany" } else { "" };
                    println!("  {:<44} {:>10}   {}{mark}", f.label(), rpm, f.id);
                }
            }
            Ok(())
        }),
        Cmd::Show { mode, seconds } => show(&config, &mode, seconds),
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            error!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn list() -> Result<(), String> {
    let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
    let found = device::find_devices(&api);
    if found.is_empty() {
        return Err("nie znaleziono ekranu DeepCool (VID 3633)".into());
    }
    for d in found {
        println!("3633:{:04x}  {}  {}", d.product_id, d.name, d.path);
    }
    Ok(())
}

fn show(config: &std::path::Path, mode: &str, seconds: f64) -> Result<(), String> {
    let mode = protocol::Mode::parse(mode)?;
    let cfg = Config::load(config)?;
    let mut src = sensors::make_source(&cfg);
    let mut disp = device::Display::new();
    let end = Instant::now() + Duration::from_secs_f64(seconds);
    while Instant::now() < end {
        let r = src.read().unwrap_or_default();
        disp.write(&protocol::build_packet(mode, &r, cfg.fahrenheit))?;
        std::thread::sleep(Duration::from_millis(cfg.interval_ms));
    }
    Ok(())
}
