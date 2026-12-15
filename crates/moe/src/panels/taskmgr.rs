//! Task Manager: what Moe, each session, each terminal tab and `FigCraft` cost in CPU and RAM
//! (sampled every 2 s, only while this pane is on screen), plus the apparent size of the worker
//! worktrees (measured on demand: walking a `target/` is slow).

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;
use std::sync::{Arc, Mutex, PoisonError};

use gpui::{AnyElement, App, Context, FontWeight, Hsla, IntoElement, SharedString, Window, div};
use gpui::component::button::Button;
use gpui::component::{WindowExt as _, h_flex, v_flex};
use sysinfo::System;

use crate::app::Moe;
use crate::ph;
use moe_host::resources::{self, Entry, Owner, Targets};
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, SP_4, SP_5, RAD_SM, ROW_LIST, ROW_MAIN, TXT_SM, TXT_MD, GLYPH_MD, GLYPH_LG};
use super::*;

const SAMPLE_EVERY: Duration = Duration::from_secs(2);
const W_CPU: f32 = 56.;
const W_MEM: f32 = 76.;
const W_DISK: f32 = 80.;
const W_ACT: f32 = 60.;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum SortBy {
    #[default]
    Cpu,
    Mem,
    Disk,
}

/// A session as the table names it, refreshed with every sample.
struct SessMeta {
    sid: u64,
    key: String,
    title: String,
    project: PathBuf,
    worktree: Option<PathBuf>,
}

/// A worker worktree on disk, and whether its card is done (only then may it be removed).
#[derive(Clone)]
struct Wt {
    dir: PathBuf,
    card: i64,
    project: PathBuf,
    branch: String,
    done: bool,
}

#[derive(Default)]
pub(super) struct State {
    sys: Arc<Mutex<System>>,
    ticking: bool,
    snap: Vec<Entry>,
    streaks: HashMap<Owner, u32>,
    sessions: Vec<SessMeta>,
    terms: Vec<(Owner, String)>,
    wts: Vec<Wt>,
    open: HashSet<Owner>,
    sort: SortBy,
    /// Worktree → apparent bytes; `None` while being measured.
    disk: HashMap<PathBuf, Option<u64>>,
}

/// A modal asking before something destructive.
fn confirm(window: &mut Window, cx: &mut App, title: String, body: String, ok: String, cancel: String, on_ok: impl Fn(&mut Window, &mut App) + 'static) {
    let on_ok = Rc::new(on_ok);
    crate::view::open_dialog(window, cx, title, 440., move |_, cx| {
        let p = Pal::of(cx);
        let on_ok = on_ok.clone();
        v_flex()
            .gap(z(SP_4))
            .child(div().text_size(z(TXT_MD)).text_color(p.muted).child(body.clone()))
            .child(
                h_flex()
                    .justify_end()
                    .gap(z(SP_2))
                    .child(Button::new("res-cancel").ghost().small().label(cancel.clone()).on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(Button::new("res-ok").primary().small().label(ok.clone()).on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        on_ok(window, cx);
                    })),
            )
            .into_any_element()
    });
}

fn cell(w: f32, text: String, color: Hsla) -> gpui::Div {
    div().w(z(w)).flex_none().text_right().text_color(color).child(text)
}

/// Indent steps shown before the depth hint takes over.
const INDENT_LEVELS: usize = 4;
const INDENT_STEP: f32 = SP_3;

/// A process row's indent in px (capped, so the name column never runs out of room) and, below
/// the cap, the depth to show as a "↳ n" hint instead.
fn indent_of(depth: usize) -> (f32, Option<usize>) {
    (INDENT_STEP * depth.min(INDENT_LEVELS) as f32, (depth > INDENT_LEVELS).then_some(depth))
}

