//! Who works on the project the list is of, and the machines they work on: the column at the right, while there is room for it.

use moe_kit::controls::Tone;
use moe_kit::group as look;
use moe_kit::icons;
use moe_kit::tree::{dot, tree_note, working_dot};
use moe_proto::{MachineWorkers, PlanStatus, SessionInfo};
use rune::{El, ScrollSpec, Tx, el};
use rune_kit::Kit;

use super::group::{is_open_group, wide};
use super::mark_name;
use crate::app::{State, Surface};
use crate::machines::called;
use crate::model::Event;
use crate::settings::{Page, form};
use crate::tree::{Mark, Tab, archived, hidden, in_chats, mark, project_of};
use crate::writes::orchestrates;

/// How many cards of a machine are listed.
const JOBS: usize = 8;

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

/// What a machine has to do, a line for each card: what runs first, and then what waits.
fn queue(s: &State, k: &Kit, m: &MachineWorkers) -> Vec<El> {
    let i = &s.i18n;
    // The name of a task ends with the code of its card.
    let split = |name: &str| {
        let (task, code) = name.rsplit_once(' ').unwrap_or((name, ""));
        match moe_core::code::parse(code) {
            Some(card) => (task.to_string(), code.to_string(), Some(card.id)),
            None => (name.to_string(), name.to_string(), None),
        }
    };
    let mut jobs: Vec<Job> = Vec::new();
    for t in &m.tasks {
        let (task, what, card) = split(&t.name);
        let project = t.project.as_deref().map(|p| crate::project::name(s, p));
        let of = match project {
            Some(project) => format!("{project}: {what}"),
            None => what,
        };
        let at = jobs.iter().position(|j| j.of == of).unwrap_or_else(|| {
            jobs.push(Job {
                of,
                card,
                runs: Vec::new(),
                waits: 0,
            });
            jobs.len() - 1
        });
        if t.waits {
            jobs[at].waits += 1;
        } else {
            jobs[at].runs.push(task);
        }
    }
    jobs.sort_by_key(|j| j.runs.is_empty());
    let rest = jobs.len().saturating_sub(JOBS);
    let lines = jobs.into_iter().take(JOBS).enumerate().map(|(n, j)| {
        let runs = !j.runs.is_empty();
        let waits = (j.waits > 0).then(|| i.ta("team-queued", &[("n", j.waits.into())]));
        let does: Vec<String> = j.runs.into_iter().chain(waits).collect();
        let dot = if runs { working_dot(k) } else { el() };
        let key = format!("team-job-{}-{n}", m.machine);
        look::job(k, &key, j.of, does.join(" · "), dot).on_press(
            move |s: &mut State, tx: &mut Tx| match j.card {
                Some(id) if s.model.card_of(id).is_some() => {
                    s.surface = Some(Surface::Card(id));
                }
                _ => form::open(s, tx.clock(), Some(Page::Machines)),
            },
        )
    });
    let more = (rest > 0).then(|| tree_note(k, i.ta("team-more", &[("n", rest.into())])));
    lines.chain(more).collect()
}

/// What a machine does for one card.
struct Job {
    of: String,
    card: Option<i64>,
    /// The names of what runs.
    runs: Vec<String>,
    waits: usize,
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
