use super::*;
use serde_json::json;

#[test]
fn every_command_declares_what_its_filter_reads() {
    let all = specs();
    assert_eq!(all.len(), KINDS.len());
    for spec in &all {
        assert!(KINDS.iter().any(|(id, _)| *id == spec.id), "{} runs no filter", spec.id);
        let params = declared(spec.id).unwrap_or_else(|| panic!("{}: its parameters don't parse", spec.id));
        let (mut numbers, mut colours) = (0, 0);
        for q in params.params().filter(|q| q.key() != "seed") {
            match q.kinds.as_slice() {
                [param_schema::Kind::Choice(_)] => {}
                [param_schema::Kind::Type { ty: Ty::Color, .. }] => colours += 1,
                [param_schema::Kind::Range { min, max, .. }] => {
                    numbers += 1;
                    let Some(DefaultValue::Num(v)) = q.default() else { panic!("{} has no start for {}", spec.id, q.key()) };
                    assert!((*min..=*max).contains(v), "{} {}", spec.id, q.key());
                }
                other => panic!("{} {}: {other:?} is not read", spec.id, q.key()),
            }
        }
        assert!(numbers <= NUMBERS && colours <= COLOURS, "{}", spec.id);
    }
}

#[test]
fn values_colours_and_modes_arrive_in_their_order_and_range() {
    let read = |id: &str, p: Value| match params_for(id, &p) {
        Some(FilterParams::Parametric(filter)) => filter,
        other => panic!("{other:?}"),
    };
    let p = read("filter.parametric.halftone", json!({"shape": "diamonds", "size": 900, "contrast": -5, "ink": "#ff0000", "seed": 4}));
    assert_eq!((p.kind, p.mode, p.n[0], p.n[1], p.n[3]), (Kind::Halftone, 2, 60.0, 45.0, -5.0));
    assert_eq!((p.c[0], p.seed), ([1.0, 0.0, 0.0, 1.0], 4));
    let start = read("filter.parametric.halftone", json!({}));
    assert!((start.c[1][0] - 0.965).abs() < 0.01 && start.mode == 0 && start.n[0] == 11.0, "{start:?}");
    assert!(params_for("filter.parametric.nothing", &json!({})).is_none());
}

#[test]
fn a_filter_is_one_undo_step_and_can_be_a_layer() {
    let mut s = crate::session();
    s.execute("file.new", json!({"width": 64, "height": 48})).unwrap();
    let corner = |s: &crate::Session| s.active().unwrap().doc.layers[0].surface().unwrap().rgba(1, 1);
    let before = corner(&s);
    s.execute("filter.parametric.duotone", json!({"highlights": "#204060"})).unwrap();
    assert!(corner(&s)[0] < before[0] - 0.5);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(corner(&s), before);
    s.execute("layer.newFilterLayer.photo.light", json!({"exposure": -2})).unwrap();
    let shown = photocraft_compose::render(&s.active().unwrap().doc, photocraft_geom::Rect::new(0, 0, 4, 4));
    assert!(shown.px[0][0] < before[0] - 0.2, "{:?}", shown.px[0]);
    assert_eq!(corner(&s), before, "the picture beneath keeps its pixels");
}
