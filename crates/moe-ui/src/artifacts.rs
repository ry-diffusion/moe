//! The artifacts of the open conversation, and the one its pane shows (`moe-ui`, `artifacts.rs`).

use moe_core::Artifact;
use moe_core::artifact::Plan;
use moe_core::tiles::Pane;
use moe_proto::{Command, Item};
use rune::TextEdit;

use crate::app::State;
use crate::model::Event;
use crate::panel;

/// Each with its place among the items, in the order they were made. One an older Host only names is left out: there is nothing to show of it.
pub fn all(s: &State) -> Vec<(usize, &Artifact)> {
    let talk = s.model.conversation().and_then(|(_, f)| f.load.shown());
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
    let all = all(s);
    let chosen = panel::layout(s).and_then(|l| l.artifact.as_ref());
    let chosen = chosen.and_then(|(id, version)| {
        let mut newest = all.iter().rev().filter(|(_, a)| a.id == *id);
        newest.find(|(_, a)| version.is_none_or(|v| v == a.version))
    });
    chosen.or(all.last()).copied()
}

/// The newest of each, the last one made first: what can be switched to.
pub fn newest(s: &State) -> Vec<&Artifact> {
    let mut out: Vec<&Artifact> = Vec::new();
    for (_, a) in all(s).into_iter().rev() {
        if !out.iter().any(|b| b.id == a.id) {
            out.push(a);
        }
    }
    out
}

/// The versions of the one on screen, the newest first.
pub fn versions(s: &State) -> Vec<u32> {
    let Some((_, now)) = shown(s) else {
        return Vec::new();
    };
    let mut out: Vec<u32> = Vec::new();
    for (_, a) in all(s).into_iter().rev().filter(|(_, a)| a.id == now.id) {
        if !out.contains(&a.version) {
            out.push(a.version);
        }
    }
    out
}

/// The plan the artifact at this place is, when it is one.
pub fn plan(s: &State, at: usize) -> Option<&Plan> {
    let (_, f) = s.model.conversation()?;
    match f.load.shown()?.window().get(at)? {
        Item::Artifact { plan, .. } => plan.as_ref(),
        _ => None,
    }
}

/// The person answers the plan on screen. What they wrote goes with it, and stays in the field until the Host took the answer.
pub fn settle(s: &mut State, now: f64, go: bool) {
    let Some((index, id, title)) = shown(s).map(|(at, a)| (at, a.id.clone(), a.title.clone()))
    else {
        return;
    };
    let Some(session_id) = s.model.open.clone().filter(|_| !s.model.cut_off()) else {
        return;
    };
    let words = note(s, &id).map(|n| n.text.trim().to_string());
    let words = words.unwrap_or_default();
    let said = match (go, words.is_empty()) {
        (true, true) => "art-plan-start-said",
        (true, false) => "art-plan-start-with",
        (false, true) => "art-plan-no-said",
        (false, false) => "art-plan-no-with",
    };
    let args = [("title", title.into()), ("note", words.into())];
    let message = s.i18n.ta(said, &args);
    s.inside.answering = Some(id);
    let command = Command::AnswerPlan {
        session_id,
        index,
        go,
        message,
    };
    s.send(now, Event::Write(command));
}

/// Before each frame. A plan that waits comes beside the conversation by itself, once for each version: one that was closed stays closed, it
/// does not take the place of another artifact that was opened to be read, and with no room beside the conversation it does not cover it.
pub(crate) fn follow(s: &mut State) -> bool {
    let Some(open) = s.model.open.clone() else {
        return false;
    };
    let all = all(s);
    let last = all.iter().rev().find_map(|(at, a)| {
        let plan = plan(s, *at)?;
        Some((a.id.clone(), a.version, plan.answer.is_some()))
    });
    let Some((id, version, answered)) = last else {
        return false;
    };
    if answered {
        let mine = s.inside.answering.take_if(|of| *of == id).is_some();
        if mine && s.inside.note.0 == id {
            s.inside.note = Default::default();
        }
        return mine;
    }
    let of = (open, id.clone(), version);
    if s.inside.brought.contains(&of)
        || !s.beside_fits.get()
        || s.term.focused
        || panel::layout(s).is_none() && (panel::covered(s) || panel::page(s).is_some())
    {
        return false;
    }
    s.inside.brought.insert(of);
    let reading = |(other, _): &(String, Option<u32>)| *other != id;
    let reads = panel::layout(s)
        .is_some_and(|l| l.visible(Pane::Artifact) && l.artifact.as_ref().is_some_and(reading));
    if !reads {
        show(s, id, None);
    }
    !reads
}

/// The words that are being written of it.
pub fn note<'a>(s: &'a State, id: &str) -> Option<&'a TextEdit> {
    let (of, words) = &s.inside.note;
    (of == id).then_some(words)
}

/// Says it to the agent, with the name of the deliverable before it. Without words of the person it is the go-ahead.
pub fn answer(s: &mut State, now: f64, go: bool) {
    let Some(a) = shown(s).map(|(_, a)| (a.id.clone(), a.title.clone())) else {
        return;
    };
    let words = note(s, &a.0).map(|n| n.text.trim().to_string());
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
        s.inside.note = Default::default();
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
