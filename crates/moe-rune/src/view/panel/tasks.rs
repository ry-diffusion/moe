//! The tasks beside a conversation: its sessions below it, its runs with the end of their log, and what its project can run. What a press does is
//! in [`crate::tasks`].

use moe_core::ansi::strip_ansi;
use moe_core::tasks::card::{from_item, kind_name};
use moe_core::tasks::record::State as Stage;
use moe_core::tasks::view::{QueueSum, TaskItem};
use moe_kit::button::{button, quiet, quiet_icon, small};
use moe_kit::containers::empty;
use moe_kit::diff as look;
use moe_kit::feedback::loading;
use moe_kit::talk::{Going, fold, going, log_box};
use moe_kit::{IC_SM, SP_3, SPEC_LINES, WHOLE_H, icons};
use moe_proto::{ProjectTask, SessionInfo};
use rune::{El, Tx, col, text};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, TextArea, TextInput};

use super::{act, lacks};
use crate::acts;
use crate::app::{State, Surface};
use crate::load::LoadError;
use crate::model::{Event, Read};
use crate::panes::Ask;
use crate::tasks::{self as does, ARGS_FIELD, FILE_FIELD};
use crate::term;
use crate::tree::running;
use crate::view::session::{Ask as Question, question};
use crate::view::state_of;
use crate::view::talk::{run_body, slots_of};

/// The question before a task that asks for a yes runs.
pub(super) fn ask(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let name = s.tasks.picked.clone().unwrap_or_default();
    let ask = Question {
        surface: Surface::RunTask,
        key: "run-task",
        title: s.i18n.ta("ask-run-task", &[("name", name.into())]),
        lost: s.i18n.t("ask-run-task-lost"),
        yes: s.i18n.t("task-run"),
        act: does::run_approved,
        danger: true,
    };
    let there = s.tasks.picked.is_some();
    question(s, k, layer, window, ask, there, "task-run".into());
}

pub(super) fn body(s: &State, k: &Kit, key: &str) -> El {
    let i = &s.i18n;
    let mut all = Vec::new();
    let below = below(s, key);
    if !below.is_empty() {
        let n = below.len().into();
        let title = look::part(k, i.ta("subagents", &[("n", n)]), vec![]);
        let kids = below.into_iter().map(|info| kid(s, k, info));
        all.push(look::group(k, title, kids));
    }
    let read = Read::Tasks(key.to_string());
    let tasks = &s.model.tasks;
    match tasks.error().filter(|e| **e != LoadError::Offline) {
        Some(error) => {
            let key = "runs-failed";
            all.push(super::super::failure(
                s,
                k,
                key,
                "tasks-failed-read",
                error,
                read,
            ));
        }
        None if tasks.shown().is_none() => all.push(loading(k)),
        None => {}
    }
    let (live, ended) = (does::runs(s, false), does::runs(s, true));
    if tasks.shown().is_some() && live.is_empty() && ended.is_empty() {
        let said = i.t("tasks-none");
        all.push(empty(k, "tasks-none", &icons::LIST_CHECKS, said, None));
    }
    if !live.is_empty() {
        let title = look::part(k, i.t("tasks-running"), vec![]);
        // Each run is a card already.
        all.push(title);
        all.extend(live.into_iter().map(|t| run(s, k, key, t)));
    }
    if !ended.is_empty() {
        let shut = s.tasks.done_closed;
        let turn = fold(k, "tasks-ended".into(), !shut, i.t("tasks-finished"))
            .on_press(move |s: &mut State| s.tasks.done_closed = !shut);
        let title = look::part(k, i.t("tasks-finished"), vec![turn]);
        all.push(title);
        if !shut {
            all.extend(ended.into_iter().map(|t| run(s, k, key, t)));
        }
    }
    all.extend(queues(s, k));
    all.extend(project(s, k));
    look::body(format!("tasks-{key}"), all)
}

/// The sessions this one started.
pub(super) fn below<'a>(s: &'a State, key: &str) -> Vec<&'a SessionInfo> {
    let of = |i: &&SessionInfo| i.parent.as_deref() == Some(key);
    s.model.listed().iter().filter(of).collect()
}

