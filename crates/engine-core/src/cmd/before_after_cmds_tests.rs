//! Before and After: the files it writes are read back and compared with the two pictures.

use craft_video::h264::{Encoder, EncoderConfig, PacketFormat, RateControl};
use serde_json::{Value, json};

use super::*;

/// A white document painted red since it was opened.
fn session(w: u32, h: u32) -> Session {
    let mut s = crate::session();
    s.execute("file.new", json!({"width": w, "height": h, "name": "Trip"})).unwrap();
    s.edit("Paint", |doc, _| {
        doc.layers[0].surface_mut().unwrap().fill_rect(Rect::new(0, 0, w as i32, h as i32), &[1.0, 0.0, 0.0, 1.0]);
        Ok(())
    })
    .unwrap();
    s
}

fn folder() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

/// Runs the export into `dir` and returns its answer and the file.
fn run(s: &mut Session, dir: &tempfile::TempDir, extra: Value) -> (Value, Vec<u8>) {
    let mut p = json!({"dir": dir.path().to_string_lossy(), "labels": false});
    p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    let r = s.execute(CMD, p).unwrap();
    let bytes = std::fs::read(r["path"].as_str().unwrap()).unwrap();
    assert_eq!(r["bytes"].as_u64(), Some(bytes.len() as u64));
    (r, bytes)
}

fn opened(path: &str) -> (Surface, (u32, u32)) {
    let doc = photocraft_io::import(path, &std::fs::read(path).unwrap()).unwrap().document;
    (flattened(&doc, PixelFormat::RGBA8), (doc.size.width, doc.size.height))
}

fn near(c: [f32; 4], to: [f32; 3]) -> bool {
    c.iter().zip(to).all(|(a, b)| (a - b).abs() < 0.06)
}

const WHITE: [f32; 3] = [1.0, 1.0, 1.0];
const RED: [f32; 3] = [1.0, 0.0, 0.0];

#[test]
fn a_picture_shows_the_old_side_the_line_and_the_new_side() {
    let mut s = session(400, 300);
    let before = s.active().unwrap().doc.clone();
    let dir = folder();
    for save in ["png", "jpeg"] {
        let (r, _) = run(&mut s, &dir, json!({"save": save, "position": 25}));
        let (px, size) = opened(r["path"].as_str().unwrap());
        assert_eq!(size, (400, 300));
        assert!(near(px.rgba(40, 20), WHITE) && near(px.rgba(80, 280), WHITE), "{save}");
        assert!(near(px.rgba(120, 20), RED) && near(px.rgba(390, 280), RED), "{save}");
        // The line is white where the new picture would be red.
        assert!(near(px.rgba(100, 20), WHITE), "{save}");
    }
    let (r, _) = run(&mut s, &dir, json!({"save": "png", "line": "horizontal", "position": 50}));
    let (px, _) = opened(r["path"].as_str().unwrap());
    assert!(near(px.rgba(5, 5), WHITE) && near(px.rgba(395, 100), WHITE) && near(px.rgba(5, 295), RED));
    assert!(Arc::ptr_eq(&s.active().unwrap().doc, &before), "the document is untouched");
}

#[test]
fn files_are_never_replaced_and_are_named_after_the_document() {
    let mut s = session(64, 64);
    let dir = folder();
    let name = |r: &Value| crate::file_cmds::file_name(r["path"].as_str().unwrap());
    let (first, bytes) = run(&mut s, &dir, json!({"save": "png"}));
    let (second, _) = run(&mut s, &dir, json!({"save": "png", "position": 10}));
    assert_eq!((name(&first), name(&second)), ("Trip before and after.png".into(), "Trip before and after-2.png".into()));
    assert_eq!(std::fs::read(first["path"].as_str().unwrap()).unwrap(), bytes);
    let (own, _) = run(&mut s, &dir, json!({"save": "jpeg", "name": "post"}));
    assert_eq!(name(&own), "post.jpg");
}

