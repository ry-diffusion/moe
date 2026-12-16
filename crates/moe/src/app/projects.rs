use std::path::PathBuf;

use gpui::{Context, Window};
use moe_host::projects::{NewProjectAction, git_changes, list_worktrees, resolve_icon};

use super::*;

impl Moe {
    /// Adds a project folder (no-op when known, or a worker's worktree), remembers it, and finds
    /// its icon and worktrees right away (startup only does that for the projects it loaded).
    pub fn add_project(&mut self, p: PathBuf, cx: &mut Context<Self>) {
        let added = self.door_add_project(p.clone());
        cx.spawn(async move |this, cx| {
            if added.await != Some(true) {
                return;
            }
            this.update(cx, |this, cx| {
                this.sync_mirror_later(cx);
                this.save_settings();
                this.discover_worktrees(p, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Finds the project's icon in the background (files first, then the GitHub owner's
    /// avatar, downloaded once into ~/Library/Caches/Moe/icons).
    pub fn discover_icon(&mut self, project: PathBuf, cx: &mut Context<Self>) {
        let begin = self.door_icon_begin(&project);
        let p = project.clone();
        cx.spawn(async move |this, cx| {
            if begin.await != Some(true) {
                return;
            }
            let found = cx.background_executor().spawn(async move { resolve_icon(&p) }).await;
            this.update(cx, |this, cx| {
                this.door_icon_found(project, found);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Finds the project's git worktrees in the background.
    pub fn discover_worktrees(&mut self, project: PathBuf, cx: &mut Context<Self>) {
        self.discover_icon(project.clone(), cx);
        let p = project.clone();
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async move { list_worktrees(&p) }).await;
            this.update(cx, |this, cx| {
                this.door_worktrees_found(project, found);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens the session folder in the OS file manager, Terminal or an editor.
    pub fn open_in(&self, app: Option<&str>, cx: &gpui::App) {
        let Some(s) = self.cur() else { return };
        if let Err(e) = moe_ui::platform::platform(cx).open_in_app(&s.cwd, app) {
            tracing::warn!(?app, error = %e, "open in failed");
        }
    }

    /// Uncommitted changes of a folder, for the inspector (background).
    pub fn refresh_git(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let d = dir.clone();
            let stats = cx.background_executor().spawn(async move { git_changes(&d) }).await;
            this.update(cx, |this, cx| {
                match stats {
                    Some(st) => drop(this.git_changes.insert(dir, st)),
                    None => drop(this.git_changes.remove(&dir)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn commit_changes(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.door_current_id() else { return };
        self.send_user(id, "Commit the current changes: review the diff, group them sensibly, write clear commit messages, and commit. Do not push.".into(), vec![], cx);
    }

    /// Starts a session in a worktree folder (it becomes a project row's child).
    pub fn new_in(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.cwd = dir;
        self.navigate(moe_ui::nav::Screen::NewChat, cx);
        self.composer.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// Picks a project: new sessions start there; the chat shows the empty state for it.
    pub fn select_project(&mut self, p: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.collapsed.remove(&p);
        self.cwd = p;
        self.save_settings();
        self.new_session(window, cx);
    }

    /// Checks out `branch` in the project's main checkout (refused by git when local
    /// changes would be lost; the error shows in a notification).
    pub fn switch_branch(&mut self, project: PathBuf, branch: String, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::component::WindowExt as _;
        // git switch can take long on a big checkout (hooks, LFS): off the UI thread.
        let (p, br) = (project.clone(), branch.clone());
        let task = cx.background_executor().spawn(async move { std::process::Command::new("git").arg("-C").arg(&p).args(["switch", &br]).output() });
        cx.spawn_in(window, async move |this, cx| {
            let out = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match out {
                    Ok(o) if o.status.success() => {
                        tracing::info!(project = %project.display(), %branch, "branch switched");
                        window.push_notification(this.i18n.ta("branch-switched", &[("branch", branch.into())]), cx);
                        this.refresh_git(project.clone(), cx);
                        this.discover_worktrees(project, cx);
                    }
                    Ok(o) => {
                        let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                        tracing::warn!(project = %project.display(), %branch, %err, "branch switch refused");
                        window.push_notification(gpui::component::notification::Notification::error(err), cx);
                    }
                    Err(e) => tracing::error!(error = %e, "git not runnable"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The project's name in the sidebar: the user's, else its folder's.
    pub fn project_name(&self, project: &std::path::Path) -> String {
        self.door_project_name(project)
    }

    /// The project's icon: the user's pick, else the discovered one.
    pub fn project_icon_file(&self, project: &std::path::Path) -> Option<PathBuf> {
        self.door_project_icon_file(project)
    }

    pub fn rename_project(&mut self, project: &std::path::Path, name: &str, cx: &mut Context<Self>) {
        self.door_rename_project(project, name);
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn pick_project_icon(&mut self, project: PathBuf, cx: &mut Context<Self>) {
        let rx = moe_ui::platform::platform(cx).pick_paths(cx, moe_ui::platform::PickPaths { files: true, directories: false, multiple: false, prompt: Some(self.i18n.t("proj-icon-pick")) });
        cx.spawn(async move |this, cx| {
            if let Some(paths) = rx.await
                && let Some(f) = paths.into_iter().next()
            {
                this.update(cx, |this, cx| this.set_project_icon(&project, Some(f), cx)).ok();
            }
        })
        .detach();
    }

    pub fn set_project_icon(&mut self, project: &std::path::Path, icon: Option<PathBuf>, cx: &mut Context<Self>) {
        self.door_set_project_icon(project, icon);
        self.save_settings();
        cx.notify();
    }

    /// Takes the project out of the sidebar (its folder and sessions stay on disk).
    pub fn remove_project(&mut self, project: &std::path::Path, cx: &mut Context<Self>) {
        self.door_remove_project(project);
        self.sync_mirror_later(cx);
        self.save_settings();
        cx.notify();
    }

    pub fn toggle_project(&mut self, p: PathBuf, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&p) {
            self.collapsed.insert(p);
        }
        self.save_settings();
        cx.notify();
    }

    /// "New project": pick a folder, add it when new and open (or start) its orchestrator.
    /// Cancelling the picker does nothing.
    pub fn new_project(&mut self, cx: &mut Context<Self>) {
        let rx = moe_ui::platform::platform(cx).pick_paths(cx, moe_ui::platform::PickPaths { files: false, directories: true, multiple: false, prompt: Some(self.i18n.t("pick-folder")) });
        cx.spawn(async move |this, cx| {
            if let Some(paths) = rx.await
                && let Some(p) = paths.into_iter().next()
            {
                this.update(cx, |this, cx| this.apply_new_project(p, cx)).ok();
            }
        })
        .detach();
    }

    fn apply_new_project(&mut self, picked: PathBuf, cx: &mut Context<Self>) {
        // A known project keeps its stored form, so its orchestrator is found, not duplicated.
        let plan = self.door_plan_new_project(picked);
        cx.spawn(async move |this, cx| {
            let Some((p, action)) = plan.await else { return };
            this.update(cx, |this, cx| this.new_project_planned(p, action, cx)).ok();
        })
        .detach();
    }

    fn new_project_planned(&mut self, p: PathBuf, action: NewProjectAction, cx: &mut Context<Self>) {
        match action {
            NewProjectAction::Refuse => {}
            NewProjectAction::StartOrchestrator | NewProjectAction::AddAndStartOrchestrator => {
                if action == NewProjectAction::AddAndStartOrchestrator {
                    self.add_project(p.clone(), cx);
                }
                self.collapsed.remove(&p);
                self.cwd.clone_from(&p);
                self.save_settings();
                self.start_orchestrator(p, cx);
                cx.notify();
            }
        }
    }

    pub fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let rx = moe_ui::platform::platform(cx).pick_paths(cx, moe_ui::platform::PickPaths { files: false, directories: true, multiple: false, prompt: Some(self.i18n.t("pick-folder")) });
        cx.spawn(async move |this, cx| {
            if let Some(paths) = rx.await
                && let Some(p) = paths.into_iter().next()
            {
                this.update(cx, |this, cx| {
                    tracing::info!(cwd = %p.display(), "folder picked");
                    this.add_project(p.clone(), cx);
                    this.cwd = p;
                    this.navigate(moe_ui::nav::Screen::NewChat, cx);
                    this.save_settings();
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }
}
