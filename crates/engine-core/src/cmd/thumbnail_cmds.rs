//! Image › Thumbnail Maker: a video or post thumbnail made from the open picture. The person or
//! object is cut out, placed beside, behind or over a big title, and outlined. The result is a new
//! document of ordinary layers (masks, type, fills and layer styles), so everything can be edited
//! afterwards; the picture itself is never changed.

use std::sync::{Arc, Mutex};

use photocraft_algo::FilterParams;
use photocraft_algo::matting::region_surface;
use photocraft_algo::resample::{Resample, crop_surface, resize_surface, translate_surface};
use photocraft_algo::selection::Region;
use photocraft_color::{Color, ColorMode, PixelFormat, SampleType};
use photocraft_doc::text::{CharStyle, ParagraphRun, ParagraphStyle, TextRun, TextShape};
use photocraft_doc::vector::{Path, Subpath};
use photocraft_doc::{Document, Effects, Fill, GradientStyle, Layer, LayerContent, LayerMask, TextLayer, VectorMask};
use photocraft_geom::{Affine, Rect, Size};
use photocraft_raster::Surface;
use serde_json::{Value, json};

use super::file_cmds::{check_flattenable, flattened, native_doc};
use super::social_cmds::placed;
use crate::commands::CommandSpec;
use crate::jobs::JobCtx;
use crate::{EngineError, Result, Session};

/// The command.
pub const CMD: &str = "image.thumbnailMaker";

/// The longest side the picture is worked on at: more than any size below shows.
const WORK_SIDE: u32 = 2048;
/// The most lines a title is broken into.
const MAX_LINES: usize = 4;

/// Where the parts go.
#[derive(Clone, Copy, PartialEq)]
enum Layout {
    PersonRight,
    PersonLeft,
    PersonCenter,
    /// The title stands between the background and the person.
    TextBehind,
    /// The picture as it is, darker where the title goes. Nothing is cut out.
    FullPhoto,
}

#[derive(Clone, Copy, PartialEq)]
enum Backdrop {
    Blur,
    Gradient,
    Rays,
    Color,
}

/// The dialog's values.
struct Settings {
    title: String,
    subtitle: String,
    layout: Layout,
    size: (u32, u32),
    backdrop: Backdrop,
    colors: [[f32; 4]; 2],
    face: Face,
    title_color: [f32; 4],
    accent: [f32; 4],
    highlight: bool,
    title_scale: f64,
    title_outline: f64,
    person_scale: f64,
    outline: f64,
    outline_color: [f32; 4],
    glow: f64,
    glow_color: [f32; 4],
    pop: bool,
}

/// The families a font choice looks for, the first one installed being used, and the weight it asks
/// of it; the app's own font comes last.
#[derive(Clone, Copy)]
struct Face {
    families: &'static [&'static str],
    weight: u16,
}

// Windows files Segoe UI Black under Segoe UI, as its heaviest weight.
const HEAVY: Face = Face { families: &["Archivo Black", "Arial Black", "Segoe UI Black", "Segoe UI"], weight: 900 };
const TALL: Face = Face { families: &["Anton", "Bebas Neue", "Impact", "Haettenschweiler"], weight: 400 };
const CLEAN: Face = Face { families: &["Montserrat", "Segoe UI", "Helvetica Neue"], weight: 700 };

/// A size choice as pixels.
fn size_of(name: &str) -> Option<(u32, u32)> {
    Some(match name {
        "video" => (1280, 720),
        "videoLarge" => (1920, 1080),
        "square" => (1080, 1080),
        "portrait" => (1080, 1350),
        "vertical" => (1080, 1920),
        _ => return None,
    })
}

