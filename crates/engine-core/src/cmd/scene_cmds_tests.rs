use super::*;

/// A document of `w` by `h` with a clear layer over white.
fn session(w: u32, h: u32) -> Session {
    let mut s = crate::session();
    s.execute("file.new", json!({"width": w, "height": h, "background": "white"})).unwrap();
    s.execute("layer.new.layer", json!({})).unwrap();
    s
}

fn paint(s: &mut Session, layer: usize, r: Rect, colour: impl Fn(i32, i32) -> [f32; 4]) {
    s.edit("Paint", |doc, _| {
        let px: Vec<f32> = (r.y0..r.y1).flat_map(|y| (r.x0..r.x1).map(move |x| (x, y))).flat_map(|(x, y)| colour(x, y)).collect();
        doc.layers[layer].surface_mut().unwrap().write_region(r, &px);
        Ok(())
    })
    .unwrap();
}

fn layer(s: &Session, i: usize) -> &Layer {
    &s.active().unwrap().doc.layers[i]
}

#[test]
fn a_transition_fades_the_sides_that_end_inside_the_picture() {
    let mut s = session(200, 100);
    paint(&mut s, 1, Rect::new(80, 0, 200, 100), |_, _| [0.2, 0.4, 0.6, 1.0]);
    s.execute(TRANSITION, json!({"width": 50})).unwrap();
    let at = |s: &Session, x| layer(s, 1).mask.as_ref().unwrap().value(x, 50);
    assert!(at(&s, 81) < 0.02 && at(&s, 199) > 0.99);
    assert!((at(&s, 110) - 0.5).abs() < 0.06, "{}", at(&s, 110));
    assert!((81..199).all(|x| at(&s, x + 1) >= at(&s, x) - 0.005), "it only gets denser");
    // Another side adds to the mask, and can also start a new one.
    s.execute(TRANSITION, json!({"side": "right", "width": 50})).unwrap();
    assert!(at(&s, 81) < 0.02 && at(&s, 198) < 0.02 && at(&s, 140) > 0.9);
    s.execute(TRANSITION, json!({"side": "right", "width": 50, "replaceMask": true})).unwrap();
    assert!(at(&s, 81) > 0.99 && at(&s, 198) < 0.02);
}

#[test]
fn refining_softens_a_rough_mask_along_the_picture() {
    let mut s = session(120, 120);
    let inside = |x: i32, y: i32| (x - 60).pow(2) + (y - 60).pow(2) < 900;
    paint(&mut s, 1, Rect::new(0, 0, 120, 120), |x, y| if inside(x, y) { [0.8, 0.2, 0.1, 1.0] } else { [0.1, 0.7, 0.3, 1.0] });
    // The mask is cut 3 pixels too wide.
    s.execute("select.rect", json!({"x": 27, "y": 27, "width": 66, "height": 66, "ellipse": true})).unwrap();
    s.execute("layer.layerMask.revealSelection", json!({})).unwrap();
    let edge = |s: &Session| layer(s, 1).mask.as_ref().unwrap().value(92, 60);
    let before = edge(&s);
    s.execute(REFINE, json!({"radius": 8})).unwrap();
    assert!(edge(&s) < before - 0.3, "{} from {before}", edge(&s));
    assert!(layer(&s, 1).mask.as_ref().unwrap().value(60, 60) > 0.99);
}

#[test]
fn refining_needs_a_cutout() {
    let mut s = session(40, 40);
    paint(&mut s, 1, Rect::new(0, 0, 40, 40), |_, _| [0.5, 0.5, 0.5, 1.0]);
    assert!(s.execute(REFINE, json!({})).unwrap_err().to_string().contains("no cutout yet"));
    // A cutout by its own transparency is one.
    let mut s = session(40, 40);
    paint(&mut s, 1, Rect::new(10, 10, 30, 30), |_, _| [0.5, 0.2, 0.1, 1.0]);
    s.execute(REFINE, json!({})).unwrap();
    let mask = layer(&s, 1).mask.as_ref().unwrap();
    assert!(mask.value(20, 20) > 0.99 && mask.value(5, 5) < 0.01);
}

#[test]
fn cleaning_up_deletes_empty_layers_and_names_the_rest() {
    let mut s = session(100, 80);
    paint(&mut s, 1, Rect::new(10, 10, 40, 40), |_, _| [0.85, 0.1, 0.1, 1.0]);
    s.execute("layer.new.layer", json!({})).unwrap();
    s.execute("layer.new.layer", json!({"name": "My sky"})).unwrap();
    paint(&mut s, 3, Rect::new(0, 0, 100, 30), |_, _| [0.2, 0.4, 0.9, 1.0]);
    s.execute("layer.new.layer", json!({})).unwrap();
    paint(&mut s, 4, Rect::new(50, 40, 60, 50), |_, _| [0.8, 0.1, 0.1, 1.0]);
    let done = s.execute(CLEAN_UP, json!({})).unwrap();
    assert_eq!(done, json!({"removed": 1, "renamed": 2}));
    let names: Vec<&str> = s.active().unwrap().doc.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Background", "Red Shape", "My sky", "Red Shape 2"]);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.active().unwrap().doc.layers.len(), 5, "one undo step");
}

#[test]
fn only_names_nobody_chose_are_replaced() {
    assert!(["Layer 3", "Layer 12 copy", "Layer 3 copy 2", "Background copy", "Layer"].iter().all(|n| unnamed(n)));
    assert!(["Layer mask idea", "Background", "Sky", "Sky copy", "Layers 2"].iter().all(|n| !unnamed(n)));
}

#[test]
fn denoising_needs_its_model_and_a_pixel_layer() {
    let mut s = session(60, 40);
    paint(&mut s, 1, Rect::new(0, 0, 60, 40), |x, y| {
        let v = 0.5 + if (x + y) % 2 == 0 { 0.05 } else { -0.05 };
        [v, v, v, 1.0]
    });
    if !photocraft_ml::Model::Enlarge.ready() {
        let e = s.execute(DENOISE, json!({})).unwrap_err().to_string();
        assert!(e.contains(photocraft_ml::Model::Enlarge.file()), "{e}");
        return;
    }
    s.execute(DENOISE, json!({"strength": 100})).unwrap();
    let rough = |l: &Layer| (10..50).map(|x| (l.surface().unwrap().rgba(x, 20)[0] - 0.5).abs()).sum::<f32>();
    assert_eq!(layer(&s, 2).name, "Layer 1 Denoised");
    assert!(rough(layer(&s, 2)) < rough(layer(&s, 1)) * 0.6, "{} from {}", rough(layer(&s, 2)), rough(layer(&s, 1)));
}
