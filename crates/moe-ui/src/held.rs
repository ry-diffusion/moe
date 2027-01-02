//! The machines this window is on at once (ADR 0233): one is in use, and all that the screen does is of it; the others are held, each with its
//! own model and its own client, and go on with their lists. To go to another one is to change which is in use: nothing is read again.
//! The machine in use is in [`State`] itself, so what only knows one machine is right as it is.

use std::collections::BTreeMap;

use moe_proto::Peer;
use moe_proto::client::Link;
use rune::Tx;

use crate::app::{Connection, InUse, State, Surface};
use crate::model::{Effect, Event, Model, step};
use crate::{board, changes, code, create, files, group, inside, panel, project, settings, sheets};
use crate::{tasks, term, views};

/// What is of one machine, while another is in use. Each of these has the place of the same name in [`State`].
#[derive(Default)]
pub(crate) struct Machine {
    pub(crate) model: Model,
    pub(crate) client: InUse,
    views: views::Views,
    panels: panel::Panels,
    changes: changes::Form,
    tasks: tasks::Form,
    inside: inside::Inside,
    term: term::Term,
    board: board::Form,
    bot: group::Form,
    create: create::Form,
    sheets: sheets::Form,
    files: files::Files,
    code: code::Code,
    tabs: crate::tabs::Tabs,
    pub(crate) unsaved: code::AllUnsaved,
    pub(crate) pages: BTreeMap<String, crate::kept::Page>,
    /// What it asked of the screen meanwhile.
    later: Vec<Effect>,
}

/// The ones that are not in use, and how the window went from one to another.
#[derive(Default)]
pub struct Held {
    pub(crate) all: BTreeMap<usize, Box<Machine>>,
    /// Where `nav-back` leaves a machine for the one before it, and the same for `nav-forward`.
    back: Vec<Crossing>,
    forward: Vec<Crossing>,
    /// The list of the computers of the account came again.
    pub(crate) news: bool,
}

#[derive(Clone, Copy, Debug)]
struct Crossing {
    from: usize,
    to: usize,
    /// How much was behind what is open there when the window got to it.
    behind: usize,
}

/// How one was left by the last run: the pages of its projects, what is folded, and what was written and not saved.
#[derive(Default)]
pub(crate) struct Left {
    pub(crate) pages: BTreeMap<String, crate::kept::Page>,
    pub(crate) folds: std::collections::HashMap<String, bool>,
    pub(crate) unsaved: code::AllUnsaved,
}

/// How a machine is, for who looks at the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Health {
    On,
    Connecting,
    /// It is not reached now. What was read of it stays.
    Off,
}

impl State {
    /// The number of the machine in use.
    pub(crate) fn in_use(&self) -> usize {
        self.model.connection
    }

    /// The machines of this window in their order, which does not change with the one in use.
    pub(crate) fn machines(&self) -> Vec<(usize, &Model)> {
        let held = self.held.all.iter().map(|(n, m)| (*n, &m.model));
        let mut all: Vec<_> = held.chain([(self.in_use(), &self.model)]).collect();
        all.sort_by_key(|(n, _)| *n);
        all
    }

    /// There is more than one, so what is listed says whose it is.
    pub(crate) fn many(&self) -> bool {
        !self.held.all.is_empty()
    }

    /// The model of this machine.
    pub(crate) fn machine(&self, n: usize) -> Option<&Model> {
        if n == self.in_use() {
            return Some(&self.model);
        }
        self.held.all.get(&n).map(|m| &m.model)
    }

    pub(crate) fn machine_mut(&mut self, n: usize) -> Option<&mut Model> {
        if n == self.in_use() {
            return Some(&mut self.model);
        }
        self.held.all.get_mut(&n).map(|m| &mut m.model)
    }

    /// The one the window starts on, which tells of the others.
    pub(crate) fn first(&self) -> &Model {
        self.machine(0).unwrap_or(&self.model)
    }

