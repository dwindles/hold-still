//! Running the models with rten.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use rten::{NodeId, Value};

use crate::{CUTOUT_SIDE, ENLARGE, Error, Model};

fn failed(e: impl std::fmt::Display) -> Error {
    Error::Failed(e.to_string())
}

/// `rgb` as the models take it: one plane per colour.
fn planes(rgb: &[[f32; 3]], value: impl Fn(f32) -> f32) -> Vec<f32> {
    (0..3).flat_map(|c| rgb.iter().map(move |p| p[c])).map(|v| value(if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 })).collect()
}

fn load(model: Model) -> Result<rten::Model, Error> {
    rten::Model::load_file(model.path()?).map_err(failed)
}

/// Runs `model` on one picture (`3 × height × width`) and returns its first output with its shape.
fn first_output(model: &rten::Model, planes: Vec<f32>, height: usize, width: usize) -> Result<([usize; 4], Vec<f32>), Error> {
    let end = |ids: &[NodeId], what: &str| ids.first().copied().ok_or_else(|| failed(format!("it has no {what}")));
    let (input, output) = (end(model.input_ids(), "input")?, end(model.output_ids(), "output")?);
    let picture = Value::from_shape([1, 3, height, width], planes).map_err(failed)?;
    let mut out = model.run(vec![(input, picture.into())], &[output], None).map_err(failed)?;
    out.pop().ok_or_else(|| failed("it returned nothing"))?.into_shape_vec::<f32, 4>().map_err(failed)
}

/// How much each pixel belongs to the main subject (`0..=1`), for a picture squeezed to
/// [`CUTOUT_SIDE`] × [`CUTOUT_SIDE`] pixels (straight colour, `0..=1`, row by row).
pub fn cutout(rgb: &[[f32; 3]]) -> Result<Vec<f32>, Error> {
    if rgb.len() != CUTOUT_SIDE * CUTOUT_SIDE {
        return Err(Error::Input);
    }
    let (shape, mut mask) = first_output(&load(Model::Cutout)?, planes(rgb, |v| v - 0.5), CUTOUT_SIDE, CUTOUT_SIDE)?;
    if shape != [1, 1, CUTOUT_SIDE, CUTOUT_SIDE] {
        return Err(failed(format!("unexpected mask size {shape:?}")));
    }
    // The model's certainty varies between pictures: what it is surest of becomes fully in or out,
    // unless it is sure of nothing, when stretching would make a subject out of noise.
    let (lo, hi) = mask.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    let stretch = hi > 0.5 && hi - lo > 0.25;
    for v in &mut mask {
        *v = if stretch { (*v - lo) / (hi - lo) } else { 0.0 };
    }
    Ok(mask)
}

/// The enlarge model as last read: it is small and runs once per tile.
static LOADED: Mutex<Option<(PathBuf, Arc<rten::Model>)>> = Mutex::new(None);

fn enlarge_model() -> Result<Arc<rten::Model>, Error> {
    let path = Model::Enlarge.path()?;
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((from, model)) = loaded.as_ref().filter(|(from, _)| *from == path) {
        let _ = from;
        return Ok(model.clone());
    }
    let model = Arc::new(load(Model::Enlarge)?);
    *loaded = Some((path, model.clone()));
    Ok(model)
}

/// A tile (straight colour, `0..=1`, row by row) at [`ENLARGE`] times its width and height. Within
/// [`crate::ENLARGE_MARGIN`] source pixels of a tile's edge the result differs from that of the whole picture.
pub fn enlarge(rgb: &[[f32; 3]], width: usize, height: usize) -> Result<Vec<[f32; 3]>, Error> {
    if width == 0 || height == 0 || width.checked_mul(height) != Some(rgb.len()) {
        return Err(Error::Input);
    }
    let (w, h) = (width * ENLARGE, height * ENLARGE);
    let (shape, detail) = first_output(&*enlarge_model()?, planes(rgb, |v| v), height, width)?;
    if shape != [1, 3, h, w] {
        return Err(failed(format!("unexpected result size {shape:?}")));
    }
    // The model gives what is added to the picture enlarged by repeating its pixels.
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let from = rgb.get((y / ENLARGE) * width + x / ENLARGE).copied().unwrap_or_default();
            let plane = |c: usize| detail.get(c * w * h + y * w + x).copied().unwrap_or(0.0);
            out.push([0, 1, 2].map(|c| (from[c] + plane(c)).clamp(0.0, 1.0)));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The models are too large for the repository, so tests that run one need its folder.
    fn installed(model: Model) -> bool {
        let ready = model.ready();
        if !ready {
            eprintln!("not run: {} is not installed (PHOTOCRAFT_AI_MODELS)", model.file());
        }
        ready
    }

    #[test]
    fn a_picture_of_the_wrong_size_is_refused() {
        assert_eq!(cutout(&[[0.0; 3]; 4]), Err(Error::Input));
        assert_eq!(enlarge(&[[0.0; 3]; 4], 3, 2), Err(Error::Input));
        assert_eq!(enlarge(&[], 0, 0), Err(Error::Input));
    }

    #[test]
    fn enlarging_keeps_the_picture_and_tiles_join() {
        if !installed(Model::Enlarge) {
            return;
        }
        let (w, h) = (96, 72);
        let at = |x: usize, y: usize| if (x / 12 + y / 12).is_multiple_of(2) { [0.9, 0.5, 0.1] } else { [0.1, 0.3, 0.8] };
        let picture: Vec<[f32; 3]> = (0..h).flat_map(|y| (0..w).map(move |x| at(x, y))).collect();
        let whole = enlarge(&picture, w, h).unwrap();
        assert_eq!(whole.len(), w * h * 16);
        // The middle of every square keeps its colour.
        for (x, y) in [(6, 6), (18, 6), (54, 42), (90, 66)] {
            let got = whole[(y * 4 + 2) * w * 4 + x * 4 + 2];
            assert!((0..3).all(|c| (got[c] - at(x, y)[c]).abs() < 0.15), "{got:?}");
        }
        // The left part alone gives the same pixels away from the cut.
        let part = 80;
        let left: Vec<[f32; 3]> = (0..h).flat_map(|y| (0..part).map(move |x| at(x, y))).collect();
        let left = enlarge(&left, part, h).unwrap();
        let inside = (part - crate::ENLARGE_MARGIN) * 4;
        for y in 0..h * 4 {
            for x in 0..inside {
                let (a, b) = (whole[y * w * 4 + x], left[y * part * 4 + x]);
                assert!((0..3).all(|c| (a[c] - b[c]).abs() < 0.01), "{x},{y}: {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn the_cutout_finds_a_figure_on_a_plain_ground() {
        if !installed(Model::Cutout) {
            return;
        }
        let s = CUTOUT_SIDE as i32;
        let inside = |x: i32, y: i32| (x - s / 2).pow(2) + (y - s / 3).pow(2) < (s / 8).pow(2) || ((x - s / 2).abs() < s / 6 && y > s / 2 && y < s * 9 / 10);
        let picture: Vec<[f32; 3]> = (0..s).flat_map(|y| (0..s).map(move |x| if inside(x, y) { [0.9, 0.45, 0.1] } else { [0.85, 0.9, 0.95] })).collect();
        let mask = cutout(&picture).unwrap();
        let at = |x: i32, y: i32| mask[(y * s + x) as usize];
        assert!(at(s / 2, s * 7 / 10) > 0.8 && at(s / 20, s / 20) < 0.2);
    }
}
