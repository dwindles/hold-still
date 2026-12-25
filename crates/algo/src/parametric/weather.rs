//! Old photos and weather: marks and drops laid over the picture, each from its own pixel only.

use photocraft_geom::Rect;

use super::{Parametric, cloud, corners, local, noise, rgb, shade, turn, unit};
use crate::Ctx;
use crate::creative::{contrast_curve, each, lerp, luma, per_pixel, screen};
use crate::fxutil::smoothstep;
use crate::image::Image;
use crate::noise::hash01;

/// Film grain, −1 to 1, in specks of about a pixel and a half on a 1000-pixel picture.
fn grain(at: (f32, f32), u: f32, seed: u32) -> f32 {
    let s = (1.5 * u).max(1.0);
    let v = |c| hash01((at.0 / s) as i32, (at.1 / s) as i32, c, seed);
    v(90) + v(91) - 1.0
}

/// Dust specks and hairs, 0 to 1.
fn dust(at: (f32, f32), u: f32, amount: f32, seed: u32) -> f32 {
    let cell = 46.0 * u.max(0.05);
    let (cx, cy) = ((at.0 / cell).floor() as i32, (at.1 / cell).floor() as i32);
    let mut most = 0.0f32;
    for (i, j) in (-1..=1).flat_map(|j| (-1..=1).map(move |i| (cx + i, cy + j))) {
        let h = |c| hash01(i, j, c, seed);
        if h(100) > amount {
            continue;
        }
        let (dx, dy) = (at.0 - (i as f32 + h(101)) * cell, at.1 - (j as f32 + h(102)) * cell);
        let (a, b) = turn(dx, dy, h(103) * 360.0);
        // One in six is a bent hair, the rest are specks.
        let v = if h(104) < 0.16 {
            let long = (6.0 + 16.0 * h(105)) * u;
            let bend = a * a / (long * 2.5).max(1.0);
            (1.0 - smoothstep(0.35 * u, (0.9 * u).max(0.8), (b - bend).abs())) * (1.0 - smoothstep(long * 0.8, long, a.abs()))
        } else {
            let r = (0.6 + 2.2 * h(105) * h(106)) * u;
            1.0 - smoothstep(r * 0.6, r.max(0.7) * 1.3, a.hypot(b * (1.0 + h(107))))
        };
        most = most.max(v * (0.45 + 0.55 * h(108)));
    }
    most
}

/// Long thin scratches running along `angle` from upright, −1 to 1: some light, some dark.
fn scratches(at: (f32, f32), u: f32, amount: f32, angle: f32, seed: u32) -> f32 {
    let mut sum = 0.0f32;
    for layer in 0..3u32 {
        let cell = (26.0 + 37.0 * layer as f32) * u.max(0.05);
        let (a, b) = turn(at.0, at.1, angle + (layer as f32 - 1.0) * 7.0);
        let a = a + (noise(b / (260.0 * u.max(0.05)), 0.5, 120 + layer, seed) - 0.5) * 22.0 * u;
        let i = (a / cell).floor() as i32;
        let piece = (b / (420.0 * u.max(0.05)) + hash01(i, 0, 121 + layer, seed)).floor() as i32;
        let h = |c| hash01(i, piece, c + layer, seed);
        if h(130) > amount * 0.75 {
            continue;
        }
        let place = (b / (420.0 * u.max(0.05)) + hash01(i, 0, 121 + layer, seed)).rem_euclid(1.0);
        let (from, long) = (h(134) * 0.5, 0.2 + 0.7 * h(138));
        let along = smoothstep(from, from + 0.04, place) * (1.0 - smoothstep(from + long - 0.06, from + long, place));
        let wide = (0.25 + 0.6 * h(142)) * u;
        let line = 1.0 - smoothstep(wide * 0.5, wide.max(0.7), (a - (i as f32 + 0.2 + 0.6 * h(146)) * cell).abs());
        let worn = 0.35 + 0.65 * noise(b / (7.0 * u.max(0.05)), i as f32, 150, seed);
        sum += line * along * worn * if h(154) < 0.75 { 1.0 } else { -0.8 };
    }
    sum.clamp(-1.0, 1.0)
}

