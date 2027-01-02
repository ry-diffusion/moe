//! What is written in each conversation and what becomes of it. The words leave the box when they are sent and come back to it when they were not:
//! refused, lost with the connection, or taken back from the queue. Nothing here draws; the box is [`crate::view`]'s `composer.rs`.

use std::collections::HashMap;

use moe_core::FileRef;
use moe_core::group_chat::{Quote, split_quote, with_quote};
use moe_core::slash::{MoeCmd, moe_command};
use moe_proto::{Command, Delivery, ImageRef, Item, QueuedAction, QueuedMessage};
use rune::TextEdit;
use rune::machine::Effects;

use crate::ask::Form;
use crate::attach::Held;
use crate::columns::Of;
use crate::complete::{Names, Pointed};
use crate::model::{Effect, Fetch, Model, Read};
use crate::talk::Conversation;
use crate::view::is_group;

/// What is in the box of one conversation.
#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub text: TextEdit,
    /// What it answers, in a chat with several participants. It goes at the top of the message.
    pub quote: Option<Quote>,
    /// The Host has them; a `Send` names them.
    pub images: Vec<ImageRef>,
    pub files: Vec<FileRef>,
    /// The files for a Host on another computer, by their hash: this window holds them.
    pub uploads: Vec<String>,
    /// What is still being read from the disk, and its name.
    pub reading: Vec<(u64, String)>,
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.text.text.trim().is_empty()
            && self.images.is_empty()
            && self.files.is_empty()
            && self.uploads.is_empty()
            && self.reading.is_empty()
    }
}

/// The drafts of this window. They are kept by connection too: two Hosts may have a session with the same key.
#[derive(Debug, Default)]
pub struct Boxes {
    pub(crate) drafts: HashMap<(usize, String), Draft>,
    /// What is attached in them or on its way, by its hash.
    pub(crate) held: HashMap<String, Held>,
    /// How many things were read from the disk.
    pub(crate) read: u64,
    /// The forms that are being filled, by connection, session and place in the conversation.
    pub(crate) forms: HashMap<(usize, String, usize), Form>,
    /// The last message of the queue that the agent did not give back: the next stop interrupts the turn instead of asking for it again.
    pub(crate) kept: Option<u64>,
    /// The list that "/" or "@" opened in the open one.
    pub(crate) pointed: Pointed,
    pub(crate) names: Option<Names>,
    /// The symbols of the folder of this session, which `/map` asks for.
    pub(crate) map: Option<(String, Fetch<String>)>,
}

impl Boxes {
    /// What `/map` found, or how far it is.
    pub fn map(&self) -> Option<&Fetch<String>> {
        Some(&self.map.as_ref()?.1)
    }

    /// Whether the bytes of this are here, to be sent again whatever becomes of the ones at the Host.
    pub fn has(&self, sha256: &str) -> bool {
        self.held.contains_key(sha256)
    }

    pub(crate) fn forget(&mut self, connection: usize, session: &str) {
        self.drafts.remove(&(connection, session.to_string()));
        self.forms
            .retain(|(on, of, _), _| *on != connection || of != session);
    }
}

impl Model {
    /// The box of the open conversation.
    pub fn draft(&self) -> Option<&Draft> {
        self.here()?.draft()
    }

    pub fn draft_mut(&mut self) -> Option<&mut Draft> {
        let key = (self.connection, self.open.clone()?);
        Some(self.boxes.drafts.entry(key).or_default())
    }

    /// Puts this in the box of a conversation, before what is being written there, with the caret at the end. The one way in for whatever gives
    /// words back or proposes them: a message being changed, one taken from the queue, one that was not sent.
    pub fn fill(&mut self, session: &str, with: moe_proto::Draft) {
        let group = self.session(session).is_some_and(is_group);
        let key = (self.connection, session.to_string());
        let draft = self.boxes.drafts.entry(key).or_default();
        // A reply that comes back is a reply again; when another is being written, its quote stays in the words.
        let words = match split_quote(&with.text) {
            (Some(quote), said) if group && draft.quote.is_none() => {
                draft.quote = Some(quote);
                said
            }
            _ => with.text.as_str(),
        };
        let both = [words, draft.text.text.as_str()];
        let both: Vec<&str> = both.into_iter().filter(|t| !t.is_empty()).collect();
        let text = both.join("\n\n");
        let end = text.len();
        draft.text.replace_text(text);
        draft.text.set_caret(end);
        draft.images.splice(0..0, with.images);
        draft.files.splice(0..0, with.files);
    }

