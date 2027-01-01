//! The artifacts of a conversation on screen, and the one its pane shows (`moe-ui`, `artifacts.rs`).

use moe_core::Artifact;
use moe_core::artifact::Plan;
use moe_core::tiles::Pane;
use moe_kit::PANE_SHARE;
use moe_proto::{Command, Item};
use rune::TextEdit;

use crate::app::State;
use crate::model::Event;
use crate::panel;

/// Each with its place among the items, in the order they were made. One an older Host only names is left out: there is nothing to show of it.
pub fn all(s: &State) -> Vec<(usize, &Artifact)> {
    all_in(s, here(s))
}

/// The open conversation.
fn here(s: &State) -> &str {
    s.model.open.as_deref().unwrap_or_default()
}

/// The same of the conversation of this column.
pub(crate) fn all_in<'a>(s: &'a State, key: &str) -> Vec<(usize, &'a Artifact)> {
    let talk = s.model.conversations.get(key);
    let talk = talk.and_then(|f| f.load.shown());
    let Some(talk) = talk else { return Vec::new() };
    let window = talk.window();
    let items = (0..window.len()).filter_map(|at| match window.get(at)? {
        Item::Artifact { id, version, .. } => Some((at, talk.artifact(id, *version)?)),
        _ => None,
    });
    items.collect()
}

/// The one the pane shows: what was chosen, in the version that was or in its newest, or else the last one made.
pub fn shown(s: &State) -> Option<(usize, &Artifact)> {
    shown_in(s, here(s))
}

pub(crate) fn shown_in<'a>(s: &'a State, key: &str) -> Option<(usize, &'a Artifact)> {
    let all = all_in(s, key);
    let chosen = panel::layout_of(s, key).and_then(|l| l.artifact.as_ref());
    let chosen = chosen.and_then(|(id, version)| {
        let mut newest = all.iter().rev().filter(|(_, a)| a.id == *id);
        newest.find(|(_, a)| version.is_none_or(|v| v == a.version))
    });
    chosen.or(all.last()).copied()
}

/// The newest of each, the last one made first: what can be switched to.
pub fn newest(s: &State) -> Vec<&Artifact> {
    newest_in(s, here(s))
}

pub(crate) fn newest_in<'a>(s: &'a State, key: &str) -> Vec<&'a Artifact> {
    let mut out: Vec<&Artifact> = Vec::new();
    for (_, a) in all_in(s, key).into_iter().rev() {
        if !out.iter().any(|b| b.id == a.id) {
            out.push(a);
        }
    }
    out
}

/// The versions of the one on screen, the newest first.
pub fn versions(s: &State) -> Vec<u32> {
    versions_in(s, here(s))
}

pub(crate) fn versions_in(s: &State, key: &str) -> Vec<u32> {
    let Some((_, now)) = shown_in(s, key) else {
        return Vec::new();
    };
    let mut out: Vec<u32> = Vec::new();
    for (_, a) in all_in(s, key)
        .into_iter()
        .rev()
        .filter(|(_, a)| a.id == now.id)
    {
        if !out.contains(&a.version) {
            out.push(a.version);
        }
    }
    out
}

/// The plan the artifact at this place is, when it is one.
pub(crate) fn plan_in<'a>(s: &'a State, key: &str, at: usize) -> Option<&'a Plan> {
    let f = s.model.conversations.get(key)?;
    match f.load.shown()?.window().get(at)? {
        Item::Artifact { plan, .. } => plan.as_ref(),
        _ => None,
    }
}

/// The person answers the plan on screen in the column of this conversation. What they wrote goes with it, and stays in the field until the Host took the answer.
pub(crate) fn settle(s: &mut State, now: f64, key: &str, go: bool) {
    let Some((index, id, title)) =
        shown_in(s, key).map(|(at, a)| (at, a.id.clone(), a.title.clone()))
    else {
        return;
    };
    if s.model.cut_off() {
        return;
    }
    let session_id = key.to_string();
    let words = note(s, key, &id).map(|n| n.text.trim().to_string());
    let words = words.unwrap_or_default();
    let said = match (go, words.is_empty()) {
        (true, true) => "art-plan-start-said",
        (true, false) => "art-plan-start-with",
        (false, true) => "art-plan-no-said",
        (false, false) => "art-plan-no-with",
    };
    let args = [("title", title.into()), ("note", words.into())];
    let message = s.i18n.ta(said, &args);
    s.inside.answering.insert(session_id.clone(), id);
    let command = Command::AnswerPlan {
        session_id,
        index,
        go,
        message,
    };
    s.send(now, Event::Write(command));
}

