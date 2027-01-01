//! Who works on the project the list is of, and the machines they work on: the column at the right, while there is room for it.

use moe_core::tasks::record::duration;
use moe_kit::button::quiet_icon;
use moe_kit::dialog::dialog;
use moe_kit::group as look;
use moe_kit::icons;
use moe_kit::tree::{project_mark, tree_note};
use moe_kit::{GLYPH_MD, SP_2, SP_3};
use moe_proto::{MachineTask, MachineWorkers, PlanStatus, SessionInfo};
use rune::{El, ScrollSpec, Tx, col};
use rune_kit::{IconButton, Kit, KitExt};

use super::group::{is_open_group, wide};
use super::mark_name;
use super::sidebar::{go_to, logo_of, shows_tool, tool_icon, tool_name};
use crate::app::{State, Surface};
use crate::machines::title_of;
use crate::model::Event;
use crate::settings::{Page, form};
use crate::tree::{Mark, Tool, archived, folder, hidden, in_chats, mark, project_of};
use crate::writes::orchestrates;

/// How many of the tasks that run on a machine are listed.
const JOBS: usize = 8;

/// Whether the window has room for the column now. It travels in the [`Kit`], for the button that turns it.
#[derive(Clone, Copy, Default)]
pub(super) struct Fits(pub bool);

impl KitExt for Fits {
    fn derive(_: &Kit) -> Self {
        Self::default()
    }
}

pub(super) fn fits(s: &State, window: (f32, f32)) -> bool {
    let side = crate::panel::layout(s).is_some_and(|l| l.side_open());
    // Beside columns it would take the room of one.
    let alone = s.model.columns.all.is_empty();
    !side && alone && !crate::panel::covered(s) && wide(s, window)
}

/// Whether what is on screen is of one project, which has a team.
fn has(s: &State) -> bool {
    let m = &s.model;
    let setting = s.settings.page.is_some() || s.board.settings.is_some();
    m.focused().is_some() && !setting && !m.create.shown && !is_open_group(s)
}

pub(super) fn shows(s: &State, window: (f32, f32)) -> bool {
    has(s) && !s.team_hidden && fits(s, window)
}

/// The button of the column: it turns it away and back, or shows it over a window with no room for it.
pub(super) fn turn(s: &State, k: &Kit) -> Option<El> {
    let fits = k.ext::<Fits>().0;
    let on = fits && !s.team_hidden;
    let name = s.i18n.t("side-tools");
    let look = IconButton::new(&icons::SIDEBAR_RIGHT)
        .label(name.clone())
        .on_press(move |s: &mut State| {
            if fits {
                s.team_hidden = !s.team_hidden;
            } else {
                s.toggle(Surface::Aside);
            }
        });
    let look = quiet_icon(k, "go-team", look).expanded(on).help(name);
    has(s).then_some(look)
}

