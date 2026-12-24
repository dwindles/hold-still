//! File › Export › Before and After: the picture as it was beside the picture as it is, parted by a
//! line, as a picture or as a short looping clip in which the line sweeps across. The document is
//! never changed.
//!
//! "Before" is the History Brush's source: the document as it was opened, or the state or snapshot
//! marked in the History panel's source column.

use std::sync::Arc;

use photocraft_algo::quantize::{self, Dither, Forced, PaletteKind};
use photocraft_color::{ColorMode, PixelFormat, SampleType};
use photocraft_doc::{Document, Fill, Layer, LayerContent, VectorMask};
use photocraft_geom::{Rect, Size};
use photocraft_raster::Surface;
use serde_json::{Value, json};

use super::file_cmds::{check_flattenable, flattened, native_doc, str_param};
use super::social_cmds::placed;
use super::thumbnail_cmds;
use crate::commands::CommandSpec;
use crate::file_cmds::{SaveOpts, encode, join, sanitize, stem, write_file};
use crate::history_source_cmds::{source, source_of};
use crate::jobs::JobCtx;
use crate::{DocState, EngineError, Result, Session};

/// The command.
pub const CMD: &str = "file.export.beforeAfter";

/// The longest side of a clip when none is chosen.
const CLIP_SIDE: u32 = 1920;
/// The longest side of an animated GIF when none is chosen: a larger one is too heavy to post.
const GIF_SIDE: u32 = 720;
/// The most pixels a clip's frame may have, whatever side is chosen.
const CLIP_PIXELS: u64 = 3840 * 2160;
/// The least side H.264 is asked for.
const LEAST_SIDE: u32 = 16;
/// Frames a second of a clip and of a GIF.
const CLIP_FPS: u32 = 30;
const GIF_FPS: u32 = 20;
/// The time units a clip's frame lasts.
const CLIP_TICKS: u32 = 512;
/// How far from the middle the line sweeps, as a share of the picture.
const SWEEP: f64 = 0.46;

/// What to compare the document with: `None` once the History panel's source is gone.
pub fn before(st: &DocState) -> Option<Arc<Document>> {
    source(st).and_then(|from| source_of(st, from))
}

/// The part of a `before` picture that shows on a canvas of size `now`, as shares of its sides
/// (left, top, right, bottom): it covers the canvas around its middle, so a picture that was only
/// resized since lies exactly over itself.
pub fn shown_part(before: (u32, u32), now: (u32, u32)) -> [f64; 4] {
    let (w, h) = (f64::from(before.0.max(1)), f64::from(before.1.max(1)));
    let (nw, nh) = (f64::from(now.0.max(1)), f64::from(now.1.max(1)));
    let scale = (nw / w).max(nh / h);
    let (x, y) = ((nw / (scale * w)).min(1.0), (nh / (scale * h)).min(1.0));
    [(1.0 - x) / 2.0, (1.0 - y) / 2.0, (1.0 + x) / 2.0, (1.0 + y) / 2.0]
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Jpeg,
    Png,
    Mp4,
    Gif,
}

impl Kind {
    fn extension(self) -> &'static str {
        match self {
            Kind::Jpeg => "jpg",
            Kind::Png => "png",
            Kind::Mp4 => "mp4",
            Kind::Gif => "gif",
        }
    }
}

struct Settings {
    kind: Kind,
    /// The line's place in a picture, as a share of the side it crosses.
    at: f64,
    /// The line runs from left to right, with the old picture above it.
    level: bool,
    labels: bool,
    side: u32,
    seconds: f64,
}

