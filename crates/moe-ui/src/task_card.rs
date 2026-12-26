//! A run of `run_task` in the chat as a live card (card #856), instead of the row "Used moe: run task": the run's state icon, the
//! task's name, its args and its time, and under them what it is doing (the phase and a progress bar), why it waits (with the slot
//! squares), or how it ended (the log's result line, or the first error lines). The card is found by the run's id in the tool's reply
//! and reads the Host's tasks view, the same source as the composer's item ([`crate::tasks_chip`]); once the run has left the view
//! (ten minutes after its end, or after a restart) it reads the end from Moe's own note in the transcript. With neither, the generic
//! row is drawn. The notes "[moe] task … finished" are one short line each that leads to the card ([`note_row`]).

use std::rc::Rc;
use std::time::Duration;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui::{
    Animation, AnimationExt as _, App, ElementId, FontWeight, SharedString, Window, div,
    prelude::*, relative,
};
use moe_core::ph;
pub use moe_core::tasks::card::{
    Body, ERR_LINES, Run, TaskCard, card_for, from_item, from_note, note_line, run_of,
};
use moe_core::tasks::record::Note;
use moe_i18n::I18n;
pub use moe_proto::rows::{call_of, end_note};

use crate::kit::icon;
use crate::tasks_chip::{RowActions, SQ, chin_squares, state_el, thin};
use crate::theme::{LEAD_MD, LEAD_SM, Pal, RAD_MD, SP_1, SP_2, SP_3, TXT_BASE, TXT_MD, TXT_SM, z};

/// The side of the header's state icon; the body starts under the name.
const IC: f32 = 16.;

/// The bar of a run with no total: a piece that crosses the track. It travels, so the 8 steps a second of the spinners (#776) read as
/// stutter on it: up to 60 frames a second, only while it is on screen (card #1034).
fn moving_bar(id: ElementId, p: &Pal) -> gpui::Div {
    let piece = div()
        .absolute()
        .top_0()
        .h_full()
        .w(relative(0.3))
        .rounded_full()
        .bg(p.muted);
    div()
        .relative()
        .w_full()
        .h(z(2.))
        .rounded_full()
        .bg(p.fill)
        .overflow_hidden()
        .child(
            piece.with_animation(
                id,
                Animation::new(Duration::from_secs(2))
                    .repeat_synced()
                    .with_max_fps(60.),
                |el, v| el.left(relative(v * 1.3 - 0.3)),
            ),
        )
}

/// What the card's buttons do: the two of a tasks row, and the caret that opens the call's Input and Output.
#[derive(Clone)]
pub struct CardActions {
    pub row: RowActions,
    /// None: no caret.
    pub toggle: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    /// Whether the call's Input and Output are open (the caret points down).
    pub open: bool,
}

