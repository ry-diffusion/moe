//! An app made from an idea (R5 of the actions map): the idea, the plan, the yes, and the steps only the person can do outside Moe. The Host
//! decides all of it; this is what the window keeps and the commands. The screen is `view/create.rs`.

use std::collections::HashSet;

use base64::Engine as _;
use moe_proto::{Command, ProjectCreated, ProjectPlan, ProjectSetup, ProjectStep};
use rune::machine::{Attempt, Effects};
use rune::{FileDialogOptions, TextEdit, Tx};

use crate::app::State;
use crate::load::LoadError;
use crate::model::{Effect, Event, Fetch, Model, Patience, Read, SETUP_AFTER};

/// What is kept while the person goes to look at something else and comes back.
#[derive(Debug, Default)]
pub struct Create {
    /// The screen is in the place of the conversation.
    pub shown: bool,
    /// Where the project goes. `None`: where the last one went, which only the Host knows.
    pub parent: Option<String>,
    pub plan: Fetch<ProjectPlan>,
    /// The idea the plan was made of.
    pub of: String,
    /// What was made, after which only its steps are left.
    pub done: Option<ProjectCreated>,
    pub setup: Fetch<ProjectSetup>,
    pub(crate) setup_at: Option<f64>,
    /// The command of a step that Moe runs for the person, in a tab of the terminal of the project's orchestrator.
    pub run: Option<Run>,
    /// The steps the person said they did: Moe cannot see them.
    pub confirmed: HashSet<String>,
    /// The steps of the last app were left, so what was typed for it goes too.
    pub(crate) over: bool,
}

#[derive(Debug)]
pub struct Run {
    pub step: String,
    command: String,
    /// The tab it was typed in, once the Host opened it.
    pub tab: Option<String>,
}

/// What the person typed.
#[derive(Default)]
pub struct Form {
    pub idea: TextEdit,
    /// The command of this step was just copied.
    pub copied: Option<String>,
}

impl Create {
    /// Whether this step still waits for the person.
    pub fn left(&self, step: &ProjectStep) -> bool {
        step.state != "done" && !self.confirmed.contains(&step.step)
    }

    /// Looked at again while there is something Moe can still see happen.
    pub(crate) fn waits(&self) -> bool {
        let steps = self.setup.load.shown();
        self.shown && steps.is_some_and(|s| s.steps.iter().any(|s| self.left(s)))
    }
}

pub(crate) fn open(s: &mut State, tx: &mut Tx) {
    s.surface = None;
    s.send(tx.clock(), Event::Create);
    if std::mem::take(&mut s.model.create.over) {
        s.create = Form::default();
    }
}

/// Fills the box with the start of a sentence for the person to finish.
pub(crate) fn example(s: &mut State, tx: &mut Tx, key: &str) {
    let words = format!("{} ", s.i18n.t(key));
    let end = words.len();
    s.create.idea.replace_text(words);
    s.create.idea.set_caret(end);
    tx.focus("idea", true);
}

pub(crate) fn planning(s: &State) -> bool {
    !s.model.create.plan.load.is_idle()
}

pub(crate) fn making(s: &State) -> bool {
    let mut all = s.model.pending.iter();
    all.any(|p| matches!(p.command, Command::CreateProject { .. }))
}

/// Nothing is written: this only asks what would be.
pub(crate) fn see_plan(s: &mut State, tx: &mut Tx) {
    let idea = s.create.idea.text.trim().to_string();
    if idea.is_empty() {
        return;
    }
    let parent = s.model.create.parent.clone();
    s.send(tx.clock(), Event::Again(Read::Plan(idea, parent)));
}

/// The person said yes to the plan on the screen.
pub(crate) fn confirm(s: &mut State, tx: &mut Tx) {
    if making(s) {
        return;
    }
    let c = &s.model.create;
    let Some(plan) = c.plan.load.shown() else {
        return;
    };
    let command = Command::CreateProject {
        idea: c.of.clone(),
        parent: plan.parent.clone(),
        name: plan.name.clone(),
    };
    s.send(tx.clock(), Event::Write(command));
}

pub(crate) fn change_folder(s: &mut State, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: s.i18n.t("pick-folder"),
        ..FileDialogOptions::default()
    };
    tx.open_folder(options, |s: &mut State, answer, tx| {
        let what = crate::writes::NEW_PROJECT;
        let Some(path) = crate::project::answered(s, tx.clock(), what, answer) else {
            return;
        };
        let path = path.to_string_lossy().into_owned();
        s.send(tx.clock(), Event::CreateIn(path));
    });
}

/// The shell is asked for; the command is typed in it when it comes.
pub(crate) fn run(s: &mut State, tx: &mut Tx, step: &str, command: String) {
    let Some(made) = s.model.create.done.as_ref() else {
        return;
    };
    let session_id = Some(made.session_id.clone());
    s.model.create.run = Some(Run {
        step: step.into(),
        command: command.clone(),
        tab: None,
    });
    let open = Command::TermOpen {
        session_id,
        cwd: None,
        title: Some(command),
    };
    s.send(tx.clock(), Event::Write(open));
}

/// Ctrl-C in the tab the command runs in.
pub(crate) fn stop(s: &mut State, tx: &mut Tx) {
    if let Some(tab) = s.model.create.run.take().and_then(|r| r.tab) {
        s.send(tx.clock(), Event::Write(typed(tab, b"\x03")));
    }
}

