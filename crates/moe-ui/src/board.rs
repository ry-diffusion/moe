//! The board of a project and the card that is open: what each lane has, which card an action is about, what was typed for it, and the
//! commands. The words, the shortcuts and the places of the actions are in [`actions`](crate::actions); what they look like is in
//! `view/board.rs` and `view/card.rs`.

use std::collections::{HashMap, HashSet};

use moe_core::bundle::{MAX_MEMBERS, default_bundle_title};
use moe_core::code;
use moe_core::consequences::{GATE_AT, Report};
use moe_kit::{Width, width};
use moe_proto::lanes::{
    BundleOp, DONE_LANE_MAX, Dragged, drawn_bundles, drop_member_on_bundle, drop_on_bundle,
    drop_out_on_lane, joinable_selection, lane_cards, queue_drop, queue_sorted,
};
use moe_proto::{CardLogEntry, CardTalk, Command, DesignRef, Lane};
use rune::{Key, KeyEvent, Mods, TextEdit, Tx};
use rune_kit::Kit;

use crate::app::{State, Surface};
use crate::cards::Card;
use crate::model::{Event, Fetch, Model, Read};
use crate::project;
use crate::sheets;
use crate::tabs;
use crate::writes::{self, End};

/// What the box where work is asked for says before anything is typed: whole, on a phone too.
pub(crate) fn ask_hint(k: &Kit) -> &'static str {
    if width(k) == Width::Compact {
        "board-ask-hint-short"
    } else {
        "board-ask-hint"
    }
}

/// A lane, the cards it draws and how many it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaneOf {
    pub lane: Lane,
    /// What waits for the person's yes (MOE-1589): of the first lane, and apart from it.
    pub draft: bool,
    pub cards: Vec<i64>,
    pub count: usize,
}

impl LaneOf {
    /// What its keys and its name end with.
    pub fn code(&self) -> &'static str {
        match self.draft {
            true => "draft",
            false => self.lane.code(),
        }
    }
}

pub type Lanes = Vec<LaneOf>;

/// Takes the drafts out of the first lane: an issue nobody answered first, the newest before, and each with its parts under it.
fn drafts(inbox: &mut LaneOf, cards: &HashMap<i64, Card>) -> Option<LaneOf> {
    let is = |id: &i64| cards.get(id).is_some_and(|c| c.draft);
    let (mut all, rest): (Vec<i64>, Vec<i64>) = inbox.cards.iter().partition(|id| is(id));
    all.sort_unstable_by_key(|id| {
        let whole = cards[id].part_of.filter(is);
        let first = whole.unwrap_or(*id);
        let waits = cards[&first].answer.is_none();
        let of = std::cmp::Reverse(first);
        (!waits, of, whole.is_some(), writes::part_place(&cards[id]))
    });
    (inbox.count, inbox.cards) = (rest.len(), rest);
    let count = all.len();
    (count > 0).then_some(LaneOf {
        lane: inbox.lane,
        draft: true,
        cards: all,
        count,
    })
}

/// The parts of a board, in their order. What is ready to be integrated is no part: it is still being seen to until it is done, and says so with
/// a mark (MOE-1623).
pub(crate) fn parts_of_board() -> impl Iterator<Item = Lane> {
    Lane::ALL.into_iter().filter(|l| *l != Lane::Ready)
}

/// The part of the board this state is in.
pub(crate) fn part_of(lane: Lane) -> Lane {
    match lane {
        Lane::Ready => Lane::Validating,
        other => other,
    }
}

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
        // The ones that are ready are the next to end, and have a mark that says it.
        if lane == Lane::Validating {
            here.splice(0..0, lane_cards(&all, Lane::Ready.code(), &packs));
        }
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
        LaneOf {
            lane,
            draft: false,
            cards,
            count,
        }
    };
    let mut all: Lanes = parts_of_board().map(of).collect();
    if let Some(drafts) = drafts(&mut all[0], cards) {
        all.insert(0, drafts);
    }
    all
}

/// The card that is open, with what only it was asked for.
#[derive(Debug)]
pub struct OpenCard {
    pub id: i64,
    pub full: Fetch<Card>,
    pub log: Fetch<Vec<CardLogEntry>>,
    /// What is said on it (MOE-1590).
    pub talk: Fetch<CardTalk>,
    /// Its review and its code, for the page in parts.
    pub pr: crate::pr::Data,
}

impl OpenCard {
    pub fn new(id: i64) -> Self {
        Self {
            id,
            full: Fetch::default(),
            log: Fetch::default(),
            talk: Fetch::default(),
            pr: crate::pr::Data::default(),
        }
    }
}

