//! Parametric filters (Filter › Parametric) and the photo tools that are filters (Filter › Photo).
//!
//! Every length is in thousandths of the picture's shorter side, so a filter looks the same on a small copy and on
//! the full picture. The settings arrive as plain lists in the order `parametric_cmds` declares them, which is the
//! order each [`Kind`] documents. All of it works on straight sRGB values, is seeded, and is anchored to the
//! reference bounds, so tiles join.

use photocraft_geom::Rect;
use serde::{Deserialize, Serialize};

use crate::creative::{contrast_curve, each, generate, hex_cell, lerp, luma, per_pixel, sample, screen, vignette_at};
use crate::fxutil::{rgba, smoothstep};
use crate::image::{Edge, Image};
use crate::noise::hash01;
use crate::{Ctx, Halo};

mod photo;
mod weather;

/// The most numbers a filter takes.
pub const NUMBERS: usize = 14;
/// The most colours a filter takes.
pub const COLOURS: usize = 3;

/// Which filter; each lists its numbers, then its colours, then its modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// contrast, fade, grain, dust, vignette; tint.
    BwVintage,
    /// amount, angle, falloff; radial, linear.
    ChromaticAberration,
    /// hue, saturation, brightness, contrast, temperature, tint.
    Color,
    /// amount, scale, detail; liquid, waves, ripples.
    Distortion,
    /// contrast, amount; shadows, highlights.
    Duotone,
    /// stitch length, thread, angle, relief, variation.
    Embroidery,
    /// depth, angle, softness, colour.
    Emboss,
    /// size, refraction, frost, shine; ribbed, blocks, bubbles, frosted.
    Glass,
    /// amount, block size, colour split, noise, scan lines.
    BlockGlitch,
    /// size, angle, softness, contrast; ink, paper; dots, lines, diamonds, cmyk.
    Halftone,
    /// strength, scale, angle, scan lines, sparkle; tint; foil, projection.
    Hologram,
    /// brush, relief, detail.
    OilPaint,
    /// size, gap, rotation, variation; background; grid, brick, mirror, scatter.
    Pattern,
    /// size, gap; background; squares, circles, hexagons, diamonds, triangles.
    Pixelate,
    /// amount, length, angle, width, mist.
    Rain,
    /// scratches, dust, stains, fade, angle.
    ScratchPhoto,
    /// amount, size, softness, wind, haze.
    Snow,
    /// size, bulge, shading, centre x, centre y.
    Spherify,
    /// border, shadow, distance, gloss; border colour.
    Sticker,
    /// angle, centre x, centre y; one side, other side, quarters.
    Symmetry,
    /// fade, warmth, grain, light leak, vignette, border.
    VintagePhoto,
    /// exposure, contrast, highlights, shadows, whites, blacks.
    Light,
    /// temperature, tint, vibrance, saturation.
    ColorVibrance,
    /// amount, radius, threshold, warmth, angle; bloom, motion, streak.
    Glow,
    /// fog, smoke, glare, keep sky.
    RemoveAmbient,
    /// size, sensitivity, strength, keep marks.
    Blemishes,
    /// yaw, pitch, roll, zoom, perspective; clear, filled.
    CameraTilt,
    /// curve, tilt, taper, shading; upright, sideways, ball, flag.
    Wrap,
    /// original light, relief, then x, y, power and size of three lights; their colours.
    LightSources,
}

/// A filter and its settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Parametric {
    pub kind: Kind,
    pub n: [f32; NUMBERS],
    pub c: [[f32; 4]; COLOURS],
    pub mode: u8,
    pub seed: u32,
}

/// A thousandth of the shorter side, in pixels.
pub(crate) fn unit(b: Rect) -> f32 {
    (b.width().min(b.height()) as f32 / 1000.0).max(0.02)
}

impl Parametric {
    /// Human-readable name.
    pub fn label(&self) -> &'static str {
        match self.kind {
            Kind::BwVintage => "Black and White Vintage",
            Kind::ChromaticAberration => "Chromatic Aberration",
            Kind::Color => "Color",
            Kind::Distortion => "Distortion",
            Kind::Duotone => "Duotone",
            Kind::Embroidery => "Embroidery",
            Kind::Emboss => "Color Emboss",
            Kind::Glass => "Glass",
            Kind::BlockGlitch => "Block Glitch",
            Kind::Halftone => "Halftone",
            Kind::Hologram => "Hologram",
            Kind::OilPaint => "Oil Painting",
            Kind::Pattern => "Pattern Generator",
            Kind::Pixelate => "Pixelate",
            Kind::Rain => "Rain",
            Kind::ScratchPhoto => "Scratched Photo",
            Kind::Snow => "Snow",
            Kind::Spherify => "Spherify",
            Kind::Sticker => "Sticker",
            Kind::Symmetry => "Symmetry",
            Kind::VintagePhoto => "Vintage Photo",
            Kind::Light => "Light",
            Kind::ColorVibrance => "Color and Vibrance",
            Kind::Glow => "Glow",
            Kind::RemoveAmbient => "Remove Haze and Glare",
            Kind::Blemishes => "Remove Blemishes",
            Kind::CameraTilt => "Camera Angle",
            Kind::Wrap => "Wrap Around Object",
            Kind::LightSources => "Light Sources",
        }
    }

    /// Whether the filter can make opaque pixels clear or clear pixels opaque.
    pub fn makes_transparency(&self) -> bool {
        matches!(self.kind, Kind::Sticker | Kind::Pattern | Kind::Pixelate | Kind::Wrap) || (self.kind == Kind::CameraTilt && self.mode == 0)
    }

    /// Pixels read outside an output tile of a picture filling `b`.
    pub(crate) fn halo(&self, b: Rect) -> Halo {
        let u = unit(b);
        let reach = |v: f32| Halo::Radius(((v.max(0.0) * u).ceil() as i32).saturating_add(4));
        match self.kind {
            Kind::BwVintage
            | Kind::Color
            | Kind::Duotone
            | Kind::Rain
            | Kind::ScratchPhoto
            | Kind::Snow
            | Kind::VintagePhoto
            | Kind::Light
            | Kind::ColorVibrance
            | Kind::Hologram => Halo::Radius(0),
            Kind::Embroidery => reach(self.n[0] + self.n[1] * 2.0),
            Kind::Emboss => reach(self.n[0] * 0.1 + self.n[2] * 0.6),
            Kind::Halftone => reach(self.n[0] * 2.0),
            Kind::OilPaint => reach(self.n[0] * 4.0 + 6.0),
            Kind::Sticker => reach(self.n[0] * STICKER_BORDER + self.n[2] * STICKER_DISTANCE + 30.0),
            Kind::Glow => reach(photo::glow_reach(self)),
            Kind::Blemishes => reach(photo::blemish_reach(self)),
            Kind::LightSources => reach(photo::LIGHT_REACH),
            _ => Halo::Bounds,
        }
    }

    /// A 0–100 setting as 0–1.
    fn pct(&self, i: usize) -> f32 {
        self.n[i] / 100.0
    }
}

