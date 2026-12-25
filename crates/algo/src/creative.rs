//! The creative effects pack and the game-asset texture filters: effects the upstream editor
//! does not have.
//!
//! They share one [`crate::FilterParams`] variant, so adding an effect touches this file and the
//! command table only. Every effect works on straight sRGB values whatever the document's colour
//! model, is deterministic (seeded), and gives the same pixels whatever the tiling: patterns are
//! anchored to the reference bounds, never to the tile.
//!
//! [`hex_mirror`] and [`light_burst`] are adapted from EffectCraft
//! (<https://github.com/storytold/effectcraft>, `crates/effects/src/stylize3.rs` and
//! `generate2.rs`), Copyright (c) 2026 ArtCraft Team and the EffectCraft contributors, MIT OR
//! Apache-2.0. The rest is new.

use photocraft_geom::Rect;
use serde::{Deserialize, Serialize};

use crate::fxutil::{MAXC, gauss_blur_n, rgba, set_rgba, smoothstep, xy};
use crate::image::{Edge, Image};
use crate::noise::hash01;
use crate::{Ctx, Halo};

/// Most samples one ray of [`light_burst`] takes.
const RAY_STEPS: usize = 48;

/// The threshold pattern of [`Creative::RetroDither`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DitherPattern {
    Bayer2,
    Bayer4,
    Bayer8,
    Noise,
    None,
}

/// The colours of [`Creative::RetroDither`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RetroPalette {
    /// Black and white.
    Mono,
    /// Four greens of an early handheld screen.
    Handheld,
    /// Black, cyan, magenta and white.
    EarlyPc,
    /// Sixteen muted colours of an early home computer.
    HomeComputer,
    /// Black, purple, pink, orange and cyan.
    Neon,
    /// Four browns.
    Sepia,
    /// No fixed palette: `levels` steps per channel.
    Levels,
}

impl RetroPalette {
    fn colours(self) -> &'static [[u8; 3]] {
        match self {
            Self::Mono => &[[0, 0, 0], [255, 255, 255]],
            Self::Handheld => &[[15, 56, 15], [48, 98, 48], [139, 172, 15], [155, 188, 15]],
            Self::EarlyPc => &[[0, 0, 0], [85, 255, 255], [255, 85, 255], [255, 255, 255]],
            Self::HomeComputer => &[
                [0, 0, 0],
                [255, 255, 255],
                [136, 57, 50],
                [103, 182, 189],
                [139, 63, 150],
                [85, 160, 73],
                [64, 49, 141],
                [191, 206, 114],
                [139, 84, 41],
                [87, 66, 0],
                [184, 105, 98],
                [80, 80, 80],
                [120, 120, 120],
                [148, 224, 137],
                [120, 105, 196],
                [159, 159, 159],
            ],
            Self::Neon => &[[13, 2, 33], [84, 19, 136], [217, 3, 104], [255, 105, 180], [241, 143, 1], [46, 196, 255], [244, 244, 255]],
            Self::Sepia => &[[33, 20, 12], [102, 64, 36], [184, 134, 84], [244, 222, 184]],
            Self::Levels => &[],
        }
    }
}

/// An effect and its settings, in dialog units (pixels, percent, degrees).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "effect", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Creative {
    /// Bands of rows shifted sideways, the red and blue channels pulled apart, and scan lines.
    Glitch { shift: f32, band: f32, density: f32, split: f32, scanlines: f32, seed: u32 },
    /// Runs of pixels within a brightness range sorted by brightness.
    PixelSort { low: f32, high: f32, vertical: bool, reverse: bool },
    /// Large pixels in a small palette, with ordered or noise dithering.
    RetroDither { palette: RetroPalette, pattern: DitherPattern, pixel: f32, spread: f32, levels: f32 },
    /// Faded blacks, warmth, red glow around highlights, grain and a vignette.
    Film { fade: f32, warmth: f32, contrast: f32, halation: f32, radius: f32, grain: f32, vignette: f32, seed: u32 },
    /// Brightness mapped onto shadow, midtone and highlight colours.
    TriTone { shadows: [f32; 4], midtones: [f32; 4], highlights: [f32; 4], contrast: f32, amount: f32 },
    /// Bright areas blurred and added back as light.
    Bloom { radius: f32, threshold: f32, intensity: f32, tint: [f32; 4] },
    /// The red and blue channels scaled apart from the centre, growing toward the corners.
    ColorFringe { amount: f32 },
    /// A curved picture-tube screen: scan lines, a phosphor mask and dark corners.
    TubeScreen { spacing: f32, lines: f32, mask: f32, curvature: f32, vignette: f32 },
    /// Mirrored wedges around a centre.
    Kaleidoscope { segments: f32, angle: f32, center_x: f32, center_y: f32, zoom: f32 },
    /// Mirrored hexagonal tiles that all show the same part of the picture.
    HexMirror { radius: f32, angle: f32, center_x: f32, center_y: f32, blend: f32 },
    /// Light streaking away from a centre.
    LightBurst { center_x: f32, center_y: f32, length: f32, intensity: f32, threshold: f32 },
    /// Darkened (or, below zero, lightened) corners.
    Vignette { amount: f32, size: f32, softness: f32, roundness: f32 },
    /// Opposite edges cross-faded so the picture repeats without a visible join.
    Seamless { blend: f32 },
    /// A tangent-space normal map from the picture's brightness.
    NormalMap { strength: f32, smooth: f32, invert_height: bool, flip_green: bool, tileable: bool },
}