/// What this window remembers of the board.
#[derive(Default)]
pub struct Form {
    pub details: bool,
    /// The card in the place of what was on the screen.
    page: Option<i64>,
    /// What the project is set to is in the place of its cards: this part of it.
    pub settings: Option<Section>,
    /// The report of what a change may cause is open on the page of its issue.
    pub(crate) report: bool,
    /// The draft whose box for a comment was asked for: it has one for its answer already.
    pub(crate) commenting: Option<i64>,
    /// The issue whose older comments were asked for.
    pub(crate) all_talk: Option<i64>,
    /// The draft that was put off from the overview, until all of it is read: the answer says which text it is of.
    pub(crate) later: Option<i64>,
    /// The cards are in columns, not in a list.
    pub columns: bool,
    /// The parts of the list that are not as they start: only what is done starts folded.
    pub(crate) turned: Vec<Lane>,
    /// Which of the cards are shown.
    pub only: Only,
    /// What is looked for in the cards.
    pub query: TextEdit,
    /// The card the keyboard was on last, or whose menu is open.
    pub at: Option<i64>,
    /// Where that menu is. `None`: under its button.
    pub(crate) menu_at: Option<(f32, f32)>,
    /// What was asked of the orchestrator last, from here.
    asked: Option<Asked>,
    /// What is typed for the orchestrator.
    pub ask: TextEdit,
    /// The project what is asked for at the start of the app goes to, when it was picked.
    pub home_to: Option<String>,
    /// What is decided about the open card. Until it ends: the card it was sent for, and the write that has it.
    pub decision: TextEdit,
    decided: Option<(i64, u64)>,
    /// The open card was asked for to decide, so its box has the keyboard.
    pub(crate) deciding: bool,
    /// The question or the form was opened from the open card, which comes back after it.
    back: bool,
    /// The lane a card whose worker stops goes to.
    pub(crate) to: Option<Lane>,
    pub edit: Edit,
    /// The cards that were picked to be put together.
    pub picked: HashSet<i64>,
    /// Where the card that is being dragged would go.
    pub(crate) over: Option<Over>,
}

impl Form {
    /// Of another project or Host: how the issues are shown stays, what was being done to them does not.
    pub(crate) fn of_another(&mut self) -> Self {
        Self {
            details: self.details,
            columns: self.columns,
            only: self.only,
            turned: std::mem::take(&mut self.turned),
            ..Self::default()
        }
    }
}

impl Form {
    /// The page of this issue is over the list, and the keyboard would be on it.
    pub(crate) fn goes_to(&mut self, id: i64) {
        (self.page, self.at) = (Some(id), Some(id));
    }

    /// The issue whose page is open.
    pub(crate) fn issue(&self) -> Option<i64> {
        self.page
    }

    pub(crate) fn has_page(&self) -> bool {
        self.page.is_some()
    }

    /// How the issues are shown is of the window, whichever machine they are of.
    pub(crate) fn shown_as(&mut self, was: &Self) {
        (self.details, self.columns, self.only) = (was.details, was.columns, was.only);
        self.turned.clone_from(&was.turned);
    }
}

/// Where a card that is dragged would go if it were let go now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Over {
    Lane(Lane),
    /// In the line, before this card.
    Before(i64),
    /// In this bundle.
    Into(i64),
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
    /// The card as it was read in full to fill the form. What differs from it is what the person changed: the card itself may
    /// change under the open form.
    pub(crate) was: Option<Card>,
    /// The write that has it.
    sent: Option<u64>,
}

/// The parts of the list that draw no card.
pub fn is_folded(s: &State, lane: Lane) -> bool {
    (lane == Lane::Done) != s.board.turned.contains(&lane)
}

/// A request that became, or is becoming, cards.
#[derive(Clone, Copy, Debug)]
struct Asked {
    /// Unix seconds.
    at: i64,
    /// The orchestrator was seen at work since.
    begun: bool,
    /// And then at rest: what there is of it is on the board.
    ended: bool,
}

/// The orchestrator is still turning the request into cards.
pub fn is_splitting(s: &State) -> bool {
    s.board.asked.is_some_and(|a| !a.ended)
}

/// Made since the last request of this window.
pub(crate) fn is_new(s: &State, c: &Card) -> bool {
    s.board.asked.is_some_and(|a| c.created_at >= a.at)
}

/// Which cards of the board are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Only {
    #[default]
    All,
    /// Somebody works on it, or it waits for one step to be done.
    Active,
    /// It waits for the person.
    Waiting,
    Urgent,
}

