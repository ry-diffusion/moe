//! The board of a project and the card that is open: what each lane has, which card an action is about, what was typed for it, and the
//! commands. The words, the shortcuts and the places of the actions are in [`actions`](crate::actions); what they look like is in
//! `view/board.rs` and `view/card.rs`.

use std::collections::HashMap;

use moe_core::bundle::{bundle_ids, join_refusal};
use moe_proto::lanes::{DONE_LANE_MAX, drawn_bundles, lane_cards, queue_sorted};
use moe_proto::{CardLogEntry, Command, Lane};
use rune::TextEdit;

use crate::app::{State, Surface};
use crate::cards::Card;
use crate::model::{Event, Fetch};

/// A lane, the cards it draws and how many it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaneOf {
    pub lane: Lane,
    pub cards: Vec<i64>,
    pub count: usize,
}

pub type Lanes = Vec<LaneOf>;

/// The board of this project, in the order of the current interface: what is urgent and then what is older; the first lane as the queue goes;
/// of the last lane only the newest.
pub fn lanes(project: &str, cards: &HashMap<i64, Card>) -> Lanes {
    let mut all: Vec<Card> = cards
        .values()
        .filter(|c| c.project == project)
        .cloned()
        .collect();
    all.sort_unstable_by_key(|c| (!c.urgent, c.created_at, c.id));
    let packs = drawn_bundles(&all);
    let of = |lane: Lane| {
        let mut here = lane_cards(&all, lane.code(), &packs);
        let count = here.len();
        match lane {
            Lane::Inbox => here = queue_sorted(here),
            Lane::Done => {
                here.sort_unstable_by_key(|c| std::cmp::Reverse(c.id));
                here.truncate(DONE_LANE_MAX);
            }
            _ => {}
        }
        let cards = here.into_iter().map(|c| c.id).collect();
        LaneOf { lane, cards, count }
    };
    Lane::ALL.map(of).into()
}

/// The card that is open, with what only it was asked for.
#[derive(Debug)]
pub struct OpenCard {
    pub id: i64,
    pub full: Fetch<Card>,
    pub log: Fetch<Vec<CardLogEntry>>,
}

impl OpenCard {
    pub fn new(id: i64) -> Self {
        Self {
            id,
            full: Fetch::default(),
            log: Fetch::default(),
        }
    }
}

/// What this window remembers of the board.
#[derive(Default)]
pub struct Form {
    pub details: bool,
    /// The lane of what was put aside is open.
    pub paused_open: bool,
    /// The card the keyboard was on last, or whose menu is open.
    pub at: Option<i64>,
    /// Where that menu is. `None`: under its button.
    pub(crate) menu_at: Option<(f32, f32)>,
    /// What is typed for the orchestrator.
    pub ask: TextEdit,
}

/// The cards of the project on the screen.
pub(crate) fn cards(s: &State) -> Vec<Card> {
    let of = s.model.board.as_ref().zip(s.model.board_cards());
    of.map_or_else(Vec::new, |(project, all)| {
        let mut here: Vec<Card> = all
            .values()
            .filter(|c| c.project == *project)
            .cloned()
            .collect();
        here.sort_unstable_by_key(|c| c.id);
        here
    })
}

/// The members of this bundle, by their numbers.
pub(crate) fn members<'a>(s: &'a State, pack: i64) -> Vec<&'a Card> {
    let all = s.model.board_cards().into_iter().flat_map(|c| c.values());
    let mut of: Vec<&Card> = all.filter(|c| c.pack_id == Some(pack)).collect();
    of.sort_unstable_by_key(|c| c.id);
    of
}

/// The card an action is about: the open one, or else the one the keyboard or the menu is on.
pub(crate) fn card(s: &State) -> Option<&Card> {
    let id = match s.surface {
        Some(Surface::Card(id)) => Some(id),
        _ => s.board.at.filter(|_| s.model.board.is_some()),
    };
    s.model.card_of(id?)
}

/// Whether this is about a card of the connection in use.
pub(crate) fn is_about(open: Surface) -> bool {
    matches!(open, Surface::Card(_) | Surface::CardMenu)
}

/// Shows a project's board.
pub(crate) fn open(s: &mut State, now: f64, project: String) {
    s.surface = None;
    s.peek = None;
    if s.model.board.as_ref() != Some(&project) {
        s.board = Form {
            details: s.board.details,
            paused_open: s.board.paused_open,
            ..Form::default()
        };
    }
    s.send(now, Event::Board(project));
}

/// Asks for the card that is open and forgets the one that closed, whatever opened or closed it: the board, the words of a conversation, a key.
pub(crate) fn follow(s: &mut State, now: f64) -> bool {
    let is = match s.surface {
        Some(Surface::Card(id)) => Some(id),
        _ => None,
    };
    if s.model.card.as_ref().map(|c| c.id) == is {
        return false;
    }
    if is.is_some() {
        s.board.at = is;
    }
    s.send(now, Event::Card(is))
}

/// Opens the menu of a card: at this point, or under its button.
pub(crate) fn ask(s: &mut State, id: i64, at: Option<(f32, f32)>) {
    (s.board.at, s.board.menu_at) = (Some(id), at);
    (s.surface, s.from_keys, s.peek) = (Some(Surface::CardMenu), false, None);
}

/// The key of a card in its lane.
pub fn key(id: i64) -> String {
    format!("card-at-{id}")
}

/// Whether a card can be put in a bundle now.
pub(crate) fn joins(c: &Card) -> bool {
    join_refusal(c, &c.project, 0).is_none()
}

/// Whether this card is drawn inside another's.
pub(crate) fn is_inside(s: &State, c: &Card) -> bool {
    let all = cards(s);
    c.pack_id.is_some_and(|p| bundle_ids(&all).contains(&p))
}

pub(crate) fn write(s: &mut State, now: f64, command: Command) {
    s.send(now, Event::Write(command));
}

/// The session at work on the card an action is about, while the Host lists it.
pub(crate) fn session(s: &State) -> Option<String> {
    let id = card(s)?.worker.as_deref()?;
    s.model.session(id).map(|i| i.session_id.clone())
}
