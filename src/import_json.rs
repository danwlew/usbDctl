//! Import of pages from JSON. Recognised formats:
//! * a usbdctl preset (`{name, width, height, page}`) - scaled to the canvas,
//! * a usbdctl page (`{name, cols, rows, tile, element, ...}`),
//! * a Thermal-Engine theme (MIT-licensed project by nathanielhernandez):
//!   its elements map onto usbdctl's free elements, the 1280x480 design is
//!   scaled and centred onto our canvas.

use crate::config::{Align, Element, ElementKind, Page};
use crate::presets::{Preset, scale_page};
use anyhow::{Context, Result};
use serde_json::Value;

/// Thermal-Engine sensor `source` -> usbdctl metric id.
fn metric(source: &str) -> String {
    match source {
        "cpu_percent" => "cpu.load",
        "cpu_temp" => "cpu.temp",
        "cpu_clock" => "cpu.clock",
        "cpu_power" => "cpu.power",
        "gpu_percent" => "gpu.load",
        "gpu_temp" => "gpu.temp",
        "gpu_clock" | "gpu_memory_clock" => "gpu.clock",
        "gpu_power" => "gpu.power",
        "ram_percent" => "mem.load",
        "net_upload" => "net.send",
        "net_download" => "net.recv",
        _ => "",
    }
    .to_string()
}

fn str_of<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}
fn num(v: &Value, k: &str) -> Option<f32> {
    v.get(k).and_then(Value::as_f64).map(|x| x as f32)
}
fn flag(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}
/// "#rrggbb" or "#rrggbbaa" -> "#rrggbb".
fn color(v: &Value, k: &str) -> Option<String> {
    let c = str_of(v, k)?.trim().trim_start_matches('#');
    let c = match c.len() {
        3 => c.chars().flat_map(|ch| [ch, ch]).collect::<String>(),
        6 | 8 => c[..6].to_string(),
        _ => return None,
    };
    u32::from_str_radix(&c, 16).ok().map(|_| format!("#{}", c.to_lowercase()))
}
fn opacity(v: &Value, k: &str) -> u8 {
    num(v, k).map(|o| o.clamp(0.0, 100.0) as u8).unwrap_or(100)
}

