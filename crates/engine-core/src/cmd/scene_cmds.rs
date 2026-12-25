//! Layer tools for putting pictures together: Refine Cutout Edges, Blend Layer Transition, Clean Up Layers, and
//! AI Denoise, which clears noise and JPEG blocks with the model AI Enlarge uses.

use photocraft_algo::matting::{self, RefineParams, wide_blur};
use photocraft_algo::segment::Region;
use photocraft_color::{ColorMode, PixelFormat, SampleType};
use photocraft_doc::{Document, Layer, LayerContent, LayerId, LayerMask};
use photocraft_geom::Rect;
use photocraft_raster::Surface;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, layer_param};
use crate::{EngineError, Result, Session};

const DENOISE: &str = "image.aiDenoise";
const REFINE: &str = "layer.refineCutout";
const TRANSITION: &str = "layer.blendTransition";
const CLEAN_UP: &str = "layer.cleanUpLayers";

fn other(e: impl std::fmt::Display) -> EngineError {
    EngineError::Other(e.to_string())
}

/// A number of `p` between `lo` and `hi`.
fn number(p: &Value, key: &str, start: f32, lo: f32, hi: f32) -> f32 {
    p.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).map_or(start, |v| v as f32).clamp(lo, hi)
}

fn active(s: &Session) -> std::result::Result<(&Document, &Layer), String> {
    let st = s.active().ok_or("no document open")?;
    let layer = st.active_layer.and_then(|id| st.doc.layer(id)).ok_or("no active layer")?;
    Ok((&st.doc, layer))
}

/// A layer with pixels of its own that isn't locked.
fn has_pixels(s: &Session) -> std::result::Result<(), String> {
    let (doc, layer) = active(s)?;
    if !matches!(layer.content, LayerContent::Raster(_) | LayerContent::Smart(_)) {
        return Err(format!("the layer is {} {} layer, not a pixel or smart object layer", layer.content.article(), layer.content.kind_name()));
    }
    let locks = doc.effective_locks(layer.id);
    if locks.all || (locks.pixels && matches!(layer.content, LayerContent::Raster(_))) {
        return Err(format!("the layer \"{}\" is locked", layer.name));
    }
    Ok(())
}

// ---------- AI Denoise ----------

fn denoise_enabled(s: &Session) -> std::result::Result<(), String> {
    let (doc, layer) = active(s)?;
    if doc.mode != ColorMode::Rgb || doc.depth == SampleType::F32 {
        return Err("AI Denoise needs an RGB document of 8 or 16 bits per channel".into());
    }
    if !matches!(layer.content, LayerContent::Raster(_)) {
        return Err(format!("the layer is {} {} layer, not a pixel layer", layer.content.article(), layer.content.kind_name()));
    }
    Ok(())
}

/// The denoised copy goes above the layer, so its opacity still adjusts how much is cleaned.
fn denoise(s: &mut Session, p: &Value) -> Result<Value> {
    denoise_enabled(s).map_err(EngineError::Other)?;
    let id = layer_param(s, p)?;
    let strength = number(p, "strength", 80.0, 0.0, 100.0) / 100.0;
    photocraft_ml::Model::Enlarge.path().map_err(other)?;
    crate::jobs::edit_job(
        s,
        "AI Denoise",
        move |doc, active, ctx| {
            ctx.progress(0.0, "Reading picture");
            let size = (doc.size.width, doc.size.height);
            let layer = doc.layer(id).ok_or(EngineError::NoLayer(id))?.clone();
            let from = layer.surface().ok_or_else(|| other("the layer has no pixels"))?;
            let area = from.covered_bounds().intersect(&doc.bounds());
            if area.is_empty() {
                return Err(other("the layer has no pixels on the canvas"));
            }
            let mut picture = Surface::new(PixelFormat::new(ColorMode::Rgb, doc.depth, true));
            let mut px = vec![[0.0f32; 4]; area.width() as usize * area.height() as usize];
            from.read_rgba_into(area, &mut px);
            picture.write_region(area, px.as_flattened());
            let clean = crate::ai_cmds::denoised(&picture, size, strength, ctx)?;
            let mut copy = Layer::new(format!("{} Denoised", layer.name), LayerContent::Raster(clean));
            (copy.mask, copy.vector_mask) = (layer.mask.clone(), layer.vector_mask.clone());
            (copy.blend, copy.clipped) = (layer.blend, layer.clipped);
            let made = copy.id;
            doc.insert_above(Some(id), copy);
            *active = Some(made);
            Ok(made)
        },
        |made| json!({"layer": made.0}),
    )
}

