//! Task Scheduler tasks that run with highest privileges (LibreHardwareMonitor).
//!
//! Creating or removing a task takes one UAC prompt. After that `schtasks /Run`
//! starts it without asking, and its trigger starts it at every logon.
//! (Adapted from the author's deepctl project.)

use std::path::Path;
use std::process::Command;

pub fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

pub fn exists(name: &str) -> bool {
    hidden(Command::new("schtasks").args(["/Query", "/TN", name]))
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Uruchamia istniejące zadanie (bez pytania UAC).
pub fn run(name: &str) -> Result<(), String> {
    let o = hidden(Command::new("schtasks").args(["/Run", "/TN", name])).output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&o.stderr).trim().to_string()) }
}

/// Czy działa proces o danej nazwie pliku (np. „LibreHardwareMonitor.exe”).
pub fn process_running(image: &str) -> bool {
    hidden(Command::new("tasklist").args(["/FI", &format!("IMAGENAME eq {image}"), "/NH"]))
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains(&image.to_lowercase()))
        .unwrap_or(false)
}

pub struct TaskSpec<'a> {
    pub name: &'a str,
    pub exe: &'a Path,
    pub args: &'a str,
    /// proces do zatrzymania przed zmianą (nazwa bez .exe)
    pub kill: Option<&'a str>,
    /// plik do skopiowania po zatrzymaniu procesu (źródło, cel)
    pub copy: Option<(&'a Path, &'a Path)>,
}

/// Skrypt z uprawnieniami: zatrzymanie procesu, kopia pliku, zadanie przy logowaniu
/// (najwyższe uprawnienia, bez limitu czasu, także na baterii) i od razu start.
const REGISTER_PS1: &str = r#"param([string]$Exe, [string]$TaskArgs, [string]$User, [string]$Name, [string]$Kill, [string]$CopySrc, [string]$CopyDst)
$ErrorActionPreference = 'Stop'
try {
    if ($Kill) {
        Get-Process $Kill -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Sleep -Milliseconds 500
    }
    if ($CopySrc) { Copy-Item -LiteralPath $CopySrc -Destination $CopyDst -Force }
    if ($TaskArgs) {
        $a = New-ScheduledTaskAction -Execute $Exe -Argument $TaskArgs -WorkingDirectory (Split-Path $Exe)
    } else {
        $a = New-ScheduledTaskAction -Execute $Exe -WorkingDirectory (Split-Path $Exe)
    }
    $t = New-ScheduledTaskTrigger -AtLogOn -User $User
    $p = New-ScheduledTaskPrincipal -UserId $User -LogonType Interactive -RunLevel Highest
    $s = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew
    Register-ScheduledTask -TaskName $Name -Action $a -Trigger $t -Principal $p -Settings $s -Force | Out-Null
    Start-ScheduledTask -TaskName $Name
    exit 0
} catch {
    exit 3
}
"#;

const REMOVE_PS1: &str = r#"param([string]$Name, [string]$Kill)
try {
    Unregister-ScheduledTask -TaskName $Name -Confirm:$false -ErrorAction Stop
    if ($Kill) { Get-Process $Kill -ErrorAction SilentlyContinue | Stop-Process -Force }
    exit 0
} catch { exit 3 }
"#;

fn current_user() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    match std::env::var("USERDOMAIN") {
        Ok(d) if !d.is_empty() => format!("{d}\\{user}"),
        _ => user,
    }
}

/// Tworzy (lub nadpisuje) zadanie i je uruchamia — jedno pytanie UAC.
pub fn register(spec: &TaskSpec) -> Result<(), String> {
    let exe = spec.exe.display().to_string();
    let (src, dst) = spec
        .copy
        .map(|(s, d)| (s.display().to_string(), d.display().to_string()))
        .unwrap_or_default();
    let user = current_user();
    run_ps(REGISTER_PS1, &[
        ("Exe", &exe),
        ("TaskArgs", spec.args),
        ("User", &user),
        ("Name", spec.name),
        ("Kill", spec.kill.unwrap_or("")),
        ("CopySrc", &src),
        ("CopyDst", &dst),
    ], true)
}

