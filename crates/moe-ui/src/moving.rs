//! A conversation goes to another computer (MOE-1610, ADR 0238, docs/state-machines/move.md). Two Hosts never talk to each other, and this window
//! is on both: it asks each for its steps, one at a time, and takes what one gives to the other. It may fall at any moment, so it keeps nothing
//! of its own on the disk: each Host knows where its side is, and a window that opens reads both and says what was left in the middle.
//!
//! The package, the receipt and the proofs are here only between the answer that brings them and the request that takes them. None is written in
//! the log, and a step that has to be asked for again begins where they are given again.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use moe_proto::{
    Command, Envelope, ErrorCode, Event, MoveAsked, MoveDropped, MoveHeld, MoveLook, MovePackage,
    MovePiece, MoveProof, MoveReceipt, MoveSide, MoveState, MoveWait, Moves, ProtoError, Reason,
    Reply, RequestId, Response, SecretText,
};

use crate::app::State;
use crate::held::Health;
use crate::model::{LEADS_AFTER, STEP_AFTER};
use crate::tree::{Going, Goings, unix_now};

/// The most times in a row a piece may bring nothing, and the steps be decided again, before the person is told.
const TRIES: u32 = 5;

/// What a request was for.
enum Want {
    Sides,
    Asked(u64),
    Look(u64),
    Step(u64),
    /// Nobody waits for its answer.
    Nothing,
}

struct Answer {
    machine: usize,
    want: Want,
    /// An error that no Host said: the line fell, and what was asked for may have been done or not.
    lost: bool,
    answer: Result<Reply, ProtoError>,
}

/// What one machine says of its moves.
#[derive(Default)]
struct Side {
    /// Nothing changed there since it was asked for.
    fresh: bool,
    asking: bool,
    /// Not before this.
    again: f64,
    /// When to ask though nothing was said: no Host tells that a window that led went away.
    led: Option<f64>,
    /// One may begin there. Off, what it says of the ones it has still holds.
    on: bool,
    host: String,
    moves: Vec<MoveSide>,
}

#[derive(Default)]
pub struct Moving {
    /// The name this window leads by.
    window: String,
    sides: BTreeMap<usize, Side>,
    asked: HashMap<(usize, RequestId), Want>,
    answers: VecDeque<Answer>,
    /// What the person is told before one goes.
    pub before: Option<Before>,
    /// The person went on from where it goes to how it goes, and sees the names of what stays.
    pub(crate) sure: bool,
    pub(crate) unfolded: bool,
    /// The ones this window leads.
    pub trips: Vec<Trip>,
    /// How the last ones ended, until somebody takes it.
    pub ended: Vec<Ended>,
    /// How many of them the person was told of.
    said: usize,
    count: u64,
    /// The moves that ended here, each with the machines whose list still says the time before.
    past: HashMap<String, Vec<usize>>,
    /// When it last looked at everything: what was due by then waits for an answer or for a machine, and not for the clock.
    looked: f64,
}

/// A conversation that may go, as the two computers said. Nothing changed yet.
pub struct Before {
    no: u64,
    pub from: usize,
    pub session: String,
    pub to: usize,
    /// The account of the engine there.
    pub profile: Option<String>,
    pub asked: Option<Result<MoveAsked, ProtoError>>,
    pub look: Option<Result<MoveLook, ProtoError>>,
    /// Where it goes on there.
    pub project: Option<String>,
    /// Why it did not begin, when the person said to go. Nothing changed.
    pub refused: Option<ProtoError>,
    /// The question to the origin is on its way.
    asking: bool,
    /// When to ask it again: something of the conversation is at work, or the line fell.
    again: Option<f64>,
    /// The last time the destination was asked: an answer from before is of another computer, or of another account.
    looked: u64,
    /// One of the two could not take part since they were asked, so what they said does not hold.
    cut: bool,
}

/// How a conversation would go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// Something of it is at work: it waits for these.
    Waits(Vec<MoveWait>),
    Whole,
    /// The person says: whole, or with its summary. `other`: the engine is on another account there; if not, one of the two is not known.
    Asks {
        other: bool,
    },
    /// Only with its summary, because the engine is not there, or what it remembers is not found here.
    NoEngine,
    NoFile,
    /// The other computer has no project of its repository.
    NoProject,
}

/// Why a move that began does not go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// One of the two computers is not reached. It goes on by itself when it is.
    Away,
    /// Another window leads it.
    Led,
    Refused(ProtoError),
    /// What the two say of it does not fit together.
    Lost,
}

/// Where a move is, for who looks at it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Packing,
    Carrying {
        done: u64,
        of: u64,
    },
    Arriving,
    /// The origin stops, and the destination goes on.
    Ending,
    GivingUp,
}

/// What is asked for next, with what it takes from one to the other.
enum Step {
    Leave(Box<MoveLook>, Option<bool>),
    LeadFrom,
    LeadTo,
    /// Looks at where both are, and decides.
    Plan,
    Pack,
    /// How much of the package is there.
    Held,
    Read(u64),
    Put(u64, SecretText),
    Receive,
    Close(MoveReceipt),
    Open(SecretText),
    Settle,
    GiveUp,
    Drop(SecretText),
}

/// The step that was asked for last. What it carried is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    Leave,
    LeadFrom,
    LeadTo,
    Plan,
    Pack,
    Held,
    Read,
    Put(u64),
    Receive,
    Close,
    Open,
    Settle,
    GiveUp,
    Drop,
}

/// A move this window leads.
pub struct Trip {
    no: u64,
    /// Empty until the origin said it.
    pub id: String,
    pub from: usize,
    /// Unknown while no machine of this window is the one it goes to.
    pub to: Option<usize>,
    /// The ids the two have in a move, once they said them: one that is in the account again has another number in this window.
    hosts: [String; 2],
    /// The conversation at the origin.
    pub session: String,
    project: String,
    profile: Option<String>,
    words: bool,
    gives_up: bool,
    /// The origin was asked to close: there is no way back from here.
    closes: bool,
    /// The key it has there.
    there: String,
    size: u64,
    sha256: String,
    held: u64,
    tries: u32,
    next: Option<Step>,
    at: At,
    going: bool,
    waits: f64,
    beat: f64,
    pub stop: Option<Stop>,
}

/// How a move that this window led ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    Went {
        from: usize,
        session: String,
        to: usize,
        there: String,
    },
    /// It was given up. `folder`: what somebody changed there, and stays.
    Stayed {
        from: usize,
        session: String,
        folder: Option<String>,
    },
}

/// A move that is in the middle and no trip of this window takes on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Half {
    pub id: String,
    /// The conversation at the origin and the one at the destination, each with its machine, when they are seen.
    pub from: Option<(usize, String)>,
    pub to: Option<(usize, String)>,
    /// What may be done about it from here, now.
    pub finish: bool,
    pub give_up: bool,
    /// Another window is at it.
    pub led: bool,
}

/// What a move does to a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hold {
    Leaving,
    /// It goes on there, when that machine is one of this window.
    Moved {
        machine: Option<usize>,
        session: String,
    },
    Waiting,
}

/// How a conversation that a move holds is, for who looks at it on one of the two computers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Is {
    /// `key` and `phase` are of the move this window leads; without them, another one does.
    Goes {
        to: Option<usize>,
        key: Option<String>,
        phase: Option<Phase>,
        may_stay: bool,
    },
    Stuck(Stuck),
    Went {
        machine: Option<usize>,
        session: String,
    },
    Came,
}

