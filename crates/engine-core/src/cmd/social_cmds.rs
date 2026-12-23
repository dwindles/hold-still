//! File › Export › Social Sizes: one picture written at the sizes posts, thumbnails, banners and
//! store pages ask for, in one go. The document is never changed.

use photocraft_algo::FilterParams;
use photocraft_algo::resample::{Resample, crop_surface, resize_surface_in_canvas, translate_surface};
use photocraft_color::{Color, ColorMode, PixelFormat, SampleType};
use photocraft_doc::{Document, Fill, Layer, LayerContent};
use photocraft_geom::{Rect, Size};
use photocraft_raster::Surface;
use serde_json::{Value, json};

use super::file_cmds::{flattened_checked, native_doc, str_param};
use crate::commands::CommandSpec;
use crate::file_cmds::{SaveOpts, encode, join, sanitize, stem, write_file};
use crate::{EngineError, Result, Session};

const CMD: &str = "file.export.socialSizes";

/// A size: its parameter, its name in the file name, its pixels and whether it is on by default.
struct Preset {
    key: &'static str,
    file: &'static str,
    size: (u32, u32),
    on: bool,
}

const fn preset(key: &'static str, file: &'static str, width: u32, height: u32, on: bool) -> Preset {
    Preset { key, file, size: (width, height), on }
}

const PRESETS: &[Preset] = &[
    preset("videoThumbnail", "video-thumbnail", 1280, 720, true),
    preset("squarePost", "square-post", 1080, 1080, true),
    preset("portraitPost", "portrait-post", 1080, 1350, true),
    preset("verticalStory", "vertical-story", 1080, 1920, true),
    preset("widePost", "wide-post", 1600, 900, false),
    preset("linkPreview", "link-preview", 1200, 630, false),
    preset("tallPin", "tall-pin", 1000, 1500, false),
    preset("channelBanner", "channel-banner", 2560, 1440, false),
    preset("profileHeader", "profile-header", 1500, 500, false),
    preset("gameIcon", "game-icon", 512, 512, false),
    preset("gameThumbnail", "game-thumbnail", 1920, 1080, false),
];

/// How a picture of another shape fills a size.
#[derive(Clone, Copy, PartialEq)]
enum Fit {
    /// Fill it, cutting off what does not fit.
    Fill,
    /// Show all of it on a colour.
    Color,
    /// Show all of it on a blurred copy of itself.
    Blur,
}

/// The size of `(w, h)` scaled to cover (`cover`) or to fit inside `to`, never below one pixel.
fn scaled((w, h): (u32, u32), to: (u32, u32), cover: bool) -> (u32, u32) {
    let (sx, sy) = (f64::from(to.0) / f64::from(w), f64::from(to.1) / f64::from(h));
    let k = if cover { sx.max(sy) } else { sx.min(sy) };
    let side = |v: u32, to: u32| {
        let v = (f64::from(v) * k).round().max(1.0) as u32;
        if cover { v.max(to) } else { v.min(to) }
    };
    (side(w, to.0), side(h, to.1))
}

/// `picture` (its canvas `from`) scaled into a `to` canvas; `focus` says which part stays when cut.
pub(crate) fn placed(picture: &Surface, from: (u32, u32), to: (u32, u32), cover: bool, focus: (f64, f64)) -> Surface {
    let (w, h) = scaled(from, to, cover);
    let canvas = Rect::new(0, 0, from.0 as i32, from.1 as i32);
    let big = resize_surface_in_canvas(picture, f64::from(w) / f64::from(from.0), f64::from(h) / f64::from(from.1), Resample::BicubicAutomatic, canvas);
    let offset = |to: u32, len: u32, focus: f64| ((f64::from(to) - f64::from(len)) * focus).round() as i32;
    let focus = if cover { focus } else { (0.5, 0.5) };
    crop_surface(&translate_surface(&big, offset(to.0, w, focus.0), offset(to.1, h, focus.1)), Rect::new(0, 0, to.0 as i32, to.1 as i32))
}

/// The finished picture at one size.
fn compose(source: &Document, picture: &Surface, to: (u32, u32), fit: Fit, focus: (f64, f64), background: [f32; 4]) -> Document {
    let from = (source.size.width, source.size.height);
    let mut doc = Document::new(source.name.clone(), Size::new(to.0, to.1), source.mode, source.depth);
    doc.icc_profile = source.icc_profile.clone();
    let mut add = |name: &str, content| doc.layers.push(Layer::new(name, content));
    if fit == Fit::Color {
        let [r, g, b, _] = background;
        add("Background", LayerContent::Fill(Fill::Solid(Color::rgb(r, g, b))));
    }
    if fit == Fit::Blur && scaled(from, to, false) != to {
        let bounds = Rect::new(0, 0, to.0 as i32, to.1 as i32);
        let radius = to.0.max(to.1) as f32 / 40.0;
        let cover = placed(picture, from, to, true, focus);
        add("Blurred", LayerContent::Raster(photocraft_algo::apply_in(&cover, &FilterParams::GaussianBlur { radius }, bounds, bounds, None, bounds)));
    }
    add("Picture", LayerContent::Raster(placed(picture, from, to, fit == Fit::Fill, focus)));
    doc
}