pub(super) fn bw_vintage(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let u = unit(ctx.bounds);
    per_pixel(src, out, ctx, |x, y, c| {
        let at = local(ctx, x, y);
        // Old film saw little red: skies go pale and skin goes dark.
        let l = (0.18 * c[0] + 0.55 * c[1] + 0.27 * c[2]).clamp(0.0, 1.0);
        let l = lerp(contrast_curve(l, p.pct(0) * 0.6), 0.14 + 0.74 * l, p.pct(1));
        let l = l + grain(at, u, p.seed) * p.pct(2) * 0.22 * (1.0 - (l - 0.5).abs());
        let l = l * (1.0 - corners(ctx, x, y) * p.pct(4) * 0.85);
        let l = lerp(l, 0.93, dust(at, u, p.pct(3) * 0.8, p.seed) * 0.85).clamp(0.0, 1.0);
        each(|i| l * lerp(1.0, p.c[0][i], 0.25 + 0.75 * l))
    })
}

pub(super) fn vintage_photo(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let u = unit(ctx.bounds);
    let (w, h) = (ctx.bounds.width() as f32, ctx.bounds.height() as f32);
    let edge = p.n[5] * 0.7 * u;
    per_pixel(src, out, ctx, |x, y, c| {
        let at = local(ctx, x, y);
        let l = luma(c);
        let (fade, warm) = (p.pct(0), p.pct(1));
        // Faded dyes: blacks lift towards blue-green, whites yellow, colours thin out.
        let low = [0.10, 0.13, 0.17];
        let high = [1.0, 0.95, 0.82];
        let mut v = each(|i| {
            let thin = lerp(c[i], l, fade * 0.35);
            lerp(thin, low[i] + thin * (high[i] - low[i]) * 0.95, fade)
        });
        let push = [0.09, 0.015, -0.11];
        v = each(|i| (v[i] + push[i] * warm * (0.4 + 0.6 * l)).clamp(0.0, 1.0));
        let g = grain(at, u, p.seed) * p.pct(2) * 0.16;
        v = each(|i| ((v[i] + g) * (1.0 - corners(ctx, x, y) * p.pct(4) * 0.75)).clamp(0.0, 1.0));
        // Light that got into the camera, from one side.
        let side = if hash01(1, 1, 1, p.seed) < 0.5 { at.0 / w } else { 1.0 - at.0 / w };
        let wave = noise(at.1 / h * 2.4, 0.3, 4, p.seed);
        let leak = smoothstep(0.55, 1.05, side + wave * 0.45 - 0.12) * p.pct(3);
        v = each(|i| screen(v[i], [0.95, 0.42, 0.12][i] * leak * 0.9));
        let inside = at.0.min(w - at.0).min(at.1).min(h - at.1);
        if edge > 0.5 && inside < edge * 1.6 {
            // The paper border, with slightly rounded inner corners.
            let r = edge * 0.35;
            let (qx, qy) = ((edge + r - at.0.min(w - at.0)).max(0.0), (edge + r - at.1.min(h - at.1)).max(0.0));
            let k = smoothstep(r - 0.8, r + 0.8, qx.hypot(qy));
            let paper = 0.93 + 0.05 * cloud(at.0 / (30.0 * u), at.1 / (30.0 * u), 3, 6, p.seed);
            v = each(|i| lerp(v[i], paper * [1.0, 0.975, 0.92][i], k));
        }
        v
    })
}

pub(super) fn scratch_photo(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let u = unit(ctx.bounds);
    per_pixel(src, out, ctx, |x, y, c| {
        let at = local(ctx, x, y);
        let mut v = each(|i| lerp(c[i], [0.12, 0.11, 0.10][i] + c[i] * 0.80, p.pct(3)));
        if p.n[2] > 0.0 {
            // Damp leaves a darker rim around a faded patch.
            let m = cloud(at.0 / (230.0 * u), at.1 / (230.0 * u), 4, 70, p.seed);
            let rim = smoothstep(0.56, 0.585, m) * (1.0 - smoothstep(0.59, 0.65, m));
            let patch = smoothstep(0.58, 0.72, m);
            let k = p.pct(2);
            v = each(|i| lerp(v[i], [0.86, 0.76, 0.58][i], patch * k * 0.4) * (1.0 - rim * k * 0.38));
        }
        let line = scratches(at, u, p.pct(0), p.n[4], p.seed);
        v = if line >= 0.0 { each(|i| lerp(v[i], 0.95, line * 0.9)) } else { v.map(|v| v * (1.0 + line * 0.7)) };
        let speck = dust(at, u, p.pct(1), p.seed);
        each(|i| lerp(v[i], if hash01((at.0 / (46.0 * u)) as i32, 9, 1, p.seed) < 0.8 { 0.96 } else { 0.08 }, speck * 0.85))
    })
}

