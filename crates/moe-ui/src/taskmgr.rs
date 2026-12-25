//! The Task Manager pane (card #703): what Moe, each session, each terminal tab and `FigCraft` cost in CPU and RAM, plus the apparent size of
//! the worker worktrees. `taskmgr_panel` is `impl Ui`: the numbers come through [`ShellReads::res_data`] (the shell samples the process table
//! with `sysinfo` every 2 s while the pane is shown, ADR 0027, and measures disks on demand), what a button does through [`ShellActions`].
//! Killing a process and removing a worktree are exec surfaces: both ask first here, and the shell does the work (it checks again that a
//! worktree's card is done). A device with no sampler (wasm32) answers an empty [`ResData`]: the pane draws its totals at zero.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::{h_flex, v_flex, Disableable as _, Sizable as _, WindowExt as _};
use gpui::{div, prelude::*, AnyElement, App, Context, FontWeight, Hsla, SharedString, Window};
use moe_core::ph;
use moe_core::resources::{self, BuildFolder, BuildKind, DiskUse, Entry, Owner};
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
    /// By the row's human name, A to Z first (card #740).
    Name,
    #[default]
    Cpu,
    Mem,
    Disk,
}

impl SortBy {
    /// The direction a column starts in: names A to Z, numbers largest first.
    pub fn starts_descending(self) -> bool {
        self != Self::Name
    }
}

/// What the pane remembers between frames.
#[derive(Default)]
pub struct TaskMgrState {
    /// Rows expanded to their processes.
    pub open: HashSet<Owner>,
    pub sort: SortBy,
    /// The sort's direction is flipped from the column's own ([`SortBy::starts_descending`]): a second click on the same header.
    pub flipped: bool,
}

impl TaskMgrState {
    /// A click on a column's header: another column sorts by it in its own direction, the same column flips the direction.
    pub fn click_sort(&mut self, by: SortBy) {
        if self.sort == by {
            self.flipped = !self.flipped;
        } else {
            self.sort = by;
            self.flipped = false;
        }
    }

    /// Largest (or Z) first.
    pub fn descending(&self) -> bool {
        self.sort.starts_descending() != self.flipped
    }

    /// Orders two rows by the sort: `name` and the column's number of each. Ties go by name, so a list never jumps between samples.
    pub fn order(&self, a: (&str, f64), b: (&str, f64)) -> std::cmp::Ordering {
        let by_name = || a.0.to_lowercase().cmp(&b.0.to_lowercase());
        let o = match self.sort {
            SortBy::Name => by_name(),
            _ => a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal).then_with(by_name),
        };
        if self.descending() { o.reverse() } else { o }
    }
}

/// The width of a row's usage bar: its share of the total, at least a hairline when it uses anything (card #740).
pub fn bar_share(value: f64, total: f64) -> f32 {
    if value <= 0. || total <= 0. {
        return 0.;
    }
    ((value / total) as f32).clamp(0.04, 1.)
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
    pub code: String,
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
    pub builds: Builds,
}

