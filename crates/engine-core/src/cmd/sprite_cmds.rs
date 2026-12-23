//! Sprite sheets for games: layers packed into one sheet with a frame list, and a sheet cut back
//! into layers.

use photocraft_algo::resample::{crop_surface, translate_surface};
use photocraft_color::PixelFormat;
use photocraft_doc::{Document, Layer, LayerContent};
use photocraft_geom::{Rect, Size};
use photocraft_raster::Surface;
use serde_json::{Value, json};

use super::file_cmds::{flattened_checked, native_doc, str_param};
use crate::color_cmds::ColorExt;
use crate::commands::CommandSpec;
use crate::file_cmds::{SaveOpts, encode, join, sanitize, stem, write_file};
use crate::{EngineError, Result, Session};

const NEW_SHEET: &str = "image.sprites.sheetFromLayers";
const EXPORT_SHEET: &str = "file.export.spriteSheet";
const SLICE: &str = "image.sprites.sliceSheet";

/// The largest side of a sheet: what graphics cards take as one texture.
const MAX_SIDE: i64 = 16_384;
/// The most frames one sheet holds or is cut into.
const MAX_FRAMES: usize = 4096;

/// One layer as a frame: its pixels at the canvas position, and the part of the canvas kept.
struct Frame {
    name: String,
    surface: Surface,
    source: Rect,
}

/// A packed sheet: each frame's pixels in the sheet, in frame order.
struct Sheet {
    frames: Vec<Frame>,
    cells: Vec<Rect>,
    size: (u32, u32),
    canvas: Size,
}

fn whole(p: &Value, key: &str, default: i64, lo: i64, hi: i64) -> i64 {
    p.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).map_or(default, |v| v.round() as i64).clamp(lo, hi)
}

/// Top-left corners of `sizes` in rows no wider than `width` (each at least one frame), tallest
/// first, and the area they use.
fn shelves(sizes: &[(i64, i64)], width: i64, gap: i64) -> (Vec<(i64, i64)>, (i64, i64)) {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(sizes[i].1));
    let mut at = vec![(0, 0); sizes.len()];
    let (mut x, mut y, mut row, mut used) = (gap, gap, 0, (0, 0));
    for i in order {
        let (w, h) = sizes[i];
        if x > gap && x + w + gap > width {
            (x, y, row) = (gap, y + row + gap, 0);
        }
        at[i] = (x, y);
        used = (used.0.max(x + w + gap), used.1.max(y + h + gap));
        x += w + gap;
        row = row.max(h);
    }
    (at, used)
}

/// The visible top-level layers of the active document as a sheet. A group is one frame.
fn pack(s: &Session, p: &Value, cmd: &str) -> Result<Sheet> {
    let bad = |msg: String| EngineError::BadParams { cmd: cmd.into(), msg };
    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let canvas = doc.bounds();
    let background = doc.background().map(|l| l.id);
    let mut layers: Vec<&Layer> = doc
        .layers
        .iter()
        .filter(|l| l.visible && Some(l.id) != background && !matches!(l.content, LayerContent::Adjustment(_) | LayerContent::Filter(_)))
        .collect();
    if layers.is_empty() {
        return Err(EngineError::Other("a sprite sheet needs at least one visible layer besides the Background".into()));
    }
    if layers.len() > MAX_FRAMES {
        return Err(EngineError::Other(format!("a sprite sheet holds at most {MAX_FRAMES} frames")));
    }
    match p.get("order").and_then(Value::as_str).unwrap_or("bottomToTop") {
        "bottomToTop" => {}
        "topToBottom" => layers.reverse(),
        other => return Err(bad(format!("unknown order `{other}`"))),
    }
    let packed = match p.get("layout").and_then(Value::as_str).unwrap_or("grid") {
        "grid" => false,
        "packed" => true,
        other => return Err(bad(format!("unknown layout `{other}`"))),
    };
    let trim = p.get("trim").and_then(Value::as_bool).unwrap_or(false);
    let format = PixelFormat::new(doc.mode, doc.depth, true);
    let mut frames = Vec::with_capacity(layers.len());
    let mut names = std::collections::HashMap::<String, u32>::new();
    for l in layers {
        let mut one = (**doc).clone();
        let mut only = l.clone();
        only.clipped = false;
        one.layers = vec![only].into();
        let surface = crop_surface(&flattened_checked(&one, format, cmd)?, canvas);
        let seen = surface.covered_bounds().intersect(&canvas);
        // Frames are looked up by name: a repeated one gets a number.
        let count = names.entry(l.name.clone()).or_insert(0);
        *count += 1;
        let name = if *count > 1 { format!("{} {count}", l.name) } else { l.name.clone() };
        frames.push(Frame { name, surface, source: if seen.is_empty() { Rect::new(0, 0, 1, 1) } else { seen } });
    }
    if !packed {
        // Every cell of a grid shows the same part of the canvas, so the frames stay in register.
        let all = if trim { frames.iter().fold(Rect::EMPTY, |a, f| a.union(&f.source)) } else { canvas };
        frames.iter_mut().for_each(|f| f.source = all);
    } else if !trim {
        frames.iter_mut().for_each(|f| f.source = canvas);
    }
    let gap = whole(p, "padding", 0, 0, 256);
    let sizes: Vec<(i64, i64)> = frames.iter().map(|f| (i64::from(f.source.width()), i64::from(f.source.height()))).collect();
    let columns = whole(p, "columns", 0, 0, 256);
    let widest = sizes.iter().map(|v| v.0).max().unwrap_or(1);
    let width = if columns > 0 {
        columns * (widest + gap) + gap
    } else if packed {
        let area: i64 = sizes.iter().map(|(w, h)| (w + gap) * (h + gap)).sum();
        ((area as f64).sqrt().ceil() as i64).max(widest + 2 * gap)
    } else {
        ((frames.len() as f64).sqrt().ceil() as i64) * (widest + gap) + gap
    };
    let (at, mut used) = shelves(&sizes, width, gap);
    if p.get("powerOfTwo").and_then(Value::as_bool).unwrap_or(false) {
        used = ((used.0.max(1) as u64).next_power_of_two() as i64, (used.1.max(1) as u64).next_power_of_two() as i64);
    }
    if used.0 > MAX_SIDE || used.1 > MAX_SIDE {
        return Err(EngineError::Other(format!("the sheet would be {}×{}; the limit is {MAX_SIDE} on a side", used.0, used.1)));
    }
    let cells = at.iter().zip(&sizes).map(|(&(x, y), &(w, h))| Rect::new(x as i32, y as i32, (x + w) as i32, (y + h) as i32)).collect();
    Ok(Sheet { frames, cells, size: (used.0 as u32, used.1 as u32), canvas: doc.size })
}

