//! What the agent asks before it goes on: a permission, or a form of questions. The form is filled here, with the rules of
//! [`moe_core::Permission`] that the current interface uses too, and leaves whole in one command.

use moe_core::{Item, Permission};
use moe_proto::{Command, Remember};
use rune::TextEdit;
use rune::machine::Effects;

use crate::columns::Of;
use crate::model::{Effect, Model};

/// A form of questions that is being filled.
#[derive(Clone, Debug)]
pub struct Form {
    pub filled: Permission,
    /// What is typed under "Other" of the question on screen.
    pub other: TextEdit,
}

/// What the person does to what is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// A button of a permission, by its place.
    Option(usize),
    /// The answer is kept for this project.
    Remember(Remember),
    /// An option of the question on screen; the last one is "Other".
    Pick(usize),
    Cursor {
        down: bool,
    },
    /// On to the next question, or the end of the form.
    Next,
    Skip,
    Go(usize),
}

impl<'a> Of<'a> {
    /// The oldest thing its agent still waits for: its place in the conversation, and how far its answer is.
    pub fn asks(self) -> Option<(usize, &'a Permission)> {
        let c = self.shown()?;
        let open = (c.base..).zip(&c.items).find_map(|(at, item)| match item {
            Item::Permission(p) if p.answer.is_none() => Some((at, p)),
            _ => None,
        });
        let (at, asked) = open?;
        // Another transcript may have another question in the same place.
        let form = self.model().form(self.key(), at);
        let form = form.filter(|f| f.filled.rpc_id == asked.rpc_id);
        Some((at, form.map_or(asked, |f| &f.filled)))
    }

    pub fn other(self) -> Option<&'a TextEdit> {
        let (at, _) = self.asks()?;
        Some(&self.model().form(self.key(), at)?.other)
    }

    pub fn answering(self) -> bool {
        let Some((at, _)) = self.asks() else {
            return false;
        };
        self.model().pending.iter().any(|p| {
            matches!(&p.command, Command::AnswerPermission { session_id, index, .. } if session_id == self.key() && *index == at)
        })
    }
}

impl Model {
    /// The oldest thing the agent of the open conversation still waits for ([`Of::asks`]).
    pub fn asks(&self) -> Option<(usize, &Permission)> {
        self.here()?.asks()
    }

    fn form(&self, session: &str, at: usize) -> Option<&Form> {
        let key = (self.connection, session.to_string(), at);
        self.boxes.forms.get(&key)
    }

    /// The field of "Other", once something was done to the form.
    pub fn other(&self) -> Option<&TextEdit> {
        self.here()?.other()
    }

    pub fn other_mut(&mut self) -> Option<&mut TextEdit> {
        Some(&mut self.form_mut()?.other)
    }

    fn form_mut(&mut self) -> Option<&mut Form> {
        let (at, asked) = self.asks()?;
        let asked = asked.clone();
        let key = (self.connection, self.open.clone()?, at);
        let form = self.boxes.forms.entry(key).or_insert_with(|| Form {
            other: TextEdit::new(asked.other_of(asked.page)),
            filled: asked.clone(),
        });
        if form.filled.rpc_id != asked.rpc_id {
            *form = Form {
                other: TextEdit::default(),
                filled: asked,
            };
        }
        Some(form)
    }

    /// The answer left and the Host did not take it yet.
    pub fn answering(&self) -> bool {
        self.here().is_some_and(Of::answering)
    }

    pub(crate) fn reply(&mut self, now: f64, reply: Reply) -> Effects<Effect> {
        let Some((index, asked)) = self.asks().filter(|_| !self.answering()) else {
            return Effects::none();
        };
        let (mut option_id, mut remember, mut answers) = (None, None, None);
        match reply {
            Reply::Option(n) => {
                let Some(option) = asked.options.get(n) else {
                    return Effects::none();
                };
                option_id = Some(option.id.clone());
            }
            Reply::Remember(how) => remember = Some(how),
            _ => {
                let Some(form) = self.form_mut() else {
                    return Effects::none();
                };
                let page = form.filled.page;
                let p = &mut form.filled;
                p.set_other(page, &form.other.text);
                let whole = match reply {
                    Reply::Pick(o) => {
                        p.pick(page, o);
                        false
                    }
                    Reply::Cursor { down } => {
                        p.move_cursor(down);
                        false
                    }
                    Reply::Go(to) => {
                        p.go(to);
                        false
                    }
                    Reply::Skip => p.skip(),
                    _ => p.next(),
                };
                if form.filled.page != page || reply == Reply::Skip {
                    let other = form.filled.other_of(form.filled.page).to_string();
                    form.other.replace_text(other);
                }
                answers = form.filled.answers().filter(|_| whole);
                if answers.is_none() {
                    return Effects::one(Effect::Redraw);
                }
            }
        }
        let command = Command::AnswerPermission {
            session_id: self.open.clone().unwrap_or_default(),
            index,
            option_id,
            answers: answers.map(|a| a.into_iter().collect()),
            remember,
        };
        self.write(now, command, false)
    }
}

#[cfg(test)]
#[path = "ask_tests.rs"]
mod tests;
