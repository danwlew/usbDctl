//! Game frame rate through Intel PresentMon (MIT): the console app is run in
//! the background with `--output_stdout`, its CSV is parsed live and turned
//! into FPS, frame time, 1% low and a frame-time history for the game in
//! the foreground (or the busiest one).
//!
//! PresentMon needs administrator rights or membership of the built-in
//! "Performance Log Users" group (SID S-1-5-32-559; sign out and in after
//! joining).

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Readings for one application.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct FpsStats {
    pub app: String,
    pub pid: u32,
    /// Frames per second over the last second.
    pub fps: f32,
    /// Average frame time (ms) over the last second.
    pub frametime_ms: f32,
    /// 1% low FPS over the last few seconds.
    pub low1: f32,
    /// Recent frame times in ms, oldest first.
    pub frametimes: Vec<f32>,
    /// Average GPU busy time (ms) over the last second. Needs PresentMon with
    /// GPU tracking, which needs administrator rights (the sensor helper).
    #[serde(default)]
    pub gpu_busy_ms: Option<f32>,
}

/// Column positions in PresentMon's CSV header.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Columns {
    app: usize,
    pid: usize,
    frametime: usize,
    gpu_busy: Option<usize>,
}

/// Find the needed columns (v1, v2 and current metric sets).
pub fn parse_header(line: &str) -> Option<Columns> {
    let cols: Vec<String> = line.trim().split(',').map(|c| c.trim().to_ascii_lowercase()).collect();
    let find = |names: &[&str]| names.iter().find_map(|n| cols.iter().position(|c| c == n));
    Some(Columns {
        app: find(&["application"])?,
        pid: find(&["processid"])?,
        frametime: find(&["msbetweenpresents", "frametime"])?,
        gpu_busy: find(&["msgpuactive", "gpubusy", "msgpubusy"]),
    })
}

/// One presented frame: application, pid, frame time ms and GPU busy ms (when tracked).
pub type Row = (String, u32, f32, Option<f32>);

/// A frame from a data row.
pub fn parse_row(line: &str, c: Columns) -> Option<Row> {
    let cells: Vec<&str> = line.trim().split(',').collect();
    let ms: f32 = cells.get(c.frametime)?.trim().parse().ok()?;
    let pid: u32 = cells.get(c.pid)?.trim().parse().ok()?;
    let app = cells.get(c.app)?.trim().to_string();
    let gpu = c
        .gpu_busy
        .and_then(|i| cells.get(i)?.trim().parse::<f32>().ok())
        .filter(|g| g.is_finite() && *g >= 0.0 && *g < 5000.0);
    (ms.is_finite() && ms > 0.0 && ms < 5000.0).then_some((app, pid, ms, gpu))
}

const WINDOW: Duration = Duration::from_secs(5);
const HISTORY: usize = 240;

#[derive(Default)]
struct Track {
    app: String,
    frames: VecDeque<(Instant, f32, Option<f32>)>,
}

#[derive(Default)]
struct State {
    tracks: HashMap<u32, Track>,
    /// Last error from PresentMon (access denied, missing exe...).
    error: Option<String>,
    running: bool,
    /// Frames received since start (all applications).
    frames: u64,
}

impl State {
    fn add(&mut self, app: String, pid: u32, ms: f32, gpu: Option<f32>, now: Instant) {
        self.frames += 1;
        let t = self.tracks.entry(pid).or_default();
        t.app = app;
        t.frames.push_back((now, ms, gpu));
        while t.frames.front().is_some_and(|f| now - f.0 > WINDOW) {
            t.frames.pop_front();
        }
    }

