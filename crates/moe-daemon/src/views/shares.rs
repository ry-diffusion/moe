//! A view that others see and touch by a link (card MOE-1379, `docs/specs/2026-12-27-a-central-server.md`). This Moe keeps the share and
//! rules it; the central server of the account only carries what is said. It is in memory alone, so it ends with Moe.
//!
//! A guest is a viewer of one view and of nothing else. What they say is not the protocol of Moe but the few words of [`Said`], so there is
//! no command they could send: no list, no conversation, no terminal, no address.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use moe_engine::wire::{Input, PICTURE_HEADER, Size, Viewer, WHO, Who};
use moe_proto::{ViewGuest, ViewMode, ViewShare};
use serde::{Deserialize, Serialize};
use tungstenite::Message;
use tungstenite::protocol::frame::coding::CloseCode;

use super::direct::Line;
use super::mirror::Next;
use super::{Engine, Looking, View, Views, lock};
use crate::links::{Ws, heard};
use crate::net;

const GOOD_FOR: Duration = Duration::from_secs(24 * 60 * 60);
const GUESTS: usize = 8;
/// A press holds the pointer of the page, so that two people who drag do not pull at each other; one that is never let go of ends by this.
const HELD: Duration = Duration::from_secs(5);
/// A pointer that did nothing for this long leaves the page to who moves theirs.
const STANDS: Duration = Duration::from_secs(1);
const NAME_MOST: usize = 40;
const TEXT_MOST: usize = 2000;

pub(super) struct Share {
    key: String,
    link: String,
    until: SystemTime,
    /// The site that was shared, and where in it the page was last. `None`: it is no page, and goes nowhere.
    home: Option<(String, String)>,
    guests: Vec<Guest>,
    /// Where each one points, by their number: 0 is the person whose view it is.
    points: BTreeMap<u8, (f32, f32)>,
    /// Moves with each of the two above.
    version: u64,
    held: Option<(u64, Instant)>,
    /// Who did something in it last, and when: their pointer is the page's, and another's once it stands still.
    last: Option<u64>,
    since: Instant,
    /// And it was a guest: where the page goes from there is no choice of the person's.
    guests_turn: bool,
    mode: ViewMode,
    /// A guest may reach this computer with nothing between ([`super::direct`]).
    direct: bool,
    /// While it is presented: who touches it, and who waits to. 0 is the person.
    turn: u8,
    line: Vec<u8>,
}

struct Guest {
    n: u8,
    id: u64,
    name: String,
    /// What their browser shows to be let to the app itself ([`serve_site`]).
    pass: String,
}

fn secret() -> Result<String, String> {
    let secret = crate::secret::random_bytes::<24>().map_err(|e| e.to_string())?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(secret))
}

/// `scheme://host:port` of an address.
fn site(url: &str) -> &str {
    let from = url.find("://").map_or(0, |at| at + 3);
    let end = url[from..].find(['/', '?', '#']).map_or(url.len(), |at| from + at);
    &url[..end]
}

/// The host and the port of a site that is a program of this very computer: another one is for who comes to open by themselves.
fn program(site: &str) -> Option<(&str, u16)> {
    let at = site.strip_prefix("http://")?;
    let (host, port) = match at.rsplit_once(':') {
        Some((host, port)) if !port.ends_with(']') => (host, port.parse().ok()?),
        _ => (at, 80),
    };
    let here = ["localhost", "127.0.0.1", "[::1]"].contains(&host) || host.ends_with(".localhost");
    here.then_some((host, port))
}

/// A name as it is shown to the others: one line, and short.
fn clean(name: &str) -> String {
    let words: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    words.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(NAME_MOST).collect()
}

impl Share {
    fn good(&self) -> bool {
        SystemTime::now() < self.until
    }

    pub(super) fn info(&self) -> Option<ViewShare> {
        let until = self.until.duration_since(UNIX_EPOCH).ok()?.as_secs();
        let guests = self.guests.iter().map(|g| ViewGuest { n: g.n, name: g.name.clone() }).collect();
        let until = i64::try_from(until).unwrap_or(i64::MAX);
        self.good().then(|| ViewShare { link: self.link.clone(), until, guests, mode: self.mode, direct: Some(self.direct), turn: self.turn, line: self.line.clone() })
    }

    pub(super) fn mode(&self) -> ViewMode {
        self.mode
    }

    pub(super) fn has(&self, url: &str) -> bool {
        self.home.as_ref().is_none_or(|(home, _)| home == site(url))
    }

    pub(super) fn has_in(&self, id: u64) -> bool {
        self.good() && self.guests.iter().any(|g| g.id == id)
    }

    pub(super) fn is_a_guests(&self) -> bool {
        self.guests_turn
    }

    pub(super) fn is_the_persons(&mut self) {
        self.guests_turn = false;
    }

    /// Everybody stays, and is in it another way from now on.
    fn becomes(&mut self, mode: ViewMode) {
        if self.mode != mode {
            (self.mode, self.turn, self.held, self.last) = (mode, 0, None, None);
            self.line.clear();
            self.version += 1;
        }
    }

    /// The turn goes to `n`, or to the next in line, or back to the person when nobody waits.
    fn turns_to(&mut self, n: Option<u8>) {
        let n = n.or(self.line.first().copied()).unwrap_or(0);
        if self.mode == ViewMode::Turns && (n == 0 || self.guests.iter().any(|g| g.n == n)) {
            self.line.retain(|other| *other != n);
            (self.turn, self.held, self.last) = (n, None, None);
            self.version += 1;
        }
    }

    /// Guest `n` waits for a turn, or no longer does: who has it hands it on.
    fn wants(&mut self, n: u8, wants: bool) {
        if self.mode != ViewMode::Turns {
        } else if !wants && self.turn == n {
            self.turns_to(None);
        } else if wants && self.turn != n && !self.line.contains(&n) {
            self.line.push(n);
            self.version += 1;
        } else if !wants && self.line.contains(&n) {
            self.line.retain(|other| *other != n);
            self.version += 1;
        }
    }

