use super::*;

const LAYOUTS: [&str; 5] = ["personRight", "personLeft", "personCenter", "textBehind", "fullPhoto"];

/// A photo-sized picture of an orange figure standing on the bottom edge of a flat blue ground.
fn session() -> Session {
    let mut s = crate::session();
    s.execute("file.new", json!({"width": 480, "height": 320, "name": "Trip"})).unwrap();
    s.edit("Paint", |doc, _| {
        let surface = doc.layers[0].surface_mut().unwrap();
        surface.fill_rect(Rect::new(0, 0, 480, 320), &[0.15, 0.3, 0.7, 1.0]);
        surface.fill_rect(Rect::new(180, 140, 300, 320), &[0.95, 0.5, 0.1, 1.0]);
        surface.fill_rect(Rect::new(205, 60, 275, 140), &[0.98, 0.6, 0.2, 1.0]);
        Ok(())
    })
    .unwrap();
    s
}

fn make(p: Value) -> Document {
    let mut s = session();
    s.execute(CMD, p).unwrap();
    (*s.active().unwrap().doc).clone()
}

fn layer<'a>(doc: &'a Document, name: &str) -> &'a Layer {
    doc.layers.iter().find(|l| l.name == name).unwrap_or_else(|| panic!("no layer {name}: {:?}", doc.layers.iter().map(|l| &l.name).collect::<Vec<_>>()))
}

fn at(doc: &Document, name: &str) -> usize {
    doc.layers.iter().position(|l| l.name == name).unwrap()
}

fn ink(doc: &Document, name: &str) -> Rect {
    layer(doc, name).surface().unwrap().content_bounds()
}

/// The visible part of the cut-out on the canvas.
fn person(doc: &Document) -> Rect {
    layer(doc, "Cutout").mask.as_ref().unwrap().surface.content_bounds().intersect(&doc.bounds())
}

#[test]
fn every_layout_and_size_makes_a_new_document_and_keeps_the_text_inside() {
    for size in ["video", "square", "vertical"] {
        for layout in LAYOUTS {
            let mut s = session();
            let before = s.active().unwrap().doc.clone();
            s.execute(CMD, json!({"title": "I built a house in one day", "subtitle": "no tools", "layout": layout, "size": size})).unwrap();
            assert_eq!(s.documents().len(), 2);
            assert!(Arc::ptr_eq(&before, &s.documents()[0].doc), "the picture is left alone");
            let doc = &s.active().unwrap().doc;
            assert_eq!((doc.size.width, doc.size.height), size_of(size).unwrap());
            for text in ["I BUILT A HOUSE IN ONE DAY", "NO TOOLS"] {
                let ink = ink(doc, text);
                assert!(!ink.is_empty() && doc.bounds().intersect(&ink) == ink, "{layout} {size}: {text} at {ink:?}");
            }
            assert!(ink(doc, "I BUILT A HOUSE IN ONE DAY").intersect(&ink(doc, "NO TOOLS")).is_empty(), "{layout} {size}: the texts overlap");
            assert_eq!(doc.layers.iter().any(|l| l.name == "Cutout"), layout != "fullPhoto");
        }
    }
}

#[test]
fn the_person_stands_on_the_side_and_the_layer_the_layout_names() {
    let title = json!({"title": "Wow"});
    let with = |key: &str, v: &str| {
        let mut p = title.clone();
        p[key] = json!(v);
        make(p)
    };
    let middle = |r: Rect| (r.x0 + r.x1) / 2;
    let (right, left) = (with("layout", "personRight"), with("layout", "personLeft"));
    assert!(middle(person(&right)) > 640 && middle(ink(&right, "WOW")) < 640);
    assert!(middle(person(&left)) < 640 && middle(ink(&left, "WOW")) > 640);
    // Cut off by the bottom of the photo, so standing on the bottom of the canvas.
    assert_eq!(person(&right).y1, 720);

    let behind = with("layout", "textBehind");
    assert!(at(&behind, "WOW") < at(&behind, "Cutout"));
    assert!(at(&right, "WOW") > at(&right, "Cutout"));
}

#[test]
fn settings_change_what_they_name() {
    let plain = json!({"title": "One two three four", "outline": 0, "glow": 0, "pop": false, "titleOutline": 0});
    let with = |changes: Value| {
        let mut p = plain.clone();
        p.as_object_mut().unwrap().extend(changes.as_object().unwrap().clone());
        make(p)
    };
    let base = make(plain.clone());
    let name = "ONE TWO THREE FOUR";
    let text = |doc: &Document, name: &str| match &layer(doc, name).content {
        LayerContent::Text(t) => t.clone(),
        _ => panic!("{name} is not type"),
    };
    assert!(!layer(&base, "Cutout").effects.enabled);
    assert!(layer(&with(json!({"outline": 80})), "Cutout").effects.enabled);
    assert!(with(json!({"pop": true})).layers.len() > base.layers.len());
    assert!(ink(&with(json!({"titleSize": 60})), name).height() < ink(&base, name).height());
    assert!(person(&with(json!({"personSize": 60}))).height() < person(&base).height());
    assert!(text(&base, name).runs.len() > text(&with(json!({"highlightLastLine": false})), name).runs.len());
    assert_eq!(text(&with(json!({"uppercase": false})), "One two three four").text.replace(['\n', '\r'], " "), "One two three four");
    for background in ["blur", "gradient", "rays", "color"] {
        assert!(!with(json!({"background": background})).layers.is_empty());
    }
}

#[test]
fn unusable_input_is_refused_and_no_text_is_fine() {
    let mut s = session();
    for bad in [json!({"layout": "sideways"}), json!({"size": "poster"}), json!({"background": "lava"}), json!({"font": "wobbly"})] {
        assert!(s.execute(CMD, bad).is_err());
    }
    assert_eq!(s.documents().len(), 1);
    assert!(make(json!({})).layers.iter().all(|l| !matches!(l.content, LayerContent::Text(_))));

    // Nothing to cut out: say so, and leave the layout without a cut-out working.
    let mut flat = crate::session();
    flat.execute("file.new", json!({"width": 64, "height": 48})).unwrap();
    let refused = flat.execute(CMD, json!({"title": "Hi"})).unwrap_err().to_string();
    assert!(refused.contains("Full Photo"), "{refused}");
    flat.execute(CMD, json!({"title": "Hi", "layout": "fullPhoto"})).unwrap();
}

#[test]
fn lines_are_about_the_same_length() {
    assert_eq!(broken("a b c d", 1), "a b c d");
    let two = broken("one two three four five six", 2);
    let lines: Vec<usize> = two.lines().map(str::len).collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].abs_diff(lines[1]) <= 5, "{two}");
    assert_eq!(broken("word", 3), "word");
    assert_eq!(broken("", 3), "");
}

#[test]
fn specks_and_haze_are_left_out_of_the_cut() {
    let area = Rect::new(0, 0, 60, 40);
    let mut mask = vec![40u8; 60 * 40];
    for y in 5..35 {
        mask[y * 60 + 5..y * 60 + 30].fill(255);
        mask[y * 60 + 40..y * 60 + 50].fill(255);
    }
    mask[2 * 60 + 55] = 255;
    let cut = firm(&region_surface(&Region { bbox: area, mask }), area);
    let at = |x, y| cut.sample_channel(x, y, 0);
    assert!(at(10, 20) > 0.9 && at(45, 20) > 0.9, "both large parts stay");
    assert!(at(55, 2) < 0.1 && at(35, 20) < 0.1, "the speck and the haze go");
}