    /// Puts this after what is being written in the open conversation. False when none is open.
    pub(crate) fn add_words(&mut self, words: &str) -> bool {
        let Some(draft) = self.draft_mut() else {
            return false;
        };
        let before = draft.text.text.trim_end();
        let all = if before.is_empty() {
            words.to_string()
        } else {
            format!("{before}\n\n{words}")
        };
        let end = all.len();
        draft.text.replace_text(all);
        draft.text.set_caret(end);
        true
    }

    /// Whether something is written in this conversation, or attached, that would be lost if the box were given to something else.
    pub fn has_draft(&self, session: &str) -> bool {
        let key = (self.connection, session.to_string());
        self.boxes.drafts.get(&key).is_some_and(|d| !d.is_empty())
    }

    /// Whether what is in the box can leave now. A conversation that is still being read waits: what it is about is not on screen. So does a
    /// message with something attached that is still being read.
    pub fn may_send(&self) -> bool {
        let read = self
            .conversation()
            .is_some_and(|(_, f)| f.load.shown().is_some());
        let ready = |d: &Draft| !d.is_empty() && d.reading.is_empty();
        read && !self.is_held() && self.draft().is_some_and(ready)
    }

    /// A move to another computer holds the open conversation: nobody answers in it here.
    pub(crate) fn is_held(&self) -> bool {
        let open = self.open.as_ref();
        open.is_some_and(|id| self.going(id).is_some())
    }

    /// Sends what is in the box. While the agent works it joins the turn, or waits for its end when `later`.
    pub(crate) fn submit(&mut self, now: f64, later: bool) -> Effects<Effect> {
        let Some(session_id) = self.open.clone().filter(|_| self.may_send()) else {
            return Effects::none();
        };
        let own = self.draft().and_then(|d| moe_command(d.text.text.trim()));
        if let Some(own) = own {
            // Its words are all of it: what is attached stays.
            if let Some(draft) = self.draft_mut() {
                draft.text.replace_text("");
            }
            return match own {
                MoeCmd::Clear => self.write(now, Command::ClearSession { session_id }, false),
                MoeCmd::Remember(rule) => {
                    self.write(now, Command::RememberRule { session_id, rule }, false)
                }
                MoeCmd::Map => self.ask(now, Read::Map(session_id)),
            };
        }
        let priority = self.running().then_some(if later {
            Delivery::Later
        } else {
            Delivery::Next
        });
        let draft = self.draft_mut().map(std::mem::take).unwrap_or_default();
        let said = draft.text.text.trim();
        let message = draft.quote.as_ref();
        let message = message.map_or_else(|| said.to_string(), |q| with_quote(q, said));
        let command = Command::Send {
            session_id,
            message,
            priority,
            images: draft.images,
            files: draft.files,
            uploads: draft.uploads,
        };
        self.write(now, command, false)
    }

    /// Says something the person asked for elsewhere, like of a deliverable. While the agent works it joins the turn.
    pub(crate) fn say(&mut self, now: f64, message: String) -> Effects<Effect> {
        let Some(session_id) = self
            .open
            .clone()
            .filter(|_| !self.cut_off() && !self.is_held())
        else {
            return Effects::none();
        };
        let command = Command::Send {
            session_id,
            message,
            priority: self.running().then_some(Delivery::Next),
            images: Vec::new(),
            files: Vec::new(),
            uploads: Vec::new(),
        };
        self.write(now, command, false)
    }

    /// The person's message that would be taken back first.
    fn last_queued(&self) -> Option<&QueuedMessage> {
        self.queue.shown()?.last()
    }

