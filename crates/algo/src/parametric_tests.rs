use super::*;
use crate::{FilterParams, apply_tiled};
use photocraft_color::{ColorMode, PixelFormat, SampleType};
use photocraft_raster::Surface;

const W: i32 = 90;
const H: i32 = 70;
const AREA: Rect = Rect { x0: 0, y0: 0, x1: W, y1: H };

/// A gradient with a bright disc and a dark bar, clear around its edge when `cutout`.
fn picture(mode: ColorMode, depth: SampleType, cutout: bool) -> Surface {
    let fmt = PixelFormat::new(mode, depth, true);
    let mut s = Surface::new(fmt);
    for (x, y) in (0..H).flat_map(|y| (0..W).map(move |x| (x, y))) {
        let (u, v) = (x as f32 / W as f32, y as f32 / H as f32);
        let clear = cutout && (x < 25 || y < 20 || x >= W - 25 || y >= H - 20);
        let c = if clear {
            [0.0; 4]
        } else if (x - 60).pow(2) + (y - 25).pow(2) < 120 {
            [1.0, 0.95, 0.9, 1.0]
        } else if (20..26).contains(&x) {
            [0.05, 0.1, 0.2, 1.0]
        } else {
            [u, v, 0.5 * (1.0 - u) + 0.1, 1.0]
        };
        s.fill_rect(Rect::new(x, y, x + 1, y + 1), &photocraft_raster::from_rgba(&fmt, c));
    }
    s
}

fn made(kind: Kind, mode: u8, numbers: &[f32], colours: &[[f32; 4]]) -> Parametric {
    let mut p = Parametric { kind, n: [0.0; NUMBERS], c: [[1.0; 4]; COLOURS], mode, seed: 5 };
    p.n[..numbers.len()].copy_from_slice(numbers);
    p.c[..colours.len()].copy_from_slice(colours);
    p
}

/// Every filter in each of its modes, strong enough to show on a small picture.
fn all() -> Vec<Parametric> {
    let (ink, paper) = ([0.1, 0.1, 0.2, 1.0], [0.9, 0.85, 0.7, 1.0]);
    let lamp = [40.0, 50.0, 0.25, 0.3, 100.0, 45.0, 0.8, 0.6, 80.0, 40.0, 0.5, 0.0, 50.0, 30.0];
    let modes = |kind, count: u8, n: &[f32], c: &[[f32; 4]]| (0..count).map(|m| made(kind, m, n, c)).collect::<Vec<_>>();
    [
        modes(Kind::BwVintage, 1, &[40.0, 30.0, 35.0, 60.0, 45.0], &[paper]),
        modes(Kind::ChromaticAberration, 2, &[100.0, 20.0, 10.0], &[]),
        modes(Kind::Color, 1, &[40.0, 25.0, 5.0, 10.0, 20.0, -10.0], &[]),
        modes(Kind::Distortion, 3, &[90.0, 25.0, 35.0], &[]),
        modes(Kind::Duotone, 1, &[15.0, 100.0], &[ink, paper]),
        modes(Kind::Embroidery, 1, &[60.0, 20.0, 35.0, 65.0, 25.0], &[]),
        modes(Kind::Emboss, 1, &[100.0, 135.0, 12.0, 50.0], &[]),
        modes(Kind::Glass, 4, &[30.0, 60.0, 30.0, 60.0], &[]),
        modes(Kind::BlockGlitch, 1, &[90.0, 40.0, 60.0, 40.0, 40.0], &[]),
        modes(Kind::Halftone, 4, &[60.0, 45.0, 10.0, 20.0], &[ink, paper]),
        modes(Kind::Hologram, 2, &[80.0, 20.0, 30.0, 30.0, 60.0], &[paper]),
        modes(Kind::OilPaint, 1, &[40.0, 60.0, 50.0], &[]),
        modes(Kind::Pattern, 4, &[30.0, 10.0, 15.0, 30.0], &[ink]),
        modes(Kind::Pixelate, 5, &[60.0, 20.0], &[ink]),
        modes(Kind::Rain, 1, &[100.0, 40.0, 12.0, 100.0, 40.0], &[]),
        modes(Kind::ScratchPhoto, 1, &[90.0, 90.0, 60.0, 30.0, 4.0], &[]),
        modes(Kind::Snow, 1, &[100.0, 80.0, 40.0, 20.0, 40.0], &[]),
        modes(Kind::Spherify, 1, &[90.0, 80.0, 40.0, 0.5, 0.5], &[]),
        modes(Kind::Spherify, 1, &[90.0, -80.0, 40.0, 0.4, 0.5], &[]),
        modes(Kind::Sticker, 1, &[100.0, 80.0, 60.0, 80.0], &[paper]),
        modes(Kind::Symmetry, 3, &[20.0, 0.5, 0.5], &[]),
        modes(Kind::VintagePhoto, 1, &[45.0, 40.0, 30.0, 60.0, 35.0, 60.0], &[]),
        modes(Kind::Light, 1, &[0.5, 20.0, -30.0, 40.0, 10.0, -10.0], &[]),
        modes(Kind::ColorVibrance, 1, &[30.0, -20.0, 40.0, 10.0], &[]),
        modes(Kind::Glow, 3, &[80.0, 60.0, 50.0, 15.0, 20.0], &[]),
        modes(Kind::RemoveAmbient, 1, &[90.0, 50.0, 40.0, 50.0], &[]),
        modes(Kind::CameraTilt, 2, &[25.0, 10.0, 5.0, 90.0, 60.0], &[]),
        modes(Kind::Wrap, 4, &[70.0, 30.0, 20.0, 60.0], &[]),
        modes(Kind::LightSources, 1, &lamp, &[paper, [0.4, 0.6, 1.0, 1.0], [1.0, 0.4, 0.6, 1.0]]),
        // Nothing here looks like skin, so it has a test of its own; here its tiles are checked.
        modes(Kind::Blemishes, 1, &[22.0, 80.0, 100.0, 0.0], &[]),
    ]
    .concat()
}