impl Creative {
    /// Human-readable name.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Glitch { .. } => "Glitch",
            Self::PixelSort { .. } => "Pixel Sort",
            Self::RetroDither { .. } => "Retro Dither",
            Self::Film { .. } => "Film Look",
            Self::TriTone { .. } => "Tri-Tone",
            Self::Bloom { .. } => "Bloom",
            Self::ColorFringe { .. } => "Color Fringe",
            Self::TubeScreen { .. } => "Tube Screen",
            Self::Kaleidoscope { .. } => "Kaleidoscope",
            Self::HexMirror { .. } => "Hex Mirror",
            Self::LightBurst { .. } => "Light Burst",
            Self::Vignette { .. } => "Vignette",
            Self::Seamless { .. } => "Make Seamless",
            Self::NormalMap { .. } => "Normal Map",
        }
    }

    /// Pixels read outside an output tile.
    pub(crate) fn halo(&self) -> Halo {
        let reach = |v: f32| Halo::Radius((v.max(0.0).ceil() as i32).saturating_add(4));
        match *self {
            Self::TriTone { .. } | Self::Vignette { .. } => Halo::Radius(0),
            Self::RetroDither { pixel, .. } => reach(pixel),
            Self::Film { halation, radius, .. } => reach(if halation > 0.0 { radius * 3.0 } else { 0.0 }),
            Self::Bloom { radius, .. } => reach(radius * 3.0),
            Self::NormalMap { smooth, tileable: false, .. } => reach(smooth * 3.0 + 1.0),
            _ => Halo::Bounds,
        }
    }
}

/// Runs `effect` for the tile `out`.
pub(crate) fn run(effect: &Creative, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    match *effect {
        Creative::Glitch { shift, band, density, split, scanlines, seed } => {
            glitch(src, out, ctx, [shift, band, density / 100.0, split, scanlines / 100.0], seed)
        }
        Creative::PixelSort { low, high, vertical, reverse } => pixel_sort(src, out, ctx, (low / 100.0, high / 100.0), vertical, reverse),
        Creative::RetroDither { palette, pattern, pixel, spread, levels } => retro_dither(src, out, ctx, palette, pattern, pixel, spread / 100.0, levels),
        Creative::Film { .. } => film(src, out, ctx, effect),
        Creative::TriTone { shadows, midtones, highlights, contrast, amount } => per_pixel(src, out, ctx, |_, _, c| {
            let l = contrast_curve(luma(c), contrast / 100.0);
            let (a, b, t) = if l < 0.5 { (shadows, midtones, l * 2.0) } else { (midtones, highlights, l * 2.0 - 1.0) };
            let k = (amount / 100.0).clamp(0.0, 1.0);
            each(|i| lerp(c[i], lerp(a[i], b[i], t), k))
        }),
        Creative::Bloom { radius, threshold, intensity, tint } => {
            let glow = highlights(src, out, ctx, radius, threshold / 100.0);
            per_pixel(src, out, ctx, |x, y, c| {
                let g = glow.at(x, y);
                each(|i| screen(c[i], g[i] * tint[i] * intensity / 100.0))
            })
        }
        Creative::ColorFringe { amount } => color_fringe(src, out, ctx, amount),
        Creative::TubeScreen { spacing, lines, mask, curvature, vignette } => {
            tube_screen(src, out, ctx, [spacing, lines / 100.0, mask / 100.0, curvature / 100.0, vignette / 100.0])
        }
        Creative::Kaleidoscope { segments, angle, center_x, center_y, zoom } => kaleidoscope(src, out, ctx, segments, angle, (center_x, center_y), zoom),
        Creative::HexMirror { radius, angle, center_x, center_y, blend } => hex_mirror(src, out, ctx, radius, angle, (center_x, center_y), blend / 100.0),
        Creative::LightBurst { center_x, center_y, length, intensity, threshold } => {
            light_burst(src, out, ctx, (center_x, center_y), [length / 100.0, intensity / 100.0, threshold / 100.0])
        }
        Creative::Vignette { amount, size, softness, roundness } => per_pixel(src, out, ctx, |x, y, c| {
            let v = vignette_at(ctx.bounds, x, y, size / 100.0, softness / 100.0, roundness / 100.0) * amount / 100.0;
            each(|i| if v >= 0.0 { c[i] * (1.0 - v) } else { screen(c[i], -v) })
        }),
        Creative::Seamless { blend } => seamless(src, out, ctx, blend / 100.0),
        Creative::NormalMap { strength, smooth, invert_height, flip_green, tileable } => {
            normal_map(src, out, ctx, strength, smooth, [invert_height, flip_green, tileable])
        }
    }
}

// ---------- shared ----------

#[inline]
pub(crate) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub(crate) fn each(f: impl Fn(usize) -> f32) -> [f32; 3] {
    [f(0), f(1), f(2)]
}

#[inline]
pub(crate) fn luma(c: [f32; 4]) -> f32 {
    (0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]).clamp(0.0, 1.0)
}

/// Adds light without passing white; values already brighter than white stay as they are.
#[inline]
pub(crate) fn screen(base: f32, light: f32) -> f32 {
    let light = light.clamp(0.0, 1.0);
    if base >= 1.0 { base } else { 1.0 - (1.0 - base) * (1.0 - light) }
}

/// Contrast −1..1 around middle grey.
#[inline]
pub(crate) fn contrast_curve(v: f32, contrast: f32) -> f32 {
    let k = if contrast >= 0.0 { 1.0 + contrast * 2.0 } else { 1.0 + contrast };
    ((v - 0.5) * k + 0.5).clamp(0.0, 1.0)
}