impl Settings {
    fn read(p: &Value) -> Result<Self> {
        let unknown = |key: &str, v: &str| EngineError::BadParams { cmd: CMD.into(), msg: format!("unknown {key} `{v}`") };
        let text = |key: &str| p.get(key).and_then(Value::as_str).unwrap_or("").trim().to_owned();
        let choice = |key: &str, default: &'static str| p.get(key).and_then(Value::as_str).unwrap_or(default).to_owned();
        let number = |key: &str, default: f64, lo: f64, hi: f64| p.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(default).clamp(lo, hi);
        let color = |key: &str, default: [f32; 4]| crate::filters_ext::colour(p, key, default);
        let on = |key: &str, default: bool| p.get(key).and_then(Value::as_bool).unwrap_or(default);
        let layout = match choice("layout", "personRight").as_str() {
            "personRight" => Layout::PersonRight,
            "personLeft" => Layout::PersonLeft,
            "personCenter" => Layout::PersonCenter,
            "textBehind" => Layout::TextBehind,
            "fullPhoto" => Layout::FullPhoto,
            other => return Err(unknown("layout", other)),
        };
        let backdrop = match choice("background", "blur").as_str() {
            "blur" => Backdrop::Blur,
            "gradient" => Backdrop::Gradient,
            "rays" => Backdrop::Rays,
            "color" => Backdrop::Color,
            other => return Err(unknown("background", other)),
        };
        let face = match choice("font", "heavy").as_str() {
            "heavy" => HEAVY,
            "tall" => TALL,
            "clean" => CLEAN,
            other => return Err(unknown("font", other)),
        };
        let size = choice("size", "video");
        let size = size_of(&size).ok_or_else(|| unknown("size", &size))?;
        let case = |text: String| if on("uppercase", true) { text.to_uppercase() } else { text };
        Ok(Settings {
            title: case(text("title")),
            subtitle: case(text("subtitle")),
            layout,
            size,
            backdrop,
            colors: [color("color1", [0.09, 0.13, 0.42, 1.0]), color("color2", [0.55, 0.12, 0.62, 1.0])],
            face,
            title_color: color("titleColor", [1.0; 4]),
            accent: color("accent", [1.0, 0.84, 0.0, 1.0]),
            highlight: on("highlightLastLine", true),
            title_scale: number("titleSize", 100.0, 30.0, 150.0) / 100.0,
            title_outline: number("titleOutline", 50.0, 0.0, 100.0) / 100.0,
            person_scale: number("personSize", 100.0, 40.0, 250.0) / 100.0,
            outline: number("outline", 50.0, 0.0, 100.0) / 100.0,
            outline_color: color("outlineColor", [1.0; 4]),
            glow: number("glow", 40.0, 0.0, 100.0) / 100.0,
            glow_color: color("glowColor", [0.0; 4]),
            pop: on("pop", true),
        })
    }
}

fn solid([r, g, b, _]: [f32; 4]) -> Color {
    Color::rgb(r, g, b)
}

fn hex([r, g, b, _]: [f32; 4]) -> String {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b))
}

/// The person or object found in the picture.
struct Subject {
    /// Coverage over the working picture.
    mask: Surface,
    bounds: Rect,
    /// The largest face on it: left, top, width and height.
    face: Option<[f64; 4]>,
}

/// The last picture's subject, so changing a colour or the title in the dialog doesn't look for it again.
static LAST: Mutex<Option<(blake3::Hash, Arc<Subject>)>> = Mutex::new(None);

/// The largest face in `picture`, preferring one on the subject when `mask` is given.
fn largest_face(picture: &Surface, size: (u32, u32), mask: Option<&Surface>) -> Option<[f64; 4]> {
    let area = Rect::new(0, 0, size.0 as i32, size.1 as i32);
    let mut px = vec![[0.0f32; 4]; area.width() as usize * area.height() as usize];
    picture.read_rgba_into(area, &mut px);
    let faces = photocraft_algo::faces::detect(&px, area.width() as usize, area.height() as usize, 0.6)?;
    let on_subject = |r: &[f32; 4]| mask.is_none_or(|m| m.sample_channel((r[0] + r[2] / 2.0) as i32, (r[1] + r[3] / 2.0) as i32, 0) > 0.5);
    faces.iter().map(|f| f.rect).filter(on_subject).max_by(|a, b| (a[2] * a[3]).total_cmp(&(b[2] * b[3]))).map(|r| r.map(f64::from))
}

