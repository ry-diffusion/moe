//! The Task Manager pane (card #703): what Moe, each session, each terminal tab and `FigCraft` cost in CPU and RAM, plus the apparent size of
//! the worker worktrees. `taskmgr_panel` is `impl Ui`: the numbers come through [`ShellReads::res_data`] (the shell samples the process table
//! with `sysinfo` every 2 s while the pane is shown, ADR 0027, and measures disks on demand), what a button does through [`ShellActions`].
//! Killing a process and removing a worktree are exec surfaces: both ask first here, and the shell does the work (it checks again that a
//! worktree's card is done). A device with no sampler (wasm32) answers an empty [`ResData`]: the pane draws its totals at zero.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _};
use gpui::{div, prelude::*, AnyElement, App, Context, FontWeight, Hsla, SharedString, Window};
use moe_core::ph;
use moe_core::resources::{self, Entry, Owner};
use moe_i18n::I18n;

use crate::shell::{ShellActions, ShellReads};
use crate::theme::{z, Pal};
use crate::theme::{GLYPH_LG, GLYPH_MD, RAD_SM, ROW_LIST, ROW_MAIN, SP_1, SP_2, SP_3, SP_4, SP_5, TXT_MD, TXT_SM};
use crate::ui::Ui;

const W_CPU: f32 = 56.;
const W_MEM: f32 = 76.;
const W_DISK: f32 = 80.;
const W_ACT: f32 = 60.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortBy {
    #[default]
    Cpu,
    Mem,
    Disk,
}

/// What the pane remembers between frames.
#[derive(Default)]
pub struct TaskMgrState {
    /// Rows expanded to their processes.
    pub open: HashSet<Owner>,
    pub sort: SortBy,
}

/// A session as the table names it, refreshed with every sample.
#[derive(Clone, Debug)]
pub struct ResSession {
    pub sid: u64,
    pub key: String,
    pub title: String,
    pub project: PathBuf,
    pub worktree: Option<PathBuf>,
}

/// A worker worktree on disk, and whether its card is done (only then may it be removed).
#[derive(Clone, Debug)]
pub struct ResWt {
    pub dir: PathBuf,
    pub card: i64,
    pub project: PathBuf,
    pub branch: String,
    pub done: bool,
}

/// What the shell sampled: the pane only reads it.
#[derive(Default)]
pub struct ResData {
    pub snap: Vec<Entry>,
    pub streaks: HashMap<Owner, u32>,
    pub sessions: Vec<ResSession>,
    /// A terminal tab's owner and the name its row shows.
    pub terms: Vec<(Owner, String)>,
    pub wts: Vec<ResWt>,
    /// Worktree → apparent bytes; `None` while being measured.
    pub disk: HashMap<PathBuf, Option<u64>>,
}

