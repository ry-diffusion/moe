//! The Tarefas pane (card #687): the session's children and its background tasks, laid out like Claude Desktop's panel. `tasks_panel` is
//! `impl Ui`: what it reads (the children, the tasks, the clock) comes through [`ShellReads`], what a click does through [`ShellActions`].
//! No clock of its own: `ShellReads::now_ms` is the shell's, so this compiles and runs on wasm32.

use std::collections::HashSet;
use std::time::Duration;

use gpui::component::{h_flex, v_flex};
use gpui::{div, prelude::*, AnyElement, Context, FontWeight, SharedString};
use moe_core::{ph, BgTask, TaskStatus};
use moe_i18n::I18n;

use crate::kit::{icon, secs_text};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{z, Pal};
use crate::theme::{RAD_SM, ROW_LIST, ROW_MAIN, SP_1, SP_2, SP_3, SP_4, SP_5, SP_6, TXT_BASE, TXT_MD, TXT_SM};
use crate::ui::Ui;

/// What the pane keeps between frames.
#[derive(Default)]
pub struct TasksState {
    /// Background tasks expanded to their summary.
    pub open: HashSet<String>,
    /// "Concluído" is folded.
    pub done_closed: bool,
    /// A 1 s redraw is pending for the live elapsed times.
    pub tick: std::cell::Cell<bool>,
}

/// A child session of the one on screen: a row that goes to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskKid {
    pub id: u64,
    pub title: String,
    /// The status word as the sidebar says it.
    pub status: &'static str,
    pub busy: bool,
}

/// Tasks depth-first under their parents, as (depth, index); a task whose parent isn't listed
/// (or is itself) is a root.
pub fn task_tree(tasks: &[BgTask]) -> Vec<(usize, usize)> {
    fn walk(tasks: &[BgTask], parent: Option<&str>, depth: usize, out: &mut Vec<(usize, usize)>) {
        for (i, t) in tasks.iter().enumerate() {
            let here = match parent {
                Some(p) => t.parent.as_deref() == Some(p) && t.id != p,
                None => t.parent.as_ref().is_none_or(|p| *p == t.id || !tasks.iter().any(|x| &x.id == p)),
            };
            if here {
                out.push((depth, i));
                walk(tasks, Some(&t.id), depth + 1, out);
            }
        }
    }
    let mut out = vec![];
    walk(tasks, None, 0, &mut out);
    out
}

/// Rows the Subagentes list shows before folding the rest under "More…".
pub const SUBS_SHOWN: usize = 5;

/// One row of the Subagentes list: another session, or an Agent tool call of this one.
#[derive(Clone, Debug, PartialEq)]
pub enum SubKey {
    Session(u64),
    Own(String),
}

pub struct SubEntry {
    pub key: SubKey,
    pub running: bool,
    pub at: std::time::SystemTime,
}

/// Running first, then most recent (stable, so equal times keep their order); when collapsed
/// and over `SUBS_SHOWN`, only the first rows plus how many are hidden.
pub fn fold_subs(mut v: Vec<SubEntry>, open: bool) -> (Vec<SubEntry>, usize) {
    v.sort_by(|a, b| b.running.cmp(&a.running).then(b.at.cmp(&a.at)));
    let hidden = if open { 0 } else { v.len().saturating_sub(SUBS_SHOWN) };
    v.truncate(v.len() - hidden);
    (v, hidden)
}

impl Ui {
    // ---- Tarefas em segundo plano -------------------------------------------------------

