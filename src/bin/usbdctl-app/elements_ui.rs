//! Inspector for free elements: reading picker, fonts, colours and the
//! options of each element kind.

use crate::i18n::Lang;
use eframe::egui;
use usbdctl::config::{Align, Element, ElementKind, parse_hex, to_hex};
use usbdctl::metrics::{self, LHM_PREFIX};
use usbdctl::stats::Stats;

/// What the inspector asks the caller to do with the element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    None,
    Delete,
    Duplicate,
    /// Move one step towards the top / bottom of the stack.
    Raise,
    Lower,
}

pub fn kind_name(lang: Lang, k: ElementKind) -> &'static str {
    let pl = lang == Lang::Pl;
    match k {
        ElementKind::Gauge => if pl { "Wskaźnik okrągły" } else { "Circular gauge" },
        ElementKind::Bar => if pl { "Wskaźnik słupkowy" } else { "Bar gauge" },
        ElementKind::Chart => if pl { "Wykres" } else { "Chart" },
        ElementKind::Dial => if pl { "Zegar analogowy" } else { "Analog clock" },
        ElementKind::Clock => if pl { "Zegar cyfrowy / data" } else { "Digital clock / date" },
        ElementKind::Text => if pl { "Tekst" } else { "Text" },
        ElementKind::Rect => if pl { "Prostokąt / szkło" } else { "Rectangle / glass" },
        ElementKind::Image => if pl { "Obraz / GIF" } else { "Picture / GIF" },
    }
}

fn s(lang: Lang, pl: &'static str, en: &'static str) -> &'static str {
    if lang == Lang::Pl { pl } else { en }
}

/// Colour button bound to a "#rrggbb" string.
fn color_button(ui: &mut egui::Ui, hex: &mut String) {
    let mut rgb = parse_hex(hex).map(|c| c.0).unwrap_or([255, 255, 255]);
    if ui.color_edit_button_srgb(&mut rgb).changed() {
        *hex = to_hex(image::Rgb(rgb));
    }
}

/// Checkbox + colour button for an optional colour.
fn optional_color(ui: &mut egui::Ui, label: &str, value: &mut Option<String>, default: &str) {
    ui.horizontal(|ui| {
        let mut on = value.is_some();
        if ui.checkbox(&mut on, label).changed() {
            *value = on.then(|| default.to_string());
        }
        if let Some(hex) = value {
            color_button(ui, hex);
        }
    });
}

/// Label shown for a metric id.
pub fn metric_label(lang: Lang, id: &str, stats: Option<&Stats>) -> String {
    if id.is_empty() {
        return s(lang, "(brak)", "(none)").into();
    }
    if let Some(sensor) = id.strip_prefix(LHM_PREFIX) {
        return match stats.and_then(|st| st.sensor(sensor)) {
            Some(x) => format!("LHM: {} · {}", x.hardware, x.name),
            None => format!("LHM: {sensor}"),
        };
    }
    metrics::catalogue(stats, lang == Lang::Pl)
        .into_iter()
        .find(|(m, _)| m == id)
        .map(|(_, l)| l)
        .unwrap_or_else(|| id.to_string())
}

/// Built-in readings in a combo box, LHM sensors in a searchable list.
fn metric_picker(ui: &mut egui::Ui, lang: Lang, metric: &mut String, stats: Option<&Stats>, filter: &mut String) {
    egui::ComboBox::from_id_salt("el_metric").width(260.0).selected_text(metric_label(lang, metric, stats)).show_ui(ui, |ui| {
        ui.selectable_value(metric, String::new(), s(lang, "(brak)", "(none)"));
        for (id, label) in metrics::catalogue(stats, lang == Lang::Pl) {
            ui.selectable_value(metric, id, label);
        }
    });
    let sensors = stats.map(|st| st.lhm_sensors.as_slice()).unwrap_or(&[]);
    if sensors.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(s(lang, "Czujniki LHM", "LHM sensors")).id_salt("el_lhm").show(ui, |ui| {
        ui.add(egui::TextEdit::singleline(filter).hint_text(s(lang, "Szukaj…", "Search…")));
        let f = filter.to_lowercase();
        egui::ScrollArea::vertical().max_height(220.0).id_salt("el_lhm_list").show(ui, |ui| {
            let mut hardware: Vec<&str> = Vec::new();
            for x in sensors {
                if !hardware.contains(&x.hardware.as_str()) {
                    hardware.push(&x.hardware);
                }
            }
            for hw in hardware {
                let rows: Vec<_> = sensors
                    .iter()
                    .filter(|x| x.hardware == hw)
                    .filter(|x| f.is_empty() || [&x.name, &x.hardware, &x.kind].iter().any(|v| v.to_lowercase().contains(&f)))
                    .collect();
                if rows.is_empty() {
                    continue;
                }
                egui::CollapsingHeader::new(hw).id_salt(("el_hw", hw)).open((!f.is_empty()).then_some(true)).show(ui, |ui| {
                    for x in rows {
                        let id = format!("{LHM_PREFIX}{}", x.id);
                        let label = format!("{} · {}   {}", x.kind, x.name, metrics::format(&metrics::Reading {
                            value: x.value,
                            unit: x.unit.clone(),
                            max: None,
                        }));
                        if ui.selectable_label(*metric == id, label).clicked() {
                            *metric = id;
                        }
                    }
                });
            }
        });
    });
}

