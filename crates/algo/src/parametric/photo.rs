//! The photo tools: haze and glare, blemishes, lights, glow, the camera's angle and tone.

use photocraft_geom::Rect;

use super::{Parametric, average, local, rgb, unit};
use crate::Ctx;
use crate::creative::{contrast_curve, each, generate, highlights, lerp, luma, mirrored, per_pixel, sample, screen};
use crate::fxutil::{box_blur_n, gauss_blur_n, rgba, smoothstep};
use crate::image::{Edge, Image};

/// A plane of one number per pixel.
pub(super) struct Grey {
    pub rect: Rect,
    pub data: Vec<f32>,
}

impl Grey {
    /// `f` of every pixel within `reach` of `out`.
    fn map(src: &Image, out: Rect, ctx: &Ctx, reach: i32, f: impl Fn([f32; 4]) -> f32) -> Self {
        let rect = out.inflate(reach).intersect(&src.rect);
        let data = (rect.y0..rect.y1).flat_map(|y| (rect.x0..rect.x1).map(move |x| (x, y))).map(|(x, y)| f(rgba(ctx, src.px(x, y)))).collect();
        Self { rect, data }
    }

    /// The picture's brightness blurred by `sigma`, readable up to `reach` pixels outside `out`.
    pub fn of(src: &Image, out: Rect, ctx: &Ctx, sigma: f32, reach: i32) -> Self {
        let mut g = Self::map(src, out, ctx, reach + (sigma * 3.0).ceil() as i32 + 2, luma);
        g.blur(sigma);
        g
    }

    pub fn blur(&mut self, sigma: f32) {
        gauss_blur_n(&mut self.data, self.rect.width() as usize, self.rect.height() as usize, 1, sigma);
    }

    /// The value at `(x, y)`, counted in whole pixels, blended between neighbours; the edges repeat.
    pub fn near(&self, x: f32, y: f32) -> f32 {
        let (w, h) = (self.rect.width() as i32, self.rect.height() as i32);
        if w <= 0 || h <= 0 {
            return 0.0;
        }
        let (x, y) = ((x - self.rect.x0 as f32).clamp(0.0, (w - 1) as f32), (y - self.rect.y0 as f32).clamp(0.0, (h - 1) as f32));
        let (i, j) = (x as i32, y as i32);
        let at = |i: i32, j: i32| self.data[(j.min(h - 1) * w + i.min(w - 1)) as usize];
        let (fx, fy) = (x - i as f32, y - j as f32);
        lerp(lerp(at(i, j), at(i + 1, j), fx), lerp(at(i, j + 1), at(i + 1, j + 1), fx), fy)
    }

    fn zip(&self, other: &Self, f: impl Fn(f32, f32) -> f32) -> Self {
        Self { rect: self.rect, data: self.data.iter().zip(&other.data).map(|(a, b)| f(*a, *b)).collect() }
    }
}

/// Adds light without passing white: nothing added leaves the value as it is.
fn add_light(v: f32, light: f32) -> f32 {
    let room = (1.0 - v).max(1e-3);
    if light <= 0.0 { v } else { v + room * (1.0 - (-light / room).exp()) }
}

// ---------- tone ----------

pub(super) fn light(p: &Parametric, c: [f32; 4]) -> [f32; 3] {
    let gain = 2f32.powf(p.n[0] / 2.2);
    let v = each(|i| c[i] * gain);
    let l = luma([v[0], v[1], v[2], 1.0]);
    let mut t = contrast_curve(l, p.pct(1) * 0.45);
    // Each slider moves its own part of the range and fades out towards the others.
    let part = |mid: f32, wide: f32| (1.0 - ((l - mid) / wide).powi(2)).max(0.0).powi(2);
    // Together they stay under a slope of one, so darker tones never pass lighter ones.
    t += p.pct(2) * 0.14 * part(0.75, 0.5) + p.pct(3) * 0.14 * part(0.25, 0.5);
    t += p.pct(4) * 0.18 * smoothstep(0.55, 1.0, l) + p.pct(5) * 0.15 * (1.0 - smoothstep(0.0, 0.45, l));
    let t = t.clamp(0.0, 1.0);
    if l < 1e-3 {
        return [t; 3];
    }
    // Scaling keeps the hue; near white it would clip, so the rest is added evenly.
    let k = t / l;
    let top = v[0].max(v[1]).max(v[2]) * k;
    let ease = if top > 1.0 { ((1.0 - t) / (top - t).max(1e-4)).clamp(0.0, 1.0) } else { 1.0 };
    each(|i| (t + (v[i] * k - t) * ease).clamp(0.0, 1.0))
}