/// Runs `p` for the tile `out`.
pub(crate) fn run(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    match p.kind {
        Kind::BwVintage => weather::bw_vintage(p, src, out, ctx),
        Kind::VintagePhoto => weather::vintage_photo(p, src, out, ctx),
        Kind::ScratchPhoto => weather::scratch_photo(p, src, out, ctx),
        Kind::Rain => weather::rain(p, src, out, ctx),
        Kind::Snow => weather::snow(p, src, out, ctx),
        Kind::ChromaticAberration => chromatic_aberration(p, src, out, ctx),
        Kind::Color => per_pixel(src, out, ctx, |_, _, c| colour(p, c)),
        Kind::Distortion => distortion(p, src, out, ctx),
        Kind::Duotone => per_pixel(src, out, ctx, |_, _, c| {
            let l = contrast_curve(luma(c), p.pct(0));
            each(|i| lerp(c[i], lerp(p.c[0][i], p.c[1][i], l), p.pct(1)))
        }),
        Kind::Embroidery => embroidery(p, src, out, ctx),
        Kind::Emboss => emboss(p, src, out, ctx),
        Kind::Glass => glass(p, src, out, ctx),
        Kind::BlockGlitch => block_glitch(p, src, out, ctx),
        Kind::Halftone => halftone(p, src, out, ctx),
        Kind::Hologram => hologram(p, src, out, ctx),
        Kind::OilPaint => oil_paint(p, src, out, ctx),
        Kind::Pattern => pattern(p, src, out, ctx),
        Kind::Pixelate => pixelate(p, src, out, ctx),
        Kind::Spherify => spherify(p, src, out, ctx),
        Kind::Sticker => sticker(p, src, out, ctx),
        Kind::Symmetry => symmetry(p, src, out, ctx),
        Kind::Light => per_pixel(src, out, ctx, |_, _, c| photo::light(p, c)),
        Kind::ColorVibrance => per_pixel(src, out, ctx, |_, _, c| photo::colour_vibrance(p, c)),
        Kind::Glow => photo::glow(p, src, out, ctx),
        Kind::RemoveAmbient => photo::remove_ambient(p, src, out, ctx),
        Kind::Blemishes => photo::blemishes(p, src, out, ctx),
        Kind::CameraTilt => photo::camera_tilt(p, src, out, ctx),
        Kind::Wrap => photo::wrap(p, src, out, ctx),
        Kind::LightSources => photo::light_sources(p, src, out, ctx),
    }
}

// ---------- shared ----------

/// Smooth noise, 0–1, one bump per unit of `x` and `y`.
fn noise(x: f32, y: f32, layer: u32, seed: u32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let at = |dx: i32, dy: i32| hash01(x0 as i32 + dx, y0 as i32 + dy, layer, seed);
    lerp(lerp(at(0, 0), at(1, 0), sx), lerp(at(0, 1), at(1, 1), sx), sy)
}

/// Noise with finer and finer detail, 0–1.
fn cloud(x: f32, y: f32, octaves: u32, layer: u32, seed: u32) -> f32 {
    let (mut sum, mut weight, mut a, mut k) = (0.0, 0.0, 1.0, 1.0);
    for o in 0..octaves {
        sum += noise(x * k, y * k, layer + o, seed) * a;
        weight += a;
        a *= 0.5;
        k *= 2.03;
    }
    sum / weight.max(1e-6)
}

/// `(x, y)` turned by `degrees`.
fn turn(x: f32, y: f32, degrees: f32) -> (f32, f32) {
    let (s, c) = degrees.to_radians().sin_cos();
    (x * c + y * s, -x * s + y * c)
}

/// The middle of the pixel, from the corner of the bounds.
fn local(ctx: &Ctx, x: i32, y: i32) -> (f32, f32) {
    ((x - ctx.bounds.x0) as f32 + 0.5, (y - ctx.bounds.y0) as f32 + 0.5)
}