/// The card: the tool cards' box (the measures of a Moe card: one border, the same radius and paddings), a header and a body.
pub fn card(
    c: &TaskCard,
    k: u64,
    i: &I18n,
    p: &Pal,
    mono: SharedString,
    acts: &CardActions,
) -> gpui::Div {
    let (open, cancel, id1, id2) = (
        acts.row.open.clone(),
        acts.row.cancel.clone(),
        c.id.clone(),
        c.id.clone(),
    );
    let is_failed = matches!(c.body, Body::Failed { .. });
    let quiet = |d: gpui::Div| {
        d.text_size(z(TXT_MD))
            .line_height(z(LEAD_SM))
            .text_color(p.muted)
    };
    let body: Option<gpui::Div> = match &c.body {
        Body::Running {
            phase,
            count,
            fraction,
        } => Some(
            v_flex()
                .gap(z(SP_1))
                .child(
                    quiet(h_flex().gap(z(SP_2)))
                        .child(
                            div()
                                .debug_selector(|| "task-card-phase".into())
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(phase.clone()),
                        )
                        .children(count.clone().map(|n| {
                            div()
                                .flex_none()
                                .text_size(z(TXT_SM))
                                .text_color(p.subtle)
                                .child(n)
                        })),
                )
                .child(match fraction {
                    Some(f) => thin(p, *f).debug_selector(|| "task-card-bar".into()),
                    None => moving_bar(ElementId::NamedInteger("task-card-bar".into(), k), p)
                        .debug_selector(|| "task-card-bar-moving".into()),
                }),
        ),
        Body::Queued {
            why,
            queue,
            machine,
        } => {
            let (queue, machine) = (
                queue.as_ref().and_then(|s| chin_squares(s, p)),
                machine.as_ref().and_then(|s| chin_squares(s, p)),
            );
            let both = queue.is_some() && machine.is_some();
            Some(
                quiet(h_flex().gap(z(SP_2)).items_center())
                    .child(
                        div()
                            .debug_selector(|| "task-card-why".into())
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(why.clone()),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .gap(z(SP_1))
                            .items_center()
                            .text_size(z(TXT_SM))
                            .children(
                                queue.map(|q| q.debug_selector(|| "task-card-queue-slots".into())),
                            )
                            // A hairline between the queue's slots and the machine's, as in the composer's item.
                            .when(both, |d| {
                                d.child(div().flex_none().w(gpui::px(1.)).h(z(SQ + 2.)).bg(p.line))
                            })
                            .children(
                                machine
                                    .map(|m| m.debug_selector(|| "task-card-machine-slots".into())),
                            ),
                    ),
            )
        }
        Body::Done { result } => result.clone().map(|r| {
            quiet(div())
                .debug_selector(|| "task-card-result".into())
                .truncate()
                .child(r)
        }),
        Body::Failed { errors, more } => (!errors.is_empty()).then(|| {
            v_flex()
                .debug_selector(|| "task-card-errors".into())
                .min_w_0()
                .font_family(mono.clone())
                .text_size(z(TXT_SM))
                .line_height(z(LEAD_SM))
                .text_color(p.muted)
                .children(
                    errors
                        .iter()
                        .map(|l| div().min_w_0().truncate().child(l.clone())),
                )
                .when(*more > 0, |d| {
                    d.child(
                        div()
                            .text_color(p.subtle)
                            .child(i.ta("task-card-more", &[("n", (*more as i64).into())])),
                    )
                })
        }),
        Body::Cancelled => Some(
            quiet(div())
                .text_color(p.subtle)
                .child(i.t("tasks-cancelled")),
        ),
    };
    let caret = acts.toggle.clone().map(|toggle| {
        div()
            .id(ElementId::NamedInteger("task-card-caret".into(), k))
            .flex_none()
            .cursor_pointer()
            .child(icon(
                if acts.open {
                    ph!("caret-down")
                } else {
                    ph!("caret-right")
                },
                14.,
                p.subtle,
            ))
            .on_click(move |_, window, cx| toggle(window, cx))
    });
    v_flex()
        .debug_selector(|| "task-card".into())
        .w_full()
        .gap(z(SP_1))
        .px(z(SP_3))
        .py(z(SP_2))
        .rounded(z(RAD_MD))
        .border_1()
        .border_color(p.line)
        .text_size(z(TXT_BASE))
        .line_height(z(LEAD_MD))
        .child(
            h_flex()
                .gap(z(SP_2))
                .items_center()
                .child(state_el(
                    Some(c.icon),
                    ElementId::NamedInteger("task-card-sp".into(), k),
                    IC,
                    p,
                ))
                .child(
                    div()
                        .debug_selector(|| "task-card-name".into())
                        .flex_none()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if is_failed { p.red } else { p.text })
                        .child(c.name.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(mono)
                        .text_size(z(TXT_MD))
                        .text_color(p.muted)
                        .children(c.args.clone()),
                )
                .children(c.time.clone().map(|t| {
                    div()
                        .debug_selector(|| "task-card-time".into())
                        .flex_none()
                        .text_size(z(TXT_SM))
                        .text_color(p.subtle)
                        .child(t)
                }))
                .when(c.terminal, |d| {
                    d.child(
                        Button::new(ElementId::NamedInteger("task-card-open".into(), k))
                            .ghost()
                            .xsmall()
                            .icon(Icon::empty().path(ph!("terminal-window")))
                            .tooltip(i.t("tasks-open-terminal"))
                            .on_click(move |_, window, cx| open(&id1, window, cx)),
                    )
                })
                .when(c.cancel, |d| {
                    d.child(
                        Button::new(ElementId::NamedInteger("task-card-cancel".into(), k))
                            .ghost()
                            .xsmall()
                            .icon(Icon::empty().path(ph!("x")))
                            .tooltip(i.t("tasks-cancel"))
                            .on_click(move |_, _, cx| cancel(&id2, cx)),
                    )
                })
                .children(caret),
        )
        .children(body.map(|b| b.pl(z(IC + SP_2))))
}