// ---------- Refine Cutout Edges ----------

/// The layer's cutout as coverage over `canvas`: its mask, or its own transparency when it has none.
fn coverage(layer: &Layer, canvas: Rect) -> Option<Surface> {
    if let Some(mask) = &layer.mask {
        return Some(mask.surface.clone());
    }
    let pixels = layer.surface()?;
    let area = pixels.covered_bounds().intersect(&canvas);
    let mut px = vec![[0.0f32; 4]; area.width() as usize * area.height() as usize];
    pixels.read_rgba_into(area, &mut px);
    // Fully opaque pixels up to the canvas edge are no cutout.
    if area.is_empty() || (area == canvas && px.iter().all(|c| c[3] >= 1.0)) {
        return None;
    }
    Some(matting::region_surface(&Region { bbox: area, mask: px.iter().map(|c| (c[3] * 255.0).round() as u8).collect() }))
}

fn refine(s: &mut Session, p: &Value) -> Result<Value> {
    has_pixels(s).map_err(EngineError::Other)?;
    let id = layer_param(s, p)?;
    let radius = number(p, "radius", 6.0, 0.0, 100.0);
    let clean = number(p, "cleanColors", 70.0, 0.0, 100.0);
    let mut settings = RefineParams {
        radius,
        smart_radius: true,
        smooth: number(p, "smooth", 8.0, 0.0, 100.0),
        feather: number(p, "feather", 0.3, 0.0, 50.0),
        contrast: number(p, "contrast", 12.0, 0.0, 100.0),
        shift_edge: number(p, "shiftEdge", -8.0, -100.0, 100.0),
    };
    crate::jobs::edit_job(
        s,
        "Refine Cutout Edges",
        move |doc, _, ctx| {
            let canvas = doc.bounds();
            let layer = doc.layer(id).ok_or(EngineError::NoLayer(id))?;
            let rough = coverage(layer, canvas).ok_or_else(|| other("the layer has no cutout yet: use AI Cutout or Remove Background, or add a layer mask"))?;
            // Behind a cutout without a mask there is no picture left to find the edge in.
            let has_mask = layer.mask.is_some();
            if !has_mask {
                settings.radius = 0.0;
            }
            let refined = ctx
                .stage(0.05, 0.75, "Refining edge", |ctl| {
                    crate::smartselect_cmds::with_doc_sampler(doc, Some(id), false, |smp, _| {
                        matting::refine_surface_with_interrupt(smp, &rough, canvas, &settings, None, ctl)
                    })
                })
                .map_err(other)?;
            ctx.check()?;
            let refined = refined.ok_or_else(|| other("the cutout hides the whole layer"))?;
            crate::extra_cmds::background_to_layer_for_mask(doc, id);
            let old = doc.layer(id).and_then(|l| l.mask.clone()).unwrap_or_else(LayerMask::reveal_all);
            let mask = crate::commands::mask_at_depth(LayerMask { surface: refined.clone(), ..old }, doc.depth)?;
            let layer = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
            layer.mask = Some(mask);
            ctx.progress(0.8, "Cleaning edge colors");
            if clean > 0.0
                && let LayerContent::Raster(pixels) = &mut layer.content
                && pixels.format().alpha
            {
                *pixels = matting::decontaminate_surface(pixels, &refined, radius.max(3.0), clean);
            }
            Ok(())
        },
        move |()| json!({"layer": id.0}),
    )
}