/// The colour at a point measured from the corner of the bounds.
fn sample_at(src: &Image, ctx: &Ctx, (x, y): (f32, f32), edge: Edge) -> [f32; 4] {
    sample(src, ctx, ctx.bounds.x0 as f32 + x, ctx.bounds.y0 as f32 + y, edge)
}

/// The average colour around `(x, y)` over a square of `side` pixels, weighted by opacity.
fn average(src: &Image, ctx: &Ctx, (x, y): (f32, f32), side: f32, edge: Edge) -> [f32; 4] {
    let steps = (side / 1.5).ceil().clamp(1.0, 4.0) as i32;
    let mut sum = [0.0f32; 4];
    for j in 0..steps {
        for i in 0..steps {
            let off = |k: i32| ((k as f32 + 0.5) / steps as f32 - 0.5) * side;
            let v = sample_at(src, ctx, (x + off(i), y + off(j)), edge);
            (0..3).for_each(|k| sum[k] += v[k] * v[3]);
            sum[3] += v[3];
        }
    }
    if sum[3] <= 0.0 {
        return [0.0; 4];
    }
    [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3], sum[3] / (steps * steps) as f32]
}

/// `over` laid on `under` with opacity `k`.
fn over(under: [f32; 4], colour: [f32; 4], k: f32) -> [f32; 4] {
    let a = colour[3] * k.clamp(0.0, 1.0);
    let alpha = a + under[3] * (1.0 - a);
    if alpha <= 0.0 {
        return [0.0; 4];
    }
    let v = each(|i| (colour[i] * a + under[i] * under[3] * (1.0 - a)) / alpha);
    [v[0], v[1], v[2], alpha]
}

/// Lightens above 0 and darkens below it.
fn shade(c: [f32; 3], k: f32) -> [f32; 3] {
    c.map(|v| if k >= 0.0 { screen(v, k) } else { v * (1.0 + k.max(-1.0)) })
}

fn rgb(c: [f32; 4]) -> [f32; 3] {
    [c[0], c[1], c[2]]
}

// ---------- filters ----------

fn colour(p: &Parametric, c: [f32; 4]) -> [f32; 3] {
    // A turn of the hue that keeps greys grey.
    let (s, k) = p.n[0].to_radians().sin_cos();
    let third = (1.0 - k) / 3.0;
    let root = s * (1.0f32 / 3.0).sqrt();
    let (a, b, d) = (k + third, third - root, third + root);
    let turned = [c[0] * a + c[1] * b + c[2] * d, c[0] * d + c[1] * a + c[2] * b, c[0] * b + c[1] * d + c[2] * a];
    let l = 0.299 * turned[0] + 0.587 * turned[1] + 0.114 * turned[2];
    let (sat, bright, contrast) = (1.0 + p.pct(1), p.pct(2) * 0.5, p.pct(3));
    let (warm, tint) = (p.pct(4) * 0.18, p.pct(5) * 0.14);
    let push = [warm + tint * 0.5, -tint, -warm + tint * 0.5];
    each(|i| contrast_curve((l + (turned[i] - l) * sat + push[i] * (0.3 + l * 0.7) + bright).clamp(0.0, 1.0), contrast * 0.6))
}

fn chromatic_aberration(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let (w, h) = (ctx.bounds.width() as f32, ctx.bounds.height() as f32);
    let far = w.hypot(h) / 2.0;
    let amount = p.n[0] * 0.4 * unit(ctx.bounds);
    let (dx, dy) = (p.n[1].to_radians().cos(), -p.n[1].to_radians().sin());
    per_pixel(src, out, ctx, |x, y, c| {
        let at = local(ctx, x, y);
        let (ox, oy) = if p.mode == 0 {
            let (rx, ry) = ((at.0 - w / 2.0) / far, (at.1 - h / 2.0) / far);
            let r = rx.hypot(ry).max(1e-5);
            let k = r.powf(p.pct(2) * 3.0) * amount;
            turn(rx / r * k, ry / r * k, p.n[1])
        } else {
            (dx * amount, dy * amount)
        };
        let red = sample_at(src, ctx, (at.0 + ox, at.1 + oy), Edge::Repeat);
        let blue = sample_at(src, ctx, (at.0 - ox, at.1 - oy), Edge::Repeat);
        [red[0], c[1], blue[2]]
    })
}

fn distortion(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let u = unit(ctx.bounds);
    let (amount, scale) = (p.n[0] * 1.6 * u, (p.n[1] * 8.0 * u).max(2.0));
    let octaves = 1 + (p.pct(2) * 4.0).round() as u32;
    let (w, h) = (ctx.bounds.width() as f32, ctx.bounds.height() as f32);
    generate(src, out, ctx, |x, y| {
        let at = local(ctx, x, y);
        let (ox, oy) = match p.mode {
            1 => {
                let wobble = (cloud(at.0 / scale, at.1 / scale, octaves, 3, p.seed) - 0.5) * p.pct(2) * 6.0;
                ((at.1 / scale * std::f32::consts::TAU + wobble).sin() * 0.5, (at.0 / scale * std::f32::consts::TAU + wobble).sin() * 0.5)
            }
            2 => {
                let (rx, ry) = (at.0 - w / 2.0, at.1 - h / 2.0);
                let r = rx.hypot(ry).max(1e-3);
                let k = (r / scale * std::f32::consts::TAU).sin() * 0.5;
                (rx / r * k, ry / r * k)
            }
            _ => {
                let v = |layer| cloud(at.0 / scale, at.1 / scale, octaves, layer, p.seed) - 0.5;
                (v(10) * 2.0, v(40) * 2.0)
            }
        };
        sample_at(src, ctx, (at.0 + ox * amount, at.1 + oy * amount), Edge::Repeat)
    })
}

