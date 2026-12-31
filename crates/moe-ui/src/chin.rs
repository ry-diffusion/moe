//! What runs a conversation and where: its engine, model, effort and permission mode, and the machines. What the person picks shows at once, and
//! goes back when the Host refuses it.

use std::borrow::Cow;

use moe_proto::{Command, Composer, Engine, ModelOpt};
use rune::machine::Effects;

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

impl Model {
    /// The writes to the open conversation that were not answered yet.
    fn leaving_here(&self) -> impl Iterator<Item = &Command> {
        let open = self.open.as_ref();
        let all = self.pending.iter().map(|p| &p.command);
        all.filter(move |c| crate::writes::about(c).first() == open && open.is_some())
    }

    /// What the box of the open conversation offers, with what was picked meanwhile.
    pub(crate) fn offers(&self) -> Option<Cow<'_, Composer>> {
        let mut of = Cow::Borrowed(self.about.as_ref()?);
        for command in self.leaving_here() {
            if matches!(
                command,
                Command::SetSessionModel { .. } | Command::SetPermMode { .. }
            ) {
                choose(command, of.to_mut());
            }
        }
        Some(of)
    }

    /// Something like this is on its way for the open conversation.
    pub(crate) fn is_leaving(&self, like: fn(&Command) -> bool) -> bool {
        self.leaving_here().any(like)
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
        let here = crate::writes::about(command).first() == self.open.as_ref();
        if let Some(of) = self.about.as_mut().filter(|_| here) {
            choose(command, of);
            if matches!(command, Command::WakeSession { .. }) {
                of.asleep_until = None;
            }
        }
    }

    /// The project of the open conversation, when it is one of the list.
    pub(crate) fn project_here(&self) -> Option<String> {
        let open = self.session(self.open.as_deref()?)?;
        let all = self.grouped()?;
        Some(project_of(open, Some(all))).filter(|p| all.projects.contains(p))
    }

    /// The machine the tasks of the open conversation's project run on, with what was picked meanwhile. `None`: the Host's own.
    pub(crate) fn task_machine(&self) -> Option<&str> {
        let here = self.project_here()?;
        let picked = self.pending.iter().rev().find_map(|p| match &p.command {
            Command::SetTaskPlace { project, machine } if *project == here => Some(machine),
            _ => None,
        });
        let known = || self.places.get(&here)?.load.shown();
        match picked {
            Some(machine) => machine.as_deref(),
            None => known()?.task_machine.as_deref(),
        }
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