/// `mask` with a firm edge and without the specks beside the subject: the outline and glow follow every
/// pixel of the cut-out, so faint ones would each get a blot of their own.
fn firm(mask: &Surface, area: Rect) -> Surface {
    let w = area.width() as usize;
    let mut cover: Vec<u8> = (area.y0..area.y1)
        .flat_map(|y| (area.x0..area.x1).map(move |x| (x, y)))
        .map(|(x, y)| (((mask.sample_channel(x, y, 0) - 0.4) / 0.4).clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect();
    let mut seen = vec![false; cover.len()];
    let mut parts: Vec<Vec<usize>> = Vec::new();
    for start in 0..cover.len() {
        if seen[start] || cover[start] == 0 {
            continue;
        }
        seen[start] = true;
        let mut part = vec![start];
        let mut next = 0;
        while let Some(&i) = part.get(next) {
            next += 1;
            let x = i % w;
            let near = [(x > 0).then(|| i - 1), (x + 1 < w).then_some(i + 1), i.checked_sub(w), Some(i + w)];
            for n in near.into_iter().flatten().filter(|n| *n < cover.len()) {
                if !seen[n] && cover[n] > 0 {
                    seen[n] = true;
                    part.push(n);
                }
            }
        }
        parts.push(part);
    }
    // A second person or a held object stays.
    let largest = parts.iter().map(Vec::len).max().unwrap_or(0);
    for i in parts.iter().filter(|p| p.len() * 20 < largest).flatten() {
        cover[*i] = 0;
    }
    region_surface(&Region { bbox: area, mask: cover })
}

fn find_subject(picture: &Surface, size: (u32, u32), ctx: &JobCtx) -> Result<Arc<Subject>> {
    let area = Rect::new(0, 0, size.0 as i32, size.1 as i32);
    let mut hash = blake3::Hasher::new();
    hash.update(&size.0.to_le_bytes()).update(&[u8::from(crate::cutout_cmds::smart_ready())]).update(&picture.to_interleaved(area));
    let hash = hash.finalize();
    if let Some((_, found)) = LAST.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|(known, _)| *known == hash) {
        return Ok(found.clone());
    }
    let mask = ctx
        .stage(0.05, 0.7, "Finding subject", |ctl| crate::cutout_cmds::subject_mask(picture, area, ctl))?
        .ok_or_else(|| EngineError::Other("no person or object was found in the picture; choose the Full Photo layout".into()))?;
    let mask = firm(&mask, area);
    let bounds = mask.content_bounds().intersect(&area);
    if bounds.is_empty() {
        return Err(EngineError::Other("no person or object was found in the picture; choose the Full Photo layout".into()));
    }
    let face = largest_face(picture, size, Some(&mask));
    let found = Arc::new(Subject { mask, bounds, face });
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((hash, found.clone()));
    Ok(found)
}

/// Where the working picture's origin goes on the canvas, and its scale there.
fn place_subject(found: &Subject, picture: (u32, u32), canvas: (f64, f64), layout: Layout, user: f64) -> (f64, f64, f64) {
    let (w, h) = canvas;
    let tall = h > w;
    let b = found.bounds;
    let (bw, bh) = (f64::from(b.width()), f64::from(b.height()));
    let room =
        if tall { (0.96 * w, 0.64 * h) } else { (if layout == Layout::PersonCenter || layout == Layout::TextBehind { 0.8 * w } else { 0.6 * w }, 0.94 * h) };
    let fit = (room.0 / bw).min(room.1 / bh);
    let center = match layout {
        _ if tall => 0.5,
        Layout::PersonRight => 0.74,
        Layout::PersonLeft => 0.26,
        _ => 0.5,
    } * w;
    // A face is what a small thumbnail is read by: it is enlarged to a fixed share of the canvas,
    // but never so far that little else of the person is left.
    let scale = found.face.map_or(fit, |f| (0.36 * w.min(h) / f[3].max(1.0)).clamp(fit, fit * 3.0)) * user;
    let (left, top) = (f64::from(b.x0) * scale, f64::from(b.y0) * scale);
    let (right, bottom) = (f64::from(b.x1) * scale, f64::from(b.y1) * scale);
    let mut x = center - found.face.map_or((left + right) / 2.0, |f| (f[0] + f[2] / 2.0) * scale);
    let cut_off = b.y1 >= picture.1 as i32 - 3;
    let mut y = match found.face {
        Some(f) => h * if tall { 0.58 } else { 0.42 } - (f[1] + f[3] / 2.0) * scale,
        None if cut_off || tall => h - bottom,
        None => (h - top - bottom) / 2.0,
    };
    // The top of the head stays in the picture, and an edge where the photo ended stays outside it.
    if top + y < 0.02 * h && user <= 1.0 {
        y = 0.02 * h - top;
    }
    if cut_off || found.face.is_some() {
        y = y.max(h - bottom);
    }
    if b.x1 >= picture.0 as i32 - 3 && layout == Layout::PersonRight {
        x = x.max(w - right);
    }
    if b.x0 <= 2 && layout == Layout::PersonLeft {
        x = x.min(-left);
    }
    (x, y, scale)
}

/// The cut-out as a layer: its pixels around the subject, with the cut as an editable mask.
fn subject_layer(found: &Subject, picture: &Surface, size: (u32, u32), at: (f64, f64, f64), canvas: Rect) -> Layer {
    let (x, y, scale) = at;
    let near = found.bounds.inflate(6).intersect(&Rect::new(0, 0, size.0 as i32, size.1 as i32));
    let moved = |s: &Surface| {
        let big = resize_surface(&crop_surface(s, near), scale, scale, Resample::BicubicAutomatic);
        // Keep a margin past the canvas, so the person can be moved a little.
        let margin = canvas.width().max(canvas.height()) as i32 / 4;
        crop_surface(&translate_surface(&big, x.round() as i32, y.round() as i32), canvas.inflate(margin))
    };
    let mut layer = Layer::new("Cutout", LayerContent::Raster(moved(picture)));
    layer.mask = Some(LayerMask { surface: moved(&found.mask), ..LayerMask::hide_all() });
    layer
}

fn effects(list: Vec<(&str, Value)>) -> Effects {
    let mut items: Vec<_> = list.into_iter().filter_map(|(kind, p)| crate::layer_style::effect_from_params(kind, &p)).collect();
    photocraft_doc::sort_effects_canonical(&mut items);
    Effects { enabled: !items.is_empty(), items, ..Default::default() }
}

/// `text` in `face`, as point text at the origin.
fn type_layer(text: &str, face: &Face, color: [f32; 4], size: f64) -> TextLayer {
    let installed = {
        let mut engine = photocraft_text::shared().lock().unwrap_or_else(|e| e.into_inner());
        face.families.iter().find(|f| engine.has_family(f)).copied()
    };
    let mut style = CharStyle { font_family: photocraft_text::fonts::DEFAULT_FAMILY.into(), ..Default::default() };
    crate::type_cmds::apply_char_props(
        &mut style,
        &json!({"font": installed.unwrap_or(photocraft_text::fonts::DEFAULT_FAMILY), "weight": face.weight, "size": size, "leading": size * 0.98, "color": hex(color)}),
    );
    let mut t = TextLayer {
        runs: vec![TextRun { len: text.len(), style }],
        paragraphs: vec![ParagraphRun { len: text.len(), style: ParagraphStyle::default() }],
        text: text.to_owned(),
        shape: TextShape::Point,
        ..Default::default()
    };
    t.sync_summary();
    t
}

/// `text` as a small label of white letters.
pub(crate) fn label_text(text: &str, size: f64) -> TextLayer {
    type_layer(text, &CLEAN, [1.0; 4], size)
}

fn set_align(t: &mut TextLayer, align: &str) {
    for p in &mut t.paragraphs {
        crate::type_cmds::apply_para_props(&mut p.style, &json!({"align": align}));
    }
}

/// `text` over at most `lines` lines of about the same length.
fn broken(text: &str, lines: usize) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let wrap = |width: usize| {
        let mut out: Vec<String> = Vec::new();
        for word in &words {
            match out.last_mut() {
                Some(line) if line.chars().count() + 1 + word.chars().count() <= width => {
                    line.push(' ');
                    line.push_str(word);
                }
                _ => out.push((*word).to_owned()),
            }
        }
        out
    };
    let longest = words.iter().map(|w| w.chars().count()).max().unwrap_or(0);
    let all = text.chars().count();
    (longest..=all.max(longest)).map(wrap).find(|l| l.len() <= lines).unwrap_or_default().join("\n")
}

