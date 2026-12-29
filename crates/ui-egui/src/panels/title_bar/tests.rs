use craft::host::target::{Backend, Os, Runtime, WindowKind};
use craft::window::desktop::Desktop;
use craft::window::policy::{TitleBarPref, decide};
use egui::{ViewportCommand, ViewportId, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use serde_json::json;

use crate::PhotocraftApp;

/// The window size most trials use, in points.
const WINDOW: egui::Vec2 = vec2(1100.0, 600.0);

/// The whole app in a window of `size` points at `pixels_per_point` whose frame the app draws (the Windows decision),
/// with `setup` run on the app before the first frame.
fn integrated_app(size: egui::Vec2, pixels_per_point: f32, setup: impl FnOnce(&mut PhotocraftApp) + 'static) -> Harness<'static, Box<PhotocraftApp>> {
    integrated_app_with(size, pixels_per_point, crate::Services::default(), setup)
}

/// [`integrated_app`] with `services` in place of none.
fn integrated_app_with(
    size: egui::Vec2,
    pixels_per_point: f32,
    services: crate::Services,
    setup: impl FnOnce(&mut PhotocraftApp) + 'static,
) -> Harness<'static, Box<PhotocraftApp>> {
    let mut services = Some(services);
    let mut setup = Some(setup);
    let mut h = Harness::builder().with_size(size).with_pixels_per_point(pixels_per_point).with_max_steps(64).build_eframe(move |cc| {
        let desktop = Desktop::detect(Backend::X11);
        let decision = decide(Os::Windows, Runtime::Native, Backend::X11, &desktop, WindowKind::Main, TitleBarPref::Integrated, None);
        PhotocraftApp::setup_window(&cc.egui_ctx, Default::default(), decision, None);
        let mut session = photocraft_engine::Session::new();
        session.edit_prefs(|p| p.general.auto_show_home_screen = false);
        let mut app = PhotocraftApp::with_context(cc.egui_ctx.clone(), session, services.take().unwrap_or_default());
        if let Some(setup) = setup.take() {
            setup(&mut app);
        }
        app
    });
    h.run_steps(4);
    h
}

/// The viewport commands the root window got over `steps` frames.
fn commands(h: &mut Harness<'static, Box<PhotocraftApp>>, steps: usize) -> Vec<ViewportCommand> {
    let mut all = Vec::new();
    for _ in 0..steps {
        h.step();
        if let Some(viewport) = h.output().viewport_output.get(&ViewportId::ROOT) {
            all.extend(viewport.commands.iter().cloned());
        }
    }
    all
}

fn with_unsaved_work(app: &mut PhotocraftApp) {
    app.run("file.new", json!({"width": 8, "height": 8})).unwrap();
    app.run("layer.new.layer", json!({})).unwrap();
}

/// The Close caption runs File › Exit, which asks about unsaved work. After the window's GPU device is lost, the
/// prompt could never be drawn, so Close quits at once.
#[test]
fn the_close_caption_asks_about_unsaved_work_unless_the_device_is_lost() {
    let mut h = integrated_app(WINDOW, 1.0, with_unsaved_work);
    h.get_by_label("Close").click();
    let asks = commands(&mut h, 6);
    assert!(!asks.iter().any(|c| matches!(c, ViewportCommand::Close)), "a window that can draw asks first: {asks:?}");
    assert!(!h.state().framework.dialogs.is_empty(), "the discard prompt is open");

    let mut lost = integrated_app(WINDOW, 1.0, |app| {
        with_unsaved_work(app);
        app.window_lost = true;
    });
    lost.get_by_label("Close").click();
    let quits = commands(&mut lost, 6);
    assert!(quits.iter().any(|c| matches!(c, ViewportCommand::Close)), "{quits:?}");
    assert!(lost.state().framework.dialogs.is_empty(), "no prompt opened");
}

/// The whole app with the menu bar set as given.
fn whole_app(menu_bar: bool) -> Harness<'static, Box<PhotocraftApp>> {
    integrated_app(WINDOW, 1.0, move |app| app.ui.panels.menu_bar = menu_bar)
}

/// An app that embeds the UI can hide the menu bar; it is on by default. The dock's panels stay either way, and no
/// separate rail of panel icons exists: the dock's own column of icons holds them.
#[test]
fn the_menu_bar_follows_its_panel_flag() {
    assert!(crate::state::Panels::default().menu_bar);

    for menu_bar in [true, false] {
        let h = whole_app(menu_bar);
        assert_eq!(h.query_by_label("File").is_some(), menu_bar, "the title bar's menus are drawn with the flag");
        assert!(h.query_by_label("Color & Swatches").is_none(), "no panel rail is drawn (menu bar {menu_bar})");
        assert!(h.query_all_by_label("Layers").next().is_some(), "the dock itself stays (menu bar {menu_bar})");
    }
}

