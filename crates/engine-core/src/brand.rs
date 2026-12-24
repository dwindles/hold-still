//! This app's own name and identity, in one place: to rename the app, change `brand/names.rs` and
//! the folder and id here. `studio/icon.py` draws the icon.
//!
//! The app is a modified version of PhotoCraft. Interface text keeps "PhotoCraft" as its
//! translation key, so upstream changes still merge and translations still match; [`renamed`] puts
//! [`NAME`] in when the text is shown. Ids, file formats, environment variables and settings keys keep
//! their upstream names, so documents, scripts and actions stay compatible.

mod names;

pub use names::{CREDIT, MAKER, NAME};

/// The line under the name in the About window.
pub const TAGLINE: &str = "A photo editor by Hold On Quietly";

/// The name as one path component: the settings folder and the agents' folder.
pub const FOLDER: &str = "Hold Still";
/// The folder beside a portable copy that holds its settings and updates.
pub const PORTABLE_FOLDER: &str = "HoldStillData";
/// The windows' app id, which keeps this app apart from PhotoCraft in docks and taskbars.
pub const APP_ID: &str = "com.holdonquietly.holdstill";

/// The GitHub repository (`owner/name`) this app's own releases are published in, never the upstream
/// one: that would install PhotoCraft over it. While it is `None`, only a portable copy with an
/// `update-source.txt` beside it has updates (`own_update` in the interface crate).
pub const UPDATE_REPO: Option<&str> = Some("dwindles/hold-still");

/// The name interface text is written with.
pub const UPSTREAM_NAME: &str = "PhotoCraft";

/// `text` with this app's name in place of the upstream one, or `None` when it doesn't name it.
pub fn renamed(text: &str) -> Option<String> {
    text.contains(UPSTREAM_NAME).then(|| text.replace(UPSTREAM_NAME, NAME))
}

/// `text` as it is shown: with this app's name in place of the upstream one.
pub fn shown(text: impl Into<String>) -> String {
    let text = text.into();
    renamed(&text).unwrap_or(text)
}

/// The name of a colour profile as it is shown: the built-in profiles end with the upstream name in brackets, which
/// becomes this app's. Any other profile keeps the name its file gives it. Only for display: the name stored in a
/// document's profile stays.
pub fn shown_profile(name: &str) -> String {
    name.replace(&format!("{UPSTREAM_NAME})"), &format!("{NAME})")).replace("PhotoCraft Coated CMYK (synthetic", "Hold Still Coated CMYK (synthetic")
}

#[cfg(test)]
mod tests {
    use super::{NAME, renamed, shown_profile};

    #[test]
    fn a_built_in_profile_shows_this_apps_name_and_a_file_keeps_its_own() {
        let builtin = craft_cms::Builtin::ALL.iter().map(|profile| shown_profile(profile.description()));
        assert!(builtin.into_iter().all(|name| !name.contains(super::UPSTREAM_NAME)));
        assert_eq!(shown_profile("PhotoCraft Studio CMYK"), "PhotoCraft Studio CMYK");
    }

    #[test]
    fn a_sentence_naming_the_app_keeps_its_punctuation() {
        let shown = renamed("Restart PhotoCraft. Then open PhotoCraft.").unwrap();
        assert_eq!(shown.matches(NAME).count(), 2);
        assert_eq!(shown.matches('.').count(), 2, "{shown}");
        assert_eq!(renamed("Open a file."), None);
    }
}
