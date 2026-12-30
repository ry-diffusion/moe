//! What can be done to a session: which one an action is about, the selection of several, and the commands. The words, the shortcuts and the
//! places of these actions are in [`actions`](crate::actions), and what they look like is in `view/session.rs`.

use moe_proto::{Command, SessionInfo};
use rune::{TextEdit, Tx};

use crate::app::{State, Surface};
use crate::model::Event;
use crate::tree::{Row, in_chats, project_of};
use crate::writes;

/// The selected sessions that are still in the list.
pub(crate) fn picked(s: &State) -> Vec<&SessionInfo> {
    these(s, &s.picked)
}

fn these<'a>(s: &'a State, ids: &[String]) -> Vec<&'a SessionInfo> {
    ids.iter().filter_map(|id| s.model.session(id)).collect()
}

/// The sessions an action is about: the ones of the menu it is in, or else the selected ones, or else the open one.
pub(crate) fn subject(s: &State) -> Vec<&SessionInfo> {
    let open = || these(s, s.model.open.as_slice());
    match s.surface {
        Some(Surface::Row | Surface::Delete | Surface::Replace) => these(s, &s.about),
        Some(Surface::Talk) => open(),
        _ if picked(s).is_empty() => open(),
        _ => picked(s),
    }
}

pub(crate) fn ids(s: &State) -> Vec<String> {
    subject(s).iter().map(|i| i.session_id.clone()).collect()
}

/// The session the action is about, when it is about one.
pub(crate) fn one(s: &State) -> Option<String> {
    let mut ids = ids(s);
    ids.pop().filter(|_| ids.is_empty())
}

fn write(s: &mut State, tx: &Tx, command: Command) {
    s.send(tx.clock(), Event::Write(command));
}

pub(crate) fn write_one(s: &mut State, tx: &Tx, command: fn(String) -> Command) {
    if let Some(id) = one(s) {
        write(s, tx, command(id));
    }
}

/// Starts a conversation in this project, or where the open one is.
pub(crate) fn start(s: &mut State, tx: &Tx, project: Option<String>) {
    // Never where a conversation about no project is: those are not started any more (ADR 0198).
    let open = s.model.open.as_deref().and_then(|id| s.model.session(id));
    let near = open.filter(|o| !in_chats(o));
    let cwd = near.map(|i| project_of(i, s.model.grouped()));
    let cwd = cwd.or_else(|| s.model.focused().map(String::from));
    let new = Command::NewSession {
        title: None,
        prompt: None,
        agent: None,
        // With no folder the Host starts it in its own.
        cwd: project.or(cwd).unwrap_or_default(),
        model: None,
        effort: None,
        perm_mode: None,
    };
    write(s, tx, new);
}

/// The title of the bar becomes a field, so the session has to be the open one.
pub(crate) fn rename(s: &mut State, tx: &mut Tx) {
    let Some(id) = one(s) else { return };
    s.send(tx.clock(), Event::Open(id.clone()));
    let title = s.model.session(&id).map(|i| i.title.clone());
    s.renaming = Some((id, TextEdit::new(title.unwrap_or_default())));
    // The menu or the search it came from gives the focus back first.
    tx.focus_when_shown("rename", true);
}

/// The end of a rename. The title stays as it was when the new one is empty.
pub(crate) fn renamed(s: &mut State, tx: &Tx, keep: bool) {
    let Some((session_id, edit)) = s.renaming.take() else {
        return;
    };
    let title = edit.text.trim().to_string();
    let same = s
        .model
        .session(&session_id)
        .is_none_or(|i| i.title == title);
    if keep && !title.is_empty() && !same {
        write(s, tx, Command::RenameSession { session_id, title });
    }
}

pub(crate) fn archive(s: &mut State, tx: &mut Tx) {
    let ids = ids(s);
    s.picked.retain(|id| !ids.contains(id));
    if let Some(archive) = writes::archive(ids) {
        write(s, tx, archive);
    }
}

