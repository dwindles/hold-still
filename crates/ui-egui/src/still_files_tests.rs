use super::*;
use crate::Services;
use craft::ui::dialog::StandardPrompt;
use photocraft_engine::Session;

fn app() -> Box<PhotocraftApp> {
    PhotocraftApp::new(Session::new(), Services::default())
}

/// The tests' own program has no library beside it, as an app that isn't the portable Windows one.
#[test]
fn a_copy_without_the_library_offers_nothing() {
    let mut app = app();
    let ctx = app.ctx().clone();
    assert!(!offered());
    assert!(!crate::menus::is_enabled(&app, COMMAND));
    assert!(crate::menus::invoke(&mut app, &ctx, COMMAND, json!({})).is_err());
    saved(&mut app, "C:/pictures/a.still");
    assert!(app.framework.dialogs.get::<StandardPrompt>().is_none());
}

#[test]
fn the_question_is_asked_until_it_is_answered() {
    let mut app = app();
    ask(&mut app);
    assert!(crate::dialogs::alerts::prompt_tagged::<Ask>(&app).is_some());
    let mut app = self::app();
    crate::dialogs::alerts::remember_skip(&mut app, PREF);
    ask(&mut app);
    assert!(app.framework.dialogs.get::<StandardPrompt>().is_none());
}

/// The drawn menu is built again only when what it shows changed.
#[test]
fn the_menu_is_ticked_while_the_pictures_are_on() {
    let mut app = app();
    let ctx = app.ctx().clone();
    let mut ticked = |on| {
        app.still_files.on = on;
        let model = crate::menus::model(&mut app, &ctx);
        crate::menus::row(model.rows(), COMMAND).expect("the command is in the menu").kind
    };
    assert_eq!([false, true, false].map(&mut ticked), [false, true, false].map(craft::menu::ItemKind::Check));
}

#[cfg(windows)]
mod registry {
    use super::super::windows::{Place, linked, read, refresh_at, remove, set_at};
    use std::path::{Path, PathBuf};
    use winsafe::{HKEY, RegistryValue, co};

    /// A place of its own in the user's registry, taken away at the end.
    struct Root(String);

    impl Root {
        fn new(name: &str) -> Self {
            Root(format!("Software\\HoldStillTests\\{}-{name}", std::process::id()))
        }

        fn has(&self, key: &str) -> bool {
            HKEY::CURRENT_USER.RegOpenKeyEx(Some(&format!("{}\\{key}", self.0)), co::REG_OPTION::default(), co::KEY::READ).is_ok()
        }
    }

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = HKEY::CURRENT_USER.RegDeleteTree(Some(&self.0));
        }
    }

    fn portable(dir: &Path, library: &[u8]) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("portable.txt"), "").unwrap();
        std::fs::write(dir.join("Still Preview.dll"), library).unwrap();
        let exe = dir.join("Hold Still.exe");
        std::fs::write(&exe, "").unwrap();
        exe
    }

    fn copies(dir: &Path) -> usize {
        std::fs::read_dir(dir.join("HoldStillData/explorer")).map_or(0, Iterator::count)
    }

    const OPEN: &str = "HoldStill.Document\\shell\\open\\command";

    #[test]
    fn turning_it_on_links_the_files_and_off_leaves_nothing() {
        let (root, dir) = (Root::new("on-off"), tempfile::tempdir().unwrap());
        let exe = portable(dir.path(), b"one");
        let place = Place::of(&exe).unwrap();
        assert_eq!(refresh_at(&root.0, &place), (false, false), "nothing is written unasked");
        assert!(!root.has(".still"));
        set_at(&root.0, &place, true).unwrap();
        assert_eq!(read(&root.0, ".still", None).unwrap(), "HoldStill.Document");
        assert_eq!(read(&root.0, OPEN, None).unwrap(), format!("\"{}\" \"%1\"", exe.display()));
        let class = read(&root.0, ".still\\ShellEx\\{e357fccd-a995-4576-b01f-234630154e96}", None).unwrap();
        let library = read(&root.0, &format!("CLSID\\{class}\\InprocServer32"), None).unwrap();
        assert_eq!(std::fs::read(&library).unwrap(), b"one");
        assert_ne!(Path::new(&library).parent(), exe.parent(), "the one an update replaces is never in use");
        assert_eq!(refresh_at(&root.0, &place), (true, false));
        set_at(&root.0, &place, false).unwrap();
        for key in [".still", "HoldStill.Document", &format!("CLSID\\{class}")] {
            assert!(!root.has(key), "{key}");
        }
        assert_eq!(copies(dir.path()), 0);
        remove(&root.0).unwrap();
    }

    #[test]
    fn an_updated_or_moved_app_is_linked_again_but_another_copy_is_not() {
        let (root, dir) = (Root::new("moves"), tempfile::tempdir().unwrap());
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        let exe = portable(&a, b"one");
        set_at(&root.0, &Place::of(&exe).unwrap(), true).unwrap();
        portable(&a, b"two");
        assert_eq!(refresh_at(&root.0, &Place::of(&exe).unwrap()), (true, true));
        assert_eq!(copies(&a), 1, "the old library is gone");
        let other = portable(&b, b"two");
        assert_eq!(refresh_at(&root.0, &Place::of(&other).unwrap()), (false, false));
        assert_eq!(linked(&root.0).unwrap(), exe);
        std::fs::remove_file(&exe).unwrap();
        assert_eq!(refresh_at(&root.0, &Place::of(&other).unwrap()), (true, true));
        assert_eq!(linked(&root.0).unwrap(), other);
    }

    #[test]
    fn what_another_program_did_with_the_files_stays() {
        let (root, dir) = (Root::new("others"), tempfile::tempdir().unwrap());
        let exe = portable(dir.path(), b"one");
        let place = Place::of(&exe).unwrap();
        set_at(&root.0, &place, true).unwrap();
        let (key, _) = HKEY::CURRENT_USER.RegCreateKeyEx(&format!("{}\\.still", root.0), None, co::REG_OPTION::NON_VOLATILE, co::KEY::WRITE, None).unwrap();
        key.RegSetValueEx(None, RegistryValue::Sz("Other.App".into())).unwrap();
        set_at(&root.0, &place, false).unwrap();
        assert_eq!(read(&root.0, ".still", None).unwrap(), "Other.App");
        assert!(!root.has("HoldStill.Document"));
    }
}