impl Settings {
    fn read(p: &Value) -> Result<Self> {
        let bad = |msg: String| EngineError::BadParams { cmd: CMD.into(), msg };
        let text = |k: &str, d: &'static str| p.get(k).and_then(Value::as_str).unwrap_or(d).to_owned();
        let number = |k: &str, d: f64, lo: f64, hi: f64| p.get(k).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(d).clamp(lo, hi);
        Ok(Self {
            kind: match text("save", "jpeg").as_str() {
                "jpeg" => Kind::Jpeg,
                "png" => Kind::Png,
                "mp4" => Kind::Mp4,
                "gif" => Kind::Gif,
                other => return Err(bad(format!("unknown kind of file `{other}`"))),
            },
            at: number("position", 50.0, 0.0, 100.0) / 100.0,
            level: match text("line", "vertical").as_str() {
                "vertical" => false,
                "horizontal" => true,
                other => return Err(bad(format!("unknown line `{other}`"))),
            },
            labels: p.get("labels").and_then(Value::as_bool).unwrap_or(true),
            side: number("longestSide", 0.0, 0.0, 8192.0) as u32,
            seconds: number("seconds", 4.0, 2.0, 15.0),
        })
    }

    /// The size a picture of `from` is written at.
    fn size(&self, from: (u32, u32)) -> (u32, u32) {
        let clip = matches!(self.kind, Kind::Mp4 | Kind::Gif);
        let longest = match (self.side, self.kind) {
            (0, Kind::Mp4) => CLIP_SIDE,
            (0, Kind::Gif) => GIF_SIDE,
            (0, _) => u32::MAX,
            (side, _) => side,
        };
        // Never enlarged.
        let mut scale = (f64::from(longest) / f64::from(from.0.max(from.1).max(1))).min(1.0);
        if clip {
            let pixels = f64::from(from.0) * f64::from(from.1) * scale * scale;
            scale *= (CLIP_PIXELS as f64 / pixels.max(1.0)).sqrt().min(1.0);
        }
        let side = |v: u32| {
            let v = ((f64::from(v) * scale).round() as u32).max(1);
            // H.264's colour is stored at half size, so its sides are even.
            if self.kind == Kind::Mp4 { (v & !1).max(LEAST_SIDE) } else { v }
        };
        (side(from.0), side(from.1))
    }
}

/// `doc` as one sRGB picture of 8 bits a channel at size `to`.
fn picture(doc: &Document, to: (u32, u32)) -> Result<Surface> {
    let from = (doc.size.width, doc.size.height);
    let flat = flattened(doc, PixelFormat::new(doc.mode, doc.depth, true));
    let small = if from == to { flat } else { placed(&flat, from, to, true, (0.5, 0.5)) };
    if doc.mode == ColorMode::Rgb && doc.icc_profile.is_none() {
        return Ok(small.convert(PixelFormat::RGBA8));
    }
    let mut one = Document::new(doc.name.clone(), Size::new(to.0, to.1), doc.mode, doc.depth);
    one.icc_profile = doc.icc_profile.clone();
    one.layers.push(Layer::new("Picture", LayerContent::Raster(small)));
    let srgb = crate::color_cmds::resolve_profile("srgb", None, Some(ColorMode::Rgb))?;
    crate::color_cmds::convert_document(&mut one, &srgb, craft_cms::Intent::RelativeColorimetric, true)?;
    Ok(flattened(&one, PixelFormat::RGBA8))
}