    /// Whether what viewer `id` does goes to the page; where they point is told to the others either way.
    pub(super) fn lets(&mut self, id: u64, guest: Option<u8>, input: &Input, size: Size) -> bool {
        let inside = |x: f32, y: f32| (0.0..=size.width as f32).contains(&x) && (0.0..=size.height as f32).contains(&y);
        let fair = match input {
            Input::Move { x, y } | Input::Down { x, y } | Input::Up { x, y } | Input::Context { x, y } => inside(*x, *y),
            Input::Wheel { x, y, dx, dy } => inside(*x, *y) && dx.abs() <= 5000.0 && dy.abs() <= 5000.0,
            Input::Key(key) => ["Enter", "Tab", "Escape", "Backspace", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].contains(&key.as_str()),
            Input::Text(words) => words.len() <= TEXT_MOST && !words.chars().any(|c| c.is_control() && c != '\n'),
        };
        if guest.is_some() && !fair {
            return false;
        }
        if let Input::Move { x, y } | Input::Down { x, y } | Input::Up { x, y } | Input::Context { x, y } | Input::Wheel { x, y, .. } = input
            && self.points.insert(guest.unwrap_or(0), (*x, *y)) != Some((*x, *y))
        {
            self.version += 1;
        }
        // Who watches only points. The person's own hand is on their own computer, whoever presents.
        if guest.is_some_and(|n| self.mode == ViewMode::Each || (self.mode == ViewMode::Turns && self.turn != n)) {
            return false;
        }
        let others = self.held.is_some_and(|(by, since)| by != id && since.elapsed() < HELD);
        let lets = match input {
            Input::Move { .. } => !others && (guest.is_none() || self.last == Some(id) || self.last.is_none() || self.since.elapsed() > STANDS),
            // The person's own press is never kept waiting.
            Input::Down { .. } => guest.is_none() || !others,
            Input::Up { .. } => self.held.is_some_and(|(by, _)| by == id) || guest.is_none(),
            _ => true,
        };
        if lets {
            (self.last, self.since) = (Some(id), Instant::now());
        }
        if lets && !matches!(input, Input::Move { .. }) {
            self.held = matches!(input, Input::Down { .. }).then(|| (id, Instant::now()));
            self.guests_turn = guest.is_some();
        }
        lets
    }

    /// Whether someone who came by the link left.
    pub(super) fn leaves(&mut self, id: u64, guest: Option<u8>) -> bool {
        self.held.take_if(|(by, _)| *by == id);
        // The person may look from two places: the next move from the other brings their pointer back.
        if self.points.remove(&guest.unwrap_or(0)).is_some() {
            self.version += 1;
        }
        let had = self.guests.len();
        self.guests.retain(|g| g.id != id);
        if let Some(n) = guest.filter(|_| self.guests.len() != had) {
            self.wants(n, false);
        }
        self.version += u64::from(self.guests.len() != had);
        self.guests.len() != had
    }

    fn who(&self, but: Option<u8>) -> Vec<Who> {
        let at = |n: u8| self.points.get(&n).copied();
        let person = Who { n: 0, name: person(), at: at(0) };
        let guests = self.guests.iter().map(|g| Who { n: g.n, name: g.name.clone(), at: at(g.n) });
        std::iter::once(person).chain(guests).filter(|w| w.n != but.unwrap_or(0)).collect()
    }
}

/// The first name of whose computer it is; the tests never ask the system for it.
fn person() -> String {
    if moe_host::IN_MEMORY_STORE { String::new() } else { moe_core::person::of_this_computer().unwrap_or_default() }
}

impl View {
    /// The page has this size from now on, and whoever points in it points at the same part of it: their mouse rests where it was.
    pub(super) fn resized(&mut self, size: Size) {
        let by = |new: u32, old: u32| new as f32 / old.max(1) as f32;
        let (x, y) = (by(size.width, self.size.width), by(size.height, self.size.height));
        for at in self.share.iter_mut().flat_map(|s| s.points.values_mut()) {
            *at = (at.0 * x, at.1 * y);
        }
        self.size = size;
    }

    /// The person, or their agent, takes the page to `url`: a share is of one site, and ends when they leave it.
    pub(super) fn leaves_for(&mut self, url: &str) {
        self.share.take_if(|s| !s.has(url));
        self.share.iter_mut().for_each(Share::is_the_persons);
    }
}

/// Whether the page is in the site that is shared.
pub(super) fn is_home(v: &View, engine: &dyn Engine, page: u64) -> bool {
    let at = engine.at(page).filter(|_| v.own.is_none()).map(|(url, _)| url).filter(|url| !url.is_empty());
    v.share.as_ref().is_some_and(|s| s.has(at.as_deref().unwrap_or(&v.url)))
}

/// Each tick: a share whose time came ends, and a page that left its site goes back, or ends it when it was the person who took it away.
/// Whether something changed.
// shortcut: the engine asks for the other address before this sees it, so a link in the site can still make this computer be asked for a page
// that nobody is shown. Give the engine a word for the site it stays in when it gets its next version.
pub(super) fn follow(v: &mut View, engine: &dyn Engine, page: u64) -> bool {
    let home = is_home(v, engine, page);
    let Some(share) = &mut v.share else { return false };
    if share.good() && home {
        if let Some((_, last)) = &mut share.home
            && *last != v.url
        {
            last.clone_from(&v.url);
        }
        return false;
    }
    if share.good()
        && share.guests_turn
        && let Some((_, last)) = &share.home
    {
        engine.go(page, last);
        return false;
    }
    v.share = None;
    true
}

/// Why nobody comes in by a link, in the words the page of a guest knows.
const ENDED: &str = "ended";
const FULL: &str = "full";

impl Views {
    /// Where the links of this computer begin: its place in the account. `None` when it is in none any more, and then no link is good.
    pub(crate) fn set_door(&self, door: Option<String>) {
        let ends = door.is_none();
        *lock(&self.door) = door;
        if ends && lock(&self.state).views.iter_mut().fold(false, |any, v| any | v.share.take().is_some()) {
            self.changed();
        }
    }