const JOIN_PERF_PS1: &str = r#"param([string]$User)
# ASCII only: Windows PowerShell 5.1 reads scripts in the ANSI code page.
try {
    $members = Get-LocalGroupMember -SID 'S-1-5-32-559' -ErrorAction SilentlyContinue
    if ($members | Where-Object { $_.Name -eq $User }) { exit 0 }
    Add-LocalGroupMember -SID 'S-1-5-32-559' -Member $User -ErrorAction Stop
    exit 0
} catch {
    exit 3
}
"#;

/// Add the current user to "Performance Log Users" (one UAC prompt); takes
/// effect after signing out and in.
pub fn join_perf_log_users() -> Result<(), String> {
    run_ps(JOIN_PERF_PS1, &[("User", &current_user())], true)
}

/// Usuwa zadanie (i zatrzymuje proces) — jedno pytanie UAC.
pub fn remove(name: &str, kill: Option<&str>) -> Result<(), String> {
    run_ps(REMOVE_PS1, &[("Name", name), ("Kill", kill.unwrap_or(""))], true)
}

/// Uruchamia skrypt PowerShell (z UAC, gdy `elevated`) i czeka na wynik.
/// Argumenty idą w zmiennych środowiskowych — bez kłopotów z cudzysłowami i spacjami.
fn run_ps(script: &str, args: &[(&str, &str)], elevated: bool) -> Result<(), String> {
    let path = std::env::temp_dir().join(format!("usbdctl-task-{}.ps1", std::process::id()));
    std::fs::write(&path, script).map_err(|e| e.to_string())?;
    let mut inner = format!("-NoProfile -ExecutionPolicy Bypass -File \"{}\"", path.display());
    let mut cmd = Command::new("powershell");
    for (i, (name, value)) in args.iter().enumerate() {
        let var = format!("TR_ARG{i}");
        cmd.env(&var, value);
        inner += &format!(" -{name} \"${{env:{var}}}\"");
    }
    // zewnętrzny PowerShell (bez uprawnień) wstawia wartości zmiennych do linii poleceń procesu z uprawnieniami
    let outer = format!(
        "try {{ $p = Start-Process powershell {}-WindowStyle Hidden -Wait -PassThru -ArgumentList \"{}\"; exit $p.ExitCode }} catch {{ exit 1223 }}",
        if elevated { "-Verb RunAs " } else { "" },
        inner.replace('"', "`\"")
    );
    let status = hidden(cmd.args(["-NoProfile", "-Command", &outer])).status().map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&path);
    match status?.code() {
        Some(0) => Ok(()),
        Some(1223) => Err("the administrator (UAC) prompt was cancelled".into()),
        Some(c) => Err(format!("the background task was not set up (code {c})")),
        None => Err("setting up the task was interrupted".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_args_survive_quoting() {
        // ta sama ścieżka co przy UAC, tylko bez podnoszenia uprawnień
        let out = std::env::temp_dir().join("usbdctl-task-args.txt");
        let _ = std::fs::remove_file(&out);
        let script = "param([string]$A, [string]$B, [string]$C, [string]$Out)\n\
                      [IO.File]::WriteAllText($Out, $A + '|' + $B + '|' + $C)\nexit 0\n";
        let a = r"C:\Program Files\Tro Feo's $dir\LibreHardwareMonitor.exe";
        let b = r"PC-1\Jan Kowalski";
        run_ps(script, &[("A", a), ("B", b), ("C", ""), ("Out", &out.display().to_string())], false).unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap(), format!("{a}|{b}|"));
        let _ = std::fs::remove_file(&out);
        assert!(run_ps("exit 3", &[], false).is_err());
    }

    #[test]
    fn scripts_parse() {
        for (name, body) in [("register", REGISTER_PS1), ("remove", REMOVE_PS1), ("join", JOIN_PERF_PS1)] {
            let path = std::env::temp_dir().join(format!("usbdctl-parse-{name}.ps1"));
            std::fs::write(&path, body).unwrap();
            let cmd = "$e = $null; [void][System.Management.Automation.Language.Parser]::ParseFile($env:TR_P, [ref]$null, [ref]$e); exit $e.Count";
            let st = Command::new("powershell").args(["-NoProfile", "-Command", cmd]).env("TR_P", &path).status().unwrap();
            assert!(st.success(), "{name}: syntax errors");
            let _ = std::fs::remove_file(&path);
        }
    }

    #[test]
    fn process_check() {
        assert!(process_running("explorer.exe") || process_running("System"));
        assert!(!process_running("no-such-process-123.exe"));
    }
}
