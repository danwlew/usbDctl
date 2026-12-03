//! The panel driver loop: connects (and reconnects) to the panel, renders
//! the configured pages and reloads `config.toml` when it changes on disk.

use crate::config::Config;
use crate::device::{self, Panel};
use crate::render::Output;
use crate::stats::{Collector, Stats};
use crate::widgets::{Fonts, Renderer};
use anyhow::Result;
use std::path::{Path, PathBuf};
use std::fs::File;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

/// Live state shared with a UI.
#[derive(Default)]
pub struct Status {
    pub connected: AtomicBool,
    /// Last notable event (connected, reloaded, error...).
    pub message: Mutex<String>,
    /// Latest sensor sample.
    pub stats: Mutex<Option<Stats>>,
    /// Bumped on every new sample, so a UI knows when to redraw.
    pub stats_gen: AtomicU64,
    /// Native size of the connected panel.
    pub panel_size: Mutex<Option<(u32, u32)>>,
    /// Index of the page the panel shows now.
    pub page: std::sync::atomic::AtomicUsize,
    /// The DeepCool case display, driven next to the panel.
    pub deepcool: Mutex<crate::deepcool::Live>,
}

impl Status {
    fn publish(&self, s: Stats) {
        *self.stats.lock().unwrap() = Some(s);
        self.stats_gen.fetch_add(1, Ordering::SeqCst);
    }

    pub fn message(&self) -> String {
        self.message.lock().map(|m| m.clone()).unwrap_or_default()
    }

    pub fn set_message(&self, m: impl Into<String>) {
        let m = m.into();
        eprintln!("{m}");
        if let Ok(mut g) = self.message.lock() {
            *g = m;
        }
    }
}

/// Watches a config file and reloads it when its modification time changes.
pub struct ConfigWatch {
    path: PathBuf,
    mtime: Option<SystemTime>,
    pub config: Config,
}

impl ConfigWatch {
    pub fn new(path: &Path, status: &Status) -> Self {
        let config = match Config::load_or_create(path) {
            Ok(c) => c,
            Err(e) => {
                status.set_message(format!("{e:#} - using defaults"));
                Config::default_config()
            }
        };
        Self { path: path.to_path_buf(), mtime: mtime(path), config }
    }

