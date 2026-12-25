//! What a person does with the tasks: the runs of the open conversation and the tasks its project has.

use moe_core::tasks::view::TaskItem;
use moe_proto::{Command, ProjectTask};
use rune::{TextEdit, Tx};

use crate::acts;
use crate::app::{State, Surface};
use crate::model::Event;

#[derive(Default)]
pub struct Form {
    /// The run whose end of the log shows under it.
    pub(crate) open: Option<String>,
    pub(crate) done_closed: bool,
    /// The task that is about to run, and the words that go with it.
    pub(crate) picked: Option<String>,
    pub(crate) args: TextEdit,
    /// The file of the tasks as it is being changed.
    pub(crate) file: Option<TextEdit>,
    /// The subagent whose steps show in the activity, and whether the ones after the first few do.
    pub(crate) sub: Option<String>,
    pub(crate) all_subs: bool,
}

/// The runs of the conversation: the ones that go on, or the ones that ended.
pub(crate) fn runs(s: &State, ended: bool) -> Vec<&TaskItem> {
    let all = s.model.tasks.shown().into_iter().flat_map(|t| &t.mine);
    all.filter(|t| t.state.ended() == ended).collect()
}

pub(crate) fn of_project(s: &State) -> &[ProjectTask] {
    s.model.panes.tasks.shown().map_or(&[], |t| &t.tasks)
}

/// Opens or closes the end of the log of a run.
pub(crate) fn toggle(s: &mut State, now: f64, run: String) {
    s.tasks.open = (s.tasks.open.as_ref() != Some(&run)).then_some(run);
    let open = s.tasks.open.clone();
    s.send(now, Event::Output(open));
}

pub(crate) fn cancel(s: &mut State, now: f64, run: String) {
    if let Some(open) = s.model.open.clone() {
        s.send(now, Event::Write(acts::cancel_command(open, run)));
    }
}

/// Chooses a task to run, or gives it up.
pub(crate) fn pick(s: &mut State, tx: &mut Tx, name: &str) {
    let on = s.tasks.picked.as_deref() == Some(name);
    s.tasks.picked = (!on).then(|| name.to_string());
    s.tasks.args.replace_text("");
    if !on {
        tx.focus_when_shown(ARGS_FIELD, true);
    }
}

pub(crate) const ARGS_FIELD: &str = "task-args";
pub(crate) const FILE_FIELD: &str = "tasks-file";

fn picked(s: &State) -> Option<&ProjectTask> {
    let name = s.tasks.picked.as_deref()?;
    of_project(s).iter().find(|t| t.name == name)
}

/// Runs the picked task. One that asks for a yes (a deploy) asks first.
pub(crate) fn run(s: &mut State, tx: &mut Tx) {
    match picked(s).map(|t| t.confirm) {
        Some(true) => s.surface = Some(Surface::RunTask),
        Some(false) => start(s, tx, false),
        None => {}
    }
}

pub(crate) fn run_approved(s: &mut State, tx: &mut Tx) {
    s.surface = None;
    start(s, tx, true);
}

fn start(s: &mut State, tx: &mut Tx, approved: bool) {
    let (Some(session_id), Some(name)) = (s.model.open.clone(), s.tasks.picked.take()) else {
        return;
    };
    let args = s.tasks.args.text.trim().to_string();
    let run = Command::RunTask {
        session_id,
        name,
        args,
        on: None,
        approved,
    };
    s.send(tx.clock(), Event::Write(run));
}

/// Opens the file of the tasks to be changed.
pub(crate) fn edit(s: &mut State, tx: &mut Tx) {
    if let Some(t) = s.model.panes.tasks.shown() {
        s.tasks.file = Some(TextEdit::new(t.text.clone()));
        tx.focus_when_shown(FILE_FIELD, true);
    }
}

/// What is wrong with the file as it is written.
pub(crate) fn wrong(s: &State) -> Option<String> {
    let text = &s.tasks.file.as_ref()?.text;
    let parsed = moe_core::tasks::TasksFile::parse(text);
    parsed.err().map(|e| e.to_string())
}

/// Sends the file. It stays open until the Host has it, so nothing that was written is lost.
pub(crate) fn save(s: &mut State, tx: &mut Tx) {
    let project = s.model.panes.need.tasks.clone();
    if let (Some(project), Some(file), None) = (project, &s.tasks.file, wrong(s)) {
        let text = file.text.clone();
        s.send(
            tx.clock(),
            Event::Write(Command::SetProjectTasks { project, text }),
        );
    }
}

pub(crate) fn saved(s: &mut State, text: &str) {
    s.tasks.file.take_if(|f| f.text == text);
}