/// Runs `f(x, y, colour)` on every pixel of `out`, keeping its alpha.
pub(crate) fn per_pixel(src: &Image, out: Rect, ctx: &Ctx, f: impl Fn(i32, i32, [f32; 4]) -> [f32; 3]) -> Vec<f32> {
    let n = src.ch;
    let mut res = src.crop(out);
    for (i, px) in res.chunks_exact_mut(n.max(1)).enumerate() {
        let (x, y) = xy(out, i);
        let c = rgba(ctx, px);
        let v = f(x, y, c);
        set_rgba(ctx, px, [v[0], v[1], v[2], c[3]]);
    }
    res
}

/// Runs `f(x, y)` for every pixel of `out`; it returns the whole new pixel.
pub(crate) fn generate(src: &Image, out: Rect, ctx: &Ctx, f: impl Fn(i32, i32) -> [f32; 4]) -> Vec<f32> {
    let n = src.ch;
    let mut res = src.crop(out);
    for (i, px) in res.chunks_exact_mut(n.max(1)).enumerate() {
        let (x, y) = xy(out, i);
        set_rgba(ctx, px, f(x, y));
    }
    res
}

/// Bilinear colour at `(x, y)` (pixel centres at `.5`), within the reference bounds.
pub(crate) fn sample(src: &Image, ctx: &Ctx, x: f32, y: f32, edge: Edge) -> [f32; 4] {
    let mut buf = [0.0f32; MAXC];
    let n = src.ch.min(MAXC);
    src.sample(x, y, edge, ctx.bounds, ctx.alpha, &mut buf[..n]);
    rgba(ctx, &buf[..n])
}

/// The colour of one pixel.
fn pixel(src: &Image, ctx: &Ctx, x: i32, y: i32, edge: Edge) -> [f32; 4] {
    let mut buf = [0.0f32; MAXC];
    let n = src.ch.min(MAXC);
    for (c, v) in buf[..n].iter_mut().enumerate() {
        *v = src.get_edge(x, y, c, edge, ctx.bounds);
    }
    rgba(ctx, &buf[..n])
}

/// A centre given as fractions of the bounds, in document pixels.
fn centre(b: Rect, c: (f32, f32)) -> (f32, f32) {
    (b.x0 as f32 + b.width() as f32 * c.0, b.y0 as f32 + b.height() as f32 * c.1)
}

/// How far into the vignette a pixel is, 0..1.
pub(crate) fn vignette_at(b: Rect, x: i32, y: i32, size: f32, softness: f32, roundness: f32) -> f32 {
    let (hw, hh) = ((b.width() as f32 / 2.0).max(1.0), (b.height() as f32 / 2.0).max(1.0));
    let (dx, dy) = (x as f32 + 0.5 - b.x0 as f32 - hw, y as f32 + 0.5 - b.y0 as f32 - hh);
    let r = hw.hypot(hh) / std::f32::consts::SQRT_2;
    let (rx, ry) = (lerp(hw, r, roundness), lerp(hh, r, roundness));
    // 1 at the middle of the edges of an ellipse filling the bounds, about 1.41 in the corners.
    let d = (dx / rx).hypot(dy / ry);
    let start = lerp(0.2, 1.3, size);
    smoothstep(start, start + 0.05 + softness * 1.2, d)
}

/// A blurred three-channel plane.
pub(crate) struct Plane {
    rect: Rect,
    data: Vec<f32>,
}

impl Plane {
    pub(crate) fn at(&self, x: i32, y: i32) -> [f32; 3] {
        if !self.rect.contains(x, y) {
            return [0.0; 3];
        }
        let i = ((y - self.rect.y0) as usize * self.rect.width() as usize + (x - self.rect.x0) as usize) * 3;
        self.data.get(i..i + 3).map_or([0.0; 3], |v| [v[0], v[1], v[2]])
    }
}

/// The part of the picture brighter than `threshold`, weighted by opacity and blurred.
pub(crate) fn highlights(src: &Image, out: Rect, ctx: &Ctx, sigma: f32, threshold: f32) -> Plane {
    let win = out.inflate((sigma.max(0.0) * 3.0).ceil() as i32 + 4).intersect(&src.rect);
    let mut data = Vec::with_capacity(win.width() as usize * win.height() as usize * 3);
    for y in win.y0..win.y1 {
        for x in win.x0..win.x1 {
            let c = rgba(ctx, src.px(x, y));
            let k = smoothstep(threshold, (threshold + 0.25).min(1.001), luma(c)) * c[3];
            data.extend(each(|i| c[i].clamp(0.0, 1.0) * k));
        }
    }
    gauss_blur_n(&mut data, win.width() as usize, win.height() as usize, 3, sigma);
    Plane { rect: win, data }
}

// ---------- effects ----------

fn glitch(src: &Image, out: Rect, ctx: &Ctx, [shift, band, density, split, scanlines]: [f32; 5], seed: u32) -> Vec<f32> {
    let band = band.round().max(1.0) as i32;
    generate(src, out, ctx, |x, y| {
        let row = (y - ctx.bounds.y0).div_euclid(band);
        // Neighbouring bands sometimes join, so the tears differ in height.
        let row = if hash01(row, 7, 3, seed) < 0.35 { row - 1 } else { row };
        let off = if hash01(row, 0, 0, seed) < density { ((hash01(row, 1, 1, seed) * 2.0 - 1.0) * shift).round() as i32 } else { 0 };
        let s = split.round() as i32;
        let mid = pixel(src, ctx, x - off, y, Edge::Wrap);
        let red = pixel(src, ctx, x - off - s, y, Edge::Wrap);
        let blue = pixel(src, ctx, x - off + s, y, Edge::Wrap);
        let line = if (y - ctx.bounds.y0).rem_euclid(4) >= 2 { 1.0 - scanlines * 0.6 } else { 1.0 };
        [red[0] * line, mid[1] * line, blue[2] * line, mid[3].max(red[3]).max(blue[3])]
    })
}