pub(super) fn colour_vibrance(p: &Parametric, c: [f32; 4]) -> [f32; 3] {
    let (warm, tint) = (p.pct(0) * 0.20, p.pct(1) * 0.16);
    let l0 = luma(c);
    let push = [warm + tint * 0.5, -tint * 0.8, -warm + tint * 0.5];
    let v = each(|i| c[i] * (1.0 + push[i]));
    // A shift of colour, not of brightness.
    let l1 = 0.299 * v[0] + 0.587 * v[1] + 0.114 * v[2];
    let v = each(|i| v[i] * l0 / l1.max(1e-4));
    let (hi, lo) = (v[0].max(v[1]).max(v[2]), v[0].min(v[1]).min(v[2]));
    let sat = (hi - lo) / hi.max(1e-4);
    // Vibrance leaves strong colours and skin mostly alone.
    let skin = if v[0] > v[1] && v[1] > v[2] { 0.45 } else { 0.0 };
    let k = 1.0 + p.pct(3) + p.pct(2) * (1.0 - sat).max(0.0) * (1.0 - skin) * 1.2;
    each(|i| (l0 + (v[i] - l0) * k.max(0.0)).clamp(0.0, 1.0))
}

// ---------- glow ----------

const GLOW_STEPS: usize = 48;

/// How far a glow reads, in thousandths of the shorter side.
pub(super) fn glow_reach(p: &Parametric) -> f32 {
    if p.mode == 0 { p.n[1] * 2.2 + 6.0 } else { p.n[1] * 5.0 + 6.0 }
}

pub(super) fn glow(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let u = unit(ctx.bounds);
    let tint = [1.0 + p.pct(3) * 0.35, 1.0, 1.0 - p.pct(3) * 0.45];
    let spread = p.n[1] * 5.0 * u;
    let (dx, dy) = (p.n[4].to_radians().cos(), -p.n[4].to_radians().sin());
    let area = if p.mode == 0 { out } else { out.inflate(spread.ceil() as i32 + 1) };
    let wide = highlights(src, area, ctx, if p.mode == 0 { p.n[1] * 0.7 * u } else { 0.8 * u }, p.pct(2));
    let tight = highlights(src, out, ctx, p.n[1] * 0.18 * u, p.pct(2));
    per_pixel(src, out, ctx, |x, y, c| {
        let mut g = if p.mode == 0 { each(|i| wide.at(x, y)[i] * 0.75 + tight.at(x, y)[i] * 0.45) } else { [0.0; 3] };
        if p.mode > 0 {
            let mut weight = 0.0;
            for i in 0..GLOW_STEPS {
                let t = i as f32 / GLOW_STEPS as f32;
                let fall = (1.0 - t) * (1.0 - t);
                for side in if p.mode == 1 { &[1.0f32][..] } else { &[1.0, -1.0] } {
                    let v = wide.at((x as f32 - dx * side * t * spread).round() as i32, (y as f32 - dy * side * t * spread).round() as i32);
                    (0..3).for_each(|k| g[k] += v[k] * fall);
                }
                weight += fall;
            }
            // A trail spreads the light thin, so it is a little brighter than an even share.
            let share = if p.mode == 1 { 1.3 } else { 0.65 };
            g = g.map(|v| v / weight * share);
        }
        each(|i| screen(c[i], g[i] * tint[i] * p.pct(0) * 1.4))
    })
}

// ---------- haze, smoke and glare ----------

/// The longer side of the small copy the haze is measured on.
const HAZE_SIDE: i32 = 420;

