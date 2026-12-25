//! Task Manager: what Moe, each session, each terminal tab and `FigCraft` cost in CPU and RAM
//! (sampled every 2 s, only while this pane is on screen), plus the apparent size of the worker
//! worktrees (measured on demand: walking a `target/` is slow).

use std::path::PathBuf;
use std::time::Duration;
use std::sync::{Arc, Mutex, PoisonError};

use gpui::component::WindowExt as _;
use gpui::{Context, Window};
#[cfg(test)]
use super::Panels;
use sysinfo::System;

use crate::app::Moe;
use moe_host::orchestra::real_disk;
use moe_host::resources::{self, Owner, Targets};
use moe_ui::taskmgr::{Builds, ResData, ResSession, ResWt};
use crate::tiles::Pane;

const SAMPLE_EVERY: Duration = Duration::from_secs(2);

/// What the shell keeps of the Task Manager: the sampler and the loop's flag. What it sampled is `data`, which the pane reads.
#[derive(Default)]
pub(crate) struct State {
    sys: Arc<Mutex<System>>,
    ticking: bool,
    pub(crate) data: ResData,
    /// Extents already read, so measuring again only reads the folders that changed (card #1095).
    builds: Arc<Mutex<real_disk::Cache>>,
}

impl Moe {
    /// Rebuilds who is who and what to look for; `None` (and the loop ends) once the pane is hidden.
    fn res_targets(&mut self) -> Option<(Arc<Mutex<System>>, Targets)> {
        let shown = self.current_id().and_then(|s| self.layout_of(s)).is_some_and(|l| l.shows(Pane::Resources));
        if !shown {
            self.panels.res.ticking = false;
            return None;
        }
        let mut t = Targets { me: std::process::id(), ..Targets::default() };
        let mut terms = vec![];
        for (sid, tabs) in &self.panels.terms.lock().of {
            let title = self.sessions().get(*sid).map_or("", |s| s.display_title());
            for tab in tabs {
                if let Some(pid) = tab.term.pid() {
                    let owner = Owner::Term(*sid, tab.id);
                    t.terms.push((owner.clone(), pid));
                    terms.push((owner, format!("{title} · {}", tab.title)));
                }
            }
        }
        t.tags = moe_plugins::exec_live().into_iter().map(|(pid, plugin)| (pid, format!("Plugin exec: {plugin}"))).collect();
        t.figcraft = moe_figcraft::control_dir().map_or_default(|d| moe_figcraft::control_pids(&d));
        let sessions: Vec<ResSession> = self
            .sessions()
            .all()
            .filter(|s| !s.archived())
            .map(|s| ResSession { sid: s.id(), key: s.key().to_string(), title: s.display_title().to_string(), project: self.project_of(s.id()).unwrap_or_else(|| s.cwd().to_path_buf()), worktree: s.worktree().filter(|w| w.is_dir()).map(std::path::Path::to_path_buf) })
            .collect();
        let mut wts: Vec<ResWt> = vec![];
        for (dir, card) in self.sessions().all().filter_map(|s| Some((s.worktree().filter(|w| w.is_dir())?.to_path_buf(), s.card_id()?))) {
            if wts.iter().any(|w| w.dir == dir) {
                continue;
            }
            if let Some(c) = self.card_brief(card) {
                wts.push(ResWt { dir, card, code: self.door_card_code(card), project: c.project, branch: c.branch, done: c.done });
            }
        }
        let r = &mut self.panels.res;
        if matches!(r.data.builds, Builds::Absent) {
            r.data.builds = Builds::Idle;
        }
        (r.data.sessions, r.data.terms, r.data.wts) = (sessions, terms, wts);
        Some((r.sys.clone(), t))
    }