/// `picture` on white, with `label` on a dark plate in its corner: at the start of the line's side
/// or, for the new picture, at its end.
fn finished(picture: Surface, size: (u32, u32), label: Option<(&str, bool)>, level: bool) -> Vec<[u8; 3]> {
    let mut doc = Document::new("Before and After", Size::new(size.0, size.1), ColorMode::Rgb, SampleType::U8);
    doc.resolution_dpi = 72.0;
    doc.layers.push(Layer::new("White", LayerContent::Fill(Fill::Solid(photocraft_color::Color::rgb(1.0, 1.0, 1.0)))));
    doc.layers.push(Layer::new("Picture", LayerContent::Raster(picture)));
    if let Some((text, end)) = label {
        let (w, h) = (f64::from(size.0), f64::from(size.1));
        let short = w.min(h);
        let (tall, gap) = (short * 0.07, short * 0.035);
        let corner = |of: f64, end: bool| if end { of - gap } else { gap };
        // Beside an upright line the labels stand at the bottom, one on each side of it; a level line
        // has one above it and one below it.
        let (x, y, right, bottom) = if level { (gap, corner(h, end), false, end) } else { (corner(w, end), h - gap, end, true) };
        let mut t = thumbnail_cmds::label_text(text, tall * 0.52);
        let pad = tall * 0.45;
        let anchor = (if right { x - pad } else { x + pad }, if bottom { y - tall / 2.0 } else { y + tall / 2.0 });
        let ink = thumbnail_cmds::put(&doc, &mut t, (if right { 1.0 } else { 0.0 }, 0.5), anchor);
        if !ink.is_empty() {
            let plate = photocraft_vector::shapes::rounded_rect(
                f64::from(ink.x0) - pad,
                anchor.1 - tall / 2.0,
                f64::from(ink.width()) + 2.0 * pad,
                tall,
                [tall * 0.25; 4],
            );
            let mut back = Layer::new("Plate", LayerContent::Fill(Fill::Solid(photocraft_color::Color::rgb(0.05, 0.05, 0.06))));
            back.vector_mask = Some(VectorMask::new(plate));
            back.opacity = 0.72;
            doc.layers.push(back);
            doc.layers.push(Layer::new(text, LayerContent::Text(t)));
        }
    }
    let surface = flattened(&doc, PixelFormat::RGBA8);
    let bounds = Rect::new(0, 0, size.0 as i32, size.1 as i32);
    let mut px = vec![[0.0f32; 4]; size.0 as usize * size.1 as usize];
    surface.read_rgba_into(bounds, &mut px);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    px.iter().map(|c| [byte(c[0]), byte(c[1]), byte(c[2])]).collect()
}

/// The line and its handle for a picture of a size.
#[derive(Clone, Copy)]
struct Line {
    /// Half the line's width.
    half: f64,
    /// The handle's radius.
    knob: f64,
    /// The middle of the side the handle stands on.
    middle: f64,
}

impl Line {
    fn new((w, h): (u32, u32), level: bool) -> Self {
        let short = f64::from(w.min(h));
        Self { half: (short / 400.0).max(1.0), knob: (short / 28.0).max(5.0), middle: f64::from(if level { w } else { h }) / 2.0 }
    }

    /// How far from its middle anything of it is drawn.
    fn reach(self) -> f64 {
        self.knob + 2.0
    }

    /// The gray and the opacity drawn `along` the line and `off` its middle: a white line with a dark
    /// rim, and a white round handle with an arrow head to each side.
    fn ink(self, along: f64, off: f64) -> Option<(u8, f64)> {
        let up = along - self.middle;
        let far = up.hypot(off);
        let inside = (self.knob - far + 0.5).clamp(0.0, 1.0);
        if inside > 0.0 {
            // Each arrow head points away from the middle.
            let tip = 0.62 * self.knob - off.abs();
            let arrow = tip > 0.0 && tip < 0.36 * self.knob && (up.abs() - tip).abs() < 0.13 * self.knob;
            return Some((if arrow { 40 } else { 255 }, inside));
        }
        if off.abs() <= self.half {
            return Some((255, 1.0));
        }
        let shade = 1.0 - (off.abs() - self.half).min(far - self.knob) / 2.0;
        (shade > 0.0).then_some((0, 0.35 * shade.clamp(0.0, 1.0)))
    }
}

/// The two finished pictures and the line between them.
struct Pair {
    size: (u32, u32),
    level: bool,
    before: Vec<[u8; 3]>,
    after: Vec<[u8; 3]>,
    line: Line,
}

impl Pair {
    fn new(before: &Document, now: &Document, settings: &Settings, ctx: &JobCtx) -> Result<Self> {
        let size = settings.size((now.size.width, now.size.height));
        ctx.progress(0.0, "Reading picture");
        let (old, new) = (picture(before, size)?, picture(now, size)?);
        ctx.check()?;
        let label = |text: &'static str, end: bool| settings.labels.then_some((text, end));
        let before = finished(old, size, label("Before", false), settings.level);
        let after = finished(new, size, label("After", true), settings.level);
        ctx.check()?;
        Ok(Self { size, level: settings.level, before, after, line: Line::new(size, settings.level) })
    }

