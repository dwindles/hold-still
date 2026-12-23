//! Updates from this app's own releases on GitHub. The repository they come from is
//! [`photocraft_engine::brand::UPDATE_REPO`] or, for a portable copy, the `owner/name` in
//! `update-source.txt` beside the program; without either the app has no updates.
//!
//! craft-update finds the release and shows the prompt, but its installer takes only signed
//! programs. A portable copy is therefore updated here: the release's `-portable.zip` is downloaded
//! over HTTPS and compared with the SHA-256 GitHub publishes for it, and once the app has closed a
//! copy of this program unpacks it over the folder (settings are not in it) and starts the new
//! version. If a file can't be replaced the previous ones are put back. Other copies get the
//! release's web page.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use craft::update::app::App;
use craft::update::{CheckError, Release};
use photocraft_engine::brand;

/// The file beside a portable copy that names the repository its updates come from.
pub const SOURCE_FILE: &str = "update-source.txt";
/// The first argument of the copy that finishes an update.
pub const FINISH_FLAG: &str = "--finish-own-update";
/// The start of the names of the files a release offers: `hold-still-1.2.0-windows-x64-portable.zip`.
pub const ASSET_STEM: &str = "hold-still";

/// `text` as `owner/name`, or `None` when it isn't one.
fn repository(text: &str) -> Option<String> {
    let text = text.trim().trim_start_matches("https://github.com/").trim_end_matches('/');
    let (owner, name) = text.split_once('/')?;
    let plain = |part: &str| !part.is_empty() && !part.starts_with('.') && part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    (plain(owner) && plain(name) && text.len() < 200).then(|| text.to_owned())
}

/// The folder of this program when it is a portable copy.
fn portable_folder(exe: &Path) -> Option<&Path> {
    exe.parent().filter(|dir| dir.join("portable.txt").is_file())
}

/// The repository this app's updates come from.
pub fn repo() -> Option<&'static str> {
    static REPO: LazyLock<Option<String>> = LazyLock::new(|| {
        let named = || {
            let exe = std::env::current_exe().ok()?;
            repository(&std::fs::read_to_string(portable_folder(&exe)?.join(SOURCE_FILE)).ok()?)
        };
        brand::UPDATE_REPO.and_then(repository).or_else(named)
    });
    REPO.as_deref()
}

/// This app as craft-update knows it.
pub fn app() -> &'static App {
    static APP: LazyLock<App> = LazyLock::new(|| App {
        icon_png: crate::UPDATE_APP.icon_png,
        accent: crate::UPDATE_APP.accent,
        developer: brand::MAKER,
        bundle_id_override: Some(brand::APP_ID),
        ..App::new(ASSET_STEM, brand::FOLDER, brand::NAME, repo().unwrap_or_default())
    });
    &APP
}

fn http() -> Result<craft::update::Http, String> {
    craft::update::Http::new(&format!("{}/Update", brand::FOLDER))
}

/// The newest release in `list` (GitHub's answer) when it is newer than `running`.
fn newer(list: &str, repo: &str, running: &str) -> Result<Option<Release>, String> {
    let Some(running) = craft::update::parse_version(running) else { return Ok(None) };
    let release = craft::update::parse_github_release_list(list, repo, false)?;
    Ok(release.filter(|r| r.version.as_ref().is_some_and(|v| craft::update::version::offers_update(v, &running))))
}

/// Asks GitHub for a newer release (blocking).
pub(crate) fn check() -> Result<Option<Release>, CheckError> {
    use craft::update::http::Fetched;
    let Some(repo) = repo() else { return Err(CheckError::Failed("this copy has no place to get updates from".into())) };
    match http()?.get_api(&format!("https://api.github.com/repos/{repo}/releases?per_page=30"), None)? {
        Fetched::Body { text, .. } => Ok(newer(&text, repo, photocraft_engine::build_info::VERSION)?),
        Fetched::RateLimited { .. } => Err(CheckError::RateLimited),
        Fetched::NotFound => Err(CheckError::Failed(format!("GitHub has no repository {repo}, or it is private"))),
        Fetched::NotModified => Ok(None),
    }
}

#[cfg(windows)]
pub use portable::finish;
#[cfg(windows)]
pub(crate) use portable::{Installing, Step};