fn pixel_sort(src: &Image, out: Rect, ctx: &Ctx, (low, high): (f32, f32), vertical: bool, reverse: bool) -> Vec<f32> {
    let n = src.ch.max(1);
    let mut res = src.crop(out);
    let area = out.intersect(&ctx.bounds);
    if area.is_empty() {
        return res;
    }
    let (lines, start, end) = if vertical { (area.x0..area.x1, ctx.bounds.y0, ctx.bounds.y1) } else { (area.y0..area.y1, ctx.bounds.x0, ctx.bounds.x1) };
    let at = |line: i32, i: i32| if vertical { (line, i) } else { (i, line) };
    for line in lines {
        // The whole line is sorted for every tile that shows part of it: the runs cross tiles.
        let keys: Vec<Option<f32>> = (start..end)
            .map(|i| {
                let (x, y) = at(line, i);
                let c = pixel(src, ctx, x, y, Edge::Transparent);
                let l = luma(c);
                (c[3] > 0.0 && l >= low && l <= high).then_some(l)
            })
            .collect();
        let mut order: Vec<usize> = (0..keys.len()).collect();
        let mut i = 0;
        while i < keys.len() {
            let run = keys[i..].iter().take_while(|k| k.is_some()).count();
            if run > 1 {
                order[i..i + run].sort_by(|&a, &b| {
                    let by = keys[a].unwrap_or(0.0).total_cmp(&keys[b].unwrap_or(0.0));
                    if reverse { by.reverse() } else { by }
                });
            }
            i += run.max(1);
        }
        for (i, &from) in order.iter().enumerate() {
            let (x, y) = at(line, start + i as i32);
            if from == i || !out.contains(x, y) {
                continue;
            }
            let (sx, sy) = at(line, start + from as i32);
            let o = ((y - out.y0) as usize * out.width() as usize + (x - out.x0) as usize) * n;
            if let Some(px) = res.get_mut(o..o + n) {
                px.copy_from_slice(src.px(sx, sy));
            }
        }
    }
    res
}

/// The threshold of an ordered `size × size` matrix (a power of two), in 0..1.
fn bayer(x: i32, y: i32, size: i32) -> f32 {
    let (mut v, mut step, mut scale) = (0, size / 2, 1);
    while step > 0 {
        let (bx, by) = (i32::from(x.rem_euclid(size) & step != 0), i32::from(y.rem_euclid(size) & step != 0));
        v += (bx * 2 + by * 3 - bx * by * 4) * scale;
        scale *= 4;
        step /= 2;
    }
    (v as f32 + 0.5) / (size * size) as f32
}

fn nearest(palette: &[[u8; 3]], c: [f32; 3]) -> [f32; 3] {
    let of = |p: &[u8; 3]| p.map(|v| f32::from(v) / 255.0);
    let distance = |p: &[f32; 3]| 0.30 * (p[0] - c[0]).powi(2) + 0.59 * (p[1] - c[1]).powi(2) + 0.11 * (p[2] - c[2]).powi(2);
    palette.iter().map(of).min_by(|a, b| distance(a).total_cmp(&distance(b))).unwrap_or(c)
}

#[allow(clippy::too_many_arguments)]
fn retro_dither(src: &Image, out: Rect, ctx: &Ctx, palette: RetroPalette, pattern: DitherPattern, pixel: f32, spread: f32, levels: f32) -> Vec<f32> {
    let n = src.ch.max(1);
    let size = pixel.round().max(1.0) as i32;
    let mut res = src.crop(out);
    let origin = (ctx.bounds.x0, ctx.bounds.y0);
    let steps = (levels.round().max(2.0)) - 1.0;
    // How far the threshold moves a colour: about the distance between neighbouring colours.
    let reach = spread * if palette == RetroPalette::Levels { 1.0 / steps } else { (1.4 / (palette.colours().len() as f32).cbrt()).min(1.0) };
    for cy in (out.y0 - origin.1).div_euclid(size)..=(out.y1 - 1 - origin.1).div_euclid(size) {
        for cx in (out.x0 - origin.0).div_euclid(size)..=(out.x1 - 1 - origin.0).div_euclid(size) {
            let cell = Rect::new(origin.0 + cx * size, origin.1 + cy * size, origin.0 + (cx + 1) * size, origin.1 + (cy + 1) * size);
            let whole = if cell.intersect(&ctx.bounds).is_empty() { cell } else { cell.intersect(&ctx.bounds) };
            let read = whole.intersect(&src.rect);
            let (mut sum, mut alpha, mut count) = ([0.0f32; 3], 0.0f32, 0.0f32);
            for y in read.y0..read.y1 {
                for x in read.x0..read.x1 {
                    let c = rgba(ctx, src.px(x, y));
                    (0..3).for_each(|i| sum[i] += c[i].clamp(0.0, 1.0) * c[3]);
                    alpha += c[3];
                    count += 1.0;
                }
            }
            if alpha <= 0.0 {
                sum = [0.0; 3];
            } else {
                sum = sum.map(|v| v / alpha);
            }
            let t = match pattern {
                DitherPattern::Bayer2 => bayer(cx, cy, 2),
                DitherPattern::Bayer4 => bayer(cx, cy, 4),
                DitherPattern::Bayer8 => bayer(cx, cy, 8),
                DitherPattern::Noise => hash01(cx, cy, 0, 0x51),
                DitherPattern::None => 0.5,
            } - 0.5;
            let c = sum.map(|v| (v + t * reach).clamp(0.0, 1.0));
            let c = if palette == RetroPalette::Levels { c.map(|v| (v * steps).round() / steps) } else { nearest(palette.colours(), c) };
            // A large pixel is there or not; at size 1 soft edges keep their opacity.
            let mean = if count > 0.0 { alpha / count } else { 0.0 };
            let a = if size > 1 { f32::from(u8::from(mean >= 0.5)) } else { mean };
            let show = cell.intersect(&out);
            for y in show.y0..show.y1 {
                for x in show.x0..show.x1 {
                    let o = ((y - out.y0) as usize * out.width() as usize + (x - out.x0) as usize) * n;
                    if let Some(px) = res.get_mut(o..o + n) {
                        set_rgba(ctx, px, [c[0], c[1], c[2], a]);
                    }
                }
            }
        }
    }
    res
}

