//! deepctl-bg.exe — ta sama pętla bez okna konsoli, do autostartu.
//! Ustawienia: config.toml obok exe; dziennik: deepctl.log obok exe.
#![windows_subsystem = "windows"]

use deepctl::{error, exe_dir, log_to_file, run, RunOptions};

fn main() {
    let dir = exe_dir();
    let _ = log_to_file(&dir.join("deepctl.log"));
    if let Err(e) = run(RunOptions { config: dir.join("config.toml"), dry_run: false }) {
        error!("{e}");
        std::process::exit(1);
    }
}
