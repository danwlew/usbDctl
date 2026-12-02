//! Background manager for the sensor helpers: LibreHardwareMonitor (all readings)
//! and the PawnIO helper `usbdctl-sensors.exe` (CPU temperature and power without LHM).
//! It finds the exes, knows whether their logon tasks exist, runs setup/removal
//! (one UAC prompt) off the UI thread, and restarts a helper through its task
//! when it stops answering.

use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use usbdctl::{helper, lhm, pawnio, task};
use usbdctl::runner::Status;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    /// Write LHM settings (web server), create the logon task, start it.
    Setup,
    /// Remove the logon task and stop LHM.
    Remove,
    /// Start LHM through the existing task (no UAC).
    Run,
    /// Create the logon task for the PawnIO helper and start it.
    PawnIoSetup,
    /// Remove the PawnIO helper's task and stop it.
    PawnIoRemove,
    /// End the helper cleanly (it stops PresentMon); no automatic restart until started.
    HelperStop,
    /// Start the helper through its task (no UAC).
    HelperStart,
}

#[derive(Debug, Clone, Default)]
pub struct State {
    /// LibreHardwareMonitor.exe, if found.
    pub exe: Option<PathBuf>,
    /// Our logon task exists.
    pub task: bool,
    /// LHM settings already enable the web server on the configured port.
    pub config_ok: bool,
    /// `lhm_url` points at this computer (we may manage LHM).
    pub local: bool,
    /// PawnIO driver installed (pawnio.eu).
    pub pawnio: bool,
    /// The PawnIO helper's logon task exists.
    pub pawnio_task: bool,
    /// Last answer of the helper: Ok(has a reading) or why not.
    pub pawnio_helper: Option<Result<bool, String>>,
    /// The helper runs PresentMon with GPU tracking (GPU busy).
    pub helper_fps: bool,
    /// The user stopped the helper: don't restart it on our own.
    pub helper_stopped: bool,
    /// An action is running (possibly waiting for UAC).
    pub busy: Option<Action>,
    /// Outcome of the last action.
    pub last: Option<(Action, Result<(), String>)>,
}

enum Msg {
    Params { custom: String, url: String },
    Act(Action),
}

pub struct LhmCtl {
    pub state: Arc<Mutex<State>>,
    tx: Sender<Msg>,
}

impl LhmCtl {
    pub fn spawn(status: Arc<Status>, custom: String, url: String) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, rx) = mpsc::channel::<Msg>();
        let st = state.clone();
        std::thread::spawn(move || {
            let (mut custom, mut url) = (custom, url);
            let mut last_run = Instant::now() - Duration::from_secs(3600);
            let mut helper_run = Instant::now() - Duration::from_secs(3600);
            loop {
                refresh(&st, &custom, &url);
                let msg = rx.recv_timeout(Duration::from_secs(5));
                match msg {
                    Ok(Msg::Params { custom: c, url: u }) => (custom, url) = (c, u),
                    Ok(Msg::Act(a)) => {
                        st.lock().unwrap().busy = Some(a);
                        let r = act(&st, a, &url);
                        if a == Action::Run || a == Action::Setup {
                            last_run = Instant::now();
                        }
                        let mut s = st.lock().unwrap();
                        s.busy = None;
                        s.last = Some((a, r));
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        // LHM set up by us but not answering (closed, crashed): start it again.
                        let answering = status.stats.lock().ok().and_then(|s| s.as_ref().map(|s| s.lhm)).unwrap_or(false);
                        let s = st.lock().unwrap().clone();
                        if s.task && s.local && !answering && last_run.elapsed() > Duration::from_secs(60) {
                            last_run = Instant::now();
                            let _ = lhm::run_task();
                        }
                        // The same for the elevated helper: when it does not answer at all, or
                        // (while LHM does not answer) its PawnIO reading fails.
                        let pawnio_failing = !answering && s.pawnio && s.pawnio_helper.as_ref().is_some_and(|h| h.is_err());
                        if s.pawnio_task && !s.helper_stopped && (s.pawnio_helper.is_none() || pawnio_failing)
                            && helper_run.elapsed() > Duration::from_secs(60)
                        {
                            helper_run = Instant::now();
                            let _ = task::run(helper::TASK_NAME);
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        });
        Self { state, tx }
    }

    /// The user picked another exe or changed the LHM address.
    pub fn set_params(&self, custom: &str, url: &str) {
        let _ = self.tx.send(Msg::Params { custom: custom.to_string(), url: url.to_string() });
    }

    pub fn act(&self, a: Action) {
        self.state.lock().unwrap().busy = Some(a);
        let _ = self.tx.send(Msg::Act(a));
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }
}

fn find_exe(custom: &str) -> Option<PathBuf> {
    let p = PathBuf::from(custom);
    if !custom.is_empty() && p.is_file() {
        return Some(p);
    }
    lhm::find(&usbdctl::exe_dir())
}

fn refresh(st: &Mutex<State>, custom: &str, url: &str) {
    let exe = find_exe(custom);
    let port = lhm::local_port(url);
    let config_ok = match (&exe, port) {
        (Some(e), Some(p)) => lhm::config_ok(e, p),
        _ => false,
    };
    let task = lhm::task_exists();
    let pawnio = pawnio::is_installed();
    let pawnio_task = task::exists(helper::TASK_NAME);
    let answer = helper::query(Duration::from_millis(300));
    let helper_fps = answer.as_ref().is_ok_and(|h| h.fps_running);
    let pawnio_helper = match answer {
        Ok(h) if h.cpu_temp.is_some() || h.cpu_power.is_some() => Some(Ok(true)),
        Ok(h) => Some(h.error.filter(|e| !e.is_empty()).map_or(Ok(false), Err)),
        Err(_) => None,
    };
    let mut s = st.lock().unwrap();
    (s.exe, s.task, s.config_ok, s.local) = (exe, task, config_ok, port.is_some());
    (s.pawnio, s.pawnio_task, s.pawnio_helper, s.helper_fps) = (pawnio, pawnio_task, pawnio_helper, helper_fps);
}

fn act(st: &Mutex<State>, a: Action, url: &str) -> Result<(), String> {
    match a {
        Action::Setup => {
            let exe = st.lock().unwrap().exe.clone().ok_or("LibreHardwareMonitor.exe not found")?;
            let port = lhm::local_port(url).ok_or("the LHM address does not point at this computer")?;
            lhm::setup(&exe, port)
        }
        Action::Remove => lhm::remove(),
        Action::Run => lhm::run_task(),
        Action::PawnIoSetup => {
            let exe = usbdctl::exe_dir().join(helper::EXE);
            if !exe.is_file() {
                return Err(format!("{} is missing next to the app", helper::EXE));
            }
            let spec = task::TaskSpec { name: helper::TASK_NAME, exe: &exe, args: "", kill: Some(helper::PROCESS), copy: None };
            task::register(&spec)
        }
        Action::PawnIoRemove => task::remove(helper::TASK_NAME, Some(helper::PROCESS)),
        Action::HelperStop => {
            st.lock().unwrap().helper_stopped = true;
            helper::stop(Duration::from_millis(500))
        }
        Action::HelperStart => {
            st.lock().unwrap().helper_stopped = false;
            task::run(helper::TASK_NAME).map(|_| ())
        }
    }
}