    /// Stats for `prefer` if it is presenting, else the busiest application.
    fn snapshot(&mut self, prefer: Option<u32>, exclude: u32, now: Instant) -> Option<FpsStats> {
        self.tracks.retain(|_, t| t.frames.back().is_some_and(|f| now - f.0 < Duration::from_secs(2)));
        let recent = |t: &Track| t.frames.iter().filter(|f| now - f.0 <= Duration::from_secs(1)).count();
        let pid = prefer
            .filter(|p| *p != exclude && self.tracks.get(p).is_some_and(|t| recent(t) > 0))
            .or_else(|| {
                // Busiest application with a known name.
                self.tracks
                    .iter()
                    // Not our own app (the elevated helper sees it presenting too).
                    .filter(|(p, t)| **p != exclude && !t.app.starts_with('<') && !t.app.to_ascii_lowercase().starts_with("usbdctl"))
                    .max_by_key(|(_, t)| recent(t))
                    .map(|(p, _)| *p)
            })?;
        let t = self.tracks.get(&pid)?;
        let last: Vec<f32> = t.frames.iter().filter(|f| now - f.0 <= Duration::from_secs(1)).map(|f| f.1).collect();
        if last.is_empty() {
            return None;
        }
        let avg = last.iter().sum::<f32>() / last.len() as f32;
        let busy: Vec<f32> = t.frames.iter().filter(|f| now - f.0 <= Duration::from_secs(1)).filter_map(|f| f.2).collect();
        let gpu_busy_ms = (!busy.is_empty()).then(|| busy.iter().sum::<f32>() / busy.len() as f32);
        // 1% low: FPS at the 99th percentile frame time of the window.
        let mut all: Vec<f32> = t.frames.iter().map(|f| f.1).collect();
        all.sort_by(|a, b| a.total_cmp(b));
        let p99 = all[((all.len() as f32 * 0.99) as usize).min(all.len() - 1)];
        let frametimes: Vec<f32> = t.frames.iter().rev().take(HISTORY).map(|f| f.1).collect::<Vec<_>>().into_iter().rev().collect();
        Some(FpsStats {
            app: t.app.trim_end_matches(".exe").to_string(),
            pid,
            fps: 1000.0 / avg,
            frametime_ms: avg,
            low1: 1000.0 / p99,
            frametimes,
            gpu_busy_ms,
        })
    }
}

/// The background PresentMon process and its parsed output.
struct Monitor {
    exe: PathBuf,
    child: Option<Child>,
    track_gpu: bool,
    state: Arc<Mutex<State>>,
    started: Instant,
}

impl Drop for Monitor {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn hidden(cmd: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
}

impl Monitor {
    fn start(exe: &Path, track_gpu: bool) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let mut m = Monitor { exe: exe.to_path_buf(), child: None, track_gpu, state, started: Instant::now() };
        m.spawn();
        m
    }

    fn spawn(&mut self) {
        self.started = Instant::now();
        // Without administrator rights the GPU/display tracking events are
        // not delivered, and PresentMon then holds every row back waiting
        // for them (no output at all). The time between presents - our
        // frame time - does not need them. GPU busy does: only the elevated
        // sensor helper tracks the GPU (in its own session).
        let mut args = vec!["--output_stdout", "--stop_existing_session", "--session_name"];
        args.push(if self.track_gpu { "usbdctl_fps_gpu" } else { "usbdctl_fps" });
        args.push("--v1_metrics");
        if !self.track_gpu {
            args.push("--no_track_gpu");
        }
        args.extend(["--no_track_display", "--no_track_input"]);
        let child = hidden(
            Command::new(&self.exe)
                .args(&args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped()),
        )
        .spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => {
                self.state.lock().unwrap().error = Some(format!("cannot start {}: {e}", self.exe.display()));
                return;
            }
        };
        self.state.lock().unwrap().running = true;
        let (out, err) = (child.stdout.take(), child.stderr.take());
        let st = self.state.clone();
        std::thread::spawn(move || {
            let Some(out) = out else { return };
            let mut cols = None;
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                match cols {
                    None => cols = parse_header(&line),
                    Some(c) => {
                        if let Some((app, pid, ms, gpu)) = parse_row(&line, c) {
                            st.lock().unwrap().add(app, pid, ms, gpu, Instant::now());
                        }
                    }
                }
            }
            st.lock().unwrap().running = false;
        });
        let st = self.state.clone();
        std::thread::spawn(move || {
            let Some(mut err) = err else { return };
            let mut text = String::new();
            let _ = err.read_to_string(&mut text);
            let important = text.lines().find(|l| l.to_ascii_lowercase().contains("access denied") || l.to_ascii_lowercase().contains("error"));
            if let Some(l) = important {
                let msg = if l.to_ascii_lowercase().contains("access denied") {
                    "PresentMon: access denied - join \"Performance Log Users\" and sign in again".to_string()
                } else {
                    format!("PresentMon: {}", l.trim())
                };
                st.lock().unwrap().error = Some(msg);
            }
        });
        self.child = Some(child);
    }

    /// Restart PresentMon if it exited (at most every 10 s).
    fn keep_alive(&mut self) {
        let exited = match &mut self.child {
            Some(c) => c.try_wait().ok().flatten().is_some(),
            None => true,
        };
        if exited && self.started.elapsed() > Duration::from_secs(10) {
            self.child = None;
            self.spawn();
        }
    }
}