/// The top bar holds the brand mark, the menus, the title and the caption buttons, and nothing at its far end, as in
/// the reference application: no appearance button, no command search and no workspace switcher (#13577). Each of
/// them stays in a menu: Window › Appearance, Edit › Search and Window › Workspace.
#[test]
fn the_top_bar_has_no_appearance_search_or_workspace_controls() {
    let h = integrated_app(WINDOW, 1.0, |_| {});
    assert!(h.query_by_label("File").is_some(), "the menus are drawn");
    assert!(h.query_by_label("Close").is_some(), "the caption buttons are drawn");
    assert!(h.query_by_label("Appearance").is_none(), "no appearance button");
    assert!(h.query_by_label_contains("Search commands").is_none(), "no command search button");
    assert!(h.query_by_label("Choose a workspace").is_none(), "no workspace switcher");
}

/// Where `text` was painted in the last frame, and whether it was cut.
fn painted(h: &Harness<'static, Box<PhotocraftApp>>, text: &str) -> Option<(egui::Rect, bool)> {
    fn find(shape: &egui::Shape, text: &str) -> Option<(egui::Rect, bool)> {
        match shape {
            egui::Shape::Text(shape) if shape.galley.text() == text => Some((shape.visual_bounding_rect(), shape.galley.elided)),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, text)),
            egui::Shape::PaintChunk(shapes) => shapes.iter().map(|clipped| &clipped.shape).find_map(|shape| find(shape, text)),
            _ => None,
        }
    }
    h.output().shapes.iter().find_map(|clipped| find(&clipped.shape, text))
}

/// #15533: in a 1600 × 1000 px window at 125 % (1280 × 800 pt), the menu bar takes its titles' width and leaves the
/// rest of the row to the document title: Help is a menu-bar title, and the title is drawn whole, right of it.
#[test]
fn the_document_title_is_drawn_after_the_last_menu_at_125_percent() {
    use egui_kittest::kittest::NodeT as _;
    let mut h = integrated_app(vec2(1280.0, 800.0), 1.25, |app| {
        app.run("file.new", json!({"width": 8, "height": 8})).unwrap();
    });
    h.run_steps(2);
    let help = h.query_all_by_label("Help").find(|n| n.accesskit_node().role() == egui::accesskit::Role::MenuItem).map(|n| n.rect());
    let help = help.expect("Help is a title of the menu bar, not a row of its \"…\" menu");
    let title = super::title_text(h.state());
    let (drawn, cut) = painted(&h, &title).unwrap_or_else(|| panic!("the document title {title:?} is painted"));
    assert!(drawn.left() > help.right(), "the document title {drawn:?} lies after Help {help:?}");
    assert!(!cut, "the document title is whole");
}

/// #24102: while the menu bar shows its access-key underlines (F10 focuses it), no title is cut to an ellipsis: the
/// underlined letter splits a title into runs that lose their kerning ("Ty" of Type, "Fe" of the German Fenster), so
/// the bar has to leave room for the marked form as well as the plain one.
#[test]
fn no_menu_bar_title_is_cut_while_the_access_keys_show() {
    for language in ["en", "de"] {
        let mut h = integrated_app(vec2(1440.0, 800.0), 1.25, move |app| {
            app.session.edit_prefs(|p| p.interface.language = language.to_owned());
            with_unsaved_work(app);
        });
        h.key_press(egui::Key::F10);
        h.run_steps(4);
        let lang = crate::i18n::Lang::from_pref(language);
        for menu in crate::menus::TOP_MENUS {
            let shown = crate::i18n::tr(lang, menu);
            let (_, cut) = painted(&h, shown).unwrap_or_else(|| panic!("the title {shown:?} is painted whole ({language})"));
            assert!(!cut, "the menu title {shown:?} is whole ({language})");
        }
    }
}

/// #26232: on Windows the bar's free band is the window's caption to the system, which takes both presses of a double
/// click there and reports it through the root window's hit sink. The double click maximizes the window, as the
/// system's own caption does.
#[test]
fn a_double_click_windows_reports_on_the_free_title_bar_maximizes_the_window() {
    use craft::window::native::{CaptionEvent, Hits as _};
    let mut h = integrated_app(WINDOW, 1.0, with_unsaved_work);
    let sink = craft::ui::runtime::windows::WindowHost::of(&h.ctx).install_hit_sink(ViewportId::ROOT);
    h.run_steps(2);
    // Left of the caption buttons, past the menus and the title: only the bar's own band lies there.
    let close = h.get_by_label("Close").rect();
    let at = egui::pos2(close.left() - 120.0, close.center().y);
    sink.caption(CaptionEvent::BandDouble([at.x, at.y]));
    let sent = commands(&mut h, 3);
    assert!(sent.contains(&ViewportCommand::Maximized(true)), "the double click maximizes the window: {sent:?}");
}