/// Haze lifts the darkest of the three colours everywhere, more with distance (He, Sun and Tang, "Single Image Haze
/// Removal Using Dark Channel Prior", CVPR 2009). It is measured on a small copy, and carried to the full picture
/// along its edges as their "Fast Guided Filter" (2015) does.
struct Haze {
    w: usize,
    h: usize,
    /// Pixels of the picture per pixel of the small copy.
    step: f32,
    air: [f32; 3],
    /// How much of the scene shows through, as `a · brightness + b` around each point.
    a: Vec<f32>,
    b: Vec<f32>,
    glare: Vec<f32>,
}

/// The lowest value within `r` of each point.
fn lowest(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut rows = vec![0.0f32; v.len()];
    for (from, to) in v.chunks_exact(w).zip(rows.chunks_exact_mut(w)) {
        for (x, out) in to.iter_mut().enumerate() {
            *out = from[x.saturating_sub(r)..(x + r + 1).min(w)].iter().copied().fold(f32::MAX, f32::min);
        }
    }
    let mut done = vec![0.0f32; v.len()];
    for y in 0..h {
        for x in 0..w {
            done[y * w + x] = (y.saturating_sub(r)..(y + r + 1).min(h)).map(|j| rows[j * w + x]).fold(f32::MAX, f32::min);
        }
    }
    done
}

/// `(a, b)` so that `a · guide + b` follows `v` but keeps the guide's edges.
fn guided(guide: &[f32], v: &[f32], w: usize, h: usize, r: usize) -> (Vec<f32>, Vec<f32>) {
    let mean = |it: Vec<f32>| {
        let mut it = it;
        box_blur_n(&mut it, w, h, 1, r.min(w.min(h).saturating_sub(1) / 2).max(1));
        it
    };
    let (mg, mv) = (mean(guide.to_vec()), mean(v.to_vec()));
    let gg = mean(guide.iter().map(|g| g * g).collect());
    let gv = mean(guide.iter().zip(v).map(|(g, v)| g * v).collect());
    let a: Vec<f32> = (0..v.len()).map(|i| (gv[i] - mg[i] * mv[i]) / (gg[i] - mg[i] * mg[i] + 1e-3)).collect();
    let b: Vec<f32> = (0..v.len()).map(|i| mv[i] - a[i] * mg[i]).collect();
    (mean(a), mean(b))
}

impl Haze {
    fn measure(p: &Parametric, src: &Image, ctx: &Ctx) -> Option<Self> {
        let (bw, bh) = (ctx.bounds.width() as i32, ctx.bounds.height() as i32);
        if bw < 4 || bh < 4 {
            return None;
        }
        let step = (bw.max(bh) as f32 / HAZE_SIDE as f32).max(1.0);
        let (w, h) = (((bw as f32 / step) as usize).max(2), ((bh as f32 / step) as usize).max(2));
        let small: Vec<[f32; 3]> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| rgb(average(src, ctx, ((x as f32 + 0.5) * step, (y as f32 + 0.5) * step), step, Edge::Repeat)))
            .collect();
        let dark = |v: &[[f32; 3]], r: usize| lowest(&v.iter().map(|c| c[0].min(c[1]).min(c[2])).collect::<Vec<_>>(), w, h, r);
        let side = w.min(h) as f32;
        let far = dark(&small, (side * 0.03).max(1.0) as usize);
        // The colour of the haze itself: the picture where the haze is thickest.
        let mut order: Vec<usize> = (0..far.len()).collect();
        order.sort_by(|a, b| far[*b].total_cmp(&far[*a]));
        let top = (order.len() / 200).max(1);
        let air = each(|i| (order[..top].iter().map(|k| small[*k][i]).sum::<f32>() / top as f32).max(0.35));
        let ratio = |v: &[[f32; 3]]| -> Vec<[f32; 3]> { v.iter().map(|c| each(|i| c[i] / air[i])).collect() };
        let keep = p.pct(3);
        let clear = |v: &[[f32; 3]], r: usize, amount: f32| -> Vec<f32> {
            dark(&ratio(v), r)
                .iter()
                .map(|d| {
                    // Where nothing but haze (or sky) shows, there is no scene to bring back.
                    let sky = smoothstep(0.80, 0.98, *d) * keep;
                    lerp((1.0 - d.min(1.0) * amount * 0.95).max(0.14), 1.0, sky * 0.75)
                })
                .collect()
        };
        let fog = clear(&small, (side * 0.03).max(1.0) as usize, p.pct(0));
        let thinned: Vec<[f32; 3]> = small.iter().zip(&fog).map(|(c, t)| each(|i| ((c[i] - air[i]) / t + air[i]).clamp(0.0, 1.0))).collect();
        let smoke = clear(&thinned, (side * 0.008).max(1.0) as usize, p.pct(1) * 0.7);
        let through: Vec<f32> = fog.iter().zip(&smoke).map(|(a, b)| a * b).collect();
        let guide: Vec<f32> = small.iter().map(|c| luma([c[0], c[1], c[2], 1.0])).collect();
        let (a, b) = guided(&guide, &through, w, h, (side * 0.06).max(2.0) as usize);
        // Glare spreads far from what causes it.
        let mut glare: Vec<f32> = guide.iter().map(|l| smoothstep(0.82, 1.0, *l)).collect();
        gauss_blur_n(&mut glare, w, h, 1, side * 0.10);
        Some(Self { w, h, step, air, a, b, glare })
    }

    fn at(&self, v: &[f32], x: f32, y: f32) -> f32 {
        let (x, y) = ((x / self.step - 0.5).clamp(0.0, (self.w - 1) as f32), (y / self.step - 0.5).clamp(0.0, (self.h - 1) as f32));
        let (i, j) = (x as usize, y as usize);
        let at = |i: usize, j: usize| v[j.min(self.h - 1) * self.w + i.min(self.w - 1)];
        let (fx, fy) = (x - i as f32, y - j as f32);
        lerp(lerp(at(i, j), at(i + 1, j), fx), lerp(at(i, j + 1), at(i + 1, j + 1), fx), fy)
    }
}

