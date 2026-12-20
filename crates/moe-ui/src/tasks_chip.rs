//! The tasks item of the composer's chin (card #824), on the line of the folder, the branch and "This computer": what the session's
//! `run_task` runs and Moe's gates of its card are doing, why one has not started yet ("Waiting for disk… 14,6 / 18,4 GB"), and the
//! state of the queues used in the last ten minutes. A click opens the list of every queue, with cancel and "open in terminal". With
//! nothing recent the item is not drawn. It reads the Host's view ([`moe_core::tasks::view::TasksView`]) through the shell only.

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::{Sizable as _, h_flex, v_flex};
use gpui::{AnyElement, Context, Entity, FontWeight, IntoElement, Render, SharedString, Window, div, prelude::*, relative};
use moe_core::tasks::Kind;
use moe_core::tasks::record::{State, Why, gb};
use moe_core::tasks::view::{QueueSum, TaskItem};
use moe_i18n::I18n;

use crate::scale::{RAD_MD, SP_1, SP_2, SP_3, TXT_MD, TXT_SM};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{Pal, z};
use crate::ui::Ui;

/// What the item shows, as the shell gives it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TasksChip {
    /// The session's runs and its card's gates (live first, then the recent ended ones).
    pub mine: Vec<TaskItem>,
    /// The queues used recently.
    pub queues: Vec<QueueSum>,
    /// Live tasks of other sessions and projects on this machine.
    pub others: usize,
    /// The machine's heavy queue: held, cap, waiting.
    pub heavy: (usize, usize, usize),
}

impl TasksChip {
    /// Nothing recent: the item is not drawn.
    pub fn is_empty(&self) -> bool {
        self.mine.is_empty() && self.queues.is_empty()
    }

    /// The task the item leads with: the first running one, else the first waiting, else the last that ended.
    pub fn lead(&self) -> Option<&TaskItem> {
        self.mine.iter().find(|t| t.state == State::Running).or_else(|| self.mine.iter().find(|t| t.state == State::Queued)).or_else(|| self.mine.iter().filter(|t| t.state.ended()).min_by_key(|t| t.ended_ago))
    }
}

/// A kind's name in the UI.
pub fn kind_name(i: &I18n, k: Kind) -> String {
    i.t(&format!("tasks-kind-{}", k.queue()))
}

/// `3 min`, `40 s`, `2 h`.
pub fn ago(i: &I18n, secs: i64) -> String {
    let s = secs.max(0);
    if s < 60 {
        i.ta("tasks-ago-s", &[("n", s.into())])
    } else if s < 3600 {
        i.ta("tasks-ago-min", &[("n", (s / 60).into())])
    } else {
        i.ta("tasks-ago-h", &[("n", (s / 3600).into())])
    }
}

/// Why a task has not started, in short words with the numbers.
pub fn why_line(i: &I18n, w: &Why) -> String {
    match w {
        Why::Behind { queue, place, head_card, head } => {
            let kind = Kind::parse(queue).map_or_else(|| queue.clone(), |k| kind_name(i, k));
            let behind = head_card.map(|c| format!("#{c}")).or_else(|| head.clone());
            // pt-BR says `2º`, English `2nd`: both are passed, each language uses its own.
            let (place, ord) = (place.to_string(), ordinal(*place));
            match behind {
                Some(b) => i.ta("tasks-why-behind-of", &[("queue", kind.into()), ("place", place.into()), ("ord", ord.into()), ("who", b.into())]),
                None => i.ta("tasks-why-behind", &[("queue", kind.into()), ("place", place.into()), ("ord", ord.into())]),
            }
        }
        Why::Full { queue, held, cap } => {
            let kind = if queue == "heavy" { i.t("tasks-machine") } else { Kind::parse(queue).map_or_else(|| queue.clone(), |k| kind_name(i, k)) };
            i.ta("tasks-why-full", &[("queue", kind.into()), ("held", (*held as i64).into()), ("cap", (*cap as i64).into())])
        }
        Why::Cpu { load, .. } => i.ta("tasks-why-cpu", &[("load", format!("{load:.0}").into())]),
        Why::Ram { free, min } => i.ta("tasks-why-ram", &[("free", gb(*free).into()), ("min", gb_short(*min).into())]),
        Why::Disk { free, need } => i.ta("tasks-why-disk", &[("free", gb(*free).into()), ("need", gb(*need).into())]),
        Why::SameCard { card } => i.ta("tasks-why-same-card", &[("card", (*card).into())]),
        Why::GateSlot { .. } => i.t("tasks-why-gate-slot"),
        Why::DiskSerial => i.t("tasks-why-disk-serial"),
        Why::Jobserver => i.t("tasks-why-jobserver"),
        Why::Approval => i.t("tasks-why-approval"),
    }
}