fn embroidery(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let u = unit(ctx.bounds);
    let (long, thick) = ((p.n[0] * u).max(3.0), (p.n[1] * u).max(1.5));
    let (relief, vary) = (p.pct(3), p.pct(4));
    generate(src, out, ctx, |x, y| {
        let at = local(ctx, x, y);
        let (a, b) = turn(at.0, at.1, p.n[2]);
        let row = (b / thick).floor();
        let shift = hash01(row as i32, 5, 1, p.seed) * long;
        let stitch = ((a + shift) / long).floor();
        // Each stitch is one thread in the colour of the picture under its middle.
        let mid = ((stitch + 0.5) * long - shift, (row + 0.5) * thick);
        let mut c = average(src, ctx, turn(mid.0, mid.1, -p.n[2]), thick, Edge::Repeat);
        let (across, along) = ((b / thick - row) * 2.0 - 1.0, ((a + shift) / long - stitch) * 2.0 - 1.0);
        let round = (1.0 - across * across).max(0.0).sqrt();
        let end = smoothstep(0.0, 0.35, 1.0 - along.abs());
        let twist = ((a / thick * 1.4 + across * 1.2) * std::f32::consts::TAU).sin() * 0.10;
        let own = (hash01(row as i32, stitch as i32, 2, p.seed) - 0.5) * vary * 0.5;
        let light = (round * end * 1.05 - 0.72 - across * 0.18 + twist * round) * relief + own;
        let v = shade(rgb(c), light * 0.8);
        (0..3).for_each(|i| c[i] = v[i]);
        c
    })
}

fn emboss(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let u = unit(ctx.bounds);
    let grey = photo::Grey::of(src, out, ctx, p.n[2] * 0.12 * u, (p.n[0] * 0.1 * u).ceil() as i32 + 2);
    let step = (p.n[0] * 0.06 * u).max(1.0);
    let (dx, dy) = (p.n[1].to_radians().cos() * step, -p.n[1].to_radians().sin() * step);
    per_pixel(src, out, ctx, |x, y, c| {
        let k = (grey.near(x as f32 - dx, y as f32 - dy) - grey.near(x as f32 + dx, y as f32 + dy)) * -(0.8 + p.pct(0) * 3.0);
        let lit = shade(rgb(c), k.clamp(-0.9, 0.9));
        each(|i| lerp((0.5 + k * 0.5).clamp(0.0, 1.0), lit[i], p.pct(3)))
    })
}

fn glass(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let u = unit(ctx.bounds);
    let size = (p.n[0] * 4.0 * u).max(2.0);
    let bend = p.pct(1);
    let frost = p.pct(2) * 24.0 * u;
    generate(src, out, ctx, |x, y| {
        let at = local(ctx, x, y);
        // Where in its rib, block or bubble the pixel lies, −1 to 1, and how much light the glass catches there.
        let (lx, ly, light) = match p.mode {
            0 => {
                let f = (at.0 / size).fract() * 2.0 - 1.0;
                (f, 0.0, (1.0 - (f + 0.55).abs() * 6.0).max(0.0) - smoothstep(0.75, 1.0, f) * 0.6)
            }
            1 => {
                let (f, g) = ((at.0 / size).fract() * 2.0 - 1.0, (at.1 / size).fract() * 2.0 - 1.0);
                let edge = f.abs().max(g.abs());
                (f * f.abs(), g * g.abs(), smoothstep(0.8, 1.0, edge) * if f + g < 0.0 { 0.8 } else { -0.7 })
            }
            2 => bubble(at, size, p.seed),
            _ => {
                let v = |layer| cloud(at.0 / size * 3.0, at.1 / size * 3.0, 3, layer, p.seed) * 2.0 - 1.0;
                (v(3), v(23), v(43) * 0.25)
            }
        };
        let to = (at.0 + lx * bend * size * 1.4, at.1 + ly * bend * size * 1.4);
        let mut sum = [0.0f32; 4];
        let taps = if frost > 0.3 { 10u8 } else { 1 };
        for i in 0..taps as u32 {
            let j = |c| if taps == 1 { 0.0 } else { (hash01(x, y, 60 + i * 2 + c, p.seed) * 2.0 - 1.0) * frost };
            let v = sample_at(src, ctx, (to.0 + j(0), to.1 + j(1)), Edge::Repeat);
            (0..4).for_each(|k| sum[k] += v[k] / f32::from(taps));
        }
        let v = shade(rgb(sum), light * p.pct(3) * 0.7);
        [v[0], v[1], v[2], sum[3]]
    })
}