/// A rectangle in pixels: left, top, width and height.
type Area = [f64; 4];

/// `t` drawn on `doc`, and where its ink is.
fn draw(doc: &Document, t: &mut TextLayer) -> Rect {
    crate::type_cmds::refresh(doc, t);
    t.cache.as_ref().map_or(Rect::new(0, 0, 0, 0), Surface::content_bounds)
}

/// The largest setting of `text` that fits `area`, and its ink's size.
fn fitted(doc: &Document, text: &str, s: &Settings, color: [f32; 4], area: Area, lines: usize) -> Option<(TextLayer, f64)> {
    const TRIAL: f64 = 100.0;
    let cap = 0.4 * doc.size.width.min(doc.size.height) as f64;
    let mut best: Option<(String, f64)> = None;
    let mut last = 0;
    for n in 1..=lines {
        let trial = broken(text, n);
        let count = trial.lines().count();
        if count == last {
            continue;
        }
        last = count;
        let ink = draw(doc, &mut type_layer(&trial, &s.face, color, TRIAL));
        if ink.is_empty() {
            return None;
        }
        let size = TRIAL * (area[2] / f64::from(ink.width())).min(area[3] / f64::from(ink.height()));
        if best.as_ref().is_none_or(|(_, b)| size > *b) {
            best = Some((trial, size.min(cap)));
        }
    }
    best.map(|(text, size)| (type_layer(&text, &s.face, color, size * s.title_scale), size * s.title_scale))
}