/// Replacing a portable Windows copy.
#[cfg(windows)]
mod portable {
    use super::{ASSET_STEM, FINISH_FLAG, Path, PathBuf, Release, brand, http, portable_folder};
    use craft::update::http::Transfer;
    use craft::update::{Arch, Os, PackageKind, Platform, Stop, pick_asset, process};
    use std::ffi::OsString;
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, TryRecvError, channel};
    use std::time::Duration;

    /// Where an update is downloaded, unpacked and finished from: inside the copy's own data folder.
    fn work_folder(folder: &Path) -> PathBuf {
        folder.join(brand::PORTABLE_FOLDER).join("update")
    }

    /// The note a failed update leaves for the next start.
    fn failure_file(folder: &Path) -> PathBuf {
        work_folder(folder).join("failed.txt")
    }

    /// A download, checked and waiting for the app to close.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct Ready {
        exe: PathBuf,
        zip: PathBuf,
        sha256: String,
    }

    /// What a download reports.
    pub(crate) enum Step {
        /// The share downloaded so far.
        Progress(f32),
        Ready(Ready),
        Failed(String),
    }

    /// An update being downloaded or ready to be put in place.
    pub(crate) struct Installing {
        steps: Receiver<Step>,
        stop: Arc<Stop>,
        pub(crate) ready: Option<Ready>,
        ended: bool,
        /// Whether the app starts again once the update is in place: not when it was closed for another reason.
        pub(crate) restart: bool,
    }

    impl Installing {
        /// Starts downloading `release`, or `None` when this copy can't replace itself with it.
        pub(crate) fn start(release: &Release, ctx: &egui::Context) -> Option<Self> {
            let exe = std::env::current_exe().ok()?;
            let folder = portable_folder(&exe)?.to_owned();
            let platform = Platform::current().filter(|p| p.os == Os::Windows && matches!(p.arch, Arch::X64 | Arch::Arm64 | Arch::X86))?;
            let (asset, _) = pick_asset(release, &[ASSET_STEM], platform, &[PackageKind::PortableZip])?;
            let (asset, stop, (send, steps)) = (asset.clone(), Arc::new(Stop::default()), channel());
            let (halt, ctx) = (stop.clone(), ctx.clone());
            std::thread::Builder::new()
                .name("update-download".into())
                .spawn(move || {
                    let tell = |step| {
                        let _ = send.send(step);
                        ctx.request_repaint();
                    };
                    let fetched = (|| {
                        let sha256 = asset.sha256.clone().ok_or("the release publishes no checksum for its file, so it can't be verified")?;
                        let zip = work_folder(&folder).join("update.zip");
                        std::fs::create_dir_all(work_folder(&folder)).map_err(|e| format!("couldn't write in the app's folder ({e})"))?;
                        http()?.download(&asset.url, &zip, asset.size, &sha256, &halt, &mut |t| {
                            let (Transfer::Bytes { done, total } | Transfer::Reconnecting { done, total }) = t;
                            tell(Step::Progress(done as f32 / total.max(1) as f32));
                        })?;
                        Ok::<_, String>(Ready { exe, zip, sha256 })
                    })();
                    tell(fetched.map_or_else(Step::Failed, Step::Ready));
                })
                .ok()?;
            Some(Self { steps, stop, ready: None, ended: false, restart: false })
        }

        /// The newest report since the last call.
        pub(crate) fn poll(&mut self) -> Option<Step> {
            let mut last = None;
            while !self.ended {
                match self.steps.try_recv() {
                    Ok(step) => {
                        self.ended = !matches!(step, Step::Progress(_));
                        last = Some(step);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.ended = true;
                        last = Some(Step::Failed("the download stopped unexpectedly".into()));
                    }
                }
            }
            if let Some(Step::Ready(ready)) = &last {
                self.ready = Some(ready.clone());
            }
            last
        }

        /// Called as the app ends: starts the copy that puts a ready update in place, and stops a download.
        pub(crate) fn finish_at_exit(self) -> Result<(), String> {
            self.stop.cancel();
            self.ready.map_or(Ok(()), |ready| start_helper(&ready, self.restart))
        }
    }

    /// Copies this program out of the way of its own replacement and starts the copy.
    fn start_helper(ready: &Ready, restart: bool) -> Result<(), String> {
        let folder = portable_folder(&ready.exe).ok_or("this is not a portable copy")?;
        let helpers = work_folder(folder).join("helper");
        std::fs::create_dir_all(&helpers).map_err(|e| e.to_string())?;
        let helper = helpers.join(ready.exe.file_name().ok_or("the program has no name")?);
        std::fs::copy(&ready.exe, &helper).map_err(|e| format!("couldn't prepare the update ({e})"))?;
        let mut cmd = process::command(&helper);
        cmd.arg(FINISH_FLAG).arg(std::process::id().to_string()).arg(&ready.exe).arg(&ready.sha256).arg(if restart { "restart" } else { "stay-closed" });
        process::spawn_detached(cmd)
    }

    /// Puts the update for the program `exe` in place: the downloaded file is compared with
    /// `sha256` again, and every replaced file is put back when one can't be replaced.
    fn replace(exe: &Path, sha256: &str) -> Result<(), String> {
        let folder = portable_folder(exe).ok_or("this is not a portable copy")?;
        let work = work_folder(folder);
        let zip = work.join("update.zip");
        let found = craft::update::http::sha256_file(&zip)?;
        if !found.eq_ignore_ascii_case(sha256) {
            return Err("the downloaded update was changed, so it wasn't installed".into());
        }
        let name = exe.file_name().ok_or("the program has no name")?;
        craft::update::portable::unpack_over(&zip, &work.join("staging"), folder, name, &|_| Ok(()))?;
        let _ = std::fs::remove_file(&zip);
        Ok(())
    }

    /// Finishes an update when this program was started for that: `args` are its arguments without its name.
    /// `None` when it wasn't.
    pub fn finish(args: &[OsString]) -> Option<Result<(), String>> {
        let [flag, rest @ ..] = args else { return None };
        if flag != FINISH_FLAG {
            return None;
        }
        let parsed = match rest {
            [pid, exe, sha256, _] => pid.to_str().and_then(|p| p.parse::<u32>().ok()).zip(sha256.to_str()).map(|(pid, sha)| (pid, PathBuf::from(exe), sha)),
            _ => None,
        };
        let Some((pid, exe, sha256)) = parsed else { return Some(Err("the update's arguments are incomplete".into())) };
        let Some(folder) = portable_folder(&exe) else { return Some(Err("this is not a portable copy".into())) };
        // Only the copy made for this folder's own update does anything.
        let own = std::env::current_exe().ok().and_then(|me| me.parent()?.canonicalize().ok());
        if own.is_none() || own != work_folder(folder).join("helper").canonicalize().ok() {
            return Some(Err("this program isn't the update's own copy".into()));
        }
        let done = if process::wait_for_exit(pid, Duration::from_secs(120)) {
            replace(&exe, sha256)
        } else {
            return Some(Err("the app is still running".into()));
        };
        if let Err(e) = &done {
            let _ = std::fs::write(failure_file(folder), e);
        }
        if rest.last().is_none_or(|word| word != "restart") {
            return Some(done);
        }
        // The new version, or the old one when it is still in place.
        Some(process::spawn_detached(process::command(&exe)).and(done))
    }

    /// Why the last update failed, told once.
    pub(crate) fn take_failure() -> Option<String> {
        let exe = std::env::current_exe().ok()?;
        let file = failure_file(portable_folder(&exe)?);
        let why = std::fs::read_to_string(&file).ok()?;
        let _ = std::fs::remove_file(&file);
        Some(why)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::io::Write as _;

        fn copy_with(version: &str) -> (tempfile::TempDir, PathBuf) {
            let dir = tempfile::tempdir().unwrap();
            let exe = dir.path().join("Hold Still.exe");
            std::fs::write(&exe, version).unwrap();
            std::fs::write(dir.path().join("portable.txt"), "").unwrap();
            std::fs::create_dir_all(work_folder(dir.path())).unwrap();
            std::fs::write(dir.path().join(brand::PORTABLE_FOLDER).join("prefs.toml"), "mine").unwrap();
            (dir, exe)
        }

        /// A stored zip of `files`, written by hand: the workspace has no zip writer here.
        fn zip(path: &Path, files: &[(&str, &[u8])]) -> String {
            let crc = |bytes: &[u8]| {
                !bytes.iter().fold(!0u32, |c, b| (0..8).fold(c ^ u32::from(*b), |c, _| if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 }))
            };
            let (mut out, mut list) = (Vec::new(), Vec::new());
            for (name, bytes) in files {
                let at = out.len() as u32;
                let mut common = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0];
                common.extend(crc(bytes).to_le_bytes());
                common.extend((bytes.len() as u32).to_le_bytes());
                common.extend((bytes.len() as u32).to_le_bytes());
                common.extend((name.len() as u16).to_le_bytes());
                common.extend([0, 0]);
                out.extend(b"PK\x03\x04");
                out.extend(&common);
                out.extend(name.as_bytes());
                out.extend(*bytes);
                list.extend(b"PK\x01\x02\x14\x00");
                list.extend(&common);
                list.extend([0; 10]);
                list.extend(at.to_le_bytes());
                list.extend(name.as_bytes());
            }
            let (count, start) = ((files.len() as u16).to_le_bytes(), out.len() as u32);
            out.extend(&list);
            out.extend(b"PK\x05\x06\0\0\0\0");
            out.extend(count);
            out.extend(count);
            out.extend((list.len() as u32).to_le_bytes());
            out.extend(start.to_le_bytes());
            out.extend([0, 0]);
            std::fs::File::create(path).unwrap().write_all(&out).unwrap();
            craft::update::http::sha256_file(path).unwrap()
        }

        #[test]
        fn an_update_replaces_the_program_and_keeps_settings() {
            let (dir, exe) = copy_with("old");
            let sha = zip(&work_folder(dir.path()).join("update.zip"), &[("Hold Still.exe", b"new"), ("README.md", b"guide")]);
            replace(&exe, &sha).unwrap();
            assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
            assert!(dir.path().join("README.md").is_file());
            assert_eq!(std::fs::read_to_string(dir.path().join(brand::PORTABLE_FOLDER).join("prefs.toml")).unwrap(), "mine");
        }

        #[test]
        fn a_changed_or_wrong_file_leaves_the_program_alone() {
            let (dir, exe) = copy_with("old");
            let file = work_folder(dir.path()).join("update.zip");
            let sha = zip(&file, &[("Hold Still.exe", b"new")]);
            zip(&file, &[("Hold Still.exe", b"other")]);
            assert!(replace(&exe, &sha).is_err());
            // A zip of something else.
            let sha = zip(&file, &[("notes.txt", b"hello")]);
            assert!(replace(&exe, &sha).is_err());
            assert_eq!(std::fs::read_to_string(&exe).unwrap(), "old");
            assert!(!dir.path().join("notes.txt").exists());
        }

        #[test]
        fn only_the_updates_own_copy_finishes_an_update() {
            let (_dir, exe) = copy_with("old");
            assert!(finish(&["photo.png".into()]).is_none() && finish(&[]).is_none());
            assert!(finish(&[FINISH_FLAG.into()]).unwrap().is_err());
            assert!(finish(&[FINISH_FLAG.into(), "0".into(), exe.clone().into(), "00".into(), "restart".into()]).unwrap().is_err());
            assert_eq!(std::fs::read_to_string(&exe).unwrap(), "old");
        }
    }
}

#[cfg(windows)]
pub(crate) use portable::take_failure;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_is_an_owner_and_a_name() {
        assert_eq!(repository(" https://github.com/me/my-app/\n").as_deref(), Some("me/my-app"));
        assert_eq!(repository("me/my-app").as_deref(), Some("me/my-app"));
        for bad in ["", "me", "me/", "me/app/releases", "../app", "me/a b", "https://example.com/me/app"] {
            assert_eq!(repository(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_a_newer_published_release_is_offered() {
        let list = |tag: &str, draft: bool| {
            format!(r#"[{{"tag_name":"{tag}","draft":{draft},"prerelease":false,"html_url":"https://github.com/me/app/releases/tag/{tag}","assets":[]}}]"#)
        };
        let offered = |list: &str| newer(list, "me/app", "1.2.0").unwrap().map(|r| r.tag);
        assert_eq!(offered(&list("v1.3.0", false)).as_deref(), Some("v1.3.0"));
        assert_eq!(offered(&list("v1.2.0", false)), None);
        assert_eq!(offered(&list("v1.1.9", false)), None);
        assert_eq!(offered(&list("v1.3.0", true)), None);
        assert_eq!(offered("[]"), None);
    }
}