    /// `direct`: whether a guest may reach this computer with nothing between. `None`: as it was, and at the start no, for who asks may not have
    /// been told what it shows.
    pub(super) fn share(&self, no: u16, on: bool, mode: ViewMode, direct: Option<bool>) -> Result<(), String> {
        let door = lock(&self.door).clone().unwrap_or_default();
        let mut state = lock(&self.state);
        let view = state.views.iter_mut().find(|v| v.no == no).ok_or("there is no such view")?;
        let home = view.own.is_none().then(|| (site(&view.url).to_string(), view.url.clone()));
        if on && mode == ViewMode::Each && home.as_ref().and_then(|(site, _)| program(site)).is_none() {
            return Err("only an app that runs on this computer opens in the browser of each one".into());
        }
        if !on {
            view.share = None;
        } else if view.share.as_ref().is_none_or(|s| !s.good()) {
            let key = secret()?;
            view.share = Some(Share {
                link: format!("{door}{key}"),
                key,
                until: SystemTime::now() + GOOD_FOR,
                home,
                guests: Vec::new(),
                points: BTreeMap::new(),
                version: 1,
                held: None,
                last: None,
                since: Instant::now(),
                guests_turn: false,
                mode,
                direct: direct.unwrap_or_default(),
                turn: 0,
                line: Vec::new(),
            });
        } else if let Some(share) = &mut view.share {
            share.becomes(mode);
            if let Some(direct) = direct.filter(|d| *d != share.direct) {
                share.direct = direct;
                share.version += 1;
            }
        }
        drop(state);
        self.changed();
        Ok(())
    }

    /// The person says whose turn it is.
    pub(super) fn pass_turn(&self, no: u16, to: Option<u8>) -> Result<(), String> {
        let mut state = lock(&self.state);
        let share = state.views.iter_mut().find(|v| v.no == no).and_then(|v| v.share.as_mut());
        share.ok_or("this view is not shared")?.turns_to(to);
        drop(state);
        self.changed();
        Ok(())
    }

    /// Where the app is that the guest with this pass opens by themselves, while they may.
    fn app_of(&self, pass: &str) -> Option<(String, u16)> {
        let state = lock(&self.state);
        let mut all = state.views.iter().filter_map(|v| v.share.as_ref());
        let share = all.find(|s| s.good() && s.mode == ViewMode::Each && !pass.is_empty() && s.guests.iter().any(|g| g.pass == pass))?;
        let (host, port) = program(&share.home.as_ref()?.0)?;
        Some((host.to_string(), port))
    }

    /// Someone comes in by the link whose key this is.
    pub(super) fn enter(&self, key: &str, name: &str) -> Result<Looking, &'static str> {
        let name = clean(name);
        let mut state = lock(&self.state);
        let ours = |v: &&mut View| v.share.as_ref().is_some_and(|s| s.good() && !key.is_empty() && s.key == key);
        let view = state.views.iter_mut().find(ours).ok_or(ENDED)?;
        let share = view.share.as_mut().ok_or(ENDED)?;
        if share.guests.len() >= GUESTS {
            return Err(FULL);
        }
        // Their colour goes with it: the lowest that is free.
        let n = (1..=u8::MAX).find(|n| share.guests.iter().all(|g| g.n != *n)).ok_or(FULL)?;
        let id = self.ids.fetch_add(1, Ordering::Relaxed);
        share.guests.push(Guest { n, id, name, pass: secret().map_err(|_| FULL)? });
        share.version += 1;
        view.looking.push((id, None));
        view.used = Instant::now();
        let (no, views) = (view.no, self.me.upgrade().ok_or(ENDED)?);
        drop(state);
        self.changed();
        Ok(Looking { views, no, id, room: None, pictures: false, seen: 0, guest: Some(n), others: Some(None), copied: None })
    }
}

/// What a guest is told of how they are in the view.
#[derive(Serialize)]
struct How {
    mode: ViewMode,
    /// Whether their browser may look for a way straight to this computer.
    direct: bool,
    turn: u8,
    line: Vec<u8>,
    /// How their browser opens the app itself: with this, at that host, and first on that page.
    #[serde(skip_serializing_if = "Option::is_none")]
    app: Option<App>,
}

#[derive(Serialize)]
struct App {
    pass: String,
    host: String,
    path: String,
}

impl Looking {
    fn title(&self) -> String {
        lock(&self.views.state).views.iter().find(|v| v.no == self.no).map(|v| v.title.clone()).unwrap_or_default()
    }

    fn how(&self) -> Option<How> {
        let state = lock(&self.views.state);
        let share = state.views.iter().find(|v| v.no == self.no)?.share.as_ref()?;
        let app = share.home.as_ref().filter(|_| share.mode == ViewMode::Each).and_then(|(site, last)| {
            let pass = share.guests.iter().find(|g| g.id == self.id)?.pass.clone();
            let path = last.strip_prefix(site.as_str()).filter(|p| p.starts_with('/')).unwrap_or("/");
            Some(App { pass, host: site.strip_prefix("http://")?.into(), path: path.into() })
        });
        Some(How { mode: share.mode, direct: share.direct, turn: share.turn, line: share.line.clone(), app })
    }

    /// Whether the person lets a guest reach this computer with nothing between: they then see its address.
    fn may_go_direct(&self) -> bool {
        self.how().is_some_and(|h| h.direct)
    }

    /// Everything is news to them again.
    fn renews(&mut self) {
        (self.seen, self.others, self.copied) = (0, Some(None), None);
    }

    /// This guest asks for a turn, or hands on the one they have.
    fn wants(&self, wants: bool) {
        let mut state = lock(&self.views.state);
        let share = state.views.iter_mut().find(|v| v.no == self.no).and_then(|v| v.share.as_mut());
        let Some((share, n)) = share.zip(self.guest) else { return };
        let was = share.version;
        share.wants(n, wants);
        let news = share.version != was;
        drop(state);
        if news {
            self.views.changed();
        }
    }

    /// Who else is in the view and where they point, in a page of this size, when any of it is news to this viewer.
    fn others(&mut self) -> Option<(Size, Vec<Who>)> {
        let knew = self.others?;
        let state = lock(&self.views.state);
        let view = state.views.iter().find(|v| v.no == self.no)?;
        let version = view.share.as_ref().map_or(0, |s| s.version);
        let now = Some((version, view.size));
        self.others = Some(now);
        (now != knew).then(|| (view.size, view.share.as_ref().map(|s| s.who(self.guest)).unwrap_or_default()))
    }

