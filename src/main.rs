//! trofeo - drive a Thermalright Trofeo Vision LCD without TRCC.

mod dashboard;
mod device;
mod render;
mod stats;
mod winperf;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use device::{Panel, PanelInfo};
use image::{AnimationDecoder, DynamicImage, RgbImage};
use render::{Fit, Output};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

#[derive(Parser)]
#[command(version, about = "Drive a Thermalright Trofeo Vision LCD (6.86\" HID / 9.16\" bulk) without TRCC")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,

    /// How the panel is mounted, degrees clockwise. Use 180 if the picture is upside down.
    #[arg(long, global = true, default_value_t = 0, value_parser = parse_rotation)]
    rotate: u32,

    /// Brightness in percent (done in software).
    #[arg(long, global = true, default_value_t = 100, value_parser = clap::value_parser!(u8).range(0..=100))]
    brightness: u8,

    /// TTF/OTF font for the stats screen (default: Segoe UI).
    #[arg(long, global = true)]
    font: Option<PathBuf>,

    /// Render to this PNG instead of the device (no hardware needed).
    #[arg(long, global = true, value_name = "PNG")]
    preview: Option<PathBuf>,

    /// Panel to emulate with --preview.
    #[arg(long, global = true, value_enum, default_value_t = PreviewPanel::Inch686)]
    preview_panel: PreviewPanel,
}