/// The nearest round drop: the pixel's place in it and its light.
fn bubble(at: (f32, f32), size: f32, seed: u32) -> (f32, f32, f32) {
    let (cx, cy) = ((at.0 / size).floor() as i32, (at.1 / size).floor() as i32);
    let mut best = (0.0, 0.0, 9.0f32);
    for (i, j) in (-1..=1).flat_map(|j| (-1..=1).map(move |i| (i, j))) {
        let (gx, gy) = (cx + i, cy + j);
        let mid = (gx as f32 + 0.2 + 0.6 * hash01(gx, gy, 1, seed), gy as f32 + 0.2 + 0.6 * hash01(gx, gy, 2, seed));
        let r = 0.28 + 0.34 * hash01(gx, gy, 3, seed);
        let (dx, dy) = ((at.0 / size - mid.0) / r, (at.1 / size - mid.1) / r);
        let d = dx.hypot(dy);
        if d < best.2 {
            best = (dx, dy, d);
        }
    }
    let (dx, dy, d) = best;
    if d >= 1.0 {
        return (0.0, 0.0, 0.0);
    }
    let spot = (1.0 - (dx + 0.4).hypot(dy + 0.45) * 4.0).max(0.0);
    (-dx * d * 0.7, -dy * d * 0.7, spot + smoothstep(0.6, 1.0, d) * (dx + dy) * 0.45)
}

fn block_glitch(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let u = unit(ctx.bounds);
    let size = (p.n[1] * 2.0 * u).max(2.0);
    let split = p.n[2] * 0.6 * u;
    generate(src, out, ctx, |x, y| {
        let at = local(ctx, x, y);
        let (mut off, mut swap) = (0.0f32, false);
        for (layer, k) in [(0u32, 1.0f32), (1, 2.7)] {
            let row = (at.1 / (size * k)).floor() as i32;
            // Blocks in a row differ in width, so they don't form columns.
            let wide = size * k * (1.5 + 5.0 * hash01(row, 1, layer, p.seed));
            let col = (at.0 / wide + hash01(row, 2, layer, p.seed)).floor() as i32;
            let hit = hash01(col, row, 10 + layer, p.seed);
            if hit < p.pct(0) * 0.45 {
                off += (hash01(col, row, 20 + layer, p.seed) * 2.0 - 1.0) * size * 4.0;
                swap |= hit < p.pct(0) * 0.10;
            }
        }
        let base = sample_at(src, ctx, (at.0 + off, at.1), Edge::Wrap);
        let part = |d: f32, i: usize| sample_at(src, ctx, (at.0 + off + d, at.1), Edge::Wrap)[i];
        let mut c = [part(split, 0), base[1], part(-split, 2)];
        if swap {
            c = [c[2], c[0], 1.0 - c[1]];
        }
        let cell = u.max(1.0);
        let grain = (hash01((at.0 / cell / 3.0) as i32, (at.1 / cell) as i32, 30, p.seed) - 0.5) * p.pct(3) * 0.7;
        let line = if ((at.1 / (2.0 * cell)) as i32) % 2 == 0 { 1.0 - p.pct(4) * 0.5 } else { 1.0 };
        c = c.map(|v| ((v + grain) * line).clamp(0.0, 1.0));
        [c[0], c[1], c[2], base[3]]
    })
}

/// How much of a halftone cell's point `(f, g)` (−0.5 to 0.5) ink of strength `ink` covers.
fn dot(mode: u8, (f, g): (f32, f32), ink: f32, soft: f32) -> f32 {
    let (d, r) = match mode {
        1 => (g.abs(), ink * 0.5),
        2 => (f.abs() + g.abs(), if ink < 0.5 { (ink * 0.5).sqrt() } else { 1.0 - ((1.0 - ink) * 0.5).sqrt() }),
        _ => (f.hypot(g), ink.sqrt() * 0.72),
    };
    if ink <= 0.004 { 0.0 } else { 1.0 - smoothstep(r - soft, r + soft, d) }
}

fn halftone(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let cell = (p.n[0] * u32_scale(ctx)).max(2.0);
    let soft = (0.6 / cell + p.pct(2) * 0.25).max(0.01);
    // The ink one screen at `angle` puts on the pixel; `of` is how much ink a colour asks for.
    let screen_at = |at: (f32, f32), angle: f32, of: &dyn Fn([f32; 4]) -> f32| {
        let (a, b) = turn(at.0, at.1, angle);
        let (i, j) = ((a / cell).floor(), (b / cell).floor());
        let mid = turn((i + 0.5) * cell, (j + 0.5) * cell, -angle);
        let c = average(src, ctx, mid, cell * 0.8, Edge::Repeat);
        dot(if p.mode == 3 { 0 } else { p.mode }, (a / cell - i - 0.5, b / cell - j - 0.5), of(c), soft)
    };
    let tone = |v: f32| contrast_curve(v.clamp(0.0, 1.0), p.pct(3));
    per_pixel(src, out, ctx, |x, y, _| {
        let at = local(ctx, x, y);
        if p.mode < 3 {
            let k = screen_at(at, p.n[1], &|c| 1.0 - tone(luma(c)));
            return each(|i| lerp(p.c[1][i], p.c[0][i], k));
        }
        let black = |c: [f32; 4]| 1.0 - c[0].max(c[1]).max(c[2]);
        let mut paper = rgb(p.c[1]);
        for (i, turn) in [15.0, 75.0, 0.0].into_iter().enumerate() {
            let k = screen_at(at, p.n[1] + turn, &|c| 1.0 - tone(c[i] + black(c) * 0.6));
            paper[i] *= 1.0 - k * 0.95;
            paper[(i + 1) % 3] *= 1.0 - k * 0.08;
        }
        let k = screen_at(at, p.n[1] + 45.0, &|c| 1.0 - tone(1.0 - black(c).powf(1.6)));
        paper.map(|v| v * (1.0 - k * 0.92))
    })
}

/// Half a cell unit: halftone sizes are in fives of a thousandth.
fn u32_scale(ctx: &Ctx) -> f32 {
    unit(ctx.bounds)
}

