//! The chat beside a conversation (`moe-ui`, `side.rs`): a session of its own that knows what was said in the main one and does not touch it.

use std::collections::HashMap;

use moe_proto::{Command, SessionStatus};
use rune::TextEdit;

use crate::app::State;
use crate::beside::Ask;
use crate::inside::Words;
use crate::model::Event;

/// What is being written beside each conversation, by its session.
#[derive(Default)]
pub struct Form(HashMap<String, Words>);

impl Form {
    pub(crate) fn words(&self, session: &str) -> Option<&Words> {
        self.0.get(session)
    }

    pub(crate) fn words_mut(&mut self, session: &str) -> &mut Words {
        self.0.entry(session.to_string()).or_default()
    }
}

/// Its agent is answering, so the next message waits.
pub(crate) fn works(s: &State, session: &str) -> bool {
    let side = s.model.beside.side(session);
    let side = side.and_then(|id| s.model.session(id));
    side.is_some_and(|i| i.status == SessionStatus::Running)
}

/// What is in the way of sending, by its message; `Some("")` when nothing was written.
pub(crate) fn blocked(s: &State, session: &str) -> Option<&'static str> {
    let words = s.inside.side.words(session);
    let empty = words.is_none_or(Words::is_empty);
    if works(s, session) {
        Some("why-side-busy")
    } else if empty || words.is_some_and(Words::is_going) {
        Some("")
    } else {
        None
    }
}

pub(crate) fn send(s: &mut State, now: f64) {
    let Some(session) = s.model.open.clone() else {
        return;
    };
    if blocked(s, &session).is_some() {
        return;
    }
    let message = s
        .inside
        .side
        .words_mut(&session)
        .edit
        .text
        .trim()
        .to_string();
    let command = Command::SendSideChat {
        session_id: session.clone(),
        message,
    };
    s.send(now, Event::Write(command));
    let write = s.model.last_write;
    s.inside.side.words_mut(&session).went(write);
}

/// What the open conversation has beside it, and whether something changed since the last turn.
pub(crate) fn follow(s: &mut State, asks: &mut Vec<Ask>) -> bool {
    let Some(session) = s.model.open.clone() else {
        return false;
    };
    asks.push(Ask::Side(session));
    let model = &s.model;
    let mut changed = false;
    for words in s.inside.side.0.values_mut() {
        changed |= words.settle(model);
    }
    changed
}

/// The field, for the conversation that is open.
pub(crate) fn edit(s: &mut State) -> Option<&mut TextEdit> {
    let session = s.model.open.clone()?;
    Some(&mut s.inside.side.words_mut(&session).edit)
}
