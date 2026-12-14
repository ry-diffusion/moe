//! The native shell's [`moe_ui::platform::Platform`]: GPUI's OS dialogs and `crate::platform`.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use gpui::{App, ClipboardItem, PathPromptOptions, Task};
use moe_ui::platform::{PickPaths, Platform};

pub struct Native;

impl Platform for Native {
    fn pick_paths(&self, cx: &mut App, opts: PickPaths) -> Task<Option<Vec<PathBuf>>> {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: opts.files, directories: opts.directories, multiple: opts.multiple, prompt: opts.prompt.map(Into::into) });
        cx.spawn(async move |_| rx.await.ok().and_then(Result::ok).flatten())
    }
    fn pick_new_path(&self, cx: &mut App, dir: &Path, name: Option<&str>) -> Task<Option<PathBuf>> {
        let rx = cx.prompt_for_new_path(dir, name);
        cx.spawn(async move |_| rx.await.ok().and_then(Result::ok).flatten())
    }
    fn read_clipboard(&self, cx: &App) -> Option<ClipboardItem> {
        cx.read_from_clipboard()
    }
    fn open_path(&self, target: &OsStr) -> io::Result<()> {
        moe_host::platform::open_path(target)
    }
    fn open_in_app(&self, dir: &Path, app: Option<&str>) -> io::Result<()> {
        moe_host::platform::open_in_app(dir, app)
    }
    fn installed_editors(&self) -> Vec<&'static str> {
        moe_host::platform::installed_editors()
    }
    fn downloads_dir(&self) -> PathBuf {
        Some(moe_db::home_dir())
            .filter(|h| !h.as_os_str().is_empty())
            .map(|h| h.join("Downloads"))
            .filter(|p| p.is_dir())
            .unwrap_or_else(std::env::temp_dir)
    }
}