pub(super) fn remove_ambient(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let Some(haze) = Haze::measure(p, src, ctx) else { return src.crop(out) };
    per_pixel(src, out, ctx, |x, y, c| {
        let at = local(ctx, x, y);
        let l = luma(c);
        let t = (haze.at(&haze.a, at.0, at.1) * l + haze.at(&haze.b, at.0, at.1)).clamp(0.12, 1.0);
        let v = each(|i| (c[i] - haze.air[i]) / t + haze.air[i]);
        let veil = haze.at(&haze.glare, at.0, at.1) * p.pct(2) * 0.42 * (1.0 - smoothstep(0.80, 1.0, l));
        // Clearing haze darkens the picture; part of that brightness is given back.
        let lift = 1.0 + (1.0 - t) * 0.22;
        each(|i| (((v[i] - veil) / (1.0 - veil)).max(0.0) * lift).clamp(0.0, 1.0))
    })
}

// ---------- blemishes ----------

/// The largest spot's radius, in units, for a size of 1.
const SPOT: f32 = 0.5;

/// How far blemish removal reads, in thousandths of the shorter side.
pub(super) fn blemish_reach(p: &Parametric) -> f32 {
    p.n[0] * SPOT * 15.0 + 8.0
}

/// How much `c` looks like skin of any tone: reddish, neither grey nor vivid.
fn skin(c: [f32; 4]) -> f32 {
    let hi = c[0].max(c[1]).max(c[2]);
    let lo = c[0].min(c[1]).min(c[2]);
    let sat = (hi - lo) / hi.max(1e-3);
    let green = (c[1] - c[2]) / (hi - lo).max(1e-3);
    smoothstep(0.06, 0.16, sat)
        * (1.0 - smoothstep(0.72, 0.9, sat))
        * smoothstep(0.10, 0.22, hi)
        * if c[0] >= hi - 1e-4 { smoothstep(-0.35, 0.0, green) * (1.0 - smoothstep(0.80, 1.0, green)) } else { 0.0 }
}