/// A note's line in the chat: small and quiet; with `go` it is a link to the run's card.
pub fn note_row(
    i: &I18n,
    n: &Note,
    k: u64,
    p: &Pal,
    go: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
) -> gpui::Stateful<gpui::Div> {
    let (ic, text) = note_line(i, n);
    let hover = p.muted;
    h_flex()
        .id(ElementId::NamedInteger("task-note".into(), k))
        .debug_selector(|| "task-note".into())
        .gap(z(SP_2))
        .min_w_0()
        .items_center()
        .text_size(z(TXT_MD))
        .line_height(z(LEAD_SM))
        .text_color(p.subtle)
        .child(state_el(
            Some(ic),
            ElementId::NamedInteger("task-note-sp".into(), k),
            crate::kit::IC_SM,
            p,
        ))
        .child(div().min_w_0().truncate().child(text))
        .when_some(go, |d, go| {
            d.cursor_pointer()
                .hover(move |st| st.text_color(hover))
                .on_click(move |_, window, cx| go(window, cx))
        })
}

/// The cards with fictitious data, for the pictures: one of each state, and the notes' lines.
#[cfg(any(test, feature = "snapshot"))]
pub mod demo {
    use super::*;
    use gpui::{Context, IntoElement, Render};
    use moe_core::tasks::Kind;
    use moe_core::tasks::record::{Progress, State, Why};
    use moe_core::tasks::view::TaskItem;

    fn item(id: &str, label: &str, args: &str, kind: Kind, state: State) -> TaskItem {
        TaskItem {
            id: id.into(),
            label: label.into(),
            args: args.into(),
            kind,
            state,
            why: None,
            progress: None,
            secs: 72,
            ended_ago: state.ended().then_some(40),
            session: Some("proj-a".into()),
            card: None,
            host: None,
            slot: None,
            moe: false,
            log: Some("proj-a/log.txt".into()),
            result: None,
            errors: vec![],
        }
    }

    /// The runs of a session of proj-a: a test running with a total, a lint running with none, a build waiting behind a card, a test
    /// done with its count, a lint that failed and a build cancelled.
    pub fn cards(i: &I18n) -> Vec<TaskCard> {
        let chip = crate::tasks_chip::demo::chip();
        let mut running = item(
            "r1",
            "nextest",
            "-p proj-a -E 'test(composer)'",
            Kind::Test,
            State::Running,
        );
        running.progress = Some(Progress {
            phase: "Testing".into(),
            item: Some("proj-a".into()),
            done: Some(1840),
            total: Some(2232),
        });
        let mut lint = item(
            "r2",
            "clippy",
            "-p proj-a --all-targets",
            Kind::Lint,
            State::Running,
        );
        lint.progress = Some(Progress {
            phase: "Clippy".into(),
            item: None,
            done: None,
            total: None,
        });
        let mut queued = item("r3", "build", "-p proj-a", Kind::Build, State::Queued);
        queued.why = Some(Why::Behind {
            queue: "build".into(),
            place: 2,
            head: Some("ZED-7".into()),
            head_card: Some(7),
        });
        let mut done = item("r4", "nextest", "-p proj-a", Kind::Test, State::Done);
        (done.secs, done.result) = (211, Some("2212 passed, 20 skipped".into()));
        let mut failed = item("r5", "clippy", "-p proj-a", Kind::Lint, State::Failed);
        failed.errors = vec![
            "error[E0308]: mismatched types".into(),
            " --> src/loja.rs:12:5".into(),
            "error: could not find `Pessoal` in `proj_a`".into(),
            " --> src/lib.rs:3:9".into(),
            "error: unused variable".into(),
        ];
        let cancelled = item("r6", "build", "--release", Kind::Build, State::Cancelled);
        [running, lint, queued, done, failed, cancelled]
            .iter()
            .map(|t| from_item(i, t, &chip))
            .collect()
    }

    /// The notes of two of those runs.
    pub fn notes() -> Vec<Note> {
        vec![
            Note {
                id: "r4".into(),
                name: "nextest".into(),
                state: State::Done,
                time: Some("3m 31s".into()),
                result: None,
                errors: vec![],
            },
            Note {
                id: "r5".into(),
                name: "clippy".into(),
                state: State::Failed,
                time: Some("1m 12s".into()),
                result: None,
                errors: vec![],
            },
        ]
    }

