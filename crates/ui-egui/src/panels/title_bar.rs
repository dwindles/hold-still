use craft::behavior::IconId;
use craft::theme::Variant;
use craft::ui::buttons::{Button, IconButton};
use craft::ui::contract::{Props as _, Show as _};
use craft::ui::shell::{Title, TitleBar};

use super::{PhotocraftApp, brand};
use crate::updates_ui::Offer;

// ----------------------------------------------------------------------------- title bar

/// The app's top bar, in the shell's title slot: brand mark, menus, the document title and, at its far end, Quick
/// Compare ([`compare_button`]), Quick Export ([`export_button`]) and the update button ([`update_button`]). Nothing else sits there, as in the reference application: the workspace switcher,
/// command search and appearance mode live in Window › Workspace, Edit › Search and Window › Appearance (#13577).
/// The framework `TitleBar` follows the window's frame: with the app's own frame (Windows and Linux) it is also the
/// window's title bar and the caption buttons take its ends; with the system's frame it shows the content and no title.
pub fn title_bar(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let title = title_text(app);
    let offer = crate::updates_ui::offer(app);
    let mut update = false;
    let compare = crate::canvas::before_after::offered(app);
    let mut pressed = None;
    let export = export_label(app);
    let mut exported = false;
    let out = TitleBar::new().show_titled(
        ui,
        Title::new(title),
        |ui, _| {
            brand::mark().show(ui);
            // With the macOS menu bar the menus are at the top of the screen instead.
            if app.services.native_menu.is_none() {
                crate::menus::menu_bar(app, ui);
            }
        },
        |ui, _| {
            if let Some(on) = compare {
                pressed = Some(compare_button(ui, on));
            }
            if let Some(label) = &export {
                exported = export_button(ui, label.clone());
            }
            if let Some(offer) = &offer {
                update |= update_button(ui, offer);
            }
        },
    );
    let held = pressed.as_ref().is_some_and(|p| p.held);
    crate::canvas::before_after::peek(app, ui.ctx(), held);
    let clicks = [(pressed.is_some_and(|p| p.clicked), crate::canvas::before_after::COMMAND), (exported, EXPORT), (update, "help.checkForUpdates")];
    for (_, command) in clicks.into_iter().filter(|(clicked, _)| *clicked) {
        if let Err(e) = crate::menus::invoke(app, ui.ctx(), command, serde_json::json!({})) {
            app.ui.status = e;
            app.ui.status_error = true;
        }
    }
    // The bar never closes the window: File › Exit asks about unsaved work first.
    if out.close_requested {
        let _ = crate::menus::invoke(app, ui.ctx(), "file.exit", serde_json::json!({}));
    }
}

/// What the pointer did to the Quick Compare button.
struct Pressed {
    clicked: bool,
    held: bool,
}

/// How long the Quick Compare button is held before the old picture covers the canvas, in seconds.
const HOLD: f32 = 0.25;

/// Quick Compare: a click draws a line between the old picture and the new one that can be dragged, and holding the
/// button shows the old picture whole until it is let go. `on` is whether the line shows.
fn compare_button(ui: &mut egui::Ui, on: bool) -> Pressed {
    let name = tl!("Quick Compare");
    let tip = tl!("Quick Compare: click for a line between before and after, hold to see before");
    let button = IconButton::new(IconId::new("split_vertical")).label(name).tooltip(tip).selected(on).show(ui);
    let down = button.is_pointer_button_down_on();
    let since = ui.input(|i| i.pointer.press_start_time().map_or(0.0, |t| (i.time - t) as f32));
    if down {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
    }
    let id = egui::Id::unique("quick-compare-held");
    let was = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let held = down && since >= HOLD;
    ui.data_mut(|d| d.insert_temp(id, held));
    // Letting go after a look is not a click.
    Pressed { clicked: button.clicked() && !was, held }
}

/// What the export button runs: File › Export › Quick Export as PNG.
const EXPORT: &str = "file.export.quickExportAsPng";

/// The window width in points below which the export button is an icon alone, so the menus keep their room.
const EXPORT_TEXT_FROM: f32 = 1000.0;

