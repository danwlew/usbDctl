//! Skins: colour palettes and shapes shared by tiles and free elements.

use crate::config::Style;
use crate::textures::Texture;
use image::Rgb;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Skin {
    /// Canvas background.
    pub bg: Rgb<u8>,
    /// Tile / card fill.
    pub card: Rgb<u8>,
    /// Main text.
    pub fg: Rgb<u8>,
    /// Titles, labels.
    pub dim: Rgb<u8>,
    /// Empty part of bars and gauges.
    pub track: Rgb<u8>,
    /// Square cards, edge stripe, plain graphs (the original look).
    pub square: bool,
    /// Hairline around cards: colour and alpha (alpha 0 = none).
    pub edge: Rgb<u8>,
    pub edge_alpha: u8,
    /// Soft glow around cards in the tile's accent colour.
    pub glow: bool,
    /// Font family for tiles (None = Segoe UI).
    pub font: Option<&'static str>,
    /// Card tint alpha over a background image (frosted glass).
    pub glass_alpha: u8,
    /// Texture of the canvas background (base `bg`, second colour given).
    pub bg_texture: Option<(Texture, Rgb<u8>)>,
    /// Texture of the cards (base `card`, second colour given).
    pub card_texture: Option<(Texture, Rgb<u8>)>,
    /// Metal bezel around cards and instruments: (light, dark).
    pub bezel: Option<(Rgb<u8>, Rgb<u8>)>,
    /// Rivets in the card corners.
    pub rivets: bool,
    /// Classical gold frame with corner flourishes.
    pub ornaments: Option<Rgb<u8>>,
    /// Pull tile accent colours towards this colour by this amount.
    pub tint: Option<(Rgb<u8>, f32)>,
    /// Gauges and dials drawn as analog instruments (face, scale, needle).
    pub needle: bool,
    /// Instrument face, scale ink and pointer colours.
    pub face: Rgb<u8>,
    pub ink: Rgb<u8>,
    pub pointer: Rgb<u8>,
    /// Soft drop shadow under cards (Material).
    pub shadow: bool,
    /// Windows 2000 chrome: raised 3D border and a title bar with this gradient.
    pub win_chrome: Option<(Rgb<u8>, Rgb<u8>)>,
    /// Marquee light bulbs around cards (Vegas).
    pub bulbs: Option<Rgb<u8>>,
    /// Monochrome phosphor screen with scanlines (Pip-Boy): the whole frame is
    /// turned into shades of this colour.
    pub phosphor: Option<Rgb<u8>>,
}

impl Skin {
    /// A tile accent colour adjusted to the skin (muted towards sepia/brass).
    pub fn tint(&self, c: Rgb<u8>) -> Rgb<u8> {
        match self.tint {
            Some((to, k)) => Rgb(std::array::from_fn(|i| (c.0[i] as f32 + (to.0[i] as f32 - c.0[i] as f32) * k).round() as u8)),
            None => c,
        }
    }

    /// Light background (dark text) skins.
    pub fn is_light(&self) -> bool {
        luma(self.bg) > 140.0
    }

    /// Temperature colour: green, amber, red (darker on light cards, where
    /// tile text is drawn).
    pub fn heat(&self, t: f32) -> Rgb<u8> {
        let light = luma(self.card) > 140.0;
        if t < 60.0 {
            if light { rgb(24, 140, 84) } else { rgb(96, 214, 140) }
        } else if t < 80.0 {
            if light { rgb(196, 118, 0) } else { rgb(255, 190, 70) }
        } else if light {
            rgb(204, 48, 48)
        } else {
            rgb(255, 90, 90)
        }
    }
}

pub fn luma(c: Rgb<u8>) -> f32 {
    (c.0[0] as f32 * 299.0 + c.0[1] as f32 * 587.0 + c.0[2] as f32 * 114.0) / 1000.0
}

