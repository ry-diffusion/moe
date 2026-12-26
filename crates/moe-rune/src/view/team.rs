//! Who works on the project the list is of, and the machines they work on: the column at the right, while there is room for it.

use moe_core::machines::wait_words;
use moe_kit::controls::Tone;
use moe_kit::group as look;
use moe_kit::icons;
use moe_kit::tree::{dot, tree_note, working_dot};
use moe_proto::{MachineWorkers, PlanStatus, SessionInfo};
use rune::{El, ScrollSpec, Tx, el};
use rune_kit::Kit;

use super::group::{is_open_group, wide};
use super::mark_name;
use crate::app::State;
use crate::machines::called;
use crate::model::Event;
use crate::settings::{Page, form};
use crate::tree::{Mark, Tab, archived, hidden, in_chats, mark, project_of};
use crate::writes::orchestrates;

/// How many tasks of a machine are listed.
const TASKS: usize = 6;

pub(super) fn shows(s: &State, window: (f32, f32)) -> bool {
    let m = &s.model;
    m.focused().is_some()
        && m.tab == Tab::Code
        && !s.team_hidden
        && !crate::panel::covered(s)
        && !m.create.shown
        && !is_open_group(s)
        && !crate::panel::layout(s).is_some_and(|l| l.side_open())
        && wide(s, window)
}

/// The orchestrator, and every other session of the project that is at work or waits for the person.
fn team<'a>(s: &'a State, project: &str) -> Vec<(&'a SessionInfo, Mark)> {
    let m = &s.model;
    let of = m.listed().iter().filter(|i| {
        !hidden(i) && !archived(i) && !in_chats(i) && project_of(i, m.grouped()) == project
    });
    let of = of.map(|i| (i, mark(i, m.cards.shown(), &m.finished)));
    let mut all: Vec<_> = of
        .filter(|(i, is)| orchestrates(i) || matches!(is, Mark::Working | Mark::Waiting))
        .collect();
    all.sort_by_key(|(i, is)| (!orchestrates(i), std::cmp::Reverse(*is)));
    all
}

fn mate(s: &State, k: &Kit, i: &SessionInfo, is: Mark) -> El {
    let step = i.plan.iter().find(|p| p.status == PlanStatus::Running);
    let does = step.filter(|_| is == Mark::Working);
    let does = does.map_or_else(|| mark_name(s, is), |p| p.content.clone());
    let sign = match is {
        Mark::Working => working_dot(k),
        Mark::Waiting => dot(k, Tone::Warning),
        _ => dot(k, Tone::Neutral),
    };
    let name = if orchestrates(i) {
        s.i18n.t("orchestrator")
    } else {
        i.title.clone()
    };
    let drawn = icons::engine(&i.agent).unwrap_or(&icons::CHAT_CIRCLE);
    let (key, id) = (format!("team-{}", i.session_id), i.session_id.clone());
    look::teammate(k, &key, drawn, name, does, sign).on_press(move |s: &mut State, tx: &mut Tx| {
        s.send(tx.clock(), Event::Open(id.clone()));
    })
}

fn machine(s: &State, k: &Kit, m: &MachineWorkers) -> El {
    let waits = m.tasks.iter().filter(|t| t.waits).count();
    let runs = m.tasks.len() - waits;
    let does = s.i18n.ta(
        "team-tasks",
        &[("n", runs.into()), ("waiting", waits.into())],
    );
    let sign = if runs > 0 { working_dot(k) } else { el() };
    let key = format!("team-machine-{}", m.machine);
    let name = called(s, &m.machine);
    look::teammate(k, &key, &icons::LAPTOP, name, does, sign)
        .on_press(|s: &mut State, tx: &mut Tx| form::open(s, tx.clock(), Some(Page::Machines)))
}

/// What runs on a machine and then what waits there, with why.
fn queue(s: &State, k: &Kit, m: &MachineWorkers) -> Vec<El> {
    let i = &s.i18n;
    let mut all: Vec<_> = m.tasks.iter().collect();
    all.sort_by_key(|t| t.waits);
    let rest = all.len().saturating_sub(TASKS);
    let lines = all.iter().take(TASKS).map(|t| {
        let id = if t.waits {
            "set-machines-queued"
        } else {
            "set-machines-running"
        };
        let said = i.ta(id, &[("task", t.name.as_str().into())]);
        let why = t.wait.as_deref().and_then(|w| wait_words(i, w));
        let said: Vec<String> = [Some(said), why].into_iter().flatten().collect();
        tree_note(k, said.join(" · "))
    });
    let more = (rest > 0).then(|| tree_note(k, i.ta("agents-more", &[("n", rest.into())])));
    lines.chain(more).collect()
}

pub(super) fn column(s: &State, k: &Kit) -> El {
    let project = s.model.focused().unwrap_or_default();
    let mut rows: Vec<El> = team(s, project)
        .into_iter()
        .map(|(i, is)| mate(s, k, i, is))
        .collect();
    if rows.is_empty() {
        rows.push(tree_note(k, s.i18n.t("team-none")));
    }
    let machines = s
        .model
        .sheets
        .machines
        .shown()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if !machines.is_empty() {
        rows.push(look::part(k, s.i18n.t("set-machines-page")));
        for m in machines {
            rows.push(machine(s, k, m));
            rows.extend(queue(s, k, m));
        }
    }
    look::members(k, s.i18n.t("act-board-team"), rows)
        .key("team")
        .min_h(0.0)
        .scroll(ScrollSpec::default())
}