    /// The length of the side the line moves along.
    fn length(&self) -> f64 {
        f64::from(if self.level { self.size.1 } else { self.size.0 })
    }

    /// The pixels the line at `at` (in pixels) can touch, along the side it moves on.
    fn band(&self, at: f64) -> (usize, usize) {
        let end = self.length();
        ((at - self.line.reach()).floor().clamp(0.0, end) as usize, (at + self.line.reach()).ceil().clamp(0.0, end) as usize)
    }

    /// What is drawn of the line at `at` over the pixel `(x, y)`.
    fn ink(&self, at: f64, x: usize, y: usize) -> Option<(u8, f64)> {
        let (along, across) = if self.level { (x, y) } else { (y, x) };
        self.line.ink(along as f64 + 0.5, across as f64 + 0.5 - at)
    }

    /// Whether the pixel `(x, y)` is on the old picture's side of the line at `at`.
    fn is_before(&self, at: f64, x: usize, y: usize) -> bool {
        (if self.level { y } else { x }) as f64 + 0.5 < at
    }

    /// The whole picture with the line at `at`, in pixels.
    fn still(&self, at: f64) -> Vec<[u8; 3]> {
        let w = self.size.0 as usize;
        let mix = |c: u8, gray: u8, a: f64| (f64::from(c) * (1.0 - a) + f64::from(gray) * a).round() as u8;
        let pick = |i: usize| {
            let (x, y) = (i % w, i / w);
            let c = if self.is_before(at, x, y) { self.before[i] } else { self.after[i] };
            self.ink(at, x, y).map_or(c, |(gray, a)| c.map(|v| mix(v, gray, a)))
        };
        (0..self.before.len()).map(pick).collect()
    }
}

/// The line's place in frame `i` of `frames`, in pixels of `length`: from the middle to the end, back
/// past the middle to the start and to the middle again, so the clip loops without a jump and rests at
/// both ends.
fn sweep(i: usize, frames: usize, length: f64) -> f64 {
    let turn = i as f64 / frames.max(1) as f64 * std::f64::consts::TAU;
    ((0.5 + SWEEP * turn.sin()) * length).round()
}

/// The looping GIF. Every pixel is matched to one shared palette once; after the first frame only the
/// strip the line crossed is written, which keeps the file small.
fn gif(pair: &Pair, seconds: f64, ctx: &JobCtx) -> Result<Vec<u8>> {
    let fail = |e: &dyn std::fmt::Display| EngineError::Other(format!("the GIF could not be made: {e}"));
    let (w, h) = (pair.size.0 as usize, pair.size.1 as usize);
    let (Ok(gw), Ok(gh)) = (u16::try_from(w), u16::try_from(h)) else { return Err(fail(&"it is too large")) };
    let float =
        |px: &[[u8; 3]]| -> Vec<[f32; 4]> { px.iter().map(|c| [f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, 1.0]).collect() };
    let (mut old, mut new) = (float(&pair.before), float(&pair.after));
    let both: Vec<[f32; 4]> = old.iter().chain(&new).copied().collect();
    // The last entries are the line's own grays.
    const GRAYS: [u8; 3] = [255, 40, 0];
    let mut palette = quantize::build_palette(&both, PaletteKind::Adaptive, 256 - GRAYS.len(), Forced::None).map_err(EngineError::Other)?;
    drop(both);
    ctx.progress(0.2, "Matching colors");
    let old = quantize::quantize(&mut old, w, &palette, Dither::Diffusion, 0.75, None);
    ctx.check()?;
    let new = quantize::quantize(&mut new, w, &palette, Dither::Diffusion, 0.75, None);
    ctx.check()?;
    let first_gray = palette.len();
    palette.extend(GRAYS.map(|v| [v; 3]));
    let at_pixel = |at: f64, x: usize, y: usize| match pair.ink(at, x, y) {
        // The line's soft rim is left out: it needs colours the palette may not have.
        Some((gray, a)) if a >= 0.5 => (first_gray + GRAYS.iter().position(|g| *g == gray).unwrap_or(0)) as u8,
        _ if pair.is_before(at, x, y) => old[y * w + x],
        _ => new[y * w + x],
    };
    let colors: Vec<u8> = palette.iter().flatten().copied().collect();
    let mut out = Vec::new();
    let mut encoder = gif::Encoder::new(&mut out, gw, gh, &colors).map_err(|e| fail(&e))?;
    encoder.set_repeat(gif::Repeat::Infinite).map_err(|e| fail(&e))?;
    let frames = (seconds * f64::from(GIF_FPS)).round() as usize;
    let mut last: Option<f64> = None;
    for i in 0..frames {
        let at = sweep(i, frames, pair.length());
        // From the first pixel either line touches to the last.
        let (from, to) = last.map_or((0, pair.length() as usize), |last| {
            let (a, b) = (pair.band(last), pair.band(at));
            (a.0.min(b.0), a.1.max(b.1))
        });
        last = Some(at);
        let (x, y) = if pair.level { ((0, w), (from, to)) } else { ((from, to), (0, h)) };
        let buffer: Vec<u8> = (y.0..y.1).flat_map(|row| (x.0..x.1).map(move |column| (column, row))).map(|(x, y)| at_pixel(at, x, y)).collect();
        let frame = gif::Frame {
            delay: (100 / GIF_FPS) as u16,
            dispose: gif::DisposalMethod::Keep,
            left: x.0 as u16,
            top: y.0 as u16,
            width: (x.1 - x.0) as u16,
            height: (y.1 - y.0) as u16,
            buffer: buffer.into(),
            ..gif::Frame::default()
        };
        encoder.write_frame(&frame).map_err(|e| fail(&e))?;
        ctx.check()?;
        ctx.progress(0.4 + 0.6 * (i + 1) as f32 / frames as f32, "Making clip");
    }
    drop(encoder);
    Ok(out)
}