fn film(src: &Image, out: Rect, ctx: &Ctx, effect: &Creative) -> Vec<f32> {
    let Creative::Film { fade, warmth, contrast, halation, radius, grain, vignette, seed } = *effect else { return src.crop(out) };
    let glow = (halation > 0.0).then(|| highlights(src, out, ctx, radius, 0.65));
    let (fade, warmth, contrast) = (fade / 100.0, warmth / 100.0, contrast / 100.0);
    per_pixel(src, out, ctx, |x, y, c| {
        let mut v = each(|i| contrast_curve(c[i], contrast * 0.5));
        // Warm highlights and slightly cool shadows, or the reverse below zero.
        let l = luma([v[0], v[1], v[2], 1.0]);
        let tone = warmth * 0.10;
        v[0] += tone * (0.3 + l);
        v[1] += tone * 0.25 * l;
        v[2] -= tone * (0.2 + l) - tone * 0.4 * (1.0 - l);
        // Lifted blacks and softened whites.
        v = v.map(|v| lerp(v, 0.09 + v * 0.83, fade));
        if let Some(g) = &glow {
            let g = luma({
                let g = g.at(x, y);
                [g[0], g[1], g[2], 1.0]
            }) * halation
                / 100.0;
            v = [screen(v[0], g * 0.9), screen(v[1], g * 0.28), screen(v[2], g * 0.08)];
        }
        if grain > 0.0 {
            let g = |s: u32| hash01(x, y, s, seed) + hash01(x, y, s + 1, seed) - 1.0;
            // Strongest in the midtones, as on film, with a little colour in it.
            let k = grain / 100.0 * 0.22 * (1.0 - (2.0 * l - 1.0).powi(2) * 0.7);
            let mono = g(10);
            v = [v[0] + (mono + g(20) * 0.25) * k, v[1] + (mono + g(30) * 0.25) * k, v[2] + (mono + g(40) * 0.25) * k];
        }
        let dark = 1.0 - vignette_at(ctx.bounds, x, y, 0.45, 0.8, 0.0) * vignette / 100.0;
        v.map(|v| (v * dark).clamp(0.0, 1.0))
    })
}

fn color_fringe(src: &Image, out: Rect, ctx: &Ctx, amount: f32) -> Vec<f32> {
    let (cx, cy) = centre(ctx.bounds, (0.5, 0.5));
    let far = (ctx.bounds.width() as f32 / 2.0).hypot(ctx.bounds.height() as f32 / 2.0).max(1.0);
    generate(src, out, ctx, |x, y| {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let (dx, dy) = ((px - cx) / far, (py - cy) / far);
        let k = dx.hypot(dy) * amount;
        let mid = pixel(src, ctx, x, y, Edge::Repeat);
        let red = sample(src, ctx, px - dx * k, py - dy * k, Edge::Repeat);
        let blue = sample(src, ctx, px + dx * k, py + dy * k, Edge::Repeat);
        [red[0], mid[1], blue[2], mid[3]]
    })
}

fn tube_screen(src: &Image, out: Rect, ctx: &Ctx, [spacing, lines, mask, curvature, vignette]: [f32; 5]) -> Vec<f32> {
    let b = ctx.bounds;
    let (hw, hh) = ((b.width() as f32 / 2.0).max(1.0), (b.height() as f32 / 2.0).max(1.0));
    let (cx, cy) = (b.x0 as f32 + hw, b.y0 as f32 + hh);
    let bend = curvature * 0.25;
    generate(src, out, ctx, |x, y| {
        let (u, v) = ((x as f32 + 0.5 - cx) / hw, (y as f32 + 0.5 - cy) / hh);
        let (su, sv) = (u * (1.0 + bend * v * v), v * (1.0 + bend * u * u));
        let own = pixel(src, ctx, x, y, Edge::Repeat);
        if su.abs() > 1.0 || sv.abs() > 1.0 {
            return [0.0, 0.0, 0.0, own[3]];
        }
        let (sx, sy) = (cx + su * hw, cy + sv * hh);
        let c = if curvature > 0.0 { sample(src, ctx, sx, sy, Edge::Repeat) } else { own };
        let wave = 0.5 - 0.5 * (std::f32::consts::TAU * (sy - b.y0 as f32) / spacing.max(1.0)).cos();
        let line = 1.0 - lines * (1.0 - wave) * 0.85;
        let stripe = (x - b.x0).rem_euclid(3) as usize;
        let dark = 1.0 - smoothstep(0.6, 1.5, su.hypot(sv)) * vignette;
        // Lines and mask take light away: lift what is left so the picture keeps its brightness.
        let lift = 1.0 + lines * 0.35 + mask * 0.35;
        let v = each(|i| (c[i] * line * lift * dark * if i == stripe { 1.0 } else { 1.0 - mask * 0.6 }).clamp(0.0, 1.0));
        [v[0], v[1], v[2], c[3]]
    })
}

