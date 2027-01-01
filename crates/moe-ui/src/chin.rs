//! What runs a conversation and where: its engine, model, effort and permission mode, and the machines. What the person picks shows at once, and
//! goes back when the Host refuses it.

use std::borrow::Cow;

use moe_proto::{Command, Composer, Engine, ModelOpt};
use rune::machine::Effects;

use crate::columns::Of;
use crate::model::{Effect, Model, Read};
use crate::tree::project_of;

/// Does to what the box offers what the Host will do. True when the command is one of these.
pub(crate) fn choose(cmd: &Command, of: &mut Composer) -> bool {
    match cmd {
        Command::SetSessionModel {
            agent,
            model,
            effort,
            script,
            ..
        } => {
            // A model of one engine says nothing to another.
            if let Some(agent) = agent.as_ref().filter(|a| **a != of.agent) {
                of.agent.clone_from(agent);
                (of.model, of.effort, of.script) = (None, None, None);
            }
            if script.is_some() {
                of.script = *script;
            }
            if model.is_some() {
                of.model.clone_from(model);
            }
            if effort.is_some() {
                of.effort.clone_from(effort);
            }
            true
        }
        Command::SetPermMode { mode, .. } => {
            of.perm_mode.clone_from(mode);
            true
        }
        _ => false,
    }
}

/// The engine in use, and its model: the one that was picked, or the first it lists.
pub(crate) fn in_use(of: &Composer) -> (Option<&Engine>, Option<&ModelOpt>) {
    let engine = of.engines.iter().find(|e| e.agent == of.agent);
    let models = engine.map_or(&[][..], |e| &e.models);
    let picked = models.iter().find(|m| Some(&m.id) == of.model.as_ref());
    (engine, picked.or(models.first()))
}

impl<'a> Of<'a> {
    /// The writes to it that were not answered yet.
    fn on_its_way(self) -> impl Iterator<Item = &'a Command> {
        let all = self.model().pending.iter().map(|p| &p.command);
        all.filter(move |c| crate::writes::about(c).first().map(String::as_str) == Some(self.key()))
    }

    /// What its box offers, with what was picked meanwhile.
    pub(crate) fn offers(self) -> Option<Cow<'a, Composer>> {
        let mut of = Cow::Borrowed(self.about().as_ref()?);
        for command in self.on_its_way() {
            if matches!(
                command,
                Command::SetSessionModel { .. } | Command::SetPermMode { .. }
            ) {
                choose(command, of.to_mut());
            }
        }
        Some(of)
    }

    /// Something like this is on its way for it.
    pub(crate) fn is_leaving(self, like: fn(&Command) -> bool) -> bool {
        self.on_its_way().any(like)
    }

    /// Its project, when it is one of the list.
    pub(crate) fn project(self) -> Option<String> {
        let all = self.model().grouped()?;
        Some(project_of(self.info()?, Some(all))).filter(|p| all.projects.contains(p))
    }

    /// The machine the tasks of its project run on, with what was picked meanwhile. `None`: the Host's own.
    pub(crate) fn task_machine(self) -> Option<&'a str> {
        let (m, here) = (self.model(), self.project()?);
        let picked = m.pending.iter().rev().find_map(|p| match &p.command {
            Command::SetTaskPlace { project, machine } if *project == here => Some(machine),
            _ => None,
        });
        match picked {
            Some(machine) => machine.as_deref(),
            None => m.places.get(&here)?.load.shown()?.task_machine.as_deref(),
        }
    }
}

impl Model {
    /// What the box of the open conversation offers ([`Of::offers`]).
    pub(crate) fn offers(&self) -> Option<Cow<'_, Composer>> {
        self.here()?.offers()
    }

    /// Something like this is on its way for the open conversation.
    pub(crate) fn is_leaving(&self, like: fn(&Command) -> bool) -> bool {
        self.here().is_some_and(|c| c.is_leaving(like))
    }

    /// The Host did it. What it will say of itself comes with the next read.
    pub(crate) fn chosen(&mut self, command: &Command) {
        // A computer may have another name now: at once, and not when its time comes.
        if matches!(command, Command::EditMachines { .. }) {
            self.peers_at = None;
        }
        if let Command::SetTaskPlace { project, machine } = command
            && let Some(places) = self.places.get_mut(project)
            && let Some(known) = places.load.shown_mut()
        {
            known.task_machine.clone_from(machine);
        }
        self.about(command, |m| {
            let here = crate::writes::about(command).first() == m.open.as_ref();
            if let Some(of) = m.about.as_mut().filter(|_| here) {
                choose(command, of);
                if matches!(command, Command::WakeSession { .. }) {
                    of.asleep_until = None;
                }
            }
        });
    }

    /// The project of the open conversation, when it is one of the list.
    pub(crate) fn project_here(&self) -> Option<String> {
        self.here()?.project()
    }

    pub(crate) fn look_at_places(&mut self, now: f64, again: bool) -> Effects<Effect> {
        let Some(project) = self.project_here().filter(|_| !self.cut_off()) else {
            return Effects::none();
        };
        let known = self.places.get(&project);
        let out = known.is_some_and(|f| f.load.waiting_for().is_some());
        if out || (known.is_some() && !again) {
            return Effects::none();
        }
        self.ask(now, Read::Places(project))
    }
}

#[cfg(test)]
#[path = "chin_tests.rs"]
mod tests;
