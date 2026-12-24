//! The "@" popup of the composer, shell side: the refresh that lists the project's files in the background (`moe_host::files`). The ranking, the bots and the cache live in `moe_ui::mention`.

use std::path::Path;

use gpui::Context;
use moe_ui::mention::with_dirs;

use crate::app::Moe;

/// Every file of `dir` plus the directories above them (those end in "/"), relative paths.
/// Git repos: tracked + untracked-not-ignored; anything else: a capped walk.
pub fn list(dir: &Path) -> Vec<String> {
    with_dirs(moe_host::files::list(dir))
}

impl Moe {
    /// The folder "@" lists: the current session's, else the app's.
    pub fn mention_dir(&self) -> std::path::PathBuf {
        self.cur().map_or_else(|| self.cwd.clone(), |s| s.cwd.clone())
    }

    /// Lists the folder in the background unless the cache is under 5 s old or a listing is running.
    pub fn mention_refresh(&mut self, cx: &mut Context<Self>) {
        let dir = self.mention_dir();
        if self.ui.mention_fresh(&dir) {
            return;
        }
        self.ui.mention_begin(dir.clone());
        cx.spawn(async move |this, cx| {
            let d = dir.clone();
            let files = cx.background_executor().spawn(async move { list(&d) }).await;
            this.update(cx, |t, cx| {
                tracing::debug!(dir = %dir.display(), n = files.len(), "listed files for @");
                t.ui.mention_done(dir, files);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