fn monitor() -> &'static Mutex<Option<Monitor>> {
    static M: OnceLock<Mutex<Option<Monitor>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(None))
}

/// Whether `name` is the console app ("PresentMon-2.6.0-x64.exe"), not the
/// GUI ("PresentMon.exe", "PresentMonUI.exe") or the service.
pub fn is_console_exe(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("presentmon-") && n.ends_with(".exe")
}

/// Newest console app directly in `d`.
fn scan(d: &Path) -> Option<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(d)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(is_console_exe))
        .collect();
    v.sort();
    v.pop()
}

/// PresentMon console app: in `dir` or a first-level subfolder, else where
/// Intel's installer (MSI) puts it.
pub fn find(dir: &Path) -> Option<PathBuf> {
    scan(dir)
        .or_else(|| std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).find_map(|d| scan(&d)))
        .or_else(|| {
            ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"].iter().find_map(|var| {
                let base = PathBuf::from(std::env::var_os(var)?);
                scan(&base.join(r"Intel\PresentMon\PresentMonConsoleApplication"))
            })
        })
}

/// Run PresentMon from `exe` (empty = search the program folder), or stop it
/// when `enabled` is false. Cheap to call every frame.
pub fn ensure(enabled: bool, exe: &str) {
    ensure_with(enabled, exe, false)
}

/// [`ensure`], optionally tracking the GPU (GPU busy; needs administrator rights).
pub fn ensure_with(enabled: bool, exe: &str, track_gpu: bool) {
    let mut m = monitor().lock().unwrap();
    if !enabled {
        *m = None;
        return;
    }
    let path = if exe.is_empty() { find(&crate::exe_dir()) } else { Some(PathBuf::from(exe)) };
    match (&mut *m, path) {
        (Some(cur), Some(p)) if cur.exe == p && cur.track_gpu == track_gpu => cur.keep_alive(),
        (_, Some(p)) if p.is_file() => *m = Some(Monitor::start(&p, track_gpu)),
        _ => *m = None,
    }
}

/// Process id of the window in the foreground.
fn foreground_pid() -> Option<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let h = GetForegroundWindow();
        if h.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, &mut pid);
        (pid != 0).then_some(pid)
    }
}

/// Current game readings, if PresentMon runs and something presents frames.
pub fn snapshot() -> Option<FpsStats> {
    let m = monitor().lock().unwrap();
    let mon = m.as_ref()?;
    let mut st = mon.state.lock().unwrap();
    st.snapshot(foreground_pid(), std::process::id(), Instant::now())
}

/// PresentMon state for status displays.
#[derive(Debug, Clone, Default)]
pub struct MonitorStatus {
    pub running: bool,
    pub exe: Option<PathBuf>,
    pub error: Option<String>,
    /// Frames received since start, and applications presenting now.
    pub frames: u64,
    pub apps: Vec<(String, usize)>,
}

pub fn status() -> MonitorStatus {
    let m = monitor().lock().unwrap();
    let Some(mon) = m.as_ref() else { return MonitorStatus::default() };
    let st = mon.state.lock().unwrap();
    let now = Instant::now();
    let mut apps: Vec<(String, usize)> = st
        .tracks
        .values()
        .map(|t| (t.app.clone(), t.frames.iter().filter(|f| now - f.0 <= Duration::from_secs(1)).count()))
        .filter(|(_, n)| *n > 0)
        .collect();
    apps.sort_by(|a, b| b.1.cmp(&a.1));
    MonitorStatus { running: st.running, exe: Some(mon.exe.clone()), error: st.error.clone(), frames: st.frames, apps }
}