impl Only {
    pub const ALL: [Only; 4] = [Only::All, Only::Active, Only::Waiting, Only::Urgent];

    fn has(self, c: &Card) -> bool {
        match self {
            Only::All => true,
            Only::Active => matches!(
                c.lane,
                Lane::Building | Lane::Validating | Lane::NeedsYou | Lane::Ready
            ),
            Only::Waiting => c.lane == Lane::NeedsYou,
            Only::Urgent => c.urgent && c.lane != Lane::Done,
        }
    }
}

/// The parts of what a project is set to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// Whether its work starts by itself, where it runs and how much of it.
    Work,
    Team,
    Rules,
    Base,
    Watch,
    Decisions,
    /// Its name, its icon and its code, its GitHub, and what is done to all of it.
    About,
}

/// This part of the settings of the project, or its cards again.
pub(crate) fn turn_settings(s: &mut State, now: f64, to: Option<Section>) {
    s.board.settings = to;
    let Some(to) = to else { return };
    if to == Section::About {
        s.at_row = s.model.board.as_deref().map(crate::tree::project_key);
    }
    sheets::read(s, now, to);
}

/// The settings of this project, from wherever they are asked for.
pub(crate) fn set_up(s: &mut State, now: f64, project: &str) {
    crate::settings::form::close(s);
    open(s, now, project.to_string());
    turn_settings(s, now, Some(Section::Work));
}

pub(crate) fn fold(s: &mut State, lane: Lane) {
    let turned = &mut s.board.turned;
    match turned.iter().position(|l| *l == lane) {
        Some(at) => _ = turned.remove(at),
        None => turned.push(lane),
    }
}

/// Who does this card: a person, the orchestrator, or the agent at work on it, by its own name when it has one.
pub(crate) fn who(s: &State, c: &Card) -> Option<String> {
    if let Some(login) = &c.person {
        return Some(format!("@{login}"));
    }
    if c.orchestrator {
        return Some(s.i18n.t("orchestrator"));
    }
    let persona = c.persona.as_ref().map(|p| p.name.clone());
    let engine = || {
        let at_work = s.model.session(c.worker.as_deref()?)?;
        Some(crate::talk::agent_name(&at_work.agent).to_string())
    };
    persona.or_else(engine)
}

/// The cards of a lane with every word that is looked for, in the order of the lane.
pub(crate) fn found(s: &State, of: &LaneOf) -> Vec<i64> {
    let finds = crate::actions::has_words(&s.board.query.text);
    let has = |c: &Card| {
        let by = who(s, c).unwrap_or_default();
        finds(&format!("{} {} {by}", c.code, c.title))
    };
    // A bundle is there for the ones in it.
    let is = |id: &i64| {
        let own = s.model.card_of(*id).is_some_and(&has);
        own || members(s, *id).into_iter().any(&has)
    };
    let only = |id: &i64| {
        let own = s.model.card_of(*id).is_some_and(|c| s.board.only.has(c));
        own || members(s, *id).into_iter().any(|c| s.board.only.has(c))
    };
    let all = of.cards.iter().copied().filter(only);
    if s.board.query.text.trim().is_empty() {
        return all.collect();
    }
    all.filter(|id| is(id)).collect()
}

/// Whether something narrows what is shown: then a part with nothing found is not there, and none is folded.
pub fn narrows(s: &State) -> bool {
    s.board.only != Only::All || !s.board.query.text.trim().is_empty()
}

/// The states in the order they are drawn: in the list, what waits for the person comes first.
pub(crate) fn in_list(s: &State) -> impl Iterator<Item = &LaneOf> {
    let first = !s.board.columns;
    let calls = move |of: &&LaneOf| first && (of.draft || of.lane == Lane::NeedsYou);
    let all = &s.model.lanes;
    let rest = all.iter().filter(move |of| !calls(of));
    all.iter().filter(calls).chain(rest)
}

/// The cards of the list in the order they are drawn.
fn order(s: &State) -> Vec<i64> {
    let lanes = in_list(s);
    let shown = lanes.filter(|of| narrows(s) || !is_folded(s, of.lane));
    shown.flat_map(|of| found(s, of)).collect()
}

/// The card after this one in the list, or before it.
pub(crate) fn next(s: &State, id: i64, down: bool) -> Option<i64> {
    let all = order(s);
    let at = all.iter().position(|i| *i == id)?;
    let to = if down {
        at.checked_add(1)
    } else {
        at.checked_sub(1)
    };
    all.get(to?).copied()
}

