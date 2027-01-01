//! The Hub (ADR 0198): the one general conversation with the orchestrators of every project. It is a group chat, so what draws it is the
//! group chat's; here is how the window finds it, goes there and marks what was read. The messages are in `view/talk/group.rs`.

use moe_proto::{Command, HubMark, SessionInfo};
use rune::Tx;

use crate::app::State;
use crate::model::{Effect, Event, Model};
use crate::tree::{archived, hidden, in_chats};

fn mark_of(info: &SessionInfo) -> Option<HubMark> {
    info.place.as_ref().and_then(|p| p.hub)
}

pub(crate) fn is(info: &SessionInfo) -> bool {
    mark_of(info).is_some()
}

/// The Hub of a machine, by the key of its conversation.
pub(crate) fn of(m: &Model) -> Option<(&str, HubMark)> {
    let mut all = m.listed().iter();
    all.find_map(|i| Some((i.session_id.as_str(), mark_of(i)?)))
}

fn info(s: &State) -> Option<&SessionInfo> {
    s.model.listed().iter().find(|i| mark_of(i).is_some())
}

/// What waits in the Hub and what is new there; `None` while the Host has told of none.
pub(crate) fn mark(s: &State) -> Option<HubMark> {
    info(s).and_then(mark_of)
}

/// Whether the Hub is what is on screen.
pub(crate) fn is_open(s: &State) -> bool {
    let open = s.model.open.as_deref().and_then(|id| s.model.session(id));
    !s.home
        && !s.list
        && !s.views.page
        && s.model.board.is_none()
        && open.is_some_and(|i| mark_of(i).is_some())
}

/// Whether the list has no place beside the page in a wide window: the person hid it, or the Hub is there.
pub(crate) fn no_list(s: &State) -> bool {
    if is_open(s) && s.model.columns.all.is_empty() {
        !s.side_in_hub
    } else {
        s.sidebar_hidden
    }
}

/// Shows the list or hides it. What is done in the Hub is of the Hub only, and out of it the list is as it was left.
pub(crate) fn turn_list(s: &mut State) {
    if is_open(s) && s.model.columns.all.is_empty() {
        s.side_in_hub = !s.side_in_hub;
    } else {
        s.sidebar_hidden = !s.sidebar_hidden;
    }
}

pub(crate) fn open(s: &mut State, tx: &mut Tx) {
    let Some(id) = info(s).map(|i| i.session_id.clone()) else {
        return;
    };
    (s.home, s.list, s.surface) = (false, false, None);
    s.send(tx.clock(), Event::Open(id));
}

/// A button of a post: the person's answer to the message at `index`.
pub(crate) fn answer(s: &mut State, tx: &mut Tx, session: &str, index: usize, option: &str) {
    let command = Command::ReplyInGroup {
        session_id: session.into(),
        index,
        message: option.into(),
    };
    s.send(tx.clock(), Event::Write(command));
}

/// The conversations about no project from before the Hub, the latest first.
pub(crate) fn old_chats(s: &State) -> Vec<&SessionInfo> {
    let old = |i: &&SessionInfo| in_chats(i) && mark_of(i).is_none() && !hidden(i) && !archived(i);
    let mut all: Vec<&SessionInfo> = s.model.listed().iter().filter(old).collect();
    all.sort_by_key(|i| std::cmp::Reverse(i.place.as_ref().and_then(|p| p.last_activity)));
    all
}

pub(crate) fn open_old(s: &mut State, tx: &mut Tx, id: String) {
    s.surface = None;
    s.send(tx.clock(), Event::Open(id));
}

impl Model {
    /// The mark of the Hub when it is the open conversation.
    fn hub_here(&self) -> Option<HubMark> {
        self.open
            .as_deref()
            .and_then(|id| self.session(id))
            .and_then(mark_of)
    }

    /// Takes note of where the person stopped, as the Hub opens: the line "new" stays there while it is on screen.
    pub(crate) fn hub_opened(&mut self) {
        let mark = self.hub_here().filter(|m| m.new > 0);
        self.hub_line = mark.map(|m| m.seen);
    }

    /// How far the open Hub was read and the Host does not know yet.
    fn hub_unseen(&self) -> Option<(String, usize)> {
        let open = self.open.as_deref().filter(|_| !self.cut_off())?;
        let mark = self.hub_here()?;
        let end = self.conversations.get(open)?.load.shown()?.end();
        (end > mark.seen && end > self.hub_marked).then(|| (open.to_string(), end))
    }

    pub(crate) fn hub_due(&self) -> Option<f64> {
        self.hub_unseen().map(|_| 0.0)
    }

    pub(crate) fn see_hub(&mut self, now: f64) -> rune::machine::Effects<Effect> {
        let Some((session_id, upto)) = self.hub_unseen() else {
            return rune::machine::Effects::none();
        };
        self.hub_marked = upto;
        self.write(now, Command::MarkHubSeen { session_id, upto }, false)
    }
}