pub(super) fn blemishes(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let u = unit(ctx.bounds);
    let s = (p.n[0] * SPOT * u).max(0.8);
    let reach = (blemish_reach(p) * u).ceil() as i32 + 2;
    let blurred = |sigma: f32, f: &dyn Fn([f32; 4]) -> f32| {
        let mut g = Grey::map(src, out, ctx, reach, f);
        g.blur(sigma);
        g
    };
    let red = |c: [f32; 4]| c[0] - c[1];
    // A spot is darker or redder than the skin around it, at about its own size.
    let dark = blurred(s * 1.6, &luma).zip(&blurred(s * 0.35, &luma), |around, here| around - here);
    let redder = blurred(s * 1.6, &red).zip(&blurred(s * 0.35, &red), |around, here| here - around);
    // Eyes, lips, hair and edges vary far more than skin does.
    let busy = blurred(s * 2.2, &|c| luma(c).powi(2)).zip(&blurred(s * 2.2, &luma), |sq, m| (sq - m * m).max(0.0).sqrt());
    let like_skin = blurred(s * 1.2, &skin);
    let least = lerp(0.075, 0.012, p.pct(1));
    // Dark spots that are not red are moles and freckles; the setting is how dark one has to be to be kept.
    let kept = lerp(0.45, 0.03, p.pct(3));
    let mut marks = dark.zip(&redder, |d, r| if p.pct(3) > 0.0 { smoothstep(kept * 0.8, kept, d) * (1.0 - smoothstep(d * 0.35, d * 0.6, r)) } else { 0.0 });
    marks.blur(s * 0.45);
    marks.data.iter_mut().for_each(|v| *v = smoothstep(0.04, 0.25, *v));
    let mut spots = dark.zip(&redder, |d, r| smoothstep(least, least * 2.0, d.max(r * 1.3)));
    for (i, v) in spots.data.iter_mut().enumerate() {
        *v *= smoothstep(0.35, 0.7, like_skin.data[i]) * (1.0 - smoothstep(0.075, 0.13, busy.data[i])) * (1.0 - marks.data[i]);
    }
    // The spot fades into the skin well outside where it stands out: all of it goes.
    spots.blur(s * 0.9);
    spots.data.iter_mut().for_each(|v| *v = smoothstep(0.015, 0.13, *v));
    // A mark is no skin to fill a spot with either.
    let used = spots.zip(&marks, f32::max);
    // The skin around the spots, without them.
    let clean = |f: &dyn Fn([f32; 4]) -> f32| {
        let mut sum = Grey::map(src, out, ctx, reach, f).zip(&used, |v, k| v * (1.0 - k * 0.995));
        let mut weight = used.zip(&used, |k, _| 1.0 - k * 0.995);
        sum.blur(s * 1.7);
        weight.blur(s * 1.7);
        sum.zip(&weight, |v, k| v / k.max(1e-4))
    };
    let around: [Grey; 3] = [0, 1, 2].map(|i| clean(&|c| c[i]));
    let own: [Grey; 3] = [0, 1, 2].map(|i| blurred(s * 0.22, &|c| c[i]));
    per_pixel(src, out, ctx, |x, y, c| {
        let (fx, fy) = (x as f32, y as f32);
        let k = spots.near(fx, fy) * (1.0 - marks.near(fx, fy)) * p.pct(2);
        if k <= 0.0 {
            return rgb(c);
        }
        // Only the spot's soft shape goes: pores and fine lines stay, but not the hard rim of a dark spot.
        each(|i| {
            let fine = (c[i] - own[i].near(fx, fy)).clamp(-0.05, 0.05);
            lerp(c[i], around[i].near(fx, fy) + fine, k).clamp(0.0, 1.0)
        })
    })
}

// ---------- the camera, and surfaces ----------

/// The part of the bounds with something in it, measured from their corner: (left, top, right, bottom).
fn content(src: &Image, ctx: &Ctx) -> (f32, f32, f32, f32) {
    let b = ctx.bounds.intersect(&src.rect);
    // A few pixels more or less don't show; a whole large picture would take long to read.
    let step = (b.width().max(b.height()) as i32 / 1200).max(1);
    let filled = |x: i32, y: i32| rgba(ctx, src.px(x, y))[3] > 0.01;
    let row = |y: &i32| (b.x0..b.x1).step_by(step as usize).any(|x| filled(x, *y));
    let rows = || (b.y0..b.y1).step_by(step as usize);
    let (Some(top), Some(bottom)) = (rows().find(row), rows().rev().find(row)) else {
        return (0.0, 0.0, ctx.bounds.width() as f32, ctx.bounds.height() as f32);
    };
    let column = |x: &i32| (top..=bottom).step_by(step as usize).any(|y| filled(*x, y));
    let columns = || (b.x0..b.x1).step_by(step as usize);
    let (left, right) = (columns().find(column).unwrap_or(b.x0), columns().rev().find(column).unwrap_or(b.x1 - 1));
    let near = |v: i32, edge: i32| if (v - edge).abs() < step { edge } else { v };
    (
        (left - ctx.bounds.x0) as f32,
        (top - ctx.bounds.y0) as f32,
        (near(right + 1, b.x1) - ctx.bounds.x0) as f32,
        (near(bottom + 1, b.y1) - ctx.bounds.y0) as f32,
    )
}