/// The page of the card after this one, or before it.
pub(crate) fn turn_page(s: &mut State, down: bool) {
    if let Some(to) = page(s).and_then(|id| next(s, id, down)) {
        (s.board.page, s.surface, s.board.at) = (Some(to), None, Some(to));
    }
}

/// The keys of the list, with one card under the keyboard. The arrows and Return are the list's own.
pub(crate) fn keyed(s: &mut State, tx: &mut Tx, id: i64, ev: &KeyEvent) -> bool {
    let Key::Text(c) = &ev.key else {
        return false;
    };
    if ev.mods != Mods::NONE || s.surface.is_some() {
        return false;
    }
    let does = |s: &mut State, tx: &mut Tx, id: &str| {
        if let Some(a) = crate::actions::find(id) {
            a.press(s, tx);
        }
    };
    s.board.at = Some(id);
    match c.to_lowercase().as_str() {
        "j" | "k" => {
            if let Some(to) = next(s, id, c.eq_ignore_ascii_case("j")) {
                tabs::scroll_into_view(s, tx, key(to));
                tabs::focus(s, tx, key(to), true);
            }
        }
        "x" => pick(s, id),
        "u" => does(s, tx, "card-urgent"),
        "s" => state_menu(s, id),
        "c" => tabs::focus(s, tx, ASK, true),
        _ => return false,
    }
    true
}

/// The page of the card, with the menu of its state open.
pub(crate) fn state_menu(s: &mut State, id: i64) {
    s.board.page = Some(id);
    s.settings.picking = Some(STATE.into());
    s.surface = Some(Surface::Choose);
}

/// The key of the menu of the state of a card.
pub(crate) const STATE: &str = "card-state";
/// The button at the foot of the properties that opens the menu of the issue.
pub(crate) const ACTS: &str = "card-acts";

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

/// The parts of this issue, in the order the person gave them, and then by their numbers.
pub(crate) fn parts(s: &State, whole: i64) -> Vec<&Card> {
    let all = s.model.board_cards().into_iter().flat_map(|c| c.values());
    let mut of: Vec<&Card> = all.filter(|c| c.part_of == Some(whole)).collect();
    of.sort_unstable_by_key(|c| writes::part_place(c));
    of
}

/// The steps of the draft this one is a step of, in their order, and its place among them.
pub(crate) fn steps(s: &State, c: &Card) -> Option<(i64, Vec<i64>, usize)> {
    let whole = s.model.card_of(c.part_of?)?;
    let all: Vec<i64> = parts(s, whole.id).iter().map(|c| c.id).collect();
    let at = all.iter().position(|id| *id == c.id)?;
    (c.draft && whole.draft).then_some((whole.id, all, at))
}

/// Puts the step an action is about after or before the one beside it, or with no `down` takes it out of its plan.
pub(crate) fn move_step(s: &mut State, now: f64, down: Option<bool>) {
    let Some((card, mut parts, at)) = card(s).and_then(|c| steps(s, c)) else {
        return;
    };
    match down {
        None => drop(parts.remove(at)),
        Some(true) if at + 1 < parts.len() => parts.swap(at, at + 1),
        Some(false) if at > 0 => parts.swap(at, at - 1),
        Some(_) => return,
    }
    write(s, now, Command::EditParts { card, parts });
}

/// The order the person gave the steps of this issue, as the agent reads it with their yes. Nothing when they changed none.
pub(crate) fn steps_said(s: &State, whole: i64) -> String {
    let all = parts(s, whole);
    if all.iter().all(|c| c.part_pos.is_none()) {
        return String::new();
    }
    let codes: Vec<&str> = all.iter().map(|c| c.code.as_str()).collect();
    let args = [("steps", codes.join(", ").into())];
    format!("\n\n{}", s.i18n.ta("art-plan-steps", &args))
}

/// The members of this bundle, by their numbers.
pub(crate) fn members(s: &State, pack: i64) -> Vec<&Card> {
    let all = s.model.board_cards().into_iter().flat_map(|c| c.values());
    let mut of: Vec<&Card> = all.filter(|c| c.pack_id == Some(pack)).collect();
    of.sort_unstable_by_key(|c| c.id);
    of
}

/// A question or a form about the card in [`Form::at`].
fn asks(open: Surface) -> bool {
    matches!(
        open,
        Surface::CardEdit
            | Surface::CardDesign
            | Surface::CardAccept
            | Surface::CardApprove
            | Surface::CardRefuse
            | Surface::CardStop
            | Surface::CardIntegrate
    )
}

