//! Saved pages ("presets"): bundled examples plus the user's own, stored as
//! TOML files in a `presets` folder next to the program.

use crate::config::{Config, Page};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// A page together with the canvas size it was designed for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub page: Page,
}

/// Where a preset came from.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Bundled,
    File(PathBuf),
}

const BUNDLED: &[&str] = &[
    include_str!("../assets/presets/gauges.toml"),
    include_str!("../assets/presets/task-manager.toml"),
    include_str!("../assets/presets/clock.toml"),
    include_str!("../assets/presets/instruments.toml"),
    include_str!("../assets/presets/osd-fps.toml"),
    include_str!("../assets/presets/gaming.toml"),
];

impl Preset {
    /// Parse a preset file; a full `config.toml` is accepted too (its first
    /// page, designed for the 9.16" panel).
    pub fn parse(text: &str) -> Result<Self> {
        if let Ok(p) = toml::from_str::<Preset>(text) {
            return Ok(p);
        }
        let cfg = Config::parse(text).context("not a preset or a usbdctl config")?;
        let page = cfg.pages.into_iter().next().context("config has no page")?;
        Ok(Preset { name: page.name.clone(), width: 1920, height: 462, page })
    }

    pub fn to_toml(&self) -> String {
        format!("# usbdctl preset\n{}", toml::to_string_pretty(self).expect("preset serializes"))
    }

    /// The page scaled from the preset's canvas to `w` x `h`: elements keep
    /// their aspect (uniform scale, centred); the grid is unchanged.
    pub fn page_for(&self, w: u32, h: u32) -> Page {
        scale_page(&self.page, (self.width, self.height), (w, h))
    }
}

/// Scale and centre free elements from one canvas size to another.
pub fn scale_page(page: &Page, from: (u32, u32), to: (u32, u32)) -> Page {
    let mut p = page.clone();
    if from == to || from.0 == 0 || from.1 == 0 {
        return p;
    }
    let s = (to.0 as f32 / from.0 as f32).min(to.1 as f32 / from.1 as f32);
    let ox = (to.0 as f32 - from.0 as f32 * s) / 2.0;
    let oy = (to.1 as f32 - from.1 as f32 * s) / 2.0;
    for e in &mut p.elements {
        e.x = (e.x * s + ox).round();
        e.y = (e.y * s + oy).round();
        e.w = (e.w * s).round().max(4.0);
        e.h = (e.h * s).round().max(4.0);
        e.size *= s;
        e.thickness *= s;
        if e.radius > 0.0 {
            e.radius *= s;
        }
    }
    p
}

/// Folder with the user's presets.
pub fn dir() -> PathBuf {
    crate::exe_dir().join("presets")
}

/// Bundled presets followed by the user's (sorted by name).
pub fn list() -> Vec<(Source, Preset)> {
    let mut out: Vec<(Source, Preset)> = BUNDLED
        .iter()
        .filter_map(|t| Preset::parse(t).ok())
        .map(|p| (Source::Bundled, p))
        .collect();
    let mut user: Vec<(Source, Preset)> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("toml")))
        .filter_map(|p| {
            let preset = Preset::parse(&std::fs::read_to_string(&p).ok()?).ok()?;
            Some((Source::File(p), preset))
        })
        .collect();
    user.sort_by_key(|(_, p)| p.name.to_lowercase());
    out.extend(user);
    out
}

/// File name for a preset name ("My theme!" -> "My theme_.toml").
pub fn file_name(name: &str) -> String {
    let clean: String = name.trim().chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect();
    format!("{}.toml", if clean.is_empty() { "preset".into() } else { clean })
}

/// Save `page` (designed on a `w` x `h` canvas) as a preset in `folder`.
pub fn save_in(folder: &Path, name: &str, page: &Page, w: u32, h: u32) -> Result<PathBuf> {
    if name.trim().is_empty() {
        bail!("preset name is empty");
    }
    std::fs::create_dir_all(folder).with_context(|| format!("create {}", folder.display()))?;
    let mut page = page.clone();
    page.name = name.trim().to_string();
    let preset = Preset { name: name.trim().to_string(), width: w, height: h, page };
    let path = folder.join(file_name(name));
    std::fs::write(&path, preset.to_toml()).with_context(|| format!("write {}", path.display()))?;
    Ok(path)
}

pub fn save(name: &str, page: &Page, w: u32, h: u32) -> Result<PathBuf> {
    save_in(&dir(), name, page, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Element, ElementKind};

    #[test]
    fn bundled_presets_parse() {
        let list = list();
        assert!(list.iter().filter(|(s, _)| *s == Source::Bundled).count() >= BUNDLED.len());
        for (_, p) in list.iter().filter(|(s, _)| *s == Source::Bundled) {
            let mut cfg = Config::default_config();
            cfg.pages = vec![p.page.clone()];
            cfg.validate().unwrap();
        }
    }

    #[test]
    fn save_and_reload_round_trip() {
        let dir = std::env::temp_dir().join("usbdctl-preset-test");
        let _ = std::fs::remove_dir_all(&dir);
        let mut page = Page::default();
        page.elements.push(Element::new(ElementKind::Gauge, 10.0, 20.0));
        let path = save_in(&dir, "My theme!", &page, 1280, 480).unwrap();
        assert_eq!(path.file_name().unwrap(), "My theme_.toml");
        let back = Preset::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!((back.name.as_str(), back.width, back.height), ("My theme!", 1280, 480));
        assert_eq!(back.page.elements, page.elements);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scaling_keeps_aspect_and_centres() {
        let mut page = Page::default();
        let mut e = Element::new(ElementKind::Gauge, 0.0, 0.0);
        (e.w, e.h) = (480.0, 480.0);
        page.elements.push(e);
        let p = scale_page(&page, (1280, 480), (1920, 462));
        let e = &p.elements[0];
        assert_eq!((e.w, e.h), (462.0, 462.0)); // 480 * 0.9625
        assert_eq!(e.x, 344.0); // (1920 - 1232) / 2
        assert_eq!(e.y, 0.0);
    }
}
