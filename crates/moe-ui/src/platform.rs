//! What the UI needs from the machine it runs on and cannot do itself on every target (ADR 0050).
//!
//! Three things differ between the native shell and the browser: file pickers (the web platform
//! returns an error), the synchronous clipboard read (always `None` on the web; only the async read
//! works, in a secure context) and opening a path or an app. The UI never calls GPUI or the OS for
//! these: it asks the [`Platform`] installed with [`install`]. The native shell implements it in
//! `crates/moe/src/native_platform.rs`; the wasm entry will implement it with the File System Access
//! API and `navigator.clipboard`. [`Unsupported`] is the default, so a UI test needs no setup.
//!
//! Clipboard writes are not here: they work on every target through `cx.write_to_clipboard`.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{App, ClipboardItem, Global, Task};

/// What a path picker may choose.
#[derive(Clone, Debug, Default)]
pub struct PickPaths {
    pub files: bool,
    pub directories: bool,
    pub multiple: bool,
    /// The button label.
    pub prompt: Option<String>,
}

/// The machine-dependent half of the UI. Pickers resolve to `None` when the user cancels or the
/// target cannot show one.
pub trait Platform {
    /// Asks for existing files or folders.
    fn pick_paths(&self, cx: &mut App, opts: PickPaths) -> Task<Option<Vec<PathBuf>>>;
    /// Asks where to save a file, starting in `dir` with `name` suggested.
    fn pick_new_path(&self, cx: &mut App, dir: &Path, name: Option<&str>) -> Task<Option<PathBuf>>;
    /// The clipboard right now, or `None` when it cannot be read synchronously (the web).
    fn read_clipboard(&self, cx: &App) -> Option<ClipboardItem>;
    /// Opens a file, folder or URL with the system default.
    fn open_path(&self, target: &OsStr) -> io::Result<()>;
    /// Opens `dir` in a named app (an editor or the terminal), or the default when `app` is `None`.
    fn open_in_app(&self, dir: &Path, app: Option<&str>) -> io::Result<()>;
    /// Editors installed on this machine, for the "open in" menu. Empty when there are none.
    fn installed_editors(&self) -> Vec<&'static str>;
    /// Where a save dialog starts for a download (the user's Downloads folder when there is one, else a temp folder).
    fn downloads_dir(&self) -> PathBuf {
        std::env::temp_dir()
    }
}

/// The platform with nothing: pickers cancel, the clipboard is empty, opening fails.
pub struct Unsupported;

impl Platform for Unsupported {
    fn pick_paths(&self, cx: &mut App, _: PickPaths) -> Task<Option<Vec<PathBuf>>> {
        cx.spawn(async move |_| None)
    }
    fn pick_new_path(&self, cx: &mut App, _: &Path, _: Option<&str>) -> Task<Option<PathBuf>> {
        cx.spawn(async move |_| None)
    }
    fn read_clipboard(&self, _: &App) -> Option<ClipboardItem> {
        None
    }
    fn open_path(&self, _: &OsStr) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "opening paths is not supported here"))
    }
    fn open_in_app(&self, _: &Path, _: Option<&str>) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "opening apps is not supported here"))
    }
    fn installed_editors(&self) -> Vec<&'static str> {
        Vec::new()
    }
}

struct Installed(Rc<dyn Platform>);

impl Global for Installed {}

/// Installs the platform for this app. Call once at startup.
pub fn install(cx: &mut App, platform: impl Platform + 'static) {
    cx.set_global(Installed(Rc::new(platform)));
}

/// The installed platform ([`Unsupported`] when none was). A cheap clone: take it before
/// calling a method that needs `cx` mutably.
pub fn platform(cx: &App) -> Rc<dyn Platform> {
    cx.try_global::<Installed>().map_or_else(|| Rc::new(Unsupported) as Rc<dyn Platform>, |p| p.0.clone())
}