/// A press goes to it.
pub(super) fn kid(s: &State, k: &Kit, info: &SessionInfo) -> El {
    let is = if running(info) {
        Going::Running
    } else {
        Going::Done
    };
    let (id, mark) = (info.session_id.clone(), going(k, is, IC_SM));
    let end = look::hint_end(k, state_of(s, info));
    let key = format!("kid-{id}");
    let row = look::file(k, &key, info.title.clone(), false, Some(mark), end);
    row.on_press(move |s: &mut State, tx: &mut Tx| {
        s.send(tx.clock(), Event::Open(id.clone()));
    })
}

/// A run: how it goes, stopping it, following it in the terminal, and the end of its log.
fn run(s: &State, k: &Kit, key: &str, t: &TaskItem) -> El {
    let i = &s.i18n;
    let of = s.model.tasks.shown().cloned().unwrap_or_default();
    let card = from_item(i, t, &of);
    let icon = |key: String, drawn, name: String| {
        let b = IconButton::new(drawn).label(name.clone());
        (key, b, name)
    };
    let press = |(key, b, name): (String, IconButton, String),
                 does: fn(&mut State, &mut Tx, String)| {
        let id = t.id.clone();
        let b = b.on_press(move |s: &mut State, tx: &mut Tx| does(s, tx, id.clone()));
        quiet_icon(k, &key, b).help(name)
    };
    let follows = (!t.moe).then(|| {
        let name = i.t("tasks-open-terminal");
        let it = icon(format!("task-term-{}", t.id), &icons::TERMINAL_WINDOW, name);
        press(it, term::follow_task)
    });
    let command = acts::cancel_command(key.to_string(), t.id.clone());
    let stops = (card.cancel && !s.model.is_sending(&command)).then(|| {
        let it = icon(
            format!("task-cancel-{}", t.id),
            &icons::X,
            i.t("tasks-cancel"),
        );
        press(it, |s, tx, id| does::cancel(s, tx.clock(), id))
    });
    let open = s.tasks.open.as_ref() == Some(&t.id);
    let id = t.id.clone();
    let turn = (!t.moe).then(|| {
        fold(k, format!("task-log-{id}"), open, i.t("tasks-log"))
            .on_press(move |s: &mut State, tx: &mut Tx| does::toggle(s, tx.clock(), id.clone()))
    });
    let ends = follows.into_iter().chain(stops).chain(turn).collect();
    let body = run_body(k, i, format!("task-{}", t.id), card, ends);
    // One that ended well is a line with no card around it, and starts where the words of the others do.
    let line = matches!(t.state, Stage::Done | Stage::Cancelled);
    let body = if line { body.px(SP_3) } else { body };
    body.children(open.then(|| log(s, k)).flatten())
}

/// The end of the log of the open run, read again while the run goes on.
fn log(s: &State, k: &Kit) -> Option<El> {
    let i = &s.i18n;
    let (id, fetch) = s.model.output.as_ref()?;
    let session = s.model.open.clone()?;
    let read = Read::Output(session, id.clone());
    let trouble = lacks(s, k, fetch, ("output-failed", "tasks-wait"), read);
    let said = fetch.shown().map(|o| {
        let said = strip_ansi(&o.text);
        if said.trim().is_empty() {
            let none = if s.model.goes_on(id) {
                "tasks-no-output-yet"
            } else {
                "tasks-no-output"
            };
            return look::hint(k, i.t(none), false);
        }
        let cut = o.truncated.then(|| look::hint(k, i.t("output-cut"), false));
        let words = text(said)
            .font(k.ty.mono)
            .color(k.c.text_base)
            .wrap()
            .w_full()
            .selectable(true)
            .selection_color(k.selection());
        let words = log_box(k, "output-text".into(), WHOLE_H, words);
        col().w_full().children(cut).child(words)
    });
    Some(col().w_full().children(trouble).children(said))
}

/// The queues of the machine that have something in them, and how many tasks are of other sessions.
fn queues(s: &State, k: &Kit) -> Vec<El> {
    let i = &s.i18n;
    let Some(t) = s.model.tasks.shown() else {
        return Vec::new();
    };
    let one = |q: &QueueSum| {
        let slots = slots_of(k, &t.queue_slots(q));
        look::part(k, kind_name(i, q.kind), slots.into_iter().collect())
    };
    let used = t.queues.iter().filter(|q| q.running + q.waiting > 0);
    let mut all: Vec<El> = used.map(one).collect();
    if t.others > 0 {
        let said = i.ta("tasks-others", &[("n", t.others.into())]);
        all.push(look::hint(k, said, false));
    }
    all
}