/// `1st`, `2nd`, `11th`.
fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// `2` for 2 GB, `1,5` otherwise (the RAM floor reads "2 GB").
fn gb_short(bytes: u64) -> String {
    let s = gb(bytes);
    s.strip_suffix(",0").map_or(s.clone(), str::to_string)
}

/// What a task is doing, in one line: its phase and progress, why it waits, or how it ended.
pub fn task_line(i: &I18n, t: &TaskItem) -> String {
    match t.state {
        State::Running => t.progress.as_ref().map_or_else(|| i.t("tasks-run-running"), moe_core::tasks::record::Progress::line),
        State::Queued => t.why.as_ref().map_or_else(|| i.t("tasks-queued"), |w| why_line(i, w)),
        State::Done => format!("✓ {}", moe_core::tasks::record::duration(t.secs)),
        State::Failed => format!("✗ {}", moe_core::tasks::record::duration(t.secs)),
        State::Cancelled => i.t("tasks-cancelled"),
    }
}

/// One queue summed up: `Build 2/3`, `Test 1 na fila`, `Lint livre`, `Deploy ✓ 3 min`.
pub fn queue_line(i: &I18n, q: &QueueSum) -> String {
    let kind = kind_name(i, q.kind);
    if q.waiting > 0 {
        return i.ta("tasks-queue-waiting", &[("kind", kind.into()), ("n", (q.waiting as i64).into())]);
    }
    if q.running > 0 {
        return i.ta("tasks-queue-running", &[("kind", kind.into()), ("running", (q.running as i64).into()), ("cap", (q.cap as i64).into())]);
    }
    match q.last {
        Some((State::Done, a)) => format!("{kind} ✓ {}", ago(i, a)),
        Some((State::Failed, a)) => format!("{kind} ✗ {}", ago(i, a)),
        _ => i.ta("tasks-queue-free", &[("kind", kind.into())]),
    }
}

/// The item's text: the lead task's line, then the other queues (`Building moe-ui… 120/300 · Test 1 na fila`).
pub fn chip_text(i: &I18n, c: &TasksChip) -> String {
    let mut parts = Vec::new();
    let lead = c.lead().filter(|t| !t.state.ended());
    if let Some(t) = lead {
        parts.push(task_line(i, t));
    }
    for q in &c.queues {
        if lead.is_some_and(|t| t.kind == q.kind && q.waiting == 0) {
            continue;
        }
        parts.push(queue_line(i, q));
    }
    if parts.is_empty()
        && let Some(t) = c.lead()
    {
        parts.push(format!("{} {}", t.label, task_line(i, t)));
    }
    parts.join(" · ")
}

/// The popover: every queue with its tasks, cancel and "open in terminal"; the machine's total under it.
pub struct TasksList<V: 'static> {
    pub shell: Entity<V>,
}

