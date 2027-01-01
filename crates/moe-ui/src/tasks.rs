//! What a person does with the tasks: the runs of the open conversation and the tasks its project has.

use std::collections::HashMap;

use moe_core::tasks::view::TaskItem;
use moe_proto::{Command, ProjectTask};
use rune::{TextEdit, Tx};

use crate::acts;
use crate::app::{State, Surface};
use crate::model::Event;

/// The file of the tasks of a project as it is being changed.
#[derive(Default)]
pub(crate) struct Draft {
    pub(crate) text: TextEdit,
    /// What the project had when the writing began.
    pub(crate) was: String,
}

#[derive(Default)]
pub struct Form {
    /// The run whose end of the log shows under it.
    pub(crate) open: Option<String>,
    pub(crate) done_closed: bool,
    /// The task that is about to run, and the words that go with it.
    pub(crate) picked: Option<String>,
    pub(crate) args: TextEdit,
    /// The files being changed, by project: another conversation does not throw away what was written.
    pub(crate) files: HashMap<String, Draft>,
    /// The subagent whose steps show in the activity, and whether the ones after the first few do.
    pub(crate) sub: Option<String>,
    pub(crate) all_subs: bool,
}

impl Form {
    /// What is open in it is of the tab it is in. The files that are being changed are of their projects.
    pub(crate) fn trade(&mut self, other: &mut Self) {
        use std::mem::swap;
        swap(&mut self.open, &mut other.open);
        swap(&mut self.done_closed, &mut other.done_closed);
        swap(&mut self.picked, &mut other.picked);
        swap(&mut self.args, &mut other.args);
        swap(&mut self.sub, &mut other.sub);
        swap(&mut self.all_subs, &mut other.all_subs);
    }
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

/// The file of the project of the open conversation, while it is being changed.
pub(crate) fn draft(s: &State) -> Option<&Draft> {
    s.tasks.files.get(&s.model.project_here()?)
}

pub(crate) fn draft_mut(s: &mut State) -> &mut Draft {
    let project = s.model.project_here().unwrap_or_default();
    s.tasks.files.entry(project).or_default()
}

pub(crate) fn close(s: &mut State) {
    if let Some(project) = s.model.project_here() {
        s.tasks.files.remove(&project);
    }
}

/// Opens the file of the tasks to be changed. It is read again as well: somebody else may have written it since.
pub(crate) fn edit(s: &mut State, tx: &mut Tx) {
    if let Some(was) = s.model.panes.tasks.shown().map(|t| t.text.clone()) {
        let text = TextEdit::new(was.clone());
        *draft_mut(s) = Draft { text, was };
        s.model.panes.look_at_tasks(tx.clock());
        tx.focus_when_shown(FILE_FIELD, true);
    }
}

/// What the project has now, when somebody else wrote it since the writing began here.
fn theirs(s: &State) -> Option<&str> {
    let (d, now) = (draft(s)?, &s.model.panes.tasks.shown()?.text);
    (d.was != *now && d.text.text != *now).then_some(now)
}

/// Somebody else changed the file, and so did the person here.
pub(crate) fn differs(s: &State) -> bool {
    theirs(s).is_some() && draft(s).is_some_and(|d| d.text.text != d.was)
}

/// Leaves what was written for what the project has now.
pub(crate) fn take_theirs(s: &mut State) {
    if let Some(now) = theirs(s).map(str::to_string) {
        *draft_mut(s) = Draft {
            text: TextEdit::new(now.clone()),
            was: now,
        };
    }
}

/// A file that was opened and not touched is the one the project has now.
pub(crate) fn follow(s: &mut State) -> bool {
    let old = theirs(s).is_some() && !differs(s);
    if old {
        take_theirs(s);
    }
    old
}

/// What is wrong with the file as it is written.
pub(crate) fn wrong(s: &State) -> Option<String> {
    let text = &draft(s)?.text.text;
    let parsed = moe_core::tasks::TasksFile::parse(text);
    parsed.err().map(|e| e.to_string())
}

/// Sends the file. It stays open until the Host has it, so nothing that was written is lost.
pub(crate) fn save(s: &mut State, tx: &mut Tx) {
    let project = s.model.panes.need.tasks.clone();
    if let (Some(project), Some(file), None) = (project, draft(s), wrong(s)) {
        let text = file.text.text.clone();
        s.send(
            tx.clock(),
            Event::Write(Command::SetProjectTasks { project, text }),
        );
    }
}

/// The Host has this text: the file closes, unless more was written since.
pub(crate) fn saved(s: &mut State, project: &str, text: &str) {
    let Some(d) = s.tasks.files.get_mut(project) else {
        return;
    };
    if d.text.text == text {
        s.tasks.files.remove(project);
        return;
    }
    d.was = text.into();
    if s.model.project_here().as_deref() == Some(project)
        && let Some(t) = s.model.panes.tasks.load.shown_mut()
    {
        t.text = text.into();
    }
}