fn kaleidoscope(src: &Image, out: Rect, ctx: &Ctx, segments: f32, angle: f32, c: (f32, f32), zoom: f32) -> Vec<f32> {
    let (cx, cy) = centre(ctx.bounds, c);
    let wedge = std::f32::consts::TAU / segments.round().max(2.0);
    let turn = angle.to_radians();
    let zoom = (zoom / 100.0).max(0.01);
    generate(src, out, ctx, |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
        let a = (dy.atan2(dx) - turn).rem_euclid(wedge);
        let a = if a > wedge / 2.0 { wedge - a } else { a } + turn;
        let r = dx.hypot(dy) / zoom;
        let (sx, sy) = mirrored(ctx.bounds, cx + r * a.cos(), cy + r * a.sin());
        sample(src, ctx, sx, sy, Edge::Repeat)
    })
}

/// A position outside the bounds reflected back into them.
pub(crate) fn mirrored(b: Rect, x: f32, y: f32) -> (f32, f32) {
    let fold = |v: f32, lo: i32, len: u32| {
        let len = (len as f32).max(1.0);
        let t = (v - lo as f32).rem_euclid(len * 2.0);
        lo as f32 + if t > len { len * 2.0 - t } else { t }
    };
    (fold(x, b.x0, b.width()), fold(y, b.y0, b.height()))
}

/// The centre and index of the pointy-top hexagon of radius `r` around `(x, y)`. From EffectCraft.
pub(crate) fn hex_cell(x: f64, y: f64, r: f64) -> ((f64, f64), (i64, i64)) {
    let root = 3f64.sqrt();
    let (cx, cz) = ((root / 3.0 * x - y / 3.0) / r, (2.0 / 3.0 * y) / r);
    let cy = -cx - cz;
    let (mut rx, ry, mut rz) = (cx.round(), cy.round(), cz.round());
    let (dx, dy, dz) = ((rx - cx).abs(), (ry - cy).abs(), (rz - cz).abs());
    if dx > dy && dx > dz {
        rx = -ry - rz;
    } else if dy <= dz {
        rz = -rx - ry;
    }
    ((r * root * (rx + rz / 2.0), r * 1.5 * rz), (rx as i64, rz as i64))
}

/// Adapted from EffectCraft's Hexagonal Tiles.
fn hex_mirror(src: &Image, out: Rect, ctx: &Ctx, radius: f32, angle: f32, c: (f32, f32), blend: f32) -> Vec<f32> {
    let r = f64::from(radius.max(1.0));
    let (cx, cy) = centre(ctx.bounds, c);
    let (cx, cy) = (f64::from(cx), f64::from(cy));
    let (sn, cs) = f64::from(angle).to_radians().sin_cos();
    generate(src, out, ctx, |x, y| {
        let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        let (dx, dy) = (px - cx, py - cy);
        let (u, v) = (dx * cs + dy * sn, -dx * sn + dy * cs);
        let ((hx, hy), (q, row)) = hex_cell(u, v, r);
        let (mut lu, mut lv) = (u - hx, v - hy);
        if (q + row).rem_euclid(2) == 1 {
            (lu, lv) = (-lu, -lv);
        }
        // Every tile shows the hexagon around the centre.
        let (tx, ty) = (cx + lu * cs - lv * sn, cy + lu * sn + lv * cs);
        let (sx, sy) = mirrored(ctx.bounds, tx as f32, ty as f32);
        let tile = sample(src, ctx, sx, sy, Edge::Repeat);
        let own = pixel(src, ctx, x, y, Edge::Repeat);
        std::array::from_fn(|i| lerp(tile[i], own[i], blend.clamp(0.0, 1.0)))
    })
}

/// Adapted from EffectCraft's Radial Light Burst: only light above `threshold` streaks, and it is
/// added to the picture rather than replacing it.
fn light_burst(src: &Image, out: Rect, ctx: &Ctx, c: (f32, f32), [length, intensity, threshold]: [f32; 3]) -> Vec<f32> {
    let (cx, cy) = centre(ctx.bounds, c);
    let length = length.clamp(0.0, 1.0);
    per_pixel(src, out, ctx, |x, y, c| {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        // The start of each ray is jittered: evenly spaced samples would show as rings.
        let jitter = hash01(x, y, 0, 0x7a);
        let (mut sum, mut weights) = ([0.0f32; 3], 0.0f32);
        for i in 0..RAY_STEPS {
            let t = (i as f32 + jitter) / RAY_STEPS as f32;
            let s = 1.0 - length * t;
            let v = sample(src, ctx, cx + (px - cx) * s, cy + (py - cy) * s, Edge::Transparent);
            let w = 1.0 - t;
            let k = smoothstep(threshold, (threshold + 0.2).min(1.001), luma(v)) * v[3] * w;
            (0..3).for_each(|i| sum[i] += v[i].clamp(0.0, 1.0) * k);
            weights += w;
        }
        each(|i| screen(c[i], sum[i] / weights.max(1e-6) * intensity * 2.0))
    })
}

