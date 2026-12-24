//! Help ▸ Check for Updates and the check at startup, both driven by craft-update's `Updater`.

use serde_json::Value;

use crate::PhotocraftApp;

/// The update checker's state (desktop); the web build has none.
pub(crate) struct Runtime {
    /// The one checker: the startup prompt, the manual check, the installation and the last update's outcome.
    #[cfg(not(target_arch = "wasm32"))]
    updater: Option<craft::update::updater::Updater>,
    /// The check-result dialog on the dialog host, while one is open.
    #[cfg(not(target_arch = "wasm32"))]
    result_dialog: Option<craft::ui::dialog::DialogId>,
    /// The last update's outcome opened the result window; it opens once, so closing it with `ui.set` stays closed.
    #[cfg(not(target_arch = "wasm32"))]
    outcome_announced: bool,
    /// This app's own download of an update, while one is running or ready.
    #[cfg(windows)]
    installing: Option<crate::own_update::Installing>,
    /// The last update's failure was looked for.
    #[cfg(windows)]
    failure_read: bool,
}

/// Whether this copy has a place to get updates from.
pub(crate) fn has_source() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::own_update::repo().is_some()
    }
    #[cfg(target_arch = "wasm32")]
    {
        false
    }
}

/// The question asked once an update is downloaded.
struct RestartToUpdate;

impl Runtime {
    /// Whether this launch can check for updates.
    pub(crate) fn available(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.updater.is_some()
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }

    /// Gives a test's app, which has no updater, this one.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(crate) fn set_updater_for_tests(&mut self, updater: craft::update::updater::Updater) {
        self.updater = Some(updater);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn stable_updater<T>(identity: Option<crate::os_window::LaunchIdentity>, make: impl FnOnce() -> T) -> Option<T> {
    identity.is_some_and(crate::os_window::stable_services_for).then(make)
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            updater: stable_updater(crate::os_window::selected_identity().filter(|_| has_source()), || {
                craft::update::updater::Updater::new(crate::own_update::app(), photocraft_engine::build_info::VERSION)
                    .with_source(std::sync::Arc::new(crate::own_update::check))
            }),
            #[cfg(not(target_arch = "wasm32"))]
            result_dialog: None,
            #[cfg(not(target_arch = "wasm32"))]
            outcome_announced: false,
            #[cfg(windows)]
            installing: None,
            #[cfg(windows)]
            failure_read: false,
        }
    }
}

/// What the top bar's update button has to say.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Offer {
    /// No newer release is known.
    Nothing,
    /// This release can be had.
    Release(String),
    /// An update is downloaded and waits for a restart.
    Restart,
}

/// What the update button shows, or `None` where updates can't be checked and there is no button.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn offer(app: &PhotocraftApp) -> Option<Offer> {
    let updater = app.updates_rt.updater.as_ref()?;
    #[cfg(windows)]
    if app.updates_rt.installing.as_ref().is_some_and(|installing| installing.ready.is_some()) {
        return Some(Offer::Restart);
    }
    Some(updater.available().map_or(Offer::Nothing, |release| Offer::Release(release.tag.trim_start_matches('v').to_owned())))
}

/// The web build has no updates.
#[cfg(target_arch = "wasm32")]
pub(crate) fn offer(_app: &PhotocraftApp) -> Option<Offer> {
    None
}

/// Help ▸ Check for Updates, and the top bar's button: starts a check whose outcome the result window shows. With an
/// update downloaded already it asks about the restart instead.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn check(app: &mut PhotocraftApp, _ctx: &egui::Context, _params: Value) -> Result<Value, String> {
    if offer(app) == Some(Offer::Restart) {
        ask_to_restart(app);
        return Ok(serde_json::json!({"status": "ready"}));
    }
    let updater = app.updates_rt.updater.as_mut().ok_or_else(|| {
        if crate::os_window::stable_services_allowed() { "Update checks are not available here" } else { "Nightly updates are managed by ArtCraft Launcher" }
    })?;
    updater.check_now();
    app.ui.updates_open = true;
    Ok(serde_json::json!({"status": "checking"}))
}

/// Update checks need a desktop install.
#[cfg(target_arch = "wasm32")]
pub(crate) fn check(_app: &mut PhotocraftApp, _ctx: &egui::Context, _params: Value) -> Result<Value, String> {
    Err("Update checks are not available here".into())
}