    pub(crate) fn first_mut(&mut self) -> &mut Model {
        match self.held.all.get_mut(&0) {
            Some(m) => &mut m.model,
            None => &mut self.model,
        }
    }

    /// Something is written on one that is held and was not sent.
    pub(crate) fn held_write(&self) -> bool {
        let typed = |t: &rune::TextEdit| !t.text.trim().is_empty();
        let mut all = self.held.all.values();
        all.any(|m| m.model.writes() || typed(&m.board.ask) || typed(&m.create.idea))
    }

    /// A machine that may still say what it has: its list did not come, and it is not known to be off.
    pub(crate) fn one_is_coming(&self) -> bool {
        let first = self.first();
        let peers = first.goes_through
            && first.peers.shown().is_none()
            && first.peers.load.error().is_none();
        let mut all = self.held.all.iter();
        peers
            || self.held.news
            || all.any(|(n, m)| {
                m.model.sessions.load.shown().is_none() && self.health(*n) != Health::Off
            })
    }

    /// Where a conversation runs: no two machines have one with the same key.
    pub(crate) fn machine_of(&self, session: &str) -> Option<usize> {
        let mut all = self.machines().into_iter();
        all.find(|(_, m)| m.session(session).is_some()).map(|m| m.0)
    }

    pub(crate) fn health(&self, n: usize) -> Health {
        let m = self.machine(n);
        let link = m.and_then(|m| m.link.as_ref());
        let listed = m.is_some_and(|m| m.sessions.load.shown().is_some());
        let away = || crate::connection::peer(self, n).is_some_and(|p| p.away);
        match link {
            Some(Link::Connected { .. }) => Health::On,
            // Not every client tells of its link, and what came did come.
            None if listed && !away() => Health::On,
            None | Some(Link::Connecting) if !away() => Health::Connecting,
            _ => Health::Off,
        }
    }

    /// Changes places with the one in use.
    fn trade(&mut self, m: &mut Machine) {
        use std::mem::swap;
        swap(&mut self.model, &mut m.model);
        swap(&mut self.client, &mut m.client);
        swap(&mut self.views, &mut m.views);
        swap(&mut self.panels, &mut m.panels);
        swap(&mut self.changes, &mut m.changes);
        swap(&mut self.tasks, &mut m.tasks);
        swap(&mut self.inside, &mut m.inside);
        swap(&mut self.term, &mut m.term);
        swap(&mut self.board, &mut m.board);
        swap(&mut self.bot, &mut m.bot);
        swap(&mut self.create, &mut m.create);
        swap(&mut self.sheets, &mut m.sheets);
        swap(&mut self.files, &mut m.files);
        swap(&mut self.code, &mut m.code);
        swap(&mut self.tabs, &mut m.tabs);
        swap(&mut self.unsaved, &mut m.unsaved);
        swap(&mut self.pages, &mut m.pages);
    }

    /// Does this to one that is held as if it were in use. What it asks of the screen waits for it to be.
    fn as_in_use<T>(
        &mut self,
        n: usize,
        does: impl FnOnce(&mut Self, &mut Vec<Effect>) -> T,
    ) -> Option<T> {
        let mut m = self.held.all.remove(&n)?;
        self.trade(&mut m);
        let out = does(self, &mut m.later);
        self.trade(&mut m);
        self.held.all.insert(n, m);
        Some(out)
    }

    /// Steps the model of this machine, in use or not. True when the screen changed.
    pub(crate) fn send_to(&mut self, now: f64, n: usize, event: Event) -> bool {
        if n == self.in_use() {
            return self.send(now, event);
        }
        let redraw = self.as_in_use(n, |s, later| s.quietly(now, event, later));
        redraw.unwrap_or_default()
    }

    /// The same to all that are held.
    pub(crate) fn tell_held(&mut self, now: f64, event: impl Fn() -> Event) {
        for n in self.held.all.keys().copied().collect::<Vec<_>>() {
            self.send_to(now, n, event());
        }
    }

