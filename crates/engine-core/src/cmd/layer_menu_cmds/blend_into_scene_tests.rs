use super::*;
use photocraft_doc::Document;

const W: i32 = 240;
const H: i32 = 180;

/// A dim, warm scene lit from the left, with a cold bright block standing in it.
fn session() -> Session {
    let mut s = crate::session();
    s.execute("file.new", json!({"width": W, "height": H, "background": "white"})).unwrap();
    s.execute("layer.new.layer", json!({"name": "Block"})).unwrap();
    s.edit("Paint", |doc, _| {
        let scene: Vec<f32> = (0..H)
            .flat_map(|_| 0..W)
            .flat_map(|x| {
                let l = 0.62 - 0.45 * x as f32 / W as f32;
                [l * 1.15, l * 0.85, l * 0.45, 1.0]
            })
            .collect();
        let bottom = doc.layers[0].surface_mut().unwrap();
        let n = bottom.channels();
        let scene: Vec<f32> = scene.as_chunks::<4>().0.iter().flat_map(|c| c[..n].to_vec()).collect();
        bottom.write_region(Rect::new(0, 0, W, H), &scene);
        let block: Vec<f32> = (0..70 * 50).flat_map(|i| if (i / 5) % 2 == 0 { [0.75, 0.85, 1.0, 1.0] } else { [0.5, 0.6, 0.8, 1.0] }).collect();
        doc.layers[1].surface_mut().unwrap().write_region(Rect::new(90, 60, 140, 130), &block);
        Ok(())
    })
    .unwrap();
    s
}

fn doc(s: &Session) -> &Document {
    &s.active().unwrap().doc
}

fn mean(l: &Layer, r: Rect) -> [f32; 3] {
    let mut sum = [0.0; 3];
    for (x, y) in (r.y0..r.y1).flat_map(|y| (r.x0..r.x1).map(move |x| (x, y))) {
        let c = l.surface().unwrap().rgba(x, y);
        (0..3).for_each(|i| sum[i] += c[i] / (r.width() * r.height()) as f32);
    }
    sum
}

#[test]
fn the_layer_takes_the_colour_and_light_of_the_scene_and_throws_a_shadow() {
    let mut s = session();
    let made = s.execute(ID, json!({})).unwrap();
    let names: Vec<&str> = doc(&s).layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names[1..], ["Block", "Block Shadow", "Block in Scene"]);
    assert_eq!(made["reflection"], Value::Null);
    let [old, shadow, new] = [1, 2, 3].map(|i| &doc(&s).layers[i]);
    assert!(!old.visible && new.visible && s.active().unwrap().active_layer == Some(new.id));
    let inner = Rect::new(100, 70, 130, 120);
    let (before, after) = (mean(old, inner), mean(new, inner));
    assert!(after[2] - after[0] < before[2] - before[0] - 0.08, "warmer: {before:?} {after:?}");
    assert!(after.iter().sum::<f32>() < before.iter().sum::<f32>() - 0.15, "darker: {before:?} {after:?}");
    // The light comes from the left, so the shadow falls to the right of the foot.
    let dark = shadow.surface().unwrap();
    assert_eq!(shadow.blend, BlendMode::Multiply);
    assert!(dark.rgba(143, 122)[3] > dark.rgba(86, 122)[3] + 0.1, "{:?} {:?}", dark.rgba(143, 122), dark.rgba(86, 122));
    s.execute("edit.undo", json!({})).unwrap();
    assert!(doc(&s).layers.len() == 2 && doc(&s).layers[1].visible, "one undo step");
}

#[test]
fn at_zero_the_pixels_stay_and_a_reflection_can_be_asked_for() {
    let mut s = session();
    let none = json!({"color": 0, "light": 0, "edges": 0, "shadow": 0, "reflection": 80});
    let made = s.execute(ID, none).unwrap();
    assert_eq!(made["shadow"], Value::Null);
    let [old, mirror, new] = [1, 2, 3].map(|i| &doc(&s).layers[i]);
    for (x, y) in [(95, 65), (120, 100), (139, 129)] {
        let (a, b) = (old.surface().unwrap().rgba(x, y), new.surface().unwrap().rgba(x, y));
        assert!((0..4).all(|i| (a[i] - b[i]).abs() < 0.006), "{a:?} {b:?}");
    }
    let mirror = mirror.surface().unwrap();
    assert!(mirror.rgba(115, 131)[3] > 0.4 && mirror.rgba(115, 131)[3] > mirror.rgba(115, 150)[3], "it fades away from the foot");
    assert!(mirror.rgba(115, 128)[3] == 0.0);
}

#[test]
fn a_masked_and_a_clear_scene_are_handled() {
    let mut s = session();
    s.execute("select.rect", json!({"x": 90, "y": 60, "width": 25, "height": 70})).unwrap();
    s.execute("layer.layerMask.revealSelection", json!({})).unwrap();
    s.execute(ID, json!({"shadow": 0})).unwrap();
    let new = doc(&s).layers.last().unwrap().surface().unwrap();
    assert!(new.rgba(100, 90)[3] > 0.99 && new.rgba(130, 90)[3] < 0.01, "what the mask hides stays hidden");

    let mut s = session();
    let bottom = doc(&s).layers[0].id;
    s.execute("layer.setProps", json!({"layer": bottom.0, "visible": false})).unwrap();
    assert!(s.execute(ID, json!({})).unwrap_err().to_string().contains("nothing shows below"));
    assert_eq!(doc(&s).layers.len(), 2);
}