    /// The same as a packet of the stream.
    pub(super) fn who(&mut self) -> Option<Vec<u8>> {
        let (size, who) = self.others()?;
        let said = serde_json::to_vec(&who).ok()?;
        let mut all = Vec::with_capacity(PICTURE_HEADER + said.len());
        all.extend((u32::try_from(said.len()).ok()? | WHO).to_le_bytes());
        all.extend((size.width as u16).to_le_bytes());
        all.extend((size.height as u16).to_le_bytes());
        all.extend(said);
        Some(all)
    }
}

// ---- the line of a guest -----------------------------------------------------------------------------------------------------

/// The first thing a guest says.
#[derive(Deserialize)]
struct Hello {
    key: String,
    name: String,
    /// Their browser draws the page itself ([`super::mirror`]).
    #[serde(default)]
    mirror: bool,
}

/// All a guest can say after it.
#[derive(Deserialize)]
enum Said {
    /// The room they have, for how large the pictures are.
    Room(Size),
    Input(Input),
    /// A press on the thing `id` of the copy of the page, at this part of its width and height.
    On { id: u32, x: f32, y: f32, input: Input },
    /// The option `n` of the list `id` of the copy.
    Pick { id: u32, n: u32 },
    /// How long a word takes there and back.
    Ping(u32),
    /// A picture is on their screen.
    Got,
    Here,
    /// Of a view that is presented: they want to be the one who touches it, or no longer.
    Turn(bool),
    /// The page itself, or pictures of it all the same: which one is theirs to say.
    Draws(bool),
    /// The offer of a channel straight to this computer ([`super::direct`]), or its end.
    Direct(Option<String>),
    /// By the line: from now on they speak over the channel.
    Over,
}

const LOOK: Duration = Duration::from_millis(20);
const STALL: Duration = Duration::from_secs(10);
const HELLO_WITHIN: Duration = Duration::from_secs(10);
/// A page says it is there more often than this.
const SILENCE: Duration = Duration::from_secs(90);
/// Pictures on their way: what a slow guest has not seen yet is not sent, so they always see the newest.
const COMING: u32 = 3;
const TELL_EVERY: Duration = Duration::from_millis(40);
const NAME_EVERY: Duration = Duration::from_millis(500);
/// The central server takes no message over this.
const MESSAGE_MOST: usize = 1 << 20;

/// Serves the one who came by a link on `ws`, for as long as the line of this Moe is up. `tell` hears that they came and that they left.
pub(crate) fn serve(mut ws: Ws, views: &Arc<Views>, over: &AtomicBool, tell: &dyn Fn(&str)) {
    let _ = ws.get_ref().set_read_timeout(Some(LOOK));
    let _ = ws.get_ref().set_write_timeout(Some(STALL));
    let began = Instant::now();
    let hello = loop {
        match heard(&mut ws) {
            Ok(Some(Message::Text(said))) => break serde_json::from_str::<Hello>(&said).ok(),
            Ok(None | Some(Message::Ping(_) | Message::Pong(_))) if began.elapsed() < HELLO_WITHIN && !over.load(Ordering::Acquire) => {}
            _ => return,
        }
    };
    let draws = hello.as_ref().is_some_and(|h| h.mirror);
    let why = match hello.map(|h| views.enter(&h.key, &h.name)) {
        None => "what",
        Some(Err(why)) => why,
        Some(Ok(guest)) => {
            let no = guest.no;
            tell(&format!("view:{no} came in"));
            let mut line = Line::new(&mut ws);
            let why = show(&mut line, guest, draws, over);
            tell(&format!("view:{no} left: {why}"));
            why
        }
    };
    net::close(&mut ws, CloseCode::Policy, why);
}