fn hologram(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let u = unit(ctx.bounds);
    let scale = (p.n[1] * 12.0 * u).max(2.0);
    let (strength, lines) = (p.pct(0), p.pct(3));
    per_pixel(src, out, ctx, |x, y, c| {
        let at = local(ctx, x, y);
        let l = luma(c);
        let stripe = 0.5 + 0.5 * (at.1 / (3.0 * u).max(1.5) * std::f32::consts::PI).sin();
        let glint = {
            let s = (5.0 * u).max(1.0);
            let h = hash01((at.0 / s) as i32, (at.1 / s) as i32, 7, p.seed);
            if h > 1.0 - p.pct(4) * 0.05 { (h * 977.0).fract() } else { 0.0 }
        };
        let v = if p.mode == 0 {
            let along = turn(at.0, at.1, -p.n[2]).0 / scale;
            let phase = along + l * 1.1 + cloud(at.0 / scale * 1.3, at.1 / scale * 1.3, 3, 9, p.seed) * 1.6;
            let band = each(|i| 0.62 + 0.38 * ((phase + i as f32 / 3.0) * std::f32::consts::TAU).cos());
            // The foil takes the picture's light and dark, and shines where the bands catch the light.
            let shine = (phase * 2.0 * std::f32::consts::TAU).cos().max(0.0).powi(4) * 0.35;
            each(|i| screen(band[i] * (0.18 + 0.9 * l) * p.c[0][i].max(0.35), shine))
        } else {
            let flicker = 0.85 + 0.3 * noise(at.1 / (14.0 * u).max(1.0), 0.5, 3, p.seed);
            each(|i| (p.c[0][i] * (0.08 + l * 1.25) * flicker + l.powi(4) * 0.5).clamp(0.0, 1.0))
        };
        each(|i| screen(lerp(c[i], v[i] * (1.0 - lines * 0.55 * stripe), strength), glint * strength))
    })
}

/// A painterly average: of eight wedges around the pixel, the calmest decide its colour, so edges stay.
fn oil_paint(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    const WEDGES: usize = 8;
    const SPOTS: [(f32, f32); 7] = [(0.0, 0.0), (0.4, -0.2), (0.4, 0.2), (0.75, 0.0), (1.0, -0.35), (1.0, 0.0), (1.0, 0.35)];
    let u = unit(ctx.bounds);
    let r = (p.n[0] * u).max(1.0);
    let sharp = 2.0 + p.pct(2) * 5.0;
    let spots: Vec<[(i32, i32); SPOTS.len()]> = (0..WEDGES)
        .map(|w| {
            SPOTS.map(|(ring, spread)| {
                let a = (w as f32 + spread) / WEDGES as f32 * std::f32::consts::TAU;
                ((a.cos() * r * ring).round() as i32, (a.sin() * r * ring).round() as i32)
            })
        })
        .collect();
    let (x1, y1) = (src.rect.x1 - 1, src.rect.y1 - 1);
    // The way the brush goes is read from the picture's broad shapes.
    let step = (r * 0.7).max(1.0);
    let shapes = photo::Grey::of(src, out, ctx, r * 0.9, step.ceil() as i32 + 2);
    generate(src, out, ctx, |x, y| {
        let at = local(ctx, x, y);
        let (mut sum, mut weight) = ([0.0f32; 4], 0.0f32);
        for wedge in &spots {
            let (mut m, mut sq) = ([0.0f32; 4], 0.0f32);
            for (dx, dy) in wedge {
                let v = rgba(ctx, src.px((x + dx).clamp(src.rect.x0, x1), (y + dy).clamp(src.rect.y0, y1)));
                (0..4).for_each(|i| m[i] += v[i] / SPOTS.len() as f32);
                sq += luma(v) * luma(v) / SPOTS.len() as f32;
            }
            let l = luma(m);
            let dev = (sq - l * l).max(0.0).sqrt();
            let k = 1.0 / (1.0 + (dev * 40.0).powf(sharp));
            (0..4).for_each(|i| sum[i] += m[i] * k);
            weight += k;
        }
        let c = sum.map(|v| v / weight.max(1e-9));
        // Bristle marks run along the edges, which lie across the way the light changes, and wander where it is even.
        let (fx, fy) = (x as f32, y as f32);
        let (gx, gy) = (shapes.near(fx + step, fy) - shapes.near(fx - step, fy), shapes.near(fx, fy + step) - shapes.near(fx, fy - step));
        let own = cloud(at.0 / (r * 22.0), at.1 / (r * 22.0), 2, 11, p.seed) * 7.0;
        let len = gx.hypot(gy).max(1e-6);
        let sure = smoothstep(0.02, 0.10, len);
        // Doubled angles: a stroke has no front end.
        let (ex, ey) = ((gy * gy - gx * gx) / (len * len), -2.0 * gx * gy / (len * len));
        let turned = 0.5 * lerp((own * 2.0).sin(), ey, sure).atan2(lerp((own * 2.0).cos(), ex, sure));
        let (a, b) = (at.0 * turned.cos() + at.1 * turned.sin(), -at.0 * turned.sin() + at.1 * turned.cos());
        let bristle = |shift: f32| noise(a / (r * 4.0), b / (r * 0.4).max(1.2) + shift, 5, p.seed);
        let v = shade(rgb(c), (bristle(0.0) - bristle(0.6)) * p.pct(1) * 0.45);
        [v[0], v[1], v[2], c[3]]
    })
}

