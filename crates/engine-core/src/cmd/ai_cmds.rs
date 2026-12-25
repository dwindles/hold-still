//! AI Cutout and AI Enlarge: the two tools that run a model (`photocraft-ml`) on this computer.
//! Their model files are installed beside the app; without them the tools say what is missing.

use photocraft_algo::resample::{Resample, resize_surface_in_canvas};
use photocraft_algo::segment::{Region, Sampler};
use photocraft_color::{ColorMode, PixelFormat, SampleType};
use photocraft_doc::{Document, Layer, LayerContent};
use photocraft_geom::{Rect, Size};
use photocraft_ml::{CUTOUT_SIDE, ENLARGE, ENLARGE_MARGIN, Model};
use photocraft_raster::Surface;
use serde_json::{Value, json};

use super::file_cmds::{check_flattenable, flattened, native_doc};
use crate::commands::CommandSpec;
use crate::jobs::JobCtx;
use crate::{EngineError, Result, Session};

const ENLARGE_CMD: &str = "image.aiEnlarge";
const CUTOUT_CMD: &str = "image.aiCutout";

/// The side of the piece of the picture enlarged at once: progress moves and Cancel is heard between pieces.
const TILE: i32 = 320;
/// The largest result, in pixels.
const MAX_RESULT: u64 = 400_000_000;

fn other(e: impl std::fmt::Display) -> EngineError {
    EngineError::Other(e.to_string())
}