/// The card an action is about: the open one, or else the one the keyboard or the menu is on.
pub(crate) fn card(s: &State) -> Option<&Card> {
    let id = match s.surface {
        Some(Surface::Card(id)) => Some(id),
        Some(open) if asks(open) || open == Surface::CardMenu => s.board.at,
        _ => page(s).or(s.board.at.filter(|_| s.model.board.is_some())),
    };
    s.model.card_of(id?)
}

/// The card whose page is on the screen. A menu or a question over it leaves it there.
pub fn page(s: &State) -> Option<i64> {
    match s.surface {
        Some(Surface::Card(id)) => Some(id),
        _ => s.board.page,
    }
}

/// The page of this card takes the place of what was there.
pub(crate) fn go_to(s: &mut State, id: i64) {
    (s.board.page, s.surface, s.board.at) = (Some(id), None, Some(id));
}

/// The page of this card in a new tab.
pub(crate) fn open_in_tab(s: &mut State, tx: &mut Tx, id: i64) {
    if let Some(of) = s.model.card_of(id).map(|c| c.project.clone()) {
        s.surface = None;
        let place = crate::columns::Place::Issue(id, of);
        crate::columns::open_place(s, tx, place);
    }
}

/// What was there before the card comes back. Whether there was a card.
pub(crate) fn leave(s: &mut State) -> bool {
    let was = page(s).is_some();
    s.board.page = None;
    s.surface.take_if(|open| matches!(open, Surface::Card(_)));
    was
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
        s.board = s.board.of_another();
        // Rules that were being written wait for their own project.
        s.sheets = sheets::Form {
            rules: std::mem::take(&mut s.sheets.rules),
            ..sheets::Form::default()
        };
    }
    s.send(now, Event::Board(project));
}

/// Asks for the card that is open and forgets the one that closed, whatever opened or closed it: the board, the words of a conversation, a key.
pub(crate) fn follow(s: &mut State, now: f64) -> bool {
    let of = s.model.board.clone();
    let works = of.and_then(|of| project::orchestrator(s, &of).map(crate::tree::running));
    if let (Some(a), Some(works)) = (&mut s.board.asked, works) {
        a.ended |= a.begun && !works;
        a.begun |= works;
    }
    s.board.page = page(s);
    let is = match s.surface {
        Some(open) if asks(open) => s.board.at,
        _ => s.board.page,
    };
    let page = is.is_some();
    let is = is.or(s.board.later);
    let mut changed = false;
    if s.model.card.as_ref().map(|c| c.id) != is {
        if page {
            s.board.at = is;
        }
        // The words that were sent wait for their card, and are not for another one.
        let waits = |(card, _): (i64, u64)| is.is_none_or(|id| id == card);
        if !s.board.decided.is_some_and(waits) {
            s.board.decided = None;
            s.board.decision = TextEdit::default();
        }
        changed = s.send(now, Event::Card(is));
        // What the council decided about it is on it.
        let of = is.filter(|_| page).and_then(|id| s.model.card_of(id));
        if let Some(project) = of.map(|c| c.project.clone()) {
            s.send(now, Event::Again(Read::Council(project)));
        }
    }
    s.board.deciding &= s.board.page.is_some();
    let ended = |(_, write): &(i64, u64)| !s.model.pending.iter().any(|p| p.id == *write);
    if let Some((_, write)) = s.board.decided.filter(ended) {
        s.board.decided = None;
        // What was refused is still there to be sent again.
        if !refused(s, write) {
            s.board.decision = TextEdit::default();
        }
        changed = true;
    }
    if s.surface == Some(Surface::CardEdit) && s.board.edit.was.is_none() {
        changed |= fill(s);
    }
    changed
}

/// Whether this very write was not done: the notice of an earlier one, or of another card, may still be there.
pub(crate) fn refused(s: &State, write: u64) -> bool {
    let is = |n: &writes::Notice| n.write == write && !matches!(n.end, End::Done { .. });
    s.model.notices.iter().any(is)
}

/// Asks a question about the card, or opens its form, over what is on the screen.
pub(crate) fn show(s: &mut State, open: Surface) {
    let Some(id) = card(s).map(|c| c.id) else {
        return;
    };
    s.board.back = page(s).is_some();
    let same = s.board.at == Some(id);
    s.board.at = Some(id);
    // What the Host did not take is not typed again.
    let kept = same && s.board.edit.sent.is_some_and(|id| refused(s, id));
    if open == Surface::CardEdit && !kept {
        s.board.edit = Edit::default();
    }
    s.surface = Some(open);
}