impl Sheet {
    /// The sheet as a document with one layer per frame, first frame at the bottom.
    fn document(&self, source: &Document, name: String) -> Document {
        let mut doc = Document::new(name, Size::new(self.size.0, self.size.1), source.mode, source.depth);
        doc.icc_profile = source.icc_profile.clone();
        doc.resolution_dpi = source.resolution_dpi;
        for (f, cell) in self.frames.iter().zip(&self.cells) {
            let pixels = translate_surface(&crop_surface(&f.surface, f.source), cell.x0 - f.source.x0, cell.y0 - f.source.y0);
            doc.layers.push(Layer::new(f.name.clone(), LayerContent::Raster(pixels)));
        }
        doc
    }

    /// The frame list game engines and sprite tools read, in frame order: a rectangle per frame.
    fn frame_list(&self, image: &str) -> Value {
        let xywh = |r: &Rect| json!({"x": r.x0, "y": r.y0, "w": r.width(), "h": r.height()});
        let frames: Vec<Value> = self
            .frames
            .iter()
            .zip(&self.cells)
            .map(|(f, cell)| {
                let trimmed = (f.source.width(), f.source.height()) != (self.canvas.width, self.canvas.height);
                json!({
                    "filename": f.name,
                    "frame": xywh(cell),
                    "rotated": false,
                    "trimmed": trimmed,
                    "spriteSourceSize": xywh(&f.source),
                    "sourceSize": {"w": self.canvas.width, "h": self.canvas.height},
                })
            })
            .collect();
        json!({
            "frames": frames,
            "meta": {"image": image, "format": "RGBA8888", "size": {"w": self.size.0, "h": self.size.1}, "scale": 1},
        })
    }
}

fn new_sheet(s: &mut Session, p: &Value) -> Result<Value> {
    let sheet = pack(s, p, NEW_SHEET)?;
    let source = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let name = format!("{} sheet", stem(&source.name));
    let doc = sheet.document(source, name.clone());
    let list = sheet.frame_list(&format!("{}.png", sanitize(&name)));
    let (index, _) = s.open_document(doc, None);
    Ok(json!({"document": index, "sheet": list}))
}

