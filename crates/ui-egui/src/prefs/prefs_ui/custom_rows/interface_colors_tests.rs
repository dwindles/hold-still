use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use serde_json::json;

use crate::PhotocraftApp;

fn harness() -> Harness<'static, Box<PhotocraftApp>> {
    let mut h = Harness::builder().with_size(egui::vec2(1600.0, 1000.0)).with_max_steps(64).build_eframe(|cc| {
        PhotocraftApp::setup_context(&cc.egui_ctx, Default::default());
        let mut app = PhotocraftApp::with_context(cc.egui_ctx.clone(), photocraft_engine::Session::new(), Default::default());
        app.background_jobs = false;
        app.run("prefs.set", json!({"values": {"interface.language": "en"}})).unwrap();
        crate::prefs_ui::open_preferences(&mut app, "interface");
        app
    });
    h.run_steps(5);
    h
}

fn choose(h: &mut Harness<'static, Box<PhotocraftApp>>, list: &str, entry: &str) {
    h.get_by_role_and_label(Role::ComboBox, list).scroll_to_me();
    h.run_steps(4);
    h.get_by_role_and_label(Role::ComboBox, list).click();
    h.run_steps(4);
    let option = h.query_all_by_role(Role::ListBoxOption).find(|n| n.accesskit_node().label().as_deref() == Some(entry)).unwrap();
    option.scroll_to_me();
    option.click();
    h.run_steps(4);
}

#[test]
fn a_listed_ui_color_recolors_the_window_and_theme_default_puts_it_back() {
    let mut h = harness();
    let before = h.state().ui.theme.clone();
    choose(&mut h, "UI Color", "Cranberry");
    crate::prefs_ui::apply_window(h.state_mut()).unwrap();
    h.run_steps(4);
    assert_ne!(h.state().ui.theme.tokens().card, before.tokens().card, "the panels change without a restart");
    choose(&mut h, "UI Color", "Theme Default");
    crate::prefs_ui::apply_window(h.state_mut()).unwrap();
    h.run_steps(4);
    assert_eq!(h.state().ui.theme, before);
}

#[test]
fn a_picked_accent_color_is_saved_and_shown() {
    let mut h = harness();
    let before = h.state().ui.theme.tokens();
    choose(&mut h, "Accent Color", "Select Custom Color…");
    let id = h.state().framework.dialogs.open_dialogs().last().unwrap().id;
    let ctx = h.ctx.clone();
    crate::color_picker_ui::testing::set_color(h.state_mut(), id, "#2a5d3c");
    crate::dialogs::confirm(h.state_mut(), &ctx, id).unwrap();
    h.run_steps(4);
    crate::prefs_ui::apply_window(h.state_mut()).unwrap();
    h.run_steps(4);
    assert_eq!(h.state().session.prefs().interface.accent_color, "#2a5d3c");
    assert_ne!(h.state().ui.theme.tokens().primary_bg, before.primary_bg);
}