    /// The cards in a column, over the chat's surface.
    pub struct Demo {
        pub lang: moe_i18n::Lang,
    }

    impl Render for Demo {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            use gpui::component::ActiveTheme as _;
            let p = Pal::of(cx);
            let i = I18n::new(self.lang);
            let mono = cx.theme().mono_font_family.clone();
            let acts = CardActions {
                row: RowActions {
                    open: Rc::new(|_, _, _| {}),
                    cancel: Rc::new(|_, _| {}),
                },
                toggle: Some(Rc::new(|_, _| {})),
                open: false,
            };
            v_flex()
                .size_full()
                .p(z(SP_3))
                .gap(z(SP_2))
                .bg(p.content)
                .text_color(p.text)
                .children(
                    cards(&i)
                        .iter()
                        .enumerate()
                        .map(|(n, c)| card(c, n as u64, &i, &p, mono.clone(), &acts)),
                )
                .children(
                    notes()
                        .iter()
                        .enumerate()
                        .map(|(n, note)| note_row(&i, note, n as u64, &p, None)),
                )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks_chip::{Slots, StateIcon, TasksChip};
    use moe_core::tasks::Kind;
    use moe_core::tasks::record::{Progress, State, Why};
    use moe_core::tasks::view::{QueueSum, TaskItem};
    use moe_core::{Item, Tool, ToolInput, ToolStatus};
    use moe_proto::client::ItemWindow;

    fn call(name: &str, input: serde_json::Value, output: &str) -> Tool {
        Tool {
            id: "c1".into(),
            title: "run task".into(),
            kind: "other".into(),
            status: ToolStatus::Done,
            command: None,
            output: output.into(),
            diffs: vec![],
            images: vec![],
            server: Some("moe".into()),
            name: Some(name.into()),
            input: Some(ToolInput::new(input)),
            activity: None,
            subagent_steps: vec![],
        }
    }

    const REPLY: &str = "run_task 20261220-ab12 `nextest` accepted: In the test queue: 2nd (behind ZED-7).\ncmd: nextest -p proj-a\nlog: /q/x.txt\nsummary: /q/x.summary.txt\nMoe sends you a short message when it starts";

    fn item(state: State) -> TaskItem {
        TaskItem {
            id: "20261220-ab12".into(),
            label: "nextest".into(),
            args: "-p proj-a\n--no-fail-fast".into(),
            kind: Kind::Test,
            state,
            why: None,
            progress: None,
            secs: 72,
            ended_ago: state.ended().then_some(30),
            session: Some("k".into()),
            card: None,
            host: None,
            slot: None,
            moe: false,
            log: Some("/q/x.txt".into()),
            result: None,
            errors: vec![],
        }
    }

    fn chip(t: TaskItem) -> TasksChip {
        TasksChip {
            mine: vec![t],
            queues: vec![QueueSum {
                kind: Kind::Test,
                running: 3,
                cap: 3,
                waiting: 2,
                last: None,
            }],
            others: 2,
            heavy: (4, 5, 1),
            ..TasksChip::default()
        }
    }

    #[test]
    fn the_run_is_found_by_the_id_in_the_reply_of_run_task() {
        let t = call(
            "run_task",
            serde_json::json!({"name": "nextest", "args": "-p proj-a"}),
            REPLY,
        );
        assert_eq!(
            run_of(&t),
            Some(Run {
                id: "20261220-ab12".into(),
                name: "nextest".into(),
                args: "-p proj-a".into()
            })
        );
        // No args; a list, a cancel, a refusal and a call still running have no run; nor has another tool or another server.
        assert_eq!(
            run_of(&call(
                "run_task",
                serde_json::json!({"name": "nextest"}),
                REPLY
            ))
            .map(|r| r.args),
            Some(String::new())
        );
        for out in [
            "",
            "Tasks of /work/proj-a (.moe/tasks.toml, then Moe's defaults):\n- nextest",
            "run 20261220-ab12 is being cancelled; Moe tells you when it stopped",
            "no task named `x`",
        ] {
            assert_eq!(
                run_of(&call("run_task", serde_json::json!({}), out)),
                None,
                "{out}"
            );
        }
        assert_eq!(
            run_of(&call("board_list", serde_json::json!({}), REPLY)),
            None
        );
        let mut other = call("run_task", serde_json::json!({}), REPLY);
        other.server = Some("srv".into());
        assert_eq!(run_of(&other), None);
        // Grouping and drawing agree: the call is a row of its own.
        assert!(moe_core::moe_cards::is_card(Some("moe"), Some("run_task")));
        assert!(!moe_core::moe_cards::is_card(Some("srv"), Some("run_task")));
    }