/// The page or pictures of it, and pointers, out; touches in. Why it ended.
fn show(line: &mut Line<'_>, mut guest: Looking, mut draws: bool, over: &AtomicBool) -> &'static str {
    let mut title = guest.title();
    // Whether there is a page to choose, and not only pictures: an app that draws itself has none. And which later words of `Said` are known here: the page of
    // a guest is of the central server, which may be newer than this.
    let hello = serde_json::json!({ "you": guest.guest, "title": title, "draws": draws && guest.is_a_page(), "picks": true, "pings": true });
    if line.send(Message::text(hello.to_string())).is_err() {
        return "gone";
    }
    let (mut last, mut told, mut coming, mut alone, mut copies) = (Instant::now(), Instant::now(), 0_u32, false, false);
    let (mut named, mut could) = (Instant::now(), None);
    loop {
        if over.load(Ordering::Acquire) {
            return "away";
        }
        // What was on its way when the channel fell is lost: they are told all of it again.
        if line.fell() {
            guest.renews();
            (coming, told) = (0, Instant::now() - TELL_EVERY);
        }
        match line.heard() {
            Err(()) => return "gone",
            // Something of the line itself.
            Ok(Some(said)) if said.is_empty() => last = Instant::now(),
            Ok(Some(said)) => {
                last = Instant::now();
                match serde_json::from_str(&said) {
                    // One who has the page itself needs no picture.
                    Ok(Said::Room(room)) if copies => guest.say(Viewer::Surface(room), true),
                    Ok(Said::Room(room)) => guest.say(Viewer::Room(room), true),
                    Ok(Said::Input(input)) => {
                        let input = guest.aimed(None, input);
                        guest.say(Viewer::Input(input), true);
                    }
                    Ok(Said::On { id, x, y, input }) => {
                        let input = guest.aimed(Some((id, x, y)), input);
                        guest.say(Viewer::Input(input), true);
                    }
                    Ok(Said::Pick { id, n }) => guest.picks(id, n),
                    Ok(Said::Ping(n)) => drop(line.send(Message::text(serde_json::json!({ "pong": n }).to_string()))),
                    Ok(Said::Got) => coming = coming.saturating_sub(1),
                    // It is how the page knows that the channel still carries.
                    Ok(Said::Here) if line.is_direct() => drop(line.send(Message::text("{}"))),
                    Ok(Said::Here) => {}
                    Ok(Said::Direct(offer)) => line.offered(offer.filter(|_| guest.may_go_direct())),
                    Ok(Said::Over) => line.theirs(),
                    Ok(Said::Turn(wants)) => guest.wants(wants),
                    Ok(Said::Draws(on)) => draws = on,
                    Err(_) => return "what",
                }
            }
            Ok(None) if last.elapsed() > SILENCE => return "gone",
            Ok(None) => {}
        }
        if told.elapsed() >= TELL_EVERY
            && let Some((size, who)) = guest.others()
        {
            told = Instant::now();
            let how = guest.how();
            if line.is_direct() && !how.as_ref().is_some_and(|h| h.direct) {
                line.leaves();
            }
            let each = how.as_ref().is_some_and(|h| h.mode == ViewMode::Each);
            // Back from their own screen they have none of this one.
            if std::mem::replace(&mut alone, each) && !each {
                guest.seen = 0;
            }
            let said = serde_json::json!({ "who": who, "size": [size.width, size.height], "how": how });
            if line.send(Message::text(said.to_string())).is_err() {
                return "gone";
            }
        }
        // The page's name changes with where it is.
        if named.elapsed() >= NAME_EVERY {
            named = Instant::now();
            let now = guest.title();
            if now != title {
                title = now;
                if line.send(Message::text(serde_json::json!({ "title": title }).to_string())).is_err() {
                    return "gone";
                }
            }
        }
        guest.copies(draws && !alone);
        // A page may turn into one that only a picture shows, and back.
        let can = guest.can_copy();
        if can.is_some() && can != could {
            could = can;
            if line.send(Message::text(serde_json::json!({ "can": can }).to_string())).is_err() {
                return "gone";
            }
        }
        let (room, mut sent) = (line.has_room(), 0);
        copies &= !room;
        while line.has_room()
            && let Next::Copy(next) = guest.copy()
        {
            copies = true;
            let Some(next) = next.filter(|_| sent < MESSAGE_MOST) else { break };
            sent += next.len();
            if line.send(next).is_err() {
                return "gone";
            }
        }
        // Asked also while enough are on their way: this is what says that the share is over.
        if coming >= COMING || alone || copies || !room {
            if !lock(&guest.views.state).views.iter().any(|v| v.no == guest.no && v.share.as_ref().is_some_and(|s| s.has_in(guest.id))) {
                return ENDED;
            }
            continue;
        }
        match guest.picture() {
            Err(()) => return ENDED,
            Ok(Some(picture)) if picture.len() > MESSAGE_MOST => tracing::warn!(bytes = picture.len(), "a picture is too large for a guest"),
            Ok(Some(picture)) => {
                coming += 1;
                if line.send(Message::binary(picture)).is_err() {
                    return "gone";
                }
            }
            Ok(None) => {}
        }
    }
}

// ---- the app itself ----------------------------------------------------------------------------------------------------------

/// What goes over at once.
const PIECE: usize = 64 * 1024;
const CONNECT_WITHIN: Duration = Duration::from_secs(5);
/// While something goes on, and when nothing does.
const SOON: Duration = Duration::from_millis(1);
const LATER: Duration = Duration::from_millis(15);
/// Asked this often whether they may still.
const STILL: Duration = Duration::from_millis(500);

/// One connection of a guest's browser to the app of a view where each has their own screen: bytes, both ways, to that program of this computer
/// and to no other. The central server speaks HTTP over it (`central/site.go`).
pub(crate) fn serve_site(mut ws: Ws, views: &Views, pass: &str, over: &AtomicBool) {
    let Some((host, port)) = views.app_of(pass) else { return net::close(&mut ws, CloseCode::Policy, ENDED) };
    // A program may listen in only one of the two worlds, whatever it calls itself.
    let at = [SocketAddr::from((Ipv4Addr::LOCALHOST, port)), SocketAddr::from((Ipv6Addr::LOCALHOST, port))];
    let Some(mut app) = at.iter().find_map(|at| TcpStream::connect_timeout(at, CONNECT_WITHIN).ok()) else {
        tracing::info!(%host, port, "the app of a view does not answer");
        return net::close(&mut ws, CloseCode::Policy, "nobody");
    };
    let _ = (app.set_nodelay(true), app.set_write_timeout(Some(STALL)), app.set_read_timeout(Some(SOON)));
    let _ = ws.get_ref().set_write_timeout(Some(STALL));
    let (mut piece, mut asked, mut busy) = (vec![0; PIECE], Instant::now(), true);
    loop {
        if over.load(Ordering::Acquire) || (asked.elapsed() > STILL && views.app_of(pass).is_none()) {
            return net::close(&mut ws, CloseCode::Policy, ENDED);
        }
        if asked.elapsed() > STILL {
            asked = Instant::now();
        }
        let _ = ws.get_ref().set_read_timeout(Some(if busy { SOON } else { LATER }));
        busy = false;
        match heard(&mut ws) {
            Err(()) | Ok(Some(Message::Close(_))) => return,
            Ok(Some(Message::Binary(bytes))) => {
                busy = true;
                if app.write_all(&bytes).is_err() {
                    return net::close(&mut ws, CloseCode::Normal, "");
                }
            }
            Ok(_) => {}
        }
        match app.read(&mut piece) {
            Ok(0) => return net::close(&mut ws, CloseCode::Normal, ""),
            Ok(n) => {
                busy = true;
                if ws.send(Message::binary(piece[..n].to_vec())).is_err() {
                    return;
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(_) => return net::close(&mut ws, CloseCode::Normal, ""),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use moe_engine::wire::{Cast, Nav};
    use moe_proto::{Command, ErrorCode, Reply, ViewAct, ViewInfo, ViewKind};

    use super::super::{Slot, Source};
    use super::*;
    use crate::policy::Scope;

    /// A browser engine with one page, as far as the views see it.
    #[derive(Default)]
    struct Pages {
        did: Mutex<Vec<String>>,
        at: Mutex<String>,
        popup: Mutex<Vec<String>>,
        shots: Mutex<u64>,
    }

    impl Pages {
        fn heard(&self, what: String) {
            lock(&self.did).push(what);
        }
        fn did(&self) -> Vec<String> {
            std::mem::take(&mut lock(&self.did))
        }
    }

    impl Engine for Pages {
        fn gone(&self) -> bool {
            false
        }
        fn open(&self, url: &str, _: Size, _: Slot) -> u64 {
            url.clone_into(&mut lock(&self.at));
            1
        }
        fn go(&self, _: u64, url: &str) {
            url.clone_into(&mut lock(&self.at));
            self.heard(format!("goes {url}"));
        }
        fn nav(&self, _: u64, _: Nav) {}
        fn at(&self, _: u64) -> Option<(String, String)> {
            Some((lock(&self.at).clone(), "Loja".into()))
        }
        fn popups(&self, _: u64) -> Vec<String> {
            std::mem::take(&mut lock(&self.popup))
        }
        fn size(&self, _: u64, size: Size) {
            self.heard(format!("{}x{}", size.width, size.height));
        }
        fn input(&self, _: u64, input: Input) {
            self.heard(format!("{input:?}"));
        }
        fn watch(&self, _: u64, _: Option<Cast>) {}
        fn shot(&self, _: u64, seen: u64) -> Option<(u64, Arc<str>)> {
            let n = *lock(&self.shots) + 1;
            (seen < n).then(|| (n, base64::engine::general_purpose::STANDARD.encode([0xff, 0xd8, 9]).into()))
        }
    }

    struct One(Arc<Pages>);
    impl Source for One {
        fn ready(&self) -> bool {
            true
        }
        fn start(&self) -> Result<Arc<dyn Engine>, String> {
            Ok(self.0.clone())
        }
    }

    const ROOM: Viewer = Viewer::Room(Size { width: 400, height: 700, scale: 1.0 });
    const SITE: &str = "http://localhost:3000";

    /// A page of `SITE` that is shared, and the key of its link.
    fn shared() -> (Arc<Pages>, Arc<Views>, u16, String) {
        let pages = Arc::new(Pages::default());
        let views = Views::new(Box::new(One(pages.clone())));
        let no = views.open(&format!("{SITE}/cart?of=ana"), None, None).unwrap();
        let share = Command::ShareView { view: no, on: true, mode: ViewMode::Together, direct: None };
        let refused = views.command(&share, Scope::Control).unwrap().unwrap_err();
        assert_eq!((refused.code, refused.reason), (ErrorCode::NotAvailable, Some(moe_proto::Reason::NoAccount)));
        views.set_door(Some("https://moe.example/v/#mac.".into()));
        assert!(views.command(&share, Scope::Control).unwrap().is_ok());
        let link = info(&views).shared.unwrap().link;
        let key = link.strip_prefix("https://moe.example/v/#mac.").unwrap().to_string();
        assert!(key.len() == 32, "{key}");
        pages.did();
        (pages, views, no, key)
    }

    fn info(views: &Views) -> ViewInfo {
        views.list().remove(0)
    }

    fn at(x: f32, y: f32) -> (Viewer, Viewer, Viewer) {
        let say = Viewer::Input;
        (say(Input::Move { x, y }), say(Input::Down { x, y }), say(Input::Up { x, y }))
    }

    /// Card MOE-1413.
    #[test]
    fn a_page_of_a_size_of_its_own_stays_so_whatever_room_there_is() {
        let (pages, views, no, _) = shared();
        let act = |act| views.command(&Command::ActOnView { view: no, act }, Scope::Control).unwrap().unwrap();
        let mut mine = views.look(no).unwrap();
        mine.say(ROOM, true);
        act(moe_proto::ViewAct::Size(Some((1920, 1080))));
        mine.say(Viewer::Room(Size { width: 500, height: 600, scale: 2.0 }), true);
        assert_eq!((pages.did(), info(&views).size), (vec!["400x700".into(), "1920x1080".into()], Some((1920, 1080))));
        // As a phone for a while, and back to it.
        act(moe_proto::ViewAct::Shape(moe_proto::ViewShape::Phone));
        act(moe_proto::ViewAct::Shape(moe_proto::ViewShape::Computer));
        act(moe_proto::ViewAct::Size(Some((9, 60000))));
        act(moe_proto::ViewAct::Size(None));
        mine.say(ROOM, true);
        assert_eq!(pages.did(), ["390x844", "1920x1080", "320x2560", "1280x800", "400x700"]);
        assert_eq!(info(&views).size, None);
    }

    #[test]
    fn a_guest_sees_and_touches_the_page_and_each_sees_where_the_others_point() {
        let (pages, views, no, key) = shared();
        let mut mine = views.look(no).unwrap();
        mine.say(ROOM, true);
        mine.say(Viewer::Others, true);
        assert_eq!(pages.did(), ["400x700"]);
        let mut ana = views.enter(&key, "  Ana\n Clara ").ok().unwrap();
        let mut bia = views.enter(&key, "Bia").ok().unwrap();
        for guest in [&mut ana, &mut bia] {
            guest.say(ROOM, true);
            assert!(guest.picture().unwrap().is_some());
        }
        assert_eq!(pages.did(), [""; 0], "the page is drawn for the person, whatever room a guest has");
        let names: Vec<_> = info(&views).shared.unwrap().guests.into_iter().map(|g| (g.n, g.name)).collect();
        assert_eq!(names, [(1, "Ana Clara".into()), (2, "Bia".into())]);

        // One who only points has the pointer of the page, and another only their own until that one stands still.
        let (moves, down, up) = at(10.0, 20.0);
        ana.say(moves.clone(), true);
        bia.say(at(30.0, 40.0).0, true);
        assert_eq!(pages.did(), ["Move { x: 10.0, y: 20.0 }"]);
        lock(&views.state).views[0].share.as_mut().unwrap().since -= STANDS * 2;
        bia.say(at(30.0, 40.0).0, true);
        ana.say(moves, true);
        assert_eq!(pages.did(), ["Move { x: 30.0, y: 40.0 }"]);
        ana.say(down.clone(), true);
        // While Ana presses, Bia waits; the person does not.
        let (bias, presses, lifts) = at(30.0, 40.0);
        for said in [&bias, &presses, &lifts] {
            bia.say(said.clone(), true);
        }
        ana.say(up, true);
        assert_eq!(pages.did(), ["Down { x: 10.0, y: 20.0 }", "Up { x: 10.0, y: 20.0 }"]);
        assert_eq!(info(&views).driver, moe_proto::ViewDriver::Person, "no agent takes it from under their hands");
        let who = |look: &mut Looking| look.others().map(|(_, all)| all.into_iter().map(|w| (w.n, w.at)).collect::<Vec<_>>());
        assert_eq!(who(&mut bia), Some(vec![(0, None), (1, Some((10.0, 20.0)))]));
        assert_eq!(who(&mut mine), Some(vec![(1, Some((10.0, 20.0))), (2, Some((30.0, 40.0)))]));
        assert_eq!(who(&mut mine), None, "nothing new");
        ana.say(down, true);
        mine.say(presses, true);
        assert_eq!(pages.did()[1], "Down { x: 30.0, y: 40.0 }");

        // The page is half as wide: the mouse of each is at the same part of it, and both hear it though nobody moved (card MOE-1412).
        who(&mut mine);
        let was = lock(&views.state).views[0].size;
        lock(&views.state).views[0].resized(Size { width: was.width / 2, ..was });
        let (size, now) = mine.others().unwrap();
        assert_eq!((size.width, now[0].at), (was.width / 2, Some((5.0, 20.0))));
        assert_eq!(who(&mut mine), None);

        // The packet of the stream says that it is no picture.
        drop(ana);
        let packet = mine.who().unwrap();
        let len = u32::from_le_bytes(packet[..4].try_into().unwrap());
        assert_eq!((len & WHO, (len & !WHO) as usize), (WHO, packet.len() - PICTURE_HEADER));
        let left: Vec<Who> = serde_json::from_slice(&packet[PICTURE_HEADER..]).unwrap();
        assert_eq!(left.iter().map(|w| w.n).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn what_a_guest_says_is_bounded() {
        let (pages, views, _, key) = shared();
        let mut ana = views.enter(&key, "Ana").ok().unwrap();
        let far = at(-1.0, 20.0).1;
        let nan = at(f32::NAN, 20.0).1;
        let wild = Viewer::Input(Input::Wheel { x: 1.0, y: 1.0, dx: 0.0, dy: f32::INFINITY });
        for said in [far, nan, wild, Viewer::Input(Input::Key("F12".into())), Viewer::Input(Input::Text("a\u{1b}b".into())), Viewer::Input(Input::Text("a".repeat(TEXT_MOST + 1)))] {
            ana.say(said, true);
        }
        assert_eq!(pages.did(), [""; 0]);
        ana.say(Viewer::Input(Input::Text("olá".into())), true);
        assert_eq!(pages.did(), ["Text(\"olá\")"]);
    }

    #[test]
    fn a_guest_stays_in_the_site() {
        let (pages, views, no, key) = shared();
        let mut ana = views.enter(&key, "Ana").ok().unwrap();
        ana.say(ROOM, true);
        let press = |ana: &mut Looking| {
            let (_, down, up) = at(1.0, 1.0);
            ana.say(down, true);
            ana.say(up, true);
        };
        press(&mut ana);
        // Another page of it is fine.
        *lock(&pages.at) = format!("{SITE}/pay");
        views.follow();
        assert!(ana.picture().unwrap().is_some());
        pages.did();
        // A link leads to another program of this computer: nothing of it is seen, and the page comes back.
        *lock(&pages.at) = "http://localhost:5432/secrets".into();
        *lock(&pages.shots) += 1;
        assert_eq!(ana.picture(), Ok(None));
        views.follow();
        assert_eq!(pages.did(), [format!("goes {SITE}/pay")]);
        assert!(ana.picture().unwrap().is_some());
        // One that opens another page beside it stays in the view, or nowhere.
        *lock(&pages.popup) = vec!["http://localhost:5432/".into()];
        views.follow();
        *lock(&pages.popup) = vec![format!("{SITE}/help")];
        views.follow();
        assert_eq!((pages.did(), views.list().len()), (vec![format!("goes {SITE}/help")], 1));
        // The person takes it elsewhere: that is not what they shared.
        views.act(no, &ViewAct::Go(format!("{SITE}/again"))).unwrap();
        assert!(info(&views).shared.is_some());
        views.act(no, &ViewAct::Go("http://localhost:8080/".into())).unwrap();
        assert_eq!((info(&views).shared, ana.picture()), (None, Err(())));
        assert_eq!(views.enter(&key, "Bia").err(), Some(ENDED));
    }

    #[test]
    fn a_share_ends_when_the_person_says_when_its_day_is_over_and_with_the_account() {
        let (_, views, no, key) = shared();
        assert_eq!(views.enter("", "x").err(), Some(ENDED));
        assert_eq!(views.enter(&key[1..], "x").err(), Some(ENDED));
        let mut all: Vec<_> = (0..GUESTS).map(|_| views.enter(&key, "x").ok().unwrap()).collect();
        assert_eq!(views.enter(&key, "x").err(), Some(FULL));
        // A device that only looks knows of it, and has no way in.
        let Some(Ok(Reply::Views(seen))) = views.command(&Command::ListViews, Scope::Read) else { panic!() };
        let seen = seen.views[0].shared.clone().unwrap();
        assert_eq!((seen.link.as_str(), seen.guests.len()), ("", GUESTS));
        // They reach this computer with nothing between only once the person said so, and no longer when they take it back.
        assert!(info(&views).shared.unwrap().direct == Some(false) && !all[0].may_go_direct());
        views.share(no, true, ViewMode::Together, Some(true)).unwrap();
        assert!(info(&views).shared.unwrap().direct == Some(true) && all[0].may_go_direct());
        // Asked again it is the same one.
        views.share(no, true, ViewMode::Together, None).unwrap();
        assert!(all[0].may_go_direct());
        views.share(no, true, ViewMode::Together, Some(false)).unwrap();
        assert!(!all[0].may_go_direct());
        assert!(views.enter(&key, "x").err() == Some(FULL) && info(&views).shared.unwrap().link.ends_with(&key));

        lock(&views.state).views[0].share.as_mut().unwrap().until = SystemTime::now();
        assert_eq!((all[0].picture(), info(&views).shared), (Err(()), None));
        views.follow();
        assert!(lock(&views.state).views[0].share.is_none());
        all.clear();

        for ends in [&(|| views.share(no, false, ViewMode::Together, None).unwrap()) as &dyn Fn(), &|| views.set_door(None)] {
            views.set_door(Some("https://moe.example/v/#mac.".into()));
            views.share(no, true, ViewMode::Together, None).unwrap();
            let link = info(&views).shared.unwrap().link;
            let mut ana = views.enter(link.rsplit('.').next().unwrap(), "Ana").ok().unwrap();
            ends();
            assert_eq!((ana.picture(), info(&views).shared), (Err(()), None));
        }
    }

    /// Card MOE-1390: one touches, and the others wait for a turn; whoever has it hands it on, and one who leaves does too.
    #[test]
    fn while_it_is_presented_only_who_has_the_turn_touches_it() {
        let (pages, views, no, key) = shared();
        let mut all: Vec<_> = ["Ana", "Bia", "Caio"].map(|n| views.enter(&key, n).ok().unwrap()).into();
        views.share(no, true, ViewMode::Turns, None).unwrap();
        let state = |views: &Views| info(views).shared.map(|s| (s.turn, s.line, s.guests.len())).unwrap();
        let press = |look: &mut Looking| {
            let (moves, down, up) = at(1.0, 1.0);
            for said in [moves, down, up] {
                look.say(said, true);
            }
            !pages.did().is_empty()
        };
        assert_eq!(state(&views), (0, vec![], 3), "who was in stays, and the person has it");
        assert!(!press(&mut all[0]) && press(&mut views.look(no).unwrap()));
        for n in [1, 0, 1, 2] {
            all[n].wants(true);
        }
        assert_eq!(state(&views), (0, vec![2, 1, 3], 3), "each once, in the order they asked");
        views.pass_turn(no, None).unwrap();
        assert_eq!(state(&views), (2, vec![1, 3], 3));
        assert!(press(&mut all[1]) && !press(&mut all[0]) && press(&mut views.look(no).unwrap()));
        all[0].wants(false);
        assert_eq!(state(&views), (2, vec![3], 3), "out of the line");
        all[1].wants(false);
        assert_eq!(state(&views), (3, vec![], 3), "handed on");
        drop(all.pop());
        assert_eq!(state(&views), (0, vec![], 2), "nobody waits: it is the person's again");
        views.pass_turn(no, Some(1)).unwrap();
        views.pass_turn(no, Some(9)).unwrap();
        assert!(state(&views).0 == 1 && press(&mut all[0]));
        views.pass_turn(no, Some(0)).unwrap();
        assert!(!press(&mut all[0]));
        views.share(no, true, ViewMode::Together, None).unwrap();
        assert!(press(&mut all[0]) && press(&mut all[1]) && info(&views).shared.unwrap().link.ends_with(&key));
        assert!(views.pass_turn(no + 1, None).is_err());
    }

    #[test]
    fn each_opens_the_app_itself_only_while_they_may_and_only_that_program() {
        let app = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = app.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut one in app.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut said = [0; 64];
                    while let Ok(n @ 1..) = one.read(&mut said) {
                        let _ = one.write_all(&said[..n]);
                    }
                });
            }
        });
        let pages = Arc::new(Pages::default());
        let views = Views::new(Box::new(One(pages)));
        let no = views.open(&format!("http://localhost:{port}/cart?of=ana"), None, None).unwrap();
        views.set_door(Some("https://moe.example/v/#mac.".into()));
        views.share(no, true, ViewMode::Each, None).unwrap();
        let link = info(&views).shared.unwrap().link;
        let mut ana = views.enter(link.rsplit('.').next().unwrap(), "Ana").ok().unwrap();
        let how = |look: &Looking| look.how().unwrap().app;
        let app = how(&ana).unwrap();
        assert_eq!((app.host.as_str(), app.path.as_str(), app.pass.len()), (format!("localhost:{port}").as_str(), "/cart?of=ana", 32));
        ana.say(at(1.0, 1.0).1, true);

        // Both ends of a line of the central server.
        let through = |views: &Arc<Views>, pass: &str| {
            let near = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let far = TcpStream::connect(near.local_addr().unwrap()).unwrap();
            far.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let (here, _) = near.accept().unwrap();
            let (views, pass) = (views.clone(), pass.to_string());
            std::thread::spawn(move || {
                let ws = Ws::from_raw_socket(moe_host::local::Stream::Tcp(here), tungstenite::protocol::Role::Server, None);
                serve_site(ws, &views, &pass, &AtomicBool::new(false));
            });
            tungstenite::WebSocket::from_raw_socket(far, tungstenite::protocol::Role::Client, None)
        };
        let closed = |ws: &mut tungstenite::WebSocket<TcpStream>| match ws.read() {
            Ok(Message::Close(Some(why))) => why.reason.to_string(),
            other => panic!("{other:?}"),
        };
        let mut line = through(&views, &app.pass);
        line.send(Message::binary(b"GET / HTTP/1.1".to_vec())).unwrap();
        assert_eq!(line.read().unwrap().into_data(), &b"GET / HTTP/1.1"[..]);
        assert_eq!(closed(&mut through(&views, "")), ENDED);
        assert_eq!(closed(&mut through(&views, &app.pass[1..])), ENDED);
        // Another way to be in it, or the end of theirs, ends what is open too.
        views.share(no, true, ViewMode::Turns, None).unwrap();
        assert!(how(&ana).is_none());
        assert_eq!(closed(&mut line), ENDED);
        views.share(no, true, ViewMode::Each, None).unwrap();
        let mut line = through(&views, &app.pass);
        drop(ana);
        assert_eq!(closed(&mut line), ENDED);

        for (url, may) in [("http://127.0.0.1:3000/", true), ("http://[::1]/", true), ("http://loja.localhost:4000/", true), ("http://localhost.example.com/", false), ("http://192.168.0.7:3000/", false), ("https://example.com/", false)] {
            assert_eq!(program(site(url)).is_some(), may, "{url}");
        }
        let far = views.open("https://localhost:3000/", None, None).unwrap();
        assert!(views.share(far, true, ViewMode::Each, None).is_err() && views.share(far, true, ViewMode::Turns, None).is_ok());
    }

    /// An app that draws itself has no address, so nothing takes a guest out of it.
    #[test]
    fn an_app_is_shared_too() {
        let (pages, views, _, _) = shared();
        let no = views.show(ViewKind::App, pages, "App".into(), super::super::SIZE, None);
        views.share(no, true, ViewMode::Together, None).unwrap();
        let link = views.list()[1].shared.clone().unwrap().link;
        let mut ana = views.enter(link.rsplit('.').next().unwrap(), "Ana").ok().unwrap();
        ana.say(ROOM, true);
        assert!(ana.picture().unwrap().is_some());
    }
}
