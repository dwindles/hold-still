//! The Adjustments panel: a grid of one-click adjustment layers, and under it the filters that work as layers too.

use craft::behavior::ColumnWidth;
use craft::imaging::ui::adjust::AdjustmentsPanel;
use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _, Sizing};
use craft::ui::layout_components::Grid;
use craft::ui::runtime::commands::CommandRef;
use craft::ui::sections::Section;
use craft::ui::style::GlyphRole;
use photocraft_engine::filter_layer::NEW_PREFIX;
use serde_json::json;

use crate::PhotocraftApp;

/// The panel width, in points, from which the filter buttons take two columns.
const TWO_COLUMNS_FROM: f32 = 200.0;
const TWO_COLUMNS: &[ColumnWidth] = &[ColumnWidth::fill(1.0), ColumnWidth::fill(1.0)];
const ONE_COLUMN: &[ColumnWidth] = &[ColumnWidth::fill(1.0)];

/// The Grain adjustment, listed with the noise filters: the icon grid has no button for it.
const GRAIN: &str = "layer.newAdjustmentLayer.grain";

/// The filter sections: a title and the filters under it, most used first.
fn sections() -> [(&'static str, &'static [&'static str]); 7] {
    [
        (tl!("Photo"), &["photo.light", "photo.colorVibrance", "photo.glow", "photo.lightSources"]),
        (tl!("Blur"), &["blur.gaussianBlur", "blur.motionBlur", "blur.boxBlur", "blur.surfaceBlur", "blur.blur", "blur.blurMore"]),
        (tl!("Noise"), &["noise.addNoise", GRAIN, "noise.median", "noise.despeckle", "noise.dustAndScratches"]),
        (tl!("Sharpen"), &["sharpen.smartSharpen", "sharpen.unsharpMask", "sharpen.sharpen", "sharpen.sharpenMore", "sharpen.sharpenEdges"]),
        (tl!("Effects"), &["creative.bloom", "creative.filmLook", "creative.vignette", "creative.triTone", "creative.retroDither"]),
        (
            tl!("Parametric"),
            &[
                "parametric.bwVintage",
                "parametric.color",
                "parametric.duotone",
                "parametric.embroidery",
                "parametric.emboss",
                "parametric.halftone",
                "parametric.hologram",
                "parametric.oilPaint",
                "parametric.rain",
                "parametric.scratchPhoto",
                "parametric.snow",
                "parametric.vintagePhoto",
            ],
        ),
        (tl!("Stylize"), &["pixelate.mosaic", "stylize.emboss", "stylize.findEdges", "stylize.solarize", "other.highPass", "other.minimum", "other.maximum"]),
    ]
}

/// The command that adds the layer of `entry`, and the command whose label names its button.
fn commands(entry: &str) -> (String, String) {
    if entry == GRAIN { (GRAIN.into(), GRAIN.into()) } else { (format!("{NEW_PREFIX}{entry}"), format!("filter.{entry}")) }
}

/// The Adjustments panel body: every adjustment kind, in the framework's order, then the filters as buttons under
/// their section titles. A pick adds
/// that adjustment layer; the command brings Properties forward to edit it. The pick is the pass's own click, so a
/// rerun pass of the frame adds no second layer. A filter's button fires its New Filter Layer command as the menu
/// does, so a filter with settings opens them first.
pub(crate) fn panel(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let picked = AdjustmentsPanel::new(tl!("Adjustments")).glyphs(GlyphRole::ToolRail).show(ui).picked;
    let columns = if ui.available_width() >= TWO_COLUMNS_FROM { TWO_COLUMNS } else { ONE_COLUMN };
    for (title, entries) in sections() {
        Section::fixed(title).show(ui, |ui, _| {
            Grid::new(columns).label(title).sizing(Sizing::FillWidth).show(ui, |ui, _| {
                for entry in entries {
                    let (command, named) = commands(entry);
                    let Some(spec) = photocraft_engine::commands::find(&named) else { continue };
                    let label = crate::dialogs::filter_dialog::title_of(spec.label);
                    Button::command(CommandRef::new(&command)).id_salt(entry).label(label).sizing(Sizing::FillWidth).show(ui);
                }
            });
        });
    }
    let Some(kind) = picked else { return };
    let _ = app.run(&format!("layer.newAdjustmentLayer.{}", kind.key()), json!({}));
}

#[cfg(test)]
#[path = "adjustments_tests.rs"]
mod adjustments_tests;
