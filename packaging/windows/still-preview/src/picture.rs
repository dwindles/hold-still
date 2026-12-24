//! The picture in a `.still` file, made to fit a square. Nothing here trusts the file.

use std::io::{Read, Seek};

/// The entries that can hold it, the smaller first (`photocraft-format` writes them).
const ENTRIES: [&str; 2] = ["thumb.png", "composite/preview.png"];
/// The most bytes read from an entry.
const MAX_BYTES: u64 = 64 << 20;
/// The most pixels decoded.
const MAX_PIXELS: u64 = 64 << 20;
/// The largest picture made.
const MAX_SIDE: u32 = 2560;

/// A picture of blue, green, red and alpha bytes, its colours multiplied by the alpha, top row first.
#[derive(Debug, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// The picture of the `.still` file `file`, at most `side` pixels wide and high.
pub fn preview(file: impl Read + Seek, side: u32) -> Option<Picture> {
    let side = side.clamp(1, MAX_SIDE);
    let mut zip = zip::ZipArchive::new(file).ok()?;
    let mut best: Option<Picture> = None;
    for name in ENTRIES {
        // A larger one is looked for only when the first is smaller than what is asked for.
        if best.as_ref().is_some_and(|p| p.width.max(p.height) >= side) {
            break;
        }
        let Some(found) = entry(&mut zip, name).and_then(|bytes| decode(&bytes)) else { continue };
        if best.as_ref().is_none_or(|p| found.width.max(found.height) > p.width.max(p.height)) {
            best = Some(found);
        }
    }
    best.map(|p| fitted(p, side))
}

fn entry<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    zip.by_name(name).ok()?.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= MAX_BYTES).then_some(bytes)
}

fn decode(bytes: &[u8]) -> Option<Picture> {
    let mut decoder = png::Decoder::new_with_limits(std::io::Cursor::new(bytes), png::Limits { bytes: 512 << 20 });
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = (reader.info().width, reader.info().height);
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return None;
    }
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    pixels.truncate(info.buffer_size());
    let times = |v: u8, a: u8| ((u32::from(v) * u32::from(a) + 127) / 255) as u8;
    let bgra: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => pixels.as_chunks::<4>().0.iter().flat_map(|c| [times(c[2], c[3]), times(c[1], c[3]), times(c[0], c[3]), c[3]]).collect(),
        png::ColorType::GrayscaleAlpha => {
            pixels.as_chunks::<2>().0.iter().flat_map(|c| [times(c[0], c[1]), times(c[0], c[1]), times(c[0], c[1]), c[1]]).collect()
        }
        _ => return None,
    };
    (bgra.len() as u64 == u64::from(width) * u64::from(height) * 4).then_some(Picture { width, height, bgra })
}

/// `p` made to fit a square of `side`: each pixel is the mean of those under it. Never enlarged.
fn fitted(p: Picture, side: u32) -> Picture {
    let longest = p.width.max(p.height);
    if longest <= side {
        return p;
    }
    let scaled = |v: u32| ((u64::from(v) * u64::from(side) + u64::from(longest) / 2) / u64::from(longest)).max(1) as u32;
    let (width, height) = (scaled(p.width), scaled(p.height));
    let span = |i: u32, from: u32, to: u32| {
        let start = (u64::from(i) * u64::from(from) / u64::from(to)) as usize;
        let end = (u64::from(i + 1) * u64::from(from)).div_ceil(u64::from(to)) as usize;
        start..end.max(start + 1)
    };
    let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let (xs, ys) = (span(x, p.width, width), span(y, p.height, height));
            let count = (xs.len() * ys.len()) as u64;
            let mut sum = [0u64; 4];
            for row in ys {
                let start = row * p.width as usize;
                for c in p.bgra[(start + xs.start) * 4..(start + xs.end) * 4].as_chunks::<4>().0 {
                    for (total, v) in sum.iter_mut().zip(c) {
                        *total += u64::from(*v);
                    }
                }
            }
            bgra.extend(sum.map(|total| ((total + count / 2) / count) as u8));
        }
    }
    Picture { width, height, bgra }
}
