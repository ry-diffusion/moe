//! The board of a project and the card that is open: what each lane has, which card an action is about, what was typed for it, and the
//! commands. The words, the shortcuts and the places of the actions are in [`actions`](crate::actions); what they look like is in
//! `view/board.rs` and `view/card.rs`.

use std::collections::HashMap;

use moe_core::code;
use moe_core::consequences::{GATE_AT, Report};
use moe_proto::lanes::{DONE_LANE_MAX, drawn_bundles, lane_cards, queue_sorted};
use moe_proto::{CardLogEntry, Command, Lane};
use rune::{TextEdit, Tx};

use crate::app::{State, Surface};
use crate::cards::Card;
use crate::model::{Event, Fetch};
use crate::project;
use crate::writes::{self, End};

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
    /// What is decided about the open card, and the one it was sent for.
    pub decision: TextEdit,
    decided: Option<i64>,
    /// The open card was asked for to decide, so its box has the keyboard.
    pub(crate) deciding: bool,
    /// The question or the form was opened from the open card, which comes back after it.
    back: bool,
    /// The lane a card whose worker stops goes to.
    pub(crate) to: Option<Lane>,
    pub edit: Edit,
}

/// The form of a card.
#[derive(Default)]
pub struct Edit {
    pub title: TextEdit,
    pub spec: TextEdit,
    /// The codes of the cards it waits for.
    pub on: TextEdit,
    pub model: TextEdit,
    /// Empty: the one of the project.
    pub agent: String,
    /// The card was read in full, so what it says is here.
    pub(crate) filled: bool,
    sent: bool,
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

/// A question or a form about the card in [`Form::at`].
fn asks(open: Surface) -> bool {
    matches!(
        open,
        Surface::CardEdit | Surface::CardAccept | Surface::CardStop | Surface::CardIntegrate
    )
}

/// The card an action is about: the open one, or else the one the keyboard or the menu is on.
pub(crate) fn card(s: &State) -> Option<&Card> {
    let id = match s.surface {
        Some(Surface::Card(id)) => Some(id),
        Some(open) if asks(open) => s.board.at,
        _ => s.board.at.filter(|_| s.model.board.is_some()),
    };
    s.model.card_of(id?)
}

/// Whether this is about a card of the connection in use.
pub(crate) fn is_about(open: Surface) -> bool {
    matches!(open, Surface::Card(_) | Surface::CardMenu) || asks(open)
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
        Some(open) if asks(open) => s.board.at,
        _ => None,
    };
    let mut changed = false;
    if s.model.card.as_ref().map(|c| c.id) != is {
        if is.is_some() {
            s.board.at = is;
        }
        if s.board.decided.is_none() {
            s.board.decision = TextEdit::default();
        }
        changed = s.send(now, Event::Card(is));
    }
    s.board.deciding &= matches!(s.surface, Some(Surface::Card(_)));
    let waits = |p: &writes::Pending| matches!(p.command, Command::DecideCard { .. });
    if s.board.decided.is_some() && !s.model.pending.iter().any(waits) {
        s.board.decided = None;
        // What was refused is still there to be sent again.
        if !refused(s, "write-card-decide") {
            s.board.decision = TextEdit::default();
        }
        changed = true;
    }
    if s.surface == Some(Surface::CardEdit) && !s.board.edit.filled {
        changed |= fill(s);
    }
    changed
}

fn refused(s: &State, what: &str) -> bool {
    let is = |n: &writes::Notice| n.what == what && !matches!(n.end, End::Done { .. });
    s.model.notices.iter().any(is)
}

/// Asks a question about the card, or opens its form, over what is on the screen.
pub(crate) fn show(s: &mut State, open: Surface) {
    let Some(id) = card(s).map(|c| c.id) else {
        return;
    };
    s.board.back = matches!(s.surface, Some(Surface::Card(_)));
    let same = s.board.at == Some(id);
    s.board.at = Some(id);
    // What the Host did not take is not typed again.
    let kept = same && s.board.edit.sent && refused(s, "write-card-edit");
    if open == Surface::CardEdit && !kept {
        s.board.edit = Edit::default();
    }
    s.surface = Some(open);
}