/// Once per pass: the check at start when the preference is on (the `Updater` runs it once per
/// launch), else only the read of the last update's outcome (also once, inside the `Updater`).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn tick(app: &mut PhotocraftApp) {
    use craft::update::updater::Status;
    let Some(updater) = app.updates_rt.updater.as_mut() else { return };
    if app.session.prefs().general.automatically_check_updates {
        updater.check_at_start();
    } else {
        updater.read_last_update();
    }
    if !app.updates_rt.outcome_announced && matches!(updater.status(), Status::Updated(_) | Status::InstallFailed(_)) {
        app.updates_rt.outcome_announced = true;
        app.ui.updates_open = true;
    }
}

/// The web build has no checker.
#[cfg(target_arch = "wasm32")]
pub(crate) fn tick(_app: &mut PhotocraftApp) {}

/// The web build has no checker.
#[cfg(target_arch = "wasm32")]
pub(crate) fn show(_app: &mut PhotocraftApp, _ctx: &egui::Context) {}

/// Drives the updater's own prompt and the check-result dialog on the framework dialog host. Runs
/// before `DialogHost::run`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn show(app: &mut PhotocraftApp, ctx: &egui::Context) {
    use craft::update::stack_dialogs::{CheckChoice, UpdateCheckDialog};
    use craft::update::updater::{Action, Status};

    // An update starts, and a ready one asks the app to close, only while no work is unsaved.
    let clean = !app.has_unsaved_work();
    let action = match app.updates_rt.updater.as_mut() {
        Some(updater) => {
            updater.tick(ctx);
            updater.run(&mut app.framework.dialogs, clean)
        }
        None => return,
    };
    match action {
        Action::None => {}
        Action::OpenUrl(url) => {
            if !start_download(app, ctx) {
                let _ = crate::links::open(app, ctx, &url);
            }
        }
        // The guarded close path asks about unsaved work and waits for saves; the restart helper
        // relaunches once the process exits.
        Action::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        _ => {}
    }

    follow_download(app);

    // A cancelled result (the dialog withdrawn below) answers nothing.
    if let Some(choice) = app.framework.dialogs.take::<UpdateCheckDialog>().and_then(|result| result.ok()) {
        app.updates_rt.result_dialog = None;
        let Some(updater) = app.updates_rt.updater.as_mut() else { return };
        match choice {
            CheckChoice::CheckNow | CheckChoice::CheckAgain => updater.check_now(),
            CheckChoice::RestartToUpdate => updater.restart_to_update(),
            CheckChoice::Close => {
                updater.dismiss_status();
                app.ui.updates_open = false;
            }
            _ => {}
        }
    }

    // An available release shows in the updater's prompt instead of the result window.
    let Some(updater) = app.updates_rt.updater.as_ref() else { return };
    let wanted = app.ui.updates_open && *updater.status() != Status::Idle && !updater.prompt_open();
    let status = updater.status().clone();
    let dialogs = &mut app.framework.dialogs;
    if wanted {
        if let Ok(id) = dialogs.open_unless_open(UpdateCheckDialog::new(photocraft_engine::build_info::VERSION)) {
            app.updates_rt.result_dialog = Some(id);
        }
        if let Some(dialog) = app.updates_rt.result_dialog.and_then(|id| dialogs.get_mut_by_id::<UpdateCheckDialog>(id)) {
            dialog.set_status(status);
        }
    } else if let Some(id) = app.updates_rt.result_dialog.take() {
        dialogs.cancel_by_id(ctx, id);
    }
}

/// Starts replacing this copy with the release the prompt offered. `false` when it can't, and the
/// release's web page is shown instead.
#[cfg(windows)]
fn start_download(app: &mut PhotocraftApp, ctx: &egui::Context) -> bool {
    if app.updates_rt.installing.is_some() {
        return true;
    }
    let Some(release) = app.updates_rt.updater.as_ref().and_then(|u| u.available()) else { return false };
    app.updates_rt.installing = crate::own_update::Installing::start(release, ctx);
    app.updates_rt.installing.is_some()
}

#[cfg(all(not(windows), not(target_arch = "wasm32")))]
fn start_download(_app: &mut PhotocraftApp, _ctx: &egui::Context) -> bool {
    false
}