    pub fn tasks_panel<V: ShellActions>(&self, i: &I18n, reads: &impl ShellReads, sid: u64, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        let (kids, tasks) = reads.tasks_of(sid);
        let mut list = v_flex().gap(z(SP_1)).p(z(SP_2));
        if kids.is_empty() && tasks.is_empty() {
            list = list.child(div().p(z(SP_3)).text_size(z(TXT_MD)).text_color(p.subtle).child(i.t("tasks-none")));
        }
        for TaskKid { id, title, status, busy } in kids {
            list = list.child(
                h_flex()
                    .id(SharedString::from(format!("task-{id}")))
                    .debug_selector(move || format!("task-kid-{id}"))
                    .h(z(ROW_LIST))
                    .px(z(SP_2))
                    .gap(z(SP_2))
                    .rounded(z(RAD_SM))
                    .cursor_pointer()
                    .hover(move |st| st.bg(p.hover))
                    .text_size(z(TXT_MD))
                    .child(div().size(z(SP_2)).rounded_full().bg(if busy { p.acc } else { p.subtle }))
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .child(div().text_color(p.subtle).child(status))
                    .on_click(cx.listener(move |this, _, _, cx| this.select_session(id, cx))),
            );
        }
        // Claude Code's own background tasks, laid out like Claude Desktop's panel:
        // "Running" and a foldable "Finished", each task followed by its children.
        let now = reads.now_ms();
        let tree = task_tree(&tasks);
        let mut sections = v_flex().min_w_0().px(z(SP_3)).py(z(SP_3)).gap(z(SP_6));
        for running in [true, false] {
            let mut rows: Vec<(usize, &BgTask)> = vec![];
            let mut in_section = false;
            for &(depth, i) in &tree {
                if depth == 0 {
                    in_section = (tasks[i].status == TaskStatus::Running) == running;
                }
                if in_section {
                    rows.push((depth, &tasks[i]));
                }
            }
            if rows.is_empty() {
                continue;
            }
            let closed = !running && self.tasks.done_closed;
            let name = if running { "bg-running" } else { "bg-finished" };
            let mut head = h_flex().id(name).debug_selector(move || name.into()).h(z(SP_5)).px(z(SP_2)).gap(z(SP_1)).text_size(z(TXT_SM)).font_weight(FontWeight::MEDIUM).text_color(p.subtle).child(i.t(if running { "tasks-running" } else { "tasks-finished" }));
            if !running {
                head = head.cursor_pointer().child(icon(if closed { ph!("caret-right") } else { ph!("caret-down") }, 12., p.subtle)).on_click(cx.listener(|this, _, _, cx| {
                    let t = &mut this.ui_mut().tasks;
                    t.done_closed = !t.done_closed;
                    cx.notify();
                }));
            }
            let mut sec = v_flex().child(head);
            for (depth, t) in rows.into_iter().filter(|_| !closed) {
                sec = sec.child(self.task_row(i, depth, t, now, &p, cx));
            }
            sections = sections.child(sec);
        }
        if tasks.iter().any(|t| t.status == TaskStatus::Running) && !self.tasks.tick.get() {
            // The live times: one redraw a second while the pane shows a running task.
            self.tasks.tick.set(true);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _ = this.update(cx, |this, cx| {
                    this.ui_mut().tasks.tick.set(false);
                    cx.notify();
                });
            })
            .detach();
        }
        div().id("tasks").size_full().overflow_y_scroll().child(list).when(!tasks.is_empty(), |d| d.child(sections)).into_any_element()
    }

    /// One background task: 36 px row indented 20 px a level, title, then status and time on
    /// the right in footnote; a click unfolds its summary (Claude Desktop's `JV` and row-output).
    fn task_row<V: ShellActions>(&self, i: &I18n, depth: usize, t: &BgTask, now: u64, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        let open = self.tasks.open.contains(&t.id);
        let top = depth == 0;
        let status = match t.status {
            TaskStatus::Failed => Some((i.t("tasks-failed"), p.red)),
            TaskStatus::Stopped => Some((i.t("tasks-stopped"), p.subtle)),
            _ => None,
        };
        let pad = z(SP_2 + SP_5 * depth as f32);
        let tid = t.id.clone();
        let row = h_flex()
            .id(SharedString::from(format!("bg-{}", t.id)))
            .debug_selector({
                let id = t.id.clone();
                move || format!("bg-row-{id}")
            })
            .h(z(ROW_MAIN))
            .w_full()
            .min_w_0()
            .gap(z(SP_1))
            .pl(pad)
            .pr(z(SP_2))
            .rounded(z(RAD_SM))
            .cursor_pointer()
            .hover(move |st| st.bg(p.hover))
            .text_size(z(if top { TXT_BASE } else { TXT_SM }))
            .text_color(if top { p.text } else { p.subtle })
            .child(icon(if open { ph!("caret-down") } else { ph!("caret-right") }, 12., p.subtle))
            .child(div().flex_1().min_w_0().truncate().child(moe_core::one_line(&t.title)))
            .child(
                h_flex()
                    .flex_none()
                    .gap(z(SP_2))
                    .text_size(z(TXT_SM))
                    .text_color(p.subtle)
                    .when_some(status, |d, (s, c)| d.child(div().text_color(c).child(s)))
                    .child(secs_text(t.elapsed_ms(now) / 1000)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                let open = &mut this.ui_mut().tasks.open;
                if !open.remove(&tid) {
                    open.insert(tid.clone());
                }
                cx.notify();
            }));
        let body = open.then(|| {
            let text = if t.summary.is_empty() {
                i.t(if t.status == TaskStatus::Running { "tasks-no-output-yet" } else { "tasks-no-output" })
            } else {
                t.summary.clone()
            };
            div().pl(pad + z(SP_4)).pr(z(SP_2)).pb(z(SP_2)).text_size(z(TXT_SM)).text_color(p.subtle).child(text)
        });
        v_flex().child(row).children(body).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bg(id: &str, parent: Option<&str>) -> BgTask {
        BgTask { id: id.into(), kind: String::new(), title: id.into(), status: TaskStatus::Running, started_at: 0, ended_at: None, duration_ms: None, summary: String::new(), output_file: None, parent: parent.map(str::to_string) }
    }

    #[test]
    fn tasks_follow_their_parents() {
        let tasks = [bg("w", None), bg("x", None), bg("s1", Some("w")), bg("s2", Some("s1")), bg("orphan", Some("gone")), bg("loop", Some("loop"))];
        assert_eq!(task_tree(&tasks), [(0, 0), (1, 2), (2, 3), (0, 1), (0, 4), (0, 5)]);
    }

    #[test]
    fn subs_fold_after_five_running_first() {
        let t0 = std::time::SystemTime::UNIX_EPOCH;
        let e = |n: u64, running: bool| SubEntry { key: SubKey::Session(n), running, at: t0 + Duration::from_secs(n) };
        let all = || (1..=8).map(|n| e(n, n == 2)).collect::<Vec<_>>();
        let (rows, hidden) = fold_subs(all(), false);
        let ids: Vec<_> = rows.iter().map(|r| r.key.clone()).collect();
        assert_eq!(ids, [2, 8, 7, 6, 5].map(SubKey::Session));
        assert_eq!(hidden, 3);
        let (rows, hidden) = fold_subs(all(), true);
        assert_eq!((rows.len(), hidden), (8, 0));
        assert_eq!(fold_subs(all().into_iter().take(5).collect(), false).1, 0);
    }
}
