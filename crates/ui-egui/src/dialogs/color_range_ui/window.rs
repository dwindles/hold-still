//! [`ColorRangeWindow`]: the framework's Color Range body with a Layer row above it, which picks the layer the colours
//! come from.

use std::sync::Arc;

use craft::imaging::selection::PreviewMode;
use craft::imaging::ui::color_range::{ColorRangeDialog, ColorRangeSelect, ColorRangeValue, SampleTool};
use craft::keymap::Mods;
use craft::ui::canvas::RasterSource;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _};
use craft::ui::dialog::{DialogId, DialogResult, DialogStack, FieldRefusal, StackDialog, dialog_id, serde_fields, set_serde_field};
use craft::ui::form::Field;
use craft::ui::patterns::form_dialogs::FormDialog;
use craft::ui::pickers::Select;
use craft::ui::runtime::env::Label;
use photocraft_doc::{Document, LayerId};
use serde_json::{Value, json};

type Picture = Arc<dyn RasterSource + Send + Sync>;

/// What the window's controls hold: the framework's value and the layer to pick colours from.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub value: ColorRangeValue,
    /// `None` is every visible layer together.
    pub layer: Option<LayerId>,
}

/// Color Range as a hosted dialog. It answers with its [`Choice`] at OK. The sample tool, the view and the Selection
/// Preview mode start afresh at each open; automation reaches them, and `layer`, beside the value's own fields.
pub struct ColorRangeWindow {
    title: Label,
    open: bool,
    choice: Choice,
    /// The layers offered, topmost first, as the Layers panel lists them.
    layers: Vec<(LayerId, String)>,
    size: [u32; 2],
    canvas: egui::Id,
    tool: SampleTool,
    show_image: bool,
    preview: PreviewMode,
    mask: Option<Picture>,
    image: Option<Picture>,
    picture_scale: u32,
    error: Option<Label>,
}

impl ColorRangeWindow {
    /// The window over `doc`, whose canvas `canvas` the sampling presses reach.
    pub fn new(title: Label, doc: &Document, canvas: egui::Id) -> Self {
        let mut layers: Vec<(LayerId, String)> = doc
            .walk()
            .into_iter()
            .filter(|(_, _, layer)| photocraft_engine::selection_cmds::has_own_pixels(layer))
            .map(|(_, _, layer)| (layer.id, layer.name.clone()))
            .collect();
        layers.reverse();
        ColorRangeWindow {
            title,
            open: true,
            choice: Choice { value: ColorRangeValue::default(), layer: None },
            layers,
            size: [doc.size.width, doc.size.height],
            canvas,
            tool: SampleTool::default(),
            show_image: false,
            preview: PreviewMode::default(),
            mask: None,
            image: None,
            picture_scale: 1,
            error: None,
        }
    }

    /// What the controls hold.
    pub fn choice(&self) -> &Choice {
        &self.choice
    }

    /// The framework's part of the choice.
    pub fn value(&self) -> &ColorRangeValue {
        &self.choice.value
    }

    /// The sample tool chosen in the window, before Shift or Alt change it.
    pub fn tool(&self) -> SampleTool {
        self.tool
    }

    /// The Selection Preview mode the canvas shows.
    pub fn preview_mode(&self) -> PreviewMode {
        self.preview
    }

    /// Whether the view shows the image rather than the selection.
    pub fn shows_image(&self) -> bool {
        self.show_image
    }

    /// Sets the rendered previews, shown at `picture_scale`, or the `error` that kept them from rendering.
    pub fn set_preview(&mut self, mask: Option<Picture>, image: Option<Picture>, picture_scale: u32, error: Option<Label>) {
        self.mask = mask;
        self.image = image;
        self.picture_scale = picture_scale;
        self.error = error;
    }

    /// A press on the canvas at `at` with `mods` held samples a colour. `false` for a press outside the document or
    /// while the select takes no samples.
    pub fn sample_canvas(&mut self, at: [f64; 2], mods: Mods) -> bool {
        let inside = |v: f64, extent: u32| v.is_finite() && v >= 0.0 && v < f64::from(extent);
        let value = &mut self.choice.value;
        if !value.controls().sampling || !inside(at[0], self.size[0]) || !inside(at[1], self.size[1]) {
            return false;
        }
        value.samples.pick(at, self.size, self.tool, mods);
        true
    }

    /// Whether the row of `field` is shown and enabled for the select.
    fn takes(&self, field: &str) -> bool {
        let value = self.value();
        let c = value.controls();
        match field {
            "localized" | "samples" | "tool" => c.sampling,
            "fuzziness" => c.fuzziness && !c.tonal,
            "toneFuzziness" => c.tonal,
            "range" => c.range,
            "shadowsLevel" => value.select == ColorRangeSelect::Shadows,
            "highlightsLevel" => value.select == ColorRangeSelect::Highlights,
            "midtonesLow" | "midtonesHigh" => value.select == ColorRangeSelect::Midtones,
            _ => true,
        }
    }

    /// The offered layer `value` names by id, `None` for null (all layers); an error for anything else.
    fn listed(&self, value: &Value) -> Result<Option<LayerId>, String> {
        if value.is_null() {
            return Ok(None);
        }
        let id = value.as_u64().map(LayerId).filter(|id| self.layers.iter().any(|(layer, _)| layer == id));
        id.map(Some).ok_or_else(|| FieldRefusal::Rejects(value).message("layer"))
    }
}