/// A move that waits for the person, or for a computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stuck {
    pub key: String,
    /// The other of the two computers, when this window has it.
    pub other: Option<usize>,
    /// The one that is looked at is where it goes to.
    pub arrives: bool,
    /// `None`: nobody is at it, as when Moe closed in the middle.
    pub why: Option<Stop>,
    /// The origin gave it away already: it does not come back.
    pub closed: bool,
    /// What may be done now from here.
    pub finish: bool,
    pub give_up: bool,
}

fn lost() -> ProtoError {
    ProtoError::new(ErrorCode::NotAvailable, "not connected")
}

impl Moving {
    /// What came from a machine. What this module asked for is taken, and nobody else sees it.
    pub(crate) fn heard(&mut self, machine: usize, env: Envelope) -> Option<Envelope> {
        match &env.event {
            Event::MovesChanged | Event::Resync { .. } => {
                if let Some(side) = self.sides.get_mut(&machine) {
                    side.fresh = false;
                }
                return Some(env);
            }
            Event::Reply { id, .. } | Event::Error { id: Some(id), .. }
                if self.asked.contains_key(&(machine, *id)) => {}
            _ => return Some(env),
        }
        let (id, lost, answer) = match env.event {
            Event::Reply { id, reply } => (id, false, Ok(reply)),
            Event::Error {
                id: Some(id),
                error,
            } => {
                // A Host that refuses with this code says why.
                let lost =
                    env.seq == 0 && error.code == ErrorCode::NotAvailable && error.reason.is_none();
                (id, lost, Err(error))
            }
            _ => return None,
        };
        let want = self.asked.remove(&(machine, id))?;
        self.answers.push_back(Answer {
            machine,
            want,
            lost,
            answer,
        });
        None
    }

    /// The client of this machine is another from now on, or the machine is gone: the one before answers nothing more.
    pub(crate) fn cut(&mut self, machine: usize) {
        for (_, want) in self.asked.extract_if(|(n, _), _| *n == machine) {
            self.answers.push_back(Answer {
                machine,
                want,
                lost: true,
                answer: Err(lost()),
            });
        }
        if let Some(side) = self.sides.get_mut(&machine) {
            side.fresh = false;
        }
    }

    /// How many machines said that moves are on there.
    pub fn on(&self) -> usize {
        self.sides.values().filter(|s| s.on).count()
    }

    fn row(&self, machine: usize, id: &str, out: bool) -> Option<&MoveSide> {
        let side = self.sides.get(&machine)?;
        side.moves.iter().find(|m| m.out == out && m.id == id)
    }

    /// The machine that has this id in a move.
    fn machine(&self, host: &str) -> Option<usize> {
        let mut all = self.sides.iter();
        all.find(|(_, s)| !host.is_empty() && s.host == host)
            .map(|(n, _)| *n)
    }

    /// The next time the clock matters.
    pub(crate) fn due(&self) -> f64 {
        let trip = |t: &Trip| match (t.going, &t.stop, &t.next) {
            (true, ..) => t.beat + LEADS_AFTER,
            (_, None | Some(Stop::Away), Some(_)) => t.waits,
            _ => f64::INFINITY,
        };
        let side = |s: &Side| match (s.fresh, s.asking) {
            (true, _) => s.led.unwrap_or(f64::INFINITY),
            (false, false) => s.again,
            (false, true) => f64::INFINITY,
        };
        let sides = self.sides.values().map(side);
        let before = self.before.as_ref().filter(|b| !b.asking);
        let before = before.and_then(|b| b.again);
        let all = self.trips.iter().map(trip).chain(sides).chain(before);
        all.filter(|at| *at > self.looked)
            .fold(f64::INFINITY, f64::min)
    }
}

impl Before {
    fn looks(&self, asked: &MoveAsked) -> Command {
        Command::LookMove {
            repository: asked.repository.clone(),
            agent: asked.agent.clone(),
            profile: self.profile.clone(),
        }
    }

    /// How it would go. `None` while one of the two did not answer, or refused.
    pub fn how(&self) -> Option<How> {
        let asked = self.asked.as_ref()?.as_ref().ok()?;
        if !asked.waits.is_empty() {
            return Some(How::Waits(asked.waits.clone()));
        }
        let look = self.look.as_ref()?.as_ref().ok()?;
        Some(match (&asked.account, &look.account) {
            _ if look.projects.is_empty() => How::NoProject,
            _ if !look.engine => How::NoEngine,
            _ if !asked.remembers => How::NoFile,
            (Some(here), Some(there)) if here == there => How::Whole,
            (Some(_), Some(_)) => How::Asks { other: true },
            _ => How::Asks { other: false },
        })
    }
}

impl Trip {
    /// Going on from nothing but its id, as after a fall.
    fn of(no: u64, id: String, from: usize, to: Option<usize>, session: String) -> Self {
        Self {
            no,
            id,
            from,
            to,
            hosts: Default::default(),
            session,
            project: String::new(),
            profile: None,
            words: false,
            gives_up: false,
            closes: false,
            there: String::new(),
            size: 0,
            sha256: String::new(),
            held: 0,
            tries: 0,
            next: Some(Step::LeadFrom),
            at: At::Plan,
            going: false,
            waits: 0.0,
            beat: 0.0,
            stop: None,
        }
    }

    /// What it is called by, here: its conversation, until the origin says its id.
    pub fn key(&self) -> &str {
        if self.id.is_empty() {
            &self.session
        } else {
            &self.id
        }
    }

    pub fn phase(&self) -> Phase {
        if self.gives_up {
            return Phase::GivingUp;
        }
        match self.at {
            At::Held | At::Read | At::Put(_) => Phase::Carrying {
                done: self.held,
                of: self.size,
            },
            At::Receive if !self.closes => Phase::Arriving,
            _ if self.closes => Phase::Ending,
            _ => Phase::Packing,
        }
    }

    /// It may still be given up: the origin was not asked to close.
    pub fn may_stay(&self) -> bool {
        !self.closes && !self.gives_up
    }

    /// From the beginning of what is known: who leads, and where both are.
    fn again(&mut self) {
        self.next = Some(if self.id.is_empty() {
            Step::Plan
        } else {
            Step::LeadFrom
        });
        self.going = false;
    }
}

fn is_on(s: &State, n: usize) -> bool {
    s.machine(n).is_some() && s.health(n) == Health::On
}

fn send(s: &mut State, n: usize, command: Command, want: Want) {
    let client = if n == s.in_use() {
        s.client.0.as_mut()
    } else {
        let held = s.held.all.get_mut(&n);
        held.and_then(|m| m.client.0.as_mut())
    };
    let Some(client) = client else {
        s.moving.answers.push_back(Answer {
            machine: n,
            want,
            lost: true,
            answer: Err(lost()),
        });
        return;
    };
    let id = client.send(command);
    s.moving.asked.insert((n, id), want);
}

