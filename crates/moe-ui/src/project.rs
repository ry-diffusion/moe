//! What can be done to a project or a group of the list: which one an action is about, what was typed for it, and the commands. The words, the
//! shortcuts and the places of these actions are in [`actions`](crate::actions), and what they look like is in `view/project.rs`.

use moe_core::code::{self, CodeRefusal};
use moe_core::sidebar_layout::LayoutRefusal;
use moe_proto::{Command, LayoutOp, SessionInfo, SidebarLayout, Slot};
use rune::{FileDialogError, FileDialogOptions, FileDialogResult, TextEdit, Tx};

use crate::app::{State, Surface};
use crate::model::{Event, Model, Read};
use crate::tree::{Row, folder, project_key, project_name, project_of, section_key};
use crate::writes::{ADD_PROJECT, EDIT_PROJECT, NEW_PROJECT, orchestrates};

/// The project or the group that what is open is about, and what was typed there so far.
#[derive(Default)]
pub(crate) struct Asked {
    pub project: Option<String>,
    /// `None` in the question for a name: the group is a new one.
    pub group: Option<usize>,
    /// Where the menu is. `None`: under its button.
    pub at: Option<(f32, f32)>,
    pub name: TextEdit,
    pub code: TextEdit,
    /// The new picture. Empty: the one the Host finds in the folder.
    pub icon: Option<String>,
}

/// Whether this is about a project or a group of the connection in use.
pub(crate) fn is_about(open: Surface) -> bool {
    of_project(open) || of_group(open) || open == Surface::Notices
}

fn of_project(open: Surface) -> bool {
    use Surface::{Branch, EditProject, Migrate, Move, Project, RemoveProject, RunsOn};
    matches!(
        open,
        Project | Move | Branch | RunsOn | EditProject | RemoveProject | Migrate
    )
}

fn of_group(open: Surface) -> bool {
    matches!(open, Surface::Group | Surface::NameGroup)
}

pub(crate) fn listed(s: &State, path: &str) -> bool {
    let all = s.model.grouped();
    all.is_some_and(|p| p.projects.iter().any(|p| p == path))
}

/// The project an action is about: the one of the menu it is in, or else the one of the row the keyboard was on, or of the open session.
pub(crate) fn project(s: &State) -> Option<String> {
    let path = if s.surface.is_some_and(of_project) {
        s.asked.project.clone()
    } else {
        let row = s.at_row.as_ref();
        let row = row.and_then(|key| s.model.rows.iter().find(|r| r.key() == *key));
        let here = row.and_then(|r| match r {
            Row::Project { path, .. } => Some(path.clone()),
            Row::Session { project, .. } => project.clone(),
            Row::Workers { project, .. }
            | Row::Tool { project, .. }
            | Row::View { project, .. }
            | Row::AllResults { project, .. } => Some(project.clone()),
            _ => None,
        });
        let open = s.model.open.as_deref().and_then(|id| s.model.session(id));
        let open = open.map(|o| project_of(o, s.model.grouped()));
        here.or(open)
            .or_else(|| s.model.focused().map(String::from))
    };
    path.filter(|p| listed(s, p))
}

/// The group an action is about: the one of its menu, or else the one of the row the keyboard was on.
pub(crate) fn group(s: &State) -> Option<usize> {
    let at = if s.surface.is_some_and(of_group) {
        s.asked.group
    } else {
        let groups = 0..layout(s).groups.len();
        let on = |i: &usize| s.at_row.as_ref() == Some(&section_key(Some(Slot::Group(*i))));
        groups.into_iter().find(on)
    };
    at.filter(|i| *i < layout(s).groups.len())
}

pub(crate) fn layout(s: &State) -> SidebarLayout {
    let layout = s.model.grouped().and_then(|p| p.layout.clone());
    layout.unwrap_or_default()
}