/// A picture as H.264 stores it: BT.709 in the limited range, colour at half size.
struct Planes {
    y: Vec<u8>,
    u: Vec<u8>,
    v: Vec<u8>,
}

/// The stored brightness of `gray`.
fn luma(gray: f64) -> f64 {
    16.0 + 219.0 * gray / 255.0
}

impl Planes {
    fn new(px: &[[u8; 3]], w: usize) -> Self {
        let y_of = |c: &[u8; 3]| 0.2126 * f64::from(c[0]) + 0.7152 * f64::from(c[1]) + 0.0722 * f64::from(c[2]);
        let y = px.iter().map(|c| luma(y_of(c)).round() as u8).collect();
        let h = px.len() / w.max(1);
        let (mut u, mut v) = (Vec::with_capacity(px.len() / 4), Vec::with_capacity(px.len() / 4));
        for row in 0..h / 2 {
            for column in 0..w / 2 {
                let at = row * 2 * w + column * 2;
                let mut mean = [0.0f64; 3];
                for i in [at, at + 1, at + w, at + w + 1] {
                    for (sum, c) in mean.iter_mut().zip(px[i]) {
                        *sum += f64::from(c) / 4.0;
                    }
                }
                let bright = 0.2126 * mean[0] + 0.7152 * mean[1] + 0.0722 * mean[2];
                u.push((128.0 + 224.0 * (mean[2] - bright) / (1.8556 * 255.0)).round().clamp(16.0, 240.0) as u8);
                v.push((128.0 + 224.0 * (mean[0] - bright) / (1.5748 * 255.0)).round().clamp(16.0, 240.0) as u8);
            }
        }
        Self { y, u, v }
    }
}

/// Copies the old picture's side of a plane of width `w` over `out`, which holds the new one: the first
/// `at` rows, or the first `at` pixels of each row.
fn part(out: &mut [u8], old: &[u8], w: usize, at: usize, level: bool) {
    if level {
        let end = (at * w).min(out.len());
        out[..end].copy_from_slice(&old[..end]);
        return;
    }
    let at = at.min(w);
    for (row, from) in out.chunks_mut(w).zip(old.chunks(w)) {
        row[..at].copy_from_slice(&from[..at]);
    }
}