impl<V: ShellActions + ShellReads> Render for TasksList<V> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        let shell = self.shell.clone();
        let reader = self.shell.read(cx);
        let chip = reader.tasks_chip().unwrap_or_default();
        let i = reader.i18n();
        let mut kinds: Vec<Kind> = chip.mine.iter().map(|t| t.kind).chain(chip.queues.iter().map(|q| q.kind)).collect();
        kinds.sort_by_key(|k| k.rank());
        kinds.dedup();
        let (cancel, open) = (i.t("tasks-cancel"), i.t("tasks-open-terminal"));
        let mut list = v_flex()
            .w(z(340.))
            .p(z(SP_3))
            .gap(z(SP_2))
            .rounded(z(RAD_MD))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .shadow(p.card_shadow())
            .text_size(z(TXT_MD))
            .debug_selector(|| "composer-tasks-list".into())
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(i.t("tasks-title")));
        for kind in kinds {
            let q = chip.queues.iter().find(|q| q.kind == kind);
            let head = q.map_or_else(|| kind_name(i, kind), |q| queue_line(i, q));
            list = list.child(div().pt(z(SP_1)).text_size(z(TXT_SM)).text_color(p.subtle).child(head));
            for t in chip.mine.iter().filter(|t| t.kind == kind) {
                let line = task_line(i, t);
                let failed = t.state == State::Failed;
                let live = !t.state.ended() && !t.moe;
                let (s1, s2, id1, id2) = (shell.clone(), shell.clone(), t.id.clone(), t.id.clone());
                let fraction = t.progress.as_ref().and_then(moe_core::tasks::record::Progress::fraction).filter(|_| t.state == State::Running);
                list = list.child(
                    v_flex()
                        .gap(z(SP_1))
                        .child(
                            h_flex()
                                .gap(z(SP_2))
                                .items_center()
                                .child(div().flex_none().text_color(p.text).child(t.label.clone()))
                                .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_SM)).text_color(if failed { p.red } else { p.muted }).child(line))
                                .when(!t.moe && t.log.is_some(), |d| {
                                    d.child(Button::new(SharedString::from(format!("task-open-{}", t.id))).ghost().xsmall().label(open.clone()).on_click(move |_, window, cx| {
                                        s1.update(cx, |this, cx| this.task_open_terminal(&id1, window, cx));
                                    }))
                                })
                                .when(live, |d| {
                                    d.child(Button::new(SharedString::from(format!("task-cancel-{}", t.id))).ghost().xsmall().label(cancel.clone()).on_click(move |_, _, cx| {
                                        s2.update(cx, |this, cx| this.task_cancel(&id2, cx));
                                    }))
                                }),
                        )
                        .children(fraction.map(|f| thin(&p, f))),
                );
            }
        }
        let (held, cap, waiting) = chip.heavy;
        let mut machine = i.ta("tasks-machine-line", &[("held", (held as i64).into()), ("cap", (cap as i64).into()), ("waiting", (waiting as i64).into())]);
        if chip.others > 0 {
            machine = format!("{machine} · {}", i.ta("tasks-others", &[("n", (chip.others as i64).into())]));
        }
        list.child(div().pt(z(SP_1)).text_size(z(TXT_SM)).text_color(p.subtle).child(machine))
    }
}

fn thin(p: &Pal, f: f32) -> gpui::Div {
    div().w_full().h(z(2.)).rounded_full().bg(p.fill).overflow_hidden().child(div().h_full().w(relative(f.clamp(0., 1.))).bg(p.muted))
}