    /// The 2 s loop: sample off the UI thread, apply, wait; it ends when the pane is hidden.
    pub(crate) fn local_res_start(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.panels.res.ticking, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(Some((sys, targets))) = this.update(cx, |this, _| this.res_targets()) else { break };
                let snap = cx.background_executor().spawn(async move { resources::sample(&mut sys.lock().unwrap_or_else(PoisonError::into_inner), &targets) }).await;
                if this
                    .update(cx, |this, cx| {
                        resources::bump_streaks(&mut this.panels.res.data.streaks, &snap);
                        this.panels.res.data.snap = snap;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor().timer(SAMPLE_EVERY).await;
            }
        })
        .detach();
    }

    /// Measures every listed worktree in the background; each result lands when it is done.
    pub(crate) fn local_res_measure(&mut self, cx: &mut Context<Self>) {
        let dirs: Vec<PathBuf> = self.panels.res.data.wts.iter().map(|w| w.dir.clone()).collect();
        for dir in dirs {
            if matches!(self.panels.res.data.disk.get(&dir), Some(None)) {
                continue;
            }
            self.panels.res.data.disk.insert(dir.clone(), None);
            cx.spawn(async move |this, cx| {
                let d = dir.clone();
                let bytes = cx.background_executor().spawn(async move { resources::dir_size(&d) }).await;
                tracing::debug!(dir = %dir.display(), bytes, "worktree measured");
                let _ = this.update(cx, |this, cx| {
                    this.panels.res.data.disk.insert(dir, Some(bytes));
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// Finds every build folder of the projects and measures their real disk use in the background (card #1095).
    pub(crate) fn local_res_measure_builds(&mut self, cx: &mut Context<Self>) {
        if matches!(self.panels.res.data.builds, Builds::Loading) {
            return;
        }
        self.panels.res.data.builds = Builds::Loading;
        let projects = self.code_projects();
        let cache = self.panels.res.builds.clone();
        cx.spawn(async move |this, cx| {
            let (rows, total) = cx
                .background_executor()
                .spawn(async move {
                    let start = std::time::Instant::now();
                    let folders = moe_host::orchestra::build_folders(&projects);
                    let dirs: Vec<PathBuf> = folders.iter().map(|f| f.dir.clone()).collect();
                    let (uses, total) = real_disk::measure(&dirs, &mut cache.lock().unwrap_or_else(PoisonError::into_inner));
                    tracing::info!(folders = dirs.len(), total_bytes = total, ms = start.elapsed().as_millis(), "build folders measured");
                    (folders.into_iter().zip(uses).collect::<Vec<_>>(), total)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.panels.res.data.builds = Builds::Ready { rows, total };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn local_res_kill(&mut self, owner: &str, procs: Vec<(u32, String)>, cx: &mut Context<Self>) {
        let sys = self.panels.res.sys.clone();
        let owner = owner.to_string();
        cx.background_executor()
            .spawn(async move {
                for (pid, name) in &procs {
                    tracing::info!(pid, name, owner, "killing a process tree member from the Task Manager");
                }
                let n = resources::kill_all(&mut sys.lock().unwrap_or_else(PoisonError::into_inner), &procs);
                tracing::info!(owner, killed = n, of = procs.len(), "process tree kill done");
            })
            .detach();
    }

    pub(crate) fn local_res_remove_worktree(&mut self, wt: ResWt, window: &mut Window, cx: &mut Context<Self>) {
        // The button is disabled for open cards; this keeps the rule true for any other caller.
        if !wt.done {
            tracing::warn!(card = wt.card, "refusing to remove the worktree of a card that is not done");
            return;
        }
        tracing::info!(card = wt.card, dir = %wt.dir.display(), "removing a done card's worktree from the Task Manager");
        let w = wt.clone();
        let task = cx.background_executor().spawn(async move { moe_host::orchestra::remove_worktree(&w.project, &w.dir, &w.branch, w.card) });
        cx.spawn_in(window, async move |this, cx| {
            let r = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match r {
                    Ok(()) => {
                        this.panels.res.data.disk.remove(&wt.dir);
                        window.push_notification(this.i18n.t("res-removed"), cx);
                    }
                    Err(e) => {
                        tracing::warn!(card = wt.card, error = %e, "worktree removal refused");
                        window.push_notification(gpui::component::notification::Notification::error(this.i18n.ta("res-remove-failed", &[("error", e.into())])), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// Test seam of the Task Manager: what a sample would have left in it (no sampler runs).
#[cfg(test)]
impl Panels {
    pub(crate) fn set_res_for_test(&mut self, snap: Vec<resources::Entry>, sessions: Vec<(u64, &str, &str, PathBuf)>) {
        self.res.ticking = true;
        self.res.data.snap = snap;
        self.res.data.sessions = sessions.into_iter().map(|(sid, key, title, project)| ResSession { sid, key: key.into(), title: title.into(), project, worktree: None }).collect();
    }
}