/// Convert one Thermal-Engine element (None = unsupported type).
fn element(v: &Value) -> Option<Element> {
    let ty = str_of(v, "type")?;
    let kind = match ty {
        "circle_gauge" => ElementKind::Gauge,
        "bar_gauge" => ElementKind::Bar,
        "line_chart" => ElementKind::Chart,
        "analog_clock" => ElementKind::Dial,
        "clock" => ElementKind::Clock,
        "text" => ElementKind::Text,
        "rectangle" => ElementKind::Rect,
        "image" | "gif" => ElementKind::Image,
        _ => return None,
    };
    let (x, y) = (num(v, "x").unwrap_or(0.0), num(v, "y").unwrap_or(0.0));
    let mut e = Element::new(kind, x, y);
    // Radial elements are stored by centre and radius.
    if matches!(kind, ElementKind::Gauge | ElementKind::Dial) {
        let r = num(v, "radius").unwrap_or(100.0);
        (e.x, e.y, e.w, e.h) = (x - r, y - r, 2.0 * r, 2.0 * r);
    } else {
        e.w = num(v, "width").filter(|w| *w > 0.0).unwrap_or(100.0);
        e.h = num(v, "height").filter(|h| *h > 0.0).unwrap_or(50.0);
    }
    e.name = str_of(v, "name").unwrap_or("").to_string();
    e.metric = metric(str_of(v, "source").unwrap_or("static"));
    e.text = str_of(v, "text").unwrap_or("").to_string();
    if let Some(c) = color(v, "color") {
        e.color = c;
    }
    e.opacity = opacity(v, "color_opacity");
    e.font = str_of(v, "font_family").filter(|f| *f != "Arial").unwrap_or("").to_string();
    e.bold = flag(v, "font_bold");
    e.italic = flag(v, "font_italic");
    e.align = match str_of(v, "text_align") {
        Some("left") => Align::Left,
        Some("right") => Align::Right,
        _ => Align::Center,
    };
    e.auto_color = flag(v, "auto_color_change");
    let gradient = flag(v, "gradient_fill");
    if gradient {
        if let Some(stops) = v.get("gradient_stops").and_then(Value::as_array) {
            let hex = |s: &Value| s.get(1).and_then(Value::as_str).map(|c| Value::String(c.to_string()));
            let first = stops.first().and_then(hex);
            let last = stops.last().and_then(hex);
            if let (Some(a), Some(b)) = (first, last) {
                let wrap = |c: Value| serde_json::json!({ "c": c });
                e.color = color(&wrap(a), "c").unwrap_or(e.color);
                e.color2 = color(&wrap(b), "c");
            }
        }
    }
    let background = color(v, "background_color");
    match kind {
        ElementKind::Gauge => {
            e.background = background;
            e.size = num(v, "font_size").unwrap_or(32.0);
            e.thickness = 15.0;
        }
        ElementKind::Bar => {
            e.background = background;
            e.radius = if flag(v, "rounded_corners") { -1.0 } else { 0.0 };
            match str_of(v, "bar_text_mode") {
                Some("value_only") => e.show_label = false,
                Some("label_only") => e.show_value = false,
                Some("none") => e.variant = "none".into(),
                _ => {}
            }
            if str_of(v, "bar_text_position") == Some("inside") && e.variant.is_empty() {
                e.variant = "inside".into();
            }
        }
        ElementKind::Chart => {
            e.background = if v.get("show_background").and_then(Value::as_bool).unwrap_or(true) { background } else { None };
            e.smooth = flag(v, "smooth");
            e.thickness = num(v, "line_thickness").unwrap_or(2.0);
            e.show_label = v.get("show_label").and_then(Value::as_bool).unwrap_or(true);
            e.size = num(v, "font_size").unwrap_or(14.0);
        }
        ElementKind::Dial => {
            e.background = background;
            e.variant = match str_of(v, "clock_face_style") {
                Some("numbers") => "numbers",
                Some("none") => "none",
                _ => "ticks",
            }
            .into();
            e.seconds = v.get("show_seconds_hand").and_then(Value::as_bool).unwrap_or(true);
        }
        ElementKind::Clock => {
            let twelve = str_of(v, "time_format") == Some("12h");
            let secs = v.get("show_seconds").and_then(Value::as_bool).unwrap_or(true);
            let lead = v.get("show_leading_zero").and_then(Value::as_bool).unwrap_or(true);
            let hour = match (twelve, lead) {
                (true, true) => "%I",
                (true, false) => "%-I",
                (false, true) => "%H",
                (false, false) => "%-H",
            };
            let am_pm = twelve && v.get("show_am_pm").and_then(Value::as_bool).unwrap_or(true);
            e.text = format!("{hour}:%M{}{}", if secs { ":%S" } else { "" }, if am_pm { " %p" } else { "" });
            e.size = num(v, "font_size").unwrap_or(48.0);
        }
        ElementKind::Text => {
            e.size = num(v, "font_size").unwrap_or(36.0);
            if !e.metric.is_empty() && !e.text.is_empty() && !e.text.contains("{}") {
                e.text = format!("{}: {{}}", e.text);
            }
        }
        ElementKind::Rect => {
            e.radius = num(v, "border_radius").unwrap_or(0.0);
            e.glass = flag(v, "glass_effect");
            if e.glass {
                e.opacity = opacity(v, "glass_opacity");
            }
        }
        ElementKind::Image => {
            e.image = str_of(v, if ty == "gif" { "gif_path" } else { "image_path" }).unwrap_or("").to_string();
            e.variant = match (ty, str_of(v, "scale_mode")) {
                ("gif", Some("fill")) => "cover".into(),
                ("gif", Some("stretch")) => "stretch".into(),
                ("image", _) if !v.get("scale_proportionally").and_then(Value::as_bool).unwrap_or(true) => "stretch".into(),
                _ => String::new(),
            };
        }
    }
    Some(e)
}

/// Import a page from JSON onto a `w` x `h` canvas. Returns the page and the
/// number of elements that could not be converted.
pub fn import(json: &str, w: u32, h: u32) -> Result<(Page, usize)> {
    let v: Value = serde_json::from_str(json).context("not a JSON file")?;
    if let Ok(p) = serde_json::from_value::<Preset>(v.clone()) {
        return Ok((p.page_for(w, h), 0));
    }
    if let Ok(page) = serde_json::from_value::<Page>(v.clone()) {
        if !page.tiles.is_empty() || !page.elements.is_empty() {
            return Ok((page, 0));
        }
    }
    thermal_engine(&v, w, h)
}

/// The page as JSON (a usbdctl preset for a `w` x `h` canvas).
pub fn export(page: &Page, w: u32, h: u32) -> String {
    let preset = Preset { name: page.name.clone(), width: w, height: h, page: page.clone() };
    serde_json::to_string_pretty(&preset).expect("preset serializes")
}