    #[test]
    fn each_state_has_its_header_and_its_body() {
        let en = I18n::new(moe_i18n::Lang::En);
        let card = |t: TaskItem| from_item(&en, &t, &chip(t.clone()));
        // Running with a total: the phase and the crate, the count, a filled bar; cancel and the terminal are there.
        let mut t = item(State::Running);
        t.progress = Some(Progress {
            phase: "Testing".into(),
            item: Some("proj-a".into()),
            done: Some(1116),
            total: Some(2232),
        });
        let c = card(t.clone());
        assert_eq!(
            (
                c.icon,
                c.name.as_str(),
                c.args.as_deref(),
                c.time.as_deref()
            ),
            (
                StateIcon::Spinner,
                "nextest",
                Some("-p proj-a"),
                Some("1m 12s")
            )
        );
        assert_eq!(
            c.body,
            Body::Running {
                phase: "Testing proj-a".into(),
                count: Some("1116/2232".into()),
                fraction: Some(0.5)
            }
        );
        assert!(c.terminal && c.cancel);
        // No total: the bar moves on its own. No progress at all: "Running…".
        t.progress = Some(Progress {
            phase: "Clippy".into(),
            item: None,
            done: Some(12),
            total: None,
        });
        assert_eq!(
            card(t.clone()).body,
            Body::Running {
                phase: "Clippy".into(),
                count: Some("12".into()),
                fraction: None
            }
        );
        t.progress = None;
        assert_eq!(
            card(t).body,
            Body::Running {
                phase: "Running…".into(),
                count: None,
                fraction: None
            }
        );
        // Queued: why, in words, and the slots of its queue and of the machine (a test is heavy work).
        let mut t = item(State::Queued);
        t.why = Some(Why::Behind {
            queue: "test".into(),
            place: 2,
            head: Some("ZED-7".into()),
            head_card: Some(7),
        });
        let c = card(t.clone());
        assert_eq!(c.icon, StateIcon::Clock);
        assert_eq!(
            c.body,
            Body::Queued {
                why: "In the Test queue: 2nd (behind ZED-7)".into(),
                queue: Some(Slots {
                    mine: 0,
                    others: 3,
                    free: 0,
                    waiting: 2
                }),
                machine: Some(Slots {
                    mine: 0,
                    others: 4,
                    free: 1,
                    waiting: 1
                })
            }
        );
        assert!(c.terminal && c.cancel);
        t.why = Some(Why::Cpu {
            load: 31.,
            max: 15.,
        });
        assert!(
            matches!(card(t.clone()).body, Body::Queued { why, .. } if why == "Waiting for CPU… load 31")
        );
        t.why = Some(Why::Disk {
            free: 15_676_630_630,
            need: 19_756_849_561,
        });
        assert!(
            matches!(card(t.clone()).body, Body::Queued { why, .. } if why == "Waiting for disk… 14,6 / 18,4 GB")
        );
        // A lint takes no slot of the machine; a queue the view does not list draws no squares.
        (t.kind, t.why) = (Kind::Lint, None);
        assert_eq!(
            card(t).body,
            Body::Queued {
                why: "Queued…".into(),
                queue: None,
                machine: None
            }
        );
        // Done: the log's result line when it has one. No cancel; the terminal while the Host lists the run.
        let mut t = item(State::Done);
        assert_eq!(card(t.clone()).body, Body::Done { result: None });
        t.result = Some("2212 passed, 20 skipped".into());
        let c = card(t);
        assert_eq!(
            (c.icon, c.body, c.terminal, c.cancel),
            (
                StateIcon::Check,
                Body::Done {
                    result: Some("2212 passed, 20 skipped".into())
                },
                true,
                false
            )
        );
        // Failed: the first error lines, the rest counted, blank lines dropped.
        let mut t = item(State::Failed);
        t.errors = ["e1  ", "", " --> a.rs:1:1", "e3", "e4", "e5", "e6"]
            .map(String::from)
            .to_vec();
        let c = card(t);
        assert_eq!((c.icon, c.cancel), (StateIcon::Fail, false));
        assert_eq!(
            c.body,
            Body::Failed {
                errors: ["e1", " --> a.rs:1:1", "e3", "e4"]
                    .map(String::from)
                    .to_vec(),
                more: 2
            }
        );
        let c = card(item(State::Cancelled));
        assert_eq!(
            (c.icon, c.body, c.cancel),
            (StateIcon::Slash, Body::Cancelled, false)
        );
    }