/// `px` (`w × h`) at `(x, y)` in pixel centres, blended between the four pixels around it.
fn between<const N: usize>(px: &[[f32; N]], (w, h): (usize, usize), x: f32, y: f32) -> [f32; N] {
    let (x, y) = (x.clamp(0.0, (w.max(1) - 1) as f32), y.clamp(0.0, (h.max(1) - 1) as f32));
    let (x0, y0) = (x as usize, y as usize);
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let at = |x: usize, y: usize| px.get(y.min(h - 1) * w + x.min(w - 1)).copied().unwrap_or([0.0; N]);
    let (a, b, c, d) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
    std::array::from_fn(|i| (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy)
}

/// `px` (`from`) squeezed or stretched to `to`.
fn stretched<const N: usize>(px: &[[f32; N]], from: (usize, usize), to: (usize, usize)) -> Vec<[f32; N]> {
    let (sx, sy) = (from.0 as f32 / to.0 as f32, from.1 as f32 / to.1 as f32);
    (0..to.1).flat_map(|y| (0..to.0).map(move |x| (x, y))).map(|(x, y)| between(px, from, (x as f32 + 0.5) * sx - 0.5, (y as f32 + 0.5) * sy - 0.5)).collect()
}

/// The main person or object within `area` as the model sees it, or `None` when it sees none.
pub(crate) fn smart_region(sampler: &dyn Sampler, area: Rect) -> Result<Option<Region>> {
    if area.is_empty() {
        return Ok(None);
    }
    let side = (CUTOUT_SIDE, CUTOUT_SIDE);
    let small = sampler.rgb_scaled(area, (area.width().max(area.height()) as usize / CUTOUT_SIDE).max(1));
    let mask = photocraft_ml::cutout(&stretched(&small.px, (small.w, small.h), side)).map_err(other)?;
    // A few stray pixels are no subject.
    if mask.iter().filter(|v| **v > 0.5).count() < mask.len() / 2000 {
        return Ok(None);
    }
    let mask: Vec<[f32; 1]> = mask.into_iter().map(|v| [v]).collect();
    let mask = stretched(&mask, side, (area.width() as usize, area.height() as usize));
    Ok(Some(Region { bbox: area, mask: mask.into_iter().map(|[v]| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect() }))
}

/// Gives the fully transparent pixels next to visible ones their colour, so an edge isn't enlarged with
/// whatever colour lies hidden behind it.
fn bleed(px: &mut [[f32; 4]], w: usize) {
    if w == 0 || px.iter().all(|p| p[3] > 0.0) {
        return;
    }
    let mut known: Vec<bool> = px.iter().map(|p| p[3] > 0.0).collect();
    for _ in 0..6 {
        let mut found = Vec::new();
        for i in (0..px.len()).filter(|i| !known[*i]) {
            let x = i % w;
            let near = [(x > 0).then(|| i.wrapping_sub(1)), (x + 1 < w).then_some(i + 1), i.checked_sub(w), Some(i + w)];
            let near: Vec<[f32; 4]> = near.into_iter().flatten().filter(|n| known.get(*n) == Some(&true)).filter_map(|n| px.get(n).copied()).collect();
            if !near.is_empty() {
                found.push((i, [0, 1, 2].map(|c| near.iter().map(|p| p[c]).sum::<f32>() / near.len() as f32)));
            }
        }
        for (i, [r, g, b]) in found {
            if let (Some(p), Some(k)) = (px.get_mut(i), known.get_mut(i)) {
                *p = [r, g, b, p[3]];
                *k = true;
            }
        }
    }
}

/// `picture` (its canvas `size`) at `scale` (1, 2 or 4) times its size, with `detail` of what the model draws in.
fn enlarged(picture: &Surface, size: (u32, u32), scale: usize, detail: f32, ctx: &JobCtx) -> Result<Surface> {
    let canvas = Rect::new(0, 0, size.0 as i32, size.1 as i32);
    let mut out = if scale == 1 { picture.clone() } else { resize_surface_in_canvas(picture, scale as f64, scale as f64, Resample::BicubicAutomatic, canvas) };
    let tiles: Vec<Rect> = (0..canvas.y1)
        .step_by(TILE as usize)
        .flat_map(|y| (0..canvas.x1).step_by(TILE as usize).map(move |x| Rect::new(x, y, x + TILE, y + TILE).intersect(&canvas)))
        .collect();
    let skip = ENLARGE / scale;
    for (done, tile) in tiles.iter().enumerate() {
        ctx.check()?;
        ctx.progress(0.05 + 0.95 * done as f32 / tiles.len() as f32, if scale == 1 { "Denoising" } else { "Enlarging" });
        let around = tile.inflate(ENLARGE_MARGIN as i32).intersect(&canvas);
        let (w, h) = (around.width() as usize, around.height() as usize);
        let mut px = vec![[0.0f32; 4]; w * h];
        picture.read_rgba_into(around, &mut px);
        if px.iter().all(|p| p[3] <= 0.0) {
            continue;
        }
        bleed(&mut px, w);
        let rgb: Vec<[f32; 3]> = px.iter().map(|p| [p[0], p[1], p[2]]).collect();
        let drawn = photocraft_ml::enlarge(&rgb, w, h).map_err(other)?;
        let to = Rect::new(tile.x0 * scale as i32, tile.y0 * scale as i32, tile.x1 * scale as i32, tile.y1 * scale as i32);
        let mut result = vec![[0.0f32; 4]; to.width() as usize * to.height() as usize];
        out.read_rgba_into(to, &mut result);
        let (dx, dy) = ((tile.x0 - around.x0) as usize * ENLARGE, (tile.y0 - around.y0) as usize * ENLARGE);
        let wide = to.width() as usize;
        for (i, p) in result.iter_mut().enumerate() {
            let (x, y) = (dx + (i % wide) * skip, dy + (i / wide) * skip);
            // At twice the size, each pixel is the average of the four the model drew for it.
            let mut sum = [0.0f32; 3];
            for (ox, oy) in (0..skip).flat_map(|oy| (0..skip).map(move |ox| (ox, oy))) {
                let from = drawn.get((y + oy) * w * ENLARGE + x + ox).copied().unwrap_or_default();
                sum = [0, 1, 2].map(|c| sum[c] + from[c]);
            }
            for c in 0..3 {
                p[c] += (sum[c] / (skip * skip) as f32 - p[c]) * detail;
            }
        }
        out.write_region(to, result.as_flattened());
    }
    Ok(out)
}

/// `picture` at its own size with the noise and JPEG blocks taken out: enlarged, then averaged back down.
pub(crate) fn denoised(picture: &Surface, size: (u32, u32), strength: f32, ctx: &JobCtx) -> Result<Surface> {
    enlarged(picture, size, 1, strength, ctx)
}

fn enlarge_enabled(s: &Session) -> std::result::Result<(), String> {
    native_doc(s)?;
    match s.active() {
        Some(d) if d.doc.mode != ColorMode::Rgb || d.doc.depth == SampleType::F32 => Err("AI Enlarge needs an RGB document of 8 or 16 bits per channel".into()),
        _ => Ok(()),
    }
}

fn enlarge(s: &mut Session, p: &Value) -> Result<Value> {
    enlarge_enabled(s).map_err(EngineError::Other)?;
    let bad = |msg: String| EngineError::BadParams { cmd: ENLARGE_CMD.into(), msg };
    let scale = match p.get("scale").and_then(Value::as_str).unwrap_or("x2") {
        "x2" => 2,
        "x4" => 4,
        unknown => return Err(bad(format!("unknown scale `{unknown}`"))),
    };
    let detail = p.get("detail").and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(100.0).clamp(0.0, 100.0) as f32 / 100.0;
    let source = s.active().ok_or(EngineError::NoDocument)?.doc.clone();
    check_flattenable(&source, ENLARGE_CMD)?;
    let size = (source.size.width, source.size.height);
    let (w, h) = (size.0.saturating_mul(scale), size.1.saturating_mul(scale));
    if u64::from(w) * u64::from(h) > MAX_RESULT || w.max(h) > 30_000 {
        return Err(bad(format!("the result would be {w} × {h} pixels, which is too large; choose a smaller scale or picture")));
    }
    Model::Enlarge.path().map_err(other)?;
    crate::memory_gate::ensure(&format!("enlarge the picture to {w} x {h} px"), crate::memory_gate::image_size_need(&source, w, h))?;
    crate::jobs::run(
        s,
        "AI Enlarge",
        false,
        move |ctx| {
            ctx.progress(0.0, "Reading picture");
            let picture = flattened(&source, PixelFormat::new(ColorMode::Rgb, source.depth, true));
            ctx.check()?;
            let mut doc = Document::new(format!("{} {scale}x", source.name), Size::new(w, h), ColorMode::Rgb, source.depth);
            doc.icc_profile = source.icc_profile.clone();
            doc.resolution_dpi = source.resolution_dpi;
            doc.layers = vec![Layer::new("Enlarged", LayerContent::Raster(enlarged(&picture, size, scale as usize, detail, ctx)?))].into();
            Ok(doc)
        },
        |s, doc| {
            let (width, height, layer) = (doc.size.width, doc.size.height, doc.layers.first().map(|l| l.id));
            let index = s.add_document(doc, None);
            if let Some(id) = layer {
                s.select_layer(id)?;
            }
            Ok(json!({"document": index, "width": width, "height": height}))
        },
    )
}

/// The command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: CUTOUT_CMD,
            label: "AI Cutout",
            menu: &["Image"],
            shortcut: None,
            params: r##"{"layer":id?,"sampleAllLayers":bool=false} → {layer,bounds} (hides everything but the main person or object with a layer mask; runs on this computer)"##,
            enabled: crate::cutout_cmds::enabled,
            run: crate::cutout_cmds::run_smart,
            journal: true,
        },
        CommandSpec {
            id: ENLARGE_CMD,
            label: "AI Enlarge…",
            menu: &["Image"],
            shortcut: None,
            params: r##"{"scale":"x2|x4","detail":0..100=100}"##,
            enabled: enlarge_enabled,
            run: enlarge,
            journal: true,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A document with an orange disc on blue, transparent on its right quarter when `hole`.
    fn session(w: u32, h: u32, hole: bool) -> Session {
        let mut s = crate::session();
        s.execute("file.new", json!({"width": w, "height": h, "name": "Trip", "background": "transparent"})).unwrap();
        s.edit("Paint", |doc, _| {
            let px: Vec<f32> = (0..h as i32)
                .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
                .flat_map(|(x, y)| {
                    let inside = (x - w as i32 / 2).pow(2) + (y - h as i32 / 2).pow(2) < (h as i32 / 3).pow(2);
                    let [r, g, b] = if inside { [0.95, 0.5, 0.1] } else { [0.1, 0.3, 0.7] };
                    [r, g, b, if hole && x >= w as i32 * 3 / 4 { 0.0 } else { 1.0 }]
                })
                .collect();
            doc.layers[0].surface_mut().unwrap().write_region(Rect::new(0, 0, w as i32, h as i32), &px);
            Ok(())
        })
        .unwrap();
        s
    }

    #[test]
    fn stretching_keeps_the_ends_and_flat_colour() {
        let ramp: Vec<[f32; 1]> = (0..8).map(|v| [v as f32]).collect();
        let long = stretched(&ramp, (8, 1), (32, 3));
        assert_eq!(long.len(), 96);
        assert!(long[0] == [0.0] && long[31] == [7.0]);
        assert!(long[..32].windows(2).all(|p| p[0][0] <= p[1][0]));
        assert!(stretched(&[[0.4f32; 3]; 12], (4, 3), (2, 7)).iter().flatten().all(|v| (v - 0.4).abs() < 1e-6));
    }

    #[test]
    fn hidden_colours_take_those_beside_them() {
        let mut px = vec![[0.0, 0.0, 0.0, 0.0]; 5 * 3];
        px[5] = [1.0, 0.5, 0.0, 1.0];
        bleed(&mut px, 5);
        assert_eq!(px[6], [1.0, 0.5, 0.0, 0.0]);
        assert_eq!(px[0][..3], [1.0, 0.5, 0.0]);
    }

    #[test]
    fn enlarging_needs_a_model_and_a_picture_of_a_sensible_size() {
        let mut s = session(60, 40, false);
        let docs = s.documents().len();
        assert!(s.execute(ENLARGE_CMD, json!({"scale": "x9"})).is_err());
        if !Model::Enlarge.ready() {
            let e = s.execute(ENLARGE_CMD, json!({})).unwrap_err().to_string();
            assert!(e.contains(Model::Enlarge.file()), "{e}");
        }
        assert_eq!(s.documents().len(), docs);
        s.execute("file.new", json!({"width": 9000, "height": 200})).unwrap();
        assert!(s.execute(ENLARGE_CMD, json!({"scale": "x4"})).unwrap_err().to_string().contains("too large"));
    }

    /// Runs only where the model is installed: it is too large for the repository.
    #[test]
    fn enlarging_makes_a_larger_document_that_looks_the_same() {
        if !Model::Enlarge.ready() {
            eprintln!("not run: the enlarge model is not installed (PHOTOCRAFT_AI_MODELS)");
            return;
        }
        for (scale, k) in [("x2", 2), ("x4", 4)] {
            // Wider than one tile, so pieces have to join.
            let mut s = session(400, 60, true);
            let before = s.active().unwrap().doc.clone();
            s.execute(ENLARGE_CMD, json!({"scale": scale})).unwrap();
            let doc = s.active().unwrap().doc.clone();
            assert_eq!((doc.size.width, doc.size.height), (400 * k, 60 * k));
            let (small, big) = (flattened(&before, PixelFormat::RGBA8), flattened(&doc, PixelFormat::RGBA8));
            for (x, y) in [(5, 5), (200, 30), (318, 50), (322, 10), (290, 30)] {
                let (a, b) = (small.rgba(x, y), big.rgba(x * k as i32 + 1, y * k as i32 + 1));
                assert!((0..4).all(|c| (a[c] - b[c]).abs() < 0.12), "{scale} {x},{y}: {a:?} {b:?}");
            }
        }
    }

    /// Runs only where the model is installed: it is too large for the repository.
    #[test]
    fn the_cutout_hides_the_ground_behind_the_subject() {
        if !Model::Cutout.ready() {
            eprintln!("not run: the cutout model is not installed (PHOTOCRAFT_AI_MODELS)");
            return;
        }
        let mut s = session(300, 200, false);
        s.execute(CUTOUT_CMD, json!({})).unwrap();
        let doc = &s.active().unwrap().doc;
        let mask = doc.layers[0].mask.as_ref().unwrap();
        assert!(mask.value(150, 100) > 0.8 && mask.value(5, 5) < 0.2);
    }
}