pub(crate) fn orchestrator<'a>(s: &'a State, project: &str) -> Option<&'a SessionInfo> {
    orchestrator_in(&s.model, project)
}

pub(crate) fn orchestrator_in<'a>(m: &'a Model, project: &str) -> Option<&'a SessionInfo> {
    let mut all = m.listed().iter();
    all.find(|i| orchestrates(i) && i.cwd == project)
}

/// The words for this project, as its row says it.
pub(crate) fn name(s: &State, project: &str) -> String {
    project_name(project, s.model.grouped())
}

fn write(s: &mut State, now: f64, command: Command) {
    s.send(now, Event::Write(command));
}

/// Opens the menu of the row keyed `key`: at this point, or under its button.
pub(crate) fn ask(s: &mut State, key: &str, at: Option<(f32, f32)>) {
    let row = s.model.rows.iter().find(|r| r.key() == key);
    // A project of the column may have no row in the list.
    let of = key.strip_prefix(crate::tree::PROJECT).map(String::from);
    let (project, group) = match row {
        None if of.as_ref().is_some_and(|p| listed(s, p)) => (of, None),
        Some(Row::Project { path, .. }) if listed(s, path) => (Some(path.clone()), None),
        Some(Row::Section {
            slot: Some(Slot::Group(i)),
            ..
        }) => (None, Some(*i)),
        _ => return,
    };
    s.surface = Some(if group.is_some() {
        Surface::Group
    } else {
        Surface::Project
    });
    (s.at_row, s.peek, s.from_keys) = (Some(key.into()), None, false);
    s.asked = Asked {
        project,
        group,
        at,
        ..Asked::default()
    };
}

/// Opens one of the sheets and dialogs about the project or the group in question, with what it has now.
pub(crate) fn show(s: &mut State, now: f64, open: Surface) {
    let about = project(s);
    let of = s.model.grouped();
    let code = about
        .as_ref()
        .and_then(|p| of?.codes.get(p).cloned())
        .unwrap_or_default();
    s.asked = Asked {
        name: TextEdit::new(about.as_deref().map(|p| name(s, p)).unwrap_or_default()),
        code: TextEdit::new(code),
        project: about.clone(),
        ..Asked::default()
    };
    match (open, about) {
        (Surface::Branch, Some(project)) => {
            s.send(now, Event::Again(Read::Branches(project)));
        }
        (Surface::Notices, _) => {
            s.send(now, Event::Again(Read::Notices));
        }
        _ => {}
    }
    s.surface = Some(open);
}

/// Asks for the name of a group: of a new one, or of the one in question.
pub(crate) fn name_group(s: &mut State, new: bool) {
    let group = group(s).filter(|_| !new);
    let was = group.map(|i| layout(s).groups[i].name.clone());
    s.asked = Asked {
        group,
        name: TextEdit::new(was.unwrap_or_default()),
        ..Asked::default()
    };
    s.surface = Some(Surface::NameGroup);
}

/// Shows the orchestrator of this project, which starts when there is none.
pub(crate) fn open(s: &mut State, now: f64, project: &str) {
    if let Some(id) = orchestrator(s, project).map(|i| i.session_id.clone()) {
        s.send(now, Event::Open(id));
        return;
    }
    let start = Command::StartOrchestrator {
        project: project.into(),
    };
    if !s.model.pending.iter().any(|p| p.command == start) {
        write(s, now, start);
    }
}

/// It stops and leaves the list; its conversation is with the archived ones.
pub(crate) fn stop(s: &mut State, now: f64) {
    let of = project(s);
    let Some(it) = of.and_then(|p| orchestrator(s, &p)) else {
        return;
    };
    let stop = Command::Stop {
        session_id: it.session_id.clone(),
        end: Some(true),
        reason: None,
        lane: None,
    };
    write(s, now, stop);
}

pub(crate) fn remove(s: &mut State, now: f64) {
    if let Some(project) = project(s) {
        s.surface = None;
        write(s, now, Command::RemoveProject { project });
    }
}

