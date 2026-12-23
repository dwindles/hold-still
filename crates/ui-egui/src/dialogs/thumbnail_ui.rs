//! Thumbnail Maker's preview: the command makes a new document of another size, so the canvas shows
//! that document as a picture on a plain ground, with a copy as small as a phone's list shows it.

use photocraft_color::{Color, ColorMode, PixelFormat, SampleType};
use photocraft_doc::{Document, Fill, Layer, LayerContent};
use photocraft_geom::Size;

/// The command whose dialog this previews.
pub(crate) const COMMAND: &str = "image.thumbnailMaker";

/// The small copy's width as a share of the large one's.
const SMALL: f64 = 0.2;
/// The space around and between the two, as a share of the large one's width.
const GAP: f64 = 0.04;

/// The name of a row whose parameter's own name says too little.
pub(crate) fn row_label(key: &str) -> Option<&'static str> {
    Some(match key {
        "color1" => tl!("Background Color"),
        "color2" => tl!("Second Color"),
        "accent" => tl!("Highlight Color"),
        "outline" => tl!("Person Outline"),
        "outlineColor" => tl!("Person Outline Color"),
        "pop" => tl!("Boost Colors"),
        _ => return None,
    })
}

/// `result` on a canvas of `size`, whole and as large as fits.
pub(crate) fn preview_picture(result: &Document, size: Size) -> Document {
    use photocraft_algo::resample::{Resample, resize_surface, translate_surface};
    let (w, h) = (f64::from(result.size.width.max(1)), f64::from(result.size.height.max(1)));
    let (cw, ch) = (f64::from(size.width), f64::from(size.height));
    let whole = (w * (1.0 + 2.0 * GAP), h * (1.0 + SMALL) + 3.0 * GAP * w);
    let scale = (cw / whole.0).min(ch / whole.1);
    let (left, top) = ((cw - w * scale) / 2.0, (ch - whole.1 * scale) / 2.0 + GAP * w * scale);
    let picture = photocraft_compose::flatten_to_surface(result, PixelFormat::RGBA8, None);
    let mut doc = Document::new(&result.name, size, ColorMode::Rgb, SampleType::U8);
    doc.icc_profile = result.icc_profile.clone();
    doc.layers.push(Layer::new("Ground", LayerContent::Fill(Fill::Solid(Color::rgb(0.11, 0.11, 0.12)))));
    let mut add = |name: &str, scale: f64, x: f64, y: f64| {
        let scaled = resize_surface(&picture, scale, scale, Resample::BicubicAutomatic);
        doc.layers.push(Layer::new(name, LayerContent::Raster(translate_surface(&scaled, x.round() as i32, y.round() as i32))));
    };
    add("Thumbnail", scale, left, top);
    add("Small", scale * SMALL, left, top + (h + GAP * w) * scale);
    doc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_shows_the_thumbnail_whole_and_small_on_a_canvas_of_any_shape() {
        let mut thumbnail = Document::new("t", Size::new(1280, 720), ColorMode::Rgb, SampleType::U8);
        thumbnail.layers.push(Layer::new("Red", LayerContent::Fill(Fill::Solid(Color::rgb(1.0, 0.0, 0.0)))));
        for size in [Size::new(4000, 3000), Size::new(300, 900), Size::new(1600, 200)] {
            let shown = preview_picture(&thumbnail, size);
            assert_eq!(shown.size, size);
            let bounds: Vec<_> = shown.layers.iter().filter_map(Layer::surface).map(photocraft_raster::Surface::content_bounds).collect();
            let [large, small] = bounds[..] else { panic!("two copies") };
            assert!(shown.bounds().contains_rect(&large) && shown.bounds().contains_rect(&small), "{size:?}");
            assert!(small.y0 >= large.y1 && small.width() < large.width() / 3, "{size:?}: {large:?} {small:?}");
        }
    }
}
