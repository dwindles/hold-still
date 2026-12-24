use super::UserColors;
use crate::theme::AppTheme;
use craft::theme::contrast::contrast_ratio;
use craft::theme::{Appearance, Contrast, Mode, Rgba, Size, TextSize, builtins, resolve};
use egui::Color32;

fn colored(theme: AppTheme, colors: UserColors) -> AppTheme {
    let def = builtins().iter().find(|def| def.id == *theme.id()).unwrap();
    let mode = if theme.is_dark() { Mode::Dark } else { Mode::Light };
    let appearance = Appearance { mode, contrast: Contrast::Standard, size: Size::Compact, text_size: TextSize::Small, reduced_motion: false };
    theme.with_colors(Some(def), colors, |def| resolve(def, appearance, None))
}

fn ratio(a: Color32, b: Color32) -> f64 {
    contrast_ratio(Rgba::from(a), Rgba::from(b))
}

const STRONG: [Rgba; 6] =
    [Rgba::rgb(255, 0, 0), Rgba::rgb(0, 255, 0), Rgba::rgb(0, 0, 255), Rgba::rgb(255, 255, 0), Rgba::rgb(255, 0, 255), Rgba::rgb(0, 255, 255)];

/// Any UI colour tints the panels of every theme, leaves the canvas alone and keeps the text readable.
#[test]
fn a_ui_color_tints_panels_and_keeps_text_readable() {
    for theme in AppTheme::all() {
        let before = theme.tokens();
        for ui in STRONG {
            let after = colored(theme.clone(), UserColors { ui: Some(ui), accent: None }).tokens();
            let name = format!("{} dark={} {ui:?}", theme.id().as_str(), before.dark);
            assert_ne!(after.card, before.card, "{name}");
            assert_eq!(after.canvas, before.canvas, "{name}");
            for (text, surface, old) in
                [(after.text, after.card, before.card), (after.text, after.field, before.field), (after.text_dim, after.card, before.card)]
            {
                let was = ratio(if text == after.text { before.text } else { before.text_dim }, old);
                assert!(ratio(text, surface) >= was.min(4.5) - 0.1, "{name}: {} was {was}", ratio(text, surface));
            }
        }
    }
}

/// Any accent shows on every theme with a readable button label, and leaves the panels alone.
#[test]
fn an_accent_color_recolors_buttons_with_readable_labels() {
    for theme in AppTheme::all() {
        for accent in STRONG {
            let after = colored(theme.clone(), UserColors { ui: None, accent: Some(accent) }).tokens();
            let name = format!("{} {accent:?}", theme.id().as_str());
            assert_eq!(after.card, theme.tokens().card, "{name}");
            assert!(ratio(after.primary_text, after.primary_bg) >= 4.5, "{name}: {}", ratio(after.primary_text, after.primary_bg));
        }
    }
}

#[test]
fn no_colors_leave_the_theme_as_it_was() {
    let theme = AppTheme::default();
    assert_eq!(colored(theme.clone(), UserColors::default()), theme);
}