/// Closes a question or a form: the card it was asked from is open again.
pub(crate) fn shut(s: &mut State) {
    let back = s.surface.is_some_and(asks) && s.board.back;
    // One about a step of a plan leaves the plan where it is.
    let here = |id: &i64| back && s.board.page.is_none_or(|p| p == *id);
    s.surface = s.board.at.filter(here).map(Surface::Card);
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
    lane && !c.accepted && c.consequences.as_ref().is_some_and(high)
}

/// What is asked does not change under a worker.
pub(crate) fn rewrites(c: &Card) -> bool {
    let lane = matches!(c.lane, Lane::Inbox | Lane::NeedsYou | Lane::Paused);
    lane && c.worker.is_none()
}

/// Sends this, unless the same is on its way. The [`writes::Pending::id`] of the one that has it.
pub(crate) fn write(s: &mut State, now: f64, command: Command) -> u64 {
    if let Some(p) = s.model.pending.iter().find(|p| p.command == command) {
        return p.id;
    }
    s.send(now, Event::Write(command));
    s.model.last_write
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
    if open == Some(Surface::CardRefuse) {
        return crate::pr::refuse(s, now);
    }
    write_one(s, now, |c| {
        let card = c.id;
        match open {
            Some(Surface::CardAccept) => Command::AcknowledgeConsequences {
                card,
                project: None,
            },
            Some(Surface::CardIntegrate) => Command::IntegrateCard { card },
            Some(Surface::CardApprove) => writes::move_card(card, Lane::Ready),
            _ if to == Some(Lane::Paused) => writes::move_card(card, Lane::Paused),
            _ => Command::StopCard { card, reason: None },
        }
    });
    shut(s);
}

/// Publishes what is written in the box of the open card as a comment; without words, or from elsewhere, goes to the box.
pub(crate) fn decide(s: &mut State, tx: &mut Tx) {
    let text = s.board.decision.text.trim().to_string();
    let Some(id) = card(s).map(|c| c.id) else {
        return;
    };
    let open = page(s) == Some(id);
    // The box is with the conversation, also when the code or the review is in sight.
    if text.is_empty() && crate::pr::has_parts(s, id) {
        s.pr.part.insert(id, crate::pr::Part::Talk);
        s.board.commenting = Some(id);
    }
    if !open || text.is_empty() {
        s.surface = Some(Surface::Card(id));
        s.board.deciding = true;
        tabs::focus(s, tx, DECISION, true);
        return;
    }
    if s.board.decided.is_none() {
        let command = Command::CommentCard {
            card: id,
            text,
            reply_to: None,
            file: None,
            line: None,
            quote: None,
        };
        s.board.decided = Some((id, write(s, tx.clock(), command)));
    }
}

/// Tries again the answer of a member, or, with no comment, the reading of the impact.
pub(crate) fn retry(s: &mut State, now: f64, card: i64, comment: Option<i64>) {
    write(s, now, Command::RetryComment { card, comment });
}

/// Marks the issue with a member of the council, or takes the mark out.
pub(crate) fn mark_member(s: &mut State, now: f64, card: i64, member: &str, on: bool) {
    let command = Command::MarkCardMember {
        card,
        member: member.into(),
        on,
    };
    write(s, now, command);
}

/// The key of the box of a decision, and of the one for the orchestrator.
pub(crate) const DECISION: &str = "decision-text";
pub(crate) const ASK: &str = "ask-text";

/// Sends what is written to the orchestrator of the board; without words, goes to the box. When it is not sent it is in the box of its
/// conversation.
pub(crate) fn ask_orchestrator(s: &mut State, tx: &mut Tx) {
    let project = s.model.board.clone().unwrap_or_default();
    ask_in(s, tx, &project);
}

