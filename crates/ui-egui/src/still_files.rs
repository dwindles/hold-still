//! `.still` files in Windows: File › Show Pictures on .still Files registers this copy of the app for
//! the signed-in user, so Explorer shows each file's picture and a double-click opens it here. The
//! picture is drawn by `packaging/windows/still-preview`, a library beside the program. Nothing is
//! registered until the user asks, and the same command takes it all away.
//!
//! Explorer keeps a library it uses open, which would stop an update from replacing it. So a copy named
//! after its contents is registered, in the app's data folder, and the one beside the program is free.

use serde_json::{Value, json};

use crate::PhotocraftApp;

/// The command.
pub(crate) const COMMAND: &str = "file.showStillPreviews";

/// Whether the pictures are on, as far as was last read.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct StillFiles {
    on: bool,
    read: bool,
}

/// Whether this copy can show them: the Windows app with its library beside it.
pub(crate) fn offered() -> bool {
    #[cfg(windows)]
    {
        static OFFERED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| windows::Place::of_this_app().is_some());
        *OFFERED
    }
    #[cfg(not(windows))]
    false
}

/// Whether the command is checked.
pub(crate) fn checked(app: &PhotocraftApp) -> bool {
    app.still_files.on
}

/// Turns the pictures on or off (`{"on": bool}`, else the other way).
pub(crate) fn run(app: &mut PhotocraftApp, params: &Value) -> Result<Value, String> {
    if !offered() {
        return Err(tl!("Pictures on .still files need the Windows app.").to_owned());
    }
    let on = params.get("on").and_then(Value::as_bool).unwrap_or(!app.still_files.on);
    #[cfg(windows)]
    windows::set(on)?;
    app.still_files = StillFiles { on, read: true };
    app.ui.status = if on {
        tl!("Folders now show the picture on .still files, and a double-click opens them here")
    } else {
        tl!("Folders no longer show pictures on .still files")
    }
    .to_owned();
    app.ui.status_error = false;
    Ok(json!({"on": on}))
}

/// Once a run, reads whether the pictures are on, and registers this copy again when it was updated or moved.
pub(crate) fn start(app: &mut PhotocraftApp) {
    if app.still_files.read || !offered() {
        return;
    }
    app.still_files.read = true;
    #[cfg(windows)]
    {
        app.still_files.on = windows::refresh();
    }
}

/// The preference that the question was answered.
const PREF: &str = "stillFiles.ask";

struct Ask;

/// Asks, once, whether to turn the pictures on: after the user first saved a `.still` file at `path`.
pub(crate) fn saved(app: &mut PhotocraftApp, path: &str) {
    if !path.to_ascii_lowercase().ends_with(&format!(".{}", photocraft_format::STILL_EXTENSION)) || !offered() || app.still_files.on {
        return;
    }
    ask(app);
}

fn ask(app: &mut PhotocraftApp) {
    use craft::ui::dialog::{PromptChoice, StandardPrompt};
    if crate::dialogs::alerts::dismissed(app, PREF) {
        return;
    }
    let question =
        tl!("Show the picture on your .still files in Windows folders, and open them here with a double-click? You can change this later in the File menu.");
    let prompt = StandardPrompt::custom(question.to_owned())
        .title(tl!("Pictures on .still Files").to_owned())
        .button(PromptChoice::Proceed, tl!("Yes").to_owned())
        .button(PromptChoice::Cancel, tl!("Not Now").to_owned())
        .tag(Ask);
    let _ = crate::dialogs::alerts::open_prompt(app, prompt);
}

/// The `PROMPTS` entry of the question. `false` for another family's answer.
pub(crate) fn answer(app: &mut PhotocraftApp, _ctx: &egui::Context, answer: &mut craft::ui::dialog::PromptAnswer) -> bool {
    if answer.take_tag::<Ask>().is_none() {
        return false;
    }
    crate::dialogs::alerts::remember_skip(app, PREF);
    if answer.choice == craft::ui::dialog::PromptChoice::Proceed
        && let Err(error) = run(app, &json!({"on": true}))
    {
        crate::dialogs::alerts::report_error(app, error);
    }
    true
}

#[cfg(windows)]
mod windows {
    use std::path::{Path, PathBuf};

    use photocraft_engine::brand;
    use winsafe::{HKEY, RegistryValue, co};