/// How much of the pixel at `(x, y)` lies within `area`.
fn within((x, y): (f32, f32), area: (f32, f32, f32, f32)) -> f32 {
    ((x - area.0).min(area.2 - x).min(y - area.1).min(area.3 - y) + 0.5).clamp(0.0, 1.0)
}

/// The flat picture turned in space around its own middle and seen again from the front.
pub(super) fn camera_tilt(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let area = content(src, ctx);
    let (w, h) = (area.2 - area.0, area.3 - area.1);
    let mid = ((area.0 + area.2) / 2.0, (area.1 + area.3) / 2.0);
    let (sy, cy) = p.n[0].to_radians().sin_cos();
    let (sx, cx) = p.n[1].to_radians().sin_cos();
    let zoom = p.pct(3).max(0.05);
    let away = w.max(h) * lerp(6.0, 0.9, p.pct(4));
    // Where the picture's own right and down point after the turn.
    let (right, down) = ([cy, sy * sx, -sy * cx], [0.0, cx, sx]);
    let side = (1.0 / zoom).max(1.0);
    generate(src, out, ctx, |x, y| {
        let at = local(ctx, x, y);
        let (a, b) = super::turn((at.0 - mid.0) / zoom, (at.1 - mid.1) / zoom, p.n[2]);
        let (m00, m01) = (away * right[0] - a * right[2], away * down[0] - a * down[2]);
        let (m10, m11) = (away * right[1] - b * right[2], away * down[1] - b * down[2]);
        let det = m00 * m11 - m01 * m10;
        if det.abs() < 1e-6 {
            return [0.0; 4];
        }
        let (u, v) = ((a * away * m11 - m01 * b * away) / det, (m00 * b * away - m10 * a * away) / det);
        // Behind the camera.
        if u * right[2] + v * down[2] + away <= 0.0 {
            return [0.0; 4];
        }
        let (px, py) = (u + mid.0, v + mid.1);
        if p.mode == 1 {
            let (mx, my) = mirrored(ctx.bounds, ctx.bounds.x0 as f32 + px, ctx.bounds.y0 as f32 + py);
            return sample(src, ctx, mx, my, Edge::Repeat);
        }
        let inside = within((px, py), area);
        let mut c = if inside > 0.0 { average(src, ctx, (px, py), side, Edge::Repeat) } else { [0.0; 4] };
        c[3] *= inside;
        c
    })
}