/// The export button's text while there is a document to export. It names the format Export Preferences has Quick
/// Export write, which is PNG until that is changed, so the button never promises another file than it saves.
fn export_label(app: &PhotocraftApp) -> Option<String> {
    crate::menus::is_enabled(app, EXPORT).then(|| {
        let export = &app.session.prefs().export;
        let format = crate::menus::quick_export_format_name(cfg!(target_arch = "wasm32"), export.quick_export_format, export.png_smaller_file);
        crate::i18n::fmt(tl!("Export {format}"), &[("format", format)])
    })
}

/// Saves the picture as a flat file without a trip through the File menu. Whether it was clicked.
fn export_button(ui: &mut egui::Ui, label: String) -> bool {
    // Drawn as an arrow down into a tray. The one named export is nearly the Share button's, right below.
    let icon = IconId::new("import");
    if ui.ctx().content_rect().width() < EXPORT_TEXT_FROM {
        return IconButton::new(icon).label(label.clone()).tooltip(label).show(ui).clicked();
    }
    let tip = tl!("Save the picture as it looks now, in one flat file");
    Button::new(label).icon(icon).variant(Variant::GHOST).tooltip(tip).show(ui).clicked()
}

/// The update button: a plain icon while there is nothing new, and a filled button saying Update once a newer release is
/// known or downloaded. Whether it was clicked; it runs Help › Check for Updates.
fn update_button(ui: &mut egui::Ui, offer: &Offer) -> bool {
    let icon = IconId::new("refresh");
    let lit = |ui: &mut egui::Ui, tip: String| Button::new(tl!("Update")).icon(icon.clone()).variant(Variant::PRIMARY).tooltip(tip).show(ui).clicked();
    match offer {
        Offer::Nothing => {
            let tip = tl!("Check for Updates");
            IconButton::new(icon).label(tip).tooltip(tip).show(ui).clicked()
        }
        Offer::Release(version) => lit(ui, crate::i18n::fmt(tl!("PhotoCraft {version} is available"), &[("version", version)])),
        Offer::Restart => lit(ui, tl!("Restart to install the update").to_owned()),
    }
}

/// The title the bar shows: the active document's name with a dot when it has unsaved changes, or the app name with
/// no document open. With Preferences › Interface › Show File Name In Title off, the file name drops out and the app
/// name (and the dot) remains, since the tabs already name the file (#5037). A Copyrighted document's title starts
/// with the tab's "© ", whether the name shows or not (#13993).
pub(crate) fn title_text(app: &PhotocraftApp) -> String {
    title_text_for(app, crate::os_window::identity())
}

fn title_text_for(app: &PhotocraftApp, identity: crate::os_window::LaunchIdentity) -> String {
    let active = app.session.active();
    let document = active.map(|d| (d.doc.name.as_str(), d.is_dirty()));
    let mark = active.map(|d| crate::canvas::tabs::copyright_prefix(app, d)).unwrap_or_default();
    crate::channel_titles::drawn_title(
        crate::os_window::name_for(identity),
        document,
        app.session.prefs().interface.show_file_name_in_title,
        identity == crate::os_window::LaunchIdentity::NightlyV1,
        mark,
    )
}

/// The OS window title retains its channel through document/dirty/preference changes.
/// Stable formatting is unchanged; Nightly never falls back to the stable brand name. A Copyrighted
/// document's name, or the app name standing in for it, carries the tab's "© " prefix (#13993).
pub fn window_title(app: &PhotocraftApp) -> String {
    window_title_for(app, crate::os_window::identity())
}

fn window_title_for(app: &PhotocraftApp, identity: crate::os_window::LaunchIdentity) -> String {
    let active = app.session.active();
    let document = active.map(|d| (d.doc.name.as_str(), d.is_dirty()));
    let mark = active.map(|d| crate::canvas::tabs::copyright_prefix(app, d)).unwrap_or_default();
    crate::channel_titles::os_title(crate::os_window::name_for(identity), document, app.session.prefs().interface.show_file_name_in_title, mark)
}

#[cfg(test)]
mod tests;
