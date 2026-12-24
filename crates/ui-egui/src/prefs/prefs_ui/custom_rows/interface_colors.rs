//! Interface › UI Color and Accent Color: Theme Default, Select Custom Color…, which opens the window's Color Picker,
//! and a list of colours with swatches. The picker's OK writes the picked colour to the row's setting
//! (`dialogs::take`). `theme::UserColors` lays the two over the theme.

use std::sync::Mutex;

use craft::theme::{Rgba, Srgba};
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _};
use craft::ui::layout_components::Row;
use craft::ui::patterns::preferences::SettingsDraft;
use craft::ui::pickers::Select;
use craft::ui::runtime::requests::ColorRequest;
use photocraft_engine::prefs::{THEME_COLOR, parse_hex};

pub(in super::super) const UI_COLOR: &str = "interface.uiColor";
pub(in super::super) const ACCENT_COLOR: &str = "interface.accentColor";

/// The listed colours, by name.
fn colors() -> [(&'static str, &'static str); 12] {
    [
        ("#b3344f", tl!("Cranberry")),
        ("#d9799b", tl!("Rose")),
        ("#d9643a", tl!("Rust")),
        ("#c99a2e", tl!("Gold")),
        ("#6f8f3a", tl!("Moss")),
        ("#2f9e6e", tl!("Emerald")),
        ("#2a9da3", tl!("Teal")),
        ("#5b7a96", tl!("Slate")),
        ("#3478d4", tl!("Blue")),
        ("#5a5fd6", tl!("Indigo")),
        ("#8a5cd1", tl!("Violet")),
        ("#b657c4", tl!("Orchid")),
    ]
}

/// The row of setting `key`.
pub(super) fn row(ui: &mut egui::Ui, key: &str, draft: &mut SettingsDraft, pending: &Mutex<Option<ColorRequest>>) {
    let accent = key == ACCENT_COLOR;
    let (label, title, tip) = if accent {
        (tl!("Accent Color"), tl!("Custom Accent Color"), tl!("The color of buttons, highlights and selections."))
    } else {
        (tl!("UI Color"), tl!("Custom UI Color"), tl!("Tints the panels and menus. The theme sets how light or dark they are."))
    };
    let current = draft.get::<String>(key).filter(|hex| parse_hex(hex).is_some()).map_or_else(|| THEME_COLOR.to_owned(), |hex| hex.to_lowercase());
    let mut entries = vec![Entry::new(Some(THEME_COLOR.to_owned()), tl!("Theme Default")), Entry::new(None, tl!("Select Custom Color…")), Entry::separator()];
    entries.extend(colors().map(|(hex, name)| Entry::new(Some(hex.to_owned()), name)));
    Row::new().show(ui, |ui, _| {
        let mut select = Select::new(label, Bind::given(Some(current.clone())), &entries).id_salt(key).tooltip(tip).picture(|choice, cx, rect| {
            if let Some([r, g, b]) = choice.as_deref().and_then(parse_hex) {
                cx.data_shapes(vec![egui::Shape::rect_filled(cx.plot_frame(rect), 0.0, egui::Color32::from_rgb(r, g, b))]);
            }
        });
        if current != THEME_COLOR && !colors().iter().any(|(hex, _)| *hex == current) {
            select = select.unlisted_label(current.clone());
        }
        match select.show(ui).events.committed().cloned() {
            Some(Some(picked)) => draft.set(key, &picked),
            Some(None) => {
                let [r, g, b] = parse_hex(&current).unwrap_or(if accent { [0x37, 0x8e, 0xf0] } else { [0x5b, 0x7a, 0x96] });
                let request = ColorRequest::new(key, Srgba::from(Rgba::rgb(r, g, b))).title(title);
                *pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(request);
            }
            None => {}
        }
    });
}

#[cfg(test)]
#[path = "interface_colors_tests.rs"]
mod interface_colors_tests;