    /// The library beside the program (`studio/pack.py` puts it there).
    const LIBRARY: &str = "Still Preview.dll";
    /// The class the library makes, `CLASS` in its source.
    const CLASS: &str = "{e1b92d2b-7eca-4e84-a72e-2b9f2c07b735}";
    /// Windows' name for what shows a file's preview.
    const PREVIEW_HANDLER: &str = "{e357fccd-a995-4576-b01f-234630154e96}";
    /// Our name for the file type.
    const KIND: &str = "HoldStill.Document";
    /// Where a user's own file types are.
    const CLASSES: &str = "Software\\Classes";

    /// The program and its library.
    pub(super) struct Place {
        exe: PathBuf,
        library: PathBuf,
        /// Where the copy that Explorer uses goes.
        copies: PathBuf,
    }

    impl Place {
        pub(super) fn of_this_app() -> Option<Self> {
            Self::of(&std::env::current_exe().ok()?)
        }

        /// The place of the portable copy whose program is `exe`.
        pub(super) fn of(exe: &Path) -> Option<Self> {
            let folder = exe.parent()?;
            let library = folder.join(LIBRARY);
            (library.is_file() && folder.join("portable.txt").is_file()).then(|| Self {
                exe: exe.to_owned(),
                library,
                copies: folder.join(brand::PORTABLE_FOLDER).join("explorer"),
            })
        }

        /// The copy of the library Explorer uses, made when it isn't there.
        pub(super) fn copy(&self) -> Result<PathBuf, String> {
            let bytes = std::fs::read(&self.library).map_err(|e| e.to_string())?;
            let name = format!("still-preview-{}.dll", &blake3::hash(&bytes).to_hex()[..16]);
            let copy = self.copies.join(name);
            if !std::fs::read(&copy).is_ok_and(|there| there == bytes) {
                std::fs::create_dir_all(&self.copies).map_err(|e| e.to_string())?;
                std::fs::write(&copy, bytes).map_err(|e| e.to_string())?;
            }
            Ok(copy)
        }