pub(crate) fn switch(s: &mut State, now: f64, branch: String) {
    let project = project(s);
    s.surface = None;
    let Some(project) = project else { return };
    let known = s.model.branches.get(&project).and_then(|b| b.load.shown());
    if known.is_some_and(|b| b.current.as_ref() == Some(&branch)) {
        return;
    }
    write(s, now, Command::SwitchBranch { project, branch });
}

/// Puts the project in question at the end of this part of the list.
pub(crate) fn put(s: &mut State, now: f64, to: Slot) {
    let project = project(s);
    s.surface = None;
    let Some(project) = project.filter(|p| layout(s).slot_of(p) != to) else {
        return;
    };
    let edit = LayoutOp::MoveProject {
        project,
        to,
        before: None,
    };
    write(s, now, Command::EditSidebar { edit });
}

/// The picked path, or what kept the system from asking.
fn picked(s: &mut State, now: f64, what: &'static str, answer: FileDialogResult) -> Option<String> {
    // shortcut: a path that is not Unicode is changed here, and the Host then says that there is no such folder. The protocol has only text.
    answered(s, now, what, answer).map(|p| p.to_string_lossy().into_owned())
}

pub(crate) fn answered<T>(
    s: &mut State,
    now: f64,
    what: &'static str,
    answer: Result<Option<T>, FileDialogError>,
) -> Option<T> {
    match answer {
        Ok(picked) => picked,
        Err(error) => {
            tracing::warn!(%error, what, "no file dialog");
            s.send(now, Event::Failed(what, error.to_string()));
            None
        }
    }
}

/// Asks for a folder to put in the list; with `start`, its orchestrator opens too.
pub(crate) fn pick_folder(s: &mut State, tx: &mut Tx, start: bool) {
    s.surface = None;
    let what = if start { NEW_PROJECT } else { ADD_PROJECT };
    if !crate::acts::may_pick(s, tx.clock(), what) {
        return;
    }
    let options = FileDialogOptions {
        title: s.i18n.t("pick-folder"),
        ..FileDialogOptions::default()
    };
    tx.open_folder(options, move |s: &mut State, answer, tx| {
        if let Some(path) = picked(s, tx.clock(), what, answer) {
            let command = if start {
                Command::NewProject { path: path.clone() }
            } else {
                Command::AddProject { path: path.clone() }
            };
            write(s, tx.clock(), command);
            // It is the last of the list, which may be out of sight.
            s.send(tx.clock(), Event::RevealProject(path.clone()));
            tx.scroll_into_view(project_key(&path));
        }
    });
}

pub(crate) fn pick_icon(s: &mut State, tx: &mut Tx) {
    if !crate::acts::may_pick(s, tx.clock(), EDIT_PROJECT) {
        return;
    }
    let images = ["png", "jpg", "jpeg", "svg", "webp", "ico", "icns"].map(String::from);
    let options = FileDialogOptions {
        title: s.i18n.t("proj-icon"),
        filters: vec![(s.i18n.t("proj-icon"), images.into())],
        ..FileDialogOptions::default()
    };
    let about = project(s);
    tx.open_file(options, move |s: &mut State, answer, tx| {
        let path = picked(s, tx.clock(), EDIT_PROJECT, answer);
        // The dialog it was picked for may be gone by now.
        if path.is_some() && s.surface == Some(Surface::EditProject) && project(s) == about {
            s.asked.icon = path;
        }
    });
}

/// Why the code typed cannot be saved.
pub(crate) fn code_refusal(s: &State) -> Option<String> {
    let project = project(s)?;
    let of = s.model.grouped()?;
    let typed = s.asked.code.text.trim();
    let was = of.codes.get(&project).map_or("", String::as_str);
    if typed == was {
        return None;
    }
    match code::normalize(typed) {
        Err(CodeRefusal::Invalid | CodeRefusal::Taken(_)) => Some(s.i18n.t("why-code-invalid")),
        Ok(code) => {
            let mut others = of.codes.iter();
            let (whose, _) = others.find(|(p, c)| **p != project && **c == code)?;
            let whose = name(s, whose);
            let said = [("code", code.into()), ("project", whose.into())];
            Some(s.i18n.ta("why-code-taken-by", &said))
        }
    }
}