/// Shows how the download goes and asks to restart when it is ready.
#[cfg(windows)]
fn follow_download(app: &mut PhotocraftApp) {
    use crate::own_update::Step;
    if !std::mem::replace(&mut app.updates_rt.failure_read, true)
        && let Some(why) = crate::own_update::take_failure()
    {
        crate::dialogs::alerts::alert(app, crate::i18n::fmt(tl!("The update could not be installed: {error}"), &[("error", &why)]));
    }
    let Some(step) = app.updates_rt.installing.as_mut().and_then(crate::own_update::Installing::poll) else { return };
    match step {
        Step::Progress(share) => {
            app.ui.status = crate::i18n::fmt(tl!("Downloading the update: {percent}%"), &[("percent", &format!("{:.0}", share * 100.0))]);
            app.ui.status_error = false;
        }
        Step::Failed(why) => {
            app.updates_rt.installing = None;
            app.ui.status.clear();
            crate::dialogs::alerts::alert(app, crate::i18n::fmt(tl!("The update could not be downloaded: {error}"), &[("error", &why)]));
        }
        Step::Ready(_) => {
            app.ui.status = tl!("The update is ready. It is installed when you close the app.").to_owned();
            ask_to_restart(app);
        }
    }
}

/// Asks whether to restart now for a downloaded update.
#[cfg(not(target_arch = "wasm32"))]
fn ask_to_restart(app: &mut PhotocraftApp) {
    use craft::ui::dialog::{PromptChoice, StandardPrompt};
    let prompt = StandardPrompt::custom(tl!("The update is ready. Restart now to install it, or it is installed when you close the app.").to_owned())
        .title(photocraft_engine::brand::NAME)
        .button(PromptChoice::Proceed, tl!("Restart Now").to_owned())
        .button(PromptChoice::Cancel, tl!("Later").to_owned())
        .tag(RestartToUpdate);
    // With another question open, the status line has said it.
    let _ = crate::dialogs::alerts::open_prompt(app, prompt);
}

#[cfg(all(not(windows), not(target_arch = "wasm32")))]
fn follow_download(_app: &mut PhotocraftApp) {}

/// Restart Now closes the app, which asks about unsaved work first; the update follows once it has closed.
pub(crate) fn answer(app: &mut PhotocraftApp, ctx: &egui::Context, answer: &mut craft::ui::dialog::PromptAnswer) -> bool {
    if answer.take_tag::<RestartToUpdate>().is_none() {
        return false;
    }
    let restart = answer.choice == craft::ui::dialog::PromptChoice::Proceed;
    #[cfg(windows)]
    if let Some(installing) = app.updates_rt.installing.as_mut() {
        installing.restart = restart;
    }
    #[cfg(not(windows))]
    let _ = app;
    if restart {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
    true
}

/// As the app ends: a downloaded update is put in place once it has.
pub(crate) fn finish_at_exit(app: &mut PhotocraftApp) {
    #[cfg(windows)]
    if let Some(Err(e)) = app.updates_rt.installing.take().map(crate::own_update::Installing::finish_at_exit) {
        log::error!("the update could not be started: {e}");
    }
    #[cfg(not(windows))]
    let _ = app;
}

/// The updater's installation progress or error line, for `ui.inspect`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn status_message(app: &PhotocraftApp) -> Option<String> {
    app.updates_rt.updater.as_ref()?.status_message()
}

/// The web build has no updater, so no message.
#[cfg(target_arch = "wasm32")]
pub(crate) fn status_message(_app: &PhotocraftApp) -> Option<String> {
    None
}

