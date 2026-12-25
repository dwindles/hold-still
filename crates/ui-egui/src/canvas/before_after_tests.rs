use super::*;
use crate::canvas::testing;
use crate::{PhotocraftApp, Services};
use egui::Modifiers;
use photocraft_engine::Session;
use serde_json::{Value, json};

/// A document 400 by 300 filled red since it was opened, fitted on the canvas.
fn app() -> Box<PhotocraftApp> {
    let mut app = PhotocraftApp::new(Session::new(), Services::default());
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    app.run("select.all", json!({})).unwrap();
    app.run("edit.fill", json!({"color": "#ff0000"})).unwrap();
    app.run("select.deselect", json!({})).unwrap();
    app.sync_views();
    testing::open_fitted(&mut app);
    app
}

fn toggle(app: &mut PhotocraftApp, params: Value) -> Result<Value, String> {
    let ctx = app.ctx().clone();
    crate::menus::invoke(app, &ctx, COMMAND, params)
}

fn at(app: &PhotocraftApp) -> f64 {
    position(app).unwrap()
}

/// The old picture's shapes once its render came.
fn pictures(app: &mut PhotocraftApp) -> Vec<egui::Shape> {
    let ctx = app.ctx().clone();
    let env = craft::ui::runtime::env::Env::of_root(&ctx);
    let view = testing::view(app).unwrap();
    for _ in 0..500 {
        let shapes = picture(app, &ctx, &env, &view, 0);
        if !shapes.is_empty() {
            return shapes;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the old picture never came");
}

#[test]
fn the_command_shows_and_hides_the_line() {
    let mut app = app();
    assert_eq!(crate::menus::view_cmds::checked(&app, COMMAND), Some(false));
    assert!(position(&app).is_none() && canvas_key(&app).is_none());
    assert_eq!(toggle(&mut app, json!({})).unwrap(), json!({"on": true, "position": 0.5}));
    assert_eq!(crate::menus::view_cmds::checked(&app, COMMAND), Some(true));
    let key = canvas_key(&app).unwrap();
    assert_eq!(toggle(&mut app, json!({"on": true, "position": 0.25})).unwrap()["position"], 0.25);
    assert_ne!(canvas_key(&app).unwrap(), key, "the canvas draws the line's new place");
    assert_eq!(toggle(&mut app, json!({})).unwrap()["on"], false);
    assert!(position(&app).is_none());
}

#[test]
fn a_drag_of_the_handle_moves_the_line_and_never_the_document() {
    let mut app = app();
    let before = app.session.active().unwrap().doc.clone();
    toggle(&mut app, json!({"on": true})).unwrap();
    testing::press(&mut app, [200.0, 150.0], Modifiers::NONE);
    testing::move_to(&mut app, [240.0, 150.0], Modifiers::NONE);
    testing::move_to(&mut app, [300.0, 150.0], Modifiers::NONE);
    assert!((at(&app) - 0.75).abs() < 0.01, "it follows the drag: {}", at(&app));
    testing::release(&mut app, [100.0, 150.0], Modifiers::NONE);
    assert!((at(&app) - 0.25).abs() < 0.01, "{}", at(&app));
    assert_eq!(app.session.active().unwrap().doc, before);
}

#[test]
fn the_arrow_keys_move_a_line_that_has_focus() {
    let mut app = app();
    toggle(&mut app, json!({"on": true})).unwrap();
    testing::click(&mut app, [200.0, 150.0], Modifiers::NONE);
    testing::key(&mut app, egui::Key::ArrowRight, Modifiers::NONE);
    assert!((at(&app) - 0.51).abs() < 1e-6, "{}", at(&app));
    testing::key(&mut app, egui::Key::ArrowLeft, Modifiers::SHIFT);
    assert!((at(&app) - 0.41).abs() < 1e-6, "{}", at(&app));
}

#[test]
fn a_peek_covers_the_canvas_with_the_old_picture_and_leaves_the_line_alone() {
    let mut app = app();
    let ctx = app.ctx().clone();
    assert_eq!(offered(&app), Some(false));
    testing::shown(&mut app);
    peek(&mut app, &ctx, true);
    let key = canvas_key(&app).unwrap();
    let view = testing::view(&app).unwrap();
    let shapes = pictures(&mut app);
    let Some(egui::Shape::Mesh(mesh)) = shapes.last() else { panic!("a picture") };
    assert!((mesh.vertices[2].pos - view.to_screen(Point::new(400.0, 300.0))).length() < 0.01, "to the far corner");
    peek(&mut app, &ctx, false);
    assert!(canvas_key(&app).is_none() && position(&app).is_none(), "letting go shows the picture as it is");
    toggle(&mut app, json!({"on": true, "position": 0.25})).unwrap();
    peek(&mut app, &ctx, true);
    assert_eq!(canvas_key(&app), Some(key), "the same view as without the line");
    peek(&mut app, &ctx, false);
    assert_eq!((offered(&app), at(&app)), (Some(true), 0.25));
}

#[test]
fn the_old_picture_lies_over_the_document_up_to_the_line() {
    let mut app = app();
    toggle(&mut app, json!({"on": true, "position": 0.25})).unwrap();
    testing::shown(&mut app);
    let view = testing::view(&app).unwrap();
    let shapes = pictures(&mut app);
    let Some(egui::Shape::Mesh(mesh)) = shapes.last() else { panic!("a picture") };
    let corner = |x: f64, y: f64| view.to_screen(Point::new(x, y));
    let want = [corner(0.0, 0.0), corner(100.0, 0.0), corner(100.0, 300.0), corner(0.0, 300.0)];
    for (vertex, want) in mesh.vertices.iter().zip(want) {
        assert!((vertex.pos - want).length() < 0.01, "{:?} not {want:?}", vertex.pos);
    }
    assert!((mesh.vertices[2].uv.x - 0.25).abs() < 1e-5 && (mesh.vertices[2].uv.y - 1.0).abs() < 1e-5);
    let (wanted, _, opaque) = app.before_after.whole.shown.as_ref().unwrap();
    assert!(*opaque);
    let white = wanted.render().0.pixels.iter().all(|c| *c == Color32::WHITE);
    assert!(white, "it is the document as it was opened");
}

#[test]
fn a_source_that_is_gone_says_so_and_hides_the_line() {
    let mut app = app();
    toggle(&mut app, json!({"on": true})).unwrap();
    app.run("history.deleteSnapshot", json!({"snapshot": 0})).unwrap();
    assert!(position(&app).is_none());
    toggle(&mut app, json!({"on": false})).unwrap();
    assert!(toggle(&mut app, json!({"on": true})).unwrap_err().contains("History panel"));
}

#[test]
fn a_close_view_gets_only_the_part_in_view_in_detail() {
    let size = (6000, 4000);
    assert_eq!(whole_reduction(size), 4);
    assert_eq!(whole_reduction((2048, 10)), 1);
    // The whole picture on a small window: what is kept is sharp enough.
    assert_eq!(detail(size, 0.25, Rect64::new(0.0, 0.0, 6000.0, 4000.0)), None);
    // At 100 % the part in view, on the grid.
    let (region, k) = detail(size, 1.0, Rect64::new(1000.0, 1000.0, 2920.0, 2080.0)).unwrap();
    assert_eq!((region, k), (DRect::new(768, 768, 3072, 2304), 1));
    // Never past the picture, nor larger than a texture can be.
    let (region, k) = detail((30_000, 30_000), 0.3, Rect64::new(0.0, 0.0, 30_000.0, 9000.0)).unwrap();
    assert!(region.width().max(region.height()).div_ceil(k) <= crate::canvas::MAX_TEXTURE);
    assert!(region.x1 <= 30_000);
}

#[test]
fn a_line_out_of_view_waits_at_the_edge() {
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0));
    let whole = CanvasView::new(rect, Point::new(200.0, 150.0), 1.0);
    assert_eq!(in_view(0.0, &whole, 400.0), 0.0);
    assert_eq!(in_view(1.0, &whole, 400.0), 1.0);
    let close = CanvasView::new(rect, Point::new(50.0, 50.0), 4.0);
    let shown = in_view(0.9, &close, 400.0);
    assert!(shown < 0.25 && shown > 0.2, "{shown}");
}