fn run_tiled(s: &Surface, p: &Parametric, tile: i32) -> Surface {
    apply_tiled(s, &FilterParams::Parametric(p.clone()), AREA, AREA, None, tile, Some(AREA))
}

fn difference(a: &Surface, b: &Surface) -> f32 {
    a.read_region(AREA).iter().zip(b.read_region(AREA)).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

#[test]
fn every_filter_changes_the_picture_the_same_way_whatever_the_tiles() {
    for (mode, depth, cutout) in [
        (ColorMode::Rgb, SampleType::U8, false),
        (ColorMode::Rgb, SampleType::F32, true),
        (ColorMode::Cmyk, SampleType::U8, false),
        (ColorMode::Grayscale, SampleType::U16, false),
    ] {
        let s = picture(mode, depth, cutout);
        for p in all() {
            let name = format!("{} {} in {mode:?} {depth:?}", p.label(), p.mode);
            let whole = run_tiled(&s, &p, 256);
            assert!(whole.read_region(AREA).iter().all(|v| v.is_finite()), "{name}");
            assert!(difference(&whole, &run_tiled(&s, &p, 23)) < 0.006, "{name} depends on its tiles");
            if mode == ColorMode::Rgb && p.kind != Kind::Blemishes {
                assert!(difference(&whole, &s) > 0.02, "{name} did nothing");
            }
        }
    }
}

#[test]
fn only_the_filters_that_say_so_change_what_is_clear() {
    let s = picture(ColorMode::Rgb, SampleType::F32, true);
    let alpha = |s: &Surface| s.read_region(AREA).iter().skip(3).step_by(4).copied().collect::<Vec<_>>();
    for p in all() {
        let moves = matches!(p.kind, Kind::Distortion | Kind::Glass | Kind::BlockGlitch | Kind::Spherify | Kind::Symmetry | Kind::Embroidery | Kind::OilPaint);
        if !p.makes_transparency() && !moves && p.kind != Kind::CameraTilt {
            assert_eq!(alpha(&run_tiled(&s, &p, 256)), alpha(&s), "{} {}", p.label(), p.mode);
        }
    }
}

#[test]
fn settings_at_rest_leave_the_picture_alone() {
    let s = picture(ColorMode::Rgb, SampleType::F32, false);
    let still = [
        made(Kind::Light, 0, &[], &[]),
        made(Kind::ColorVibrance, 0, &[], &[]),
        made(Kind::Color, 0, &[], &[]),
        made(Kind::Distortion, 0, &[0.0, 25.0, 35.0], &[]),
        made(Kind::Glow, 0, &[0.0, 30.0, 60.0], &[]),
        made(Kind::RemoveAmbient, 0, &[0.0, 0.0, 0.0, 50.0], &[]),
        made(Kind::CameraTilt, 1, &[0.0, 0.0, 0.0, 100.0, 60.0], &[]),
        made(Kind::LightSources, 0, &[100.0, 50.0], &[]),
    ];
    for p in still {
        let off = difference(&run_tiled(&s, &p, 256), &s);
        assert!(off < 0.012, "{} moved a value by {off}", p.label());
    }
}

/// The colours at `(x, y)`.
fn at(s: &Surface, x: i32, y: i32) -> [f32; 4] {
    s.rgba(x, y)
}

#[test]
fn the_light_sliders_each_move_their_own_tones() {
    let mut s = Surface::new(PixelFormat::new(ColorMode::Rgb, SampleType::F32, true));
    for x in 0..W {
        let v = x as f32 / (W - 1) as f32;
        s.fill_rect(Rect::new(x, 0, x + 1, H), &[v, v, v, 1.0]);
    }
    let moved = |n: &[f32]| {
        let out = run_tiled(&s, &made(Kind::Light, 0, n, &[]), 256);
        [15, 75].map(|x| at(&out, x, 5)[0] - at(&s, x, 5)[0])
    };
    let [dark, bright] = moved(&[0.0, 0.0, 0.0, 100.0]);
    assert!(dark > 0.1 && bright.abs() < 0.02, "shadows {dark} {bright}");
    let [dark, bright] = moved(&[0.0, 0.0, -100.0]);
    assert!(bright < -0.1 && dark.abs() < 0.02, "highlights {dark} {bright}");
    // Any setting keeps darker tones darker.
    let out = run_tiled(&s, &made(Kind::Light, 0, &[0.0, 0.0, -100.0, 100.0, -100.0, 100.0], &[]), 256);
    assert!((1..W).all(|x| at(&out, x, 5)[0] >= at(&out, x - 1, 5)[0] - 1e-4));
}

#[test]
fn haze_is_taken_out_and_a_clear_picture_is_left() {
    // Dark and light stripes, seen through haze that thickens towards the top.
    let mut s = Surface::new(PixelFormat::new(ColorMode::Rgb, SampleType::F32, true));
    for (x, y) in (0..H).flat_map(|y| (0..W).map(move |x| (x, y))) {
        let c = if x / 5 % 2 == 0 { [0.05, 0.08, 0.05] } else { [0.6, 0.4, 0.2] };
        let t = 0.35 + 0.6 * y as f32 / H as f32;
        let v = [0, 1, 2].map(|i| c[i] * t + [0.82, 0.85, 0.88][i] * (1.0 - t));
        s.fill_rect(Rect::new(x, y, x + 1, y + 1), &[v[0], v[1], v[2], 1.0]);
    }
    let out = run_tiled(&s, &made(Kind::RemoveAmbient, 0, &[90.0, 30.0, 0.0, 0.0], &[]), 256);
    let contrast = |s: &Surface, y| at(s, 47, y)[0] - at(s, 42, y)[0];
    assert!(contrast(&out, 12) > contrast(&s, 12) * 1.5, "{} from {}", contrast(&out, 12), contrast(&s, 12));
    assert!(at(&out, 42, 12)[0] < at(&s, 42, 12)[0] - 0.15);
}

#[test]
fn blemishes_go_and_the_skin_and_its_grain_stay() {
    const SIDE: i32 = 200;
    let area = Rect::new(0, 0, SIDE, SIDE);
    let mut s = Surface::new(PixelFormat::new(ColorMode::Rgb, SampleType::F32, true));
    let spots = [(60, 60), (140, 90), (90, 150)];
    for (x, y) in (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x, y))) {
        let grain = (hash01(x, y, 0, 1) - 0.5) * 0.03;
        let k: f32 = spots.iter().map(|(a, b)| (-(((x - a).pow(2) + (y - b).pow(2)) as f32) / 9.0).exp()).sum();
        let c = [0.80 - 0.04 * k + grain, 0.60 - 0.18 * k + grain, 0.49 - 0.14 * k + grain, 1.0];
        s.fill_rect(Rect::new(x, y, x + 1, y + 1), &c);
    }
    let p = made(Kind::Blemishes, 0, &[25.0, 60.0, 100.0, 50.0], &[]);
    let out = apply_tiled(&s, &FilterParams::Parametric(p), area, area, None, 256, Some(area));
    for (x, y) in spots {
        assert!(at(&s, x, y)[1] < 0.46 && at(&out, x, y)[1] > 0.54, "the spot at {x},{y} is {:?}", at(&out, x, y));
    }
    let far = [(20, 20), (180, 180), (30, 110)];
    assert!(far.iter().all(|(x, y)| (at(&out, *x, *y)[1] - at(&s, *x, *y)[1]).abs() < 0.004), "clean skin keeps its grain");
}