/// Asks the two computers how this conversation would go to the other one. Nothing changes.
pub fn look(s: &mut State, from: usize, session: String, to: usize) {
    s.moving.count += 1;
    let no = s.moving.count;
    let ask = Command::AskMove {
        session_id: session.clone(),
    };
    s.moving.before = Some(Before {
        no,
        from,
        session,
        to,
        profile: None,
        asked: None,
        look: None,
        project: None,
        refused: None,
        asking: true,
        again: None,
        looked: 0,
        cut: false,
    });
    send(s, from, ask, Want::Asked(no));
}

/// The other computer it would go to. What the origin said holds.
pub fn choose(s: &mut State, to: usize) {
    if let Some(b) = s.moving.before.as_mut() {
        (b.to, b.refused) = (to, None);
        with_profile(s, None);
    }
}

/// The person goes away from the question. Nothing began.
pub fn forget(s: &mut State) {
    if !begins(s) {
        s.moving.before = None;
    }
}

/// The person said to go, and the origin did not answer yet.
pub fn begins(s: &State) -> bool {
    let before = s.moving.before.as_ref();
    before.is_some_and(|b| s.moving.trips.iter().any(|t| t.no == b.no))
}

/// The project of this conversation, when it is one that may go: the person's own, which no move holds.
fn goes_from(s: &State, n: usize, session: &str) -> Option<String> {
    let m = s.machine(n)?;
    let info = m.session(session)?;
    let own = info.parent.is_none() && !crate::view::is_group(info);
    let own = own && !crate::tree::in_chats(info);
    let place = info.place.as_ref();
    let own = own && place.is_some_and(|p| p.role == "chat" && p.card.is_none() && p.hub.is_none());
    let free = own && m.going(session).is_none();
    free.then(|| crate::tree::project_of(info, m.grouped()))
}

/// Where this conversation could go. Empty when it is not one that goes.
pub fn around_of(s: &State, n: usize, session: &str) -> Vec<Place> {
    let of = goes_from(s, n, session);
    of.map_or_else(Vec::new, |project| around(s, n, &project))
}

/// Asks the person where this conversation goes, with the first computer that is there picked.
pub(crate) fn ask(s: &mut State, now: f64, session: String) {
    let from = s.in_use();
    let all = around_of(s, from, &session).into_iter();
    let Some(to) = all.filter(|p| p.barred.is_none()).map(|p| p.machine).next() else {
        return;
    };
    (s.moving.sure, s.moving.unfolded) = (false, false);
    look(s, from, session, to);
    s.surface = Some(crate::app::Surface::MoveTo);
    for n in [from, to] {
        who_is_in(s, now, n);
    }
}

/// Who is signed in to the engines of that computer, for the question about the account.
fn who_is_in(s: &mut State, now: f64, n: usize) {
    use crate::model::{Event, Read};
    use crate::settings::Ask;
    let unread = s.machine(n).is_some_and(|m| m.set.accounts.load.is_idle());
    if unread && is_on(s, n) {
        s.send_to(now, n, Event::Again(Read::Settings(Ask::Accounts)));
    }
}

/// The person picks another computer.
pub(crate) fn pick(s: &mut State, now: f64, to: usize) {
    if s.moving.before.as_ref().is_some_and(|b| b.to != to) && !begins(s) {
        choose(s, to);
        who_is_in(s, now, to);
    }
}

/// This conversation came here by a move, and this computer has not the agent that runs it, as its engines say.
pub(crate) fn lacks_agent(s: &State, id: &str) -> bool {
    let agent = s.model.session(id).map(|i| i.agent.as_str());
    let all = s.model.set.accounts.shown();
    came(s, id)
        && all.is_some_and(|a| {
            a.engines
                .iter()
                .any(|e| agent == Some(&e.agent) && e.path.is_none())
        })
}

fn came(s: &State, id: &str) -> bool {
    let side = s.moving.sides.get(&s.in_use());
    let here = |m: &MoveSide| !m.out && m.state == MoveState::Open && m.session_id == id;
    side.is_some_and(|side| side.moves.iter().any(here))
}

/// Asks which engines are here while a conversation that came is on screen, before the person writes to an agent that is not.
fn looks_for_agents(s: &mut State, now: f64) {
    let m = &s.model;
    let shown = m.columns.all.iter().map(|c| c.key.as_str());
    if shown.chain(m.open.as_deref()).any(|id| came(s, id)) {
        who_is_in(s, now, s.in_use());
    }
}

/// Asks both again, when one of them did not say.
pub(crate) fn look_again(s: &mut State) {
    if let Some(b) = s.moving.before.as_ref().filter(|_| !begins(s)) {
        let (from, session, to) = (b.from, b.session.clone(), b.to);
        look(s, from, session, to);
    }
}

/// Closes the question when the conversation goes, and tells what happened while the person looked at something else.
pub(crate) fn settle(s: &mut State, now: f64) -> bool {
    use crate::app::Surface;
    looks_for_agents(s, now);
    let mut changed = false;
    let open = s.surface == Some(Surface::MoveTo);
    if open && s.moving.before.is_none() {
        s.surface = None;
        changed = true;
    }
    if !open
        && !begins(s)
        && let Some(b) = s.moving.before.take()
    {
        if let Some(error) = b.refused {
            if let Some(m) = s.machine_mut(b.from) {
                m.not_moved(error);
            }
            changed = true;
        }
    }
    let first = s.moving.said.min(s.moving.ended.len());
    for end in s.moving.ended[first..].to_vec() {
        // The card of the conversation says it to who looks at it.
        let seen = |n: usize, key: &str| n == s.in_use() && s.model.open.as_deref() == Some(key);
        match end {
            Ended::Went { from, session, .. } if !seen(from, &session) => {
                s.machine_mut(from).map(|m| m.moved(None));
            }
            Ended::Stayed {
                from,
                folder: Some(folder),
                ..
            } => {
                s.machine_mut(from).map(|m| m.moved(Some(folder)));
            }
            _ => {}
        }
        changed = true;
    }
    s.moving.said = s.moving.ended.len();
    changed
}

/// The line to one of the two fell, so nothing is known of why.
pub fn is_lost(error: &ProtoError) -> bool {
    error.code == ErrorCode::NotAvailable && error.reason.is_none()
}

/// A computer that has the same project, and why a conversation does not go there now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub machine: usize,
    /// The folder of the project there.
    pub folder: String,
    pub barred: Option<Barred>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Barred {
    /// It is not reached.
    Away,
    /// The switch of moves is off there.
    Off,
}

/// Where the conversations of this project could go: every other computer that has it. Empty while the switch is off here.
pub fn around(s: &State, from: usize, project: &str) -> Vec<Place> {
    if !is_on(s, from) || !is_allowed(s, from) {
        return Vec::new();
    }
    let all = crate::twins::places(s, from, project).into_iter();
    let all = all.filter(|p| p.0 != from);
    let all = all.map(|(machine, folder, _)| Place {
        machine,
        folder,
        barred: match () {
            () if !is_on(s, machine) => Some(Barred::Away),
            () if !is_allowed(s, machine) => Some(Barred::Off),
            () => None,
        },
    });
    all.collect()
}

/// Whether conversations may leave this machine and come to it, as its switch is.
pub fn is_allowed(s: &State, n: usize) -> bool {
    let put = s.machine(n).and_then(|m| m.puts_moves());
    put.unwrap_or_else(|| s.moving.sides.get(&n).is_some_and(|m| m.on))
}

