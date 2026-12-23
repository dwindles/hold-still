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

#[cfg(test)]
mod tests {
    use super::{NAME, renamed};

    #[test]
    fn a_sentence_naming_the_app_keeps_its_punctuation() {
        let shown = renamed("Restart PhotoCraft. Then open PhotoCraft.").unwrap();
        assert_eq!(shown.matches(NAME).count(), 2);
        assert_eq!(shown.matches('.').count(), 2, "{shown}");
        assert_eq!(renamed("Open a file."), None);
    }
}