#[test]
fn a_turned_layer_stays_in_its_place() {
    let s = picture(ColorMode::Rgb, SampleType::F32, true);
    let out = run_tiled(&s, &made(Kind::CameraTilt, 0, &[50.0, 0.0, 0.0, 100.0, 60.0], &[]), 256);
    let filled: Vec<i32> = (0..W).filter(|x| at(&out, *x, H / 2)[3] > 0.5).collect();
    let (from, to) = (filled[0], filled[filled.len() - 1]);
    assert!(((from + to) / 2 - W / 2).abs() < 5, "{from} to {to}");
    assert!(to - from < 35, "turned away it is narrower: {from} to {to}");
}

#[test]
fn a_wide_blur_is_the_exact_one_to_the_eye() {
    use crate::matting::{gaussian_blur, wide_blur};
    // The squares are wider than the steps, so the last few pixels at the border are alike.
    let (w, h) = (160usize, 96usize);
    let src: Vec<f32> = (0..w * h).map(|i| if (i % w / 20 + i / w / 25).is_multiple_of(2) { 1.0 } else { 0.1 }).collect();
    for sigma in [2.0, 6.5, 11.0, 24.0] {
        let (fast, exact) = (wide_blur(&src, w, h, sigma), gaussian_blur(&src, w, h, sigma));
        assert_eq!(fast.len(), exact.len());
        let off = |edge: usize| {
            let inside = |i: &usize| (edge..w - edge).contains(&(i % w)) && (edge..h - edge).contains(&(i / w));
            (0..w * h).filter(inside).map(|i| (fast[i] - exact[i]).abs()).fold(0.0, f32::max)
        };
        assert!(off(24) < 0.006 && off(0) < 0.045, "sigma {sigma}: off by {} inside, {} at the border", off(24), off(0));
    }
    assert!(wide_blur(&[], 0, 0, 20.0).is_empty());
}
