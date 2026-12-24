use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use photocraft_doc::LayerContent;

use super::*;

/// The Adjustments panel on its own, in a window as wide as a docked panel.
fn harness(app: Box<PhotocraftApp>) -> Harness<'static, Box<PhotocraftApp>> {
    let mut h = Harness::builder().with_context(app.ctx().clone()).with_size(egui::vec2(290.0, 1100.0)).build_ui_state(
        |ui, app: &mut Box<PhotocraftApp>| {
            if ui.ctx().fonts(|fonts| fonts.families().contains(&egui::FontFamily::Name("medium".into()))) {
                crate::i18n::with_language(crate::i18n::Lang::EN, || panel(app, ui));
            }
        },
        app,
    );
    PhotocraftApp::setup_context(&h.ctx, crate::theme::AppTheme::pro());
    h.run_steps(4);
    h
}

/// Every filter a filter layer can hold has a button, and every button adds a layer.
#[test]
fn every_filter_layer_has_a_button() {
    let mut listed: Vec<String> = sections().iter().flat_map(|(_, entries)| entries.iter()).map(|entry| commands(entry).0).collect();
    listed.retain(|command| command != GRAIN);
    listed.sort();
    let mut offered: Vec<String> =
        photocraft_engine::filter_layer::FILTERS.iter().map(|filter| format!("{NEW_PREFIX}{}", filter.trim_start_matches("filter."))).collect();
    offered.sort();
    assert_eq!(listed, offered);
    for command in listed.iter().map(String::as_str).chain([GRAIN]) {
        assert!(photocraft_engine::commands::find(command).is_some(), "{command} is no command");
    }
}

#[test]
fn the_buttons_show_by_name_under_the_adjustments() {
    let mut session = photocraft_engine::Session::new();
    session.execute("file.new", json!({"width": 16, "height": 8})).unwrap();
    let h = harness(PhotocraftApp::new(session, Default::default()));
    let curves = h.get_by_label("Curves").rect();
    for name in ["Gaussian Blur", "Add Noise", "Grain", "Smart Sharpen", "Bloom", "Vignette", "Mosaic"] {
        let button = h.get_by_role_and_label(egui::accesskit::Role::Button, name).rect();
        assert!(button.top() > curves.bottom() && button.right() <= 290.0, "{name}: {button:?}");
    }
}

/// In the whole app: a filter with settings asks for them first, one without is added by the click.
#[test]
fn a_click_opens_the_settings_or_adds_the_layer() {
    let mut session = photocraft_engine::Session::new();
    session.execute("file.new", json!({"width": 64, "height": 48})).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(1440.0, 1000.0)).with_max_steps(64).build_eframe(|cc| {
        PhotocraftApp::setup_context(&cc.egui_ctx, Default::default());
        PhotocraftApp::with_context(cc.egui_ctx.clone(), session, crate::Services::default())
    });
    h.run_steps(6);
    crate::panel_docking::show_panel(h.state_mut(), "adjustments", Some(true)).unwrap();
    h.run_steps(8);
    let filters = |h: &Harness<'_, Box<PhotocraftApp>>| {
        let doc = &h.state().session.active().unwrap().doc;
        doc.walk().iter().filter(|(_, _, layer)| matches!(layer.content, LayerContent::Filter(_))).count()
    };
    let press = |h: &mut Harness<'_, Box<PhotocraftApp>>, name: &str| {
        h.get_by_role_and_label(egui::accesskit::Role::Button, name).scroll_to_me();
        h.run_steps(4);
        h.get_by_role_and_label(egui::accesskit::Role::Button, name).click();
        h.run_steps(6);
        (h.state().framework.dialogs.stack().top(), filters(h))
    };
    assert_eq!(press(&mut h, "Blur More"), (None, 1));
    let (dialog, count) = press(&mut h, "Gaussian Blur");
    assert_eq!(count, 1, "not before OK");
    let dialog = dialog.expect("the filter's settings");
    crate::dialogs::testing::confirm(h.state_mut(), dialog).unwrap();
    h.run_steps(6);
    assert_eq!(filters(&h), 2);
    let (dialog, _) = press(&mut h, "Bloom");
    crate::dialogs::testing::confirm(h.state_mut(), dialog.expect("an effect's settings")).unwrap();
    h.run_steps(6);
    assert_eq!(filters(&h), 3);
}