/// The build folders section (card #1095).
#[derive(Default)]
pub enum Builds {
    /// This device has no disk to measure (the browser): the section is not drawn.
    #[default]
    Absent,
    /// Not measured yet.
    Idle,
    /// Looking for the folders and reading them.
    Loading,
    /// Each folder with its use, and what they hold together.
    Ready { rows: Vec<(BuildFolder, DiskUse)>, total: u64 },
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

/// A number with a thin bar under it, its share of the total (card #740).
fn bar_cell(w: f32, text: String, share: f32, color: Hsla, p: &Pal) -> gpui::Div {
    let track = p.line;
    v_flex()
        .w(z(w))
        .flex_none()
        .items_end()
        .gap(z(2.))
        .child(div().text_right().text_color(color).child(text))
        .child(div().w_full().h(z(2.)).rounded(z(1.)).bg(track).child(div().h_full().w(gpui::relative(share)).rounded(z(1.)).bg(color.opacity(0.7))))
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
        let (cpu_all, mem_all) = resources::totals(&data.snap);
        let open = self.taskmgr.open.contains(&e.owner);
        let hot = resources::is_hot(e.mem, data.streaks.get(&e.owner).copied().unwrap_or(0));
        let col = if hot { p.red } else { p.muted };
        let (owner, key) = (e.owner.clone(), SharedString::from(format!("res-{:?}", e.owner)));
        let gid = SharedString::from(format!("res-g-{:?}", e.owner));
        let has_actions = !actions.is_empty();
        let mut out = v_flex().child(
            h_flex()
                .id(key.clone())
                .group(gid.clone())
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
                .child(bar_cell(W_CPU, cpu_text(e.cpu), bar_share(f64::from(e.cpu), f64::from(cpu_all)), col, p))
                .child(bar_cell(W_MEM, moe_core::text::fmt_bytes(e.mem), bar_share(e.mem as f64, mem_all as f64), col, p))
                .child(cell(W_DISK, disk.map_or_else(String::new, moe_core::text::fmt_bytes), p.muted))
                // The row's actions show while the pointer is on it (card #740).
                .child(
                    h_flex()
                        .w(z(W_ACT))
                        .flex_none()
                        .justify_end()
                        .when(has_actions, |d| d.debug_selector({
                            let key = key.clone();
                            move || format!("{key}-actions")
                        }))
                        .invisible()
                        .group_hover(gid, gpui::Styled::visible)
                        .children(actions),
                )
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
                let sub = resources::may_end(e, n, false).then(|| {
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
                let cmd = format!("{} · pid {}", if pr.argv.is_empty() { pr.name.clone() } else { pr.argv.join(" ") }, pr.pid);
                let shown = if pr.label.is_empty() { pr.name.clone() } else { pr.label.clone() };
                out = out.child(
                    h_flex()
                        .id(SharedString::from(format!("res-proc-{}", pr.pid)))
                        .group(SharedString::from(format!("res-pg-{}", pr.pid)))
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
                                // The name only; the command and the pid are in the tooltip (card #740).
                                .child(div().flex_shrink(1.).min_w_0().truncate().child(shown)),
                        )
                        .child(cell(W_CPU, cpu_text(pr.cpu), p.subtle))
                        .child(cell(W_MEM, moe_core::text::fmt_bytes(pr.mem), p.subtle))
                        .child(div().w(z(W_DISK)).flex_none())
                        .child(h_flex().w(z(W_ACT)).flex_none().justify_end().invisible().group_hover(SharedString::from(format!("res-pg-{}", pr.pid)), gpui::Styled::visible).children(sub)),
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
        let st = &ui.taskmgr;
        let (sort, desc) = (st.sort, st.descending());
        let (cpu, mem) = resources::totals(&r.snap);
        let disk_total: u64 = r.wts.iter().filter_map(|w| disk_of(&w.dir)).sum();
        let busy = r.disk.values().any(Option::is_none);

        // Every column sorts; a second click on the same one flips its direction (card #740).
        let sort_btn = |id: &'static str, by: SortBy, w: Option<f32>, text: String, cx: &mut Context<V>| {
            let on = sort == by;
            let d = h_flex().id(id).debug_selector(move || id.to_string()).gap(z(SP_1)).cursor_pointer().text_color(if on { p.text } else { p.subtle }).hover(move |s| s.text_color(p.text));
            let d = match w {
                Some(w) => d.w(z(w)).flex_none().justify_end(),
                None => d.flex_1(),
            };
            d.child(text).when(on, |d| d.child(crate::kit::icon(if desc { ph!("caret-down") } else { ph!("caret-up") }, 10., p.text))).on_click(cx.listener(move |this, _, _, cx| {
                this.ui_mut().taskmgr.click_sort(by);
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
            .border_b_1()
            .border_color(p.line)
            .child(sort_btn("res-sort-name", SortBy::Name, None, i.t("res-name"), cx))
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
        let num = |e: &Entry, d: u64| -> f64 {
            match sort {
                SortBy::Cpu => f64::from(e.cpu),
                SortBy::Mem => e.mem as f64,
                SortBy::Disk => d as f64,
                SortBy::Name => 0.,
            }
        };
        let find = |o: &Owner| r.snap.iter().find(|e| &e.owner == o);

        // Moe itself and its background work: always first, they are not "work" one picks.
        if let Some(e) = find(&Owner::Moe) {
            body = body.child(ui.res_row(i, r, e, i.t("res-moe"), None, vec![], 0., &p, cx));
        }
        if let Some(e) = find(&Owner::Jobs) {
            body = body.child(ui.res_row(i, r, e, i.t("res-jobs"), None, vec![], 0., &p, cx));
        }

        // Sessions, by project; a project's place follows the sort too.
        let mut projects: Vec<(PathBuf, String, Vec<(&ResSession, &Entry, u64)>)> = vec![];
        for s in &r.sessions {
            let Some(e) = find(&Owner::Session(s.key.clone())) else { continue };
            let d = s.worktree.as_ref().and_then(disk_of).unwrap_or(0);
            match projects.iter_mut().find(|(pr, _, _)| *pr == s.project) {
                Some((_, _, v)) => v.push((s, e, d)),
                None => projects.push((s.project.clone(), shell.project_name(&s.project), vec![(s, e, d)])),
            }
        }
        let weight = |v: &Vec<(&ResSession, &Entry, u64)>| v.iter().map(|(_, e, d)| num(e, *d)).sum::<f64>();
        projects.sort_by(|a, b| st.order((&a.1, weight(&a.2)), (&b.1, weight(&b.2))));
        let busy_rows = !projects.is_empty();
        for (_, name, mut rows) in projects {
            rows.sort_by(|a, b| st.order((&a.0.title, num(a.1, a.2)), (&b.0.title, num(b.1, b.2))));
            body = body.child(head(name, &p));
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
        terms.sort_by(|a, b| st.order((a.0, num(a.1, 0)), (b.0, num(b.1, 0))));
        let busy_rows = busy_rows || !terms.is_empty();
        if !terms.is_empty() {
            body = body.child(head(i.t("res-terminals"), &p));
            for (t, e) in terms {
                body = body.child(ui.res_row(i, r, e, t.clone(), None, vec![], 8., &p, cx));
            }
        }
        let figcraft = find(&Owner::Figcraft);
        if let Some(e) = figcraft {
            body = body.child(head(i.t("res-figcraft"), &p)).child(ui.res_row(i, r, e, i.t("res-figcraft"), None, vec![], 8., &p, cx));
        }

        // Holders no session claims (a session deleted or lost while its agent kept running): named by their program, not by an id.
        let known: HashSet<&String> = r.sessions.iter().map(|s| &s.key).collect();
        let strays: Vec<&Entry> = r.snap.iter().filter(|e| matches!(&e.owner, Owner::Session(k) if !known.contains(k))).collect();
        let busy_rows = busy_rows || figcraft.is_some() || !strays.is_empty();
        if !strays.is_empty() {
            body = body.child(head(i.t("res-strays"), &p));
            for e in strays {
                let Owner::Session(k) = &e.owner else { continue };
                let procs = resources::subtree(e, 0);
                let program = e.procs.first().map_or_else(String::new, |(_, pr)| if pr.label.is_empty() { pr.name.clone() } else { pr.label.clone() });
                let (owner_label, label) = (format!("{:?}", e.owner), stray_name(&i.t("res-agent"), &program));
                let texts = (i.t("res-kill-title"), i.ta("res-kill-body", &[("name", label.clone().into()), ("pid", e.procs[0].1.pid.to_string().into()), ("count", procs.len().to_string().into())]), i.t("res-kill"), i.t("res-cancel"));
                let kill = icon_button(SharedString::from(format!("res-kill-stray-{k}")), ph!("x"), i.t("res-kill")).on_click(cx.listener(move |_, _, window, cx| {
                    ask_kill(cx, window, texts.clone(), owner_label.clone(), procs.clone());
                }));
                body = body.child(ui.res_row(i, r, e, label, None, vec![kill.into_any_element()], 8., &p, cx));
            }
        }

        // Nothing of the user's is running: say so in words, with where things come from (card #740).
        if !busy_rows {
            body = body.child(
                v_flex()
                    .debug_selector(|| "res-empty".into())
                    .items_center()
                    .gap(z(SP_1))
                    .px(z(SP_4))
                    .py(z(SP_5))
                    .text_center()
                    .child(div().text_size(z(TXT_MD)).font_weight(FontWeight::MEDIUM).text_color(p.text).child(i.t("res-empty")))
                    .child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("res-empty-hint"))),
            );
        }

        // Worktrees on disk: apparent size, measured on demand. Only when there are any.
        let mut wts: Vec<&ResWt> = r.wts.iter().collect();
        let wt_name = |w: &ResWt| format!("{} · {}", w.code, w.branch);
        wts.sort_by(|a, b| st.order((&wt_name(a), disk_of(&a.dir).unwrap_or(0) as f64), (&wt_name(b), disk_of(&b.dir).unwrap_or(0) as f64)));
        if !wts.is_empty() {
            let measure = icon_button("res-measure".into(), ph!("arrow-clockwise"), i.t(if busy { "res-measuring" } else { "res-measure" })).disabled(busy).on_click(cx.listener(|this, _, _, cx| this.res_measure(cx)));
            body = body.child(h_flex().items_center().child(head(i.t("res-worktrees"), &p).flex_1()).child(measure));
            body = body.child(div().px(z(SP_3)).pb(z(SP_2)).text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("res-apparent")));
        }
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
            let texts = (i.t("res-remove-title"), i.ta("res-remove-body", &[("card", w.code.clone().into())]), i.t("res-remove"), i.t("res-cancel"));
            let remove = icon_button(SharedString::from(format!("res-rm-{}", w.card)), ph!("download-simple"), i.t(if w.done { "res-remove" } else { "res-remove-open" })).disabled(!w.done).on_click(cx.listener(move |_, _, window, cx| {
                let (me, wt) = (cx.entity(), wt.clone());
                let (title, bodytxt, ok, cancel) = texts.clone();
                confirm(window, cx, title, bodytxt, ok, cancel, move |window, cx| {
                    let wt = wt.clone();
                    me.update(cx, |this, cx| this.res_remove_worktree(wt, window, cx));
                });
            }));
            let gid = SharedString::from(format!("res-wg-{}", w.card));
            body = body.child(
                h_flex()
                    .id(SharedString::from(format!("res-wt-{}", w.card)))
                    .group(gid.clone())
                    .h(z(ROW_LIST))
                    .px(z(SP_2))
                    .pl(z(SP_5))
                    .gap(z(SP_2))
                    .rounded(z(RAD_SM))
                    .hover(move |st| st.bg(p.hover))
                    .text_size(z(TXT_MD))
                    .child(div().flex_1().min_w_0().truncate().child(wt_name(w)))
                    .child(div().w(z(W_CPU + W_MEM)).flex_none())
                    .child(cell(W_DISK, size, p.muted))
                    .child(h_flex().w(z(W_ACT)).flex_none().justify_end().invisible().group_hover(gid, gpui::Styled::visible).child(reveal).child(remove)),
            );
        }
        body = body.children(Self::res_builds(shell, &r.builds, st, &p, cx));
        div().id("resources").size_full().overflow_y_scroll().child(body).into_any_element()
    }
}

impl Ui {
    /// The build folders: what each really holds and what deleting it would give back (card #1095).
    fn res_builds<V: ShellActions + ShellReads>(shell: &V, builds: &Builds, st: &TaskMgrState, p: &Pal, cx: &mut Context<V>) -> Option<AnyElement> {
        if matches!(builds, Builds::Absent) {
            return None;
        }
        let p = *p;
        let i = shell.i18n();
        let loading = matches!(builds, Builds::Loading);
        let measure = icon_button("res-measure-builds".into(), ph!("arrow-clockwise"), i.t(if loading { "res-measuring" } else { "res-measure" })).disabled(loading).on_click(cx.listener(|this, _, _, cx| this.res_measure_builds(cx)));
        let note = |key: &str| div().px(z(SP_3)).pb(z(SP_2)).text_size(z(TXT_SM)).text_color(p.subtle).child(i.t(key));
        let mut out = v_flex()
            .w_full()
            .child(h_flex().items_center().child(head(i.t("res-builds"), &p).flex_1()).child(div().debug_selector(|| "res-builds-measure".into()).child(measure)))
            .child(note("res-builds-hint"));
        match builds {
            Builds::Absent | Builds::Idle => {}
            Builds::Loading => out = out.child(note("res-measuring").debug_selector(|| "res-builds-loading".into())),
            Builds::Ready { rows, .. } if rows.is_empty() => out = out.child(note("res-builds-none")),
            Builds::Ready { rows, total } => {
                let name = |f: &BuildFolder| match f.kind {
                    BuildKind::Project => format!("{} · {}", shell.project_name(&f.project), i.t("res-build-project")),
                    BuildKind::Integrate => format!("{} · {}", shell.project_name(&f.project), i.t("res-build-integrate")),
                    BuildKind::Worktree(card) => format!("{} · {}", shell.project_name(&f.project), shell.card_code(card)),
                    BuildKind::Shared => i.t("res-build-shared"),
                };
                let mut rows: Vec<(String, &BuildFolder, DiskUse)> = rows.iter().map(|(f, u)| (name(f), f, *u)).collect();
                // By name when the table is sorted by name; else the most to free first, or last when flipped.
                rows.sort_by(|a, b| match st.sort {
                    SortBy::Name => st.order((&a.0, 0.), (&b.0, 0.)),
                    _ => {
                        let o = b.2.freed.cmp(&a.2.freed).then_with(|| a.0.cmp(&b.0));
                        if st.flipped { o.reverse() } else { o }
                    }
                });
                let line = |label: String, occupied: String, freed: String| {
                    h_flex().w_full().px(z(SP_2)).pl(z(SP_5)).gap(z(SP_2)).child(div().flex_1().min_w_0().truncate().child(label)).child(cell(W_DISK, occupied, p.muted)).child(cell(W_DISK, freed, p.text))
                };
                out = out.child(line(String::new(), i.t("res-occupied"), i.t("res-freed")).text_size(z(TXT_SM)).text_color(p.subtle).border_b_1().border_color(p.line));
                for (n, (label, f, u)) in rows.into_iter().enumerate() {
                    let dir = f.dir.display().to_string();
                    out = out.child(
                        line(label, moe_core::text::fmt_bytes(u.occupied), moe_core::text::fmt_bytes(u.freed))
                            .id(("res-build", n))
                            .debug_selector(move || format!("res-build-{n}"))
                            .h(z(ROW_LIST))
                            .items_center()
                            .rounded(z(RAD_SM))
                            .hover(move |s| s.bg(p.hover))
                            .text_size(z(TXT_MD))
                            .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(dir.clone()).build(window, cx)),
                    );
                }
                out = out.child(line(i.t("res-builds-total"), moe_core::text::fmt_bytes(*total), String::new()).h(z(ROW_MAIN)).items_center().text_size(z(TXT_MD)).font_weight(FontWeight::MEDIUM));
            }
        }
        Some(out.into_any_element())
    }
}

/// An agent no session claims, named by the program it runs ("Agent · claude"), never by the session's internal key (card #740).
pub fn stray_name(agent: &str, program: &str) -> String {
    if program.is_empty() { agent.to_string() } else { format!("{agent} · {program}") }
}

#[cfg(test)]
mod tests {
    use super::{bar_share, indent_of, stray_name, SortBy, TaskMgrState};

    /// Card #740: every column sorts, a second click flips it, names start A to Z and numbers largest first; ties go by name.
    #[test]
    fn the_columns_sort_and_a_second_click_flips_the_direction() {
        let rows = [("beta", 5.), ("Alpha", 9.), ("gamma", 5.)];
        let sorted = |st: &TaskMgrState| {
            let mut v = rows.to_vec();
            v.sort_by(|a, b| st.order(*a, *b));
            v.into_iter().map(|(n, _)| n).collect::<Vec<_>>()
        };
        let mut st = TaskMgrState::default();
        assert_eq!(st.sort, SortBy::Cpu);
        assert!(st.descending());
        assert_eq!(sorted(&st), ["Alpha", "gamma", "beta"], "largest first; a tie keeps names in order, reversed with the rest");
        st.click_sort(SortBy::Cpu);
        assert!(!st.descending());
        assert_eq!(sorted(&st), ["beta", "gamma", "Alpha"], "the same header flips");
        st.click_sort(SortBy::Name);
        assert!(!st.descending(), "another column starts in its own direction: names A to Z");
        assert_eq!(sorted(&st), ["Alpha", "beta", "gamma"], "case does not matter");
        st.click_sort(SortBy::Name);
        assert_eq!(sorted(&st), ["gamma", "beta", "Alpha"]);
        st.click_sort(SortBy::Mem);
        assert!(st.descending());
    }

    #[test]
    fn the_bars_are_a_share_of_the_total_with_a_visible_floor() {
        assert_eq!(bar_share(0., 10.), 0.);
        assert_eq!(bar_share(5., 0.), 0.);
        assert_eq!(bar_share(5., 10.), 0.5);
        assert_eq!(bar_share(0.001, 10.), 0.04, "anything in use shows");
        assert_eq!(bar_share(20., 10.), 1., "never past the track");
    }

    #[test]
    fn an_agent_without_a_session_is_named_by_its_program() {
        assert_eq!(stray_name("Agent", "claude"), "Agent · claude");
        assert_eq!(stray_name("Agent", ""), "Agent");
    }

    #[test]
    fn indent_is_capped_and_deep_rows_get_a_depth_hint() {
        assert_eq!(indent_of(0), (0., None));
        assert_eq!(indent_of(3), (36., None));
        assert_eq!(indent_of(4), (48., None));
        assert_eq!(indent_of(5), (48., Some(5)));
        assert_eq!(indent_of(40), (48., Some(40)));
    }
}