impl Ui {
    /// The item for the chin: `None` when nothing is recent. Neutral and dense like the rest of the line; red only on a ✗.
    pub fn tasks_chip<V: ShellActions + ShellReads>(&self, shell: &V, entity: &Entity<V>, p: &Pal) -> Option<AnyElement> {
        let chip = shell.tasks_chip().filter(|c| !c.is_empty())?;
        let i = shell.i18n();
        let p = *p;
        let text = chip_text(i, &chip);
        let lead = chip.lead();
        let failed = lead.is_some_and(|t| t.state == State::Failed);
        let fraction = lead.filter(|t| t.state == State::Running).and_then(|t| t.progress.as_ref()).and_then(moe_core::tasks::record::Progress::fraction);
        let busy = lead.is_some_and(|t| !t.state.ended());
        let trigger = Button::new("composer-tasks").ghost().small().child(
            v_flex()
                .gap(z(1.))
                .child(
                    h_flex()
                        .gap(z(SP_1))
                        .items_center()
                        .text_size(z(TXT_SM))
                        .text_color(if failed { p.red } else { p.muted })
                        .when(busy, |d| d.child(crate::spinner::ispinner("composer-tasks-sp", crate::kit::IC_XS, p.subtle)))
                        .child(div().min_w_0().max_w(z(320.)).truncate().child(text)),
                )
                .children(fraction.map(|f| thin(&p, f))),
        );
        let list = entity.clone();
        Some(
            div()
                .flex_shrink(1.)
                .min_w_0()
                .debug_selector(|| "composer-tasks".into())
                .child(
                    gpui::component::popover::Popover::new("composer-tasks-popover").anchor(gpui::Anchor::BottomLeft).appearance(false).trigger(trigger).content(move |_, _, cx| {
                        let shell = list.clone();
                        let view = cx.new(|cx| {
                            cx.observe(&shell, |_, _, cx| cx.notify()).detach();
                            TasksList { shell }
                        });
                        crate::motion::leaving(gpui::div().child(view), "composer-tasks-in", crate::motion::Kind::Slide, true, cx)
                    }),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_core::tasks::record::Progress;

    fn item(id: &str, kind: Kind, state: State) -> TaskItem {
        TaskItem { id: id.into(), label: format!("{}_a", kind.queue()), kind, state, why: None, progress: None, secs: 72, ended_ago: Some(180), session: Some("k".into()), card: None, moe: false, log: Some("/tmp/x.txt".into()) }
    }

    #[test]
    fn both_languages_have_the_words() {
        for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
            let i = I18n::new(lang);
            for k in ["tasks-title", "tasks-cancel", "tasks-open-terminal", "tasks-run-running", "tasks-queued", "tasks-cancelled", "tasks-machine", "tasks-why-gate-slot", "tasks-why-disk-serial", "tasks-why-jobserver", "tasks-why-approval"] {
                assert_ne!(i.t(k), k, "{} has {k}", lang.code());
            }
            for k in Kind::ALL {
                assert_ne!(kind_name(&i, k), format!("tasks-kind-{}", k.queue()), "{} names {k:?}", lang.code());
            }
        }
    }

    #[test]
    fn the_reasons_read_with_their_numbers() {
        let pt = I18n::new(moe_i18n::Lang::PtBr);
        assert_eq!(why_line(&pt, &Why::Disk { free: 15_676_630_630, need: 19_756_849_561 }), "Waiting for disk… 14,6 / 18,4 GB");
        assert_eq!(why_line(&pt, &Why::Cpu { load: 31.0, max: 15.0 }), "Waiting for CPU… load 31");
        assert_eq!(why_line(&pt, &Why::Ram { free: 1_288_490_189, min: 2 << 30 }), "Waiting for RAM… 1,2 / 2 GB");
        assert_eq!(why_line(&pt, &Why::Behind { queue: "build".into(), place: 2, head: None, head_card: Some(749) }), "Na fila de Build: 2º (atrás do #749)");
        assert_eq!(why_line(&pt, &Why::SameCard { card: 837 }), "Esperando outra tarefa do #837");
        assert_eq!(why_line(&pt, &Why::GateSlot { running: 2, cap: 2 }), "Waiting for gate slot…");
        assert_eq!(why_line(&pt, &Why::Jobserver), "Waiting for jobserver…");
        let en = I18n::new(moe_i18n::Lang::En);
        assert_eq!(why_line(&en, &Why::Behind { queue: "build".into(), place: 2, head: None, head_card: Some(749) }), "In the Build queue: 2nd (behind #749)");
    }

    #[test]
    fn the_item_leads_with_the_running_task_then_sums_up_the_queues() {
        let pt = I18n::new(moe_i18n::Lang::PtBr);
        let mut b = item("t1", Kind::Build, State::Running);
        b.progress = Some(Progress { phase: "Building".into(), item: Some("moe-ui".into()), done: Some(120), total: Some(300) });
        let t = item("t2", Kind::Test, State::Queued);
        let d = item("t3", Kind::Deploy, State::Done);
        let chip = TasksChip {
            mine: vec![b, t, d],
            queues: vec![
                QueueSum { kind: Kind::Build, running: 2, cap: 3, waiting: 0, last: None },
                QueueSum { kind: Kind::Test, running: 0, cap: 3, waiting: 1, last: None },
                QueueSum { kind: Kind::Lint, running: 0, cap: 4, waiting: 0, last: None },
                QueueSum { kind: Kind::Deploy, running: 0, cap: 1, waiting: 0, last: Some((State::Done, 180)) },
            ],
            others: 3,
            heavy: (5, 5, 2),
        };
        assert_eq!(chip_text(&pt, &chip), "Building moe-ui… 120/300 · Test 1 na fila · Lint livre · Deploy ✓ 3 min");
        assert_eq!(chip.lead().map(|t| t.id.as_str()), Some("t1"));
        let failed = TasksChip { mine: vec![item("t4", Kind::Test, State::Failed)], queues: vec![], ..TasksChip::default() };
        assert_eq!(chip_text(&pt, &failed), "test_a ✗ 1m 12s");
        assert!(TasksChip::default().is_empty(), "nothing recent: no item");
    }
}