fn export_sheet(s: &mut Session, p: &Value) -> Result<Value> {
    let dir = str_param(p, "dir", EXPORT_SHEET).map_err(|_| EngineError::Other("Please specify destination.".into()))?.to_string();
    #[cfg(not(target_arch = "wasm32"))]
    if !std::path::Path::new(&dir).is_dir() {
        return Err(EngineError::Other(format!("Destination does not exist: {dir}")));
    }
    let sheet = pack(s, p, EXPORT_SHEET)?;
    let source = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let name = p.get("name").and_then(Value::as_str).filter(|v| !v.trim().is_empty()).map_or_else(|| format!("{} sheet", stem(&source.name)), str::to_owned);
    let name = sanitize(&name);
    let (image, data) = (format!("{name}.png"), format!("{name}.json"));
    let bytes = encode(&sheet.document(source, name), &image, SaveOpts::default())?.0;
    let list = serde_json::to_vec_pretty(&sheet.frame_list(&image)).map_err(|e| EngineError::Other(e.to_string()))?;
    write_file(&join(&dir, &image), &bytes)?;
    write_file(&join(&dir, &data), &list)?;
    Ok(json!({"files": [join(&dir, &image), join(&dir, &data)], "frames": sheet.frames.len(), "width": sheet.size.0, "height": sheet.size.1}))
}

fn slice(s: &mut Session, p: &Value) -> Result<Value> {
    let source = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let (w, h) = (i64::from(source.size.width), i64::from(source.size.height));
    let (margin, gap) = (whole(p, "margin", 0, 0, 4096), whole(p, "spacing", 0, 0, 4096));
    // A cell size of 0 is worked out from the number of columns or rows.
    let side = |cell: &str, count: &str, len: i64| {
        let n = whole(p, count, 4, 1, MAX_FRAMES as i64);
        match whole(p, cell, 0, 0, MAX_SIDE) {
            0 => (len - 2 * margin - (n - 1) * gap) / n,
            size => size,
        }
    };
    let (cw, ch) = (side("cellWidth", "columns", w), side("cellHeight", "rows", h));
    if cw < 1 || ch < 1 {
        return Err(EngineError::BadParams { cmd: SLICE.into(), msg: "the cells would be smaller than one pixel".into() });
    }
    let fits = |len: i64, cell: i64| ((len - 2 * margin + gap) / (cell + gap)).max(0);
    let (columns, rows) = (fits(w, cw), fits(h, ch));
    if columns * rows == 0 {
        return Err(EngineError::Other(format!("no {cw}×{ch} cell fits the {w}×{h} document")));
    }
    if columns * rows > MAX_FRAMES as i64 {
        return Err(EngineError::Other(format!("that makes {} cells; the limit is {MAX_FRAMES}", columns * rows)));
    }
    let skip = p.get("skipEmpty").and_then(Value::as_bool).unwrap_or(true);
    let sheet = flattened_checked(source, PixelFormat::new(source.mode, source.depth, true), SLICE)?;
    let base = stem(&source.name);
    let mut doc = Document::new(format!("{base} frames"), Size::new(cw as u32, ch as u32), source.mode, source.depth);
    doc.icc_profile = source.icc_profile.clone();
    doc.resolution_dpi = source.resolution_dpi;
    for i in 0..columns * rows {
        let (x, y) = ((margin + (i % columns) * (cw + gap)) as i32, (margin + (i / columns) * (ch + gap)) as i32);
        let cell = crop_surface(&sheet, Rect::new(x, y, x + cw as i32, y + ch as i32));
        if skip && cell.covered_bounds().is_empty() {
            continue;
        }
        doc.layers.push(Layer::new(format!("{base} {:03}", i + 1), LayerContent::Raster(translate_surface(&cell, -x, -y))));
    }
    if doc.layers.is_empty() {
        return Err(EngineError::Other("every cell is empty".into()));
    }
    let frames = doc.layers.len();
    let (index, _) = s.open_document(doc, None);
    Ok(json!({"document": index, "frames": frames, "columns": columns, "rows": rows, "cellWidth": cw, "cellHeight": ch}))
}

fn has_doc(s: &Session) -> std::result::Result<(), String> {
    s.active().map(|_| ()).ok_or_else(|| "no document open".into())
}

