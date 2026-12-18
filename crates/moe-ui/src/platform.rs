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

/// Proof that the code runs inside a user's own input event (a key press, a click, a paste). A browser lets a page read the clipboard or open a
/// file picker only then, and Moe asks for the same: the clipboard is never read from a timer, a frame or an event from the daemon (card #724).
/// Only an input handler makes one: [`Gesture::in_handler`] is called at the top of the handler of the action itself.
#[derive(Clone, Copy, Debug)]
pub struct Gesture(());

impl Gesture {
    /// Call it only from the handler of a user's input event.
    pub fn in_handler() -> Self {
        Self(())
    }
}

/// A file the user chose in the browser's picker: its bytes, never a path (the page has none, and the host's are not for a client).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedFile {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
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
    /// The clipboard, read the way the web allows it: asynchronously, and only for a [`Gesture`]. The default is the synchronous read, which is
    /// right for the native shell.
    fn read_clipboard_in(&self, cx: &mut App, _: &Gesture) -> Task<Option<ClipboardItem>> {
        let item = self.read_clipboard(cx);
        cx.spawn(async move |_| item)
    }
    /// Asks for files from the user's own device and hands their bytes over (the web's `<input type=file>`). Empty when the user cancels or the
    /// target has no such picker (the native shell picks paths with [`Self::pick_paths`] instead).
    fn pick_files(&self, cx: &mut App, _: &Gesture, _images_only: bool) -> Task<Vec<PickedFile>> {
        cx.spawn(async move |_| Vec::new())
    }
    /// Gives `bytes` to the user as a download named `name` (the web's blob and link). False when the target cannot.
    fn save_bytes(&self, cx: &mut App, _name: &str, _mime: &str, _bytes: Vec<u8>) -> Task<bool> {
        cx.spawn(async move |_| false)
    }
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