#[derive(Subcommand)]
enum Cmd {
    /// List connected Trofeo Vision panels.
    List,
    /// Connect to the panel and print what it reports in the handshake.
    Info,
    /// Print the sensor readings used by the stats screen (no panel needed).
    Sensors {
        #[arg(long, default_value = "http://127.0.0.1:8085/data.json")]
        lhm_url: String,
    },
    /// Show an image or an animated GIF (looped). Runs until Ctrl+C.
    Show {
        path: PathBuf,
        #[arg(long, value_enum, default_value_t = Fit::Cover)]
        fit: Fit,
        /// GIF playback speed multiplier.
        #[arg(long, default_value_t = 1.0)]
        speed: f32,
    },
    /// Live CPU/GPU/RAM dashboard - a TRCC replacement. Runs until Ctrl+C and
    /// reconnects automatically if the panel is unplugged or the PC sleeps.
    Stats {
        /// Background image behind the stats.
        #[arg(long)]
        background: Option<PathBuf>,
        /// Refresh interval in milliseconds.
        #[arg(long, default_value_t = 1000)]
        interval: u64,
        /// LibreHardwareMonitor web-server JSON endpoint (source of temperatures).
        #[arg(long, default_value = "http://127.0.0.1:8085/data.json")]
        lhm_url: String,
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

fn parse_rotation(s: &str) -> Result<u32, String> {
    match s.parse::<u32>() {
        Ok(r @ (0 | 90 | 180 | 270)) => Ok(r),
        _ => Err("must be 0, 90, 180 or 270".into()),
    }
}

/// What to put on the screen.
enum Content {
    Still(DynamicImage, Fit),
    Animation(Vec<(DynamicImage, Duration)>, Fit),
    Stats {
        background: Option<DynamicImage>,
        interval: Duration,
        collector: stats::Collector,
        fonts: dashboard::Fonts,
        dash: dashboard::Dashboard,
    },
}

fn load_content(path: &Path, fit: Fit, speed: f32) -> Result<Content> {
    let is_gif = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"));
    if is_gif {
        let file = std::io::BufReader::new(std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?);
        let frames = image::codecs::gif::GifDecoder::new(file)?.into_frames().collect_frames()?;
        if frames.len() > 1 {
            let speed = speed.max(0.01);
            let frames = frames
                .into_iter()
                .map(|f| {
                    let d: Duration = f.delay().into();
                    // Browsers treat 0-10 ms GIF delays as 100 ms.
                    let d = if d < Duration::from_millis(20) { Duration::from_millis(100) } else { d };
                    (DynamicImage::ImageRgba8(f.into_buffer()), d.div_f32(speed))
                })
                .collect();
            return Ok(Content::Animation(frames, fit));
        }
    }
    let img = image::open(path).with_context(|| format!("open image {}", path.display()))?;
    Ok(Content::Still(img, fit))
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let out = Output { rotation: cli.rotate, brightness: cli.brightness };

    let mut content = match &cli.cmd {
        Cmd::List => {
            let found = device::scan();
            if found.is_empty() {
                println!("No Trofeo Vision panel found.");
            }
            for f in found {
                println!("{}", f.description);
            }
            return Ok(());
        }
        Cmd::Info => {
            let p = device::open_first()?;
            let i = p.info();
            println!(
                "{}\n  USB PID   {:04x}\n  PM/SUB    {}/{}\n  size      {}x{}\n  base rot  {}°\n  serial    {}",
                i.name, i.pid, i.pm, i.sub, i.width, i.height, i.base_rotation,
                if i.serial.is_empty() { "-" } else { &i.serial }
            );
            return Ok(());
        }
        Cmd::Sensors { lhm_url } => {
            let mut c = stats::Collector::new(lhm_url.clone())?;
            c.sample();
            sleep(Duration::from_secs(1));
            println!("{:#?}", c.sample());
            return Ok(());
        }
        Cmd::Show { path, fit, speed } => load_content(path, *fit, *speed)?,
        Cmd::Stats { background, interval, lhm_url } => Content::Stats {
            background: background.as_deref().map(image::open).transpose().context("open background image")?,
            interval: Duration::from_millis((*interval).max(100)),
            collector: stats::Collector::new(lhm_url.clone())?,
            fonts: dashboard::Fonts::load(cli.font.as_deref())?,
            dash: Default::default(),
        },
    };

    if let Some(png) = &cli.preview {
        let info = match cli.preview_panel {
            PreviewPanel::Inch686 => fake_info(1280, 480),
            PreviewPanel::Inch916 => fake_info(1920, 462),
        };
        let canvas = first_frame(&mut content, &info, &out);
        canvas.save(png).with_context(|| format!("write {}", png.display()))?;
        println!("Preview written to {}", png.display());
        return Ok(());
    }

    let stop = Arc::new(AtomicBool::new(false));
    {
        let stop = stop.clone();
        ctrlc::set_handler(move || stop.store(true, Ordering::SeqCst))?;
    }

    let mut last_error = String::new();
    while !stop.load(Ordering::SeqCst) {
        let result = device::open_first().and_then(|mut panel| {
            let i = panel.info();
            println!("Connected: {} {}x{} (PM={} SUB={})", i.name, i.width, i.height, i.pm, i.sub);
            last_error.clear();
            play(panel.as_mut(), &mut content, &out, &stop)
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

fn fake_info(width: u32, height: u32) -> PanelInfo {
    PanelInfo {
        name: "preview",
        pid: 0,
        pm: 0,
        sub: 0,
        width,
        height,
        base_rotation: 0,
        serial: String::new(),
    }
}

fn stats_canvas(
    w: u32,
    h: u32,
    background: &Option<DynamicImage>,
    fonts: &dashboard::Fonts,
    dash: &mut dashboard::Dashboard,
    s: &stats::Stats,
) -> RgbImage {
    let mut canvas = match background {
        Some(bg) => render::fit(bg, w, h, Fit::Cover),
        None => RgbImage::new(w, h),
    };
    dash.draw(&mut canvas, fonts, s, background.is_some());
    canvas
}

/// The first frame as the viewer sees it (before wire rotation).
fn first_frame(content: &mut Content, info: &PanelInfo, out: &Output) -> RgbImage {
    let (w, h) = out.canvas(info);
    match content {
        Content::Still(img, fit) => render::fit(img, w, h, *fit),
        Content::Animation(frames, fit) => render::fit(&frames[0].0, w, h, *fit),
        Content::Stats { background, collector, fonts, dash, .. } => {
            collector.sample();
            sleep(Duration::from_millis(1000)); // rate counters need two samples
            stats_canvas(w, h, background, fonts, dash, &collector.sample())
        }
    }
}

/// Stream `content` to the panel until stopped or a USB error occurs.
fn play(panel: &mut dyn Panel, content: &mut Content, out: &Output, stop: &AtomicBool) -> Result<()> {
    let info = panel.info().clone();
    let (w, h) = out.canvas(&info);
    let keepalive = info.keepalive();

    match content {
        Content::Still(img, fit) => {
            let (jpeg, jw, jh) = out.encode(&info, &render::fit(img, w, h, *fit))?;
            while !stop.load(Ordering::SeqCst) {
                panel.send_jpeg(&jpeg, jw, jh)?;
                sleep_while(keepalive, stop);
            }
        }
        Content::Animation(frames, fit) => {
            print!("Encoding {} frames... ", frames.len());
            let encoded = frames
                .iter()
                .map(|(img, d)| out.encode(&info, &render::fit(img, w, h, *fit)).map(|e| (e, *d)))
                .collect::<Result<Vec<_>>>()?;
            println!("done");
            while !stop.load(Ordering::SeqCst) {
                for ((jpeg, jw, jh), delay) in &encoded {
                    let t = Instant::now();
                    panel.send_jpeg(jpeg, *jw, *jh)?;
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    sleep_while(delay.saturating_sub(t.elapsed()), stop);
                }
            }
        }
        Content::Stats { background, interval, collector, fonts, dash } => {
            let mut next = Instant::now();
            let mut frame: Option<(Vec<u8>, u32, u32)> = None;
            while !stop.load(Ordering::SeqCst) {
                if frame.is_none() || Instant::now() >= next {
                    let canvas = stats_canvas(w, h, background, fonts, dash, &collector.sample());
                    frame = Some(out.encode(&info, &canvas)?);
                    next = Instant::now() + *interval;
                }
                let (jpeg, jw, jh) = frame.as_ref().unwrap();
                panel.send_jpeg(jpeg, *jw, *jh)?;
                let wait = keepalive.min(next.saturating_duration_since(Instant::now()));
                sleep_while(wait, stop);
            }
        }
    }
    if stop.load(Ordering::SeqCst) {
        return Ok(());
    }
    bail!("playback ended unexpectedly")
}

/// Sleep up to `d`, waking early when `stop` is set.
fn sleep_while(d: Duration, stop: &AtomicBool) {
    let end = Instant::now() + d;
    while !stop.load(Ordering::SeqCst) {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        sleep(left.min(Duration::from_millis(50)));
    }
}