/// Closes a question or a form: the card it was asked from is open again.
pub(crate) fn shut(s: &mut State) {
    let back = s.surface.is_some_and(asks) && s.board.back;
    s.surface = s.board.at.filter(|_| back).map(Surface::Card);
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

/// Whether this card is inside a bundle that is still going: the bundle is what moves.
pub(crate) fn is_inside(s: &State, c: &Card) -> bool {
    let pack = c.pack_id.and_then(|p| s.model.card_of(p));
    pack.is_some_and(|p| p.lane != Lane::Done)
}

/// A worker may start on it (`moe_host`, `spawn_lane_refusal`): what else holds it, the Host says.
pub(crate) fn starts(s: &State, c: &Card) -> bool {
    let lane = matches!(c.lane, Lane::Inbox | Lane::Building | Lane::NeedsYou);
    lane && c.worker.is_none() && c.person.is_none() && !is_inside(s, c)
}

pub(crate) fn integrates(s: &State, c: &Card) -> bool {
    c.lane == Lane::Ready && !is_inside(s, c)
}

/// Its checks can run again: there is work to check, and it is not being checked.
pub(crate) fn retries(s: &State, c: &Card) -> bool {
    let lane = matches!(c.lane, Lane::Building | Lane::NeedsYou);
    lane && c.branch.is_some() && !is_inside(s, c)
}

/// Its worker can be stopped from the board.
pub(crate) fn stops(c: &Card) -> bool {
    let over = matches!(c.lane, Lane::Ready | Lane::Done);
    c.worker.is_some() && !c.orchestrator && !over
}

/// It waits for somebody to accept what it causes.
pub(crate) fn waits_accept(c: &Card) -> bool {
    let high = |r: &Report| r.max_axis() >= GATE_AT || r.irreversible;
    let lane = matches!(c.lane, Lane::Inbox | Lane::NeedsYou);
    lane && c.consequences.as_ref().is_some_and(high)
}

/// What is asked does not change under a worker.
pub(crate) fn rewrites(c: &Card) -> bool {
    let lane = matches!(c.lane, Lane::Inbox | Lane::NeedsYou | Lane::Paused);
    lane && c.worker.is_none()
}

/// Sends this, unless the same is on its way.
pub(crate) fn write(s: &mut State, now: f64, command: Command) {
    if !s.model.pending.iter().any(|p| p.command == command) {
        s.send(now, Event::Write(command));
    }
}

/// The same for the card an action is about.
pub(crate) fn write_one(s: &mut State, now: f64, command: impl FnOnce(&Card) -> Command) {
    if let Some(command) = card(s).map(command) {
        write(s, now, command);
    }
}

/// Moves the card. One with a worker, to where the worker lets go of it, asks first.
pub(crate) fn go(s: &mut State, now: f64, lane: Lane) {
    let Some(c) = card(s) else { return };
    if writes::lets_go(lane) && stops(c) {
        s.board.to = Some(lane);
        show(s, Surface::CardStop);
    } else {
        write_one(s, now, |c| writes::move_card(c.id, lane));
    }
}

/// The answer yes of the question that is open.
pub(crate) fn yes(s: &mut State, now: f64) {
    let (open, to) = (s.surface, s.board.to);
    write_one(s, now, |c| {
        let card = c.id;
        match open {
            Some(Surface::CardAccept) => Command::AcknowledgeConsequences {
                card,
                project: None,
            },
            Some(Surface::CardIntegrate) => Command::IntegrateCard { card },
            _ if to == Some(Lane::Paused) => writes::move_card(card, Lane::Paused),
            _ => Command::StopCard { card, reason: None },
        }
    });
    shut(s);
}

/// Records what is written in the box of the open card; without words, or from elsewhere, goes to the box.
pub(crate) fn decide(s: &mut State, tx: &mut Tx) {
    let text = s.board.decision.text.trim().to_string();
    let Some(id) = card(s).map(|c| c.id) else {
        return;
    };
    let open = s.surface == Some(Surface::Card(id));
    if !open || text.is_empty() {
        s.surface = Some(Surface::Card(id));
        s.board.deciding = true;
        tx.focus(DECISION, true);
        return;
    }
    if s.board.decided.is_none() {
        s.board.decided = Some(id);
        write(
            s,
            tx.clock(),
            Command::DecideCard {
                card: id,
                text,
                project: None,
            },
        );
    }
}

/// The key of the box of a decision, and of the one for the orchestrator.
pub(crate) const DECISION: &str = "decision-text";
pub(crate) const ASK: &str = "ask-text";

/// Sends what is written to the orchestrator of the board; without words, goes to the box. When it is not sent it is in the box of its
/// conversation.
pub(crate) fn ask_orchestrator(s: &mut State, tx: &mut Tx) {
    let message = s.board.ask.text.trim().to_string();
    if message.is_empty() {
        tx.focus(ASK, true);
        return;
    }
    let project = s.model.board.clone().unwrap_or_default();
    let Some(to) = project::orchestrator(s, &project) else {
        return;
    };
    let command = Command::Send {
        session_id: to.session_id.clone(),
        message,
        priority: None,
        images: vec![],
        files: vec![],
        uploads: vec![],
    };
    s.board.ask = TextEdit::default();
    s.send(tx.clock(), Event::Write(command));
}

fn fill(s: &mut State) -> bool {
    let full = s.model.card.as_ref().and_then(|c| c.full.shown());
    let Some(c) = full else { return false };
    let code = |id: &i64| {
        let known = s.model.card_of(*id).map(|c| c.code.clone());
        known.unwrap_or_else(|| code::write(None, *id))
    };
    let on: Vec<_> = c.depends_on.iter().map(code).collect();
    s.board.edit = Edit {
        title: TextEdit::new(&c.title),
        spec: TextEdit::new(&c.spec),
        on: TextEdit::new(&on.join(", ")),
        model: TextEdit::new(c.model.as_deref().unwrap_or_default()),
        agent: c.agent.clone().unwrap_or_default(),
        filled: true,
        sent: false,
    };
    true
}

/// The cards whose codes are written in the form; `None` when one of them is no other card of this project.
fn written(s: &State) -> Option<Vec<i64>> {
    let c = card(s)?;
    let words = s.board.edit.on.text.split([',', ' ']);
    let mut all = Vec::new();
    for word in words.filter(|w| !w.is_empty()) {
        let (at, r) = code::refs(word).pop()?;
        let other = s.model.card_of(r.id)?;
        let whole = at.len() == word.len();
        if !whole || other.project != c.project || other.id == c.id {
            return None;
        }
        if !all.contains(&r.id) {
            all.push(r.id);
        }
    }
    Some(all)
}

/// What is wrong in the form, by its message, in the order of its fields: the title, the cards it waits for, the model.
pub(crate) fn wrong(s: &State) -> [Option<&'static str>; 3] {
    let e = &s.board.edit;
    if !e.filled {
        return [None; 3];
    }
    let alone = e.agent.is_empty() && !e.model.text.trim().is_empty();
    [
        e.title.text.trim().is_empty().then_some("why-empty-name"),
        written(s).is_none().then_some("why-card-deps"),
        alone.then_some("why-model-engine"),
    ]
}

/// Saves what changed in the form.
pub(crate) fn save(s: &mut State, now: f64) {
    if !s.board.edit.filled || wrong(s).iter().any(Option::is_some) {
        return;
    }
    let full = s.model.card.as_ref().and_then(|c| c.full.shown());
    let (Some(c), Some(on)) = (full, written(s)) else {
        return;
    };
    let e = &s.board.edit;
    let new = |is: &str, was: &str| (is != was).then(|| is.to_string());
    let text = rewrites(c);
    let command = Command::EditCard {
        card: c.id,
        title: new(e.title.text.trim(), &c.title).filter(|_| text),
        spec: new(&e.spec.text, &c.spec).filter(|_| text),
        urgent: None,
        depends_on: (on != c.depends_on).then_some(on),
        model: new(e.model.text.trim(), c.model.as_deref().unwrap_or_default()),
        agent: new(&e.agent, c.agent.as_deref().unwrap_or_default()),
    };
    let same = Command::EditCard {
        card: c.id,
        title: None,
        spec: None,
        urgent: None,
        depends_on: None,
        model: None,
        agent: None,
    };
    if command != same {
        s.board.edit.sent = true;
        write(s, now, command);
    }
    shut(s);
}

/// The session at work on the card an action is about, while the Host lists it.
pub(crate) fn session(s: &State) -> Option<String> {
    let id = card(s)?.worker.as_deref()?;
    s.model.session(id).map(|i| i.session_id.clone())
}