#[test]
fn a_resized_picture_lies_over_itself_and_another_shape_is_covered() {
    let doc = |w, h| Document::new("d", photocraft_geom::Size::new(w, h), photocraft_doc::ColorMode::Rgb, photocraft_color::SampleType::U8);
    let same = Placed::new(&doc(400, 300), &doc(800, 600));
    assert_eq!(same.to_now(400.0, 300.0), Point::new(800.0, 600.0));
    let wide = Placed::new(&doc(400, 200), &doc(100, 100));
    assert_eq!(wide.to_now(200.0, 100.0), Point::new(50.0, 50.0));
    assert_eq!(wide.to_old(Point::new(0.0, 0.0)), Point::new(100.0, 0.0));
    let (area, uv) = wide.quad(DRect::new(0, 0, 400, 200), 0.5).unwrap();
    assert_eq!(area, Rect64::new(0.0, 0.0, 50.0, 100.0));
    assert!((uv.min.x - 0.25).abs() < 1e-6 && (uv.max.x - 0.5).abs() < 1e-6);
    assert!(wide.quad(DRect::new(0, 0, 400, 200), 0.0).is_none());
}

#[test]
fn the_export_starts_where_the_canvas_shows_the_line() {
    let mut app = app();
    toggle(&mut app, json!({"on": true, "position": 0.3})).unwrap();
    let spec = photocraft_engine::commands::find(before_after_cmds::CMD).unwrap().params;
    let rows = crate::dialogs::filter_dialog::params(&mut app, before_after_cmds::CMD, spec);
    let position = rows.iter().find(|p| p.key == "position").unwrap();
    let craft::ui::patterns::form_dialogs::ParamKind::Range { default, .. } = position.kind else { panic!("a slider") };
    assert_eq!(default, 30.0);
}