/// Text colours that read well on a background of luminance `bg_luma`:
/// (main, dimmed).
pub fn text_on(bg_luma: f32) -> (Rgb<u8>, Rgb<u8>) {
    if bg_luma > 140.0 {
        (rgb(28, 32, 44), rgb(96, 104, 120))
    } else {
        (rgb(236, 238, 244), rgb(150, 156, 170))
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> Rgb<u8> {
    Rgb([r, g, b])
}

pub const MODERN: Skin = Skin {
    bg: rgb(13, 14, 18),
    card: rgb(27, 29, 36),
    fg: rgb(236, 238, 244),
    dim: rgb(150, 156, 170),
    track: rgb(46, 50, 61),
    square: false,
    edge: rgb(255, 255, 255),
    edge_alpha: 14,
    glow: false,
    font: None,
    glass_alpha: 165,
    bg_texture: None,
    card_texture: None,
    bezel: None,
    rivets: false,
    ornaments: None,
    tint: None,
    needle: false,
    face: rgb(236, 226, 200),
    ink: rgb(40, 32, 24),
    pointer: rgb(170, 30, 25),
    shadow: false,
    win_chrome: None,
    bulbs: None,
    phosphor: None,
};

pub const CLASSIC: Skin = Skin { square: true, edge_alpha: 0, ..MODERN };

pub const LIGHT: Skin = Skin {
    bg: rgb(229, 232, 238),
    card: rgb(252, 252, 254),
    fg: rgb(28, 32, 44),
    dim: rgb(104, 112, 128),
    track: rgb(218, 223, 232),
    square: false,
    edge: rgb(0, 0, 0),
    edge_alpha: 22,
    glow: false,
    font: None,
    glass_alpha: 190,
    ..MODERN
};

pub const MIDNIGHT: Skin = Skin {
    bg: rgb(8, 13, 28),
    card: rgb(17, 27, 51),
    fg: rgb(226, 234, 252),
    dim: rgb(128, 148, 190),
    track: rgb(34, 48, 82),
    square: false,
    edge: rgb(120, 160, 255),
    edge_alpha: 30,
    glow: false,
    font: None,
    glass_alpha: 170,
    ..MODERN
};

pub const NEON: Skin = Skin {
    bg: rgb(2, 2, 6),
    card: rgb(10, 10, 18),
    fg: rgb(240, 244, 255),
    dim: rgb(140, 146, 170),
    track: rgb(30, 32, 48),
    square: false,
    edge: rgb(255, 255, 255),
    edge_alpha: 0,
    glow: true,
    font: None,
    glass_alpha: 190,
    ..MODERN
};

pub const RETRO: Skin = Skin {
    bg: rgb(30, 22, 14),
    card: rgb(222, 204, 168),
    fg: rgb(52, 38, 24),
    dim: rgb(120, 92, 60),
    track: rgb(196, 176, 140),
    square: false,
    edge: rgb(120, 86, 46),
    edge_alpha: 170,
    glow: false,
    font: Some("Georgia"),
    glass_alpha: 175,
    bg_texture: Some((Texture::Wood, rgb(14, 9, 5))),
    card_texture: Some((Texture::Paper, rgb(176, 146, 100))),
    tint: Some((rgb(150, 100, 50), 0.35)),
    ..MODERN
};

pub const BRASS: Skin = Skin {
    bg: rgb(52, 32, 18),
    card: rgb(44, 30, 19),
    fg: rgb(242, 226, 192),
    dim: rgb(196, 166, 116),
    track: rgb(74, 54, 34),
    square: false,
    edge: rgb(0, 0, 0),
    edge_alpha: 0,
    glow: false,
    font: Some("Cambria"),
    glass_alpha: 190,
    bg_texture: Some((Texture::Wood, rgb(20, 11, 6))),
    card_texture: Some((Texture::Brushed, rgb(70, 52, 34))),
    bezel: Some((rgb(240, 208, 136), rgb(118, 82, 32))),
    rivets: true,
    ornaments: None,
    tint: Some((rgb(206, 160, 86), 0.3)),
    needle: true,
    face: rgb(238, 228, 202),
    ink: rgb(38, 28, 18),
    pointer: rgb(168, 28, 22),
    ..MODERN
};

pub const ANTIQUE: Skin = Skin {
    bg: rgb(214, 208, 198),
    card: rgb(240, 236, 228),
    fg: rgb(44, 36, 28),
    dim: rgb(116, 100, 82),
    track: rgb(216, 206, 190),
    square: false,
    edge: rgb(176, 141, 70),
    edge_alpha: 160,
    glow: false,
    font: Some("Palatino Linotype"),
    glass_alpha: 200,
    bg_texture: Some((Texture::Marble, rgb(150, 140, 126))),
    card_texture: Some((Texture::Marble, rgb(198, 188, 172))),
    bezel: None,
    rivets: false,
    ornaments: Some(rgb(176, 141, 70)),
    tint: Some((rgb(150, 112, 54), 0.3)),
    needle: true,
    face: rgb(248, 244, 234),
    ink: rgb(58, 46, 34),
    pointer: rgb(30, 26, 22),
    ..MODERN
};

/// Green phosphor terminal: monochrome, glowing, scanlines, monospace.
pub const PIPBOY: Skin = Skin {
    bg: rgb(4, 10, 6),
    card: rgb(8, 22, 12),
    fg: rgb(200, 255, 210),
    dim: rgb(110, 170, 120),
    track: rgb(22, 48, 28),
    edge: rgb(120, 255, 150),
    edge_alpha: 60,
    glow: true,
    font: Some("Consolas"),
    glass_alpha: 200,
    phosphor: Some(rgb(70, 255, 120)),
    face: rgb(10, 30, 16),
    ink: rgb(200, 255, 210),
    pointer: rgb(255, 255, 255),
    ..MODERN
};

/// Casino marquee: burgundy cards, gold trim, light bulbs around the edge.
pub const VEGAS: Skin = Skin {
    bg: rgb(14, 5, 18),
    card: rgb(74, 10, 30),
    fg: rgb(255, 244, 220),
    dim: rgb(246, 196, 120),
    track: rgb(44, 6, 20),
    edge: rgb(232, 182, 72),
    edge_alpha: 230,
    font: Some("Bahnschrift"),
    glass_alpha: 200,
    bulbs: Some(rgb(255, 216, 120)),
    tint: Some((rgb(255, 200, 90), 0.2)),
    ..MODERN
};

/// Material Design: white cards with a soft shadow on light grey, Roboto.
pub const MATERIAL: Skin = Skin {
    bg: rgb(236, 239, 243),
    card: rgb(255, 255, 255),
    fg: rgb(33, 33, 33),
    dim: rgb(112, 117, 122),
    track: rgb(224, 228, 233),
    edge: rgb(0, 0, 0),
    edge_alpha: 0,
    font: Some("Roboto"),
    glass_alpha: 215,
    shadow: true,
    ..MODERN
};

/// Windows 2000: teal desktop, grey 3D windows with a blue title bar, Tahoma.
pub const WIN2000: Skin = Skin {
    bg: rgb(58, 110, 165),
    card: rgb(212, 208, 200),
    fg: rgb(0, 0, 0),
    dim: rgb(64, 64, 64),
    track: rgb(255, 255, 255),
    square: true,
    edge_alpha: 0,
    font: Some("Tahoma"),
    glass_alpha: 230,
    win_chrome: Some((rgb(10, 36, 106), rgb(166, 202, 240))),
    ..MODERN
};

/// KDE Plasma (Breeze Dark) over a flowing blue wallpaper.
pub const PLASMA: Skin = Skin {
    bg: rgb(16, 24, 54),
    card: rgb(26, 30, 40),
    fg: rgb(239, 240, 241),
    dim: rgb(161, 169, 177),
    track: rgb(58, 64, 74),
    edge: rgb(61, 174, 233),
    edge_alpha: 70,
    font: Some("Noto Sans"),
    glass_alpha: 190,
    bg_texture: Some((Texture::Plasma, rgb(70, 96, 200))),
    card_texture: Some((Texture::Plasma, rgb(42, 50, 82))),
    ..MODERN
};

pub fn skin(style: Style) -> &'static Skin {
    match style {
        Style::Modern => &MODERN,
        Style::Classic => &CLASSIC,
        Style::Light => &LIGHT,
        Style::Midnight => &MIDNIGHT,
        Style::Neon => &NEON,
        Style::Retro => &RETRO,
        Style::Brass => &BRASS,
        Style::Antique => &ANTIQUE,
        Style::Pipboy => &PIPBOY,
        Style::Vegas => &VEGAS,
        Style::Material => &MATERIAL,
        Style::Win2000 => &WIN2000,
        Style::Plasma => &PLASMA,
    }
}

// ---- skin files (export / import) -------------------------------------------

/// A skin as a TOML file. Every field is optional: what is left out comes from
/// `based_on` (a built-in skin, default `modern`). Colours are "#rrggbb"; an
/// empty string turns an optional part off.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SkinFile {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub based_on: Option<Style>,
    pub bg: Option<String>,
    pub card: Option<String>,
    pub fg: Option<String>,
    pub dim: Option<String>,
    pub track: Option<String>,
    pub square: Option<bool>,
    pub edge: Option<String>,
    pub edge_alpha: Option<u8>,
    pub glow: Option<bool>,
    /// Font family ("" = Segoe UI).
    pub font: Option<String>,
    pub glass_alpha: Option<u8>,
    /// "" / wood / paper / marble / brushed / plasma
    pub bg_texture: Option<String>,
    pub bg_texture_color: Option<String>,
    pub card_texture: Option<String>,
    pub card_texture_color: Option<String>,
    /// Metal bezel light and dark colours ("" = none).
    pub bezel_light: Option<String>,
    pub bezel_dark: Option<String>,
    pub rivets: Option<bool>,
    pub ornaments: Option<String>,
    pub tint: Option<String>,
    pub tint_amount: Option<f32>,
    pub needle: Option<bool>,
    pub face: Option<String>,
    pub ink: Option<String>,
    pub pointer: Option<String>,
    pub shadow: Option<bool>,
    /// Windows 2000 title bar gradient ("" = no window chrome).
    pub title_from: Option<String>,
    pub title_to: Option<String>,
    pub bulbs: Option<String>,
    pub phosphor: Option<String>,
}

