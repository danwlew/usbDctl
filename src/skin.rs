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
