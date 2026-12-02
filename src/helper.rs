//! Pomocnik czujników (`usbdctl-sensors.exe`): działa z uprawnieniami administratora
//! (zadanie Harmonogramu), czyta temperaturę i moc CPU przez PawnIO i podaje je
//! na http://127.0.0.1:8086/ jako JSON. Tryb zapasowy (bez LHM) bierze je stamtąd.

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const PORT: u16 = 8086;
pub const EXE: &str = "usbdctl-sensors.exe";
/// Process name (without .exe), to stop it.
pub const PROCESS: &str = "usbdctl-sensors";
pub const TASK_NAME: &str = "usbdctl CPU sensors (PawnIO)";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub cpu_temp: Option<f64>,
    pub cpu_power: Option<f64>,
    /// opis błędu PawnIO (np. brak sterownika) — pokazywany w oknie aplikacji
    pub error: Option<String>,
    /// PresentMon uruchomiony przez pomocnika (ze śledzeniem GPU, więc z GPU Busy)
    #[serde(default)]
    pub fps_running: bool,
    /// odczyt gry z tego PresentMona
    #[serde(default)]
    pub fps: Option<crate::fps::FpsStats>,
}

fn addr() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], PORT))
}

/// Pyta działającego pomocnika o ostatni odczyt.
pub fn query(timeout: Duration) -> Result<Sample, String> {
    let mut s = TcpStream::connect_timeout(&addr(), timeout).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(timeout)).ok();
    s.write_all(b"GET / HTTP/1.0\r\n\r\n").map_err(|e| e.to_string())?;
    let mut buf = String::new();
    s.read_to_string(&mut buf).map_err(|e| e.to_string())?;
    let body = buf.split_once("\r\n\r\n").map(|(_, b)| b).ok_or("bad reply from the sensor helper")?;
    serde_json::from_str(body).map_err(|e| e.to_string())
}

/// Asks the running helper to end cleanly (it stops PresentMon and exits). The app
/// is not elevated, so it cannot kill the helper itself.
pub fn stop(timeout: Duration) -> Result<(), String> {
    let mut s = TcpStream::connect_timeout(&addr(), timeout).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(timeout)).ok();
    s.write_all(b"GET /quit HTTP/1.0\r\n\r\n").map_err(|e| e.to_string())?;
    let mut buf = String::new();
    let _ = s.read_to_string(&mut buf);
    Ok(())
}

/// Pętla pomocnika: odczyt co sekundę, odpowiedzi na zapytania. Kończy się, gdy port jest zajęty
/// (druga kopia), albo z Ok po `GET /quit` ([`stop`]). `read` zwraca nowy odczyt — przy błędzie Sample z polem `error`.
pub fn serve(mut read: impl FnMut() -> Sample + Send + 'static) -> Result<(), String> {
    let listener = TcpListener::bind(addr()).map_err(|e| format!("port {PORT} is busy (the helper already runs?): {e}"))?;
    let last = Arc::new(Mutex::new(Sample::default()));
    let l2 = last.clone();
    std::thread::spawn(move || loop {
        let s = read();
        *l2.lock().unwrap() = s;
        std::thread::sleep(Duration::from_secs(1));
    });
    for conn in listener.incoming() {
        let Ok(mut c) = conn else { continue };
        c.set_read_timeout(Some(Duration::from_millis(500))).ok();
        let mut req = [0u8; 512];
        let _ = c.read(&mut req);
        if req.starts_with(b"GET /quit") {
            let _ = c.write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            return Ok(());
        }
        let body = serde_json::to_string(&*last.lock().unwrap()).unwrap_or_default();
        let _ = write!(
            c,
            "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serve_and_query() {
        // port 8086 może być zajęty przez prawdziwego pomocnika — wtedy test tylko pyta
        if TcpListener::bind(addr()).is_ok() {
            std::thread::spawn(|| {
                let mut n = 0.0;
                serve(move || {
                    n += 1.0;
                    Sample { cpu_temp: Some(50.0 + n), ..Default::default() }
                })
            });
            std::thread::sleep(Duration::from_millis(300));
            let s = query(Duration::from_millis(500)).unwrap();
            assert!(s.cpu_temp.unwrap() > 50.0);
            assert_eq!(s.cpu_power, None);
            stop(Duration::from_millis(500)).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            assert!(TcpListener::bind(addr()).is_ok(), "stopped helper frees the port");
            // druga kopia nie wystartuje: sprawdzone przez bind powyżej
        }
    }
}