const TEXTURES: [(&str, Texture); 5] = [
    ("wood", Texture::Wood),
    ("paper", Texture::Paper),
    ("marble", Texture::Marble),
    ("brushed", Texture::Brushed),
    ("plasma", Texture::Plasma),
];

fn hex(c: Rgb<u8>) -> String {
    crate::config::to_hex(c)
}

fn opt_hex(c: Option<Rgb<u8>>) -> String {
    c.map(hex).unwrap_or_default()
}

fn color(field: &str, v: &str) -> Result<Rgb<u8>, String> {
    crate::config::parse_hex(v).ok_or_else(|| format!("{field}: \"{v}\" is not a #rrggbb colour"))
}

fn opt_color(field: &str, v: &str) -> Result<Option<Rgb<u8>>, String> {
    if v.trim().is_empty() { Ok(None) } else { color(field, v).map(Some) }
}

fn texture(field: &str, v: &str) -> Result<Option<Texture>, String> {
    let v = v.trim().to_ascii_lowercase();
    if v.is_empty() || v == "none" {
        return Ok(None);
    }
    TEXTURES.iter().find(|(n, _)| *n == v).map(|(_, t)| Some(*t)).ok_or_else(|| {
        format!("{field}: unknown texture \"{v}\" (wood, paper, marble, brushed, plasma or empty)")
    })
}