    #[test]
    fn a_run_the_view_no_longer_has_reads_its_end_from_the_note_and_an_unknown_one_keeps_the_generic_row()
     {
        use moe_core::tasks::record::note;
        let en = I18n::new(moe_i18n::Lang::En);
        let run = run_of(&call(
            "run_task",
            serde_json::json!({"name": "nextest", "args": "-p proj-a"}),
            REPLY,
        ))
        .unwrap();
        let sys = |text: &str| Item::User {
            text: text.into(),
            images: vec![],
            files: vec![],
            at: 0,
            system: Some("note".into()),
        };
        let done = "[moe] task 20261220-ab12 `nextest` finished OK in 3m 31s (2212 passed, 20 skipped). summary: /q/x.summary.txt · log: /q/x.txt";
        let failed = "[moe] task 20261220-ab12 `nextest` FAILED (exit 101) in 40s.\nFAIL [ 0.1s] proj-a tests::a\nsummary: /q/x.summary.txt\nfull log: /q/x.txt";
        let mut items = moe_core::Items::default();
        items.push(Item::Tool(call(
            "run_task",
            serde_json::json!({"name": "nextest", "args": "-p proj-a"}),
            REPLY,
        )));
        items.push(sys(
            "[moe] task 20261220-ab12 `nextest` started (`nextest -p proj-a`). log: /q/x.txt",
        ));
        items.push(sys(&format!(
            "[moe] card #7 moved building → validating\n{done}"
        )));
        let win = ItemWindow::whole(&items);
        // The view has it: the view wins, and the transcript is not read.
        let live = chip(item(State::Running));
        let c = card_for(&en, &run, Some(&live), || panic!("the view has the run")).unwrap();
        assert_eq!(c.icon, StateIcon::Spinner);
        // Gone from the view (or no view at all, as in the browser): the end note, also when it waited with another note.
        let n = end_note(win, 0, &run.id).expect("the end, not the start");
        for view in [None, Some(&TasksChip::default())] {
            let c = card_for(&en, &run, view, || Some(n.clone())).unwrap();
            assert_eq!(
                (
                    c.icon,
                    c.name.as_str(),
                    c.args.as_deref(),
                    c.time.as_deref()
                ),
                (
                    StateIcon::Check,
                    "nextest",
                    Some("-p proj-a"),
                    Some("3m 31s")
                )
            );
            assert_eq!(
                (c.body.clone(), c.terminal, c.cancel),
                (
                    Body::Done {
                        result: Some("2212 passed, 20 skipped".into())
                    },
                    false,
                    false
                )
            );
        }
        let c = from_note(&run, &note(failed).unwrap()).unwrap();
        assert_eq!(
            (c.icon, c.body),
            (
                StateIcon::Fail,
                Body::Failed {
                    errors: vec!["FAIL [ 0.1s] proj-a tests::a".into()],
                    more: 0
                }
            )
        );
        // Neither knows it (another run's note, only a start): no card, so the generic row is drawn.
        assert_eq!(end_note(win, 0, "other"), None);
        assert_eq!(
            card_for(&en, &run, Some(&TasksChip::default()), || None),
            None
        );
        assert_eq!(
            from_note(
                &run,
                &note("[moe] task 20261220-ab12 `nextest` started (`x`). log: /q/x.txt").unwrap()
            ),
            None
        );
        // A gate of Moe with the same id is not the run.
        let mut gate = item(State::Running);
        gate.moe = true;
        assert_eq!(card_for(&en, &run, Some(&chip(gate)), || None), None);
        // A note's line leads to the call that started its run.
        assert_eq!(call_of(win, 2, &run.id), Some(0));
        assert_eq!(call_of(win, 2, "other"), None);
    }