    /// The pages and what was not saved of each, with the id it has in the account. The first one has none.
    pub(crate) fn left_of(
        &self,
    ) -> Vec<(
        Option<&str>,
        &Model,
        &BTreeMap<String, crate::kept::Page>,
        &code::AllUnsaved,
    )> {
        let held = self
            .held
            .all
            .iter()
            .map(|(n, m)| (*n, &m.model, &m.pages, &m.unsaved));
        let all = held.chain([(self.in_use(), &self.model, &self.pages, &self.unsaved)]);
        let id = |n: usize| crate::connection::peer(self, n).map(|p| p.id.as_str());
        // One with no id that is not the first has no name to be kept under.
        all.filter(|m| m.0 == 0 || id(m.0).is_some())
            .map(|(n, model, pages, unsaved)| (id(n), model, pages, unsaved))
            .collect()
    }

    /// [`State::send`] for one nobody looks at: nothing that is on the screen changes with it.
    fn quietly(&mut self, now: f64, event: Event, later: &mut Vec<Effect>) -> bool {
        let of_screen =
            |e: &Effect| matches!(e, Effect::Plugin(_) | Effect::Stops(..) | Effect::Reach(_));
        let effects = step(&mut self.model, now, event);
        crate::tabs::follow(self);
        let (waits, goes): (Vec<_>, Vec<_>) = effects.into_iter().partition(of_screen);
        later.extend(waits);
        self.run(now, goes)
    }

    /// Puts this machine in use. The one that was goes on as it is, and is there when the person comes back.
    pub(crate) fn take_up(&mut self, now: f64, n: usize) -> bool {
        let from = self.in_use();
        if !self.cross(now, n) {
            return false;
        }
        self.held.forward.clear();
        let behind = self.model.back.len();
        self.held.back.push(Crossing {
            from,
            to: n,
            behind,
        });
        true
    }

    fn cross(&mut self, now: f64, n: usize) -> bool {
        let from = self.in_use();
        let Some(mut m) = self.held.all.remove(&n) else {
            return false;
        };
        tracing::info!(from, to = n, "another machine is in use");
        // What is over the page, or about what was pointed at, is of the one that is left.
        panel::leave_page(self);
        board::leave(self);
        code::keep_now(self);
        if let Some(client) = self.client.0.as_mut() {
            self.views.look_away(client.as_mut());
        }
        let mut waits = Vec::new();
        self.quietly(now, Event::Leave, &mut waits);
        m.later.extend(waits);
        self.leave_screen();
        m.views.as_in(&mut self.views);
        m.board.shown_as(&self.board);
        m.model.filter = self.model.filter;
        (m.model.page, m.model.view) = (self.model.page, self.model.view);
        m.model.narrow_as(self.model.focused().is_some());
        self.trade(&mut m);
        let later = std::mem::take(&mut m.later);
        self.held.all.insert(from, m);
        self.window_settings();
        let effects = step(&mut self.model, now, Event::TakeUp);
        self.run(now, effects);
        self.run(now, later);
        self.at_end = self.model.at_end;
        // The page of the settings stays, and is of this one now.
        if let Some(page) = self.settings.page {
            settings::form::open(self, now, Some(page));
        }
        true
    }

    /// What the window has in hand of the machine in use.
    pub(crate) fn leave_screen(&mut self) {
        self.at_row = None;
        self.peek = None;
        self.picked.clear();
        self.anchor = None;
        self.renaming = None;
        self.finding = None;
        // A question about the sessions of the other one is not for this one.
        self.over = None;
        // What was typed is for the other Host; the page stays, and is read again.
        let page = self.settings.page;
        self.settings = settings::form::Form::default();
        self.settings.page = page;
        self.github = Default::default();
        self.surface.take_if(|open| {
            matches!(
                open,
                Surface::Row | Surface::Delete | Surface::Replace | Surface::MoveTo
            ) || open.is_of_talk()
                || project::is_about(*open)
                || board::is_about(*open)
                || settings::form::is_about(*open)
        });
    }

