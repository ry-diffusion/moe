//! What the window keeps of a group chat besides its words (who is in it and who is at work there) and of the dialog that starts a conversation by
//! calling a bot (R1, R3 and R4 of the actions map). The screen is `view/group.rs`.

use moe_proto::{BotView, Command, Group};
use rune::machine::{Attempt, Effects};
use rune::{TextEdit, Tx};

use crate::app::{State, Surface};
use crate::load::LoadError;
use crate::model::{Effect, Event, Fetch, Model, Patience, QUEUE_AFTER, Read};
use crate::tree::{in_chats, project_of};
use crate::view::is_group;

#[derive(Debug, Default)]
pub struct Chat {
    /// Of the group chat that is open: its key, and who is in it.
    pub members: Option<(String, Fetch<Group>)>,
    /// When to ask for them again. `None` while nothing says that they changed.
    pub(crate) members_at: Option<f64>,
    /// The bots that "@" calls, read when the dialog opens.
    pub bots: Fetch<Vec<BotView>>,
}

/// What the person typed in the dialog, and whether the column of members was turned the other way from its usual: away in a wide window, and
/// over the conversation in a narrow one.
#[derive(Default)]
pub struct Form {
    pub message: TextEdit,
    pub turned: bool,
}

/// The project a new conversation with a bot would be in: the one of the open conversation, while the list of projects is shown. `None`: a group
/// chat.
pub(crate) fn place(s: &State) -> Option<String> {
    let open = s.model.open.as_deref().and_then(|id| s.model.session(id))?;
    let code = s.model.tab == crate::tree::Tab::Code && !in_chats(open);
    code.then(|| project_of(open, s.model.grouped()))
        .filter(|p| crate::project::listed(s, p))
}

pub(crate) fn ask_bot(s: &mut State, tx: &mut Tx) {
    s.surface = Some(Surface::Bot);
    s.bot.message = TextEdit::new("@");
    s.bot.message.set_caret(1);
    s.send(tx.clock(), Event::Again(Read::Bots));
}

/// A bot was picked: it is called at the start of what is written.
pub(crate) fn call(s: &mut State, name: &str) {
    let words = s.bot.message.text.trim_start();
    // Without the call that was there, if one was.
    let rest = match words.strip_prefix('@') {
        Some(called) => called.split_once(' ').map_or("", |(_, rest)| rest),
        None => words,
    };
    let text = format!("@{name} {}", rest.trim_start());
    let end = text.len();
    s.bot.message.replace_text(text);
    s.bot.message.set_caret(end);
}

/// Whether the message can leave: it calls someone and says something.
pub(crate) fn may_start(s: &State) -> bool {
    let words = s.bot.message.text.trim();
    let busy = s
        .model
        .pending
        .iter()
        .any(|p| matches!(p.command, Command::StartChat { .. }));
    !busy && words.starts_with('@') && words.split_whitespace().count() > 1
}

/// The dialog stays until the conversation it asked for is open.
pub(crate) fn start(s: &mut State, tx: &mut Tx) {
    if !may_start(s) {
        return;
    }
    let command = Command::StartChat {
        project: place(s),
        message: s.bot.message.text.trim().to_string(),
    };
    s.send(tx.clock(), Event::Write(command));
}

/// Shows the conversation of a project's orchestrator that takes part.
pub(crate) fn open_member(s: &mut State, tx: &mut Tx, id: String) {
    s.surface = None;
    s.bot.turned = false;
    s.send(tx.clock(), Event::Reveal(id.clone()));
    s.send(tx.clock(), Event::Open(id));
}

impl Model {
    pub(crate) fn begin_group(&mut self, key: &str, attempt: Attempt, now: f64) {
        self.chat.members_at = None;
        // What was known of another chat is not shown under this one.
        if self.chat.members.as_ref().is_none_or(|(of, _)| of != key) {
            self.chat.members = Some((key.into(), Fetch::default()));
        }
        if let Some((_, fetch)) = &mut self.chat.members {
            fetch.begin(attempt, now, Patience::Quiet);
        }
    }

    pub(crate) fn group_came(
        &mut self,
        now: f64,
        key: &str,
        attempt: Attempt,
        group: Result<Group, LoadError>,
    ) -> bool {
        let mut members = self.chat.members.as_mut().filter(|(of, _)| of == key);
        let Some((_, fetch)) = members.as_mut() else {
            return false;
        };
        if !fetch.load.finish(attempt, group) {
            return false;
        }
        // Nothing says when a member stops, so it is asked while one is at work.
        let busy = fetch
            .shown()
            .is_some_and(|g| g.members.iter().any(|m| m.working));
        if busy && fetch.load.error().is_none() {
            self.chat.members_at.get_or_insert(now + QUEUE_AFTER);
        }
        true
    }

    /// Somebody started or stopped, or something was said.
    pub(crate) fn group_changed(&mut self, now: f64) {
        if self.chat.members.is_some() {
            // Now, also when the next look was already set for later.
            self.chat.members_at = Some(now);
        }
    }

    /// Who is in the open group chat.
    pub fn members(&self) -> Option<&Fetch<Group>> {
        let open = self.open.as_deref()?;
        let held = self.chat.members.as_ref();
        held.filter(|(of, _)| of == open).map(|(_, f)| f)
    }

    /// The open group chat whose members have to be asked for.
    fn group_wanted(&self) -> Option<&str> {
        let open = self.open.as_deref().filter(|_| !self.cut_off())?;
        if !self.session(open).is_some_and(is_group) {
            return None;
        }
        match &self.chat.members {
            Some((of, fetch)) if of == open => (fetch.load.waiting_for().is_none()
                && self.chat.members_at.is_some())
            .then_some(open),
            _ => Some(open),
        }
    }

    pub(crate) fn ask_group(&mut self, now: f64) -> Effects<Effect> {
        let due = self.chat.members_at.is_none_or(|at| now >= at);
        match self.group_wanted().map(String::from) {
            Some(key) if due => self.ask(now, Read::Group(key)),
            _ => Effects::none(),
        }
    }

    pub(crate) fn group_due(&self) -> Option<f64> {
        let waits = self.chat.members.as_ref().and_then(|(_, f)| f.due());
        let next = self.group_wanted().and(self.chat.members_at);
        let bots = self.chat.bots.due();
        [waits, next, bots]
            .into_iter()
            .flatten()
            .min_by(f64::total_cmp)
    }
}
