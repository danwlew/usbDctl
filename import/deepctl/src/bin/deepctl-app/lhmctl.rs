//! Opieka nad źródłami odczytów w tle: LibreHardwareMonitor z folderu programu (pełne odczyty)
//! i pomocnik PawnIO (tryb zapasowy: temperatura i moc CPU).

use deepctl::config::SourceKind;
use deepctl::{error, helper, info, lhm, pawnio, task};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Stan LibreHardwareMonitor.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Unknown,
    /// LHM odpowiada
    Running { managed: bool },
    /// nie zarządzamy (adres na innym komputerze albo wybrane źródło „tylko zapasowe”)
    Remote,
    /// brak LibreHardwareMonitor.exe w folderze programu i nic nie odpowiada
    NotFound,
    /// jest LibreHardwareMonitor.exe, ale nie ma zadania w tle albo LHM ma złe ustawienia
    NeedsSetup(PathBuf),
    SettingUp,
    Starting,
    Error(String),
}

/// Stan pomocnika PawnIO (tryb zapasowy).
#[derive(Clone, Debug, PartialEq)]
pub enum Fallback {
    /// niepotrzebny (LHM działa albo wybrano „tylko LHM”)
    NotNeeded,
    /// sterownik PawnIO nie jest zainstalowany
    NoPawnIo,
    NeedsSetup,
    SettingUp,
    Starting,
    /// pomocnik odpowiada i daje temperaturę/moc CPU
    Running,
    Error(String),
}

#[derive(Default)]
pub struct Requests {
    pub setup_lhm: bool,
    pub remove_lhm: bool,
    pub setup_fallback: bool,
    pub remove_fallback: bool,
}

impl Requests {
    fn any(&self) -> bool {
        self.setup_lhm || self.remove_lhm || self.setup_fallback || self.remove_fallback
    }
}

pub struct Shared {
    pub state: State,
    pub fallback: Fallback,
    pub req: Requests,
    /// z ustawień i z podglądu — ustawia aplikacja
    pub lhm_url: String,
    pub source: SourceKind,
    pub lhm_answers: bool,
    /// automatyczna konfiguracja bez kliknięcia (raz na sesję, gdy okno jest widoczne)
    pub auto_setup: bool,
    /// użytkownik anulował UAC — aplikacja zapamiętuje to w gui.toml
    pub declined: bool,
    /// istniejące zadania Harmonogramu
    pub task: bool,
    pub fallback_task: bool,
}

impl Shared {
    pub fn new(lhm_url: String, source: SourceKind, auto_setup: bool) -> Arc<Mutex<Shared>> {
        Arc::new(Mutex::new(Shared {
            state: State::Unknown,
            fallback: Fallback::NotNeeded,
            req: Requests::default(),
            lhm_url,
            source,
            lhm_answers: false,
            auto_setup,
            declined: false,
            task: false,
            fallback_task: false,
        }))
    }
}

/// Wynik konfiguracji z UAC: Ok albo błąd (odmowa zapamiętywana w `declined`).
fn elevated(sh: &Arc<Mutex<Shared>>, what: &str, f: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    info!("konfiguracja: {what}");
    let r = f();
    match &r {
        Ok(()) => info!("{what}: działa w tle"),
        Err(e) => {
            error!("{what}: {e}");
            if e.starts_with("anulowano") {
                sh.lock().unwrap().declined = true;
            }
        }
    }
    r
}

struct Manager {
    sh: Arc<Mutex<Shared>>,
    dir: PathBuf,
    auto_done: bool,
    lhm_since: Option<Instant>,
    lhm_last_run: Option<Instant>,
    lhm_error: Option<String>,
    fb_since: Option<Instant>,
    fb_last_run: Option<Instant>,
    fb_error: Option<String>,
}