// ---------- Blend Layer Transition ----------

/// The sides a transition fades: left, top, right, bottom.
fn sides(name: &str, layer: Rect, canvas: Rect) -> [bool; 4] {
    match name {
        "left" => [true, false, false, false],
        "top" => [false, true, false, false],
        "right" => [false, false, true, false],
        "bottom" => [false, false, false, true],
        "all" => [true; 4],
        // The sides that end inside the picture, where a hard edge shows.
        _ => {
            let inside = [layer.x0 > canvas.x0, layer.y0 > canvas.y0, layer.x1 < canvas.x1, layer.y1 < canvas.y1];
            if inside.contains(&true) { inside } else { [true, false, false, false] }
        }
    }
}

fn transition(s: &mut Session, p: &Value) -> Result<Value> {
    has_pixels(s).map_err(EngineError::Other)?;
    let id = layer_param(s, p)?;
    let side = p.get("side").and_then(Value::as_str).unwrap_or("auto").to_string();
    let width = number(p, "width", 35.0, 1.0, 100.0) / 100.0;
    let start = number(p, "position", 0.0, 0.0, 90.0) / 100.0;
    let follow = number(p, "followDetail", 25.0, 0.0, 100.0) / 100.0;
    let replace = p.get("replaceMask").and_then(Value::as_bool).unwrap_or(false);
    crate::jobs::edit_job(
        s,
        "Blend Layer Transition",
        move |doc, _, ctx| {
            let canvas = doc.bounds();
            let layer = doc.layer(id).ok_or(EngineError::NoLayer(id))?;
            let pixels = layer.surface().ok_or_else(|| other("the layer has no pixels"))?;
            let area = pixels.covered_bounds().intersect(&canvas);
            if area.is_empty() {
                return Err(other("the layer has no pixels on the canvas"));
            }
            let (w, h) = (area.width() as usize, area.height() as usize);
            let fades = sides(&side, area, canvas);
            let mut px = vec![[0.0f32; 4]; w * h];
            pixels.read_rgba_into(area, &mut px);
            ctx.check()?;
            // Bright parts reach further into the fade than dark ones, so it follows the picture instead of a ruler.
            let tones: Vec<f32> = px.iter().map(|c| (c[0] + c[1] + c[2]) / 3.0 * c[3]).collect();
            let broad = wide_blur(&tones, w, h, (w.min(h) as f32 * 0.10).max(2.0));
            let fine = wide_blur(&tones, w, h, (w.min(h) as f32 * 0.006).max(0.7));
            let part = |from: usize, size: usize| ((from as f32 + 0.5) / size as f32 - start) / (width * (1.0 - start)).max(1e-3);
            let old = layer.mask.as_ref().filter(|_| !replace);
            let mask: Vec<f32> = (0..w * h)
                .map(|i| {
                    let (x, y) = (i % w, i / w);
                    let far = [part(x, w), part(y, h), part(w - 1 - x, w), part(h - 1 - y, h)];
                    let t = far.iter().zip(fades).filter(|(_, on)| *on).map(|(t, _)| t.clamp(0.0, 1.0)).fold(1.0f32, |a, t| a * (t * t * (3.0 - 2.0 * t)));
                    let t = (t + (fine[i] - broad[i]) * follow * 6.0 * t * (1.0 - t)).clamp(0.0, 1.0);
                    t * old.map_or(1.0, |m| m.surface.sample_channel(area.x0 + x as i32, area.y0 + y as i32, 0))
                })
                .collect();
            let mut surface = Surface::with_default(PixelFormat::GRAY8, &[0.0]);
            surface.write_region(area, &mask);
            crate::extra_cmds::background_to_layer_for_mask(doc, id);
            let mask = crate::commands::mask_at_depth(LayerMask { surface, ..LayerMask::reveal_all() }, doc.depth)?;
            doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?.mask = Some(mask);
            Ok(())
        },
        move |()| json!({"layer": id.0}),
    )
}

