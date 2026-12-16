//! Files the agent presents (card #699, ADR 0098), the shell's half: what the chat's file cards ask for. Every path comes from the transcript, which
//! the agent wrote, so each one goes through `moe_core::present::check` against the session's folder again before it is read, opened or copied
//! (the file may have become a symlink since it was presented). Opening hands the system opener the path as one argument; no shell string is
//! ever built from a name.

use std::path::{Path, PathBuf};

use gpui::Context;
use moe_core::notice::{Color, Notification, Progress};
use moe_core::{present, Img};
use moe_ui::present::Presented;

use super::Moe;

/// The most picture entries kept in [`moe_ui::ui::Ui::presented`] before it starts over (a picture can be 50 MB).
const KEEP: usize = 48;

/// What the chat should know about each path of session folder `root`: a picture is read, a file that is gone (or that no longer passes the
/// rule) is `Missing`. Blocking: runs off the UI thread.
pub fn probe(root: &Path, paths: &[String]) -> Vec<(String, Presented)> {
    paths
        .iter()
        .map(|path| {
            let found = match present::check(root, path) {
                Err(e) => {
                    tracing::info!(path, error = %e, "presented file is not available");
                    Presented::Missing
                }
                Ok((real, _)) => {
                    let name = real.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    match present::image_mime(&name) {
                        Some(mime) => std::fs::read(&real).map_or(Presented::Missing, |bytes| Presented::Image(Img::new(mime, bytes))),
                        None => Presented::File,
                    }
                }
            };
            (path.clone(), found)
        })
        .collect()
}

/// A name that does not exist yet in `dir`: `name`, else `name (1).ext`, `name (2).ext`...
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    (1..10_000).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap_or(first)
}

/// Copies the checked file at `path` to `dest`. Returns the bytes copied.
pub fn copy_checked(root: &Path, path: &str, dest: &Path) -> Result<u64, String> {
    let (real, _) = present::check(root, path).map_err(|e| e.to_string())?;
    std::fs::copy(real, dest).map_err(|e| e.kind().to_string())
}

impl Moe {
    fn present_root(&self, sid: u64) -> Option<PathBuf> {
        moe_ui::shell::ShellReads::sessions(self).get(sid).map(|s| s.cwd().to_path_buf())
    }

    fn present_note(&mut self, id: &str, title: String, color: Color, cx: &mut Context<Self>) {
        self.notify(id, Notification { title, body: None, color, progress: Progress::None, sticky: false, buttons: vec![] });
        cx.notify();
    }