/// Sends what was changed in the project's dialog, and only that.
pub(crate) fn save(s: &mut State, now: f64) {
    let Some(project) = project(s).filter(|_| code_refusal(s).is_none()) else {
        return;
    };
    let typed = s.asked.name.text.trim().to_string();
    // The folder's own name is the one it has when none was given.
    let to = if typed == folder(&project) {
        String::new()
    } else {
        typed.clone()
    };
    let new_name = (typed != name(s, &project)).then_some(to);
    let codes = s.model.grouped().map(|p| &p.codes);
    let was = codes.and_then(|c| c.get(&project)).cloned();
    let new_code = code::normalize(&s.asked.code.text).ok();
    let edit = Command::EditProject {
        name: new_name,
        icon: s.asked.icon.take(),
        code: new_code.filter(|c| was.as_ref() != Some(c)),
        project,
    };
    s.surface = None;
    let nothing = matches!(
        &edit,
        Command::EditProject {
            name: None,
            icon: None,
            code: None,
            ..
        }
    );
    if !nothing {
        write(s, now, edit);
    }
}

fn naming(s: &State) -> LayoutOp {
    let name = s.asked.name.text.trim().to_string();
    match s.asked.group {
        Some(i) => LayoutOp::RenameGroup(i, name),
        None => LayoutOp::CreateGroup(name),
    }
}

/// Why the group cannot have the name typed.
pub(crate) fn name_refusal(s: &State) -> Option<LayoutRefusal> {
    naming(s).refusal(&layout(s))
}

pub(crate) fn save_group(s: &mut State, now: f64) {
    if name_refusal(s).is_some() {
        return;
    }
    let edit = naming(s);
    s.surface = None;
    let same =
        matches!(&edit, LayoutOp::RenameGroup(i, name) if layout(s).groups[*i].name == *name);
    if !same {
        write(s, now, Command::EditSidebar { edit });
    }
}

pub(crate) fn can_go(s: &State, down: bool) -> bool {
    let last = layout(s).groups.len();
    group(s).is_some_and(|i| if down { i + 1 < last } else { i > 0 })
}

pub(crate) fn move_group(s: &mut State, now: f64, down: bool) {
    let Some(i) = group(s).filter(|_| can_go(s, down)) else {
        return;
    };
    let edit = LayoutOp::MoveGroup(i, if down { 1 } else { -1 });
    follow(s, &edit);
    write(s, now, Command::EditSidebar { edit });
}

/// A group has the key of its place, so the keyboard goes along with it by the new one.
pub(crate) fn follow(s: &mut State, edit: &LayoutOp) {
    if let LayoutOp::MoveGroup(i, by) = edit
        && let Some(to) = i.checked_add_signed(*by)
    {
        s.at_row = Some(section_key(Some(Slot::Group(to))));
    }
}

/// Its projects stay in the list, under no group.
pub(crate) fn delete_group(s: &mut State, now: f64) {
    if let Some(i) = group(s) {
        let edit = LayoutOp::DeleteGroup(i);
        write(s, now, Command::EditSidebar { edit });
    }
}

/// The part that has the focus again when a sheet or a dialog closes.
pub(crate) fn back_to(s: &State) -> String {
    let project = s.asked.project.as_deref().map(project_key);
    let part = if s.surface == Some(Surface::Notices) {
        "more"
    } else {
        "new"
    };
    let group = s.asked.group.map(|i| section_key(Some(Slot::Group(i))));
    project.or(group).unwrap_or(part.into())
}