/// The machines this conversation may go to: the ones that are there, have the same project, and where moves are on, as here.
pub fn places(s: &State, from: usize, project: &str) -> Vec<usize> {
    let on = |n: usize| s.moving.sides.get(&n).is_some_and(|m| m.on) && is_on(s, n);
    if !on(from) {
        return Vec::new();
    }
    let all = crate::twins::places(s, from, project).into_iter();
    all.map(|p| p.0).filter(|n| *n != from && on(*n)).collect()
}

/// It goes, as the person saw. `whole` is their answer, when they were asked or chose. False when there is nothing to begin.
pub fn go(s: &mut State, whole: Option<bool>) -> bool {
    let out = s.moving.before.as_ref().map(|b| barred(s, b).is_some());
    let Some(b) = s.moving.before.as_mut().filter(|_| out == Some(false)) else {
        return false;
    };
    let waits = matches!(&b.asked, Some(Ok(a)) if a.waits.is_empty());
    let (Some(Ok(look)), Some(project), true) = (&b.look, &b.project, waits) else {
        return false;
    };
    if s.moving
        .trips
        .iter()
        .any(|t| (t.from, &t.session) == (b.from, &b.session))
    {
        return false;
    }
    b.refused = None;
    let mut trip = Trip::of(b.no, String::new(), b.from, Some(b.to), b.session.clone());
    (trip.project, trip.profile) = (project.clone(), b.profile.clone());
    trip.next = Some(Step::Leave(Box::new(look.clone()), whole));
    tracing::info!(
        from = b.from,
        to = b.to,
        "a conversation goes to another machine"
    );
    s.moving.trips.push(trip);
    true
}

/// Looks at the other account of the engine there.
pub fn with_profile(s: &mut State, profile: Option<String>) {
    let Some(b) = s.moving.before.as_mut() else {
        return;
    };
    b.profile = profile;
    (b.look, b.project, b.looked) = (None, None, 0);
    // The answer of the origin asks the destination.
    if !b.asking {
        looks(s);
    }
}

/// Asks the destination, once the origin said that nothing has to be waited for.
fn looks(s: &mut State) {
    s.moving.count += 1;
    let no = s.moving.count;
    let Some(b) = s.moving.before.as_mut() else {
        return;
    };
    let Some(Ok(asked)) = b
        .asked
        .as_ref()
        .filter(|a| matches!(a, Ok(a) if a.waits.is_empty()))
    else {
        return;
    };
    let (to, look) = (b.to, b.looks(asked));
    b.looked = no;
    send(s, to, look, Want::Look(no));
}

/// Why it cannot begin now, whatever the two said before: one of them, with what it lacks.
pub(crate) fn barred(s: &State, b: &Before) -> Option<(usize, Barred)> {
    let all = [b.from, b.to];
    let away = all.into_iter().find(|n| !is_on(s, *n));
    let off = || all.into_iter().find(|n| !is_allowed(s, *n));
    let away = away.map(|n| (n, Barred::Away));
    away.or_else(|| off().map(|n| (n, Barred::Off)))
}

/// What the two said is of before one of them was out, so they are asked again when both are there. The person says again what goes.
fn asks_anew(s: &mut State) -> bool {
    let Some(b) = s.moving.before.as_ref().filter(|_| !begins(s)) else {
        return false;
    };
    let (out, cut) = (barred(s, b).is_some(), b.cut);
    if !out && cut {
        let refused = b.refused.clone();
        look_again(s);
        s.moving.sure = false;
        if let Some(b) = s.moving.before.as_mut() {
            b.refused = refused;
        }
    } else if let Some(b) = s.moving.before.as_mut() {
        b.cut = out;
    }
    out != cut
}

/// It did not go. Who said to go is told in the question, or in a notice when that one is over or is of another conversation by now.
fn stayed(s: &mut State, t: &Trip, error: ProtoError) {
    match s.moving.before.as_mut().filter(|b| b.no == t.no) {
        Some(b) => b.refused = Some(error),
        None => {
            if let Some(m) = s.machine_mut(t.from) {
                m.not_moved(error);
            }
        }
    }
}

/// Asks the origin again what it waits for, so that the question is of now.
fn ask_again(s: &mut State, now: f64) {
    let waits = |b: &&mut Before| b.again.is_some_and(|at| now >= at) && !b.asking;
    let Some(b) = s.moving.before.as_mut().filter(waits) else {
        return;
    };
    (b.asking, b.again) = (true, None);
    let ask = Command::AskMove {
        session_id: b.session.clone(),
    };
    let (from, no) = (b.from, b.no);
    send(s, from, ask, Want::Asked(no));
}

/// Finishes one that was left in the middle, or that stopped. `words`: with its summary, when what the engine remembers cannot be put there.
pub fn finish(s: &mut State, id: &str, words: bool) -> bool {
    let Some(at) = take_on(s, id) else {
        return false;
    };
    let trip = &mut s.moving.trips[at];
    trip.words = words;
    true
}

/// The conversation stays where it was. False when it is too late.
pub fn give_up(s: &mut State, id: &str) -> bool {
    let late = |t: &Trip| t.key() == id && t.closes;
    if s.moving.trips.iter().any(late) {
        return false;
    }
    let Some(at) = take_on(s, id) else {
        return false;
    };
    s.moving.trips[at].gives_up = true;
    true
}

/// What stopped and is not to go on from here goes off the screen. Each Host keeps its side.
pub fn leave(s: &mut State, id: &str) {
    let stopped = |t: &Trip| t.key() == id && t.stop.is_some() && !t.going;
    s.moving.trips.retain(|t| !stopped(t));
}

/// The trip of this move, which begins here when it is one that was left in the middle.
fn take_on(s: &mut State, id: &str) -> Option<usize> {
    if let Some(at) = s.moving.trips.iter().position(|t| t.key() == id) {
        let trip = &mut s.moving.trips[at];
        if trip.stop.take().is_some() {
            trip.tries = 0;
            trip.waits = 0.0;
            trip.again();
        }
        return Some(at);
    }
    let half = halves(s).into_iter().find(|h| h.id == id)?;
    let (from, session) = half.from?;
    let row = s.moving.row(from, id, true)?;
    let to = half.to.map(|t| t.0).or_else(|| s.moving.machine(&row.to));
    s.moving.count += 1;
    s.moving
        .trips
        .push(Trip::of(s.moving.count, id.into(), from, to, session));
    Some(s.moving.trips.len() - 1)
}