/// Encodes `doc`; with a limit, a JPEG or WebP is written at the best quality that stays below it.
fn encode_within(doc: &Document, name: &str, mut save: SaveOpts, limit: Option<usize>) -> Result<Vec<u8>> {
    let mut bytes = encode(doc, name, save)?.0;
    let Some(limit) = limit else { return Ok(bytes) };
    if !name.ends_with(".png") {
        let mut quality = save.quality.unwrap_or(10.0);
        while bytes.len() > limit && quality > 1.0 {
            quality -= 1.0;
            save.quality = Some(quality);
            bytes = encode(doc, name, save)?.0;
        }
    }
    if bytes.len() > limit {
        return Err(EngineError::Other(format!(
            "{name} is {} KB, over the limit of {} KB; choose JPEG or raise the limit",
            bytes.len().div_ceil(1024),
            limit / 1024
        )));
    }
    Ok(bytes)
}

fn export(s: &mut Session, p: &Value) -> Result<Value> {
    let bad = |msg: String| EngineError::BadParams { cmd: CMD.into(), msg };
    let dir = str_param(p, "dir", CMD).map_err(|_| EngineError::Other("Please specify destination.".into()))?.to_string();
    #[cfg(not(target_arch = "wasm32"))]
    if !std::path::Path::new(&dir).is_dir() {
        return Err(EngineError::Other(format!("Destination does not exist: {dir}")));
    }
    let source = &s.active().ok_or(EngineError::NoDocument)?.doc;
    if source.mode != ColorMode::Rgb || source.depth == SampleType::F32 {
        return Err(EngineError::Other("Social Sizes needs an RGB document of 8 or 16 bits per channel".into()));
    }
    let chosen: Vec<&Preset> = PRESETS.iter().filter(|o| p.get(o.key).and_then(Value::as_bool).unwrap_or(o.on)).collect();
    if chosen.is_empty() {
        return Err(bad("choose at least one size".into()));
    }
    let fit = match p.get("fit").and_then(Value::as_str).unwrap_or("fill") {
        "fill" => Fit::Fill,
        "color" => Fit::Color,
        "blur" => Fit::Blur,
        other => return Err(bad(format!("unknown fit `{other}`"))),
    };
    let format = match p.get("format").and_then(Value::as_str).unwrap_or("jpg") {
        f @ ("jpg" | "png" | "webp") => f,
        other => return Err(bad(format!("unknown format `{other}`"))),
    };
    let number = |k: &str, d: f64, lo: f64, hi: f64| p.get(k).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(d).clamp(lo, hi);
    let focus = (number("focusX", 0.5, 0.0, 1.0), number("focusY", 0.5, 0.0, 1.0));
    let limit = Some(number("maxKilobytes", 0.0, 0.0, 1e6) as usize * 1024).filter(|v| *v > 0);
    let background = crate::filters_ext::colour(p, "background", [0.0, 0.0, 0.0, 1.0]);
    let mut save = SaveOpts::from_params(s, p, CMD)?;
    if format != "png" {
        save = save.or_quality(10.0);
    }
    let prefix = p.get("prefix").and_then(Value::as_str).filter(|v| !v.trim().is_empty()).map_or_else(|| stem(&source.name), str::to_owned);
    let picture = flattened_checked(source, PixelFormat::new(source.mode, source.depth, true), CMD)?;
    let mut files = Vec::with_capacity(chosen.len());
    for o in chosen {
        let name = format!("{}-{}-{}x{}.{format}", sanitize(&prefix), o.file, o.size.0, o.size.1);
        let bytes = encode_within(&compose(source, &picture, o.size, fit, focus, background), &name, save, limit)?;
        let path = join(&dir, &name);
        write_file(&path, &bytes)?;
        files.push(json!({"path": path, "width": o.size.0, "height": o.size.1, "bytes": bytes.len()}));
    }
    Ok(json!({"files": files}))
}