fn seamless(src: &Image, out: Rect, ctx: &Ctx, blend: f32) -> Vec<f32> {
    let b = ctx.bounds;
    let (w, h) = (b.width() as i32, b.height() as i32);
    if w < 2 || h < 2 {
        return src.crop(out);
    }
    // 0 on the edges, where the half-shifted copy (continuous across them) shows, 1 further in.
    let weight = |i: i32, len: i32| {
        let edge = i.min(len - 1 - i) as f32;
        smoothstep(0.0, (len as f32 / 2.0 * blend.clamp(0.02, 1.0)).clamp(1.0, (len as f32 / 2.0 - 1.0).max(1.0)), edge)
    };
    let mix = |a: [f32; 4], b: [f32; 4], t: f32| -> [f32; 4] {
        // Weighted by opacity, so transparent pixels don't bleed their colour in.
        let alpha = lerp(b[3], a[3], t);
        if alpha <= 0.0 {
            return [0.0; 4];
        }
        let v = each(|i| lerp(b[i] * b[3], a[i] * a[3], t) / alpha);
        [v[0], v[1], v[2], alpha]
    };
    generate(src, out, ctx, |x, y| {
        if !b.contains(x, y) {
            return rgba(ctx, src.px(x, y));
        }
        let (i, j) = (x - b.x0, y - b.y0);
        let (wx, wy) = (weight(i, w), weight(j, h));
        let row = |y: i32| mix(pixel(src, ctx, x, y, Edge::Wrap), pixel(src, ctx, x + w / 2, y, Edge::Wrap), wx);
        mix(row(y), row(y + h / 2), wy)
    })
}

