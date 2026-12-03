//! usbdctl - command-line front end: Trofeo Vision LCD panels and DeepCool case displays.

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use image::{AnimationDecoder, DynamicImage};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};
use usbdctl::config::Config;
use usbdctl::device::{self, Panel, PanelInfo};
use usbdctl::render::{self, Fit, Output};
use usbdctl::runner::{self, Status, sleep_while};
use usbdctl::stats::Collector;
use usbdctl::widgets::{Fonts, Renderer};

#[derive(Parser)]
#[command(version, about = "Drive a Thermalright Trofeo Vision LCD (6.86\" HID / 9.16\" bulk) and a DeepCool CH270/CH170/CH690 DIGITAL display without vendor software")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,

    /// Settings file (default: config.toml next to the program).
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show the configured stats pages and the DeepCool rotation. Runs until Ctrl+C,
    /// reloads config.toml when it changes and reconnects when a display comes back.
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
        /// Skin to render with (default: the config's).
        #[arg(long, value_parser = parse_style)]
        style: Option<usbdctl::config::Style>,
    },
    /// Skins: list them, export one to a TOML file, import a TOML file into the skins folder.
    Skin {
        #[command(subcommand)]
        action: SkinCmd,
    },
    /// Import a page from JSON (usbdctl preset/page or Thermal-Engine theme) as a preset.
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
    /// List connected Trofeo Vision panels and DeepCool displays.
    List,
    /// DeepCool test: shows the game mode (PSU section) with different values in the
    /// temperature and load fields, to see which one blanks a field on the display.
    DeepcoolProbe {
        /// How long to show each variant.
        #[arg(short, long, default_value_t = 6)]
        seconds: u64,
    },
    /// Carry the settings of trofeo and/or deepctl over into config.toml (overwrites it).
    /// Without folders: the installed copies ("Installed apps").
    Migrate {
        /// trofeo folder (with its config.toml / gui.toml).
        #[arg(long)]
        trofeo: Option<PathBuf>,
        /// deepctl folder (with its config.toml).
        #[arg(long)]
        deepctl: Option<PathBuf>,
    },
    /// DeepCool display: print the readings and the packet, or show one mode for a while.
    Deepcool {
        /// Mode to show: cpu, cpu_fan, gpu, fps, test. Without it, only print (no display needed).
        mode: Option<String>,
        /// How long to show the mode.
        #[arg(short, long, default_value_t = 10.0)]
        seconds: f64,
    },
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
    let config_path = cli.config.clone().unwrap_or_else(|| usbdctl::exe_dir().join("config.toml"));

    match cli.cmd {
        Cmd::Fps { seconds } => {
            let cfg = Config::load(&config_path).unwrap_or_else(|_| Config::default_config());
            let exe = if cfg.presentmon.is_empty() { usbdctl::fps::find(&usbdctl::exe_dir()) } else { Some(cfg.presentmon.clone().into()) };
            println!("PresentMon: {}", exe.as_ref().map(|p: &std::path::PathBuf| p.display().to_string()).unwrap_or_else(|| "not found".into()));
            println!("Performance Log Users: {}", if usbdctl::fps::has_access() { "yes" } else { "no" });
            for _ in 0..seconds {
                usbdctl::fps::ensure(true, &cfg.presentmon);
                sleep(Duration::from_secs(1));
                let st = usbdctl::fps::status();
                let apps: Vec<String> = st.apps.iter().take(5).map(|(a, n)| format!("{a} {n}/s")).collect();
                let game = usbdctl::fps::snapshot()
                    .map(|f| format!(" | {}: {:.0} FPS, {:.1} ms, 1% low {:.0}", f.app, f.fps, f.frametime_ms, f.low1))
                    .unwrap_or_default();
                println!("running={} frames={} presenting=[{}]{}{}", st.running, st.frames, apps.join(", "), game, st.error.map(|e| format!(" | {e}")).unwrap_or_default());
            }
            usbdctl::fps::ensure(false, "");
        }
        Cmd::Bench { seconds, quality } => {
            let cfg = Config::load(&config_path).unwrap_or_else(|_| Config::default_config());
            // Cost of one reading of all sensors.
            {
                let mut c = Collector::new(cfg.lhm_url.clone())?;
    c.choice = cfg.sensors.clone();
                c.sample();
                let parts = usbdctl::stats::time_parts(&mut c, 10);
                println!("sensor sample (avg of 10): {parts}");
            }
            let mut panel = device::open_first()?;
            let info = panel.info().clone();
            let out = Output { rotation: cfg.rotate, brightness: cfg.brightness };
            let (w, h) = out.canvas(&info);
            let fonts = Fonts::load(None)?;
            let mut r = Renderer::default();
            r.style = cfg.style;
            r.custom_skin = cfg.skin.clone();
            let page = &cfg.pages[0];
            let (mut t_render, mut t_encode, mut t_send, mut bytes) = (Duration::ZERO, Duration::ZERO, Duration::ZERO, 0usize);
            let start = Instant::now();
            let mut frames = 0u32;
            while start.elapsed() < Duration::from_secs(seconds) {
                let t0 = Instant::now();
                let img = r.render(page, 0, w, h, &fonts, &usbdctl::stats::demo(frames as usize));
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
            let dc = hidapi::HidApi::new().map(|api| usbdctl::deepcool::device::find_devices(&api)).unwrap_or_default();
            if dc.is_empty() {
                println!("No DeepCool display found.");
            }
            for d in dc {
                let beta = if d.beta { " - beta" } else { "" };
                println!("DeepCool {} (HID {:04x}:{:04x}){beta} {}", d.name, d.vendor_id, d.product_id, d.path);
            }
        }
        Cmd::Deepcool { mode, seconds } => deepcool(&config_path, mode, seconds)?,
        Cmd::DeepcoolProbe { seconds } => deepcool_probe(seconds)?,
        Cmd::Migrate { mut trofeo, mut deepctl } => {
            if trofeo.is_none() && deepctl.is_none() {
                for l in usbdctl::legacy::installs() {
                    println!("found {} {} in {}", l.name, l.version, l.dir.display());
                    match l.name {
                        "trofeo" => trofeo = Some(l.dir),
                        _ => deepctl = deepctl.or(Some(l.dir)),
                    }
                }
            }
            let done = usbdctl::legacy::import(trofeo.as_deref(), deepctl.as_deref(), &config_path)?;
            if done.is_empty() {
                bail!("nothing to carry over (no config.toml in the given / installed folders)");
            }
            println!("{} <- {}", config_path.display(), done.join(", "));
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
    c.choice = cfg.sensors.clone();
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
        Cmd::Skin { action } => match action {
            SkinCmd::List => {
                for st in usbdctl::config::Style::ALL {
                    println!("{}", format!("{st:?}").to_lowercase());
                }
                for (name, p) in usbdctl::skin::list() {
                    println!("{name}  ({})", p.display());
                }
            }
            SkinCmd::Export { skin, out } => {
                let cfg = Config::load(&config_path).unwrap_or_else(|_| Config::default_config());
                let (style, custom) = match skin {
                    None => (cfg.style, cfg.skin.clone()),
                    Some(s) => match parse_style(&s) {
                        Ok(st) => (st, String::new()),
                        Err(_) => (cfg.style, s),
                    },
                };
                if !custom.is_empty() && usbdctl::skin::path_of(&custom).is_none() {
                    bail!("no skin \"{custom}\" (see `usbdctl skin list`)");
                }
                usbdctl::skin::export(style, &custom, &out).map_err(anyhow::Error::msg)?;
                println!("Skin written to {}", out.display());
            }
            SkinCmd::Import { file, select } => {
                let name = usbdctl::skin::import(&file).map_err(anyhow::Error::msg)?;
                println!("Imported skin \"{name}\" into {}", usbdctl::skin::dir().display());
                if select {
                    let mut cfg = Config::load_or_create(&config_path)?;
                    cfg.skin = name;
                    cfg.save(&config_path)?;
                    println!("Selected in {}", config_path.display());
                }
            }
        },
        Cmd::Import { json, out } => {
            let text = std::fs::read_to_string(&json).with_context(|| format!("read {}", json.display()))?;
            let (page, skipped) = usbdctl::import_json::import(&text, 1920, 462)?;
            let name = page.name.clone();
            let path = match out {
                Some(o) => {
                    let preset = usbdctl::presets::Preset { name: name.clone(), width: 1920, height: 462, page };
                    std::fs::write(&o, preset.to_toml()).with_context(|| format!("write {}", o.display()))?;
                    o
                }
                None => usbdctl::presets::save(&name, &page, 1920, 462)?,
            };
            println!("Imported \"{name}\" -> {}{}", path.display(), if skipped > 0 { format!(" ({skipped} unsupported element(s) skipped)") } else { String::new() });
        }
        Cmd::Preview { out, page, panel, demo, preset, style } => {
            let cfg = Config::load_or_create(&config_path)?;
            let preset_page = match &preset {
                Some(f) => {
                    let p = usbdctl::presets::Preset::parse(&std::fs::read_to_string(f).with_context(|| format!("read {}", f.display()))?)?;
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
            r.style = style.unwrap_or(cfg.style);
            r.custom_skin = if style.is_some() { String::new() } else { cfg.skin.clone() };
            r.instant = true;
            let img = if demo {
                let mut img = None;
                for i in 0..60 {
                    img = Some(r.render(p, 0, w, h, &fonts, &usbdctl::stats::demo(i)));
                }
                img.unwrap()
            } else {
                let mut c = Collector::new(cfg.lhm_url.clone())?;
    c.choice = cfg.sensors.clone();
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

fn deepcool(config_path: &Path, mode: Option<String>, seconds: f64) -> Result<()> {
    use usbdctl::deepcool::{self, device::Display, protocol};
    let cfg = Config::load(config_path).unwrap_or_else(|_| Config::default_config());
    let mut c = Collector::new(cfg.lhm_url.clone())?;
    c.choice = cfg.sensors.clone();
    c.sample();
    sleep(Duration::from_secs(1));
    let Some(mode) = mode else {
        let s = c.sample();
        let r = deepcool::readings(&s, &cfg.deepcool);
        println!("{r:#?}");
        let fans = deepcool::fans(&s);
        if !fans.is_empty() {
            println!("
Fans (id for cpu_fan_sensor in [deepcool]):");
            for f in fans {
                let mark = if f.id == cfg.deepcool.cpu_fan_sensor { "   <- chosen" } else { "" };
                println!("  {:<44} {:>7.0} rpm   {}{mark}", format!("{} - {}", f.hardware, f.name), f.value, f.id);
            }
        }
        let pkt = protocol::build_packet(protocol::Mode::Cpu, &r, cfg.deepcool.fahrenheit);
        let hex: Vec<String> = pkt[..42].iter().map(|b| format!("{b:02x}")).collect();
        println!("
cpu packet: {}", hex.join(" "));
        return Ok(());
    };
    let mode = protocol::Mode::parse(&mode).map_err(anyhow::Error::msg)?;
    let mut disp = Display::new();
    let end = Instant::now() + Duration::from_secs_f64(seconds);
    while Instant::now() < end {
        let r = deepcool::readings(&c.sample(), &cfg.deepcool);
        let opts = deepcool::families::Opts { fahrenheit: cfg.deepcool.fahrenheit, alarm: cfg.deepcool.alarm };
        disp.send(mode, &r, opts).map_err(anyhow::Error::msg)?;
        sleep(Duration::from_millis(cfg.deepcool.interval_ms));
    }
    println!("Shown {} on {} for {seconds} s.", mode.name(), disp.label);
    Ok(())
}

fn deepcool_probe(seconds: u64) -> Result<()> {
    use usbdctl::deepcool::device::Display;
    use usbdctl::deepcool::protocol::{Mode, Readings, build_packet};
    // (description, PSU temperature bytes D30-D33, PSU load byte D34)
    let variants: [(&str, [u8; 4], u8); 6] = [
        ("zeros (as now): temp 0.0, load 0", 0f32.to_be_bytes(), 0),
        ("temp NaN, load 255", [0x7F, 0xC0, 0, 0], 255),
        ("temp +infinity, load 101", f32::INFINITY.to_be_bytes(), 101),
        ("temp -1.0, load 200", (-1f32).to_be_bytes(), 200),
        ("temp 9999.0, load 150", 9999f32.to_be_bytes(), 150),
        ("temp -999.0, load 128", (-999f32).to_be_bytes(), 128),
    ];
    let psu = usbdctl::deepcool::protocol::Psu { power: Some(123.0), fan: Some(8.0), ..Default::default() };
    let r = Readings { fps: Some(123.0), psu, ..Default::default() };
    let mut disp = Display::new();
    println!("Game mode: W field = 123 (FPS), RPM field = 8 (ms). Watch the PSU temperature and load fields.
");
    for (i, (what, temp, load)) in variants.iter().enumerate() {
        let mut p = build_packet(Mode::Fps, &r, false);
        p[30..34].copy_from_slice(temp);
        p[34] = *load;
        p[40] = (p[1..40].iter().map(|&b| b as u32).sum::<u32>() % 256) as u8;
        println!("{}. {what}", i + 1);
        let end = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < end {
            disp.write(&p).map_err(anyhow::Error::msg)?;
            sleep(Duration::from_millis(500));
        }
    }
    println!("
Done. Tell which number blanked the temperature field and which the load field.");
    Ok(())
}

fn fake_info(width: u32, height: u32) -> PanelInfo {
    PanelInfo {
        name: "preview".into(),
        pid: 0,
        pm: 0,
        sub: 0,
        width,
        height,
        base_rotation: 0,
        encoding: usbdctl::device::Encoding::Jpeg,
        serial: String::new(),
    }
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

fn parse_style(s: &str) -> Result<usbdctl::config::Style, String> {
    toml::Value::String(s.to_ascii_lowercase()).try_into().map_err(|_| format!("unknown skin {s}"))
}

#[derive(Subcommand)]
enum SkinCmd {
    /// Built-in skins and the ones in the skins folder.
    List,
    /// Write a skin to a TOML file (default: the one in config.toml).
    Export {
        out: PathBuf,
        /// Built-in skin (modern, pipboy, ...) or the name of your own skin.
        #[arg(long)]
        skin: Option<String>,
    },
    /// Check a skin TOML file and copy it into the skins folder.
    Import {
        file: PathBuf,
        /// Also use it (sets `skin` in config.toml).
        #[arg(long)]
        select: bool,
    },
}