/// What the project can run, and its file.
fn project(s: &State, k: &Kit) -> Vec<El> {
    let i = &s.i18n;
    let title = |ends| look::part(k, i.t("tasks-project"), ends);
    let Some(project) = s.model.panes.need.tasks.clone() else {
        return vec![title(vec![]), look::hint(k, i.t("act-no-project"), false)];
    };
    if let Some(file) = does::draft(s) {
        return vec![title(vec![]), editor(s, k, &file.text)];
    }
    let read = Read::Panel(Ask::Tasks(project));
    let fetch = &s.model.panes.tasks;
    let edit = act(s, k, "tasks-edit", false);
    let mut all = vec![title(edit.into_iter().collect())];
    let why = crate::actions::find("tasks-edit").and_then(|a| a.blocked(s));
    if fetch.shown().is_some() {
        all.extend(why.map(|w| look::hint(k, w, false)));
    }
    all.extend(lacks(
        s,
        k,
        fetch,
        ("tasks-project-failed", "tasks-wait"),
        read,
    ));
    if let Some(t) = fetch.shown() {
        let wrong = t.error.clone().map(|e| {
            let said = i.ta("tasks-file-wrong", &[("why", e.into())]);
            look::hint(k, said, true)
        });
        all.extend(wrong);
        if t.tasks.is_empty() {
            all.push(look::hint(k, i.t("tasks-project-none"), false));
        }
        if !t.tasks.is_empty() {
            let title = std::mem::replace(&mut all[0], col());
            all[0] = look::group(k, title, t.tasks.iter().map(|t| task(s, k, t)));
        }
    }
    all
}

/// A task of the project: its name and its command. A press opens the box of the words that go with it.
fn task(s: &State, k: &Kit, t: &ProjectTask) -> El {
    let i = &s.i18n;
    let on = s.tasks.picked.as_ref() == Some(&t.name);
    let name = t.name.clone();
    let end = look::hint_end(k, t.cmd.clone());
    let key = format!("project-task-{name}");
    let row = look::file(k, &key, name.clone(), on, None, end);
    let row = row.on_press(move |s: &mut State, tx: &mut Tx| does::pick(s, tx, &name));
    let form = on.then(|| {
        let takes = t.cmd.contains("${args}");
        let args = takes.then(|| {
            TextInput::new(&s.tasks.args)
                .placeholder(i.t("task-args"))
                .on_edit(|s: &mut State| &mut s.tasks.args)
                .on_submit(does::run)
                .build(k)
                .key(ARGS_FIELD)
                .w_full()
        });
        let run = small(k, "task-run", i.t("task-run"), |b| {
            b.variant(ButtonVariant::Submit).on_press(does::run)
        });
        let where_ = t.on.clone().map(|m| {
            look::hint(
                k,
                i.ta(
                    "task-on",
                    &[("machine", crate::machines::called(s, &m).into())],
                ),
                false,
            )
        });
        look::boxed(
            k,
            args.into_iter()
                .chain(where_)
                .chain([look::line_of(vec![run])])
                .collect(),
        )
    });
    col().w_full().child(row).children(form)
}

fn editor(s: &State, k: &Kit, file: &rune::TextEdit) -> El {
    let i = &s.i18n;
    let area = TextArea::new(file)
        .label(".moe/tasks.toml")
        .auto_grow(6, SPEC_LINES)
        .width(None)
        .on_edit(|s: &mut State| &mut does::draft_mut(s).text);
    let wrong = does::wrong(s);
    let off = wrong.is_some();
    let save = Button::new(i.t("proj-save"))
        .variant(ButtonVariant::Submit)
        .disabled(off)
        .on_press(does::save);
    let no = Button::new(i.t("proj-cancel")).on_press(does::close);
    let ends = vec![button(k, "tasks-save", save), quiet(k, "tasks-cancel", no)];
    let said = look::hint(k, i.t("tasks-file-hint"), false);
    let area = area.build(k).key(FILE_FIELD).w_full();
    let wrong = wrong.map(|w| look::hint(k, w, true));
    let differ = does::differs(s).then(|| {
        let theirs = small(k, "tasks-theirs", i.t("tasks-file-theirs"), |b| {
            b.on_press(does::take_theirs)
        });
        let said = look::hint(k, i.t("tasks-file-differ"), true);
        [said, look::line_of(vec![theirs])]
    });
    let all = differ
        .into_iter()
        .flatten()
        .chain([area, said])
        .chain(wrong);
    look::boxed(k, all.chain([look::line_of(ends)]).collect())
}