fn pattern(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let (w, h) = (ctx.bounds.width() as f32, ctx.bounds.height() as f32);
    let k = p.pct(0).max(0.02);
    let (tw, th) = (w * k, h * k);
    let vary = p.pct(3);
    // Tiles that are turned or moved reach into the cells around theirs.
    let around = i32::from(p.mode == 3 || vary > 0.0 || p.n[2] != 0.0);
    // Where a point given in tiles lies on the tile of a cell (0 to 1 across), and how large that tile is.
    let on = |across: f32, down: f32, ci: i32, ri: i32| {
        let any = |c| hash01(ci, ri, c, p.seed) * 2.0 - 1.0;
        let loose = if p.mode == 3 { 0.35 } else { 0.0 };
        let push = if p.mode == 1 && ri.rem_euclid(2) == 1 { 0.5 } else { 0.0 };
        let (fx, fy) = (across + push - ci as f32 - 0.5 + any(1) * loose, down - ri as f32 - 0.5 + any(2) * loose);
        let (mut fx, mut fy) = turn(fx * tw, fy * th, p.n[2] + any(3) * vary * 90.0);
        let grow = (1.0 - p.pct(1) * 0.8) * (1.0 - vary * 0.5 * (any(4) * 0.5 + 0.5));
        if p.mode == 2 {
            fx *= if ci.rem_euclid(2) == 0 { 1.0 } else { -1.0 };
            fy *= if ri.rem_euclid(2) == 0 { 1.0 } else { -1.0 };
        }
        let at = (fx / (tw * grow) + 0.5, fy / (th * grow) + 0.5);
        ((0.0..1.0).contains(&at.0) && (0.0..1.0).contains(&at.1)).then_some((at, grow))
    };
    generate(src, out, ctx, |x, y| {
        let at = local(ctx, x, y);
        let (across, down) = (at.0 / tw, at.1 / th);
        let row = down.floor() as i32;
        let mut c = p.c[0];
        for ri in row - around..=row + around {
            let push = if p.mode == 1 && ri.rem_euclid(2) == 1 { 0.5 } else { 0.0 };
            let col = (across + push).floor() as i32;
            for ci in col - around..=col + around {
                if let Some(((sx, sy), grow)) = on(across, down, ci, ri) {
                    c = over(c, average(src, ctx, (sx * w, sy * h), 1.0 / (k * grow), Edge::Repeat), 1.0);
                }
            }
        }
        c
    })
}

fn pixelate(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let size = (p.n[0] * 2.0 * unit(ctx.bounds)).max(2.0);
    let full = 1.0 - p.pct(1) * 0.8;
    generate(src, out, ctx, |x, y| {
        let at = local(ctx, x, y);
        let (i, j) = ((at.0 / size).floor(), (at.1 / size).floor());
        let (mut mid, mut f, mut g) = (((i + 0.5) * size, (j + 0.5) * size), at.0 / size - i - 0.5, at.1 / size - j - 0.5);
        // How far out the pixel is in its shape: 1 on the edge.
        let d = match p.mode {
            1 => f.hypot(g) * 2.0,
            2 => {
                let r = f64::from(size) / 1.75;
                let ((hx, hy), _) = hex_cell(f64::from(at.0), f64::from(at.1), r);
                mid = (hx as f32, hy as f32);
                (f, g) = ((at.0 - mid.0) / r as f32, (at.1 - mid.1) / r as f32);
                (f.abs() / 0.866).max((f.abs() * 0.5 + g.abs() * 0.866) / 0.866)
            }
            3 => {
                let (a, b) = turn(at.0, at.1, 45.0);
                let (i, j) = ((a / size).floor() + 0.5, (b / size).floor() + 0.5);
                mid = turn(i * size, j * size, -45.0);
                (a / size - i).abs().max((b / size - j).abs()) * 2.0
            }
            4 => {
                // Each square is cut into four triangles meeting in its middle.
                let (side, along) = if f.abs() > g.abs() { ((f.signum(), 0.0), f.abs()) } else { ((0.0, g.signum()), g.abs()) };
                mid = (mid.0 + side.0 * size * 0.33, mid.1 + side.1 * size * 0.33);
                (along * 2.0).max(1.0 - (f.abs() - g.abs()).abs() * 2.0 * 0.999)
            }
            _ => f.abs().max(g.abs()) * 2.0,
        };
        let c = average(src, ctx, mid, size * 0.8, Edge::Repeat);
        if p.mode != 1 && full >= 0.999 {
            return c;
        }
        let soft = 1.5 / size;
        over(p.c[0], c, 1.0 - smoothstep(full - soft, full + soft, d))
    })
}

