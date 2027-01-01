//! What this window says of the machines (card MOE-1233): the names of things, and the limit a card waits for. The rules and the sentences are
//! `moe_core::machines`, the same the Host starts workers by; nothing here decides or words one.

use std::collections::HashSet;

use moe_core::machines::{Effect, Hold, Names, State as Is};
use moe_proto::{Lane, MachineWorkers};
use rune::Tx;

use crate::app::State;
use crate::board;
use crate::cards::Card;
use crate::project;
use crate::settings::{Page, form};

/// The name the Host's own computer has in the list of limits.
pub const HERE: &str = "local";

/// What the person does on the page of the machines, besides its fields.
#[derive(Debug, Default)]
pub struct Lists {
    /// The lists that are open: the tasks of a machine, and its other projects.
    pub open: HashSet<String>,
    /// The field to go to as soon as it is there.
    goes: Option<String>,
}

/// A machine as the person knows it, inside a sentence.
pub(crate) fn called(s: &State, name: &str) -> String {
    let all = || s.model.set.workers.shown().map(|w| w.machines.as_slice());
    let all = all().or_else(|| s.model.sheets.machines.shown().map(Vec::as_slice));
    let system = all.and_then(|all| all.iter().find(|m| m.machine == HERE)?.system.as_deref());
    match (name, system) {
        (HERE, Some("macos")) => s.i18n.t("machine-this-mac"),
        (HERE, _) => s.i18n.t("machine-this-computer"),
        (name, _) => {
            let given = s.first().machine_names.get(name);
            given.cloned().unwrap_or_else(|| name.to_string())
        }
    }
}

/// The name of a machine as a title.
pub(crate) fn title_of(s: &State, name: &str) -> String {
    let name = called(s, name);
    let mut all = name.chars();
    let first = all.next().map(char::to_uppercase);
    if name == called(s, HERE) {
        first.into_iter().flatten().chain(all).collect()
    } else {
        name
    }
}

fn say(s: &State, machine: &str, words: impl Fn(&Names) -> String) -> String {
    let names = Names {
        i18n: &s.i18n,
        machine: &called(s, machine),
        project: &|p| project::name(s, p),
    };
    words(&names)
}

pub(crate) fn state(s: &State, machine: &str, is: &Is) -> String {
    say(s, machine, |n| n.state(is))
}

pub(crate) fn effect(s: &State, machine: &str, is: &Effect) -> String {
    say(s, machine, |n| n.effect(is))
}

pub(crate) fn hold(s: &State, machine: &str, is: &Hold) -> String {
    say(s, machine, |n| n.hold(is))
}

/// The limit this card waits for, and the machine it would work on. `None` when it waits for none, or the Host does not say.
pub(crate) fn holds<'a>(s: &'a State, c: &Card) -> Option<(&'a MachineWorkers, Hold)> {
    let waits = c.lane == Lane::Inbox && c.queue_place.is_some() && board::starts(s, c);
    let mut all = s.model.sheets.machines.shown().filter(|_| waits)?.iter();
    let on = |m: &&MachineWorkers| {
        let here = m.projects.iter().flatten();
        here.into_iter().any(|p| p.project == c.project)
    };
    let machine = all.find(on)?;
    Some((machine, machine.load().hold(&c.project)?))
}

/// The numbers a card on the board may be held by: the lanes are drawn again when one is another.
pub(crate) fn seen(s: &State) -> Vec<[u32; 4]> {
    let all = s.model.sheets.machines.shown().into_iter().flatten();
    let of = |m: &MachineWorkers| {
        let projects = m.projects.iter().flatten();
        let projects = projects.map(|p| [p.running, p.taken, p.limit, p.waiting]);
        let own = [m.running, m.limit, 0, 0];
        std::iter::once(own).chain(projects).collect::<Vec<_>>()
    };
    all.flat_map(of).collect()
}

/// The start of the names of the fields of a limit: of a machine, and of a project.
pub(crate) fn of_machine(name: &str) -> String {
    format!("workers-{name}/")
}

pub(crate) fn of_project(project: &str) -> String {
    format!("limit-{project}/")
}

/// Goes to the limit the card waits for, where it is changed.
pub(crate) fn go_to_limit(s: &mut State, tx: &mut Tx) {
    let Some((field, project, machine)) = board::card(s).and_then(|c| {
        let (machine, hold) = holds(s, c)?;
        Some(match hold {
            Hold::Project { project, .. } => (of_project(&project), Some(project), String::new()),
            Hold::Machine { .. } => (of_machine(&machine.machine), None, machine.machine.clone()),
        })
    }) else {
        return;
    };
    match project {
        Some(project) => board::set_up(s, tx.clock(), &project),
        None => {
            form::open(s, tx.clock(), Some(Page::Devices));
            // The limit is in a part that is closed.
            let all = &mut s.settings.machines.open;
            all.insert(format!("set-limits-{machine}"));
        }
    }
    s.settings.machines.goes = Some(field);
}

/// The page that was asked for is there: the keyboard goes to its field.
pub(crate) fn follow(s: &mut State, tx: &mut Tx) -> bool {
    let project =
        s.settings.page.is_none() && s.model.board.is_some() && s.board.settings.is_some();
    if s.settings.page != Some(Page::Devices) && !project {
        s.settings.machines.goes = None;
        return false;
    }
    let set = &s.model.set;
    if set.machines.shown().is_none() || set.workers.shown().is_none() {
        return false;
    }
    let Some(field) = s.settings.machines.goes.take() else {
        return false;
    };
    let key = format!("set-in-{field}");
    tx.scroll_into_view(key.clone());
    tx.focus(key, true);
    true
}