fn cpu_text(c: f32) -> String {
    format!("{c:.0}%")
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
        for (sid, tabs) in &self.panels.terms {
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
        let sessions: Vec<SessMeta> = self
            .sessions()
            .all()
            .filter(|s| !s.archived())
            .map(|s| SessMeta { sid: s.id(), key: s.key().to_string(), title: s.display_title().to_string(), project: self.project_of(s.id()).unwrap_or_else(|| s.cwd().to_path_buf()), worktree: s.worktree().filter(|w| w.is_dir()).map(std::path::Path::to_path_buf) })
            .collect();
        let mut wts: Vec<Wt> = vec![];
        for (dir, card) in self.sessions().all().filter_map(|s| Some((s.worktree().filter(|w| w.is_dir())?.to_path_buf(), s.card_id()?))) {
            if wts.iter().any(|w| w.dir == dir) {
                continue;
            }
            if let Some(c) = self.card_brief(card) {
                wts.push(Wt { dir, card, project: c.project, branch: c.branch, done: c.done });
            }
        }
        let r = &mut self.panels.res;
        (r.sessions, r.terms, r.wts) = (sessions, terms, wts);
        Some((r.sys.clone(), t))
    }

    /// The 2 s loop: sample off the UI thread, apply, wait; it ends when the pane is hidden.
    fn res_start(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(Some((sys, targets))) = this.update(cx, |this, _| this.res_targets()) else { break };
                let snap = cx.background_executor().spawn(async move { resources::sample(&mut sys.lock().unwrap_or_else(PoisonError::into_inner), &targets) }).await;
                if this
                    .update(cx, |this, cx| {
                        resources::bump_streaks(&mut this.panels.res.streaks, &snap);
                        this.panels.res.snap = snap;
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
    fn res_measure(&mut self, cx: &mut Context<Self>) {
        let dirs: Vec<PathBuf> = self.panels.res.wts.iter().map(|w| w.dir.clone()).collect();
        for dir in dirs {
            if matches!(self.panels.res.disk.get(&dir), Some(None)) {
                continue;
            }
            self.panels.res.disk.insert(dir.clone(), None);
            cx.spawn(async move |this, cx| {
                let d = dir.clone();
                let bytes = cx.background_executor().spawn(async move { resources::dir_size(&d) }).await;
                tracing::debug!(dir = %dir.display(), bytes, "worktree measured");
                let _ = this.update(cx, |this, cx| {
                    this.panels.res.disk.insert(dir, Some(bytes));
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn res_kill(&mut self, owner: &str, procs: Vec<(u32, String)>, cx: &mut Context<Self>) {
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

    fn res_remove_worktree(&mut self, wt: Wt, window: &mut Window, cx: &mut Context<Self>) {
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
                        this.panels.res.disk.remove(&wt.dir);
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

    fn res_icon_button(&self, id: SharedString, icon: &'static str, tip: String) -> Button {
        Button::new(id).ghost().small().icon(gpui::component::Icon::empty().path(icon)).tooltip(tip)
    }

    /// One owner's row (click to expand its processes) and, when open, those processes.
    #[allow(clippy::too_many_arguments)]
    fn res_row(&self, e: &Entry, label: String, disk: Option<u64>, actions: Vec<AnyElement>, indent: f32, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let r = &self.panels.res;
        let open = r.open.contains(&e.owner);
        let hot = resources::is_hot(e.mem, r.streaks.get(&e.owner).copied().unwrap_or(0));
        let col = if hot { p.red } else { p.muted };
        let (owner, key) = (e.owner.clone(), SharedString::from(format!("res-{:?}", e.owner)));
        let mut out = v_flex().child(
            h_flex()
                .id(key.clone())
                .debug_selector({
                    let key = key.clone();
                    move || key.to_string()
                })
                .h(z(ROW_LIST))
                .w_full()
                .px(z(SP_2))
                .pl(z(SP_2 + indent))
                .gap(z(SP_2))
                .rounded(z(RAD_SM))
                .cursor_pointer()
                .when(hot, |d| d.bg(p.red.opacity(0.10)))
                .hover({
                    let h = p.hover;
                    move |st| st.bg(h)
                })
                .text_size(z(TXT_MD))
                .child(crate::view::icon(if open { ph!("caret-down") } else { ph!("caret-right") }, 12., p.subtle))
                .child(div().flex_1().min_w_0().truncate().child(label))
                .child(cell(W_CPU, cpu_text(e.cpu), col))
                .child(cell(W_MEM, resources::fmt_bytes(e.mem), col))
                .child(cell(W_DISK, disk.map_or_else(String::new, resources::fmt_bytes), p.muted))
                .child(h_flex().w(z(W_ACT)).flex_none().justify_end().children(actions))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let o = &mut this.panels.res.open;
                    if !o.remove(&owner) {
                        o.insert(owner.clone());
                    }
                    cx.notify();
                })),
        );
        if open {
            let label = format!("{:?}", e.owner);
            for (i, (depth, pr)) in e.procs.iter().enumerate() {
                let sub = (*depth > 0).then(|| {
                    let procs = resources::subtree(e, i);
                    let (name, owner_label) = (pr.name.clone(), label.clone());
                    let (title, body, ok, cancel) = (self.i18n.t("res-kill-title"), self.i18n.ta("res-kill-body", &[("name", pr.name.clone().into()), ("pid", pr.pid.to_string().into()), ("count", procs.len().to_string().into())]), self.i18n.t("res-kill"), self.i18n.t("res-cancel"));
                    self.res_icon_button(SharedString::from(format!("res-kill-{}", pr.pid)), ph!("x"), self.i18n.t("res-kill")).on_click(cx.listener(move |_, _, window, cx| {
                        let (procs, owner_label, name) = (procs.clone(), owner_label.clone(), name.clone());
                        tracing::info!(name, owner = owner_label, "kill requested; asking first");
                        let me = cx.entity();
                        confirm(window, cx, title.clone(), body.clone(), ok.clone(), cancel.clone(), move |_, cx| {
                            let (procs, owner_label) = (procs.clone(), owner_label.clone());
                            me.update(cx, |this, cx| this.res_kill(&owner_label, procs, cx));
                        });
                    }))
                });
                let (step, hint) = indent_of(*depth);
                let cmd = if pr.argv.is_empty() { pr.name.clone() } else { pr.argv.join(" ") };
                let shown = if pr.label.is_empty() { pr.name.clone() } else { pr.label.clone() };
                let mono = cx.theme().mono_font_family.clone();
                out = out.child(
                    h_flex()
                        .h(z(GLYPH_LG))
                        .w_full()
                        .pl(z(SP_2 + indent + GLYPH_MD + step))
                        .pr(z(SP_2))
                        .gap(z(SP_2))
                        .text_size(z(TXT_SM))
                        .text_color(p.subtle)
                        .child(
                            h_flex()
                                .id(SharedString::from(format!("res-name-{}", pr.pid)))
                                .debug_selector({
                                    let pid = pr.pid;
                                    move || format!("res-name-{pid}")
                                })
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .gap(z(SP_2))
                                .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(cmd.clone()).build(window, cx))
                                .when_some(hint, |d, n| d.child(div().flex_none().child(format!("↳ {n}"))))
                                .child(div().flex_shrink(1.).min_w_0().truncate().child(shown))
                                // The pid is the first thing to go when the row is short.
                                .child(div().flex_shrink(100.).min_w_0().overflow_hidden().whitespace_nowrap().font_family(mono).text_size(z(TXT_SM)).text_color(p.subtle.opacity(0.7)).child(pr.pid.to_string())),
                        )
                        .child(cell(W_CPU, cpu_text(pr.cpu), p.subtle))
                        .child(cell(W_MEM, resources::fmt_bytes(pr.mem), p.subtle))
                        .child(div().w(z(W_DISK)).flex_none())
                        .child(h_flex().w(z(W_ACT)).flex_none().justify_end().children(sub)),
                );
            }
        }
        out.into_any_element()
    }

    fn res_head(&self, text: String, p: &Pal) -> gpui::Div {
        div().px(z(SP_3)).pt(z(SP_4)).pb(z(SP_1)).text_size(z(TXT_SM)).font_weight(FontWeight::MEDIUM).text_color(p.subtle).child(text)
    }

    pub(super) fn resources_panel(&mut self, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        if !self.panels.res.ticking {
            self.panels.res.ticking = true;
            self.res_start(cx);
        }
        let (p, i) = (*p, &self.i18n);
        let r = &self.panels.res;
        let disk_of = |dir: &PathBuf| r.disk.get(dir).copied().flatten();
        let sort = r.sort;
        let (cpu, mem) = resources::totals(&r.snap);
        let disk_total: u64 = r.wts.iter().filter_map(|w| disk_of(&w.dir)).sum();
        let busy = r.disk.values().any(Option::is_none);

        let sort_btn = |id: &'static str, by: SortBy, w: Option<f32>, text: String, cx: &mut Context<Self>| {
            let d = h_flex().id(id).debug_selector(move || id.to_string()).flex_none().justify_end().gap(z(SP_1)).cursor_pointer().text_color(if sort == by { p.text } else { p.subtle }).child(text);
            let d = match w {
                Some(w) => d.w(z(w)),
                None => d,
            };
            d.when(sort == by, |d| d.child(crate::view::icon(ph!("caret-down"), 10., p.text))).on_click(cx.listener(move |this, _, _, cx| {
                this.panels.res.sort = by;
                cx.notify();
            }))
        };
        let header = h_flex()
            .px(z(SP_2))
            .pl(z(SP_5))
            .h(z(SP_5))
            .gap(z(SP_2))
            .text_size(z(TXT_SM))
            .text_color(p.subtle)
            .child(div().flex_1().child(i.t("res-name")))
            .child(sort_btn("res-sort-cpu", SortBy::Cpu, Some(W_CPU), i.t("res-cpu"), cx))
            .child(sort_btn("res-sort-mem", SortBy::Mem, Some(W_MEM), i.t("res-ram"), cx))
            .child(sort_btn("res-sort-disk", SortBy::Disk, Some(W_DISK), i.t("res-disk"), cx))
            .child(div().w(z(W_ACT)).flex_none());
        let totals = h_flex()
            .px(z(SP_2))
            .pl(z(SP_5))
            .h(z(ROW_MAIN))
            .gap(z(SP_2))
            .text_size(z(TXT_MD))
            .font_weight(FontWeight::MEDIUM)
            .child(div().flex_1().child(i.t("res-total")))
            .child(cell(W_CPU, cpu_text(cpu), p.text))
            .child(cell(W_MEM, resources::fmt_bytes(mem), p.text))
            .child(cell(W_DISK, if disk_total > 0 { resources::fmt_bytes(disk_total) } else { String::new() }, p.text))
            .child(div().w(z(W_ACT)).flex_none());

        let mut body = v_flex().w_full().p(z(SP_2)).child(totals).child(header);
        let by = |e: &&Entry, d: u64| -> f64 {
            match sort {
                SortBy::Cpu => f64::from(e.cpu),
                SortBy::Mem => e.mem as f64,
                SortBy::Disk => d as f64,
            }
        };
        let cmp = |a: f64, b: f64| b.partial_cmp(&a).unwrap_or(std::cmp::Ordering::Equal);
        let find = |o: &Owner| r.snap.iter().find(|e| &e.owner == o);

        // Moe itself.
        if let Some(e) = find(&Owner::Moe) {
            body = body.child(self.res_row(e, i.t("res-moe"), None, vec![], 0., &p, cx));
        }
        if let Some(e) = find(&Owner::Jobs) {
            body = body.child(self.res_row(e, i.t("res-jobs"), None, vec![], 0., &p, cx));
        }

        // Sessions, by project; a project's place follows the sort too.
        let mut projects: Vec<(PathBuf, Vec<(&SessMeta, &Entry, u64)>)> = vec![];
        for s in &r.sessions {
            let Some(e) = find(&Owner::Session(s.key.clone())) else { continue };
            let d = s.worktree.as_ref().and_then(disk_of).unwrap_or(0);
            match projects.iter_mut().find(|(pr, _)| *pr == s.project) {
                Some((_, v)) => v.push((s, e, d)),
                None => projects.push((s.project.clone(), vec![(s, e, d)])),
            }
        }
        let weight = |v: &Vec<(&SessMeta, &Entry, u64)>| v.iter().map(|(_, e, d)| by(e, *d)).sum::<f64>();
        projects.sort_by(|a, b| cmp(weight(&a.1), weight(&b.1)));
        for (project, mut rows) in projects {
            rows.sort_by(|a, b| cmp(by(&a.1, a.2), by(&b.1, b.2)));
            body = body.child(self.res_head(self.project_name(&project), &p));
            for (s, e, d) in rows {
                let sid = s.sid;
                let (title, bodytxt, ok, cancel) = (i.t("res-stop-title"), i.ta("res-stop-body", &[("title", s.title.clone().into())]), i.t("res-stop"), i.t("res-cancel"));
                let stop = self.res_icon_button(SharedString::from(format!("res-stop-{sid}")), ph!("stop"), i.t("res-stop")).on_click(cx.listener(move |_, _, window, cx| {
                    let me = cx.entity();
                    confirm(window, cx, title.clone(), bodytxt.clone(), ok.clone(), cancel.clone(), move |_, cx| me.update(cx, |this, cx| this.stop_session_agent(sid, cx)));
                }));
                body = body.child(self.res_row(e, s.title.clone(), (d > 0).then_some(d), vec![stop.into_any_element()], 8., &p, cx));
            }
        }

        // Terminal tabs.
        let mut terms: Vec<(&String, &Entry)> = r.terms.iter().filter_map(|(o, t)| Some((t, find(o)?))).collect();
        terms.sort_by(|a, b| cmp(by(&a.1, 0), by(&b.1, 0)));
        if !terms.is_empty() {
            body = body.child(self.res_head(i.t("res-terminals"), &p));
            for (t, e) in terms {
                body = body.child(self.res_row(e, t.clone(), None, vec![], 8., &p, cx));
            }
        }
        if let Some(e) = find(&Owner::Figcraft) {
            body = body.child(self.res_head(i.t("res-figcraft"), &p)).child(self.res_row(e, i.t("res-figcraft"), None, vec![], 8., &p, cx));
        }

        // Holders no session claims (a session deleted or lost while its agent kept running).
        let known: HashSet<&String> = r.sessions.iter().map(|s| &s.key).collect();
        let strays: Vec<&Entry> = r.snap.iter().filter(|e| matches!(&e.owner, Owner::Session(k) if !known.contains(k))).collect();
        if !strays.is_empty() {
            body = body.child(self.res_head(i.t("res-strays"), &p));
            for e in strays {
                let Owner::Session(k) = &e.owner else { continue };
                let procs = resources::subtree(e, 0);
                let (owner_label, label) = (format!("{:?}", e.owner), format!("{} {k}", i.t("res-agent")));
                let (title, bodytxt, ok, cancel) = (i.t("res-kill-title"), i.ta("res-kill-body", &[("name", label.clone().into()), ("pid", e.procs[0].1.pid.to_string().into()), ("count", procs.len().to_string().into())]), i.t("res-kill"), i.t("res-cancel"));
                let kill = self.res_icon_button(SharedString::from(format!("res-kill-stray-{k}")), ph!("x"), i.t("res-kill")).on_click(cx.listener(move |_, _, window, cx| {
                    let (me, procs, owner_label) = (cx.entity(), procs.clone(), owner_label.clone());
                    confirm(window, cx, title.clone(), bodytxt.clone(), ok.clone(), cancel.clone(), move |_, cx| {
                        let (procs, owner_label) = (procs.clone(), owner_label.clone());
                        me.update(cx, |this, cx| this.res_kill(&owner_label, procs, cx));
                    });
                }));
                body = body.child(self.res_row(e, label, None, vec![kill.into_any_element()], 8., &p, cx));
            }
        }

        // Worktrees on disk: apparent size, measured on demand.
        let mut wts: Vec<&Wt> = r.wts.iter().collect();
        wts.sort_by(|a, b| cmp(disk_of(&a.dir).unwrap_or(0) as f64, disk_of(&b.dir).unwrap_or(0) as f64));
        let measure = self
            .res_icon_button("res-measure".into(), ph!("arrow-clockwise"), i.t(if busy { "res-measuring" } else { "res-measure" }))
            .disabled(busy)
            .on_click(cx.listener(|this, _, _, cx| this.res_measure(cx)));
        body = body.child(h_flex().items_center().child(self.res_head(i.t("res-worktrees"), &p).flex_1()).child(measure));
        body = body.child(div().px(z(SP_3)).pb(z(SP_2)).text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("res-apparent")));
        for w in wts {
            let size = match r.disk.get(&w.dir) {
                Some(Some(b)) => resources::fmt_bytes(*b),
                Some(None) => "…".into(),
                None => String::new(),
            };
            let dir = w.dir.clone();
            let reveal = self.res_icon_button(SharedString::from(format!("res-reveal-{}", w.card)), ph!("folder-simple"), i.t("res-reveal")).on_click(cx.listener(move |_, _, _, cx| {
                if let Err(e) = moe_ui::platform::platform(cx).open_path(dir.as_os_str()) {
                    tracing::warn!(dir = %dir.display(), error = %e, "reveal worktree failed");
                }
            }));
            let wt = w.clone();
            let (title, bodytxt, ok, cancel) = (i.t("res-remove-title"), i.ta("res-remove-body", &[("card", w.card.to_string().into())]), i.t("res-remove"), i.t("res-cancel"));
            let remove = self
                .res_icon_button(SharedString::from(format!("res-rm-{}", w.card)), ph!("download-simple"), i.t(if w.done { "res-remove" } else { "res-remove-open" }))
                .disabled(!w.done)
                .on_click(cx.listener(move |_, _, window, cx| {
                    let (me, wt) = (cx.entity(), wt.clone());
                    confirm(window, cx, title.clone(), bodytxt.clone(), ok.clone(), cancel.clone(), move |window, cx| {
                        let wt = wt.clone();
                        me.update(cx, |this, cx| this.res_remove_worktree(wt, window, cx));
                    });
                }));
            body = body.child(
                h_flex()
                    .h(z(ROW_LIST))
                    .px(z(SP_2))
                    .pl(z(SP_5))
                    .gap(z(SP_2))
                    .text_size(z(TXT_MD))
                    .child(div().flex_1().min_w_0().truncate().child(format!("#{} · {}", w.card, w.branch)))
                    .child(div().w(z(W_CPU + W_MEM)).flex_none())
                    .child(cell(W_DISK, size, p.muted))
                    .child(h_flex().w(z(W_ACT)).flex_none().justify_end().child(reveal).child(remove)),
            );
        }
        div().id("resources").size_full().overflow_y_scroll().child(body).into_any_element()
    }
}

/// Test seams of the Task Manager: what a sample would have left in it (no sampler runs).
#[cfg(test)]
impl Panels {
    pub(crate) fn set_res_for_test(&mut self, snap: Vec<Entry>, sessions: Vec<(u64, &str, &str, PathBuf)>) {
        self.res.ticking = true;
        self.res.snap = snap;
        self.res.sessions = sessions.into_iter().map(|(sid, key, title, project)| SessMeta { sid, key: key.into(), title: title.into(), project, worktree: None }).collect();
    }

    pub(crate) fn res_sort_for_test(&self) -> &'static str {
        match self.res.sort {
            SortBy::Cpu => "cpu",
            SortBy::Mem => "mem",
            SortBy::Disk => "disk",
        }
    }

    pub(crate) fn res_is_open_for_test(&self, owner: &Owner) -> bool {
        self.res.open.contains(owner)
    }
}

#[cfg(test)]
mod tests {
    use super::indent_of;

    #[test]
    fn indent_is_capped_and_deep_rows_get_a_depth_hint() {
        assert_eq!(indent_of(0), (0., None));
        assert_eq!(indent_of(3), (36., None));
        assert_eq!(indent_of(4), (48., None));
        assert_eq!(indent_of(5), (48., Some(5)));
        assert_eq!(indent_of(40), (48., Some(40)));
    }
}
