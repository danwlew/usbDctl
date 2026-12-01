//! Background manager for LibreHardwareMonitor: finds the exe, knows whether
//! its logon task exists, runs setup/removal (one UAC prompt) off the UI
//! thread, and restarts LHM through its task when it stops answering.

use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use trofeo::lhm;
use trofeo::runner::Status;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    /// Write LHM settings (web server), create the logon task, start it.
    Setup,
    /// Remove the logon task and stop LHM.
    Remove,
    /// Start LHM through the existing task (no UAC).
    Run,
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
    lhm::find(&trofeo::exe_dir())
}

fn refresh(st: &Mutex<State>, custom: &str, url: &str) {
    let exe = find_exe(custom);
    let port = lhm::local_port(url);
    let config_ok = match (&exe, port) {
        (Some(e), Some(p)) => lhm::config_ok(e, p),
        _ => false,
    };
    let task = lhm::task_exists();
    let mut s = st.lock().unwrap();
    (s.exe, s.task, s.config_ok, s.local) = (exe, task, config_ok, port.is_some());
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
    }
}
