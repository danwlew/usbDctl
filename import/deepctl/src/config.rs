//! Ustawienia z pliku TOML.

use crate::protocol::Mode;
use serde::Deserialize;
use std::path::Path;

/// Treść domyślnego pliku ustawień (zapisywana obok exe, gdy go brak).
pub const DEFAULT_TOML: &str = include_str!("../config.toml");

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Auto,
    Lhm,
    Fallback,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Step {
    #[serde(deserialize_with = "de_mode")]
    pub mode: Mode,
    #[serde(default = "ten")]
    pub seconds: f64,
    /// pomiń krok, gdy użycie CPU/GPU poniżej progu [%]
    #[serde(default)]
    pub min_usage: Option<f64>,
}

fn ten() -> f64 {
    10.0
}

fn de_mode<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Mode, D::Error> {
    let s = String::deserialize(d)?;
    Mode::parse(&s).map_err(serde::de::Error::custom)
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub interval_ms: u64,
    pub fahrenheit: bool,
    pub source: SourceKind,
    pub lhm_url: String,
    pub gpu_match: String,
    pub cpu_fan_match: String,
    /// konkretny czujnik obrotów (identyfikator z LHM); puste = według `cpu_fan_match`
    pub cpu_fan_sensor: String,
    pub rotation: Vec<Step>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            interval_ms: 1000,
            fahrenheit: false,
            source: SourceKind::Auto,
            lhm_url: "http://127.0.0.1:8085/data.json".into(),
            gpu_match: String::new(),
            cpu_fan_match: "cpu".into(),
            cpu_fan_sensor: String::new(),
            rotation: vec![
                Step { mode: Mode::Cpu, seconds: 10.0, min_usage: None },
                Step { mode: Mode::Gpu, seconds: 10.0, min_usage: None },
            ],
        }
    }
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        let cfg: Config = toml::from_str(text).map_err(|e| e.to_string())?;
        if !(200..=10_000).contains(&cfg.interval_ms) {
            return Err("interval_ms musi być w zakresie 200–10000".into());
        }
        if cfg.rotation.is_empty() {
            return Err("rotation nie może być pusta".into());
        }
        for (i, s) in cfg.rotation.iter().enumerate() {
            if s.seconds <= 0.0 {
                return Err(format!("rotation #{}: seconds musi być > 0", i + 1));
            }
        }
        Ok(cfg)
    }

    /// Zapis do TOML z komentarzami (używany przez konfigurator).
    pub fn to_toml(&self) -> String {
        let q = |s: &str| toml::Value::String(s.to_string()).to_string();
        let src = match self.source {
            SourceKind::Auto => "auto",
            SourceKind::Lhm => "lhm",
            SourceKind::Fallback => "fallback",
        };
        let mut o = String::from(
            "# deepctl — ustawienia (zapisane przez konfigurator).\n\
             # Zmiany działają od razu — program sam przeładowuje plik.\n\n",
        );
        o += &format!("interval_ms = {}        # co ile odświeżać ekran (200–10000)\n", self.interval_ms);
        o += &format!("fahrenheit = {}\n", self.fahrenheit);
        o += &format!("source = {}           # auto | lhm | fallback\n", q(src));
        o += &format!("lhm_url = {}\n", q(&self.lhm_url));
        o += &format!("gpu_match = {}            # fragment nazwy karty, gdy jest kilka\n", q(&self.gpu_match));
        o += &format!("cpu_fan_match = {}     # fragment nazwy wentylatora CPU w LHM\n", q(&self.cpu_fan_match));
        o += &format!("cpu_fan_sensor = {}    # konkretny czujnik obrotów; puste = według cpu_fan_match\n",
                      q(&self.cpu_fan_sensor));
        o += "\n# Kroki rotacji, po kolei. mode: cpu | cpu_fan | gpu | test\n\
              # min_usage (opcjonalnie): pokazuj krok tylko, gdy użycie CPU/GPU >= próg [%].\n";
        for s in &self.rotation {
            o += &format!("\n[[rotation]]\nmode = {}\nseconds = {}\n", q(s.mode.name()), s.seconds);
            if let Some(m) = s.min_usage {
                o += &format!("min_usage = {m}\n");
            }
        }
        o
    }

    /// Wczytuje plik; brak pliku = ustawienia domyślne.
    pub fn load(path: &Path) -> Result<Config, String> {
        match std::fs::read_to_string(path) {
            Ok(t) => Config::parse(&t).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_parses() {
        let c = Config::parse(DEFAULT_TOML).unwrap();
        assert_eq!(c.rotation.len(), 2);
        assert_eq!(c.rotation[1].min_usage, Some(20.0));
    }

    #[test]
    fn to_toml_round_trip() {
        let mut c = Config::parse(DEFAULT_TOML).unwrap();
        c.gpu_match = "RTX \"4070\"".into();
        c.fahrenheit = true;
        c.cpu_fan_sensor = "/lpc/nct6799d/fan/1".into();
        c.rotation.push(Step { mode: Mode::CpuFan, seconds: 2.5, min_usage: Some(55.0) });
        assert_eq!(Config::parse(&c.to_toml()).unwrap(), c);
    }

    #[test]
    fn rejects_bad_values() {
        assert!(Config::parse("interval_ms = 50").is_err());
        assert!(Config::parse("rotation = []").is_err());
        assert!(Config::parse("[[rotation]]\nmode = \"psu\"").is_err());
        assert!(Config::parse("typo = 1").is_err());
    }
}