impl Manager {
    fn lhm_step(&mut self, url: &str, answers: bool, req: &Requests, auto: bool) -> State {
        let Some(port) = lhm::local_port(url) else { return State::Remote };
        let exe = lhm::find(&self.dir);
        let task = lhm::task_exists();
        self.sh.lock().unwrap().task = task;
        if req.remove_lhm {
            let _ = elevated(&self.sh, "wyłączenie LHM w tle", lhm::remove);
            self.lhm_error = None;
            return State::Unknown;
        }
        if answers {
            self.lhm_since = None;
            self.lhm_error = None;
            return State::Running { managed: task };
        }
        let Some(exe) = exe else { return State::NotFound };
        if req.setup_lhm || (auto && !self.auto_done && !(task && lhm::config_ok(&exe, port))) {
            self.auto_done = true;
            self.sh.lock().unwrap().state = State::SettingUp;
            match elevated(&self.sh, "LibreHardwareMonitor", || lhm::setup(&exe, port)) {
                Ok(()) => {
                    self.lhm_error = None;
                    self.lhm_since = Some(Instant::now());
                    return State::Starting;
                }
                Err(e) => self.lhm_error = Some(e),
            }
        }
        if let Some(e) = &self.lhm_error {
            return State::Error(e.clone());
        }
        if task && lhm::config_ok(&exe, port) {
            if !lhm::is_process_running() && self.lhm_last_run.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
                self.lhm_last_run = Some(Instant::now());
                match lhm::run_task() {
                    Ok(()) => info!("uruchamiam LibreHardwareMonitor w tle"),
                    Err(e) => error!("LibreHardwareMonitor: {e}"),
                }
                self.lhm_since.get_or_insert_with(Instant::now);
            }
            return State::Starting;
        }
        if self.lhm_since.is_some_and(|t| t.elapsed() < Duration::from_secs(90)) {
            return State::Starting;
        }
        State::NeedsSetup(exe)
    }

    fn fallback_step(&mut self, req: &Requests, auto: bool) -> Fallback {
        let exists = task::exists(helper::TASK_NAME);
        self.sh.lock().unwrap().fallback_task = exists;
        if req.remove_fallback {
            let _ = elevated(&self.sh, "wyłączenie odczytu CPU przez PawnIO",
                             || task::remove(helper::TASK_NAME, Some("deepctl-sensors")));
            self.fb_error = None;
            return Fallback::NeedsSetup;
        }
        match helper::query(Duration::from_millis(300)) {
            Ok(s) if s.cpu_temp.is_some() || s.cpu_power.is_some() => {
                self.fb_since = None;
                self.fb_error = None;
                return Fallback::Running;
            }
            Ok(s) => {
                // pomocnik działa, ale PawnIO nie daje odczytu
                if !pawnio::is_installed() {
                    return Fallback::NoPawnIo;
                }
                if let Some(e) = s.error.filter(|e| !e.is_empty()) {
                    return Fallback::Error(e);
                }
                return Fallback::Starting;
            }
            Err(_) => {}
        }
        if !pawnio::is_installed() {
            return Fallback::NoPawnIo;
        }
        let exe = self.dir.join(helper::EXE);
        if !exe.is_file() {
            return Fallback::Error(format!("brak pliku {} obok aplikacji", helper::EXE));
        }
        if req.setup_fallback || (auto && !self.auto_done && !exists) {
            self.auto_done = true;
            self.sh.lock().unwrap().fallback = Fallback::SettingUp;
            let spec = task::TaskSpec { name: helper::TASK_NAME, exe: &exe, args: "", kill: Some("deepctl-sensors"), copy: None };
            match elevated(&self.sh, "odczyt CPU przez PawnIO", || task::register(&spec)) {
                Ok(()) => {
                    self.fb_error = None;
                    self.fb_since = Some(Instant::now());
                    return Fallback::Starting;
                }
                Err(e) => self.fb_error = Some(e),
            }
        }
        if let Some(e) = &self.fb_error {
            return Fallback::Error(e.clone());
        }
        if exists {
            if self.fb_last_run.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
                self.fb_last_run = Some(Instant::now());
                match task::run(helper::TASK_NAME) {
                    Ok(()) => info!("uruchamiam pomocnika PawnIO w tle"),
                    Err(e) => error!("pomocnik PawnIO: {e}"),
                }
                self.fb_since.get_or_insert_with(Instant::now);
            }
            return Fallback::Starting;
        }
        if self.fb_since.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) {
            return Fallback::Starting;
        }
        Fallback::NeedsSetup
    }
}

pub fn spawn(sh: Arc<Mutex<Shared>>, dir: PathBuf, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        let mut m = Manager {
            sh: sh.clone(),
            dir,
            auto_done: false,
            lhm_since: None,
            lhm_last_run: None,
            lhm_error: None,
            fb_since: None,
            fb_last_run: None,
            fb_error: None,
        };
        loop {
            let (url, source, answers, req, auto) = {
                let mut g = sh.lock().unwrap();
                let req = std::mem::take(&mut g.req);
                (g.lhm_url.clone(), g.source, g.lhm_answers, req, g.auto_setup)
            };
            let has_lhm_exe = lhm::find(&m.dir).is_some();
            let lhm_state = if source == SourceKind::Fallback {
                State::Remote
            } else {
                m.lhm_step(&url, answers, &req, auto)
            };
            sh.lock().unwrap().state = lhm_state.clone();
            // tryb zapasowy potrzebny, gdy LHM nie działa (i nie wybrano „tylko LHM”)
            let need_fallback = source != SourceKind::Lhm && !matches!(lhm_state, State::Running { .. });
            let fb = if need_fallback || req.remove_fallback {
                // automatycznie tylko, gdy w folderze nie ma LHM (inaczej konfigurujemy LHM)
                m.fallback_step(&req, auto && !has_lhm_exe)
            } else {
                Fallback::NotNeeded
            };
            sh.lock().unwrap().fallback = fb;
            ctx.request_repaint();
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(250));
                if sh.lock().unwrap().req.any() {
                    break;
                }
            }
        }
    });
}