    /// The settings that rule the window are the ones of its own computer, whichever is in use.
    fn window_settings(&mut self) -> bool {
        let own = self.first().own().map(std::borrow::Cow::into_owned);
        let mut changed = false;
        let held = self.held.all.iter_mut().map(|(n, m)| (*n, &mut m.model));
        let here = self.model.connection;
        for (_, m) in held.chain([(here, &mut self.model)]).filter(|m| m.0 != 0) {
            if m.of_window != own {
                m.of_window.clone_from(&own);
                changed = true;
            }
        }
        changed
    }

    /// Opens a conversation where it runs.
    pub(crate) fn open_at(&mut self, now: f64, n: usize, session: String) -> bool {
        let went = self.take_up(now, n);
        // It may be the one that was open there already: the page over it goes all the same.
        settings::form::close(self);
        let changed = self.send(now, Event::Open(session));
        if went && let Some(last) = self.held.back.last_mut() {
            last.behind = self.model.back.len();
        }
        went | changed
    }

    /// Whether what came before, or comes after, is of another machine.
    pub(crate) fn crosses(&self, back: bool) -> bool {
        let last = if back {
            &self.held.back
        } else {
            &self.held.forward
        }
        .last();
        let Some(last) = last.filter(|c| {
            self.held
                .all
                .contains_key(if back { &c.from } else { &c.to })
        }) else {
            return false;
        };
        match back {
            true => last.to == self.in_use() && self.model.back.len() <= last.behind,
            false => last.from == self.in_use() && self.model.forward.is_empty(),
        }
    }

    /// Goes to the machine before, or after. False when what comes is of the one in use.
    pub(crate) fn cross_back(&mut self, now: f64, back: bool) -> bool {
        if !self.crosses(back) {
            return false;
        }
        let held = &mut self.held;
        let (pops, takes) = if back {
            (&mut held.back, &mut held.forward)
        } else {
            (&mut held.forward, &mut held.back)
        };
        let Some(last) = pops.pop() else { return false };
        takes.push(last);
        self.cross(now, if back { last.from } else { last.to })
    }

    /// The person went somewhere by themselves: what was ahead is not any more.
    pub(crate) fn went(&mut self) {
        self.held.forward.clear();
    }
}

/// The first turn: every machine this window was made with is connected.
pub(crate) fn start(s: &mut State, now: f64) {
    for n in 1..s.connections.len() {
        hold(s, now, n, true);
    }
}

/// Keeps one more machine. `on`: it is there to be connected to.
fn hold(s: &mut State, now: f64, n: usize, on: bool) {
    let mut m = Machine::default();
    let of = &s.model;
    (m.model.page, m.model.view, m.model.filter) = (of.page, of.view, of.filter);
    m.model.narrow = of.narrow;
    m.model.connection = n;
    m.model.aside = true;
    m.model.of_window.clone_from(&of.of_window);
    let id = s.connections[n].peer.as_ref().map(|p| p.id.as_str());
    if let Some(left) = id.and_then(|id| s.left.remove(id)) {
        (m.pages, m.unsaved) = (left.pages, left.unsaved);
        m.model.fold_as(left.folds);
    }
    s.held.all.insert(n, Box::new(m));
    if on {
        s.send_to(now, n, Event::Connect(n));
    }
    s.window_settings();
}

/// Before each frame, after the one in use: what came for the others goes in.
pub(crate) fn follow(s: &mut State, now: f64) -> bool {
    let mut changed = false;
    for n in s.held.all.keys().copied().collect::<Vec<_>>() {
        changed |= s
            .as_in_use(n, |s, later| hears(s, now, later))
            .unwrap_or_default();
    }
    if std::mem::take(&mut s.held.news) {
        changed |= reconcile(s, now);
    }
    changed | s.window_settings()
}