fn normal_map(src: &Image, out: Rect, ctx: &Ctx, strength: f32, smooth: f32, [invert, flip_green, tileable]: [bool; 3]) -> Vec<f32> {
    let edge = if tileable { Edge::Wrap } else { Edge::Repeat };
    let win = out.inflate((smooth.max(0.0) * 3.0).ceil() as i32 + 4);
    let (w, h) = (win.width() as usize, win.height() as usize);
    let mut height = Vec::with_capacity(w * h);
    for y in win.y0..win.y1 {
        for x in win.x0..win.x1 {
            let c = pixel(src, ctx, x, y, edge);
            height.push(luma(c) * c[3]);
        }
    }
    gauss_blur_n(&mut height, w, h, 1, smooth);
    let at = |x: i32, y: i32| height.get((y - win.y0) as usize * w + (x - win.x0) as usize).copied().unwrap_or(0.0);
    let k = strength / 100.0 * if invert { -4.0 } else { 4.0 };
    per_pixel(src, out, ctx, |x, y, _| {
        let dx = (at(x + 1, y - 1) + 2.0 * at(x + 1, y) + at(x + 1, y + 1)) - (at(x - 1, y - 1) + 2.0 * at(x - 1, y) + at(x - 1, y + 1));
        let dy = (at(x - 1, y + 1) + 2.0 * at(x, y + 1) + at(x + 1, y + 1)) - (at(x - 1, y - 1) + 2.0 * at(x, y - 1) + at(x + 1, y - 1));
        // Green points up the picture; rows run down it, so a rise downwards leans the normal up.
        let n = [-dx * k / 4.0, if flip_green { -dy } else { dy } * k / 4.0, 1.0];
        let len = (n[0] * n[0] + n[1] * n[1] + 1.0).sqrt();
        n.map(|v| v / len * 0.5 + 0.5)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FilterParams, apply_tiled};
    use photocraft_color::{ColorMode, PixelFormat, SampleType};
    use photocraft_raster::Surface;

    const W: i32 = 90;
    const H: i32 = 70;
    const AREA: Rect = Rect { x0: 0, y0: 0, x1: W, y1: H };

    /// A soft gradient with a bright disc and a dark bar: something for every effect to act on.
    fn picture(mode: ColorMode, depth: SampleType) -> Surface {
        let fmt = PixelFormat::new(mode, depth, true);
        let mut s = Surface::new(fmt);
        for y in 0..H {
            for x in 0..W {
                let (u, v) = (x as f32 / W as f32, y as f32 / H as f32);
                let c = if (x - 60).pow(2) + (y - 25).pow(2) < 120 {
                    [1.0, 0.95, 0.9, 1.0]
                } else if (20..26).contains(&x) {
                    [0.05, 0.1, 0.2, 1.0]
                } else {
                    [u, v, 0.5 * (1.0 - u) + 0.1, 1.0]
                };
                s.fill_rect(Rect::new(x, y, x + 1, y + 1), &photocraft_raster::from_rgba(&fmt, c));
            }
        }
        s
    }

    fn all() -> Vec<Creative> {
        vec![
            Creative::Glitch { shift: 20.0, band: 6.0, density: 60.0, split: 4.0, scanlines: 40.0, seed: 3 },
            // The picture gets lighter to the right and down, so only the reverse order changes it.
            Creative::PixelSort { low: 20.0, high: 90.0, vertical: false, reverse: true },
            Creative::PixelSort { low: 20.0, high: 90.0, vertical: true, reverse: true },
            Creative::RetroDither { palette: RetroPalette::HomeComputer, pattern: DitherPattern::Bayer4, pixel: 3.0, spread: 60.0, levels: 4.0 },
            Creative::Film { fade: 40.0, warmth: 30.0, contrast: 20.0, halation: 50.0, radius: 5.0, grain: 30.0, vignette: 40.0, seed: 1 },
            Creative::TriTone {
                shadows: [0.1, 0.0, 0.3, 1.0],
                midtones: [0.9, 0.2, 0.4, 1.0],
                highlights: [1.0, 0.9, 0.6, 1.0],
                contrast: 10.0,
                amount: 100.0,
            },
            Creative::Bloom { radius: 6.0, threshold: 60.0, intensity: 80.0, tint: [1.0; 4] },
            Creative::ColorFringe { amount: 6.0 },
            Creative::TubeScreen { spacing: 4.0, lines: 50.0, mask: 40.0, curvature: 40.0, vignette: 40.0 },
            Creative::Kaleidoscope { segments: 8.0, angle: 15.0, center_x: 0.5, center_y: 0.5, zoom: 100.0 },
            Creative::HexMirror { radius: 14.0, angle: 10.0, center_x: 0.5, center_y: 0.5, blend: 0.0 },
            Creative::LightBurst { center_x: 0.6, center_y: 0.4, length: 60.0, intensity: 80.0, threshold: 60.0 },
            Creative::Vignette { amount: 60.0, size: 30.0, softness: 50.0, roundness: 0.0 },
            Creative::Seamless { blend: 50.0 },
            Creative::NormalMap { strength: 60.0, smooth: 1.0, invert_height: false, flip_green: false, tileable: false },
            Creative::NormalMap { strength: 60.0, smooth: 1.0, invert_height: false, flip_green: false, tileable: true },
        ]
    }

    fn run_tiled(s: &Surface, e: &Creative, tile: i32) -> Surface {
        apply_tiled(s, &FilterParams::Creative(e.clone()), AREA, AREA, None, tile, Some(AREA))
    }

    fn difference(a: &Surface, b: &Surface) -> f32 {
        a.read_region(AREA).iter().zip(b.read_region(AREA)).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn every_effect_changes_the_picture_the_same_way_whatever_the_tiles() {
        for (mode, depth) in
            [(ColorMode::Rgb, SampleType::U8), (ColorMode::Rgb, SampleType::F32), (ColorMode::Cmyk, SampleType::U8), (ColorMode::Grayscale, SampleType::U16)]
        {
            let s = picture(mode, depth);
            for e in all() {
                let whole = run_tiled(&s, &e, 256);
                assert!(whole.read_region(AREA).iter().all(|v| v.is_finite()), "{} {mode:?} {depth:?}", e.label());
                assert!(difference(&whole, &run_tiled(&s, &e, 17)) < 0.005, "{} depends on its tiles in {mode:?} {depth:?}", e.label());
                // Grey pixels have no channels to pull apart.
                if mode != ColorMode::Grayscale {
                    assert!(difference(&whole, &s) > 0.02, "{} did nothing in {mode:?} {depth:?}", e.label());
                }
            }
        }
    }

    #[test]
    fn sorting_only_moves_pixels() {
        let s = picture(ColorMode::Rgb, SampleType::F32);
        let sorted = run_tiled(&s, &Creative::PixelSort { low: 0.0, high: 100.0, vertical: false, reverse: false }, 256);
        for y in [0, 25, H - 1] {
            let row = |s: &Surface| {
                let mut v: Vec<[u32; 4]> = (0..W).map(|x| s.rgba(x, y).map(f32::to_bits)).collect();
                v.sort_unstable();
                v
            };
            assert_eq!(row(&s), row(&sorted));
            let light: Vec<f32> = (0..W).map(|x| luma(sorted.rgba(x, y))).collect();
            assert!(light.windows(2).all(|p| p[0] <= p[1] + 1e-6));
        }
    }

    #[test]
    fn a_seamless_picture_joins_at_its_edges() {
        let s = picture(ColorMode::Rgb, SampleType::F32);
        let join = |s: &Surface| {
            let step = |a: [f32; 4], b: [f32; 4]| (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f32::max);
            // The mean: an edge in the picture itself may fall on the join in a few places.
            let across = (0..H).map(|y| step(s.rgba(0, y), s.rgba(W - 1, y))).sum::<f32>() / H as f32;
            let down = (0..W).map(|x| step(s.rgba(x, 0), s.rgba(x, H - 1))).sum::<f32>() / W as f32;
            across.max(down)
        };
        let done = run_tiled(&s, &Creative::Seamless { blend: 50.0 }, 256);
        assert!(join(&done) < join(&s) / 5.0, "{} was {}", join(&done), join(&s));
    }

    #[test]
    fn retro_dither_only_uses_its_palette() {
        let s = picture(ColorMode::Rgb, SampleType::U8);
        let done = run_tiled(
            &s,
            &Creative::RetroDither { palette: RetroPalette::Handheld, pattern: DitherPattern::Bayer8, pixel: 4.0, spread: 80.0, levels: 2.0 },
            256,
        );
        for (x, y) in [(0, 0), (45, 33), (60, 25), (W - 1, H - 1)] {
            let c = done.rgba(x, y).map(|v| (v * 255.0).round() as u8);
            assert!(RetroPalette::Handheld.colours().contains(&[c[0], c[1], c[2]]), "{c:?}");
            assert_eq!(done.rgba(x / 4 * 4, y / 4 * 4), done.rgba(x, y), "one large pixel has one colour");
        }
    }

    #[test]
    fn a_normal_map_is_flat_where_the_picture_is_and_leans_away_from_a_rise() {
        let fmt = PixelFormat::new(ColorMode::Rgb, SampleType::F32, true);
        let mut s = Surface::new(fmt);
        s.fill_rect(AREA, &[0.2, 0.2, 0.2, 1.0]);
        s.fill_rect(Rect::new(40, 0, W, H), &[0.8, 0.8, 0.8, 1.0]);
        let map = run_tiled(&s, &Creative::NormalMap { strength: 50.0, smooth: 0.0, invert_height: false, flip_green: false, tileable: false }, 256);
        let flat = map.rgba(10, 30);
        assert!((flat[0] - 0.5).abs() < 1e-4 && (flat[1] - 0.5).abs() < 1e-4 && flat[2] > 0.999, "{flat:?}");
        // The ground rises to the right here, so the surface faces left.
        assert!(map.rgba(40, 30)[0] < 0.4);
    }

    #[test]
    fn the_ordered_matrix_uses_every_threshold_once() {
        for size in [2, 4, 8] {
            let mut v: Vec<i32> = (0..size * size).map(|i| (bayer(i % size, i / size, size) * (size * size) as f32) as i32).collect();
            v.sort_unstable();
            assert_eq!(v, (0..size * size).collect::<Vec<_>>());
        }
    }
}