/// What the question before it says yes to.
pub(crate) fn delete(s: &mut State, tx: &Tx) {
    let session_ids = ids(s);
    s.surface = None;
    s.picked.retain(|id| !session_ids.contains(id));
    write(s, tx, Command::DeleteSessions { session_ids });
}

/// The orchestrator that would leave for this session to take its place.
pub(crate) fn rival(s: &State) -> Option<&SessionInfo> {
    writes::orchestrator(subject(s).first()?, s.model.listed())
}

pub(crate) fn promote(s: &mut State, tx: &mut Tx) {
    if s.surface != Some(Surface::Replace) && rival(s).is_some() {
        s.about = ids(s);
        s.surface = Some(Surface::Replace);
        return;
    }
    let replace = s.surface == Some(Surface::Replace);
    if let Some(session_id) = one(s) {
        let promote = Command::PromoteOrchestrator {
            session_id,
            replace,
        };
        write(s, tx, promote);
    }
}

/// What the question before it says yes to.
pub(crate) fn replace(s: &mut State, tx: &mut Tx) {
    promote(s, tx);
    s.surface = None;
}

/// The Host asks before this change stops something. With another conversation or another question on screen by now, it is only told.
pub(crate) fn would_stop(s: &mut State, now: f64, command: Command, what: String) {
    let here = writes::about(&command).first() == s.model.open.as_ref();
    if here && s.surface.is_none() {
        s.stops = Some((command, what));
        s.surface = Some(Surface::Stops);
    } else {
        let why = s.i18n.t("why-in-background");
        s.send(now, Event::Failed("write-script", why));
    }
}

/// What the question before it says yes to.
pub(crate) fn stop_and_change(s: &mut State, tx: &mut Tx) {
    s.surface = None;
    if let Some((mut command, _)) = s.stops.clone() {
        if let Command::SetSessionModel { stop, .. } = &mut command {
            *stop = true;
        }
        write(s, tx, command);
    }
}

pub(crate) fn open_folder(s: &mut State, tx: &Tx, app: Option<String>) {
    if let Some(session_id) = s.model.open.clone() {
        write(s, tx, Command::OpenFolder { session_id, app });
    }
}

/// Cmd or Ctrl and a click: in the selection, or out of it. The first one takes the open session along.
pub(crate) fn pick(s: &mut State, id: &str) {
    let open = s.model.open.clone().filter(|open| open != id);
    if s.picked.is_empty()
        && let Some(open) = open.filter(|open| rows(s).contains(open))
    {
        s.picked.push(open);
    }
    if s.picked.iter().any(|p| p == id) {
        s.picked.retain(|p| p != id);
    } else {
        s.picked.push(id.to_string());
    }
    s.anchor = Some(id.to_string());
}

/// Shift and a click: everything from the last one to this.
pub(crate) fn pick_to(s: &mut State, id: &str) {
    let rows = rows(s);
    let at = |id: &String| rows.iter().position(|r| r == id);
    let from = s.anchor.as_ref().or(s.model.open.as_ref()).and_then(at);
    let to = at(&id.to_string());
    let (Some(from), Some(to)) = (from.or(to), to) else {
        return;
    };
    s.anchor = Some(rows[from].clone());
    s.picked = rows[from.min(to)..=from.max(to)].to_vec();
}

/// The sessions on the rows of the list, from the top.
fn rows(s: &State) -> Vec<String> {
    let id = |r: &Row| match r {
        Row::Session { id, .. } => Some(id.clone()),
        _ => None,
    };
    s.model.rows.iter().filter_map(id).collect()
}

/// The menu of a row, at this point: about all the selected ones when it is one of them.
pub(crate) fn ask(s: &mut State, id: &str, at: (f32, f32)) {
    let of_many = s.picked.len() > 1 && s.picked.iter().any(|p| p == id);
    s.about = if of_many {
        s.picked.clone()
    } else {
        vec![id.to_string()]
    };
    (s.menu_at, s.peek, s.from_keys) = (at, None, false);
    s.surface = Some(Surface::Row);
}
