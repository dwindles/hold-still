//! Layer › Harmonize into Scene (#19634): matches the active layer to the layers below it in colour, light and
//! edges, and gives it a shadow and a reflection. It is measured from the picture, on this computer, by no service.
//!
//! The enable rule is the reference application's, measured row by row: exactly one layer is
//! targeted, and it is a visible, non-empty pixel layer or smart object (not the Background) whose
//! bounds do not cover the whole canvas in both directions, here in an RGB document at 8 or 16 bits per channel.
//!
//! The layer itself is kept, hidden: the result, its shadow and its reflection are layers of their own above it.

use photocraft_algo::matting::wide_blur;
use photocraft_color::{BlendMode, ColorMode, PixelFormat, SampleType};
use photocraft_doc::{Document, Effects, Layer, LayerContent, LayerId};
use photocraft_geom::Rect;
use photocraft_raster::Surface;
use serde_json::{Value, json};

use crate::jobs::JobCtx;
use crate::{EngineError, Result, Session};

/// The command id.
pub const ID: &str = "layer.blendIntoScene";

/// The command's parameters.
pub const PARAMS: &str = r##"{"color":0..100=70,"light":0..100=45,"edges":0..100=35,"shadow":0..100=50,"shadowSide":"auto|left|right|below","reflection":0..100=0} (matches the active layer to the layers below it; shadowSide is where the shadow falls, auto by the picture's own light) → {layer,shadow,reflection}"##;

pub(super) fn enabled(s: &Session) -> std::result::Result<(), String> {
    let st = s.active().ok_or("no document open")?;
    let doc = &st.doc;
    if doc.mode != ColorMode::Rgb {
        return Err("works in RGB documents only".into());
    }
    if doc.depth == SampleType::F32 {
        return Err("works at 8 and 16 bits per channel only".into());
    }
    let id = st.active_layer.ok_or("no active layer")?;
    if st.selected_layers().len() > 1 {
        return Err("works on one layer at a time".into());
    }
    let l = doc.layer(id).ok_or("no active layer")?;
    if doc.is_background(id) {
        return Err("the Background cannot be blended into the layers below it".into());
    }
    if !matches!(l.content, LayerContent::Raster(_) | LayerContent::Smart(_)) {
        return Err(format!("active layer is {} {} layer, not a pixel layer or smart object", l.content.article(), l.content.kind_name()));
    }
    if !l.visible {
        return Err("the layer is hidden".into());
    }
    // Clear pixels are empty whatever colour they keep (the Eraser leaves it at zero alpha), so an erased layer is
    // empty and clear margins don't make a layer span the canvas.
    let b = l.surface().map(|s| s.covered_bounds()).filter(|b| !b.is_empty()).ok_or("the layer is empty")?;
    let canvas = doc.bounds();
    if b.x0 <= canvas.x0 && b.y0 <= canvas.y0 && b.x1 >= canvas.x1 && b.y1 >= canvas.y1 {
        return Err("the layer covers the whole canvas: nothing shows below it to blend into".into());
    }
    Ok(())
}

/// What the picture is matched by.
struct Settings {
    colour: f32,
    light: f32,
    edges: f32,
    shadow: f32,
    lean: Option<f32>,
    reflection: f32,
}

impl Settings {
    fn read(p: &Value) -> Self {
        let n = |key: &str| p.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).map(|v| v as f32 / 100.0);
        let part = |key: &str, d: f32| n(key).unwrap_or(d).clamp(0.0, 1.0);
        Self {
            colour: part("color", 0.70),
            light: part("light", 0.45),
            edges: part("edges", 0.35),
            shadow: part("shadow", 0.50),
            lean: match p.get("shadowSide").and_then(Value::as_str) {
                Some("left") => Some(-0.8),
                Some("right") => Some(0.8),
                Some("below") => Some(0.0),
                _ => None,
            },
            reflection: part("reflection", 0.0),
        }
    }
}

/// Straight RGBA pixels of an area.
struct Pixels {
    rect: Rect,
    px: Vec<[f32; 4]>,
}

