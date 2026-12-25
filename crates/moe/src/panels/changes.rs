//! What the Alterações pane needs from the machine (card #687). The pane itself is `impl Ui` in `moe_ui::changes`; git runs here, in the
//! background, and its answers wait in `Panels` for the pane to read through `ShellReads::changes_view`.

use std::time::{Duration, Instant};

use gpui::{Context, Window};
use moe_host::changes;
use moe_ui::changes::ChangesView;

use crate::app::Moe;

impl Moe {
    pub(crate) fn trigger_changes_refresh(&mut self) {
        self.panels.changes = None;
    }

    pub(crate) fn run_git_action(&mut self, cwd: std::path::PathBuf, bin: &'static str, args: Vec<String>, ok_msg: String, clear_commit: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.panels.git_action_busy {
            return;
        }
        self.panels.git_action_busy = true;
        self.ui.changes.git_action_msg = None;
        self.ui.changes.confirm_base = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let res = cx.background_executor().spawn(async move { changes::run_cmd(&cwd, bin, &args) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.panels.git_action_busy = false;
                match res {
                    Ok(out) => {
                        let msg = if out.is_empty() { ok_msg } else { out.lines().next().unwrap_or(&ok_msg).to_string() };
                        this.ui.changes.git_action_msg = Some((false, msg));
                        if clear_commit {
                            this.panels.commit_input.update(cx, |s, cx| {
                                s.set_value(String::new(), window, cx);
                            });
                        }
                        this.trigger_changes_refresh();
                    }
                    Err(e) => {
                        this.ui.changes.git_action_msg = Some((true, e));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }


    /// The pane moved to another session or folder: the git data of the old one is dropped. True when it did.
    pub(crate) fn changes_scope(&mut self, sid: u64) -> bool {
        let cwd = self.sessions().get(sid).map_or_else(|| self.cwd.clone(), |s| s.cwd().to_path_buf());
        let scope = (sid, cwd);
        if self.panels.changes_scope.as_ref() == Some(&scope) {
            return false;
        }
        self.panels.changes_scope = Some(scope);
        self.panels.changes = None;
        self.panels.git_info = None;
        true
    }

    /// git runs in the background (never in render): on the 3 s staleness check, and when the open file changes.
    pub(crate) fn changes_refresh(&mut self, sid: u64, open: Option<String>, cx: &mut Context<Self>) {
        let cwd = self.sessions().get(sid).map_or_else(|| self.cwd.clone(), |s| s.cwd().to_path_buf());
        let stale = self.panels.changes.as_ref().is_none_or(|(t, _)| t.elapsed() > Duration::from_secs(3));
        let need_diff = open.as_ref().is_some_and(|f| self.panels.change_diff.as_ref().is_none_or(|(d, _)| d != f));
        if !(stale || need_diff) || self.panels.changes_busy {
            return;
        }
        self.panels.changes_busy = true;
        let (scope, file) = ((sid, cwd.clone()), open);
        cx.spawn(async move |this, cx| {
            let (files, info, diff) = cx
                .background_executor()
                .spawn(async move {
                    let (files, info) = changes::read(&cwd);
                    let diff = file.map(|f| {
                        let text = changes::file_diff(&cwd, &f);
                        (f, text)
                    });
                    (files, info, diff)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.panels.changes_busy = false;
                // The panel moved to another session or folder meanwhile: drop the stale answer.
                if this.panels.changes_scope.as_ref() == Some(&scope) {
                    this.panels.changes = Some((Instant::now(), files));
                    this.panels.git_info = Some(info);
                    this.panels.change_diff = diff;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What the pane draws for `sid`: git's last answer, the busy flags and the project's base branch.
    pub(crate) fn changes_view(&self, sid: u64) -> ChangesView {
        let cwd = self.sessions().get(sid).map_or_else(|| self.cwd.clone(), |s| s.cwd().to_path_buf());
        let project_root = self.project_of(sid).unwrap_or_else(|| cwd.clone());
        ChangesView {
            loaded: self.panels.changes.is_some(),
            files: self.panels.changes.as_ref().map_or_default(|(_, f)| f.clone()),
            info: self.panels.git_info.clone().unwrap_or_default(),
            busy: self.panels.git_action_busy,
            blast_busy: self.panels.blast_busy,
            diff: self.panels.change_diff.clone(),
            cwd,
            base_branch: moe_host::orchestra::base_branch(&project_root),
            blast_enabled: self.blast_radius.load(std::sync::atomic::Ordering::Relaxed),
        }
    }
}