/// The same to the one of this project.
pub(crate) fn ask_in(s: &mut State, tx: &mut Tx, project: &str) {
    let message = s.board.ask.text.trim().to_string();
    if message.is_empty() {
        tabs::focus(s, tx, ASK, true);
        return;
    }
    let Some(to) = project::orchestrator(s, project) else {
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
    s.board.asked = Some(Asked {
        at: crate::tree::unix_now(),
        begun: false,
        ended: false,
    });
    s.send(tx.clock(), Event::Write(command));
}

/// The projects with an orchestrator to ask, in the order of the list.
pub(crate) fn asked_projects(s: &State) -> Vec<String> {
    asked_in(&s.model)
}

/// The same of any machine.
pub(crate) fn asked_in(m: &Model) -> Vec<String> {
    let Some(of) = m.grouped() else {
        return Vec::new();
    };
    let layout = of.layout.clone().unwrap_or_default();
    let all = layout.sections(&of.projects).into_iter();
    all.flat_map(|s| s.projects)
        .filter(|p| project::orchestrator_in(m, p).is_some())
        .collect()
}

/// What is asked at the start goes to this project, of this machine, with what was typed so far.
pub(crate) fn ask_at(s: &mut State, now: f64, n: usize, project: String) {
    if n != s.in_use() {
        let typed = std::mem::take(&mut s.board.ask);
        s.take_up(now, n);
        s.board.ask = typed;
    }
    s.board.home_to = Some(project);
}

/// The one that what is asked at the start goes to: the one picked, or the first.
pub(crate) fn asks_of(s: &State) -> Option<String> {
    let all = asked_projects(s);
    let picked = s.board.home_to.clone().filter(|p| all.contains(p));
    picked.or_else(|| all.into_iter().next())
}

/// Sends it to the orchestrator of that project, and goes to the issues, where what comes of it shows.
pub(crate) fn ask_from_home(s: &mut State, tx: &mut Tx) {
    if s.board.ask.text.trim().is_empty() {
        return;
    }
    if let Some(to) = asks_of(s) {
        s.send(tx.clock(), Event::Focus(Some(to.clone())));
        open(s, tx.clock(), to);
        ask_orchestrator(s, tx);
    }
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
        on: TextEdit::new(on.join(", ")),
        model: TextEdit::new(c.model.as_deref().unwrap_or_default()),
        agent: c.agent.clone().unwrap_or_default(),
        was: Some(c.clone()),
        sent: None,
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
    if e.was.is_none() {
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
    if wrong(s).iter().any(Option::is_some) {
        return;
    }
    let e = &s.board.edit;
    let (Some(c), Some(on)) = (&e.was, written(s)) else {
        return;
    };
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
        s.board.edit.sent = Some(write(s, now, command));
    }
    shut(s);
}

/// The session at work on the card an action is about, while the Host lists it.
pub(crate) fn session(s: &State) -> Option<String> {
    let id = card(s)?.worker.as_deref()?;
    s.model.session(id).map(|i| i.session_id.clone())
}

/// Whether the card may be put in a bundle now.
pub(crate) fn joins(c: &Card) -> bool {
    Dragged::from(c).free
}

/// Picks the card to be put together with others, or leaves it.
pub(crate) fn pick(s: &mut State, id: i64) {
    if !s.board.picked.remove(&id) && s.model.card_of(id).is_some_and(joins) {
        s.board.picked.insert(id);
    }
}

/// The picked cards that still may be put together, and the one an action is about.
fn together(s: &State) -> Vec<i64> {
    let of = card(s);
    of.map_or_else(Vec::new, |c| {
        joinable_selection(&cards(s), &s.board.picked, c)
    })
}

pub(crate) fn fits(s: &State) -> bool {
    together(s).len() <= MAX_MEMBERS
}

/// The picked cards that may go in the bundle an action is about.
pub(crate) fn picked(s: &State) -> Vec<i64> {
    let joins = |id: &&i64| s.model.card_of(**id).is_some_and(joins);
    let mut all: Vec<i64> = s.board.picked.iter().filter(joins).copied().collect();
    all.sort_unstable();
    all
}

/// Puts the picked cards and this one in a new bundle.
pub(crate) fn bundle(s: &mut State, now: f64) {
    let all = together(s);
    let of: Vec<&Card> = all.iter().filter_map(|id| s.model.card_of(*id)).collect();
    let Some(project) = of.first().map(|c| c.project.clone()) else {
        return;
    };
    let titles: Vec<&str> = of.iter().map(|c| c.title.as_str()).collect();
    let title = default_bundle_title(&s.i18n, &titles);
    let command = Command::CreateBundle {
        project,
        title,
        spec: String::new(),
        cards: all,
    };
    s.board.picked.clear();
    write(s, now, command);
}

/// Puts the picked cards in the bundle an action is about.
pub(crate) fn join(s: &mut State, now: f64) {
    let (cards, Some(pack)) = (picked(s), card(s).map(|c| c.id)) else {
        return;
    };
    s.board.picked.clear();
    write(s, now, change(BundleOp::Add { pack, cards }));
}

/// Takes the card out of its bundle.
pub(crate) fn take_out(s: &mut State, now: f64) {
    if let Some((card, pack)) = card(s).and_then(|c| Some((c.id, c.pack_id?))) {
        write(s, now, change(BundleOp::Remove { pack, card }));
    }
}

/// A change of a bundle that is there.
fn change(op: BundleOp) -> Command {
    let (bundle, add, remove) = match op {
        BundleOp::Add { pack, cards } => (pack, cards, vec![]),
        BundleOp::Remove { pack, card } => (pack, vec![], vec![card]),
        BundleOp::Create { .. } => unreachable!("a new bundle is made by `bundle`"),
    };
    Command::EditBundle {
        bundle,
        add,
        remove,
        note: None,
    }
}

/// The cards that wait in line, as they are drawn.
fn line(s: &State) -> Vec<i64> {
    let mut lanes = s.model.lanes.iter();
    let first = lanes.find(|l| l.lane == Lane::Inbox && !l.draft);
    let waits = |id: &i64| {
        let c = s.model.card_of(*id);
        c.is_some_and(|c| c.queue_place.is_some())
    };
    let all = first.into_iter().flat_map(|l| l.cards.iter().copied());
    all.filter(waits).collect()
}

/// Whether what card `id` does when it is let go over this one is about this one. When it is not, the lane under it takes the card.
pub(crate) fn card_takes(s: &State, id: i64, target: i64) -> bool {
    let line = line(s);
    let both = line.contains(&id) && line.contains(&target);
    id == target || both || into(s, id, target).is_some()
}

fn into(s: &State, id: i64, target: i64) -> Option<BundleOp> {
    let (from, pack) = (
        Dragged::from(s.model.card_of(id)?),
        s.model.card_of(target)?,
    );
    drop_on_bundle(pack, from).or_else(|| drop_member_on_bundle(pack, from))
}

/// Where the card would go over this one: `None` when nothing would change.
pub(crate) fn over_card(s: &State, id: i64, target: i64) -> Option<Over> {
    if into(s, id, target).is_some() {
        return Some(Over::Into(target));
    }
    queue_drop(&line(s), id, Some(target)).map(|_| Over::Before(target))
}

/// The same over a lane.
pub(crate) fn over_lane(s: &State, id: i64, lane: Lane) -> Option<Over> {
    let c = s.model.card_of(id)?;
    let member = is_inside(s, c) && lane == Lane::Inbox;
    let last = c.lane == lane && queue_drop(&line(s), id, None).is_some();
    (part_of(c.lane) != lane || member || last).then_some(Over::Lane(lane))
}

/// Lets go of the card there. What cannot be is asked too, and the Host says why.
pub(crate) fn let_go(s: &mut State, now: f64, id: i64, over: Option<Over>) {
    s.board.over = None;
    let Some(over) = over else { return };
    (s.surface, s.board.at) = (None, Some(id));
    let Some(c) = card(s) else { return };
    let place = |target| {
        let order = queue_drop(&line(s), id, target)?;
        let at = order.iter().position(|c| *c == id)?;
        u32::try_from(at + 1).ok()
    };
    let command = match over {
        Over::Into(pack) => into(s, id, pack).map(change),
        Over::Before(target) => place(Some(target)).map(|n| Command::QueueCard {
            card: id,
            position: Some(n),
        }),
        Over::Lane(lane) if is_inside(s, c) => Some(
            drop_out_on_lane(Dragged::from(c), lane.code())
                .map_or_else(|| writes::move_card(id, lane), change),
        ),
        Over::Lane(lane) if lane == c.lane => place(None).map(|_| Command::QueueCard {
            card: id,
            position: None,
        }),
        Over::Lane(lane) => return go(s, now, lane),
    };
    if let Some(command) = command {
        write(s, now, command);
    }
}

/// Opens the frames that can be linked to the card.
pub(crate) fn design(s: &mut State, now: f64) {
    if let Some(project) = card(s).map(|c| c.project.clone()) {
        show(s, Surface::CardDesign);
        s.send(now, Event::Again(Read::Frames(project)));
    }
}

/// Opens this one of the frames the card is made from, large.
pub(crate) fn compare(s: &mut State, n: usize) {
    let Some(c) = card(s) else { return };
    let project = c.project.clone();
    if let Some(f) = c.frames.get(n).cloned() {
        crate::design::open_ref(s, project, f.doc, f.frame, None);
    }
}

pub(crate) fn link(s: &mut State, now: f64, frame: DesignRef) {
    write_one(s, now, |c| Command::LinkDesign {
        card: c.id,
        design: vec![frame],
    });
    shut(s);
}