/// The command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: CMD,
        label: "Social Sizes…",
        menu: &["File", "Export"],
        shortcut: None,
        params: r##"{"dir":text,"prefix":text,"videoThumbnail":bool=true,"squarePost":bool=true,"portraitPost":bool=true,"verticalStory":bool=true,"widePost":bool=false,"linkPreview":bool=false,"tallPin":bool=false,"channelBanner":bool=false,"profileHeader":bool=false,"gameIcon":bool=false,"gameThumbnail":bool=false,"fit":"fill|blur|color","background":color=#000000,"focusX":0..1=0.5,"focusY":0..1=0.5,"format":"jpg|png|webp","quality":1..12=10,"maxKilobytes":0..20000=0}"##,
        enabled: native_doc,
        run: export,
        journal: true,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(w: u32, h: u32) -> Session {
        let mut s = crate::session();
        s.execute("file.new", json!({"width": w, "height": h, "name": "Trip"})).unwrap();
        s.edit("Paint", |doc, _| {
            let surface = doc.layers[0].surface_mut().unwrap();
            surface.fill_rect(Rect::new(0, 0, w as i32 / 2, h as i32), &[1.0, 0.0, 0.0, 1.0]);
            surface.fill_rect(Rect::new(w as i32 / 2, 0, w as i32, h as i32), &[0.0, 0.0, 1.0, 1.0]);
            Ok(())
        })
        .unwrap();
        s
    }

    fn folder(name: &str) -> String {
        let dir = std::env::temp_dir().join(format!("social-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.to_string_lossy().into_owned()
    }

    #[test]
    fn writes_each_chosen_size_and_leaves_the_document_alone() {
        let mut s = session(400, 300);
        let before = s.active().unwrap().doc.clone();
        let dir = folder("sizes");
        let r = s.execute(CMD, json!({"dir": dir, "format": "png"})).unwrap();
        let files = r["files"].as_array().unwrap();
        assert_eq!(files.len(), PRESETS.iter().filter(|p| p.on).count());
        for f in files {
            let bytes = std::fs::read(f["path"].as_str().unwrap()).unwrap();
            // Width and height as the PNG header stores them.
            let side = |at: usize| u64::from(u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()));
            assert_eq!((side(16), side(20)), (f["width"].as_u64().unwrap(), f["height"].as_u64().unwrap()));
        }
        assert_eq!(s.active().unwrap().doc.size, before.size);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(s.execute(CMD, json!({"dir": dir})).unwrap_err().to_string().contains("does not exist"));
    }

    #[test]
    fn filling_leaves_no_gaps_and_the_focus_chooses_the_side() {
        let s = session(400, 300);
        let doc = &s.active().unwrap().doc;
        let picture = crate::file_cmds::flattened(doc, PixelFormat::RGBA8);
        for to in [(108, 192), (1080, 1920), (150, 50), (77, 77)] {
            let at = |fx: f64| placed(&picture, (400, 300), to, true, (fx, 0.5));
            let (left, right) = (at(0.0), at(1.0));
            for (x, y) in [(0, 0), (to.0 as i32 - 1, 0), (0, to.1 as i32 - 1), (to.0 as i32 - 1, to.1 as i32 - 1)] {
                assert_eq!(left.rgba(x, y)[3], 1.0, "{to:?} {x},{y}");
                assert_eq!(right.rgba(x, y)[3], 1.0, "{to:?} {x},{y}");
            }
            assert!(left.rgba(0, 5)[0] > 0.9 && right.rgba(to.0 as i32 - 1, 5)[2] > 0.9);
        }
    }

    #[test]
    fn fitting_shows_the_whole_picture_on_the_chosen_background() {
        let s = session(400, 100);
        let doc = &s.active().unwrap().doc;
        let picture = crate::file_cmds::flattened(doc, PixelFormat::RGBA8);
        let on = |fit| crate::file_cmds::flattened(&compose(doc, &picture, (200, 200), fit, (0.5, 0.5), [0.0, 1.0, 0.0, 1.0]), PixelFormat::RGBA8);
        let green = on(Fit::Color);
        assert!(green.rgba(5, 5)[1] > 0.99 && green.rgba(5, 5)[0] < 0.01);
        assert!(green.rgba(5, 100)[0] > 0.9 && green.rgba(195, 100)[2] > 0.9);
        let blurred = on(Fit::Blur);
        assert!(blurred.rgba(5, 5)[3] == 1.0 && blurred.rgba(5, 5)[1] < 0.1);
    }

    #[test]
    fn a_size_limit_lowers_the_quality_until_the_file_fits() {
        let mut s = session(640, 360);
        s.execute("filter.noise.addNoise", json!({"amount": 60})).unwrap();
        let dir = folder("limit");
        let only = |extra: Value| {
            let mut p = json!({"dir": dir, "squarePost": false, "portraitPost": false, "verticalStory": false, "quality": 12});
            p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            p
        };
        let free = s.execute(CMD, only(json!({}))).unwrap()["files"][0]["bytes"].as_u64().unwrap();
        let kb = free / 1024 / 2;
        let held = s.execute(CMD, only(json!({"maxKilobytes": kb}))).unwrap()["files"][0]["bytes"].as_u64().unwrap();
        assert!(held <= kb * 1024, "{held} of {free}");
        assert!(s.execute(CMD, only(json!({"maxKilobytes": 1, "format": "png"}))).unwrap_err().to_string().contains("over the limit"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