/// The last plan of this conversation has no answer.
pub(crate) fn plan_waits(s: &State, key: &str) -> bool {
    let all = all_in(s, key);
    let last = all.iter().rev().find_map(|(at, _)| plan_in(s, key, *at));
    last.is_some_and(|p| p.answer.is_none())
}

/// Before each frame. A plan that waits comes beside the conversation by itself, once for each version: one that was closed stays closed, it
/// does not take the place of another artifact that was opened to be read, and with no room beside the conversation it does not cover it.
/// Beside one that is not the active column it comes without making it so, and the keyboard stays where it is.
pub(crate) fn follow(s: &mut State) -> bool {
    let open = s.model.open.clone();
    let others = s.model.beside_open().into_iter();
    let all: Vec<String> = open.into_iter().chain(others).collect();
    let mut changed = false;
    for key in &all {
        changed |= follow_in(s, key);
    }
    changed
}

fn follow_in(s: &mut State, key: &str) -> bool {
    let active = s.model.open.as_deref() == Some(key);
    let all = all_in(s, key);
    let last = all.iter().rev().find_map(|(at, a)| {
        let plan = plan_in(s, key, *at)?;
        Some((a.id.clone(), a.version, plan.answer.is_some()))
    });
    let Some((id, version, answered)) = last else {
        return false;
    };
    if answered {
        let mine = s.inside.answering.get(key) == Some(&id);
        if mine {
            s.inside.answering.remove(key);
            s.inside.notes.retain(|of, n| of != key || n.0 != id);
        }
        return mine;
    }
    let of = (key.to_string(), id.clone(), version);
    if s.inside.brought.contains(&of)
        || !s.beside_fits.borrow().contains(key)
        || active && s.term.focused
        || panel::covered(s)
        || panel::page(s).is_some()
    {
        return false;
    }
    s.inside.brought.insert(of);
    let reading = |(other, _): &(String, Option<u32>)| *other != id;
    let reads = panel::layout_of(s, key)
        .is_some_and(|l| l.visible(Pane::Artifact) && l.artifact.as_ref().is_some_and(reading));
    if reads {
        return false;
    }
    if active {
        show(s, id, None);
    } else {
        let l = panel::layout_beside(s, key);
        l.artifact = Some((id, None));
        if !l.visible(Pane::Artifact) {
            l.toggle(Pane::Artifact, PANE_SHARE);
        }
    }
    true
}

/// The words that are being written of it.
pub(crate) fn note<'a>(s: &'a State, key: &str, id: &str) -> Option<&'a TextEdit> {
    let (of, words) = s.inside.notes.get(key)?;
    (of == id).then_some(words)
}

/// Says it to the agent, with the name of the deliverable before it. Without words of the person it is the go-ahead.
pub(crate) fn answer(s: &mut State, now: f64, key: &str, go: bool) {
    // What is said goes to the active one.
    crate::columns::enter(s, now, key);
    if s.model.open.as_deref() != Some(key) {
        return;
    }
    let Some(a) = shown_in(s, key).map(|(_, a)| (a.id.clone(), a.title.clone())) else {
        return;
    };
    let words = note(s, key, &a.0).map(|n| n.text.trim().to_string());
    let words = words.unwrap_or_default();
    let id = match (go, words.is_empty()) {
        (true, true) => "art-go-said",
        (true, false) => "art-go-with",
        (false, false) => "art-note-said",
        (false, true) => return,
    };
    let args = [("title", a.1.into()), ("note", words.into())];
    let said = s.i18n.ta(id, &args);
    if !s.model.cut_off() {
        s.inside.notes.remove(key);
        s.send(now, Event::Say(said));
    }
}

/// Shows this one beside the conversation, in its newest version without one.
pub fn show(s: &mut State, id: String, version: Option<u32>) {
    if let Some(l) = panel::layout_mut(s) {
        l.artifact = Some((id, version));
        panel::show(s, Pane::Artifact);
    }
}