    /// True when a new valid config was loaded.
    pub fn poll(&mut self, status: &Status) -> bool {
        let m = mtime(&self.path);
        if m == self.mtime {
            return false;
        }
        self.mtime = m;
        match Config::load(&self.path) {
            Ok(c) if c != self.config => {
                self.config = c;
                status.set_message(format!("Reloaded {}", self.path.display()));
                true
            }
            Ok(_) => false,
            Err(e) => {
                status.set_message(format!("{e:#} - keeping the previous settings"));
                false
            }
        }
    }
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Run until `stop` is set.
pub fn run(config_path: &Path, stop: Arc<AtomicBool>, status: Arc<Status>) -> Result<()> {
    // Only one process may drive the panel (app, CLI); wait for the lock.
    let lock_path = crate::exe_dir().join("usbdctl.lock");
    let lock = File::options().write(true).create(true).truncate(false).open(&lock_path)?;
    let mut told = false;
    while lock.try_lock().is_err() {
        if !told {
            status.set_message("Another usbdctl process is driving the panel - waiting for it to exit");
            told = true;
        }
        sleep_while(Duration::from_secs(2), &stop);
        if stop.load(Ordering::SeqCst) {
            return Ok(());
        }
    }

    // The DeepCool display runs on its own thread and reads the samples published here.
    // It stops together with the panel loop (which returns once `stop` is set, or on an error).
    let deepcool_stop = Arc::new(AtomicBool::new(false));
    let deepcool = {
        let (path, stop, status) = (config_path.to_path_buf(), deepcool_stop.clone(), status.clone());
        std::thread::spawn(move || crate::deepcool::run(&path, stop, status))
    };
    let res = drive_panel(config_path, &stop, &status);
    deepcool_stop.store(true, Ordering::SeqCst);
    let _ = deepcool.join();
    drop(lock);
    res
}

fn drive_panel(config_path: &Path, stop: &Arc<AtomicBool>, status: &Arc<Status>) -> Result<()> {
    let (stop, status) = (stop.clone(), status.clone());
    let mut watch = ConfigWatch::new(config_path, &status);
    let mut collector = Collector::new(watch.config.lhm_url.clone())?;
    let mut fonts = load_fonts(&watch.config.font, &status)?;
    let mut renderer = Renderer::default();
    let mut last_error = String::new();

    while !stop.load(Ordering::SeqCst) {
        let panel = device::open_first();
        let mut panel = match panel {
            Ok(p) => p,
            Err(e) => {
                let msg = format!("{e:#}");
                if msg != last_error {
                    status.set_message(format!("{msg} - retrying every 3 s"));
                    last_error = msg;
                }
                // Keep sampling every second so a UI still sees live readings;
                // look for the panel again every 3 s.
                for _ in 0..3 {
                    collector.ensure_fps(watch.config.game_fps, &watch.config.presentmon);
                    collector.choice = watch.config.sensors.clone();
                    status.publish(collector.sample());
                    if watch.poll(&status) {
                        collector = Collector::new(watch.config.lhm_url.clone())?;
                    }
                    sleep_while(Duration::from_secs(1), &stop);
                }
                continue;
            }
        };
        last_error.clear();
        let i = panel.info();
        status.set_message(format!("Connected: {} {}x{} (PM={} SUB={})", i.name, i.width, i.height, i.pm, i.sub));
        status.connected.store(true, Ordering::SeqCst);
        *status.panel_size.lock().unwrap() = Some((i.width, i.height));

        let r = stream(panel.as_mut(), &mut watch, &mut collector, &mut fonts, &mut renderer, &stop, &status);
        status.connected.store(false, Ordering::SeqCst);
        if let Err(e) = r {
            status.set_message(format!("Panel lost: {e:#}"));
            sleep_while(Duration::from_secs(1), &stop);
        }
    }
    Ok(())
}

fn load_fonts(path: &str, status: &Status) -> Result<Fonts> {
    if path.is_empty() {
        return Fonts::load(None);
    }
    Fonts::load(Some(Path::new(path))).or_else(|e| {
        status.set_message(format!("{e:#} - using Segoe UI"));
        Fonts::load(None)
    })
}

fn stream(
    panel: &mut dyn Panel,
    watch: &mut ConfigWatch,
    collector: &mut Collector,
    fonts: &mut Fonts,
    renderer: &mut Renderer,
    stop: &AtomicBool,
    status: &Status,
) -> Result<()> {
    let info = panel.info().clone();
    let keepalive = info.keepalive();
    let mut page_idx = 0usize;
    let mut page_until = Instant::now();
    let mut next_sample = Instant::now();
    let mut stats: Option<crate::stats::Stats> = None;
    // Last frame sent: the rendered image (to skip unchanged frames) and its JPEG.
    let mut last_img: Option<image::RgbImage> = None;
    let mut frame: Option<(Vec<u8>, u32, u32)> = None;
    let mut last_send = Instant::now();
    // Wall-clock second of the last render (for clocks).
    let mut last_second: i64 = -1;

    while !stop.load(Ordering::SeqCst) {
        let frame_start = Instant::now();
        if watch.poll(status) {
            let c = &watch.config;
            *collector = Collector::new(c.lhm_url.clone())?;
            *fonts = load_fonts(&c.font, status)?;
            renderer.reset();
            page_idx = 0;
            page_until = Instant::now();
            last_img = None;
        }
        let cfg = &watch.config;
        let now = Instant::now();
        let mut page_changed = false;
        let panel_pages = cfg.panel_pages();
        if !panel_pages.contains(&page_idx) {
            page_idx = panel_pages[0];
            page_changed = true;
        }
        if panel_pages.len() > 1 && now >= page_until {
            if frame.is_some() {
                let pos = panel_pages.iter().position(|&p| p == page_idx).unwrap_or(0);
                page_idx = panel_pages[(pos + 1) % panel_pages.len()];
                page_changed = true;
            }
            page_until = now + Duration::from_secs_f64(cfg.pages[page_idx].seconds);
        }
        status.page.store(page_idx, Ordering::SeqCst);

        // Readings at their own pace; graphs advance only with a new reading.
        let new_sample = stats.is_none() || now >= next_sample;
        if new_sample {
            collector.ensure_fps(cfg.game_fps, &cfg.presentmon);
            collector.choice = cfg.sensors.clone();
            let s = collector.sample();
            status.publish(s.clone());
            stats = Some(s);
            next_sample = now + Duration::from_millis(cfg.interval_ms);
        }
        renderer.hold = !new_sample;
        renderer.style = cfg.style;
        renderer.custom_skin = cfg.skin.clone();

        // Draw only when the picture can have changed: a new reading, a page
        // switch, a gauge still gliding, or clocks/GIFs that move by themselves.
        let page = &cfg.pages[page_idx];
        let second = chrono::Local::now().timestamp();
        let due = match crate::widgets::motion(page) {
            crate::widgets::Motion::EveryFrame => true,
            crate::widgets::Motion::PerSecond => second != last_second,
            crate::widgets::Motion::PerMinute => second / 60 != last_second / 60,
            crate::widgets::Motion::Static => false,
        };
        let mut changed = false;
        if new_sample || page_changed || last_img.is_none() || !renderer.settled || due {
            last_second = second;
            let out = Output { rotation: cfg.rotate, brightness: cfg.brightness };
            let (w, h) = out.canvas(&info);
            let img = renderer.render(page, page_idx, w, h, fonts, stats.as_ref().unwrap());
            // Unchanged picture: no need to encode again, and only a keepalive resend.
            changed = page_changed || last_img.as_ref() != Some(&img);
            if changed {
                frame = Some(out.encode_with_quality(&info, &img, cfg.quality)?);
                last_img = Some(img);
            }
        }
        if changed || last_send.elapsed() >= keepalive {
            let (jpeg, jw, jh) = frame.as_ref().unwrap();
            panel.send_jpeg(jpeg, *jw, *jh)?;
            last_send = Instant::now();
        }

        let frame_time = Duration::from_secs_f64(1.0 / cfg.fps.clamp(1, 20) as f64);
        let mut wait = frame_time.saturating_sub(frame_start.elapsed());
        if panel_pages.len() > 1 {
            wait = wait.min(page_until.saturating_duration_since(Instant::now()));
        }
        sleep_while(wait, stop);
    }
    Ok(())
}

/// Sleep up to `d`, waking early when `stop` is set.
pub fn sleep_while(d: Duration, stop: &AtomicBool) {
    let end = Instant::now() + d;
    while !stop.load(Ordering::SeqCst) {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        sleep(left.min(Duration::from_millis(50)));
    }
}