/// Moves `t` so its ink's box has its `(ax, ay)` share at `to`, and draws it there.
pub(crate) fn put(doc: &Document, t: &mut TextLayer, (ax, ay): (f64, f64), to: (f64, f64)) -> Rect {
    let ink = draw(doc, t);
    let x = to.0 - (f64::from(ink.x0) + ax * f64::from(ink.width()));
    let y = to.1 - (f64::from(ink.y0) + ay * f64::from(ink.height()));
    t.transform = Affine::translate(x.round(), y.round());
    draw(doc, t)
}

/// Where the title goes, how it is aligned (0 left, 0.5 centred) and how many lines it may take.
fn title_area(layout: Layout, w: f64, h: f64) -> (Area, f64, usize) {
    let part = |x: f64, y: f64, x1: f64, y1: f64| [x * w, y * h, (x1 - x) * w, (y1 - y) * h];
    match layout {
        Layout::FullPhoto | Layout::PersonCenter => (part(0.05, if h > w { 0.72 } else { 0.62 }, 0.95, 0.94), 0.5, 2),
        Layout::TextBehind => (part(0.04, 0.07, 0.96, if h > w { 0.36 } else { 0.62 }), 0.5, if h > w { 3 } else { 2 }),
        _ if h > w => (part(0.06, 0.06, 0.94, 0.36), 0.5, 3),
        Layout::PersonRight => (part(0.045, 0.1, 0.53, 0.9), 0.0, MAX_LINES),
        Layout::PersonLeft => (part(0.47, 0.1, 0.955, 0.9), 0.0, MAX_LINES),
    }
}