/// The looping MP4 clip (H.264, 4:2:0).
fn mp4(pair: &Pair, seconds: f64, ctx: &JobCtx) -> Result<Vec<u8>> {
    use craft_media::isobmff::{AvcConfig, Brand, Mp4Writer, SampleEntry, TrackConfig, WriteSample, WriterOptions};
    use craft_video::h264::{Encoder, EncoderConfig, PacketFormat, RateControl, YuvFrame};
    let fail = |e: &dyn std::fmt::Display| EngineError::Other(format!("the clip could not be made: {e}"));
    let (w, h) = (pair.size.0 as usize, pair.size.1 as usize);
    let mut cfg = EncoderConfig::new(pair.size.0, pair.size.1, CLIP_FPS, 1);
    cfg.rate = RateControl::Crf(19.0);
    cfg.format = PacketFormat::LengthPrefixed;
    // Without them every frame is written in the order it is shown.
    cfg.bframes = 0;
    cfg.keyint = CLIP_FPS;
    cfg.writer = crate::brand::NAME.into();
    let mut encoder = Encoder::new(cfg).map_err(|e| fail(&e))?;
    let avc = AvcConfig::parse(&encoder.avcc()).map_err(|e| fail(&e))?;
    let (Ok(vw), Ok(vh)) = (u16::try_from(w), u16::try_from(h)) else { return Err(fail(&"it is too large")) };
    let mut writer = Mp4Writer::new(std::io::Cursor::new(Vec::new()), WriterOptions::new(Brand::Mp4)).map_err(|e| fail(&e))?;
    let track = writer.add_track(TrackConfig::new(SampleEntry::avc(avc, vw, vh), CLIP_FPS * CLIP_TICKS)).map_err(|e| fail(&e))?;
    let (old, new) = (Planes::new(&pair.before, w), Planes::new(&pair.after, w));
    ctx.check()?;
    let frames = (seconds * f64::from(CLIP_FPS)).round() as usize;
    let mut packets = Vec::new();
    for i in 0..=frames {
        if i < frames {
            let at = sweep(i, frames, pair.length());
            let (mut y, mut u, mut v) = (new.y.clone(), new.u.clone(), new.v.clone());
            part(&mut y, &old.y, w, at as usize, pair.level);
            part(&mut u, &old.u, w / 2, at as usize / 2, pair.level);
            part(&mut v, &old.v, w / 2, at as usize / 2, pair.level);
            let (from, to) = pair.band(at);
            let (xs, ys) = if pair.level { (0..w, from..to) } else { (from..to, 0..h) };
            for row in ys {
                for column in xs.clone() {
                    let Some((gray, a)) = pair.ink(at, column, row) else { continue };
                    let place = row * w + column;
                    y[place] = (f64::from(y[place]) * (1.0 - a) + luma(f64::from(gray)) * a).round() as u8;
                    let half = (row / 2) * (w / 2) + column / 2;
                    for plane in [&mut u, &mut v] {
                        // Four pixels share a colour, so each takes a quarter of it away.
                        plane[half] = (f64::from(plane[half]) + (128.0 - f64::from(plane[half])) * a * 0.5).round() as u8;
                    }
                }
            }
            packets.extend(encoder.encode(&YuvFrame { y: &y, u: &u, v: &v, y_stride: w, uv_stride: w / 2 }, i as i64).map_err(|e| fail(&e))?);
            ctx.check()?;
            ctx.progress(0.1 + 0.9 * (i + 1) as f32 / frames as f32, "Making clip");
        } else {
            packets.extend(encoder.flush());
        }
        for packet in packets.drain(..) {
            let sample = WriteSample { data: &packet.data, duration: CLIP_TICKS, composition_offset: 0, is_sync: packet.keyframe };
            writer.write_sample(track, sample).map_err(|e| fail(&e))?;
        }
    }
    Ok(writer.finish_faststart().map_err(|e| fail(&e))?.into_inner())
}