/// The same column over the window.
pub(super) fn over(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let title = s.i18n.t("side-tools");
    let open = s.surface == Some(Surface::Aside) && has(s);
    dialog(k, layer, window, "aside", &title, open, |d| {
        d.body_padded(false)
            .body_scrollable(true)
            .child(col().w_full().pb(SP_3).gap(SP_2).children(parts(s, k)))
            .close_label(s.i18n.t("act-close"))
            .on_close(|s: &mut State| s.surface = None)
    });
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

fn mate(s: &State, i: &SessionInfo, is: Mark) -> look::Mate {
    let step = i.plan.iter().find(|p| p.status == PlanStatus::Running);
    let does = step.filter(|_| is == Mark::Working);
    look::Mate {
        key: format!("team-{}", i.session_id),
        mark: icons::engine(&i.agent).unwrap_or(&icons::CHAT_CIRCLE),
        name: if orchestrates(i) {
            s.i18n.t("orchestrator")
        } else {
            i.title.clone()
        },
        does: does.map_or_else(|| mark_name(s, is), |p| p.content.clone()),
        works: is == Mark::Working,
        waits: is == Mark::Waiting,
    }
}

/// The name of a task ends with the code of its card.
fn split(name: &str) -> (&str, Option<(&str, i64)>) {
    let card = name.rsplit_once(' ').and_then(|(task, code)| {
        let card = moe_core::code::parse(code)?;
        Some((task, (code, card.id)))
    });
    card.map_or((name, None), |(task, card)| (task, Some(card)))
}

/// The press of a line that is of this card: the card where it is known, or else the page of the machines.
fn goes(line: El, card: Option<i64>) -> El {
    line.on_press(move |s: &mut State, tx: &mut Tx| {
        s.surface = None;
        match card {
            Some(id) if s.model.card_of(id).is_some() => s.surface = Some(Surface::Card(id)),
            _ => form::open(s, tx.clock(), Some(Page::Devices)),
        }
    })
}

fn job(s: &State, k: &Kit, key: String, t: &MachineTask) -> El {
    let (task, card) = split(&t.name);
    let project = t.project.as_deref();
    let known = card.and_then(|(_, id)| s.model.card_of(id));
    // What it is for says more than the name of the command, which goes under it.
    let (name, what) = match (known, card) {
        (Some(c), Some((code, _))) => (c.title.clone(), format!("{code} · {task}")),
        (None, Some((code, _))) => (code.to_string(), task.to_string()),
        _ => {
            let of = project.map(|p| crate::project::name(s, p));
            (task.to_string(), of.unwrap_or_default())
        }
    };
    let job = look::Job {
        key,
        mark: project.map(|p| project_mark(k, folder(p), logo_of(s, p), GLYPH_MD)),
        name,
        what,
        time: t.secs.map(duration),
        done: t.percent,
    };
    goes(look::job(k, job), card.map(|c| c.1))
}

/// A machine: how many agents it has, what runs there, and in one line what waits.
fn machine(s: &State, k: &Kit, m: &MachineWorkers) -> El {
    let i = &s.i18n;
    let (waits, runs): (Vec<_>, Vec<_>) = m.tasks.iter().partition(|t| t.waits);
    let works = !runs.is_empty() || m.running > 0;
    let args = [("n", m.running.into()), ("limit", m.limit.into())];
    let head = look::Machine {
        key: format!("team-machine-{}", m.machine),
        name: title_of(s, &m.machine),
        // The places are for agents with an issue: with none of them, what the machine does is said instead.
        does: match (m.running, runs.len()) {
            (0, 0) => i.t("team-free"),
            (0, n) => i.ta("team-tasks", &[("n", n.into())]),
            _ => i.ta("team-agents", &args),
        },
        works,
        agents: (m.running, if m.running > 0 { m.limit } else { 0 }),
    };
    let rest = runs.len().saturating_sub(JOBS);
    let lines = runs.iter().take(JOBS).enumerate();
    let lines = lines.map(|(n, t)| job(s, k, format!("team-job-{}-{n}", m.machine), t));
    let more = (rest > 0).then(|| tree_note(k, i.ta("team-more", &[("n", rest.into())])));
    let first = waits.first().map(|t| {
        // The cards that wait, each one once.
        let mut codes: Vec<&str> = Vec::new();
        for t in &waits {
            let (task, card) = split(&t.name);
            let name = card.map_or(task, |c| c.0);
            if !codes.contains(&name) {
                codes.push(name);
            }
        }
        let key = format!("team-queue-{}", m.machine);
        let many = i.ta("team-queued", &[("n", waits.len().into())]);
        goes(
            look::queued(k, &key, many, codes.join(", ")),
            split(&t.name).1.map(|c| c.1).filter(|_| codes.len() == 1),
        )
    });
    let jobs = lines.chain(more).chain(first).collect();
    look::machine(k, head, |name| goes(name, None), jobs)
}

/// What the agents of the project have at hand.
fn tools(s: &State, k: &Kit, project: &str) -> El {
    let all = Tool::PROJECT.iter().map(|tool| {
        let (tool, of) = (*tool, project.to_string());
        let key = format!("{}{}", crate::tree::TOOL, tool.slug());
        let drawn = icons::named(tool_icon(tool)).unwrap_or(&icons::FILE_TEXT);
        let row = look::tool(k, &key, drawn, tool_name(s, tool), shows_tool(s, tool));
        row.on_press(move |s: &mut State, tx: &mut Tx| {
            s.surface = None;
            go_to(s, tx, tool, &of);
        })
    });
    look::tools(k, all.collect())
}

fn parts(s: &State, k: &Kit) -> Vec<El> {
    let project = s.model.focused().unwrap_or_default();
    let team = team(s, project);
    let ids: Vec<String> = team.iter().map(|(i, _)| i.session_id.clone()).collect();
    let all: Vec<_> = team.into_iter().map(|(i, is)| mate(s, i, is)).collect();
    let mut rows = vec![
        tools(s, k, project),
        look::part(k, s.i18n.t("act-board-team")),
    ];
    if all.is_empty() {
        rows.push(tree_note(k, s.i18n.t("team-none")));
    } else {
        rows.push(look::people(k, all, |n, line| {
            let id = ids[n].clone();
            line.on_press(move |s: &mut State, tx: &mut Tx| {
                s.surface = None;
                s.send(tx.clock(), Event::Open(id.clone()));
            })
        }));
    }
    let machines = s.model.sheets.machines.shown();
    let machines = machines.map(Vec::as_slice).unwrap_or_default();
    if !machines.is_empty() {
        rows.push(look::part(k, s.i18n.t("set-machines-page")));
        rows.extend(machines.iter().map(|m| machine(s, k, m)));
    }
    rows
}

pub(super) fn column(s: &State, k: &Kit) -> El {
    look::members(k, s.i18n.t("side-tools"), parts(s, k))
        .key("team")
        .min_h(0.0)
        .scroll(ScrollSpec::default())
}