/// Its tab was asked for and did not come yet.
pub(crate) fn starting(s: &State) -> bool {
    let opens = |p: &crate::writes::Pending| matches!(p.command, Command::TermOpen { .. });
    s.model.create.run.as_ref().is_some_and(|r| r.tab.is_none())
        && s.model.pending.iter().any(opens)
}

fn typed(tab: String, bytes: &[u8]) -> Command {
    Command::TermInput {
        tab,
        data: base64::engine::general_purpose::STANDARD.encode(bytes),
    }
}

pub(crate) fn copy(s: &mut State, tx: &mut Tx, step: &str, command: String) {
    s.create.copied = Some(step.to_string());
    tx.copy(command);
}

impl Model {
    pub(crate) fn show_create(&mut self) -> Effects<Effect> {
        self.put_away();
        self.create.shown = true;
        // Its steps may have been done while it was away.
        if self.create.done.is_some() {
            self.create.setup_at = Some(0.0);
        }
        Effects::one(Effect::Redraw)
    }

    /// Something else takes its place. Once an app was made and its steps were on screen, the next visit starts from an empty idea, as today.
    pub(crate) fn leave_create(&mut self) {
        if self.create.shown && self.create.done.is_some() {
            self.create = Create {
                over: true,
                ..Create::default()
            };
        }
        self.create.shown = false;
    }

    pub(crate) fn begin_plan(&mut self, idea: &str, attempt: Attempt, now: f64) {
        // The plan of other words is not shown under these.
        if self.create.of != idea {
            self.create.plan = Fetch::default();
            self.create.of = idea.into();
        }
        self.create.plan.begin(attempt, now, Patience::Quiet);
    }

    pub(crate) fn create_in(&mut self, now: f64, parent: String) -> Effects<Effect> {
        self.create.parent = Some(parent.clone());
        let mut effects = Effects::one(Effect::Redraw);
        if !self.create.plan.load.is_idle() {
            let idea = self.create.of.clone();
            effects.extend(self.ask(now, Read::Plan(idea, Some(parent))));
        }
        effects
    }

    pub(crate) fn created(&mut self, now: f64, made: ProjectCreated) -> Effects<Effect> {
        let project = made.project.clone();
        self.create.done = Some(made);
        self.create.plan = Fetch::default();
        self.create.confirmed.clear();
        self.create.run = None;
        let mut effects = self.ask(now, Read::Projects);
        effects.extend(self.ask(now, Read::Setup(project)));
        effects
    }

    /// The tab of the step that runs came: its command is typed there.
    pub(crate) fn step_opened(&mut self, title: Option<&str>, tab: &str) -> Option<Command> {
        let run = self.create.run.as_mut()?;
        if run.tab.is_some() || title != Some(run.command.as_str()) {
            return None;
        }
        run.tab = Some(tab.into());
        Some(typed(tab.into(), format!("{}\r", run.command).as_bytes()))
    }

    pub(crate) fn begin_setup(&mut self, attempt: Attempt, now: f64) {
        self.create.setup_at = None;
        self.create.setup.begin(attempt, now, Patience::Quiet);
    }

    pub(crate) fn setup_came(
        &mut self,
        now: f64,
        attempt: Attempt,
        setup: Result<ProjectSetup, LoadError>,
    ) -> bool {
        if !self.create.setup.load.finish(attempt, setup) {
            return false;
        }
        if self.create.setup.load.error().is_none() && self.create.waits() {
            self.create.setup_at = Some(now + SETUP_AFTER);
        }
        true
    }

    /// When the steps are looked at again, while the screen shows some that are left.
    fn setup_next(&self) -> Option<f64> {
        let waiting = self.create.setup.load.waiting_for().is_some();
        self.create
            .setup_at
            .filter(|_| self.create.shown && !waiting && !self.cut_off())
    }

    pub(crate) fn ask_setup(&mut self, now: f64) -> Effects<Effect> {
        let due = self.setup_next().is_some_and(|at| now >= at);
        match self.create.done.as_ref().map(|d| d.project.clone()) {
            Some(project) if due => self.ask(now, Read::Setup(project)),
            _ => Effects::none(),
        }
    }

    pub(crate) fn create_due(&self) -> Option<f64> {
        let waits = [self.create.plan.due(), self.create.setup.due()];
        waits
            .into_iter()
            .chain([self.setup_next()])
            .flatten()
            .min_by(f64::total_cmp)
    }

    /// What of these was lost with the connection is asked for again.
    pub(crate) fn relink_group_and_create(&mut self, now: f64) -> Effects<Effect> {
        let mut effects = Effects::none();
        let members = self.chat.members.as_ref();
        if members.is_some_and(|(_, f)| f.load.is_offline()) {
            self.chat.members_at = Some(now);
        }
        if self.chat.bots.load.is_offline() {
            effects.extend(self.ask(now, Read::Bots));
        }
        if self.create.plan.load.is_offline() {
            let (idea, parent) = (self.create.of.clone(), self.create.parent.clone());
            effects.extend(self.ask(now, Read::Plan(idea, parent)));
        }
        if self.create.setup.load.is_offline() {
            self.create.setup_at = Some(now);
        }
        effects
    }
}