/// The update button is a plain icon until a newer release is known, then says Update, and stays lit after the prompt is
/// put off. An app that can't check for updates has no button.
#[test]
fn the_update_button_lights_up_when_there_is_a_newer_release() {
    assert!(integrated_app(WINDOW, 1.0, |_| {}).query_by_label("Check for Updates").is_none(), "no updater, no button");

    let mut h = integrated_app(WINDOW, 1.0, |app| {
        let mut updater = craft::update::updater::Updater::new(&crate::UPDATE_APP, photocraft_engine::build_info::VERSION);
        updater.set_checks_enabled(false);
        app.updates_rt.set_updater_for_tests(updater);
    });
    let plain = h.get_by_label("Check for Updates").rect();
    assert!(plain.left() > WINDOW.x / 2.0 && plain.right() <= h.get_by_label("Minimize").rect().left(), "before the caption buttons: {plain:?}");
    assert!(h.query_by_label("Update").is_none());

    crate::updates_ui::preview_release(h.state_mut(), "99.0.0", "https://example.com/99.0.0");
    for _ in 0..200 {
        h.step();
        if h.query_by_label("Check for Updates").is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(h.query_by_label("Check for Updates").is_none(), "the plain icon gives way to the lit button");
    h.run_steps(4);
    h.get_by_label("Later").click();
    h.run_steps(4);
    assert!(h.query_by_label("Later").is_none(), "the prompt is put off");
    assert!(h.query_by_label("Update").is_some(), "and the button stays lit");

    h.get_by_label("Update").click();
    h.run_steps(2);
    assert!(h.state().ui.updates_open, "it runs Help > Check for Updates");
}

/// Quick Compare is there once there is something to compare: a click shows the line, and holding the button shows the
/// old picture whole without that counting as a click.
#[test]
fn quick_compare_toggles_the_line_and_a_hold_only_looks() {
    assert!(integrated_app(WINDOW, 1.0, |_| {}).query_by_label("Quick Compare").is_none(), "no document, no button");
    let mut h = integrated_app(WINDOW, 1.0, with_unsaved_work);
    h.get_by_label("Quick Compare").click();
    h.run_steps(3);
    assert!(h.state().ui.view.before_after);
    h.get_by_label("Quick Compare").click();
    h.run_steps(3);
    assert!(!h.state().ui.view.before_after);

    let middle = h.get_by_label("Quick Compare").rect().center();
    let press = |down| egui::Event::PointerButton { pos: middle, button: egui::PointerButton::Primary, pressed: down, modifiers: egui::Modifiers::NONE };
    h.event(egui::Event::PointerMoved(middle));
    h.event(press(true));
    h.run_steps(40);
    assert!(crate::canvas::before_after::canvas_key(h.state()).is_some(), "the old picture shows while it is held");
    h.event(press(false));
    h.run_steps(3);
    assert!(crate::canvas::before_after::canvas_key(h.state()).is_none() && !h.state().ui.view.before_after);
}

/// The app with a document, a save dialog that waits and an exporter, in a window `width` points wide.
fn exporting_app(
    width: f32,
    setup: impl FnOnce(&mut PhotocraftApp) + 'static,
) -> (Harness<'static, Box<PhotocraftApp>>, std::sync::Arc<craft::host::ScriptedFiles>) {
    let files = std::sync::Arc::new(craft::host::ScriptedFiles::held());
    let services = crate::Services {
        export: Some(Box::new(|_: &photocraft_doc::Document, _: &str, _: &crate::ExportSettings| Ok((Vec::new(), Vec::new())))),
        files: Some(files.clone()),
        ..Default::default()
    };
    (integrated_app_with(vec2(width, 600.0), 1.0, services, setup), files)
}

/// The export button saves without the File menu: it is there once a document is open, a click asks where to save, and
/// its text names the format that is written.
#[test]
fn the_export_button_asks_where_to_save_the_picture() {
    let (none, _) = exporting_app(1100.0, |_| {});
    assert!(none.query_by_label("Export PNG").is_none(), "no document, no button");

    let (mut h, files) = exporting_app(1100.0, with_unsaved_work);
    assert!(painted(&h, "Export PNG").is_some_and(|(_, cut)| !cut), "the text is drawn whole");
    h.get_by_label("Export PNG").click();
    h.run_steps(3);
    assert_eq!(files.open(), 1, "the save dialog is open: {}", h.state().ui.status);

    h.state_mut().run("prefs.set", json!({"path": "export.quickExportFormat", "value": "jpg"})).unwrap();
    h.run_steps(2);
    assert!(h.query_by_label("Export JPG").is_some() && h.query_by_label("Export PNG").is_none(), "the text follows the format");
}

/// In a narrow window the button is an icon, and it still exports.
#[test]
fn the_export_button_is_an_icon_in_a_narrow_window() {
    let (mut h, files) = exporting_app(900.0, with_unsaved_work);
    assert!(painted(&h, "Export PNG").is_none(), "no text is drawn");
    h.get_by_label("Export PNG").click();
    h.run_steps(3);
    assert_eq!(files.open(), 1);
}
