//! trofeo - drive a Thermalright Trofeo Vision LCD without TRCC.

pub mod config;
pub mod device;
pub mod lhm;
pub mod render;
pub mod runner;
pub mod stats;
pub mod task;
pub mod widgets;
pub mod winperf;

/// Folder of the running executable (config.toml lives there).
pub fn exe_dir() -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| ".".into())
}