fn texture_name(t: Texture) -> &'static str {
    TEXTURES.iter().find(|(_, x)| *x == t).map_or("", |(n, _)| n)
}

impl SkinFile {
    /// Every field written out, so the file shows all there is to change.
    pub fn export(name: &str, based_on: Option<Style>, s: &Skin) -> Self {
        Self {
            name: name.to_string(),
            based_on,
            bg: Some(hex(s.bg)),
            card: Some(hex(s.card)),
            fg: Some(hex(s.fg)),
            dim: Some(hex(s.dim)),
            track: Some(hex(s.track)),
            square: Some(s.square),
            edge: Some(hex(s.edge)),
            edge_alpha: Some(s.edge_alpha),
            glow: Some(s.glow),
            font: Some(s.font.unwrap_or("").to_string()),
            glass_alpha: Some(s.glass_alpha),
            bg_texture: Some(s.bg_texture.map_or("", |t| texture_name(t.0)).to_string()),
            bg_texture_color: Some(s.bg_texture.map(|t| hex(t.1)).unwrap_or_default()),
            card_texture: Some(s.card_texture.map_or("", |t| texture_name(t.0)).to_string()),
            card_texture_color: Some(s.card_texture.map(|t| hex(t.1)).unwrap_or_default()),
            bezel_light: Some(opt_hex(s.bezel.map(|b| b.0))),
            bezel_dark: Some(opt_hex(s.bezel.map(|b| b.1))),
            rivets: Some(s.rivets),
            ornaments: Some(opt_hex(s.ornaments)),
            tint: Some(opt_hex(s.tint.map(|t| t.0))),
            tint_amount: Some(s.tint.map_or(0.0, |t| t.1)),
            needle: Some(s.needle),
            face: Some(hex(s.face)),
            ink: Some(hex(s.ink)),
            pointer: Some(hex(s.pointer)),
            shadow: Some(s.shadow),
            title_from: Some(opt_hex(s.win_chrome.map(|w| w.0))),
            title_to: Some(opt_hex(s.win_chrome.map(|w| w.1))),
            bulbs: Some(opt_hex(s.bulbs)),
            phosphor: Some(opt_hex(s.phosphor)),
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    pub fn to_toml(&self) -> String {
        let head = "# usbdctl skin. Colours are \"#rrggbb\"; an empty string turns a part off.\n\
                    # Textures: wood, paper, marble, brushed, plasma. Left-out fields come from based_on.\n\n";
        format!("{head}{}", toml::to_string(self).unwrap_or_default())
    }

    /// The skin this file describes. The font name is leaked (skins live for
    /// the whole run and are loaded once per change of the file).
    pub fn build(&self) -> Result<Skin, String> {
        let mut s = *skin(self.based_on.unwrap_or_default());
        macro_rules! col {
            ($f:ident) => {
                if let Some(v) = &self.$f {
                    s.$f = color(stringify!($f), v)?;
                }
            };
        }
        macro_rules! val {
            ($f:ident) => {
                if let Some(v) = self.$f {
                    s.$f = v;
                }
            };
        }
        col!(bg);
        col!(card);
        col!(fg);
        col!(dim);
        col!(track);
        col!(edge);
        col!(face);
        col!(ink);
        col!(pointer);
        val!(square);
        val!(edge_alpha);
        val!(glow);
        val!(glass_alpha);
        val!(rivets);
        val!(needle);
        val!(shadow);
        if let Some(f) = &self.font {
            s.font = (!f.trim().is_empty()).then(|| &*Box::leak(f.trim().to_string().into_boxed_str()));
        }
        let tex = |kind: &Option<String>, col: &Option<String>, cur: Option<(Texture, Rgb<u8>)>, field: &str| -> Result<Option<(Texture, Rgb<u8>)>, String> {
            let k = match kind {
                Some(k) => texture(field, k)?,
                None => cur.map(|c| c.0),
            };
            let c = match col.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                Some(c) => Some(color(&format!("{field}_color"), c)?),
                None => cur.map(|c| c.1),
            };
            match (k, c) {
                (Some(k), Some(c)) => Ok(Some((k, c))),
                (Some(_), None) => Err(format!("{field}: needs {field}_color")),
                _ => Ok(None),
            }
        };
        s.bg_texture = tex(&self.bg_texture, &self.bg_texture_color, s.bg_texture, "bg_texture")?;
        s.card_texture = tex(&self.card_texture, &self.card_texture_color, s.card_texture, "card_texture")?;
        // Pairs: both colours set = on, both empty = off.
        let pair = |a: &Option<String>, b: &Option<String>, cur: Option<(Rgb<u8>, Rgb<u8>)>, fa: &str, fb: &str| -> Result<Option<(Rgb<u8>, Rgb<u8>)>, String> {
            let a = match a { Some(v) => opt_color(fa, v)?, None => cur.map(|c| c.0) };
            let b = match b { Some(v) => opt_color(fb, v)?, None => cur.map(|c| c.1) };
            Ok(match (a, b) {
                (Some(a), Some(b)) => Some((a, b)),
                (Some(a), None) | (None, Some(a)) => Some((a, a)),
                (None, None) => None,
            })
        };
        s.bezel = pair(&self.bezel_light, &self.bezel_dark, s.bezel, "bezel_light", "bezel_dark")?;
        s.win_chrome = pair(&self.title_from, &self.title_to, s.win_chrome, "title_from", "title_to")?;
        if let Some(v) = &self.ornaments {
            s.ornaments = opt_color("ornaments", v)?;
        }
        if let Some(v) = &self.bulbs {
            s.bulbs = opt_color("bulbs", v)?;
        }
        if let Some(v) = &self.phosphor {
            s.phosphor = opt_color("phosphor", v)?;
        }
        if self.tint.is_some() || self.tint_amount.is_some() {
            let c = match &self.tint { Some(v) => opt_color("tint", v)?, None => s.tint.map(|t| t.0) };
            let k = self.tint_amount.unwrap_or(s.tint.map_or(0.3, |t| t.1)).clamp(0.0, 1.0);
            s.tint = c.filter(|_| k > 0.0).map(|c| (c, k));
        }
        Ok(s)
    }
}

/// Folder with the user's skins (`skins` next to the program).
pub fn dir() -> std::path::PathBuf {
    crate::exe_dir().join("skins")
}

/// File name for a skin name: letters, digits, '-', '_' and spaces kept.
pub fn file_stem(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect();
    let s = s.trim().to_string();
    if s.is_empty() { "skin".into() } else { s }
}

/// The user's skins: (name in the file, path), sorted by name.
pub fn list() -> Vec<(String, std::path::PathBuf)> {
    let mut out: Vec<_> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("toml")))
        .map(|p| {
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let name = std::fs::read_to_string(&p).ok().and_then(|t| SkinFile::parse(&t).ok()).map(|f| f.name).filter(|n| !n.is_empty());
            (name.unwrap_or(stem), p)
        })
        .collect();
    out.sort_by_key(|(n, _)| n.to_lowercase());
    out
}