/// Offers `version` as an available release, as a check at start would, for the snapshot example.
#[cfg(not(target_arch = "wasm32"))]
pub fn preview_release(app: &mut PhotocraftApp, version: &str, url: &str) {
    if app.updates_rt.updater.is_none() {
        // The snapshot harness can offer a synthetic release without enabling live checks.
        app.updates_rt.updater = stable_updater(Some(crate::os_window::identity()), || {
            let mut updater = craft::update::updater::Updater::new(&crate::UPDATE_APP, photocraft_engine::build_info::VERSION);
            updater.set_checks_enabled(false);
            updater
        });
    }
    let Some(updater) = app.updates_rt.updater.as_mut() else { return };
    updater.offer(craft::update::Release {
        tag: format!("v{version}"),
        version: craft::update::parse_version(version),
        name: format!("{} {version}", photocraft_engine::brand::NAME),
        html_url: url.into(),
        ..Default::default()
    });
    app.ui.updates_open = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Services, menus};
    use photocraft_engine::Session;
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    fn app() -> Box<PhotocraftApp> {
        PhotocraftApp::new(Session::new(), Services::default())
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn a_ui_harness_has_no_updater_even_with_automatic_checks_on() {
        let mut app = app();
        assert!(app.session.prefs().general.automatically_check_updates);
        assert!(app.updates_rt.updater.is_none(), "a harness must not construct the desktop updater");
        tick(&mut app);
        assert!(!app.ui.updates_open);
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn manual_check_works_when_automatic_checks_are_off_and_opens_status() {
        let (started, checks) = mpsc::channel();
        let started = Mutex::new(started);
        let source: craft::update::updater::CheckSource = Arc::new(move || {
            let _ = started.lock().unwrap().send(());
            Err("offline".into())
        });
        let mut app = app();
        let ctx = app.ctx().clone();
        let command = "help.checkForUpdates";
        let menu_enabled = |app: &mut PhotocraftApp| menus::row(menus::model(app, &ctx).rows(), command).unwrap().enabled;
        app.updates_rt.updater = None;
        assert!(!menu_enabled(&mut app), "a desktop launch without an updater must keep the menu item disabled");
        assert!(menus::invoke(&mut app, &ctx, command, serde_json::json!({})).is_err());
        assert!(!app.ui.updates_open);

        app.updates_rt.updater = Some(craft::update::updater::Updater::new(&crate::UPDATE_APP, photocraft_engine::build_info::VERSION).with_source(source));
        app.session.edit_prefs(|p| p.general.automatically_check_updates = false);

        tick(&mut app);
        assert!(checks.recv_timeout(Duration::from_millis(100)).is_err(), "no automatic check while the preference is off");
        assert_eq!(*app.updates_rt.updater.as_ref().unwrap().status(), craft::update::updater::Status::Idle);

        assert!(menu_enabled(&mut app), "Help must offer a manual check with automatic checks off and no document");
        menus::invoke(&mut app, &ctx, command, serde_json::json!({})).unwrap();
        assert!(app.ui.updates_open);
        assert_ne!(*app.updates_rt.updater.as_ref().unwrap().status(), craft::update::updater::Status::Idle);
        assert!(checks.recv_timeout(Duration::from_secs(5)).is_ok(), "the manual check ran");
    }

    #[test]
    fn update_window_is_drivable_and_bad_state_changes_are_atomic() {
        let mut app = app();
        let ctx = app.ctx().clone();
        let call = |app: &mut PhotocraftApp, method: &str, params: Value| {
            let (req, _) = crate::control::ControlRequest::new(method, params);
            match crate::control::handle(app, &ctx, &req) {
                crate::control::Reply::Done(value) => value,
                _ => panic!("expected an immediate reply"),
            }
        };
        assert_eq!(call(&mut app, "ui.set", serde_json::json!({"updatesOpen": true}))["ok"], true);
        let inspected = call(&mut app, "ui.inspect", serde_json::json!({}));
        assert_eq!(inspected["result"]["updatesOpen"], true);
        assert_eq!(inspected["result"]["updates"]["supported"], true);
        assert_eq!(call(&mut app, "ui.set", serde_json::json!({"updatesOpen": false, "maskTarget": "bad"}))["ok"], false);
        assert!(app.ui.updates_open);
        assert_eq!(call(&mut app, "ui.set", serde_json::json!({"updatesOpen": false}))["ok"], true);
        assert!(!app.ui.updates_open);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod profile_tests {
    use super::*;
    use crate::os_window::LaunchIdentity;
    #[test]
    fn a_nightly_never_even_constructs_the_stable_updater() {
        let calls = std::cell::Cell::new(0);
        let nightly = stable_updater(Some(LaunchIdentity::NightlyV1), || {
            calls.set(calls.get() + 1);
            42
        });
        assert_eq!(nightly, None);
        assert_eq!(calls.get(), 0, "Updater::new reads stable installed-version state");
        assert_eq!(
            stable_updater(Some(LaunchIdentity::Stable), || {
                calls.set(calls.get() + 1);
                42
            }),
            Some(42)
        );
        assert_eq!(calls.get(), 1);
    }
}