fn luma(c: &[f32; 4]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

impl Pixels {
    fn size(&self) -> (usize, usize) {
        (self.rect.width() as usize, self.rect.height() as usize)
    }

    fn get(&self, x: i32, y: i32) -> [f32; 4] {
        if x < self.rect.x0 || y < self.rect.y0 || x >= self.rect.x1 || y >= self.rect.y1 {
            return [0.0; 4];
        }
        let i = (y - self.rect.y0) as usize * self.rect.width() as usize + (x - self.rect.x0) as usize;
        self.px.get(i).copied().unwrap_or_default()
    }

    /// `f` of every pixel, blurred by `sigma` and weighted by opacity.
    fn soft(&self, sigma: f32, f: impl Fn(&[f32; 4]) -> f32) -> Vec<f32> {
        let (w, h) = self.size();
        let sum = wide_blur(&self.px.iter().map(|c| f(c) * c[3]).collect::<Vec<_>>(), w, h, sigma);
        let weight = wide_blur(&self.px.iter().map(|c| c[3]).collect::<Vec<_>>(), w, h, sigma);
        sum.into_iter().zip(weight).map(|(s, w)| if w > 1e-4 { s / w } else { 0.0 }).collect()
    }
}

/// How an area looks: its average colour, how colourful it is, and its darkest and lightest tones.
struct Tone {
    mean: [f32; 3],
    colourful: f32,
    dark: f32,
    bright: f32,
}

impl Tone {
    fn of(px: &[[f32; 4]]) -> Option<Self> {
        let mut sum = [0.0f64; 5];
        let mut counts = [0.0f64; 256];
        for c in px.iter().filter(|c| c[3] > 0.02) {
            let (a, l) = (f64::from(c[3]), luma(c));
            (0..3).for_each(|i| sum[i] += f64::from(c[i]) * a);
            let spread = (0..3).map(|i| (c[i] - l).abs()).fold(0.0, f32::max);
            sum[3] += f64::from(spread) * a;
            sum[4] += a;
            if let Some(n) = counts.get_mut((l.clamp(0.0, 1.0) * 255.0) as usize) {
                *n += a;
            }
        }
        if sum[4] < 1.0 {
            return None;
        }
        let level = |part: f64| {
            let mut seen = 0.0;
            counts.iter().position(|n| {
                seen += n;
                seen >= sum[4] * part
            })
        };
        let at = |part: f64| level(part).unwrap_or(255) as f32 / 255.0;
        Some(Self { mean: [0, 1, 2].map(|i| (sum[i] / sum[4]) as f32), colourful: (sum[3] / sum[4]) as f32, dark: at(0.03), bright: at(0.97) })
    }
}

/// The layers of `doc` below `id`, as the picture they make.
fn beneath(doc: &Document, id: LayerId, area: Rect) -> Pixels {
    let mut below = doc.clone();
    let target = doc.path_of(id).unwrap_or_default();
    let above: Vec<LayerId> = doc
        .walk()
        .into_iter()
        .filter(|(path, _, l)| l.id == id || path.iter().zip(&target).find(|(a, b)| a != b).is_some_and(|(a, b)| a > b))
        .map(|(_, _, l)| l.id)
        .collect();
    for id in above {
        if let Some(l) = below.layer_mut(id) {
            l.visible = false;
        }
    }
    let shown = photocraft_compose::render(&below, area);
    Pixels { rect: shown.rect, px: shown.into_px() }
}

/// The layer's own pixels with its masks, without effects and opacity.
fn own(doc: &Document, layer: &Layer, area: Rect) -> Pixels {
    let mut plain = layer.clone();
    plain.effects = Effects::default();
    (plain.opacity, plain.fill_opacity, plain.blend, plain.clipped) = (1.0, 1.0, BlendMode::Normal, false);
    let shown = photocraft_compose::render_layer_in(doc, &plain, area);
    Pixels { rect: shown.rect, px: shown.into_px() }
}

/// `v` moved by at most `most` either way.
fn held(v: f32, most: f32) -> f32 {
    v.clamp(-most, most)
}

/// The object's pixels in the colours and light of the scene around it.
fn matched(object: &Pixels, scene: &Pixels, k: &Settings) -> Option<Vec<[f32; 4]>> {
    let (from, to) = (Tone::of(&object.px)?, Tone::of(&scene.px)?);
    let grey = |m: &[f32; 3]| luma(&[m[0], m[1], m[2], 1.0]);
    let (l0, l1) = (grey(&from.mean), grey(&to.mean));
    // The scene's cast, and how far the object's own differs from it.
    let cast: [f32; 3] = std::array::from_fn(|i| held((to.mean[i] - l1) - (from.mean[i] - l0), 0.16) * k.colour * 0.75);
    let vivid = 1.0 + ((to.colourful / from.colourful.max(0.02)).clamp(0.6, 1.3) - 1.0) * k.colour * 0.6;
    // Darkest to darkest and lightest to lightest, part of the way.
    let slope = ((to.bright - to.dark) / (from.bright - from.dark).max(0.08)).clamp(0.65, 1.4);
    let shift = held(l1 - l0, 0.22);
    let tone = |l: f32| l + ((l - l0) * (slope - 1.0) + shift) * k.light * 0.75;
    let (w, h) = object.size();
    let wide = (w.min(h) as f32 * 0.30).max(3.0);
    let local = scene.soft(wide, luma);
    let rim = (w.min(h) as f32 * 0.018).clamp(1.2, 24.0);
    let cover = wide_blur(&object.px.iter().map(|c| c[3]).collect::<Vec<_>>(), w, h, rim);
    let behind: [Vec<f32>; 3] = std::array::from_fn(|i| scene.soft(rim * 2.0, move |c| c[i]));
    let (sw, across) = (scene.rect.width() as usize, |x: i32| (x - scene.rect.x0) as usize);
    let mut out = Vec::with_capacity(object.px.len());
    for (i, c) in object.px.iter().enumerate() {
        if c[3] <= 0.0 {
            out.push([0.0; 4]);
            continue;
        }
        let (x, y) = (object.rect.x0 + (i % w) as i32, object.rect.y0 + (i / w) as i32);
        let at = (y - scene.rect.y0) as usize * sw + across(x);
        let l = luma(c);
        let near = local.get(at).copied().unwrap_or(l1);
        let lit = 1.0 + ((near / l1.max(0.05)).clamp(0.6, 1.5) - 1.0) * k.light * 0.6;
        let l2 = (tone(l) * lit).clamp(0.0, 1.0);
        // Light tones and dark tones hold less of a cast than middle ones.
        let hold = 0.45 + 0.55 * (1.0 - (2.0 * l2 - 1.0).powi(2));
        // Light from behind creeps round the edge.
        let wrap = ((1.0 - cover.get(i).copied().unwrap_or(1.0)) * 1.5).clamp(0.0, 0.75) * k.edges;
        let v: [f32; 3] = std::array::from_fn(|n| {
            let v = (l2 + (c[n] - l) * vivid * (l2 / l.max(0.05)).clamp(0.6, 1.4) + cast[n] * hold).clamp(0.0, 1.0);
            v + (behind[n].get(at).copied().unwrap_or(v) - v) * wrap
        });
        out.push([v[0], v[1], v[2], c[3]]);
    }
    Some(out)
}

/// Which way the shadow falls: away from the scene's brighter side, −1 (left) to 1 (right).
fn lean(scene: &Pixels) -> f32 {
    let w = scene.rect.width() as usize;
    let mut side = [[0.0f64; 2]; 2];
    for (i, c) in scene.px.iter().enumerate() {
        let s = &mut side[usize::from(i % w.max(1) * 2 >= w)];
        s[0] += f64::from(luma(c) * c[3]);
        s[1] += f64::from(c[3]);
    }
    let mean = |s: [f64; 2]| if s[1] > 0.0 { s[0] / s[1] } else { 0.0 };
    let d = ((mean(side[0]) - mean(side[1])) * 5.0) as f32;
    // Even light still throws a shadow a little to one side.
    if d.abs() < 0.15 { 0.3 } else { d.clamp(-1.0, 1.0) }
}

/// How flat the ground lies: a shadow's length for each pixel of the object's height.
const FLAT: f32 = 0.30;

/// The shadow the object throws on the ground at its foot.
fn shadow(object: &Pixels, scene: &Pixels, k: &Settings, canvas: Rect) -> Option<Pixels> {
    let (w, h) = (object.rect.width() as f32, object.rect.height() as f32);
    let side = k.lean.unwrap_or_else(|| lean(scene));
    let reach = (h * FLAT * side.abs() * 1.4 + h * 0.12) as i32 + 4;
    let foot = object.rect.y1;
    let rect =
        Rect::new(object.rect.x0 - reach, foot - (h * (FLAT + 0.12)) as i32 - 4, object.rect.x1 + reach, foot + (h * 0.10) as i32 + 4).intersect(&canvas);
    if rect.is_empty() {
        return None;
    }
    let (rw, rh) = (rect.width() as usize, rect.height() as usize);
    let mut thrown = Vec::with_capacity(rw * rh);
    let mut under = Vec::with_capacity(rw * rh);
    for y in rect.y0..rect.y1 {
        let up = (foot - y) as f32 - 0.5;
        for x in rect.x0..rect.x1 {
            let high = up / FLAT;
            let a = if up < 0.0 || high >= h { 0.0 } else { object.get((x as f32 - high * FLAT * side * 1.4).round() as i32, foot - 1 - high as i32)[3] };
            thrown.push(a);
            // Where it touches the ground: its lowest twentieth, pressed flat.
            under.push(object.get(x, foot - 1 - (up.abs() * 0.5) as i32)[3] * if up.abs() < h * 0.025 { 1.0 } else { 0.0 });
        }
    }
    let size = w.min(h);
    let (near, far) = (wide_blur(&thrown, rw, rh, (size * 0.008).max(0.7)), wide_blur(&thrown, rw, rh, (size * 0.05).max(1.5)));
    let touch = wide_blur(&under, rw, rh, (size * 0.016).max(1.0));
    let dark = Tone::of(&scene.px).map_or([0.0; 3], |t| t.mean.map(|v| v * 0.16));
    let px = (0..rw * rh)
        .map(|i| {
            let t = ((foot - rect.y0 - (i / rw) as i32) as f32 / (h * FLAT)).clamp(0.0, 1.0);
            let soft = (t * 1.6).min(1.0);
            let cast = (near[i] * (1.0 - soft) + far[i] * soft) * (1.0 - t * 0.75) * 0.8;
            [dark[0], dark[1], dark[2], (cast.max(touch[i] * 0.95) * k.shadow * 1.3).clamp(0.0, 0.95)]
        })
        .collect();
    Some(Pixels { rect, px })
}

/// The object mirrored below its foot, fading out.
fn reflection(object: &Pixels, colours: &[[f32; 4]], k: &Settings, canvas: Rect) -> Option<Pixels> {
    let h = object.rect.height() as f32;
    let long = (h * 0.6).ceil() as i32;
    let foot = object.rect.y1;
    let rect = Rect::new(object.rect.x0, foot, object.rect.x1, foot + long).intersect(&canvas);
    if rect.is_empty() || k.reflection <= 0.0 {
        return None;
    }
    let lit = Pixels { rect: object.rect, px: colours.to_vec() };
    let mut px = Vec::with_capacity(rect.width() as usize * rect.height() as usize);
    for y in rect.y0..rect.y1 {
        let down = y - foot;
        let fade = (1.0 - down as f32 / long as f32).powf(1.6) * k.reflection * 0.75;
        // Further from the foot the ground scatters it more.
        let spread = 1 + (down as f32 / h * 14.0) as i32;
        for x in rect.x0..rect.x1 {
            let mut sum = [0.0f32; 4];
            for s in -2..=2 {
                let c = lit.get(x + s * spread / 2, foot - 1 - down);
                (0..3).for_each(|i| sum[i] += c[i] * c[3] / 5.0);
                sum[3] += c[3] / 5.0;
            }
            let a = sum[3].max(1e-5);
            px.push([sum[0] / a, sum[1] / a, sum[2] / a, sum[3] * fade]);
        }
    }
    Some(Pixels { rect, px })
}

/// `px` as a pixel layer.
fn layer_of(name: String, pixels: &Pixels, depth: SampleType) -> Layer {
    let mut surface = Surface::new(PixelFormat::new(ColorMode::Rgb, depth, true));
    surface.write_region(pixels.rect, pixels.px.as_flattened());
    Layer::new(name, LayerContent::Raster(surface))
}

/// The ids of the layers made: the result, its shadow and its reflection.
type Made = (LayerId, Option<LayerId>, Option<LayerId>);

fn harmonize(doc: &mut Document, id: LayerId, k: &Settings, ctx: &JobCtx) -> Result<Made> {
    let canvas = doc.bounds();
    let source = doc.layer(id).ok_or(EngineError::NoLayer(id))?.clone();
    let bounds = source.surface().map(|s| s.covered_bounds()).unwrap_or(Rect::EMPTY).intersect(&canvas);
    if bounds.is_empty() {
        return Err(EngineError::Other("the layer has no pixels on the canvas".into()));
    }
    ctx.progress(0.05, "Reading the scene");
    let object = own(doc, &source, bounds);
    let around = (bounds.width().max(bounds.height()) as f32 * 0.35) as i32 + 16;
    let scene = beneath(doc, id, bounds.inflate(around).intersect(&canvas));
    ctx.check()?;
    ctx.progress(0.4, "Matching color and light");
    let Some(px) = matched(&object, &scene, k) else { return Err(EngineError::Other("nothing shows below the layer to match it to".into())) };
    ctx.check()?;
    ctx.progress(0.75, "Adding the shadow");
    let shade = if k.shadow > 0.0 { shadow(&object, &scene, k, canvas) } else { None };
    let mirror = reflection(&object, &px, k, canvas);
    let mut result = layer_of(format!("{} in Scene", source.name), &Pixels { rect: bounds, px }, doc.depth);
    (result.opacity, result.fill_opacity, result.blend) = (source.opacity, source.fill_opacity, source.blend);
    result.effects = source.effects.clone();
    result.clipped = source.clipped;
    let mut below = id;
    let mut add = |doc: &mut Document, layer: Layer| {
        let new = layer.id;
        doc.insert_above(Some(below), layer);
        below = new;
        new
    };
    let mirror = mirror.map(|m| {
        let mut l = layer_of(format!("{} Reflection", source.name), &m, doc.depth);
        l.clipped = source.clipped;
        add(doc, l)
    });
    let shade = shade.map(|m| {
        let mut l = layer_of(format!("{} Shadow", source.name), &m, doc.depth);
        (l.blend, l.clipped) = (BlendMode::Multiply, source.clipped);
        add(doc, l)
    });
    let made = add(doc, result);
    if let Some(l) = doc.layer_mut(id) {
        l.visible = false;
    }
    Ok((made, shade, mirror))
}

pub(super) fn run(s: &mut Session, p: &Value) -> Result<Value> {
    enabled(s).map_err(EngineError::Other)?;
    let id = s.active().and_then(|st| st.active_layer).ok_or_else(|| EngineError::Other("no active layer".into()))?;
    let settings = Settings::read(p);
    crate::jobs::edit_job(
        s,
        "Harmonize into Scene",
        move |doc, active, ctx| {
            let made = harmonize(doc, id, &settings, ctx)?;
            *active = Some(made.0);
            Ok(made)
        },
        |(layer, shadow, reflection)| json!({"layer": layer.0, "shadow": shadow.map(|l| l.0), "reflection": reflection.map(|l| l.0)}),
    )
}

#[cfg(test)]
#[path = "blend_into_scene_tests.rs"]
mod blend_into_scene_tests;