/// The moves that were left in the middle, by this window or another, and what may be done about each.
pub fn halves(s: &State) -> Vec<Half> {
    let mut all: BTreeMap<&str, (Option<(usize, &MoveSide)>, Option<(usize, &MoveSide)>)> =
        BTreeMap::new();
    for (n, side) in &s.moving.sides {
        for m in &side.moves {
            let both = all.entry(&m.id).or_default();
            *(if m.out { &mut both.0 } else { &mut both.1 }) = Some((*n, m));
        }
    }
    let of = |(id, (out, into)): (
        &str,
        (Option<(usize, &MoveSide)>, Option<(usize, &MoveSide)>),
    )| {
        use MoveState as M;
        let of_trip = |t: &Trip| {
            let packs = out.is_some_and(|o| (o.0, &o.1.session_id) == (t.from, &t.session));
            t.id == id || t.id.is_empty() && packs
        };
        if s.moving.trips.iter().any(of_trip) {
            return None;
        }
        let there = into.map(|i| i.1.state);
        let here = out.map(|o| o.1.state);
        let comes = matches!(there, Some(M::Arriving | M::Waiting));
        let (finish, give_up) = match here {
            // Only who began it reads the package; once it is there, nobody has to.
            Some(M::Packing | M::Packed) => (
                out.is_some_and(|o| o.1.mine) || there == Some(M::Waiting),
                true,
            ),
            Some(M::Moved) if matches!(there, Some(M::Open)) => return None,
            Some(M::Moved) => (there == Some(M::Waiting), false),
            Some(M::Undone) if comes => (false, true),
            // Its origin is not seen from here, or says what this Moe does not know.
            None | Some(M::Unknown) if comes => (false, false),
            _ => return None,
        };
        let to = into.map(|i| i.0).or_else(|| s.moving.machine(&out?.1.to));
        let here = out.is_some_and(|o| is_on(s, o.0));
        let reached = here && to.is_some_and(|n| is_on(s, n));
        let of = |side: Option<(usize, &MoveSide)>| side.map(|(n, m)| (n, m.session_id.clone()));
        Some(Half {
            id: id.into(),
            from: of(out),
            to: of(into),
            finish: finish && reached,
            give_up: give_up && here,
            led: [out, into].into_iter().flatten().any(|m| m.1.led),
        })
    };
    all.into_iter().filter_map(of).collect()
}

/// What a move does to this conversation, when one does.
pub fn hold(s: &State, machine: usize, session: &str) -> Option<Hold> {
    use MoveState as M;
    let side = s.moving.sides.get(&machine)?;
    let mine = || side.moves.iter().filter(|m| m.session_id == session);
    // One that came and left again is held by the way out.
    let out = mine().filter(|m| m.out).find_map(|m| match m.state {
        M::Packing | M::Packed => Some(Hold::Leaving),
        M::Undone => None,
        _ => Some(Hold::Moved {
            machine: s.moving.machine(&m.to),
            session: m.other.clone(),
        }),
    });
    let into = || {
        let mut all = mine().filter(|m| !m.out);
        all.any(|m| !matches!(m.state, M::Open | M::Undone))
            .then_some(Hold::Waiting)
    };
    out.or_else(into)
}

/// How a move holds this conversation, when one does. `halves` is what [`halves`] says.
fn how(s: &State, halves: &[Half], machine: usize, session: &str) -> Option<Is> {
    let here = |t: &&Trip| (t.from, t.session.as_str()) == (machine, session);
    let there = |t: &&Trip| t.to == Some(machine) && !t.there.is_empty() && t.there == session;
    let trips = || s.moving.trips.iter();
    let trip = trips().find(here).or_else(|| trips().find(there));
    if let Some(t) = trip {
        let arrives = !here(&t);
        let led = t.stop == Some(Stop::Led);
        return Some(match &t.stop {
            None | Some(Stop::Led) if arrives => Is::Came,
            None | Some(Stop::Led) => Is::Goes {
                to: t.to,
                key: (!led).then(|| t.key().to_string()),
                phase: (!led).then(|| t.phase()),
                may_stay: !led && t.may_stay(),
            },
            Some(why) => {
                let reached = |n: Option<usize>| n.is_some_and(|n| is_on(s, n));
                let both = reached(Some(t.from)) && reached(t.to);
                Is::Stuck(Stuck {
                    key: t.key().into(),
                    other: if arrives { Some(t.from) } else { t.to },
                    arrives,
                    why: Some(why.clone()),
                    closed: t.closes,
                    finish: both && !t.gives_up,
                    give_up: !t.closes && reached(Some(t.from)),
                })
            }
        });
    }
    let of = |side: &Option<(usize, String)>| {
        let side = side.as_ref();
        side.is_some_and(|(n, key)| (*n, key.as_str()) == (machine, session))
    };
    let half = halves.iter().find(|h| of(&h.from) || of(&h.to));
    if let Some(h) = half.filter(|h| !s.moving.past.contains_key(&h.id)) {
        let arrives = !of(&h.from);
        let other = if arrives { &h.from } else { &h.to };
        let other = other.as_ref().map(|o| o.0);
        let row = h.from.as_ref();
        let row = row.and_then(|(n, _)| s.moving.row(*n, &h.id, true));
        let to = || s.moving.machine(&row?.to);
        return Some(match h.led {
            true if arrives => Is::Came,
            true => Is::Goes {
                to: other.or_else(to),
                key: None,
                phase: None,
                may_stay: false,
            },
            false => Is::Stuck(Stuck {
                key: h.id.clone(),
                other: if arrives { other } else { other.or_else(to) },
                arrives,
                why: None,
                closed: row.is_some_and(|m| m.state == MoveState::Moved),
                finish: h.finish,
                give_up: h.give_up,
            }),
        });
    }
    Some(match hold(s, machine, session)? {
        Hold::Leaving => Is::Goes {
            to: None,
            key: None,
            phase: None,
            may_stay: false,
        },
        Hold::Moved { machine, session } => Is::Went { machine, session },
        Hold::Waiting => Is::Came,
    })
}

/// How a move holds this conversation, when one does.
pub fn is(s: &State, machine: usize, session: &str) -> Option<Is> {
    s.machine(machine)?.going(session)?;
    how(s, &halves(s), machine, session)
}

/// Says to each machine which of its conversations a move holds, so that its lists, what it counts and its box have it.
fn tell(s: &mut State) -> bool {
    let mut changed = false;
    let halves = halves(s);
    let names = crate::connection::names(s);
    let all: Vec<usize> = s.machines().iter().map(|m| m.0).collect();
    for n in all {
        let mut held: BTreeSet<&str> = BTreeSet::new();
        for t in &s.moving.trips {
            held.extend((t.from == n).then_some(t.session.as_str()));
            held.extend((t.to == Some(n) && !t.there.is_empty()).then_some(t.there.as_str()));
        }
        let side = s.moving.sides.get(&n).into_iter();
        held.extend(side.flat_map(|m| &m.moves).map(|m| m.session_id.as_str()));
        let going = |key: &str| {
            Some(match how(s, &halves, n, key)? {
                Is::Goes { .. } => Going::Goes,
                Is::Stuck(_) => Going::Stuck,
                Is::Came => Going::Came,
                Is::Went { machine, .. } => {
                    let name = machine.and_then(|n| names.get(n).cloned());
                    Going::Went(name.unwrap_or_else(|| s.i18n.t("move-elsewhere")))
                }
            })
        };
        let now: Goings = held
            .into_iter()
            .filter_map(|key| Some((key.to_string(), going(key)?)))
            .collect();
        changed |= s.machine_mut(n).is_some_and(|m| m.goes(now));
    }
    changed
}

/// Before each frame, after what came from every machine: takes the answers, asks for what comes next, and never waits. True when what is told
/// of a move changed.
pub(crate) fn follow(s: &mut State, now: f64) -> bool {
    let mut changed = false;
    s.moving.looked = now;
    // An answer may bring another at once, when there is no client to ask.
    for _ in 0..64 {
        while let Some(answer) = s.moving.answers.pop_front() {
            changed = true;
            takes(s, now, answer);
        }
        changed |= asks_anew(s);
        ask_again(s, now);
        changed |= ask_sides(s, now);
        let went = drive(s, now);
        changed |= went;
        if !went && s.moving.answers.is_empty() {
            break;
        }
    }
    changed | tell(s)
}

