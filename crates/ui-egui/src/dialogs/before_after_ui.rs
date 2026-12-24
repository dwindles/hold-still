//! File › Export › Before and After: the rows of its dialog. The canvas's own comparison is
//! `canvas::before_after`.

use craft::ui::patterns::form_dialogs::{Param, ParamKind};
use craft::ui::runtime::env::Label;
use craft::ui::runtime::requests::PathKind;

use crate::PhotocraftApp;

/// The command.
pub(crate) const COMMAND: &str = photocraft_engine::before_after_cmds::CMD;

/// The row for `p`: words for what a file is, the line where the canvas shows it, and only the rows a
/// picture or a clip reads enabled.
pub(crate) fn row(app: &PhotocraftApp, command: &str, mut p: Param) -> Param {
    if command != COMMAND {
        return p;
    }
    let choice =
        |options: &[(&str, &'static str)]| ParamKind::choice(options.iter().map(|(id, label)| ((*id).to_owned(), Label::from(*label))).collect(), None);
    match p.key.as_str() {
        "dir" => {
            p = p.browse(PathKind::Folder);
            p.label = tl!("Folder").into();
            p
        }
        "save" => Param::new(
            p.key,
            tl!("Save As"),
            choice(&[("jpeg", tl!("Picture (JPEG)")), ("png", tl!("Picture (PNG)")), ("mp4", tl!("Video Clip (MP4)")), ("gif", tl!("Animated GIF"))]),
        ),
        "position" => {
            let shown = crate::canvas::before_after::position(app);
            if let (Some(at), ParamKind::Range { default, .. }) = (shown, &mut p.kind) {
                *default = (at * 100.0).round();
                p = p.not_remembered();
            }
            p.label = tl!("Line Position (%)").into();
            p.enabled_when_in("save", ["jpeg", "png"])
        }
        "line" => Param::new(p.key, tl!("Line"), choice(&[("vertical", tl!("Vertical")), ("horizontal", tl!("Horizontal"))])),
        "labels" => {
            p.label = tl!("Show Before and After Labels").into();
            p
        }
        "seconds" => {
            p.label = tl!("Clip Length (seconds)").into();
            p.enabled_when_in("save", ["mp4", "gif"])
        }
        "longestSide" => {
            p.label = tl!("Longest Side in Pixels (0 = automatic)").into();
            p
        }
        _ => p,
    }
}