fn spherify(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let (w, h) = (ctx.bounds.width() as f32, ctx.bounds.height() as f32);
    let r = (p.pct(0) * w.min(h) / 2.0).max(1.0);
    let mid = (w * p.n[3], h * p.n[4]);
    generate(src, out, ctx, |x, y| {
        let at = local(ctx, x, y);
        let (dx, dy) = ((at.0 - mid.0) / r, (at.1 - mid.1) / r);
        let d = dx.hypot(dy);
        let own = sample_at(src, ctx, at, Edge::Repeat);
        if d >= 1.0 {
            return own;
        }
        let bent = if p.n[1] >= 0.0 { d.asin() / std::f32::consts::FRAC_PI_2 } else { (d * std::f32::consts::FRAC_PI_2).sin() };
        let k = if d > 1e-4 { lerp(d, bent, p.pct(1).abs()) / d } else { lerp(1.0, bent.max(1e-4) / d.max(1e-4), p.pct(1).abs()) };
        let c = sample_at(src, ctx, (mid.0 + dx * k * r, mid.1 + dy * k * r), Edge::Repeat);
        // Lit from the upper left, as a ball is.
        let z = (1.0 - d * d).max(0.0).sqrt();
        let lit = (-dx * 0.45 - dy * 0.55 + z * 0.7).max(0.0);
        let spot = (-dx * 0.36 - dy * 0.44 + z * 0.82).max(0.0).powi(30);
        let v = shade(rgb(c), ((lit - 0.62) * 0.9 + spot * 0.7) * p.pct(2));
        let edge = 1.0 - smoothstep(1.0 - 1.5 / r, 1.0, d);
        [lerp(own[0], v[0], edge), lerp(own[1], v[1], edge), lerp(own[2], v[2], edge), lerp(own[3], c[3], edge)]
    })
}

/// The sticker's longest border and shadow offset, in units per percent.
const STICKER_BORDER: f32 = 0.6;
const STICKER_DISTANCE: f32 = 0.4;

fn sticker(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let u = unit(ctx.bounds);
    let border = p.n[0] * STICKER_BORDER * u;
    let (off, blur) = (p.n[2] * STICKER_DISTANCE * u, (p.n[2] * 0.12 + 3.0) * u);
    let win = out.inflate((border + off + blur * 3.0).ceil() as i32 + 3).intersect(&src.rect);
    let shape = photo::Grey { rect: win, data: grown(src, ctx, win, border) };
    let mut soft = photo::Grey { rect: win, data: shape.data.clone() };
    soft.blur(blur);
    let (gx, gy) = (ctx.bounds.width() as f32, ctx.bounds.height() as f32);
    generate(src, out, ctx, |x, y| {
        let c = rgba(ctx, src.px(x, y));
        let shadow = [0.0, 0.0, 0.0, soft.near(x as f32 - off * 0.7, y as f32 - off) * p.pct(1) * 0.75];
        let paper = p.c[0];
        let at = local(ctx, x, y);
        // A wide band of light across the sticker, as on vinyl.
        let band = ((at.0 / gx + at.1 / gy) * 2.3 + 0.2).fract();
        let gloss = smoothstep(0.30, 0.42, band) * (1.0 - smoothstep(0.50, 0.62, band)) * p.pct(3) * 0.35;
        let mut v = over(shadow, paper, shape.near(x as f32, y as f32));
        v = over(v, c, 1.0);
        let lit = shade(rgb(v), gloss * shape.near(x as f32, y as f32));
        [lit[0], lit[1], lit[2], v[3]]
    })
}

/// The picture's opacity within `win`, grown outwards by `by` pixels with a smooth edge.
fn grown(src: &Image, ctx: &Ctx, win: Rect, by: f32) -> Vec<f32> {
    let (w, h) = (win.width() as usize, win.height() as usize);
    let far = (by + 2.0) * (by + 2.0);
    let mut d: Vec<f32> = Vec::with_capacity(w * h);
    for y in win.y0..win.y1 {
        d.extend((win.x0..win.x1).map(|x| if rgba(ctx, src.px(x, y))[3] > 0.5 { 0.0 } else { far }));
    }
    // Squared distances, first along the rows, then the columns; `by` bounds how far either looks.
    let reach = by.ceil() as usize + 2;
    let pass = |line: &[f32]| -> Vec<f32> {
        (0..line.len())
            .map(|i| {
                let (a, b) = (i.saturating_sub(reach), (i + reach + 1).min(line.len()));
                line[a..b].iter().enumerate().fold(far, |m, (j, v)| if *v >= m { m } else { m.min(v + ((a + j) as f32 - i as f32).powi(2)) })
            })
            .collect()
    };
    for row in d.chunks_exact_mut(w.max(1)) {
        let done = pass(row);
        row.copy_from_slice(&done);
    }
    for x in 0..w {
        let line: Vec<f32> = (0..h).map(|y| d[y * w + x]).collect();
        for (y, v) in pass(&line).into_iter().enumerate() {
            d[y * w + x] = v;
        }
    }
    d.into_iter().map(|v| (by + 0.5 - v.sqrt()).clamp(0.0, 1.0)).collect()
}

fn symmetry(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let mid = (ctx.bounds.width() as f32 * p.n[1], ctx.bounds.height() as f32 * p.n[2]);
    generate(src, out, ctx, |x, y| {
        let at = local(ctx, x, y);
        let (mut a, mut b) = turn(at.0 - mid.0, at.1 - mid.1, p.n[0]);
        match p.mode {
            0 => a = -a.abs(),
            1 => a = a.abs(),
            _ => (a, b) = (-a.abs(), -b.abs()),
        }
        let (a, b) = turn(a, b, -p.n[0]);
        let (sx, sy) = crate::creative::mirrored(ctx.bounds, ctx.bounds.x0 as f32 + mid.0 + a, ctx.bounds.y0 as f32 + mid.1 + b);
        sample(src, ctx, sx, sy, Edge::Repeat)
    })
}

/// The corners' darkness at `(x, y)`, for the old-photo filters.
fn corners(ctx: &Ctx, x: i32, y: i32) -> f32 {
    vignette_at(ctx.bounds, x, y, 0.35, 0.7, 0.2)
}

#[cfg(test)]
#[path = "parametric_tests.rs"]
mod parametric_tests;