/// The title and the badge with the second text, as layers from the bottom up.
fn text_layers(doc: &Document, s: &Settings) -> (Option<Layer>, Vec<Layer>) {
    let (w, h) = (f64::from(doc.size.width), f64::from(doc.size.height));
    let (area, side, lines) = title_area(s.layout, w, h);
    let [x, y, aw, ah] = area;
    let badge_h = if s.subtitle.is_empty() { 0.0 } else { 0.1 * w.min(h) };
    let gap = if badge_h > 0.0 { 0.35 * badge_h } else { 0.0 };
    // The badge is above a title at the bottom and below any other; behind the person it sits at the bottom.
    let low = matches!(s.layout, Layout::FullPhoto | Layout::PersonCenter);
    let apart = s.layout == Layout::TextBehind;
    let shared = if apart { 0.0 } else { badge_h + gap };
    let anchor = x + side * aw;
    let title = (!s.title.is_empty()).then(|| fitted(doc, &s.title, s, s.title_color, [x, y, aw, ah - shared], lines)).flatten();
    let mut block = [y + (ah - shared) / 2.0; 2];
    let title = title.map(|(mut t, size)| {
        if side > 0.0 {
            set_align(&mut t, "center");
        }
        let split = t.text.rfind(['\n', '\r']).map(|at| at + 1).filter(|_| s.highlight);
        if let (Some(split), Some(run)) = (split, t.runs.first().cloned()) {
            let mut last = run.style.clone();
            last.color = solid(s.accent);
            t.runs = vec![TextRun { len: split, style: run.style }, TextRun { len: t.text.len() - split, style: last }];
        }
        let middle = if low { y + ah } else { y + (ah - shared) / 2.0 };
        let ink = put(doc, &mut t, (side, if low { 1.0 } else { 0.5 }), (anchor, middle));
        block = [f64::from(ink.y0), f64::from(ink.y1)];
        let mut layer = Layer::new(s.title.clone(), LayerContent::Text(t));
        let stroke = s.title_outline * 0.16 * size;
        let mut list = vec![(
            "dropShadow",
            json!({"color": "#000000", "opacity": 70, "useGlobalLight": false, "angle": 90, "distance": size * 0.05, "size": size * 0.12}),
        )];
        if stroke >= 0.5 {
            list.push(("stroke", json!({"size": stroke, "position": "outside", "color": "#000000"})));
        }
        layer.effects = effects(list);
        layer
    });
    let mut badge = Vec::new();
    if badge_h > 0.0 {
        let pad = 0.42 * badge_h;
        let most = if apart { 0.9 * w } else { aw } - 2.0 * pad;
        // Dark letters on a light badge, light ones on a dark badge.
        let light = 0.2126 * s.accent[0] + 0.7152 * s.accent[1] + 0.0722 * s.accent[2] > 0.45;
        let ink_color = if light { [0.05, 0.05, 0.05, 1.0] } else { [1.0; 4] };
        let small = Settings { title_scale: 1.0, ..Settings::plain(s) };
        if let Some((mut t, _)) = fitted(doc, &s.subtitle, &small, ink_color, [0.0, 0.0, most, 0.5 * badge_h], 1) {
            let center = match () {
                _ if apart => h * 0.9,
                _ if low => block[0] - gap - badge_h / 2.0,
                _ => block[1] + gap + badge_h / 2.0,
            };
            let anchor = if apart { 0.5 * w } else { anchor };
            let shift = pad * (1.0 - 2.0 * side);
            let ink = put(doc, &mut t, (side, 0.5), (anchor + shift, center));
            let (left, wide) = (f64::from(ink.x0) - pad, f64::from(ink.width()) + 2.0 * pad);
            let mut plate = Layer::new("Badge", LayerContent::Fill(Fill::Solid(solid(s.accent))));
            plate.vector_mask =
                Some(VectorMask::new(photocraft_vector::shapes::rounded_rect(left, center - badge_h / 2.0, wide, badge_h, [badge_h * 0.22; 4])));
            badge.push(plate);
            badge.push(Layer::new(s.subtitle.clone(), LayerContent::Text(t)));
        }
    }
    (title, badge)
}

impl Settings {
    /// The settings the badge's text shares with the title.
    fn plain(s: &Settings) -> Settings {
        Settings { title: String::new(), subtitle: String::new(), ..*s }
    }
}

