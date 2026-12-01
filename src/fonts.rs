//! Installed Windows fonts by family name, with bold/italic variants.
//!
//! The registry lists every face as "Family [Bold] [Italic] (TrueType)" ->
//! file. Faces are loaded lazily and cached.

use ab_glyph::{FontArc, FontVec};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

const FONTS_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";

#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub path: PathBuf,
}

pub struct FontBook {
    faces: Vec<Face>,
    cache: Mutex<HashMap<PathBuf, Option<FontArc>>>,
}

/// Split a registry name like "Segoe UI Bold Italic (TrueType)".
pub fn parse_face_name(name: &str) -> Option<(String, bool, bool)> {
    let base = match name.rfind(" (") {
        Some(i) if name.ends_with(')') => &name[..i],
        _ => name,
    };
    // Font collections ("Cambria & Cambria Math") - keep the first family.
    let base = base.split(" & ").next()?.trim();
    let (base, italic) = match base.strip_suffix(" Italic").or_else(|| base.strip_suffix(" Oblique")) {
        Some(b) => (b, true),
        None => (base, false),
    };
    let (base, bold) = match base.strip_suffix(" Bold") {
        Some(b) => (b, true),
        None => (base, false),
    };
    (!base.is_empty()).then(|| (base.to_string(), bold, italic))
}

impl FontBook {
    /// Fonts installed for all users and for the current user.
    pub fn system() -> Self {
        let windir = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let mut faces = Vec::new();
        for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            let Ok(key) = RegKey::predef(hive).open_subkey(FONTS_KEY) else { continue };
            for (name, value) in key.enum_values().flatten() {
                let file = value.to_string();
                let lower = file.to_ascii_lowercase();
                if !(lower.ends_with(".ttf") || lower.ends_with(".otf") || lower.ends_with(".ttc")) {
                    continue;
                }
                let Some((family, bold, italic)) = parse_face_name(&name) else { continue };
                let p = PathBuf::from(&file);
                let path = if p.is_absolute() { p } else { windir.join("Fonts").join(p) };
                faces.push(Face { family, bold, italic, path });
            }
        }
        Self::from_faces(faces)
    }

    pub fn from_faces(faces: Vec<Face>) -> Self {
        Self { faces, cache: Mutex::new(HashMap::new()) }
    }

    /// Sorted unique family names.
    pub fn families(&self) -> Vec<String> {
        let mut f: Vec<String> = self.faces.iter().map(|f| f.family.clone()).collect();
        f.sort_by_key(|s| s.to_lowercase());
        f.dedup();
        f
    }

    /// Best face of `family`: exact style, else regular, else any.
    pub fn face(&self, family: &str, bold: bool, italic: bool) -> Option<&Face> {
        let same: Vec<&Face> = self.faces.iter().filter(|f| f.family.eq_ignore_ascii_case(family)).collect();
        same.iter()
            .find(|f| f.bold == bold && f.italic == italic)
            .or_else(|| same.iter().find(|f| f.bold == bold))
            .or_else(|| same.iter().find(|f| !f.bold && !f.italic))
            .or_else(|| same.first())
            .copied()
    }

    /// Load `family` in the requested style, falling back to Segoe UI / Arial.
    pub fn get(&self, family: &str, bold: bool, italic: bool) -> Option<FontArc> {
        let face = self
            .face(family, bold, italic)
            .or_else(|| self.face("Segoe UI", bold, italic))
            .or_else(|| self.face("Arial", bold, italic))?;
        self.load(&face.path)
    }

    pub fn load(&self, path: &Path) -> Option<FontArc> {
        let mut cache = self.cache.lock().unwrap();
        cache
            .entry(path.to_path_buf())
            .or_insert_with(|| {
                let bytes = std::fs::read(path).ok()?;
                FontVec::try_from_vec_and_index(bytes, 0).ok().map(FontArc::new)
            })
            .clone()
    }
}

/// Shared catalogue of the installed fonts.
pub fn book() -> &'static FontBook {
    static BOOK: OnceLock<FontBook> = OnceLock::new();
    BOOK.get_or_init(FontBook::system)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_registry_names() {
        assert_eq!(parse_face_name("Segoe UI Bold Italic (TrueType)"), Some(("Segoe UI".into(), true, true)));
        assert_eq!(parse_face_name("Arial (TrueType)"), Some(("Arial".into(), false, false)));
        assert_eq!(parse_face_name("Segoe UI Semibold (TrueType)"), Some(("Segoe UI Semibold".into(), false, false)));
        assert_eq!(parse_face_name("Cambria & Cambria Math (TrueType)"), Some(("Cambria".into(), false, false)));
        assert_eq!(parse_face_name("Consolas Italic (TrueType)"), Some(("Consolas".into(), false, true)));
    }

    #[test]
    fn picks_style_with_fallbacks() {
        let f = |family: &str, bold, italic, file: &str| Face { family: family.into(), bold, italic, path: file.into() };
        let book = FontBook::from_faces(vec![
            f("Arial", false, false, "arial.ttf"),
            f("Arial", true, false, "arialbd.ttf"),
            f("Arial", true, true, "arialbi.ttf"),
            f("Bahnschrift", false, false, "bahnschrift.ttf"),
        ]);
        assert_eq!(book.face("arial", true, true).unwrap().path, PathBuf::from("arialbi.ttf"));
        assert_eq!(book.face("Arial", false, true).unwrap().path, PathBuf::from("arial.ttf"));
        assert_eq!(book.face("Bahnschrift", true, false).unwrap().path, PathBuf::from("bahnschrift.ttf"));
        assert_eq!(book.families(), vec!["Arial".to_string(), "Bahnschrift".to_string()]);
    }

    #[test]
    fn system_has_segoe_ui_bold() {
        let book = FontBook::system();
        assert!(book.families().iter().any(|f| f == "Segoe UI"));
        assert!(book.get("Segoe UI", true, false).is_some());
        assert!(book.get("No Such Family", false, false).is_some(), "falls back to Segoe UI");
    }
}