fn ask_sides(s: &mut State, now: f64) -> bool {
    let all: Vec<_> = s.machines().iter().map(|m| m.0).collect();
    let all: Vec<_> = all.into_iter().map(|n| (n, is_on(s, n))).collect();
    let was = s.moving.sides.len();
    s.moving.sides.retain(|n, _| all.iter().any(|a| a.0 == *n));
    let changed = s.moving.sides.len() != was;
    for (n, on) in all {
        let side = s.moving.sides.entry(n).or_default();
        side.fresh &= on && side.led.is_none_or(|at| at > now);
        if on && !side.fresh && !side.asking && side.again <= now {
            side.led = None;
            (side.fresh, side.asking) = (true, true);
            send(s, n, Command::ListMoves, Want::Sides);
        }
    }
    changed
}

fn takes(s: &mut State, now: f64, a: Answer) {
    let Answer {
        machine,
        want,
        lost,
        answer,
    } = a;
    match want {
        Want::Nothing => {}
        Want::Sides => {
            let Some(side) = s.moving.sides.get_mut(&machine) else {
                return;
            };
            side.asking = false;
            match read::<Moves>(answer) {
                Ok(all) => {
                    if s.moving.window.is_empty() {
                        // No other connection of that Host has the number, and no other run of it the time.
                        let host: String = all.host.chars().take(16).collect();
                        s.moving.window = format!("{host}-{}-{}", all.client, unix_now());
                    }
                    // One that changed since it was asked for is asked again.
                    if side.fresh {
                        s.moving.past.retain(|_, of| {
                            of.retain(|n| *n != machine);
                            !of.is_empty()
                        });
                    }
                    let led = all.moves.iter().any(|m| m.led);
                    side.led = led.then_some(now + LEADS_AFTER);
                    (side.on, side.host, side.moves) = (all.on, all.host, all.moves);
                    late(s, machine);
                    if let Some(m) = s.machine_mut(machine) {
                        m.set.moves = None;
                    }
                }
                // What it said before is still what is known.
                // A conversation may be leaving there, or too much was asked for.
                Err(e) if lost || is_busy(&e) => {
                    (side.fresh, side.again) = (false, now + STEP_AFTER);
                }
                // Off, or of a Moe from before this: there is nothing to show.
                Err(_) => (side.on, side.moves) = (false, Vec::new()),
            }
        }
        Want::Asked(no) => {
            let Some(b) = s.moving.before.as_mut().filter(|b| b.no == no) else {
                return;
            };
            let answer = read::<MoveAsked>(answer);
            let waits = match &answer {
                Ok(asked) => !asked.waits.is_empty(),
                Err(error) => lost || is_busy(error),
            };
            b.again = waits.then_some(now + STEP_AFTER);
            b.refused.take_if(|e| e.reason == Some(Reason::MoveWaits));
            (b.asking, b.asked) = (false, Some(answer));
            looks(s);
        }
        Want::Look(no) => {
            let look = read::<MoveLook>(answer);
            let Some(b) = s.moving.before.as_ref().filter(|b| b.looked == no) else {
                return;
            };
            let (from, to) = (b.from, b.to);
            let twin = s.machine(from).and_then(|m| {
                let session = m.session(&b.session)?;
                let project = crate::tree::project_of(session, m.projects.shown());
                let all = crate::twins::places(s, from, &project).into_iter();
                all.filter(|p| p.0 == to).map(|p| p.1).next()
            });
            let project = look.as_ref().ok().and_then(|l| {
                let is = |p: &&String| twin.as_ref() == Some(*p);
                l.projects.iter().find(is).or(l.projects.first()).cloned()
            });
            if let Some(b) = s.moving.before.as_mut() {
                (b.look, b.project) = (Some(look), project);
            }
        }
        Want::Step(no) => {
            let Some(at) = s.moving.trips.iter().position(|t| t.no == no) else {
                return;
            };
            s.moving.trips[at].going = false;
            match answer {
                Ok(reply) => went(s, now, at, reply),
                Err(error) => did_not(s, now, at, lost, error),
            }
        }
    }
}

fn read<T: Response>(answer: Result<Reply, ProtoError>) -> Result<T, ProtoError> {
    answer.and_then(Reply::into_response)
}

/// The step that was asked for is done: what comes after it.
fn went(s: &mut State, now: f64, at: usize, reply: Reply) {
    let t = &mut s.moving.trips[at];
    let next = match t.at {
        At::Leave => reply.into_response::<MovePackage>().map(|p| {
            t.id = p.id;
            s.moving.before.take_if(|b| b.no == t.no);
            // The origin has this window as the one that leads already.
            Step::LeadTo
        }),
        // A computer that is off keeps nobody from giving up at the origin.
        At::LeadFrom => Ok(Step::LeadTo),
        At::LeadTo => {
            // What is known of both may be from before this one led.
            for n in [Some(t.from), t.to].into_iter().flatten() {
                if let Some(side) = s.moving.sides.get_mut(&n) {
                    side.fresh = false;
                }
            }
            Ok(Step::Plan)
        }
        At::Pack => reply.into_response::<MovePackage>().map(|p| {
            (t.size, t.sha256) = (p.size, p.sha256);
            Step::Held
        }),
        At::Held => reply
            .into_response::<MoveHeld>()
            .map(|h| carries(t, h.bytes)),
        At::Put(was) => reply.into_response::<MoveHeld>().map(|h| {
            t.tries = if h.bytes > was { 0 } else { t.tries + 1 };
            carries(t, h.bytes)
        }),
        At::Read => reply.into_response::<MovePiece>().map(|p| {
            // It ended before its size.
            t.tries += u32::from(p.data.0.is_empty());
            Step::Put(t.held, p.data)
        }),
        At::Receive => reply.into_response::<MoveReceipt>().map(|r| {
            t.there.clone_from(&r.key);
            Step::Close(r)
        }),
        At::Close => reply
            .into_response::<MoveProof>()
            .map(|p| Step::Open(p.proof)),
        At::Open => Ok(Step::Settle),
        At::Settle => return end(s, at, None),
        At::GiveUp => match reply.into_response::<MoveProof>() {
            // Nobody knows where it went, so there is nobody to tell.
            Ok(_) if t.to.is_none() => return end(s, at, None),
            p => p.map(|p| Step::Drop(p.proof)),
        },
        At::Drop => {
            let folder = reply.into_response::<MoveDropped>().ok();
            return end(s, at, folder.and_then(|d| d.folder));
        }
        At::Plan => return,
    };
    match next {
        Ok(_) if t.tries > TRIES => stops(s, now, at, Stop::Lost),
        Ok(next) => t.next = Some(next),
        Err(error) => stops(s, now, at, Stop::Refused(error)),
    }
}

/// What comes after this much of the package is there.
fn carries(t: &mut Trip, held: u64) -> Step {
    t.held = held;
    if held >= t.size {
        Step::Receive
    } else {
        Step::Read(held)
    }
}

fn is_busy(e: &ProtoError) -> bool {
    e.reason == Some(Reason::MoveBusy) || e.code == ErrorCode::RateLimited
}