    #[test]
    fn a_note_is_one_short_line_in_both_languages() {
        use moe_core::tasks::record::note;
        let (en, pt) = (
            I18n::new(moe_i18n::Lang::En),
            I18n::new(moe_i18n::Lang::PtBr),
        );
        let rows = [
            (
                "[moe] task t1 `nextest` started (`nextest -p x`). log: /q/x.txt",
                StateIcon::Clock,
                "nextest started",
                "nextest começou",
            ),
            (
                "[moe] task t1 `nextest` finished OK in 3m 31s. summary: /q/s.txt · log: /q/x.txt",
                StateIcon::Check,
                "nextest finished in 3m 31s",
                "nextest terminou em 3m 31s",
            ),
            (
                "[moe] task t1 `nextest` FAILED (exit 101) in 40s.\nerror: x\nsummary: /q/s.txt\nfull log: /q/x.txt",
                StateIcon::Fail,
                "nextest failed in 40s",
                "nextest falhou em 40s",
            ),
            (
                "[moe] task t1 `nextest` was cancelled after 12s. log: /q/x.txt",
                StateIcon::Slash,
                "nextest cancelled after 12s",
                "nextest cancelada após 12s",
            ),
        ];
        for (text, icon, e, p) in rows {
            let n = note(text).unwrap();
            assert_eq!(note_line(&en, &n), (icon, e.to_string()));
            assert_eq!(note_line(&pt, &n), (icon, p.to_string()));
            // No path and no id in the line.
            assert!(!e.contains('/') && !e.contains("t1"));
        }
        assert_eq!(en.ta("task-card-more", &[("n", 3.into())]), "and 3 more");
        assert_eq!(pt.ta("task-card-more", &[("n", 3.into())]), "e mais 3");
    }

    /// Every state draws, with its parts: the phase and both bars, the reason and the squares, the result, the errors, a note's line.
    #[gpui::test]
    fn the_cards_draw_their_parts(cx: &mut gpui::TestAppContext) {
        cx.update(gpui::component::init);
        let (_, vcx) = cx.add_window_view(|_, _| demo::Demo {
            lang: moe_i18n::Lang::En,
        });
        vcx.run_until_parked();
        for sel in [
            "task-card",
            "task-card-name",
            "task-card-time",
            "task-card-phase",
            "task-card-bar",
            "task-card-bar-moving",
            "task-card-why",
            "task-card-queue-slots",
            "task-card-machine-slots",
            "task-card-result",
            "task-card-errors",
            "task-note",
        ] {
            let b = vcx
                .debug_bounds(sel)
                .unwrap_or_else(|| panic!("{sel} draws"));
            assert!(
                f32::from(b.size.width) > 0. && f32::from(b.size.height) > 0.,
                "{sel}: {b:?}"
            );
        }
    }

    /// The picture (fictitious data: proj-a, Loja, Pessoal) in both themes, with the status colours of the icons on it.
    #[test]
    fn the_cards_draw_offscreen_in_both_themes() {
        use crate::snapshot::{Frame, Theme, snapshot};
        for theme in [Theme::Light, Theme::Dark] {
            let shot = snapshot(
                Frame {
                    width: 768,
                    height: 620,
                    scale: 2,
                    theme,
                },
                |_, cx| {
                    cx.new(|_| demo::Demo {
                        lang: moe_i18n::Lang::PtBr,
                    })
                },
            )
            .expect("offscreen render");
            assert!(
                shot.distinct_colors(256) > 32,
                "{theme:?}: text, icons, bars and squares"
            );
            let pixels = shot.rgba.as_chunks::<4>().0;
            let rgb = |px: &[u8; 4]| (i32::from(px[0]), i32::from(px[1]), i32::from(px[2]));
            let reddish = pixels
                .iter()
                .filter(|px| {
                    let (r, g, b) = rgb(px);
                    r > g + 40 && r > b + 40
                })
                .count();
            let greenish = pixels
                .iter()
                .filter(|px| {
                    let (r, g, b) = rgb(px);
                    g > r + 25 && g > b + 25
                })
                .count();
            assert!(
                reddish > 40 && greenish > 40,
                "{theme:?}: the failed run is the error colour ({reddish} px) and the done one green ({greenish} px)"
            );
        }
    }
}
