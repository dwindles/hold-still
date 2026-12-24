//! The user's own interface colours over a theme (Preferences › Interface › UI Color and Accent Color).
//!
//! UI Color gives every panel, field and edge its hue and keeps each one's luminance (all but the whitest), so a theme stays as light or
//! dark as it was and its text keeps its contrast. The canvas around the picture keeps the theme's neutral colour: a
//! tinted surround changes how the picture's own colours look. Accent Color is craft-theme's accent seed.

use super::Tokens;
use craft::theme::{ColorToken, Mode, Oklch, Pins, Resolved, Rgba, ThemeDef, relative_luminance};
use egui::Color32;
use photocraft_engine::prefs::{Interface, parse_hex};

/// The strongest tint: more makes large panels glare.
const MAX_CHROMA: f64 = 0.1;

/// The colours the preferences lay over the theme; `None` keeps the theme's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UserColors {
    pub ui: Option<Rgba>,
    pub accent: Option<Rgba>,
}

impl UserColors {
    pub fn of(interface: &Interface) -> Self {
        let color = |hex: &str| parse_hex(hex).map(|[r, g, b]| Rgba::rgb(r, g, b));
        UserColors { ui: color(&interface.ui_color), accent: color(&interface.accent_color) }
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// `def` with these colours.
    pub(super) fn theme(&self, def: &ThemeDef) -> ThemeDef {
        let mut def = def.clone();
        if let Some(ui) = self.ui {
            def.seeds.neutral = tint(def.seeds.neutral, ui);
            for seeds in [&mut def.mode_seeds.light, &mut def.mode_seeds.dark] {
                seeds.neutral = seeds.neutral.map(|neutral| tint(neutral, ui));
            }
            for mode in [Mode::Light, Mode::Dark] {
                tint_pins(def.pins.get_mut(mode), ui);
                tint_pins(def.high_contrast.get_mut(mode), ui);
            }
        }
        match self.accent {
            Some(accent) => def.with_accent(accent),
            None => def,
        }
    }

    /// PhotoCraft's own `tokens` for a palette with these colours; the accent's are the ones `resolved` derived.
    pub(super) fn palette(&self, mut tokens: Tokens, resolved: &Resolved) -> Tokens {
        if let Some(ui) = self.ui {
            for color in [
                &mut tokens.chrome,
                &mut tokens.dock,
                &mut tokens.card,
                &mut tokens.card_border,
                &mut tokens.field,
                &mut tokens.field_border,
                &mut tokens.hover,
                &mut tokens.pressed,
                &mut tokens.accent_soft,
                &mut tokens.separator,
                &mut tokens.tab_strip,
                &mut tokens.row_selected,
            ] {
                *color = color32(tint(Rgba::from(*color), ui));
            }
        }
        if self.accent.is_some() {
            let color = |token| color32(resolved.tokens.color(token));
            tokens.accent = color(ColorToken::AccentIndicator);
            tokens.accent_border = color(ColorToken::AccentBorder);
            tokens.accent_text = color(ColorToken::AccentText);
            tokens.primary_bg = color(ColorToken::AccentFill);
            tokens.primary_text = color(ColorToken::TextOnAccentFill);
        }
        tokens
    }
}

/// `base` in the hue of `ui`, at the luminance and opacity of `base`. Light surfaces take less of it: the same
/// amount looks much stronger on them.
fn tint(base: Rgba, ui: Rgba) -> Rgba {
    let (from, hue) = (base.to_oklch(), ui.to_oklch());
    let chroma = hue.c.min(MAX_CHROMA) * (1.2 - 0.6 * from.l).clamp(0.0, 1.0);
    let at = |l: f64| Oklch { l, c: chroma, h: hue.h }.to_rgba();
    // White has no room for a hue, so the lightest surfaces get a little darker and keep their order.
    let luminance = relative_luminance(base);
    let target = luminance.min(0.8 + (luminance - 0.8) * 0.6);
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..16 {
        let mid = 0.5 * (lo + hi);
        if relative_luminance(at(mid)) < target { lo = mid } else { hi = mid }
    }
    at(hi).with_alpha(base.0[3])
}

/// Tints the surfaces, lines and states a theme pins, but not its canvas, scrim and shadow.
fn tint_pins(pins: &mut Pins, ui: Rgba) {
    for (token, color) in &mut pins.colors {
        let neutral = matches!(
            token,
            ColorToken::SurfaceCanvas | ColorToken::SurfaceCanvasPattern | ColorToken::SurfacePage | ColorToken::SurfaceScrim | ColorToken::SurfaceShadow
        );
        let path = token.path();
        if !neutral && ["surface.", "line.", "state."].iter().any(|group| path.starts_with(group)) || *token == ColorToken::AccentSoft {
            *color = tint(*color, ui);
        }
    }
}

fn color32(color: Rgba) -> Color32 {
    let [r, g, b, a] = color.0;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

#[cfg(test)]
#[path = "user_colors_tests.rs"]
mod user_colors_tests;