/// Path of the user's skin `name` (file stem or the name inside the file).
pub fn path_of(name: &str) -> Option<std::path::PathBuf> {
    let p = dir().join(format!("{}.toml", file_stem(name)));
    if p.is_file() {
        return Some(p);
    }
    list().into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, p)| p)
}

/// Check a skin file and copy it into the skins folder. Returns the skin's name.
pub fn import(src: &std::path::Path) -> Result<String, String> {
    let text = std::fs::read_to_string(src).map_err(|e| format!("{}: {e}", src.display()))?;
    let mut f = SkinFile::parse(&text)?;
    f.build()?;
    if f.name.trim().is_empty() {
        f.name = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "skin".into());
    }
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let to = dir().join(format!("{}.toml", file_stem(&f.name)));
    std::fs::write(&to, f.to_toml()).map_err(|e| format!("{}: {e}", to.display()))?;
    Ok(f.name)
}

/// Write the skin in use (a built-in style, or the user's skin `custom`) to `to`.
pub fn export(style: Style, custom: &str, to: &std::path::Path) -> Result<(), String> {
    let f = match (!custom.is_empty()).then(|| path_of(custom)).flatten() {
        Some(p) => {
            let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
            let f = SkinFile::parse(&text)?;
            SkinFile::export(&f.name, f.based_on, &f.build()?)
        }
        None => SkinFile::export(&format!("{style:?}"), Some(style), skin(style)),
    };
    std::fs::write(to, f.to_toml()).map_err(|e| format!("{}: {e}", to.display()))
}

