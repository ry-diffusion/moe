//! What is on screen in the panels of card MOE-1221 and what the person has in hand there: which of them read, and the question before what does
//! not come back.

use std::collections::HashMap;

use moe_core::tiles::Pane;
use moe_proto::Command;
use rune::{TextEdit, Tx};

use crate::app::{State, Surface};
use crate::beside::Ask;
use crate::design;
use crate::manager;
use crate::model::{Event, Model};
use crate::panel::is_visible;
use crate::plugins;
use crate::side;
use crate::writes::End;
use crate::{agent_browser, browser};

#[derive(Default)]
pub struct Inside {
    pub manager: manager::Form,
    pub side: side::Form,
    pub design: design::Form,
    pub plugins: plugins::Form,
    /// What is being said of a deliverable in each conversation, and of which.
    pub notes: HashMap<String, (String, TextEdit)>,
    /// The plan of each conversation whose answer is on its way to the Host: what was written of it goes when the Host took it.
    pub answering: HashMap<String, String>,
    /// What is picked in the plan each conversation shows: of which, in which version, and the option of each of its choices.
    pub picks: HashMap<String, (String, u32, Vec<Option<usize>>)>,
    /// What is being said of each issue on its page, and what was picked in the text it had (`issue.rs`).
    pub issues: HashMap<i64, Words>,
    pub issue_picks: HashMap<i64, (String, Vec<Option<usize>>)>,
    /// The plans that came beside the conversation by themselves: the conversation, the plan and its version.
    pub brought: std::collections::HashSet<(String, String, u32)>,
    /// The designs that came the same way, as an agent drew in them: the conversation and the view.
    pub designs: std::collections::HashSet<(String, u16)>,
    pub(crate) doubt: Option<Doubt>,
}

/// Words on their way to the Host. They stay in the field until it takes them, so a refusal loses nothing, and what was typed meanwhile stays.
#[derive(Default)]
pub struct Words {
    pub edit: TextEdit,
    /// The write, and what the field had then.
    sent: Option<(u64, String)>,
}

impl Words {
    pub(crate) fn is_empty(&self) -> bool {
        self.edit.text.trim().is_empty()
    }

    pub(crate) fn is_going(&self) -> bool {
        self.sent.is_some()
    }

    pub(crate) fn ready(&self) -> bool {
        !self.is_empty() && !self.is_going()
    }

    pub(crate) fn went(&mut self, write: u64) {
        self.sent = Some((write, self.edit.text.clone()));
    }

    /// True when the Host answered since the last turn.
    pub(crate) fn settle(&mut self, model: &Model) -> bool {
        let goes = |id: &u64| model.pending.iter().any(|p| p.id == *id);
        let Some((write, text)) = self.sent.take_if(|(id, _)| !goes(id)) else {
            return false;
        };
        let no = |n: &crate::writes::Notice| n.write == write && !matches!(n.end, End::Done { .. });
        if self.edit.text == text && !model.notices.iter().any(no) {
            self.edit = TextEdit::default();
        }
        true
    }
}

/// What is asked about before it is done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// A process, and how many end with it.
    End {
        pid: u32,
        name: String,
        /// What it is on screen.
        shown: String,
        count: usize,
    },
    Stop {
        session: String,
        title: String,
    },
    Remove {
        card: i64,
        code: String,
    },
    /// A result that is kept.
    Forget {
        project: String,
        id: i64,
        title: String,
    },
    /// This computer leaves the account.
    Leave,
    /// Something of the account, which is not the Host's to change.
    Account(crate::account::Loss),
}

impl Doubt {
    fn command(self) -> Option<Command> {
        Some(match self {
            Doubt::End { pid, name, .. } => Command::EndProcess { pid, name },
            Doubt::Stop { session, .. } => Command::Stop {
                session_id: session,
                end: None,
                reason: None,
                lane: None,
            },
            Doubt::Remove { card, .. } => Command::RemoveWorktree { card },
            Doubt::Forget { project, id, .. } => Command::RemoveSavedView { project, id },
            Doubt::Leave => Command::OfferThrough { machine: None },
            Doubt::Account(_) => return None,
        })
    }
}

pub(crate) fn ask(s: &mut State, doubt: Doubt) {
    s.inside.doubt = Some(doubt);
    s.surface = Some(Surface::Doubt);
}

/// The person said yes.
pub(crate) fn yes(s: &mut State, now: f64) {
    s.surface = None;
    if let Some(doubt) = s.inside.doubt.take() {
        // Its page has nothing to show any more: the list is behind it.
        if matches!(doubt, Doubt::Forget { .. }) {
            s.views.saved = None;
        }
        if let Doubt::Account(loss) = &doubt {
            crate::account::lose(s, loss);
        }
        if let Some(command) = doubt.command() {
            s.send(now, Event::Write(command));
        }
    }
}

/// Before each frame: what the panels on screen show is read, and only that.
pub(crate) fn follow(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let (mut asks, mut changed) = (Vec::new(), false);
    if is_visible(s, Pane::Resources) {
        asks.push(Ask::Use);
    }
    if is_visible(s, Pane::Side) {
        changed |= side::follow(s, &mut asks);
    }
    changed |= design::follow(s, &mut asks);
    for words in s.inside.issues.values_mut() {
        changed |= words.settle(&s.model);
    }
    // A new tab may be of a design of the project.
    let fresh = s.views.page && s.views.fresh;
    asks.extend(
        s.model
            .focused()
            .filter(|_| fresh)
            .map(|of| Ask::DesignFiles(of.into())),
    );
    changed |= browser::follow(s, tx);
    changed |= agent_browser::follow(s, tx);
    plugins::follow(s, now, &mut asks);
    // What is beside the conversation of another tab is read too, while that is on the screen.
    for key in crate::tabs::talks_seen(s) {
        let more = s.as_tab(&key, |s| {
            let (mut asks, mut changed) = (Vec::new(), false);
            if is_visible(s, Pane::Resources) {
                asks.push(Ask::Use);
            }
            if is_visible(s, Pane::Side) {
                changed |= side::follow(s, &mut asks);
            }
            if is_visible(s, Pane::Design) {
                changed |= design::follow(s, &mut asks);
            }
            if is_visible(s, Pane::Plugin) {
                plugins::follow(s, now, &mut asks);
            }
            (asks, changed)
        });
        if let Some((more, new)) = more {
            changed |= new;
            let new = more.into_iter().filter(|a| !asks.contains(a));
            let new: Vec<_> = new.collect();
            asks.extend(new);
        }
    }
    asks.extend(s.model.tabs_seen().into_iter().map(Ask::Tab));
    s.model.beside.show(now, asks);
    changed
}