    /// Stops: the last message that waits comes back to the box; with none, the turn is interrupted.
    pub(crate) fn halt(&mut self, now: f64) -> Effects<Effect> {
        let Some(session_id) = self.open.clone() else {
            return Effects::none();
        };
        let waits = self.last_queued().map(|m| (m.id, m.changing));
        let command = match waits {
            Some((id, changing)) if changing || self.acting_on(id) => return Effects::none(),
            Some((message, _)) if self.boxes.kept != Some(message) => Command::ActOnQueued {
                session_id,
                message,
                action: QueuedAction::Edit,
            },
            _ if self.running() && !self.stopping() => Command::Cancel { session_id },
            _ => return Effects::none(),
        };
        self.write(now, command, false)
    }

    /// The agent of the open conversation was told to stop, and did not say yet that it did.
    pub fn stopping(&self) -> bool {
        let open = self.open.as_deref();
        let mut all = self.pending.iter();
        all.any(|p| matches!(&p.command, Command::Cancel { session_id } if Some(session_id.as_str()) == open))
    }

    /// How many times these words of the person are in this conversation: waiting, and as an item from `from` on.
    fn says(&self, session: &str, words: &str, from: usize) -> usize {
        let said = self.conversations.get(session).and_then(Fetch::shown);
        let said = said.into_iter().flat_map(|c| {
            let from = from.saturating_sub(c.base).min(c.items.len());
            &c.items[from..]
        });
        let said = said.filter(|i| matches!(i, Item::User { text, .. } if text == words));
        let here = self.on_screen(session);
        let waits = here.and_then(|c| c.queue().shown()).into_iter().flatten();
        said.count() + waits.filter(|m| m.text == words).count()
    }

    /// `Pending::from` and `Pending::before` of a command that leaves now.
    pub(crate) fn said_before(&self, command: &Command) -> (usize, usize) {
        let Command::Send {
            session_id,
            message,
            ..
        } = command
        else {
            return (0, 0);
        };
        let shown = self.conversations.get(session_id).and_then(Fetch::shown);
        let from = shown.map_or(0, Conversation::end);
        let same = self.leaving(session_id).filter(|l| l.1 == message);
        let same = same.count();
        (from, self.says(session_id, message, from) + same)
    }

    /// The messages that left the box of this conversation and are nowhere else in it yet, with their pictures and how many files.
    pub fn leaving<'a>(
        &'a self,
        session: &'a str,
    ) -> impl Iterator<Item = (u64, &'a str, &'a [ImageRef], usize)> {
        let here = self.on_screen(session).map_or(&[][..], Of::landing);
        let all = here.iter().map(|(p, _)| p).chain(&self.pending);
        all.filter_map(move |p| match &p.command {
            Command::Send {
                session_id,
                message,
                images,
                files,
                uploads,
                ..
            } if session_id == session && self.says(session, message, p.from) <= p.before => {
                let files = files.len() + uploads.len();
                Some((p.id, message.as_str(), &images[..], files))
            }
            _ => None,
        })
    }

    /// A message was not sent, or nobody knows: it comes back to the box it left.
    pub(crate) fn give_back(&mut self, command: &Command) {
        if let Command::RememberRule { session_id, rule } = command {
            let draft = moe_proto::Draft {
                text: format!("/remember {rule}"),
                images: vec![],
                files: vec![],
            };
            self.fill(session_id, draft);
        }
        let Command::Send {
            session_id,
            message,
            images,
            files,
            uploads,
            ..
        } = command
        else {
            return;
        };
        let draft = moe_proto::Draft {
            text: message.clone(),
            images: images.clone(),
            files: files.clone(),
        };
        self.fill(session_id, draft);
        let key = (self.connection, session_id.clone());
        if let Some(draft) = self.boxes.drafts.get_mut(&key) {
            draft.uploads.splice(0..0, uploads.iter().cloned());
        }
    }
}

#[cfg(test)]
#[path = "composer_tests.rs"]
mod tests;