/// The command specs.
pub fn specs() -> Vec<CommandSpec> {
    let spec = |id, label, menu, params, enabled, run| CommandSpec { id, label, menu, shortcut: None, params, enabled, run, journal: true };
    vec![
        spec(
            EXPORT_SHEET,
            "Sprite Sheet…",
            &["File", "Export"],
            r##"{"dir":text,"name":text,"layout":"grid|packed","columns":0..256=0,"padding":0..256=0,"trim":bool=false,"powerOfTwo":bool=false,"order":"bottomToTop|topToBottom"}"##,
            native_doc,
            export_sheet,
        ),
        spec(
            NEW_SHEET,
            "Sheet from Layers…",
            &["Image", "Sprites"],
            r##"{"layout":"grid|packed","columns":0..256=0,"padding":0..256=0,"trim":bool=false,"powerOfTwo":bool=false,"order":"bottomToTop|topToBottom"}"##,
            has_doc,
            new_sheet,
        ),
        spec(
            SLICE,
            "Slice Sheet to Layers…",
            &["Image", "Sprites"],
            r##"{"columns":1..256=4,"rows":1..256=4,"cellWidth":0..16384=0,"cellHeight":0..16384=0,"margin":0..4096=0,"spacing":0..4096=0,"skipEmpty":bool=true}"##,
            has_doc,
            slice,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLOURS: [[f32; 4]; 5] = [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0], [1.0, 1.0, 0.0, 1.0], [0.0, 1.0, 1.0, 1.0]];

    /// Five layers on a 20×16 canvas, each a differently sized and coloured block.
    fn session() -> Session {
        let mut s = crate::session();
        s.execute("file.new", json!({"width": 20, "height": 16, "name": "Hero"})).unwrap();
        s.edit("Frames", |doc, _| {
            for (i, c) in COLOURS.iter().enumerate() {
                let mut pixels = Surface::new(PixelFormat::new(doc.mode, doc.depth, true));
                let i = i as i32;
                pixels.fill_rect(Rect::new(2 + i, 3, 8 + 2 * i, 6 + 2 * i), c);
                doc.layers.push(Layer::new("walk", LayerContent::Raster(pixels)));
            }
            Ok(())
        })
        .unwrap();
        s
    }

    fn picture(s: &Session) -> Surface {
        crate::file_cmds::flattened(&s.active().unwrap().doc, PixelFormat::RGBA8)
    }

    #[test]
    fn a_sheet_sliced_again_gives_back_the_frames() {
        for padding in [0, 3] {
            let mut s = session();
            let sheet = s.execute(NEW_SHEET, json!({"padding": padding})).unwrap();
            let size = s.active().unwrap().doc.size;
            assert_eq!((size.width, size.height), (3 * 20 + 4 * padding, 2 * 16 + 3 * padding));
            assert_eq!(sheet["sheet"]["frames"].as_array().unwrap().len(), 5);
            let r = s.execute(SLICE, json!({"cellWidth": 20, "cellHeight": 16, "margin": padding, "spacing": padding})).unwrap();
            assert_eq!(r["frames"], 5, "the empty sixth cell is skipped: {r}");
            for (i, c) in COLOURS.iter().enumerate() {
                let layer = &s.active().unwrap().doc.layers[i];
                let pixels = layer.surface().unwrap();
                let k = i as i32;
                assert_eq!(pixels.covered_bounds(), Rect::new(2 + k, 3, 8 + 2 * k, 6 + 2 * k), "frame {i}");
                assert_eq!(pixels.rgba(3 + k, 4), *c);
            }
        }
    }

    #[test]
    fn packed_frames_never_overlap_and_the_list_says_where_they_are() {
        let mut s = session();
        let r = s.execute(NEW_SHEET, json!({"layout": "packed", "trim": true, "padding": 1, "powerOfTwo": true})).unwrap();
        let size = s.active().unwrap().doc.size;
        assert!(size.width.is_power_of_two() && size.height.is_power_of_two());
        let sheet = picture(&s);
        let mut seen: Vec<Rect> = Vec::new();
        for (f, c) in r["sheet"]["frames"].as_array().unwrap().iter().zip(COLOURS) {
            let n = |k: &str| f["frame"][k].as_i64().unwrap() as i32;
            let cell = Rect::new(n("x"), n("y"), n("x") + n("w"), n("y") + n("h"));
            assert!(seen.iter().all(|o| o.intersect(&cell).is_empty()));
            assert!(cell.x1 <= size.width as i32 && cell.y1 <= size.height as i32);
            assert_eq!((sheet.rgba(cell.x0, cell.y0), sheet.rgba(cell.x1 - 1, cell.y1 - 1)), (c, c));
            seen.push(cell);
        }
        assert_eq!(seen.len(), 5);
    }

    #[test]
    fn exporting_writes_the_picture_and_its_list() {
        let mut s = session();
        let dir = std::env::temp_dir().join(format!("sprites-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let r = s.execute(EXPORT_SHEET, json!({"dir": dir.to_string_lossy(), "name": "hero/walk"})).unwrap();
        let list: Value = serde_json::from_slice(&std::fs::read(r["files"][1].as_str().unwrap()).unwrap()).unwrap();
        assert!(dir.join(list["meta"]["image"].as_str().unwrap()).is_file());
        assert_eq!(list["frames"].as_array().unwrap().len(), 5);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(s.documents().len(), 1, "exporting opens nothing");
    }

    #[test]
    fn impossible_sheets_are_refused() {
        let mut s = session();
        assert!(s.execute(SLICE, json!({"cellWidth": 500, "cellHeight": 500})).is_err());
        assert!(s.execute(SLICE, json!({"columns": 256, "rows": 256})).is_err());
        let mut empty = crate::session();
        empty.execute("file.new", json!({"width": 8, "height": 8})).unwrap();
        assert!(empty.execute(NEW_SHEET, json!({})).is_err());
    }
}
