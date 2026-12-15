use std::path::PathBuf;

use gpui::{Context, Window};

use crate::app::Moe;
use super::changes::git_out;

impl Moe {
    pub fn open_blast_radius(&mut self, cwd: PathBuf, files: Vec<(String, u64, u64)>, window: &mut Window, cx: &mut Context<Self>) {
        if self.panels.blast_busy {
            return;
        }
        self.panels.blast_busy = true;
        let wh = window.window_handle();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let report = cx
                .background_executor()
                .spawn(async move {
                    let mut diff = git_out(&cwd, &["diff", "HEAD"]);
                    // `git diff HEAD` skips untracked files: add them as all-added diffs.
                    for f in git_out(&cwd, &["ls-files", "--others", "--exclude-standard"]).lines() {
                        diff.push_str(&git_out(&cwd, &["diff", "--no-index", "--", "/dev/null", f]));
                    }
                    moe_core::blast_radius::analyze_blast_radius(&cwd, &files, &diff)
                })
                .await;
            let _ = wh.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.panels.blast_busy = false;
                    moe_ui::Ui::blast_dialog(&this.i18n, report, window, cx);
                    cx.notify();
                });
            });
        })
        .detach();
    }
}