impl StackDialog for ColorRangeWindow {
    type Result = Choice;

    fn id(&self) -> DialogId {
        dialog_id(super::COMMAND)
    }

    fn show(&mut self, ui: &mut egui::Ui, _: &DialogStack) -> Option<DialogResult<Choice>> {
        let ColorRangeWindow { title, open, choice, layers, size, canvas, tool, show_image, preview, mask, image, picture_scale, error } = self;
        let Choice { value, layer } = choice;
        let shown = FormDialog::new(title.clone(), Bind::bound(value)).opened(Bind::bound(open)).show(ui, |ui, _, value| {
            Field::new(tl!("Layer")).show(ui, |ui, _| {
                let mut entries = vec![Entry::new(None, tl!("All Layers"))];
                if !layers.is_empty() {
                    entries.push(Entry::separator());
                }
                entries.extend(layers.iter().map(|(id, name)| Entry::new(Some(*id), name.clone())));
                let picked = Select::new(tl!("Layer"), Bind::given(*layer), &entries).tooltip(tl!("The layer to pick colors from.")).show(ui);
                if let Some(next) = picked.events.committed() {
                    *layer = *next;
                }
            });
            let mut body = ColorRangeDialog::new(title.clone(), Bind::bound(value))
                .picture_scale(*picture_scale)
                .document(*size)
                .tool(*tool)
                .show_image(*show_image)
                .preview_mode(*preview)
                .canvas(*canvas);
            if let Some(mask) = mask.as_deref() {
                body = body.mask(mask);
            }
            if let Some(image) = image.as_deref() {
                body = body.image(image);
            }
            if let Some(error) = error {
                body = body.error(error.clone());
            }
            // Under an id of its own: beside another row, the body's side column gets a fraction of its width otherwise.
            let out = ui.push_id("body", |ui| body.show(ui)).inner;
            if let Some(next) = out.tool {
                *tool = next;
            }
            if let Some(next) = out.show_image {
                *show_image = next;
            }
            if let Some(next) = out.preview {
                *preview = next;
            }
            true
        });
        let layer = *layer;
        let accepted = shown.accepted.map(|value| DialogResult::Ok(Choice { value, layer }));
        accepted.or(shown.closed.map(|_| DialogResult::Cancel))
    }

    fn key(&self) -> Option<&str> {
        Some(super::COMMAND)
    }

    fn confirm(&mut self, _: &egui::Context) -> Option<Choice> {
        Some(self.choice.clone())
    }

    fn json_fields(&self) -> Option<Value> {
        let mut fields = serde_fields(self.value())?;
        let map = fields.as_object_mut()?;
        map.insert("layer".into(), json!(self.choice.layer.map(|id| id.0)));
        map.insert("layers".into(), self.layers.iter().map(|(id, name)| json!({"id": id.0, "name": name})).collect());
        map.insert("recordedColorCount".into(), json!(self.value().samples.recorded_color_count()));
        map.insert("tool".into(), serde_json::to_value(self.tool).ok()?);
        map.insert("view".into(), json!(if self.show_image { "image" } else { "selection" }));
        map.insert("selectionPreview".into(), serde_json::to_value(self.preview).ok()?);
        Some(fields)
    }

    fn set_json_field(&mut self, _: &egui::Context, field: &str, value: Value) -> Result<(), String> {
        if matches!(field, "recordedColorCount" | "layers") {
            return Err(FieldRefusal::ReadOnly.message(field));
        }
        if !self.takes(field) {
            return Err(FieldRefusal::Inactive.message(field));
        }
        let rejected = |value: &Value| FieldRefusal::Rejects(value).message(field);
        match field {
            "layer" => self.choice.layer = self.listed(&value)?,
            "tool" => self.tool = serde_json::from_value(value.clone()).map_err(|_| rejected(&value))?,
            "view" => {
                self.show_image = match value.as_str() {
                    Some("image") => true,
                    Some("selection") => false,
                    _ => return Err(rejected(&value)),
                }
            }
            "selectionPreview" => self.preview = serde_json::from_value(value.clone()).map_err(|_| rejected(&value))?,
            _ => {
                // Rebuilding an unrelated field keeps the recorded samples; replacing the sample set discards them.
                let recorded = self.value().samples.recorded_color_count();
                set_serde_field(&mut self.choice.value, field, value)?;
                if field != "samples" {
                    self.choice.value.samples.set_recorded_color_count(recorded);
                }
            }
        }
        Ok(())
    }

    /// Sets every field or none. The default puts old fields back one by one, which would rebuild `samples` and drop
    /// the recorded colours, so this restores the typed state instead.
    fn set_json_fields(&mut self, ctx: &egui::Context, fields: &[(String, Value)]) -> Result<(), String> {
        let before = (self.choice.clone(), self.tool, self.show_image, self.preview);
        for (field, new) in fields {
            if let Err(refusal) = self.set_json_field(ctx, field, new.clone()) {
                (self.choice, self.tool, self.show_image, self.preview) = before;
                return Err(refusal);
            }
        }
        Ok(())
    }
}