pub(super) fn rain(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let u = unit(ctx.bounds);
    let (amount, mist) = (p.pct(0), p.pct(4));
    per_pixel(src, out, ctx, |x, y, c| {
        let at = local(ctx, x, y);
        let mut light = 0.0f32;
        for layer in 0..4u32 {
            // Nearer drops are longer, wider and rarer.
            let near = 0.45 + layer as f32 * 0.42;
            let (cw, ch) = (13.0 * near * u.max(0.05), (p.n[1] * 4.0 + 20.0) * near * u.max(0.05));
            let (a, b) = turn(at.0, at.1, -p.n[2] + (layer as f32 - 1.5) * 0.7);
            let i = (a / cw).floor() as i32;
            let b = b / ch + hash01(i, 0, 40 + layer, p.seed);
            let j = b.floor() as i32;
            let h = |k: u32| hash01(i, j, k + layer, p.seed);
            if h(50) > amount * (0.95 - layer as f32 * 0.17) {
                continue;
            }
            let wide = (0.35 + p.pct(3) * 1.5) * near * u;
            let across = 1.0 - smoothstep(wide * 0.3, wide.max(0.6), (a - (i as f32 + 0.25 + 0.5 * h(54)) * cw).abs());
            let along = b - j as f32;
            let long = 0.45 + 0.45 * h(58);
            // Faint at the top, brightest near the falling end.
            let body = smoothstep(0.0, long * 0.85, along) * (1.0 - smoothstep(long * 0.93, long, along));
            light = light.max(across * body * (0.35 + 0.4 * h(62)) * (0.75 + 0.25 * near));
        }
        let veil = [0.60, 0.65, 0.71];
        let fog = mist * (0.42 + 0.25 * cloud(at.0 / (380.0 * u), at.1 / (260.0 * u), 3, 66, p.seed));
        each(|i| screen(lerp(c[i] * (1.0 - mist * 0.18), veil[i], fog), light))
    })
}

pub(super) fn snow(p: &Parametric, src: &Image, out: Rect, ctx: &Ctx) -> Vec<f32> {
    let u = unit(ctx.bounds);
    let (amount, size, soft) = (p.pct(0), 0.4 + p.pct(1) * 2.2, p.pct(2));
    let wind = p.n[3];
    per_pixel(src, out, ctx, |x, y, c| {
        let at = local(ctx, x, y);
        let mut light = 0.0f32;
        for layer in 0..5u32 {
            let near = [0.5, 0.8, 1.3, 2.3, 4.6][layer as usize];
            let cell = 15.0 * near * size.max(0.7) * u.max(0.05);
            // The wind leans the whole fall and draws each flake out a little.
            let (a, b) = turn(at.0, at.1, -wind * 0.45);
            let b = b / (1.0 + wind.abs() / 100.0 * 0.9);
            let (cx, cy) = ((a / cell).floor() as i32, (b / cell).floor() as i32);
            for (i, j) in (-1..=1).flat_map(|j| (-1..=1).map(move |i| (cx + i, cy + j))) {
                let h = |k: u32| hash01(i, j, k + layer, p.seed);
                if h(200) > amount * [0.95, 0.8, 0.6, 0.4, 0.22][layer as usize] {
                    continue;
                }
                let r = (0.9 + 1.7 * h(206)) * near * size * u;
                let (dx, dy) = (a - (i as f32 + h(212)) * cell, b - (j as f32 + h(218)) * cell);
                // A slightly uneven outline; the nearest flakes are out of focus.
                let turnaround = dy.atan2(dx);
                let r = r * (1.0 + 0.18 * (turnaround * 3.0 + h(224) * 6.0).sin() + 0.1 * (turnaround * 7.0).sin());
                let blur = (0.25 + soft * 0.75 + if layer >= 3 { 0.3 } else { 0.0 }).min(1.0);
                let v = 1.0 - smoothstep(r * (1.0 - blur), r.max(0.7) * (1.0 + blur * 0.35), dx.hypot(dy));
                light = light.max(v * [0.75, 0.85, 0.9, 0.62, 0.36][layer as usize] * (0.7 + 0.3 * h(230)));
            }
        }
        let haze = p.pct(4) * (0.22 + 0.4 * at.1.min(ctx.bounds.height() as f32) / ctx.bounds.height().max(1) as f32);
        let v = each(|i| lerp(c[i], [0.86, 0.90, 0.95][i], haze));
        shade(rgb([v[0], v[1], v[2], 1.0]), light)
    })
}
