//! trofeo - command-line front end for the Trofeo Vision LCD driver.

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use image::{AnimationDecoder, DynamicImage};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};
use trofeo::config::Config;
use trofeo::device::{self, Panel, PanelInfo};
use trofeo::render::{self, Fit, Output};
use trofeo::runner::{self, Status, sleep_while};
use trofeo::stats::Collector;
use trofeo::widgets::{Fonts, Renderer};

#[derive(Parser)]
#[command(version, about = "Drive a Thermalright Trofeo Vision LCD (6.86\" HID / 9.16\" bulk) without TRCC")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,

    /// Settings file (default: config.toml next to the program).
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show the configured stats pages. Runs until Ctrl+C, reloads config.toml
    /// when it changes and reconnects when the panel comes back.
    #[command(alias = "stats")]
    Run,
    /// Render a configured page to a PNG (no panel needed).
    Preview {
        /// Output PNG file.
        out: PathBuf,
        /// Page number, starting at 1.
        #[arg(long, default_value_t = 1)]
        page: usize,
        /// Panel size to emulate.
        #[arg(long, value_enum, default_value_t = PreviewPanel::Inch916)]
        panel: PreviewPanel,
        /// Use a minute of synthetic readings (fills the graphs instantly).
        #[arg(long)]
        demo: bool,
        /// Render this preset file instead of the config's page.
        #[arg(long)]
        preset: Option<PathBuf>,
    },
    /// Import a page from JSON (trofeo preset/page or Thermal-Engine theme) as a preset.
    Import {
        json: PathBuf,
        /// Output preset file (default: presets\<name>.toml next to the program).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Run PresentMon and print what it measures every second (diagnostics).
    Fps {
        /// How long to run, in seconds.
        #[arg(long, default_value_t = 10)]
        seconds: u64,
    },
    /// Measure how many frames per second the panel accepts.
    Bench {
        /// How long to run, in seconds.
        #[arg(long, default_value_t = 10)]
        seconds: u64,
        /// JPEG quality 1-100.
        #[arg(long, default_value_t = 90)]
        quality: u8,
    },
    /// List connected Trofeo Vision panels.
    List,
    /// Connect to the panel and print what it reports in the handshake.
    Info,
    /// Print sensor readings (no panel needed).
    Sensors {
        /// List every LibreHardwareMonitor sensor with its id (for `sensor` tiles).
        #[arg(long)]
        lhm: bool,
    },
    /// Show an image or an animated GIF (looped) instead of stats. Runs until Ctrl+C.
    Show {
        path: PathBuf,
        #[arg(long, value_enum, default_value_t = Fit::Cover)]
        fit: Fit,
        /// GIF playback speed multiplier.
        #[arg(long, default_value_t = 1.0)]
        speed: f32,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum PreviewPanel {
    /// 6.86" 1280x480
    #[value(name = "6.86")]
    Inch686,
    /// 9.16" 1920x462
    #[value(name = "9.16")]
    Inch916,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let config_path = cli.config.clone().unwrap_or_else(|| trofeo::exe_dir().join("config.toml"));

    match cli.cmd {
        Cmd::Fps { seconds } => {
            let cfg = Config::load(&config_path).unwrap_or_else(|_| Config::default_config());
            let exe = if cfg.presentmon.is_empty() { trofeo::fps::find(&trofeo::exe_dir()) } else { Some(cfg.presentmon.clone().into()) };
            println!("PresentMon: {}", exe.as_ref().map(|p: &std::path::PathBuf| p.display().to_string()).unwrap_or_else(|| "not found".into()));
            println!("Performance Log Users: {}", if trofeo::fps::has_access() { "yes" } else { "no" });
            for _ in 0..seconds {
                trofeo::fps::ensure(true, &cfg.presentmon);
                sleep(Duration::from_secs(1));
                let st = trofeo::fps::status();
                let apps: Vec<String> = st.apps.iter().take(5).map(|(a, n)| format!("{a} {n}/s")).collect();
                let game = trofeo::fps::snapshot()
                    .map(|f| format!(" | {}: {:.0} FPS, {:.1} ms, 1% low {:.0}", f.app, f.fps, f.frametime_ms, f.low1))
                    .unwrap_or_default();
                println!("running={} frames={} presenting=[{}]{}{}", st.running, st.frames, apps.join(", "), game, st.error.map(|e| format!(" | {e}")).unwrap_or_default());
            }
            trofeo::fps::ensure(false, "");
        }
        Cmd::Bench { seconds, quality } => {
            let cfg = Config::load(&config_path).unwrap_or_else(|_| Config::default_config());
            // Cost of one reading of all sensors.
            {
                let mut c = Collector::new(cfg.lhm_url.clone())?;
                c.sample();
                let parts = trofeo::stats::time_parts(&mut c, 10);
                println!("sensor sample (avg of 10): {parts}");
            }
            let mut panel = device::open_first()?;
            let info = panel.info().clone();
            let out = Output { rotation: cfg.rotate, brightness: cfg.brightness };
            let (w, h) = out.canvas(&info);
            let fonts = Fonts::load(None)?;
            let mut r = Renderer::default();
            r.style = cfg.style;
            let page = &cfg.pages[0];
            let (mut t_render, mut t_encode, mut t_send, mut bytes) = (Duration::ZERO, Duration::ZERO, Duration::ZERO, 0usize);
            let start = Instant::now();
            let mut frames = 0u32;
            while start.elapsed() < Duration::from_secs(seconds) {
                let t0 = Instant::now();
                let img = r.render(page, 0, w, h, &fonts, &trofeo::stats::demo(frames as usize));
                let t1 = Instant::now();
                let (jpeg, jw, jh) = out.encode_with_quality(&info, &img, quality)?;
                let t2 = Instant::now();
                panel.send_jpeg(&jpeg, jw, jh)?;
                let t3 = Instant::now();
                t_render += t1 - t0;
                t_encode += t2 - t1;
                t_send += t3 - t2;
                bytes += jpeg.len();
                frames += 1;
            }
            let n = frames.max(1);
            let ms = |d: Duration| d.as_secs_f64() * 1000.0 / n as f64;
            println!(
                "{} frames in {:.1} s = {:.1} fps\n  render {:.1} ms, encode {:.1} ms, send {:.1} ms per frame\n  JPEG {:.0} KB avg (quality {quality})",
                frames,
                start.elapsed().as_secs_f64(),
                frames as f64 / start.elapsed().as_secs_f64(),
                ms(t_render),
                ms(t_encode),
                ms(t_send),
                bytes as f64 / n as f64 / 1024.0
            );
        }
        Cmd::List => {
            let found = device::scan();
            if found.is_empty() {
                println!("No Trofeo Vision panel found.");
            }
            for f in found {
                println!("{}", f.description);
            }
        }
        Cmd::Info => {
            let p = device::open_first()?;
            let i = p.info();
            println!(
                "{}\n  USB PID   {:04x}\n  PM/SUB    {}/{}\n  size      {}x{}\n  base rot  {}°\n  serial    {}",
                i.name,
                i.pid,
                i.pm,
                i.sub,
                i.width,
                i.height,
                i.base_rotation,
                if i.serial.is_empty() { "-" } else { &i.serial }
            );
        }
        Cmd::Sensors { lhm } => {
            let cfg = Config::load(&config_path).unwrap_or_else(|_| Config::default_config());
            let mut c = Collector::new(cfg.lhm_url.clone())?;
            c.sample();
            sleep(Duration::from_secs(1));
            let s = c.sample();
            if lhm {
                if s.lhm_sensors.is_empty() {
                    bail!("LibreHardwareMonitor is not answering at {}", cfg.lhm_url);
                }
                for x in &s.lhm_sensors {
                    println!("{:<40} {:>10.1} {:<4} {} / {} / {}", x.id, x.value, x.unit, x.hardware, x.kind, x.name);
                }
            } else {
                let mut s = s;
                s.lhm_sensors.clear();
                println!("{s:#?}");
            }
        }
        Cmd::Import { json, out } => {
            let text = std::fs::read_to_string(&json).with_context(|| format!("read {}", json.display()))?;
            let (page, skipped) = trofeo::import_json::import(&text, 1920, 462)?;
            let name = page.name.clone();
            let path = match out {
                Some(o) => {
                    let preset = trofeo::presets::Preset { name: name.clone(), width: 1920, height: 462, page };
                    std::fs::write(&o, preset.to_toml()).with_context(|| format!("write {}", o.display()))?;
                    o
                }
                None => trofeo::presets::save(&name, &page, 1920, 462)?,
            };
            println!("Imported \"{name}\" -> {}{}", path.display(), if skipped > 0 { format!(" ({skipped} unsupported element(s) skipped)") } else { String::new() });
        }
        Cmd::Preview { out, page, panel, demo, preset } => {
            let cfg = Config::load_or_create(&config_path)?;
            let preset_page = match &preset {
                Some(f) => {
                    let p = trofeo::presets::Preset::parse(&std::fs::read_to_string(f).with_context(|| format!("read {}", f.display()))?)?;
                    let (w, h) = match panel {
                        PreviewPanel::Inch686 => (1280, 480),
                        PreviewPanel::Inch916 => (1920, 462),
                    };
                    Some(p.page_for(w, h))
                }
                None => None,
            };
            let Some(p) = preset_page.as_ref().or_else(|| cfg.pages.get(page.saturating_sub(1))) else {
                bail!("config has {} page(s)", cfg.pages.len());
            };
            let info = match panel {
                PreviewPanel::Inch686 => fake_info(1280, 480),
                PreviewPanel::Inch916 => fake_info(1920, 462),
            };
            let (w, h) = Output { rotation: cfg.rotate, brightness: 100 }.canvas(&info);
            let fonts = Fonts::load((!cfg.font.is_empty()).then(|| Path::new(&cfg.font)))?;
            let mut r = Renderer::default();
            r.style = cfg.style;
            r.instant = true;
            let img = if demo {
                let mut img = None;
                for i in 0..60 {
                    img = Some(r.render(p, 0, w, h, &fonts, &trofeo::stats::demo(i)));
                }
                img.unwrap()
            } else {
                let mut c = Collector::new(cfg.lhm_url.clone())?;
                // Rate counters need two samples a second apart.
                c.sample();
                sleep(Duration::from_secs(1));
                r.render(p, 0, w, h, &fonts, &c.sample())
            };
            img.save(&out).with_context(|| format!("write {}", out.display()))?;
            println!("Preview written to {}", out.display());
        }
        Cmd::Run => {
            let stop = Arc::new(AtomicBool::new(false));
            let s = stop.clone();
            ctrlc::set_handler(move || s.store(true, Ordering::SeqCst))?;
            println!("Settings: {}", config_path.display());
            runner::run(&config_path, stop, Arc::new(Status::default()))?;
        }
        Cmd::Show { path, fit, speed } => {
            let cfg = Config::load(&config_path).unwrap_or_else(|_| Config::default_config());
            let out = Output { rotation: cfg.rotate, brightness: cfg.brightness };
            show(&path, fit, speed, &out)?;
        }
    }
    Ok(())
}

fn fake_info(width: u32, height: u32) -> PanelInfo {
    PanelInfo { name: "preview", pid: 0, pm: 0, sub: 0, width, height, base_rotation: 0, serial: String::new() }
}

/// Load a still image, or every frame of an animated GIF.
fn load_frames(path: &Path, speed: f32) -> Result<Vec<(DynamicImage, Duration)>> {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif")) {
        let file = std::io::BufReader::new(std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?);
        let frames = image::codecs::gif::GifDecoder::new(file)?.into_frames().collect_frames()?;
        if frames.len() > 1 {
            let speed = speed.max(0.01);
            return Ok(frames
                .into_iter()
                .map(|f| {
                    let d: Duration = f.delay().into();
                    // Browsers treat 0-10 ms GIF delays as 100 ms.
                    let d = if d < Duration::from_millis(20) { Duration::from_millis(100) } else { d };
                    (DynamicImage::ImageRgba8(f.into_buffer()), d.div_f32(speed))
                })
                .collect());
        }
    }
    let img = image::open(path).with_context(|| format!("open image {}", path.display()))?;
    Ok(vec![(img, Duration::ZERO)])
}

fn show(path: &Path, fit: Fit, speed: f32, out: &Output) -> Result<()> {
    let frames = load_frames(path, speed)?;
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    ctrlc::set_handler(move || s.store(true, Ordering::SeqCst))?;

    let mut last_error = String::new();
    while !stop.load(Ordering::SeqCst) {
        let result = device::open_first().and_then(|mut panel| {
            last_error.clear();
            play(panel.as_mut(), &frames, fit, out, &stop)
        });
        if let Err(e) = result {
            let msg = format!("{e:#}");
            if msg != last_error {
                eprintln!("{msg}\nRetrying every 3 s (Ctrl+C to quit)...");
                last_error = msg;
            }
            sleep_while(Duration::from_secs(3), &stop);
        }
    }
    Ok(())
}

fn play(panel: &mut dyn Panel, frames: &[(DynamicImage, Duration)], fit: Fit, out: &Output, stop: &AtomicBool) -> Result<()> {
    let info = panel.info().clone();
    println!("Connected: {} {}x{}", info.name, info.width, info.height);
    let (w, h) = out.canvas(&info);
    let encoded = frames
        .iter()
        .map(|(img, d)| out.encode(&info, &render::fit(img, w, h, fit)).map(|e| (e, *d)))
        .collect::<Result<Vec<_>>>()?;
    while !stop.load(Ordering::SeqCst) {
        for ((jpeg, jw, jh), delay) in &encoded {
            let t = Instant::now();
            panel.send_jpeg(jpeg, *jw, *jh)?;
            // A still image is resent at the keepalive rate.
            let wait = if delay.is_zero() { info.keepalive() } else { *delay };
            sleep_while(wait.saturating_sub(t.elapsed()), stop);
            if stop.load(Ordering::SeqCst) {
                break;
            }
        }
    }
    Ok(())
}