/// A request that was on its way when the line fell may get there after the person was told that it did not go. What is said of it then is that
/// it was left in the middle.
fn late(s: &mut State, machine: usize) {
    // The same while its answer is missing: with the other computer out too, nothing else would say that it began.
    let begins = begins(s);
    let Some(side) = s.moving.sides.get(&machine) else {
        return;
    };
    let goes = |b: &mut Before| {
        let mut all = side.moves.iter().filter(|m| m.out && m.mine);
        b.from == machine
            && (b.refused.is_some() || begins)
            && all.any(|m| {
                m.session_id == b.session
                    && matches!(m.state, MoveState::Packing | MoveState::Packed)
            })
    };
    s.moving.before.take_if(goes);
}

/// The step was not done, or nobody knows.
fn did_not(s: &mut State, now: f64, at: usize, lost: bool, error: ProtoError) {
    let packing = packs(s, at);
    let t = &mut s.moving.trips[at];
    tracing::info!(id = t.id, at = ?t.at, lost, code = ?error.code, reason = ?error.reason, "a step of a move was not done");
    if lost {
        return stops(s, now, at, Stop::Away);
    }
    // It said no, so it goes on there.
    t.closes &= t.at != At::Close;
    let busy = is_busy(&error);
    match (t.at, error.reason) {
        // What it carried was not kept, so it is asked for where it is given.
        _ if busy => {
            t.waits = now + STEP_AFTER;
            t.next = Some(match t.at {
                At::LeadFrom => Step::LeadFrom,
                At::LeadTo => Step::LeadTo,
                At::Pack => Step::Pack,
                At::Held | At::Read | At::Put(_) => Step::Held,
                At::Receive | At::Close | At::Open => Step::Receive,
                At::Settle => Step::Settle,
                At::GiveUp | At::Drop => Step::GiveUp,
                At::Leave | At::Plan => Step::Plan,
            });
        }
        // Nothing began: the person is told where they said to go.
        (At::Leave, _) => {
            let t = s.moving.trips.remove(at);
            if let Some(b) = s.moving.before.as_mut().filter(|b| b.no == t.no) {
                // Something of it began since it was asked.
                b.again = (error.reason == Some(Reason::MoveWaits)).then_some(now);
            }
            stayed(s, &t, error);
        }
        // It is open there already, and all that is missing is to say it.
        (At::Settle, _) => end(s, at, None),
        // It is still being packed for the connection this window had before.
        (At::LeadFrom, Some(Reason::MoveLed)) if packing => {
            (t.next, t.waits) = (Some(Step::LeadFrom), now + STEP_AFTER);
            let from = t.from;
            if let Some(side) = s.moving.sides.get_mut(&from) {
                side.fresh = false;
            }
        }
        (At::LeadFrom | At::LeadTo, Some(Reason::MoveLed)) => stops(s, now, at, Stop::Led),
        // The Host opened again and knows of nobody who leads, or somebody else did a step.
        (_, Some(Reason::MoveLed | Reason::MoveWrongState)) if t.tries < TRIES => {
            t.tries += 1;
            t.waits = now + STEP_AFTER;
            t.again();
        }
        _ => stops(s, now, at, Stop::Refused(error)),
    }
}

/// The origin says it is packing this one for who this window is.
fn packs(s: &State, at: usize) -> bool {
    let t = &s.moving.trips[at];
    let row = s.moving.row(t.from, &t.id, true);
    row.is_some_and(|m| m.mine && m.state == MoveState::Packing)
}

fn stops(s: &mut State, now: f64, at: usize, why: Stop) {
    let t = &mut s.moving.trips[at];
    let (away, id) = (why == Stop::Away, t.id.clone());
    t.stop = Some(why);
    t.again();
    t.waits = now + STEP_AFTER;
    // Another window may take it on while the person decides here.
    if away || id.is_empty() {
        return;
    }
    for n in [Some(t.from), t.to].into_iter().flatten() {
        let (id, window) = (id.clone(), s.moving.window.clone());
        let leaves = Command::LeadMove {
            id,
            window,
            on: false,
        };
        if is_on(s, n) {
            send(s, n, leaves, Want::Nothing);
        }
    }
}

fn end(s: &mut State, at: usize, folder: Option<String>) {
    let t = s.moving.trips.remove(at);
    tracing::info!(id = t.id, gave_up = t.gives_up, "a move ended");
    let (from, session) = (t.from, t.session);
    if !t.id.is_empty() {
        let both = [Some(from), t.to].into_iter().flatten();
        s.moving.past.insert(t.id, both.collect());
    }
    s.moving.ended.push(match t.to {
        Some(to) if !t.gives_up => Ended::Went {
            from,
            session,
            to,
            there: t.there,
        },
        _ => Ended::Stayed {
            from,
            session,
            folder,
        },
    });
}

/// Asks for the next step of each, when it is its time.
fn drive(s: &mut State, now: f64) -> bool {
    let mut changed = false;
    let all: Vec<u64> = s.moving.trips.iter().map(|t| t.no).collect();
    for no in all {
        let Some(at) = s.moving.trips.iter().position(|t| t.no == no) else {
            continue;
        };
        found_again(s, at);
        if s.moving.trips[at].to.is_none() {
            let t = &s.moving.trips[at];
            let row = s.moving.row(t.from, &t.id, true);
            s.moving.trips[at].to = row.and_then(|m| s.moving.machine(&m.to));
        }
        let t = &s.moving.trips[at];
        let (from, to) = (t.from, t.to);
        if t.going {
            if now >= t.beat + LEADS_AFTER && !t.id.is_empty() {
                s.moving.trips[at].beat = now;
                for n in [Some(from), to].into_iter().flatten() {
                    if is_on(s, n) {
                        let lead = leads(s, at);
                        send(s, n, lead, Want::Nothing);
                    }
                }
            }
            continue;
        }
        if now < t.waits {
            continue;
        }
        match t.stop {
            None => {}
            Some(Stop::Away) => {
                let gives_up = t.gives_up;
                let there = to.is_some_and(|n| is_on(s, n));
                // To give it up, the origin is enough until it is done there.
                let done = gives_up && undone(s, at);
                if !is_on(s, from) || !there && (!gives_up || done) {
                    continue;
                }
                s.moving.trips[at].stop = None;
                changed = true;
            }
            Some(_) => continue,
        }
        changed |= steps(s, now, at);
    }
    changed
}

/// Who left the account and is in it again is the same Host, under another number.
fn found_again(s: &mut State, at: usize) {
    let t = &s.moving.trips[at];
    let (mut numbers, mut hosts) = ([Some(t.from), t.to], t.hosts.clone());
    for (n, host) in numbers.iter_mut().zip(&mut hosts) {
        let Some(was) = *n else { continue };
        if s.machine(was).is_none() {
            *n = s.moving.machine(host).or(*n);
        } else if let Some(side) = s.moving.sides.get(&was).filter(|m| !m.host.is_empty()) {
            host.clone_from(&side.host);
        }
    }
    let t = &mut s.moving.trips[at];
    (t.from, t.to, t.hosts) = (numbers[0].unwrap_or(t.from), numbers[1], hosts);
}

fn undone(s: &State, at: usize) -> bool {
    let t = &s.moving.trips[at];
    let row = s.moving.row(t.from, &t.id, true);
    row.is_some_and(|m| m.state == MoveState::Undone)
}