/// Sun rays from behind the person, as one shape.
fn rays(center: (f64, f64), reach: f64) -> Path {
    const RAYS: usize = 14;
    let step = std::f64::consts::TAU / RAYS as f64;
    let point = |a: f64| (center.0 + reach * a.cos(), center.1 + reach * a.sin());
    Path::new((0..RAYS).map(|i| i as f64 * step).map(|a| Subpath::polygon(&[center, point(a), point(a + step / 2.0)])).collect())
}

fn shade(name: &str, angle: f32, opacity: f32, stops: [(f32, f32); 2]) -> Layer {
    let black = Color::rgb(0.0, 0.0, 0.0);
    let mut fill = Fill::gradient(vec![(0.0, black), (1.0, black)], angle, 100.0, GradientStyle::Linear, false);
    if let Fill::Gradient { opacity_stops, .. } = &mut fill {
        *opacity_stops = stops.to_vec();
    }
    let mut layer = Layer::new(name, LayerContent::Fill(fill));
    layer.opacity = opacity;
    layer
}

/// The layers behind the person, from the bottom up.
fn backdrop(s: &Settings, picture: &Surface, from: (u32, u32), focus: (f64, f64), canvas: Rect) -> Vec<Layer> {
    let (w, h) = (f64::from(s.size.0), f64::from(s.size.1));
    let fill = |name: &str, fill| Layer::new(name, LayerContent::Fill(fill));
    let two = || Fill::gradient(vec![(0.0, solid(s.colors[0])), (1.0, solid(s.colors[1]))], 45.0, 100.0, GradientStyle::Linear, false);
    if s.layout == Layout::FullPhoto {
        let photo = Layer::new("Photo", LayerContent::Raster(placed(picture, from, s.size, true, focus)));
        return vec![photo, shade("Shade", 90.0, 0.85, [(0.0, 1.0), (0.62, 0.0)])];
    }
    match s.backdrop {
        Backdrop::Blur => {
            let cover = placed(picture, from, s.size, true, focus);
            let radius = (w.max(h) / 55.0) as f32;
            let soft = photocraft_algo::apply_in(&cover, &FilterParams::GaussianBlur { radius }, canvas, canvas, None, canvas);
            let mut tint = fill("Tint", two());
            tint.opacity = 0.45;
            vec![Layer::new("Blurred photo", LayerContent::Raster(soft)), tint]
        }
        Backdrop::Gradient => vec![fill("Gradient", two())],
        Backdrop::Color => vec![fill("Color", Fill::Solid(solid(s.colors[0])))],
        Backdrop::Rays => {
            let x = match s.layout {
                _ if h > w => 0.5,
                Layout::PersonRight => 0.74,
                Layout::PersonLeft => 0.26,
                _ => 0.5,
            };
            let mut sun = fill("Rays", Fill::Solid(solid(s.colors[1])));
            sun.vector_mask = Some(VectorMask::new(rays((x * w, 0.55 * h), w + h)));
            vec![fill("Color", Fill::Solid(solid(s.colors[0]))), sun]
        }
    }
}

/// The picture at the size it is worked on: 8-bit RGB with alpha, no side longer than [`WORK_SIDE`].
fn working(source: &Document) -> (Surface, (u32, u32)) {
    let from = (source.size.width, source.size.height);
    let whole = flattened(source, PixelFormat::RGBA8);
    let k = f64::from(WORK_SIDE) / f64::from(from.0.max(from.1));
    if k >= 1.0 {
        return (whole, from);
    }
    let to = ((f64::from(from.0) * k).round().max(1.0) as u32, (f64::from(from.1) * k).round().max(1.0) as u32);
    (placed(&whole, from, to, true, (0.5, 0.5)), to)
}