/// The skin to draw with: the user's skin `custom` when set and readable,
/// otherwise the built-in `style`. User skins are cached per file change.
pub fn resolve(style: Style, custom: &str) -> &'static Skin {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::SystemTime;
    type Cache = HashMap<String, (Option<SystemTime>, Option<&'static Skin>)>;
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    if custom.is_empty() {
        return skin(style);
    }
    let path = path_of(custom);
    let mtime = path.as_ref().and_then(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
    let mut cache = CACHE.lock().unwrap();
    let cache = cache.get_or_insert_with(HashMap::new);
    if let Some((t, s)) = cache.get(custom) {
        if *t == mtime {
            return s.unwrap_or(skin(style));
        }
    }
    let loaded = path.ok_or_else(|| format!("skin \"{custom}\" not found in {}", dir().display())).and_then(|p| {
        let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
        SkinFile::parse(&text)?.build()
    });
    let s = match loaded {
        Ok(s) => Some(&*Box::leak(Box::new(s))),
        Err(e) => {
            eprintln!("warning: skin \"{custom}\": {e}; using the built-in one");
            None
        }
    };
    cache.insert(custom.to_string(), (mtime, s));
    s.unwrap_or(skin(style))
}

#[cfg(test)]
mod file_tests {
    use super::*;

    #[test]
    fn export_import_round_trip() {
        for st in Style::ALL {
            let f = SkinFile::export("x", Some(st), skin(st));
            let back = SkinFile::parse(&f.to_toml()).unwrap();
            assert_eq!(back, f, "{st:?}");
            let built = back.build().unwrap();
            let orig = skin(st);
            // f32 tint goes through TOML text; compare the rest exactly.
            assert_eq!(Skin { tint: None, ..built }, Skin { tint: None, ..*orig }, "{st:?}");
            assert_eq!(built.tint.map(|t| t.0), orig.tint.map(|t| t.0));
        }
    }

    #[test]
    fn partial_file_and_errors() {
        let f = SkinFile::parse("name = \"Mine\"\nbased_on = \"pipboy\"\nphosphor = \"#ffb000\"\nbulbs = \"#ffffff\"\n").unwrap();
        let s = f.build().unwrap();
        assert_eq!(s.phosphor, Some(Rgb([255, 176, 0])));
        assert_eq!(s.bulbs, Some(Rgb([255, 255, 255])));
        assert_eq!(s.font, PIPBOY.font, "the rest from based_on");
        let off = SkinFile::parse("based_on = \"brass\"\nbezel_light = \"\"\nbezel_dark = \"\"\nbg_texture = \"\"").unwrap().build().unwrap();
        assert_eq!((off.bezel, off.bg_texture), (None, None));
        assert!(SkinFile::parse("bg = \"red\"").unwrap().build().is_err());
        assert!(SkinFile::parse("bg_texture = \"lava\"").unwrap().build().is_err());
        assert!(SkinFile::parse("colour = \"#000000\"").is_err(), "unknown keys are refused");
    }
}