/// The element inspector. Returns what to do with the element afterwards.
pub fn inspector(ui: &mut egui::Ui, lang: Lang, e: &mut Element, stats: Option<&Stats>, filter: &mut String) -> Action {
    let mut action = Action::None;
    ui.horizontal(|ui| {
        ui.heading(kind_name(lang, e.kind));
    });
    egui::Grid::new("el_grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
        ui.label(s(lang, "Nazwa", "Name"));
        ui.add(egui::TextEdit::singleline(&mut e.name).hint_text(e.kind.id()));
        ui.end_row();

        ui.label(s(lang, "Pozycja X, Y", "Position X, Y"));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut e.x).speed(1.0));
            ui.add(egui::DragValue::new(&mut e.y).speed(1.0));
        });
        ui.end_row();
        ui.label(s(lang, "Rozmiar W, H", "Size W, H"));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut e.w).speed(1.0).range(4.0..=4000.0));
            ui.add(egui::DragValue::new(&mut e.h).speed(1.0).range(4.0..=4000.0));
        });
        ui.end_row();

        if e.kind.uses_metric() {
            ui.label(s(lang, "Odczyt", "Reading"));
            ui.vertical(|ui| metric_picker(ui, lang, &mut e.metric, stats, filter));
            ui.end_row();
        }

        let text_label = match e.kind {
            ElementKind::Clock => Some(s(lang, "Format (strftime)", "Format (strftime)")),
            ElementKind::Text => Some(s(lang, "Tekst ({} = wartość)", "Text ({} = value)")),
            ElementKind::Gauge | ElementKind::Bar | ElementKind::Chart => Some(s(lang, "Etykieta", "Label")),
            _ => None,
        };
        if let Some(l) = text_label {
            ui.label(l);
            let hint = if e.kind == ElementKind::Clock { "%H:%M  ·  %a %d.%m.%Y" } else { "" };
            ui.add(egui::TextEdit::singleline(&mut e.text).hint_text(hint));
            ui.end_row();
        }

        ui.label(s(lang, "Kolor", "Colour"));
        ui.horizontal(|ui| {
            color_button(ui, &mut e.color);
            optional_color(ui, s(lang, "gradient do", "gradient to"), &mut e.color2, "#ff4d4d");
        });
        ui.end_row();
        if e.kind != ElementKind::Image && e.kind != ElementKind::Text && e.kind != ElementKind::Clock {
            ui.label(s(lang, "Tło", "Background"));
            optional_color(ui, s(lang, "własne", "custom"), &mut e.background, "#2e323d");
            ui.end_row();
        }
        ui.label(s(lang, "Krycie [%]", "Opacity [%]"));
        ui.add(egui::Slider::new(&mut e.opacity, 0..=100));
        ui.end_row();

        let has_text = !matches!(e.kind, ElementKind::Rect | ElementKind::Image);
        if has_text {
            ui.label(s(lang, "Czcionka", "Font"));
            ui.vertical(|ui| {
                let current = if e.font.is_empty() { "Segoe UI".to_string() } else { e.font.clone() };
                egui::ComboBox::from_id_salt("el_font").width(200.0).selected_text(current).show_ui(ui, |ui| {
                    ui.selectable_value(&mut e.font, String::new(), "Segoe UI");
                    for fam in usbdctl::fonts::book().families() {
                        ui.selectable_value(&mut e.font, fam.clone(), fam);
                    }
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut e.bold, s(lang, "pogrubiona", "bold"));
                    ui.checkbox(&mut e.italic, s(lang, "kursywa", "italic"));
                });
                ui.horizontal(|ui| {
                    ui.label(s(lang, "rozmiar", "size"));
                    ui.add(egui::DragValue::new(&mut e.size).range(0.0..=400.0).speed(0.5));
                    ui.weak(s(lang, "(0 = dopasuj)", "(0 = fit)"));
                });
            });
            ui.end_row();
        }
        if matches!(e.kind, ElementKind::Text | ElementKind::Clock) {
            ui.label(s(lang, "Wyrównanie", "Align"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut e.align, Align::Left, s(lang, "do lewej", "left"));
                ui.selectable_value(&mut e.align, Align::Center, s(lang, "środek", "center"));
                ui.selectable_value(&mut e.align, Align::Right, s(lang, "do prawej", "right"));
            });
            ui.end_row();
        }

        if matches!(e.kind, ElementKind::Gauge | ElementKind::Bar | ElementKind::Chart) {
            ui.label(s(lang, "Skala min / max", "Scale min / max"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut e.min).speed(1.0));
                let mut auto = e.max.is_none();
                if ui.checkbox(&mut auto, "auto").changed() {
                    e.max = if auto { None } else { Some(100.0) };
                }
                if let Some(m) = &mut e.max {
                    ui.add(egui::DragValue::new(m).speed(1.0));
                }
            });
            ui.end_row();
            ui.label(s(lang, "Grubość [px]", "Thickness [px]"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut e.thickness).range(0.0..=200.0).speed(0.5));
                ui.weak(s(lang, "(0 = auto)", "(0 = auto)"));
            });
            ui.end_row();
            ui.label(s(lang, "Pokazuj", "Show"));
            ui.horizontal(|ui| {
                ui.checkbox(&mut e.show_label, s(lang, "etykietę", "label"));
                ui.checkbox(&mut e.show_value, s(lang, "wartość", "value"));
            });
            ui.end_row();
        }
        if matches!(e.kind, ElementKind::Gauge | ElementKind::Bar) {
            ui.label("");
            ui.checkbox(&mut e.auto_color, s(lang, "Kolor ostrzegawczy (żółty/czerwony)", "Warning colours (amber/red)"));
            ui.end_row();
        }
        if matches!(e.kind, ElementKind::Rect | ElementKind::Bar) {
            ui.label(s(lang, "Zaokrąglenie [px]", "Corner radius [px]"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut e.radius).range(-1.0..=500.0).speed(0.5));
                ui.weak(s(lang, "(-1 = pełne)", "(-1 = full)"));
            });
            ui.end_row();
        }
        match e.kind {
            ElementKind::Rect => {
                ui.label("");
                ui.checkbox(&mut e.glass, s(lang, "Matowe szkło (rozmywa tło)", "Frosted glass (blurs what is below)"));
                ui.end_row();
            }
            ElementKind::Chart => {
                ui.label("");
                ui.checkbox(&mut e.smooth, s(lang, "Wygładzona linia", "Smooth line"));
                ui.end_row();
            }
            ElementKind::Bar => {
                ui.label(s(lang, "Tekst", "Text"));
                variant(ui, &mut e.variant, &[("", s(lang, "nad paskiem", "above")), ("inside", s(lang, "w pasku", "inside")), ("none", s(lang, "brak", "none"))]);
                ui.end_row();
            }
            ElementKind::Dial => {
                ui.label(s(lang, "Tarcza", "Face"));
                variant(ui, &mut e.variant, &[
                    ("ticks", s(lang, "kreski", "ticks")),
                    ("numbers", s(lang, "cyfry", "numbers")),
                    ("roman", s(lang, "rzymskie", "roman")),
                    ("none", s(lang, "pusta", "plain")),
                ]);
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut e.seconds, s(lang, "Sekundnik", "Second hand"));
                ui.end_row();
            }
            ElementKind::Clock => {
                ui.label("");
                ui.checkbox(&mut e.seconds, s(lang, "Sekundy (gdy format pusty)", "Seconds (when format is empty)"));
                ui.end_row();
            }
            ElementKind::Image => {
                ui.label(s(lang, "Plik", "File"));
                ui.vertical(|ui| {
                    if ui.button(s(lang, "Wybierz…", "Browse…")).clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("PNG / JPG / GIF / WEBP", &["png", "jpg", "jpeg", "gif", "webp", "bmp"])
                            .pick_file()
                        {
                            e.image = p.display().to_string();
                        }
                    }
                    ui.add(egui::TextEdit::singleline(&mut e.image).desired_width(220.0));
                });
                ui.end_row();
                ui.label(s(lang, "Dopasowanie", "Fit"));
                variant(ui, &mut e.variant, &[("", s(lang, "zmieść", "contain")), ("cover", s(lang, "wypełnij", "cover")), ("stretch", s(lang, "rozciągnij", "stretch"))]);
                ui.end_row();
            }
            _ => {}
        }
    });

    ui.checkbox(&mut e.osd_hide, s(lang, "Ukryj w OSD", "Hide in the overlay"));
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button("⬆").on_hover_text(s(lang, "Wyżej (na wierzch)", "Raise")).clicked() {
            action = Action::Raise;
        }
        if ui.button("⬇").on_hover_text(s(lang, "Niżej", "Lower")).clicked() {
            action = Action::Lower;
        }
        if ui.button(s(lang, "Duplikuj", "Duplicate")).clicked() {
            action = Action::Duplicate;
        }
        if ui.button(s(lang, "Usuń", "Delete")).clicked() {
            action = Action::Delete;
        }
    });
    action
}

fn variant(ui: &mut egui::Ui, value: &mut String, options: &[(&str, &str)]) {
    ui.horizontal_wrapped(|ui| {
        for (id, label) in options {
            if ui.selectable_label(value.as_str() == *id, *label).clicked() {
                *value = id.to_string();
            }
        }
    });
}