/// A modal asking before something destructive.
fn confirm(window: &mut Window, cx: &mut App, title: String, body: String, ok: String, cancel: String, on_ok: impl Fn(&mut Window, &mut App) + 'static) {
    let on_ok = Rc::new(on_ok);
    crate::iobox::open_dialog(window, cx, title, 440., move |_, cx| {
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
pub fn indent_of(depth: usize) -> (f32, Option<usize>) {
    (INDENT_STEP * depth.min(INDENT_LEVELS) as f32, (depth > INDENT_LEVELS).then_some(depth))
}

fn cpu_text(c: f32) -> String {
    format!("{c:.0}%")
}

fn icon_button(id: SharedString, icon: &'static str, tip: String) -> Button {
    Button::new(id).ghost().small().icon(gpui::component::Icon::empty().path(icon)).tooltip(tip)
}

fn head(text: String, p: &Pal) -> gpui::Div {
    div().px(z(SP_3)).pt(z(SP_4)).pb(z(SP_1)).text_size(z(TXT_SM)).font_weight(FontWeight::MEDIUM).text_color(p.subtle).child(text)
}

/// The kill button's confirmation, then the shell kills `procs`.
fn ask_kill<V: ShellActions>(cx: &mut Context<V>, window: &mut Window, texts: (String, String, String, String), owner_label: String, procs: Vec<(u32, String)>) {
    let (title, body, ok, cancel) = texts;
    let me = cx.entity();
    confirm(window, cx, title, body, ok, cancel, move |_, cx| {
        let (procs, owner_label) = (procs.clone(), owner_label.clone());
        me.update(cx, |this, cx| this.res_kill(&owner_label, procs, cx));
    });
}

impl Ui {
    /// One owner's row (click to expand its processes) and, when open, those processes.
    #[allow(clippy::too_many_arguments)]
    fn res_row<V: ShellActions>(&self, i: &I18n, data: &ResData, e: &Entry, label: String, disk: Option<u64>, actions: Vec<AnyElement>, indent: f32, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let open = self.taskmgr.open.contains(&e.owner);
        let hot = resources::is_hot(e.mem, data.streaks.get(&e.owner).copied().unwrap_or(0));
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
                .child(crate::kit::icon(if open { ph!("caret-down") } else { ph!("caret-right") }, 12., p.subtle))
                .child(div().flex_1().min_w_0().truncate().child(label))
                .child(cell(W_CPU, cpu_text(e.cpu), col))
                .child(cell(W_MEM, moe_core::text::fmt_bytes(e.mem), col))
                .child(cell(W_DISK, disk.map_or_else(String::new, moe_core::text::fmt_bytes), p.muted))
                .child(h_flex().w(z(W_ACT)).flex_none().justify_end().children(actions))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let o = &mut this.ui_mut().taskmgr.open;
                    if !o.remove(&owner) {
                        o.insert(owner.clone());
                    }
                    cx.notify();
                })),
        );
        if open {
            let label = format!("{:?}", e.owner);
            for (n, (depth, pr)) in e.procs.iter().enumerate() {
                let sub = (*depth > 0).then(|| {
                    let procs = resources::subtree(e, n);
                    let owner_label = label.clone();
                    let texts = (i.t("res-kill-title"), i.ta("res-kill-body", &[("name", pr.name.clone().into()), ("pid", pr.pid.to_string().into()), ("count", procs.len().to_string().into())]), i.t("res-kill"), i.t("res-cancel"));
                    let name = pr.name.clone();
                    icon_button(SharedString::from(format!("res-kill-{}", pr.pid)), ph!("x"), i.t("res-kill")).on_click(cx.listener(move |_, _, window, cx| {
                        tracing::info!(name, owner = owner_label, "kill requested; asking first");
                        ask_kill(cx, window, texts.clone(), owner_label.clone(), procs.clone());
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
                        .child(cell(W_MEM, moe_core::text::fmt_bytes(pr.mem), p.subtle))
                        .child(div().w(z(W_DISK)).flex_none())
                        .child(h_flex().w(z(W_ACT)).flex_none().justify_end().children(sub)),
                );
            }
        }
        out.into_any_element()
    }

    pub fn taskmgr_panel<V: ShellActions + ShellReads>(shell: &mut V, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        // The shell samples while the pane is shown (it starts the loop once).
        shell.res_start(cx);
        let shell = &*shell;
        let (ui, r) = (shell.ui(), shell.res_data());
        let (p, i) = (*p, shell.i18n());
        let disk_of = |dir: &PathBuf| r.disk.get(dir).copied().flatten();
        let sort = ui.taskmgr.sort;
        let (cpu, mem) = resources::totals(&r.snap);
        let disk_total: u64 = r.wts.iter().filter_map(|w| disk_of(&w.dir)).sum();
        let busy = r.disk.values().any(Option::is_none);

        let sort_btn = |id: &'static str, by: SortBy, w: Option<f32>, text: String, cx: &mut Context<V>| {
            let d = h_flex().id(id).debug_selector(move || id.to_string()).flex_none().justify_end().gap(z(SP_1)).cursor_pointer().text_color(if sort == by { p.text } else { p.subtle }).child(text);
            let d = match w {
                Some(w) => d.w(z(w)),
                None => d,
            };
            d.when(sort == by, |d| d.child(crate::kit::icon(ph!("caret-down"), 10., p.text))).on_click(cx.listener(move |this, _, _, cx| {
                this.ui_mut().taskmgr.sort = by;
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
            .child(cell(W_MEM, moe_core::text::fmt_bytes(mem), p.text))
            .child(cell(W_DISK, if disk_total > 0 { moe_core::text::fmt_bytes(disk_total) } else { String::new() }, p.text))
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
            body = body.child(ui.res_row(i, r, e, i.t("res-moe"), None, vec![], 0., &p, cx));
        }
        if let Some(e) = find(&Owner::Jobs) {
            body = body.child(ui.res_row(i, r, e, i.t("res-jobs"), None, vec![], 0., &p, cx));
        }

        // Sessions, by project; a project's place follows the sort too.
        let mut projects: Vec<(PathBuf, Vec<(&ResSession, &Entry, u64)>)> = vec![];
        for s in &r.sessions {
            let Some(e) = find(&Owner::Session(s.key.clone())) else { continue };
            let d = s.worktree.as_ref().and_then(disk_of).unwrap_or(0);
            match projects.iter_mut().find(|(pr, _)| *pr == s.project) {
                Some((_, v)) => v.push((s, e, d)),
                None => projects.push((s.project.clone(), vec![(s, e, d)])),
            }
        }
        let weight = |v: &Vec<(&ResSession, &Entry, u64)>| v.iter().map(|(_, e, d)| by(e, *d)).sum::<f64>();
        projects.sort_by(|a, b| cmp(weight(&a.1), weight(&b.1)));
        for (project, mut rows) in projects {
            rows.sort_by(|a, b| cmp(by(&a.1, a.2), by(&b.1, b.2)));
            body = body.child(head(shell.project_name(&project), &p));
            for (s, e, d) in rows {
                let sid = s.sid;
                let texts = (i.t("res-stop-title"), i.ta("res-stop-body", &[("title", s.title.clone().into())]), i.t("res-stop"), i.t("res-cancel"));
                let stop = icon_button(SharedString::from(format!("res-stop-{sid}")), ph!("stop"), i.t("res-stop")).on_click(cx.listener(move |_, _, window, cx| {
                    let me = cx.entity();
                    let (title, bodytxt, ok, cancel) = texts.clone();
                    confirm(window, cx, title, bodytxt, ok, cancel, move |_, cx| me.update(cx, |this, cx| this.res_stop_session(sid, cx)));
                }));
                body = body.child(ui.res_row(i, r, e, s.title.clone(), (d > 0).then_some(d), vec![stop.into_any_element()], 8., &p, cx));
            }
        }

        // Terminal tabs.
        let mut terms: Vec<(&String, &Entry)> = r.terms.iter().filter_map(|(o, t)| Some((t, find(o)?))).collect();
        terms.sort_by(|a, b| cmp(by(&a.1, 0), by(&b.1, 0)));
        if !terms.is_empty() {
            body = body.child(head(i.t("res-terminals"), &p));
            for (t, e) in terms {
                body = body.child(ui.res_row(i, r, e, t.clone(), None, vec![], 8., &p, cx));
            }
        }
        if let Some(e) = find(&Owner::Figcraft) {
            body = body.child(head(i.t("res-figcraft"), &p)).child(ui.res_row(i, r, e, i.t("res-figcraft"), None, vec![], 8., &p, cx));
        }

        // Holders no session claims (a session deleted or lost while its agent kept running).
        let known: HashSet<&String> = r.sessions.iter().map(|s| &s.key).collect();
        let strays: Vec<&Entry> = r.snap.iter().filter(|e| matches!(&e.owner, Owner::Session(k) if !known.contains(k))).collect();
        if !strays.is_empty() {
            body = body.child(head(i.t("res-strays"), &p));
            for e in strays {
                let Owner::Session(k) = &e.owner else { continue };
                let procs = resources::subtree(e, 0);
                let (owner_label, label) = (format!("{:?}", e.owner), format!("{} {k}", i.t("res-agent")));
                let texts = (i.t("res-kill-title"), i.ta("res-kill-body", &[("name", label.clone().into()), ("pid", e.procs[0].1.pid.to_string().into()), ("count", procs.len().to_string().into())]), i.t("res-kill"), i.t("res-cancel"));
                let kill = icon_button(SharedString::from(format!("res-kill-stray-{k}")), ph!("x"), i.t("res-kill")).on_click(cx.listener(move |_, _, window, cx| {
                    ask_kill(cx, window, texts.clone(), owner_label.clone(), procs.clone());
                }));
                body = body.child(ui.res_row(i, r, e, label, None, vec![kill.into_any_element()], 8., &p, cx));
            }
        }

        // Worktrees on disk: apparent size, measured on demand.
        let mut wts: Vec<&ResWt> = r.wts.iter().collect();
        wts.sort_by(|a, b| cmp(disk_of(&a.dir).unwrap_or(0) as f64, disk_of(&b.dir).unwrap_or(0) as f64));
        let measure = icon_button("res-measure".into(), ph!("arrow-clockwise"), i.t(if busy { "res-measuring" } else { "res-measure" })).disabled(busy).on_click(cx.listener(|this, _, _, cx| this.res_measure(cx)));
        body = body.child(h_flex().items_center().child(head(i.t("res-worktrees"), &p).flex_1()).child(measure));
        body = body.child(div().px(z(SP_3)).pb(z(SP_2)).text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("res-apparent")));
        for w in wts {
            let size = match r.disk.get(&w.dir) {
                Some(Some(b)) => moe_core::text::fmt_bytes(*b),
                Some(None) => "…".into(),
                None => String::new(),
            };
            let dir = w.dir.clone();
            let reveal = icon_button(SharedString::from(format!("res-reveal-{}", w.card)), ph!("folder-simple"), i.t("res-reveal")).on_click(cx.listener(move |_, _, _, cx| {
                if let Err(e) = crate::platform::platform(cx).open_path(dir.as_os_str()) {
                    tracing::warn!(dir = %dir.display(), error = %e, "reveal worktree failed");
                }
            }));
            let wt = w.clone();
            let texts = (i.t("res-remove-title"), i.ta("res-remove-body", &[("card", w.card.to_string().into())]), i.t("res-remove"), i.t("res-cancel"));
            let remove = icon_button(SharedString::from(format!("res-rm-{}", w.card)), ph!("download-simple"), i.t(if w.done { "res-remove" } else { "res-remove-open" })).disabled(!w.done).on_click(cx.listener(move |_, _, window, cx| {
                let (me, wt) = (cx.entity(), wt.clone());
                let (title, bodytxt, ok, cancel) = texts.clone();
                confirm(window, cx, title, bodytxt, ok, cancel, move |window, cx| {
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