/// A picture of `pair` with the line at `at`, encoded as `name` asks.
fn still(pair: &Pair, at: f64, name: &str, save: SaveOpts) -> Result<Vec<u8>> {
    let px = pair.still((at * pair.length()).round());
    let bounds = Rect::new(0, 0, pair.size.0 as i32, pair.size.1 as i32);
    let mut surface = Surface::new(PixelFormat::RGBA8);
    let rgba: Vec<u8> = px.iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect();
    surface.write_interleaved(bounds, &rgba);
    let mut doc = Document::new("Before and After", Size::new(pair.size.0, pair.size.1), ColorMode::Rgb, SampleType::U8);
    doc.layers.push(Layer::new("Picture", LayerContent::Raster(surface)));
    Ok(encode(&doc, name, save)?.0)
}

/// `name.extension` in `dir`, numbered when a file of that name is there.
fn free_path(dir: &str, name: &str, extension: &str) -> String {
    let path = |n: usize| join(dir, &if n < 2 { format!("{name}.{extension}") } else { format!("{name}-{n}.{extension}") });
    (1..10_000).map(path).find(|p| !std::path::Path::new(p).exists()).unwrap_or_else(|| path(1))
}

fn export(s: &mut Session, p: &Value) -> Result<Value> {
    enabled(s).map_err(EngineError::Other)?;
    let settings = Settings::read(p)?;
    let dir = str_param(p, "dir", CMD).ok().filter(|dir| !dir.is_empty()).ok_or_else(|| EngineError::Other("Please specify destination.".into()))?.to_string();
    #[cfg(not(target_arch = "wasm32"))]
    if !std::path::Path::new(&dir).is_dir() {
        return Err(EngineError::Other(format!("Destination does not exist: {dir}")));
    }
    let st = s.active().ok_or(EngineError::NoDocument)?;
    let now = st.doc.clone();
    let old = before(st).ok_or_else(|| EngineError::Other("Choose what to compare with: click the box beside a step in the History panel.".into()))?;
    if Arc::ptr_eq(&old, &now) {
        return Err(EngineError::Other("Nothing has been changed yet, so before and after are the same.".into()));
    }
    for doc in [&old, &now] {
        check_flattenable(doc, CMD)?;
        if doc.depth == SampleType::F32 {
            return Err(EngineError::Other("Before and After needs a document of 8 or 16 bits per channel".into()));
        }
    }
    let name =
        p.get("name").and_then(Value::as_str).filter(|v| !v.trim().is_empty()).map_or_else(|| format!("{} before and after", stem(&now.name)), str::to_owned);
    let path = free_path(&dir, &sanitize(&name), settings.kind.extension());
    let save = SaveOpts::from_params(s, p, CMD)?;
    let save = if settings.kind == Kind::Jpeg { save.or_quality(11.0) } else { save };
    let file = path.clone();
    crate::jobs::run(
        s,
        "Before and After",
        false,
        move |ctx| {
            let pair = Pair::new(&old, &now, &settings, ctx)?;
            let bytes = match settings.kind {
                Kind::Jpeg | Kind::Png => still(&pair, settings.at, &file, save)?,
                Kind::Mp4 => mp4(&pair, settings.seconds, ctx)?,
                Kind::Gif => gif(&pair, settings.seconds, ctx)?,
            };
            Ok((bytes, pair.size))
        },
        move |_, (bytes, (width, height))| {
            write_file(&path, &bytes)?;
            Ok(json!({"path": path, "width": width, "height": height, "bytes": bytes.len()}))
        },
    )
}

fn enabled(s: &Session) -> std::result::Result<(), String> {
    native_doc(s)
}

/// The command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: CMD,
        label: "Before and After…",
        menu: &["File", "Export"],
        shortcut: None,
        params: r##"{"dir":text,"name":text,"save":"jpeg|png|mp4|gif","position":0..100=50,"line":"vertical|horizontal","labels":bool=true,"seconds":2..15=4,"longestSide":0..8192=0}"##,
        enabled,
        run: export,
        journal: false,
    }]
}

#[cfg(test)]
#[path = "before_after_cmds_tests.rs"]
mod tests;