#[test]
fn labels_are_drawn_on_their_own_sides() {
    let mut s = session(600, 400);
    let dir = folder();
    let (r, _) = run(&mut s, &dir, json!({"save": "png", "labels": true}));
    let (px, _) = opened(r["path"].as_str().unwrap());
    let dark =
        |xs: std::ops::Range<i32>, ys: std::ops::Range<i32>| ys.flat_map(|y| xs.clone().map(move |x| (x, y))).filter(|(x, y)| px.rgba(*x, *y)[0] < 0.6).count();
    assert!(dark(0..200, 340..400) > 200 && dark(400..600, 340..400) > 200, "a plate in each bottom corner");
    assert_eq!(dark(0..600, 0..150), 0);
}

#[test]
fn an_untouched_picture_and_a_missing_source_say_why() {
    let mut s = crate::session();
    let dir = folder();
    let p = json!({"dir": dir.path().to_string_lossy()});
    s.execute("file.new", json!({"width": 64, "height": 64})).unwrap();
    assert!(s.execute(CMD, p.clone()).unwrap_err().to_string().contains("Nothing has been changed"));
    let mut s = session(64, 64);
    s.execute("history.deleteSnapshot", json!({"snapshot": 0})).unwrap();
    assert!(s.execute(CMD, p).unwrap_err().to_string().contains("History panel"));
    assert!(s.execute(CMD, json!({})).unwrap_err().to_string().contains("destination"));
    assert!(s.execute(CMD, json!({"dir": dir.path().join("none").to_string_lossy()})).unwrap_err().to_string().contains("does not exist"));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn another_step_marked_in_the_history_is_the_old_picture() {
    let mut s = session(64, 64);
    s.edit("Paint", |doc, _| {
        doc.layers[0].surface_mut().unwrap().fill_rect(Rect::new(0, 0, 64, 64), &[0.0, 0.0, 1.0, 1.0]);
        Ok(())
    })
    .unwrap();
    s.execute("history.setSource", json!({"state": 1})).unwrap();
    let dir = folder();
    let (r, _) = run(&mut s, &dir, json!({"save": "png"}));
    let (px, _) = opened(r["path"].as_str().unwrap());
    assert!(near(px.rgba(4, 4), RED) && near(px.rgba(60, 4), [0.0, 0.0, 1.0]));
}

#[test]
fn a_gif_frame_by_frame_is_the_picture_with_the_line_there() {
    let mut s = session(200, 120);
    let dir = folder();
    for level in ["vertical", "horizontal"] {
        let (r, bytes) = run(&mut s, &dir, json!({"save": "gif", "seconds": 2, "line": level}));
        assert_eq!((r["width"].as_u64(), r["height"].as_u64()), (Some(200), Some(120)));
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(&bytes[..]).unwrap();
        let mut canvas = vec![[0u8; 4]; 200 * 120];
        let mut frames = 0;
        while let Some(frame) = decoder.read_next_frame().unwrap() {
            assert_eq!((frame.delay, frame.dispose), (5, gif::DisposalMethod::Keep));
            for (i, px) in frame.buffer.as_chunks::<4>().0.iter().enumerate() {
                let (x, y) = (usize::from(frame.left) + i % usize::from(frame.width), usize::from(frame.top) + i / usize::from(frame.width));
                canvas[y * 200 + x] = [px[0], px[1], px[2], px[3]];
            }
            let (length, at) = if level == "vertical" { (200.0, 0) } else { (120.0, 1) };
            let place = sweep(frames, 40, length);
            for (x, y) in [(3, 3), (60, 20), (100, 10), (140, 110), (196, 116)] {
                let along = [x, y][at] as f64 + 0.5 - place;
                if along.abs() < 12.0 {
                    continue;
                }
                let want = if along < 0.0 { WHITE } else { RED };
                assert!(near(canvas[y * 200 + x].map(|v| f32::from(v) / 255.0), want), "{level} frame {frames} at {x},{y}");
            }
            frames += 1;
        }
        assert_eq!(frames, 40);
        assert_eq!(decoder.repeat(), gif::Repeat::Infinite);
    }
}

#[test]
fn a_clip_plays_the_line_across_the_picture() {
    let mut s = session(322, 181);
    let dir = folder();
    let (r, bytes) = run(&mut s, &dir, json!({"save": "mp4", "seconds": 2}));
    // The sides are made even.
    assert_eq!((r["width"].as_u64(), r["height"].as_u64()), (Some(322), Some(180)));
    let file = craft_media::isobmff::open(bytes.as_slice()).unwrap();
    let [track] = &file.tracks[..] else { panic!("one track") };
    assert_eq!((track.width, track.height, track.samples.len()), (322, 180, 60));
    assert_eq!(track.duration, u64::from(track.timescale) * 2);
    let config = Encoder::new({
        let mut c = EncoderConfig::new(322, 180, CLIP_FPS, 1);
        c.format = PacketFormat::LengthPrefixed;
        c.rate = RateControl::Crf(19.0);
        c.bframes = 0;
        c.keyint = CLIP_FPS;
        c
    })
    .unwrap()
    .avcc();
    let mut decoder = craft_video::h264::decode::Decoder::from_avcc(&config).unwrap();
    let mut shown = Vec::new();
    for i in 0..60 {
        shown.extend(decoder.decode(&file.read_sample(bytes.as_slice(), 0, i).unwrap(), i as i64).unwrap());
    }
    shown.extend(decoder.flush());
    assert_eq!(shown.len(), 60);
    // White is 235, and BT.709 red 63.
    for (i, frame) in shown.iter().enumerate() {
        let place = sweep(i, 60, 322.0);
        for x in [10usize, 80, 161, 240, 312] {
            let along = x as f64 + 0.5 - place;
            if along.abs() < 12.0 {
                continue;
            }
            let y = i32::from(frame.y[20 * frame.y_stride + x]);
            let want = if along < 0.0 { 235 } else { 63 };
            assert!((y - want).abs() < 8, "frame {i} at {x}: {y}, not {want}");
        }
    }
}

#[test]
fn the_sweep_loops_from_the_middle_and_stays_inside() {
    let places: Vec<f64> = (0..=80).map(|i| sweep(i, 80, 1000.0)).collect();
    assert_eq!((places[0], places[80]), (500.0, 500.0));
    assert_eq!((places[20], places[60]), (960.0, 40.0));
    assert!(places.windows(2).all(|p| (p[1] - p[0]).abs() <= 37.0), "no jumps");
}

#[test]
fn the_old_picture_covers_a_canvas_of_another_shape() {
    assert_eq!(shown_part((400, 300), (800, 600)), [0.0, 0.0, 1.0, 1.0]);
    assert_eq!(shown_part((400, 200), (100, 100)), [0.25, 0.0, 0.75, 1.0]);
    assert_eq!(shown_part((100, 200), (100, 100)), [0.0, 0.25, 1.0, 0.75]);
    let mut s = session(300, 200);
    s.execute("image.canvasSize", json!({"width": 200, "height": 200})).unwrap();
    let dir = folder();
    let (r, _) = run(&mut s, &dir, json!({"save": "png"}));
    let (px, size) = opened(r["path"].as_str().unwrap());
    assert_eq!(size, (200, 200));
    assert!(near(px.rgba(2, 2), WHITE) && near(px.rgba(197, 197), RED));
}

#[test]
fn clips_are_kept_to_a_size_that_can_be_posted() {
    let size = |save: &str, side: u32, from| Settings::read(&json!({"save": save, "longestSide": side})).unwrap().size(from);
    assert_eq!(size("jpeg", 0, (6000, 4000)), (6000, 4000));
    assert_eq!(size("mp4", 0, (6000, 4000)), (1920, 1280));
    assert_eq!(size("gif", 0, (6000, 4000)), (720, 480));
    assert_eq!(size("png", 3000, (6000, 4000)), (3000, 2000));
    assert_eq!(size("mp4", 0, (301, 201)), (300, 200));
    // Never enlarged, and never more than a 4K frame.
    assert_eq!(size("jpeg", 8000, (600, 400)), (600, 400));
    let (w, h) = size("mp4", 8192, (8000, 8000));
    assert!(u64::from(w) * u64::from(h) <= CLIP_PIXELS && w == h);
}