/// The finished thumbnail as a document of its own.
fn build(source: &Document, s: &Settings, ctx: &JobCtx) -> Result<Document> {
    ctx.progress(0.0, "Reading picture");
    let (picture, from) = working(source);
    ctx.check()?;
    let mut doc = Document::new(format!("{} thumbnail", source.name), Size::new(s.size.0, s.size.1), ColorMode::Rgb, SampleType::U8);
    doc.icc_profile = source.icc_profile.clone();
    doc.resolution_dpi = 72.0;
    let canvas = doc.bounds();
    let subject = if s.layout == Layout::FullPhoto { None } else { Some(find_subject(&picture, from, ctx)?) };
    let face = match &subject {
        Some(found) => found.face,
        None => largest_face(&picture, from, None),
    };
    // When the picture is cut to fit, the face stays in it.
    let focus = face.map_or((0.5, 0.5), |f| ((f[0] + f[2] / 2.0) / f64::from(from.0), (f[1] + f[3] / 2.0) / f64::from(from.1)));
    ctx.check()?;
    ctx.progress(0.75, "Building thumbnail");
    let mut layers = backdrop(s, &picture, from, (focus.0.clamp(0.0, 1.0), focus.1.clamp(0.0, 1.0)), canvas);
    let (mut title, badge) = text_layers(&doc, s);
    if s.layout == Layout::TextBehind {
        layers.extend(title.take());
    }
    if let Some(found) = &subject {
        let at = place_subject(found, from, (f64::from(s.size.0), f64::from(s.size.1)), s.layout, s.person_scale);
        let mut person = subject_layer(found, &picture, from, at, canvas);
        // Sizes are given for a 1280 × 720 canvas.
        let unit = (f64::from(s.size.0) * f64::from(s.size.1)).sqrt() / 960.0;
        let mut list = Vec::new();
        if s.outline > 0.0 {
            list.push(("stroke", json!({"size": (s.outline * 20.0 * unit).max(1.0), "position": "outside", "color": hex(s.outline_color)})));
        }
        if s.glow > 0.0 {
            list.push(("outerGlow", json!({"blend": "Normal", "opacity": 85, "color": hex(s.glow_color), "spread": 12, "size": s.glow * 100.0 * unit})));
        }
        person.effects = effects(list);
        layers.push(person);
    }
    if s.pop {
        layers.push(crate::looks_cmds::look_group("thumbnailPop", 70.0)?);
    }
    layers.extend(title);
    layers.extend(badge);
    doc.layers = layers.into();
    ctx.check()?;
    Ok(doc)
}

fn enabled(s: &Session) -> std::result::Result<(), String> {
    native_doc(s)?;
    match s.active() {
        Some(d) if d.doc.mode != ColorMode::Rgb => Err("Thumbnail Maker needs an RGB document".into()),
        _ => Ok(()),
    }
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    enabled(s).map_err(EngineError::Other)?;
    let settings = Settings::read(p)?;
    let source = s.active().ok_or(EngineError::NoDocument)?.doc.clone();
    check_flattenable(&source, CMD)?;
    crate::jobs::run(
        s,
        "Thumbnail Maker",
        false,
        move |ctx| build(&source, &settings, ctx),
        |s, doc| {
            let (width, height) = (doc.size.width, doc.size.height);
            let top = doc.layers.last().map(|l| l.id);
            let layers: Vec<String> = doc.layers.iter().map(|l| l.name.clone()).collect();
            let index = s.add_document(doc, None);
            if let Some(id) = top {
                s.select_layer(id)?;
            }
            Ok(json!({"document": index, "width": width, "height": height, "layers": layers}))
        },
    )
}

/// The command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: CMD,
        label: "Thumbnail Maker…",
        menu: &["Image"],
        shortcut: None,
        params: r##"{"title":text,"subtitle":text,"layout":"personRight|personLeft|personCenter|textBehind|fullPhoto","size":"video|videoLarge|square|portrait|vertical","background":"blur|gradient|rays|color","color1":color=#17216b,"color2":color=#8c1f9e,"font":"heavy|tall|clean","uppercase":bool=true,"titleSize":30..150=100,"titleColor":color=#ffffff,"highlightLastLine":bool=true,"accent":color=#ffd600,"titleOutline":0..100=50,"personSize":40..250=100,"outline":0..100=50,"outlineColor":color=#ffffff,"glow":0..100=40,"glowColor":color=#000000,"pop":bool=true}"##,
        enabled,
        run,
        journal: true,
    }]
}

#[cfg(test)]
#[path = "thumbnail_cmds_tests.rs"]
mod tests;