        /// Removes the copies but `keep`. One that Explorer still has open stays until another time.
        pub(super) fn tidy(&self, keep: Option<&Path>) {
            for entry in std::fs::read_dir(&self.copies).into_iter().flatten().flatten() {
                let path = entry.path();
                let ours = entry.file_name().to_str().is_some_and(|name| name.starts_with("still-preview-") && name.ends_with(".dll"));
                if ours && Some(path.as_path()) != keep {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }

    /// The values that link `.still` files to `exe` and `library`: a key, the name of its value (its own when none), and the value.
    pub(super) fn values(exe: &Path, library: &Path) -> Vec<(String, Option<&'static str>, String)> {
        let (exe, library) = (exe.display(), library.display().to_string());
        let ext = format!(".{}", photocraft_format::STILL_EXTENSION);
        vec![
            (format!("CLSID\\{CLASS}"), None, format!("{} previews", brand::NAME)),
            (format!("CLSID\\{CLASS}\\InprocServer32"), None, library),
            (format!("CLSID\\{CLASS}\\InprocServer32"), Some("ThreadingModel"), "Apartment".into()),
            (KIND.into(), None, format!("{} picture", brand::NAME)),
            (format!("{KIND}\\DefaultIcon"), None, format!("\"{exe}\",0")),
            (format!("{KIND}\\shell\\open\\command"), None, format!("\"{exe}\" \"%1\"")),
            (format!("{KIND}\\ShellEx\\{PREVIEW_HANDLER}"), None, CLASS.into()),
            // Windows reads only the name of this one; its text can't be empty, which `winsafe` passes as a null pointer.
            (format!("{ext}\\OpenWithProgids"), Some(KIND), KIND.into()),
            (format!("{ext}\\ShellEx\\{PREVIEW_HANDLER}"), None, CLASS.into()),
            (ext, None, KIND.into()),
        ]
    }

    /// The text at `key` under `root`.
    pub(super) fn read(root: &str, key: &str, name: Option<&str>) -> Option<String> {
        let key = HKEY::CURRENT_USER.RegOpenKeyEx(Some(&format!("{root}\\{key}")), co::REG_OPTION::default(), co::KEY::READ).ok()?;
        match key.RegQueryValueEx(name).ok()? {
            RegistryValue::Sz(text) => Some(text),
            _ => None,
        }
    }

    pub(super) fn write(root: &str, values: &[(String, Option<&'static str>, String)]) -> Result<(), String> {
        for (key, name, value) in values {
            let (key, _) = HKEY::CURRENT_USER
                .RegCreateKeyEx(&format!("{root}\\{key}"), None, co::REG_OPTION::NON_VOLATILE, co::KEY::WRITE, None)
                .map_err(|e| e.to_string())?;
            key.RegSetValueEx(*name, RegistryValue::Sz(value.clone())).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Takes away what [`write`] wrote. What another program put on `.still` files stays.
    pub(super) fn remove(root: &str) -> Result<(), String> {
        let gone = |result: Result<(), co::ERROR>| match result {
            Err(e) if e != co::ERROR::FILE_NOT_FOUND => Err(e.to_string()),
            _ => Ok(()),
        };
        let ext = format!(".{}", photocraft_format::STILL_EXTENSION);
        let handler = format!("{ext}\\ShellEx\\{PREVIEW_HANDLER}");
        let own = |key: &str, value: &str| read(root, key, None).is_some_and(|found| found == value);
        if own(&handler, CLASS) {
            gone(HKEY::CURRENT_USER.RegDeleteTree(Some(&format!("{root}\\{handler}"))))?;
        }
        for (key, name, ours) in [(format!("{ext}\\OpenWithProgids"), Some(KIND), true), (ext.clone(), None, own(&ext, KIND))] {
            if ours && let Ok(key) = HKEY::CURRENT_USER.RegOpenKeyEx(Some(&format!("{root}\\{key}")), co::REG_OPTION::default(), co::KEY::WRITE) {
                gone(key.RegDeleteValue(name))?;
            }
        }
        for key in [format!("{ext}\\ShellEx"), format!("{ext}\\OpenWithProgids"), ext] {
            let path = format!("{root}\\{key}");
            if is_empty(&path) {
                gone(HKEY::CURRENT_USER.RegDeleteKey(&path))?;
            }
        }
        for key in [KIND.to_owned(), format!("CLSID\\{CLASS}")] {
            gone(HKEY::CURRENT_USER.RegDeleteTree(Some(&format!("{root}\\{key}"))))?;
        }
        Ok(())
    }

    /// Whether the key at `path` is there and holds nothing.
    fn is_empty(path: &str) -> bool {
        let (mut keys, mut values) = (0, 0);
        HKEY::CURRENT_USER
            .RegOpenKeyEx(Some(path), co::REG_OPTION::default(), co::KEY::READ)
            .and_then(|key| key.RegQueryInfoKey(None, Some(&mut keys), None, None, Some(&mut values), None, None, None, None))
            .is_ok_and(|()| keys == 0 && values == 0)
    }

    /// The program that `.still` files are linked to.
    pub(super) fn linked(root: &str) -> Option<PathBuf> {
        let command = read(root, &format!("{KIND}\\shell\\open\\command"), None)?;
        Some(PathBuf::from(command.strip_prefix('"')?.split_once('"')?.0))
    }

    /// Links `.still` files to the app at `place`, or takes the link away.
    pub(super) fn set_at(root: &str, place: &Place, on: bool) -> Result<(), String> {
        if on {
            let copy = place.copy()?;
            write(root, &values(&place.exe, &copy))?;
            place.tidy(Some(&copy));
        } else {
            remove(root)?;
            place.tidy(None);
        }
        Ok(())
    }

    /// Whether this app is linked; one that was updated, or moved from a place that is gone, is linked again.
    /// The flag is whether anything was written.
    pub(super) fn refresh_at(root: &str, place: &Place) -> (bool, bool) {
        let Some(exe) = linked(root) else { return (false, false) };
        if exe != place.exe && exe.is_file() {
            return (false, false);
        }
        let same = |copy: &Path| values(&place.exe, copy).iter().all(|(key, name, value)| read(root, key, *name).as_deref() == Some(value));
        match place.copy() {
            Ok(copy) if same(&copy) => (true, false),
            Ok(_) => {
                let done = set_at(root, place, true);
                if let Err(e) = &done {
                    log::warn!(".still files could not be linked again: {e}");
                }
                (done.is_ok(), true)
            }
            Err(e) => {
                log::warn!("the preview library could not be copied: {e}");
                (true, false)
            }
        }
    }

    pub(super) fn set(on: bool) -> Result<(), String> {
        let place = Place::of_this_app().ok_or("this copy has no preview library")?;
        let done = set_at(CLASSES, &place, on);
        hold_still_shell_notify::file_types_changed();
        done
    }

    pub(super) fn refresh() -> bool {
        let Some(place) = Place::of_this_app() else { return false };
        let (on, wrote) = refresh_at(CLASSES, &place);
        if wrote {
            hold_still_shell_notify::file_types_changed();
        }
        on
    }
}

#[cfg(test)]
#[path = "still_files_tests.rs"]
mod tests;