/// The picture laid round a can, a ball or a waving flag, where it stands.
pub(super) fn wrap(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let area = content(src, ctx);
    let sideways = p.mode == 1;
    let swap = |(x, y): (f32, f32)| if sideways { (y, x) } else { (x, y) };
    let mid = swap(((area.0 + area.2) / 2.0, (area.1 + area.3) / 2.0));
    let half = swap(((area.2 - area.0) / 2.0, (area.3 - area.1) / 2.0));
    // How far round it reaches on either side of its middle.
    let span = (p.pct(0) * 1.45).max(0.01);
    let radius = half.0 / span;
    let (tilt, taper) = (p.pct(1) * 0.7, p.pct(2) * 0.5);
    // Lit from the upper left; brightest where the surface faces the light.
    let lit = |turned: f32| ((turned + 0.5).cos().max(0.0) - 0.80) * p.pct(3) * 0.9 + (turned + 0.55).cos().max(0.0).powi(24) * p.pct(3) * 0.22;
    generate(src, out, ctx, |x, y| {
        let at = swap(local(ctx, x, y));
        let (dx, dy) = (at.0 - mid.0, at.1 - mid.1);
        let (u, v, light) = match p.mode {
            2 => {
                let r = half.0.max(half.1) / span.min(1.45);
                let (a, b) = (dx / r, dy / r);
                let d = a.hypot(b);
                if d >= 1.0 {
                    return [0.0; 4];
                }
                let k = if d > 1e-4 { d.asin() / d } else { 1.0 };
                (a * k * r, b * k * r, lit(a.asin()) - b.max(0.0) * p.pct(3) * 0.35)
            }
            3 => {
                let phase = dx / half.0 * 5.0 + dy / half.1 * tilt * 2.0;
                let high = p.pct(0) * half.1 * 0.22;
                (dx + phase.cos() * high * 0.25, dy - phase.sin() * high, -phase.cos() * p.pct(0) * p.pct(3) * 0.55)
            }
            _ => {
                let wide = 1.0 - taper * (dy / half.1).clamp(-1.6, 1.6);
                let s = dx / (radius * wide.max(0.1));
                if s.abs() >= 1.0 {
                    return [0.0; 4];
                }
                let turned = s.asin();
                (turned * radius, dy + tilt * radius * (1.0 - turned.cos()), lit(turned))
            }
        };
        let to = swap((mid.0 + u, mid.1 + v));
        let inside = within(to, area);
        if inside <= 0.0 {
            return [0.0; 4];
        }
        let c = average(src, ctx, to, 1.4, Edge::Repeat);
        let v = super::shade(rgb(c), light);
        [v[0], v[1], v[2], c[3] * inside]
    })
}

// ---------- lights ----------

/// How far the lights read to find the picture's shapes, in thousandths of the shorter side.
pub(super) const LIGHT_REACH: f32 = 75.0;

/// Up to three lamps over the picture. Brightness stands in for height: light areas are taken to stand towards you.
pub(super) fn light_sources(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let u = unit(ctx.bounds);
    let (w, h) = (ctx.bounds.width() as f32, ctx.bounds.height() as f32);
    let side = w.min(h);
    let (wide, fine) = (Grey::of(src, out, ctx, 16.0 * u, (4.0 * u).ceil() as i32 + 2), Grey::of(src, out, ctx, 2.2 * u, (1.5 * u).ceil() as i32 + 2));
    let slope = |g: &Grey, x: f32, y: f32, d: f32| ((g.near(x + d, y) - g.near(x - d, y)) / 2.0, (g.near(x, y + d) - g.near(x, y - d)) / 2.0);
    let relief = p.pct(1);
    per_pixel(src, out, ctx, |x, y, c| {
        let at = local(ctx, x, y);
        let (fx, fy) = (x as f32, y as f32);
        let (a, b) = (slope(&wide, fx, fy, (4.0 * u).max(1.0)), slope(&fine, fx, fy, (1.5 * u).max(1.0)));
        let n = [-(a.0 * 14.0 + b.0 * 5.0) * relief, -(a.1 * 14.0 + b.1 * 5.0) * relief, 1.0];
        let len = (n[0] * n[0] + n[1] * n[1] + 1.0).sqrt();
        let mut lit = [0.0f32; 3];
        for (i, colour) in p.c.iter().enumerate() {
            let lamp = &p.n[2 + i * 4..6 + i * 4];
            if lamp[2] <= 0.0 {
                continue;
            }
            let (dx, dy) = ((lamp[0] * w - at.0) / side, (lamp[1] * h - at.1) / side);
            let reach = 0.06 + lamp[3] / 100.0 * 0.9;
            let up = 0.12 + reach * 0.45;
            let far = (dx * dx + dy * dy + up * up).sqrt();
            let face = ((n[0] * dx + n[1] * dy + up) / (len * far)).max(0.0);
            let fall = 1.0 / (1.0 + (dx * dx + dy * dy) / (reach * reach) * 2.5).powi(2);
            let k = face * fall * lamp[2] / 100.0 * 2.0;
            (0..3).for_each(|j| lit[j] += colour[j] * k);
        }
        each(|i| {
            let v = c[i] * p.pct(0);
            // Even black things show a little of a strong light.
            add_light(v, (c[i] * 0.94 + 0.03) * lit[i])
        })
    })
}