// ---------- Clean Up Layers ----------

fn has_doc(s: &Session) -> std::result::Result<(), String> {
    s.active().map(|_| ()).ok_or_else(|| "no document open".into())
}

/// Whether the app or a paste gave the name, not a person: "Layer 3", "Layer 3 copy 2", "Background copy".
fn unnamed(name: &str) -> bool {
    let first = name.split(" copy").next().unwrap_or(name).trim();
    let numbered = |word: &str| first.strip_prefix(word).is_some_and(|n| n.trim().chars().all(|c| c.is_ascii_digit()));
    first.is_empty() || numbered("Layer") || (first == "Background" && name != "Background")
}

/// The layer's main colour in a word.
fn colour_word([r, g, b]: [f32; 3]) -> &'static str {
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let spread = hi - lo;
    if hi < 0.12 {
        return "Black";
    }
    if spread < 0.07 + 0.05 * hi {
        return if hi > 0.88 { "White" } else { "Gray" };
    }
    let turn = if hi == r {
        ((g - b) / spread).rem_euclid(6.0)
    } else if hi == g {
        (b - r) / spread + 2.0
    } else {
        (r - g) / spread + 4.0
    } * 60.0;
    match turn {
        t if !(14.0..345.0).contains(&t) => {
            if hi < 0.45 {
                "Dark Red"
            } else {
                "Red"
            }
        }
        t if t < 42.0 => {
            if hi < 0.6 {
                "Brown"
            } else {
                "Orange"
            }
        }
        t if t < 68.0 => "Yellow",
        t if t < 165.0 => "Green",
        t if t < 195.0 => "Teal",
        t if t < 255.0 => "Blue",
        t if t < 295.0 => "Purple",
        _ => "Pink",
    }
}

/// A name for a pixel layer from what it holds.
fn describe(pixels: &Surface, canvas: Rect) -> Option<String> {
    let area = pixels.covered_bounds();
    if area.is_empty() {
        return None;
    }
    let (w, h) = (area.width() as usize, area.height() as usize);
    let step = (w.max(h) / 160).max(1);
    let (mut sum, mut weight, mut squares, mut count) = ([0.0f64; 3], 0.0f64, 0.0f64, 0usize);
    for y in (area.y0..area.y1).step_by(step) {
        for x in (area.x0..area.x1).step_by(step) {
            let c = pixels.rgba(x, y);
            let l = f64::from((c[0] + c[1] + c[2]) / 3.0);
            (0..3).for_each(|i| sum[i] += f64::from(c[i] * c[3]));
            squares += l * l * f64::from(c[3]);
            weight += f64::from(c[3]);
            count += 1;
        }
    }
    if weight <= 0.0 {
        return None;
    }
    let mean = sum.map(|v| (v / weight) as f32);
    let level = f64::from(mean.iter().sum::<f32>() / 3.0);
    let flat = (squares / weight - level * level).max(0.0).sqrt() < 0.03;
    let full = weight / count.max(1) as f64 > 0.97;
    let fills = area.width() * 10 >= canvas.width() * 9 && area.height() * 10 >= canvas.height() * 9;
    let kind = match (flat, full, fills) {
        (true, true, true) => "Fill",
        (true, ..) => "Shape",
        (false, true, true) => "Picture",
        (false, true, false) => "Photo",
        (false, false, _) if weight / (count.max(1) as f64) < 0.12 => "Strokes",
        _ => "Cutout",
    };
    Some(format!("{} {kind}", colour_word(mean)))
}