fn hears(s: &mut State, now: f64, later: &mut Vec<Effect>) -> bool {
    let Some(client) = s.client.0.as_mut() else {
        return false;
    };
    // As for the one in use, the link is read before what came and told after it.
    let link = client.link();
    let arrived = client.poll();
    // Nobody looks at a view of it.
    drop(client.frames());
    let mut changed = false;
    let n = s.in_use();
    for env in arrived {
        let Some(env) = s.moving.heard(n, env) else {
            continue;
        };
        s.views.heard(&env);
        s.tabs.heard(&env);
        s.views.made = None;
        changed |= s.quietly(now, Event::Arrived(env), later);
    }
    if s.views.list != s.model.live_views {
        // The tabs of this window go with the one in use.
        changed |= s.quietly(now, Event::LiveViews(s.views.list.clone()), later);
    }
    if let Some(link) = link {
        changed |= s.quietly(now, Event::Link(link), later);
    }
    changed | s.quietly(now, Event::Tick, later)
}

/// The next time the clock matters to one of them.
pub(crate) fn due(s: &State) -> f64 {
    let all = s.held.all.values().filter_map(|m| m.model.due());
    all.fold(s.moving.due(), f64::min)
}

/// The list of the computers of the account came. Each keeps its number for as long as the window is open, and a number is given once: what
/// was typed for one machine is kept by it.
fn reconcile(s: &mut State, now: f64) -> bool {
    let Some(peers) = s.first().peers.shown().cloned() else {
        return false;
    };
    let mut changed = false;
    for peer in &peers {
        let is = |c: &Connection| c.peer.as_ref().is_some_and(|p| p.id == peer.id);
        let Some(n) = s.connections.iter().position(is) else {
            changed |= join(s, now, peer);
            continue;
        };
        let was = s.connections[n].peer.replace(peer.clone());
        if was.as_ref() == Some(peer) {
            continue;
        }
        s.connections[n].name.clone_from(&peer.name);
        changed = true;
        let here = n == s.in_use();
        let client = if here {
            Some(&s.client)
        } else {
            s.held.all.get(&n).map(|m| &m.client)
        };
        let refused = s
            .machine(n)
            .is_some_and(|m| matches!(m.link, Some(Link::Refused(_))));
        // A client that waits dials again by itself.
        let stuck = refused && was.is_some_and(|p| p.away) || client.is_some_and(|c| c.0.is_none());
        if !peer.away && stuck {
            s.send_to(now, n, Event::Connect(n));
        }
    }
    for n in 1..s.connections.len() {
        let gone = |p: &Peer| !peers.iter().any(|q| q.id == p.id);
        if !s.connections[n].peer.as_ref().is_some_and(gone) {
            continue;
        }
        changed = true;
        // The one in use stays on the screen, off, until the person leaves it.
        if s.held.all.remove(&n).is_some() {
            s.moving.cut(n);
            s.connections[n].peer = None;
            s.held.back.retain(|c| c.from != n && c.to != n);
            s.held.forward.retain(|c| c.from != n && c.to != n);
        } else if let Some(p) = &mut s.connections[n].peer {
            p.away = true;
        }
    }
    changed
}

fn join(s: &mut State, now: f64, peer: &Peer) -> bool {
    let Some(through) = &s.through else {
        return false;
    };
    let n = s.connections.len();
    s.connections.push(Connection {
        name: peer.name.clone(),
        connect: through(&peer.id),
        open_host: None,
        peer: Some(peer.clone()),
    });
    hold(s, now, n, !peer.away);
    true
}

/// The wake of the machines that are not in use is the one of the window.
pub(crate) fn wake(s: &State, tx: &mut Tx, key: rune::WakeKey) {
    // Keyed, so an answer also cancels the wake its wait had asked for: "never" is infinity.
    tx.wake_at_key(key, s.model.due().unwrap_or(f64::INFINITY).min(due(s)));
}
