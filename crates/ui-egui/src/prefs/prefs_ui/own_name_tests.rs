//! Preferences call the app by its own name ([`photocraft_engine::brand`]) on every page, also in the rows the shared
//! framework writes, which don't go through this app's translations.

use egui_kittest::kittest::{NodeT as _, Queryable as _};
use photocraft_engine::brand::{NAME, UPSTREAM_NAME};

use super::tests::{app_with_store, prefs_harness};

/// Every text the last frame painted, and the labels, values and hover texts of its controls.
fn shown(h: &egui_kittest::Harness<'static, Box<crate::PhotocraftApp>>) -> Vec<String> {
    let mut texts = Vec::new();
    let mut stack: Vec<&egui::Shape> = h.output().shapes.iter().map(|clipped| &clipped.shape).collect();
    while let Some(shape) = stack.pop() {
        match shape {
            egui::Shape::Vec(nested) => stack.extend(nested),
            egui::Shape::Text(text) => texts.push(text.galley.text().to_owned()),
            _ => {}
        }
    }
    for node in h.query_all(egui_kittest::kittest::By::new()) {
        let node = node.accesskit_node();
        texts.extend([node.label(), node.value(), node.description()].into_iter().flatten());
    }
    texts
}

#[test]
fn every_page_names_this_app_and_never_the_upstream_one() {
    let (_, files) = app_with_store();
    let pages = super::preference_pages(crate::i18n::framework_i18n().from_code("en").unwrap());
    assert!(!pages.is_empty());
    let mut upstream = Vec::new();
    for page in pages.into_iter().map(|page| &*page.id.leak()) {
        // Tall, so that long pages show all their rows.
        let mut h = prefs_harness(&files, page, egui::vec2(1400.0, 4000.0), |_| {});
        h.run_steps(5);
        let texts = shown(&h);
        upstream.extend(texts.iter().filter(|text| text.contains(UPSTREAM_NAME)).map(|text| format!("{page}: {text}")));
        if page == "interface" {
            assert!(texts.iter().any(|text| text == "Apply to"), "the page shows the shared Appearance rows: {texts:?}");
            assert!(texts.iter().any(|text| text == NAME), "Apply to offers this app by name: {texts:?}");
        }
    }
    assert!(upstream.is_empty(), "{upstream:#?}");
}