fn clean_up(s: &mut Session, p: &Value) -> Result<Value> {
    let on = |key: &str| p.get(key).and_then(Value::as_bool).unwrap_or(true);
    let (delete, rename) = (on("deleteEmpty"), on("rename"));
    let (removed, renamed) = s.edit("Clean Up Layers", |doc, active| {
        let canvas = doc.bounds();
        let empty: Vec<LayerId> = doc
            .walk()
            .into_iter()
            .filter(|(_, _, l)| delete && !doc.is_background(l.id) && !doc.effective_locks(l.id).all)
            .filter(|(_, _, l)| match &l.content {
                LayerContent::Raster(pixels) => l.generative.is_none() && l.video.is_none() && l.frame.is_none() && pixels.covered_bounds().is_empty(),
                _ => false,
            })
            .map(|(_, _, l)| l.id)
            .collect();
        let mut removed = 0;
        for id in empty {
            // A document keeps at least one layer.
            if doc.layers.len() > 1 || doc.path_of(id).is_some_and(|path| path.len() > 1) {
                removed += usize::from(doc.remove(id).is_some());
            }
        }
        if active.is_some_and(|id| doc.layer(id).is_none()) {
            *active = doc.layers.last().map(|l| l.id);
        }
        let names: Vec<(LayerId, String)> = doc
            .walk()
            .into_iter()
            .filter(|(_, _, l)| rename && !doc.is_background(l.id) && unnamed(&l.name))
            .filter_map(|(_, _, l)| match &l.content {
                LayerContent::Raster(pixels) => Some((l.id, describe(pixels, canvas)?)),
                _ => None,
            })
            .collect();
        let mut taken: Vec<String> = doc.walk().into_iter().map(|(_, _, l)| l.name.clone()).collect();
        let renamed = names.len();
        for (id, name) in names {
            let mut own = name.clone();
            let mut n = 2;
            while taken.contains(&own) {
                own = format!("{name} {n}");
                n += 1;
            }
            taken.push(own.clone());
            if let Some(l) = doc.layer_mut(id) {
                l.name = own;
            }
        }
        Ok((removed, renamed))
    })?;
    Ok(json!({"removed": removed, "renamed": renamed}))
}

/// The command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: DENOISE,
            label: "AI Denoise…",
            menu: &["Image"],
            shortcut: None,
            params: r##"{"strength":0..100=80} → {layer} (clears noise and JPEG blocks into a new layer above the active one; runs on this computer)"##,
            enabled: denoise_enabled,
            run: denoise,
            journal: true,
        },
        CommandSpec {
            id: REFINE,
            label: "Refine Cutout Edges…",
            menu: &["Layer"],
            shortcut: None,
            params: r##"{"radius":0..100=6,"smooth":0..100=8,"feather":0..50=0.3,"contrast":0..100=12,"shiftEdge":-100..100=-8,"cleanColors":0..100=70} → {layer} (redraws the edge of the layer's mask around hair and soft edges, and takes the old background's colour out of it)"##,
            enabled: has_pixels,
            run: refine,
            journal: true,
        },
        CommandSpec {
            id: TRANSITION,
            label: "Blend Layer Transition…",
            menu: &["Layer"],
            shortcut: None,
            params: r##"{"side":"auto|left|right|top|bottom|all","width":1..100=35,"position":0..90=0,"followDetail":0..100=25,"replaceMask":bool=false} → {layer} (fades the layer into what lies below with a layer mask)"##,
            enabled: has_pixels,
            run: transition,
            journal: true,
        },
        CommandSpec {
            id: CLEAN_UP,
            label: "Clean Up Layers…",
            menu: &["Layer"],
            shortcut: None,
            params: r##"{"deleteEmpty":bool=true,"rename":bool=true} → {removed,renamed} (deletes empty pixel layers and names the unnamed ones after what they hold)"##,
            enabled: has_doc,
            run: clean_up,
            journal: true,
        },
    ]
}

#[cfg(test)]
#[path = "scene_cmds_tests.rs"]
mod scene_cmds_tests;
