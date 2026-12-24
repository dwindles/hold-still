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

/// Interface text as it is shown: [`renamed`], and `.still` in place of `.pcraft`, the upstream app's own file type. Only
/// the type on its own changes: a file's name that ends in it (`poster.pcraft`) stays, since the text may already have one
/// filled in. `None` when nothing changes.
pub fn interface_text(text: &str) -> Option<String> {
    let still = still_type(text);
    renamed(still.as_deref().unwrap_or(text)).or(still)
}

/// `text` with every `.pcraft` that no file name runs into replaced by `.still`, or `None` when there is none.
fn still_type(text: &str) -> Option<String> {
    const UPSTREAM_TYPE: &str = ".pcraft";
    let mut out = String::new();
    let mut kept = 0;
    for (at, found) in text.match_indices(UPSTREAM_TYPE) {
        let before = text.get(..at).and_then(|t| t.chars().next_back());
        if before.is_none_or(|c| c.is_whitespace() || "(*/,\"'“‘«「（、".contains(c)) {
            out.push_str(text.get(kept..at)?);
            out.push_str(".still");
            kept = at + found.len();
        }
    }
    (kept > 0).then(|| out + text.get(kept..).unwrap_or_default())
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
    use super::{NAME, interface_text, renamed, shown_profile};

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

    #[test]
    fn interface_text_names_this_apps_file_type() {
        assert_eq!(interface_text("Choose PhotoCraft (.pcraft).").as_deref(), Some("Choose Hold Still (.still)."));
        assert_eq!(interface_text("Save Full-Size Composite in .pcraft Files").as_deref(), Some("Save Full-Size Composite in .still Files"));
        assert_eq!(interface_text("Restart PhotoCraft."), renamed("Restart PhotoCraft."));
        assert_eq!(interface_text("Open a file."), None);
        assert_eq!(interface_text("PSD, PSB, .pcraft or *.pcraft").as_deref(), Some("PSD, PSB, .still or *.still"));
    }

    #[test]
    fn a_file_name_in_interface_text_keeps_its_extension() {
        assert_eq!(interface_text("old.pcraft was saved over from another tab"), None);
        assert_eq!(interface_text("\"my art (2).pcraft\" has no file"), None);
        assert_eq!(interface_text("Save old.pcraft as .pcraft").as_deref(), Some("Save old.pcraft as .still"));
    }
}