fn leads(s: &State, at: usize) -> Command {
    Command::LeadMove {
        id: s.moving.trips[at].id.clone(),
        window: s.moving.window.clone(),
        on: true,
    }
}

fn steps(s: &mut State, now: f64, at: usize) -> bool {
    let t = &mut s.moving.trips[at];
    let Some(mut next) = t.next.take() else {
        return false;
    };
    // The person changed their mind: nothing more goes there. Who leads is asked first all the same.
    let past = !matches!(
        next,
        Step::Leave(..) | Step::LeadFrom | Step::LeadTo | Step::Plan | Step::GiveUp | Step::Drop(_)
    );
    if t.gives_up && !t.closes && past {
        next = Step::GiveUp;
    }
    if matches!(next, Step::Plan) {
        match plans(s, at) {
            Plan::Wait => {
                s.moving.trips[at].next = Some(Step::Plan);
                return false;
            }
            Plan::Do(step) => next = step,
            Plan::End => {
                end(s, at, None);
                return true;
            }
            Plan::Stop(why) => {
                stops(s, now, at, why);
                return true;
            }
            Plan::Never => {
                let t = s.moving.trips.remove(at);
                stayed(s, &t, lost());
                return true;
            }
        }
    }
    let lead = leads(s, at);
    let window = s.moving.window.clone();
    let there = s.moving.trips[at].to.filter(|n| is_on(s, *n));
    let t = &mut s.moving.trips[at];
    let id = t.id.clone();
    let (to, at_step, command) = match next {
        Step::Leave(to, whole) => {
            let command = Command::LeaveMove {
                session_id: t.session.clone(),
                window,
                to: *to,
                project: t.project.clone(),
                profile: t.profile.clone(),
                whole,
            };
            (None, At::Leave, command)
        }
        Step::LeadFrom => (None, At::LeadFrom, lead),
        Step::LeadTo if t.gives_up && there.is_none() => {
            t.next = Some(Step::Plan);
            let from = t.from;
            if let Some(side) = s.moving.sides.get_mut(&from) {
                side.fresh = false;
            }
            return true;
        }
        Step::LeadTo => (t.to, At::LeadTo, lead),
        Step::Plan => return false,
        Step::Pack => (None, At::Pack, Command::PackMove { id }),
        Step::Held => {
            let (offset, size, data) = (0, t.size, SecretText::default());
            let put = Command::PutMove {
                id,
                offset,
                size,
                data,
            };
            (t.to, At::Held, put)
        }
        Step::Read(offset) => (None, At::Read, Command::ReadMove { id, offset }),
        Step::Put(offset, data) => {
            let size = t.size;
            let put = Command::PutMove {
                id,
                offset,
                size,
                data,
            };
            (t.to, At::Put(offset), put)
        }
        Step::Receive => {
            let receive = Command::ReceiveMove {
                id,
                size: t.size,
                sha256: t.sha256.clone(),
                project: t.project.clone(),
                profile: t.profile.clone(),
                words: t.words,
            };
            (t.to, At::Receive, receive)
        }
        Step::Close(receipt) => {
            t.closes = true;
            (None, At::Close, Command::CloseMove { receipt })
        }
        Step::Open(proof) => (t.to, At::Open, Command::OpenMove { id, proof }),
        Step::Settle => (None, At::Settle, Command::SettleMove { id }),
        Step::GiveUp => (None, At::GiveUp, Command::GiveUpMove { id }),
        Step::Drop(proof) => (t.to, At::Drop, Command::DropMove { id, proof }),
    };
    let of_origin = !matches!(
        at_step,
        At::LeadTo | At::Held | At::Put(_) | At::Receive | At::Open | At::Drop
    );
    let Some(n) = (if of_origin { Some(t.from) } else { to }) else {
        stops(s, now, at, Stop::Away);
        return true;
    };
    (t.at, t.going, t.beat) = (at_step, true, now);
    let no = t.no;
    send(s, n, command, Want::Step(no));
    true
}

enum Plan {
    /// One of the two did not say yet where it is.
    Wait,
    Do(Step),
    End,
    Stop(Stop),
    /// The origin never began it.
    Never,
}

/// Decides from where both are, and from nothing this window remembers.
fn plans(s: &mut State, at: usize) -> Plan {
    use MoveState as M;
    let t = &s.moving.trips[at];
    let said = |n: usize| s.moving.sides.get(&n).is_some_and(|m| m.fresh && !m.asking);
    let there = t.to.filter(|n| is_on(s, *n));
    if !is_on(s, t.from) || there.is_none() && !t.gives_up {
        return Plan::Stop(Stop::Away);
    }
    if !said(t.from) || there.is_some_and(|n| !said(n)) {
        return Plan::Wait;
    }
    if t.id.is_empty() {
        // The line fell before the origin said the id.
        let side = s.moving.sides.get(&t.from);
        let began = |m: &&MoveSide| {
            m.out
                && m.mine
                && m.session_id == t.session
                && matches!(m.state, M::Packing | M::Packed)
        };
        let Some(id) = side
            .and_then(|m| m.moves.iter().find(began))
            .map(|m| m.id.clone())
        else {
            return Plan::Never;
        };
        let t = &mut s.moving.trips[at];
        t.id = id;
        // The answer was lost and it began all the same: the question is over, as with the answer.
        let no = t.no;
        s.moving.before.take_if(|b| b.no == no);
        return Plan::Do(Step::LeadFrom);
    }
    let Some(out) = s.moving.row(t.from, &t.id, true).cloned() else {
        return Plan::Stop(Stop::Lost);
    };
    let into = there.and_then(|n| s.moving.row(n, &t.id, false));
    let into = into.map(|m| (m.state, m.session_id.clone()));
    let t = &mut s.moving.trips[at];
    (t.size, t.sha256) = (out.size, out.sha256);
    (t.project, t.profile) = (out.project, out.profile);
    t.closes &= !matches!(out.state, M::Packing | M::Packed);
    if let Some((_, key)) = &into {
        t.there.clone_from(key);
    }
    let into = into.map(|i| i.0);
    match (out.state, into) {
        (M::Packing | M::Packed, Some(M::Open)) => Plan::Stop(Stop::Lost),
        (M::Packing | M::Packed, _) if t.gives_up => Plan::Do(Step::GiveUp),
        (M::Packed, Some(M::Waiting)) => Plan::Do(Step::Receive),
        (M::Packing | M::Packed, None | Some(M::Arriving)) => Plan::Do(Step::Pack),
        (M::Moved | M::Settled, _) => {
            // It is over there, whatever was asked for here meanwhile.
            (t.closes, t.gives_up) = (true, false);
            match into {
                Some(M::Waiting) => Plan::Do(Step::Receive),
                Some(M::Open) if out.state == M::Moved => Plan::Do(Step::Settle),
                Some(M::Open) => Plan::End,
                None if there.is_none() => Plan::Stop(Stop::Away),
                _ => Plan::Stop(Stop::Lost),
            }
        }
        (M::Undone, Some(M::Arriving | M::Waiting)) => {
            t.gives_up = true;
            Plan::Do(Step::GiveUp)
        }
        // A piece of the package may be there.
        (M::Undone, _) if t.gives_up => Plan::Do(Step::GiveUp),
        (M::Undone, _) => {
            t.gives_up = true;
            Plan::End
        }
        _ => Plan::Stop(Stop::Lost),
    }
}