fn thermal_engine(v: &Value, w: u32, h: u32) -> Result<(Page, usize)> {
    let list = v
        .get("elements")
        .and_then(Value::as_array)
        .context("unsupported JSON - expected a usbdctl preset/page or a Thermal-Engine theme")?;
    let (tw, th) = (
        num(v, "display_width").map(|x| x as u32).unwrap_or(1280),
        num(v, "display_height").map(|x| x as u32).unwrap_or(480),
    );
    // Portrait themes are designed upright.
    let (tw, th) = match str_of(v, "orientation") {
        Some(o) if o.starts_with("portrait") => (tw.min(th), tw.max(th)),
        _ => (tw, th),
    };
    let mut skipped = 0;
    let mut elements: Vec<Element> = list
        .iter()
        .filter_map(|e| {
            let r = element(e);
            skipped += r.is_none() as usize;
            r
        })
        .collect();
    // Thermal-Engine draws the first element on top; ours draws it at the bottom.
    elements.reverse();
    let page = Page {
        name: str_of(v, "name").unwrap_or("Thermal-Engine").to_string(),
        color: color(v, "background_color"),
        elements,
        ..Page::default()
    };
    Ok((scale_page(&page, (tw, th), (w, h)), skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT: &str = r##"{"name":"Default","background_color":"#0f0f19","display_width":1280,"display_height":480,
      "elements":[
        {"type":"circle_gauge","name":"cpu_temp_gauge","x":225,"y":271,"radius":120,"source":"cpu_temp","color":"#00ff96",
         "color_opacity":100,"background_color":"#1a1a2e","text":"CPU TEMP","font_size":32,"gradient_fill":true,
         "gradient_stops":[[0.0,"#00ff96"],[1.0,"#ff4444"]],"auto_color_change":false},
        {"type":"text","name":"title","x":494,"y":73,"width":300,"height":50,"source":"static","color":"#666680",
         "text":"Hello, world.","font_size":36,"text_align":"center"},
        {"type":"clock","x":10,"y":10,"width":200,"height":60,"time_format":"12h","show_seconds":false,"show_am_pm":true},
        {"type":"mystery","x":0,"y":0}
      ]}"##;

    #[test]
    fn imports_default_theme() {
        let (page, skipped) = import(DEFAULT, 1280, 480).unwrap();
        assert_eq!(skipped, 1);
        assert_eq!(page.color.as_deref(), Some("#0f0f19"));
        assert_eq!(page.elements.len(), 3);
        // Order reversed: the theme's first element ends up on top (last).
        let g = page.elements.last().unwrap();
        assert_eq!(g.kind, ElementKind::Gauge);
        assert_eq!((g.x, g.y, g.w, g.h), (105.0, 151.0, 240.0, 240.0));
        assert_eq!((g.metric.as_str(), g.color.as_str(), g.color2.as_deref()), ("cpu.temp", "#00ff96", Some("#ff4444")));
        let clock = &page.elements[0];
        assert_eq!(clock.text, "%I:%M %p");
    }

    #[test]
    fn scales_onto_the_wide_panel() {
        let (page, _) = import(DEFAULT, 1920, 462).unwrap();
        let g = page.elements.last().unwrap();
        // 0.9625 scale, centred horizontally (+344 px).
        assert_eq!((g.x, g.w), ((105.0f32 * 0.9625 + 344.0).round(), (240.0f32 * 0.9625).round()));
    }

    #[test]
    fn usbdctl_json_round_trips_and_scales() {
        let mut page = Page::default();
        let mut e = Element::new(ElementKind::Gauge, 100.0, 50.0);
        (e.w, e.h) = (200.0, 200.0);
        page.elements.push(e);
        let json = export(&page, 1920, 462);
        let (same, skipped) = import(&json, 1920, 462).unwrap();
        assert_eq!((same, skipped), (page.clone(), 0));
        // Onto the 6.86" panel: scaled by 1280/1920 and centred vertically.
        let (small, _) = import(&json, 1280, 480).unwrap();
        assert_eq!(small.elements[0].w, (200.0f32 * 1280.0 / 1920.0).round());
        // A bare page works too.
        let bare = serde_json::to_string(&page).unwrap();
        assert_eq!(import(&bare, 1920, 462).unwrap().0, page);
    }

    #[test]
    fn rejects_other_json() {
        assert!(import("{}", 1920, 462).is_err());
        assert!(import("{\"a\": 1}", 1920, 462).is_err());
        assert!(import("not json", 1920, 462).is_err());
    }
}