/// Whether the current user's token is in "Performance Log Users".
pub fn has_access() -> bool {
    hidden(Command::new("whoami").args(["/groups"]))
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("S-1-5-32-559"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    const V1: &str = "Application,ProcessID,SwapChainAddress,Runtime,SyncInterval,PresentFlags,Dropped,TimeInSeconds,msInPresentAPI,msBetweenPresents,AllowsTearing,PresentMode,msUntilRenderComplete,msUntilDisplayed,msBetweenDisplayChange,msFlipDelay,msUntilRenderStart,msGPUActive,msSinceInput\r";
    const DEFAULT: &str = "Application,ProcessID,SwapChainAddress,PresentRuntime,SyncInterval,PresentFlags,AllowsTearing,PresentMode,TimeInMs,MsBetweenSimulationStart,MsBetweenPresents,MsBetweenDisplayChange";
    const V2: &str = "Application,ProcessID,SwapChainAddress,PresentRuntime,SyncInterval,PresentFlags,AllowsTearing,PresentMode,CPUStartTime,FrameTime,CPUBusy";

    #[test]
    fn console_exe_names() {
        assert!(is_console_exe("PresentMon-2.6.0-x64.exe"));
        assert!(!is_console_exe("PresentMon.exe"));
        assert!(!is_console_exe("PresentMonUI.exe"));
        assert!(!is_console_exe("PresentMonService.exe"));
    }

    #[test]
    fn finds_columns_in_all_metric_sets() {
        assert_eq!(parse_header(V1), Some(Columns { app: 0, pid: 1, frametime: 9, gpu_busy: Some(17) }));
        assert_eq!(parse_header(DEFAULT), Some(Columns { app: 0, pid: 1, frametime: 10, gpu_busy: None }));
        assert_eq!(parse_header(V2), Some(Columns { app: 0, pid: 1, frametime: 9, gpu_busy: None }));
        assert_eq!(parse_header(&format!("{V2},GPUBusy")).unwrap().gpu_busy, Some(11));
        assert_eq!(parse_header("foo,bar"), None);
    }

    #[test]
    fn parses_rows_and_skips_bad_ones() {
        let c = parse_header(V1).unwrap();
        let row = "game.exe,4242,0x1,DXGI,1,0,0,12.5,0.1,16.667,0,Hardware: Independent Flip,1,2,16.6,NA,0,5,NA\r";
        assert_eq!(parse_row(row, c), Some(("game.exe".into(), 4242, 16.667, Some(5.0))));
        let no_gpu = "game.exe,4242,0x1,DXGI,1,0,0,12.5,0.1,16.667,0,Hardware: Independent Flip,1,2,16.6,NA,0,NA,NA";
        assert_eq!(parse_row(no_gpu, c).unwrap().3, None);
        assert_eq!(parse_row("game.exe,4242,0x1,DXGI,1,0,0,12.5,0.1,NA,0", c), None);
        assert_eq!(parse_row("short,line", c), None);
    }

    #[test]
    fn stats_prefer_foreground_and_compute_lows() {
        let mut st = State::default();
        let t0 = Instant::now();
        // Game: 99 frames of 10 ms and one 50 ms hitch, over ~1 s.
        for i in 0..100 {
            let ms = if i == 50 { 50.0 } else { 10.0 };
            st.add("game.exe".into(), 1, ms, Some(ms * 0.8), t0 + Duration::from_millis(i * 10));
        }
        // Background app with a few frames.
        for i in 0..5 {
            st.add("launcher.exe".into(), 2, 33.0, None, t0 + Duration::from_millis(900 + i * 20));
        }
        let now = t0 + Duration::from_millis(1000);
        let s = st.snapshot(None, 999, now).unwrap();
        assert_eq!((s.app.as_str(), s.pid), ("game", 1));
        assert!((s.frametime_ms - 10.4).abs() < 0.2, "{}", s.frametime_ms);
        assert!((s.fps - 96.0).abs() < 2.0, "{}", s.fps);
        assert!((s.low1 - 20.0).abs() < 0.5, "1% low from the 50 ms hitch: {}", s.low1);
        assert!((s.gpu_busy_ms.unwrap() - 8.3).abs() < 0.2, "{:?}", s.gpu_busy_ms);
        // The foreground app wins even with fewer frames.
        let bg = st.snapshot(Some(2), 999, now).unwrap();
        assert_eq!((bg.pid, bg.gpu_busy_ms), (2, None));
        // Our own process is never chosen.
        assert_eq!(st.snapshot(Some(1), 1, now).unwrap().pid, 2);
    }
}