    /// `ShellActions::present_probe`: marks the paths as loading at once (so each is asked once), reads them in the background, and stores what it found.
    pub(crate) fn present_probe_local(&mut self, sid: u64, paths: Vec<String>, cx: &mut Context<Self>) {
        if self.ui.presented.len() > KEEP {
            self.ui.presented.clear();
        }
        let Some(root) = self.present_root(sid) else { return };
        for p in &paths {
            self.ui.presented.insert(p.clone(), Presented::Loading);
        }
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async move { probe(&root, &paths) }).await;
            this.update(cx, |this, cx| {
                for (path, what) in found {
                    this.ui.presented.insert(path, what);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// `ShellActions::present_open`.
    pub(crate) fn present_open_local(&mut self, sid: u64, path: String, cx: &mut Context<Self>) {
        let Some(root) = self.present_root(sid) else { return };
        let name = Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let opened = present::check(&root, &path).map_err(|e| e.to_string()).and_then(|(real, _)| moe_ui::platform::platform(cx).open_path(real.as_os_str()).map_err(|e| e.to_string()));
        if let Err(why) = opened {
            tracing::warn!(path, %why, "could not open a presented file");
            let t = self.i18n.ta("present-open-failed", &[("name", name.into()), ("why", why.into())]);
            self.present_note("present-open", t, Color::Red, cx);
        }
    }

    /// `ShellActions::present_download`: one path asks where to save (starting in Downloads), several go into Downloads under free names.
    pub(crate) fn present_download_local(&mut self, sid: u64, paths: Vec<String>, cx: &mut Context<Self>) {
        let Some(root) = self.present_root(sid) else { return };
        let platform = moe_ui::platform::platform(cx);
        let downloads = platform.downloads_dir();
        let one = (paths.len() == 1).then(|| paths[0].clone());
        let ask = one.as_ref().map(|p| {
            let name = Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            platform.pick_new_path(cx, &downloads, Some(&name))
        });
        cx.spawn(async move |this, cx| {
            let dest_one = match ask {
                Some(task) => match task.await {
                    Some(d) => Some(d),
                    None => return,
                },
                None => None,
            };
            let done = cx
                .background_executor()
                .spawn(async move {
                    let mut saved: Vec<PathBuf> = vec![];
                    let mut failed: Vec<(String, String)> = vec![];
                    for path in &paths {
                        let name = Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let dest = dest_one.clone().unwrap_or_else(|| free_name(&downloads, &name));
                        match copy_checked(&root, path, &dest) {
                            Ok(_) => saved.push(dest),
                            Err(why) => failed.push((name, why)),
                        }
                    }
                    (saved, failed)
                })
                .await;
            this.update(cx, |this, cx| {
                let (saved, failed) = done;
                if let Some((name, why)) = failed.into_iter().next() {
                    let t = this.i18n.ta("present-save-failed", &[("name", name.into()), ("why", why.into())]);
                    this.present_note("present-save", t, Color::Red, cx);
                } else if let Some(first) = saved.first() {
                    let place = if saved.len() == 1 { first.display().to_string() } else { first.parent().map(|d| d.display().to_string()).unwrap_or_default() };
                    let t = this.i18n.ta("present-saved", &[("where", place.into())]);
                    this.present_note("present-save", t, Color::Green, cx);
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moe-present-shell-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The probe reads a picture, calls a plain file a file, and marks a deleted file and an escaping symlink as missing.
    #[test]
    fn the_probe_reads_pictures_and_marks_what_is_gone_or_no_longer_allowed() {
        let (root, other) = (dir("probe"), dir("probe-other"));
        std::fs::write(root.join("a.png"), b"px").unwrap();
        std::fs::write(root.join("m.3mf"), b"3").unwrap();
        std::fs::write(other.join("s.png"), b"s").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(other.join("s.png"), root.join("leak.png")).unwrap();
        let paths: Vec<String> = ["a.png", "m.3mf", "gone.png", "leak.png"].iter().map(|n| root.join(n).display().to_string()).collect();
        let got = probe(&root, &paths);
        assert!(matches!(&got[0].1, Presented::Image(im) if im.mime == "image/png" && &*im.bytes == b"px"));
        assert!(matches!(got[1].1, Presented::File));
        assert!(matches!(got[2].1, Presented::Missing));
        #[cfg(unix)]
        assert!(matches!(got[3].1, Presented::Missing), "a file swapped for a symlink out of the folder is not read");
    }

    #[test]
    fn a_copy_re_checks_the_path_and_never_overwrites_a_name() {
        let (root, other, out) = (dir("copy"), dir("copy-other"), dir("copy-out"));
        std::fs::write(root.join("m.3mf"), b"model").unwrap();
        std::fs::write(other.join("s.txt"), b"secret").unwrap();
        assert_eq!(copy_checked(&root, &root.join("m.3mf").display().to_string(), &out.join("m.3mf")).unwrap(), 5);
        assert!(copy_checked(&root, &other.join("s.txt").display().to_string(), &out.join("s.txt")).unwrap_err().contains("outside the session's folder"));
        assert!(!out.join("s.txt").exists());
        assert_eq!(free_name(&out, "m.3mf"), out.join("m (1).3mf"));
        std::fs::write(out.join("m (1).3mf"), b"x").unwrap();
        assert_eq!(free_name(&out, "m.3mf"), out.join("m (2).3mf"));
        assert_eq!(free_name(&out, "new.txt"), out.join("new.txt"));
        assert_eq!(free_name(&out, ".env"), out.join(".env"));
    }

    /// A name with shell characters is one argument to the opener and one file name: nothing in this module builds a command line from it.
    #[test]
    fn a_hostile_file_name_is_just_a_name() {
        let root = dir("hostile");
        let odd = "a; rm -rf ~ $(touch x) `id`.png";
        std::fs::write(root.join(odd), b"px").unwrap();
        let path = root.join(odd).display().to_string();
        let got = probe(&root, std::slice::from_ref(&path));
        assert!(matches!(got[0].1, Presented::Image(_)));
        assert!(!root.join("x").exists());
        let src = include_str!("present.rs");
        assert!(!src.contains(concat!("Command", "::new")) && !src.contains(concat!("sh", " -c")), "the shell side opens through the platform, never a command line");
    }
}
