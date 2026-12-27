//! A view that others see and touch by a link (card MOE-1379, `docs/specs/2026-12-27-a-central-server.md`). This Moe keeps the share and
//! rules it; the central server of the account only carries what is said. It is in memory alone, so it ends with Moe.
//!
//! A guest is a viewer of one view and of nothing else. What they say is not the protocol of Moe but the few words of [`Said`], so there is
//! no command they could send: no list, no conversation, no terminal, no address.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use moe_engine::wire::{Input, PICTURE_HEADER, Size, Viewer, WHO, Who};
use moe_proto::{ViewGuest, ViewShare};
use serde::Deserialize;
use tungstenite::Message;
use tungstenite::protocol::frame::coding::CloseCode;

use super::{Engine, Looking, View, Views, lock};
use crate::links::{Ws, heard};
use crate::net;

const GOOD_FOR: Duration = Duration::from_secs(24 * 60 * 60);
const GUESTS: usize = 8;
/// A press holds the pointer of the page, so that two people who drag do not pull at each other; one that is never let go of ends by this.
const HELD: Duration = Duration::from_secs(5);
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
    /// Who did something in it last: their pointer is the page's.
    last: Option<u64>,
    /// And it was a guest: where the page goes from there is no choice of the person's.
    guests_turn: bool,
}

struct Guest {
    n: u8,
    id: u64,
    name: String,
}

/// `scheme://host:port` of an address.
fn site(url: &str) -> &str {
    let from = url.find("://").map_or(0, |at| at + 3);
    let end = url[from..].find(['/', '?', '#']).map_or(url.len(), |at| from + at);
    &url[..end]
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
        self.good().then(|| ViewShare { link: self.link.clone(), until: i64::try_from(until).unwrap_or(i64::MAX), guests })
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
        let others = self.held.is_some_and(|(by, since)| by != id && since.elapsed() < HELD);
        let lets = match input {
            Input::Move { .. } => !others && (guest.is_none() || self.last == Some(id)),
            // The person's own press is never kept waiting.
            Input::Down { .. } => guest.is_none() || !others,
            Input::Up { .. } => self.held.is_some_and(|(by, _)| by == id) || guest.is_none(),
            _ => true,
        };
        if lets && !matches!(input, Input::Move { .. }) {
            self.held = matches!(input, Input::Down { .. }).then(|| (id, Instant::now()));
            (self.last, self.guests_turn) = (Some(id), guest.is_some());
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

    pub(super) fn share(&self, no: u16, on: bool) -> Result<(), String> {
        let door = lock(&self.door).clone().unwrap_or_default();
        let mut state = lock(&self.state);
        let view = state.views.iter_mut().find(|v| v.no == no).ok_or("there is no such view")?;
        if !on {
            view.share = None;
        } else if view.share.as_ref().is_none_or(|s| !s.good()) {
            let secret = crate::secret::random_bytes::<24>().map_err(|e| e.to_string())?;
            let key = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(secret);
            let home = view.own.is_none().then(|| (site(&view.url).to_string(), view.url.clone()));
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
                guests_turn: false,
            });
        }
        drop(state);
        self.changed();
        Ok(())
    }

    /// Someone comes in by the link whose key this is.
    fn enter(&self, key: &str, name: &str) -> Result<Looking, &'static str> {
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
        share.guests.push(Guest { n, id, name });
        share.version += 1;
        view.looking.push((id, None));
        view.used = Instant::now();
        let (no, views) = (view.no, self.me.upgrade().ok_or(ENDED)?);
        drop(state);
        self.changed();
        Ok(Looking { views, no, id, room: None, pictures: false, seen: 0, guest: Some(n), others: Some(0) })
    }
}

impl Looking {
    /// Who else is in the view and where they point, when it is news to this viewer.
    fn others(&mut self) -> Option<(Size, Vec<Who>)> {
        let knew = self.others?;
        let state = lock(&self.views.state);
        let view = state.views.iter().find(|v| v.no == self.no)?;
        let version = view.share.as_ref().map_or(0, |s| s.version);
        self.others = Some(version);
        (version != knew).then(|| (view.size, view.share.as_ref().map(|s| s.who(self.guest)).unwrap_or_default()))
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
}

/// All a guest can say after it.
#[derive(Deserialize)]
enum Said {
    /// The room they have, for how large the pictures are.
    Room(Size),
    Input(Input),
    /// A picture is on their screen.
    Got,
    Here,
}

const LOOK: Duration = Duration::from_millis(20);
const STALL: Duration = Duration::from_secs(10);
const HELLO_WITHIN: Duration = Duration::from_secs(10);
/// A page says it is there more often than this.
const SILENCE: Duration = Duration::from_secs(90);
/// Pictures on their way: what a slow guest has not seen yet is not sent, so they always see the newest.
const COMING: u32 = 3;
const TELL_EVERY: Duration = Duration::from_millis(40);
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
    let why = match hello.map(|h| views.enter(&h.key, &h.name)) {
        None => "what",
        Some(Err(why)) => why,
        Some(Ok(guest)) => {
            let no = guest.no;
            tell(&format!("view:{no} came in"));
            let why = show(&mut ws, guest, over);
            tell(&format!("view:{no} left: {why}"));
            why
        }
    };
    net::close(&mut ws, CloseCode::Policy, why);
}

/// Pictures and pointers out, touches in. Why it ended.
fn show(ws: &mut Ws, mut guest: Looking, over: &AtomicBool) -> &'static str {
    let title = lock(&guest.views.state).views.iter().find(|v| v.no == guest.no).map(|v| v.title.clone()).unwrap_or_default();
    let hello = serde_json::json!({ "you": guest.guest, "title": title });
    if ws.send(Message::text(hello.to_string())).is_err() {
        return "gone";
    }
    let (mut last, mut told, mut coming) = (Instant::now(), Instant::now(), 0_u32);
    loop {
        if over.load(Ordering::Acquire) {
            return "away";
        }
        match heard(ws) {
            Err(()) | Ok(Some(Message::Close(_))) => return "gone",
            Ok(Some(Message::Text(said))) => {
                last = Instant::now();
                match serde_json::from_str(&said) {
                    Ok(Said::Room(room)) => guest.say(Viewer::Room(room), true),
                    Ok(Said::Input(input)) => guest.say(Viewer::Input(input), true),
                    Ok(Said::Got) => coming = coming.saturating_sub(1),
                    Ok(Said::Here) => {}
                    Err(_) => return "what",
                }
            }
            Ok(Some(_)) => last = Instant::now(),
            Ok(None) if last.elapsed() > SILENCE => return "gone",
            Ok(None) => {}
        }
        if told.elapsed() >= TELL_EVERY
            && let Some((size, who)) = guest.others()
        {
            told = Instant::now();
            let said = serde_json::json!({ "who": who, "size": [size.width, size.height] });
            if ws.send(Message::text(said.to_string())).is_err() {
                return "gone";
            }
        }
        // Asked also while enough are on their way: this is what says that the share is over.
        if coming >= COMING {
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
                if ws.send(Message::binary(picture)).is_err() {
                    return "gone";
                }
            }
            Ok(None) => {}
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
        let share = Command::ShareView { view: no, on: true };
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

        // One who only points moves their pointer, and not the one of the page.
        let (moves, down, up) = at(10.0, 20.0);
        ana.say(moves.clone(), true);
        assert_eq!(pages.did(), [""; 0]);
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
        // Asked again it is the same one.
        views.share(no, true).unwrap();
        assert!(views.enter(&key, "x").err() == Some(FULL) && info(&views).shared.unwrap().link.ends_with(&key));

        lock(&views.state).views[0].share.as_mut().unwrap().until = SystemTime::now();
        assert_eq!((all[0].picture(), info(&views).shared), (Err(()), None));
        views.follow();
        assert!(lock(&views.state).views[0].share.is_none());
        all.clear();

        for ends in [&(|| views.share(no, false).unwrap()) as &dyn Fn(), &|| views.set_door(None)] {
            views.set_door(Some("https://moe.example/v/#mac.".into()));
            views.share(no, true).unwrap();
            let link = info(&views).shared.unwrap().link;
            let mut ana = views.enter(link.rsplit('.').next().unwrap(), "Ana").ok().unwrap();
            ends();
            assert_eq!((ana.picture(), info(&views).shared), (Err(()), None));
        }
    }

    /// An app that draws itself has no address, so nothing takes a guest out of it.
    #[test]
    fn an_app_is_shared_too() {
        let (pages, views, _, _) = shared();
        let no = views.show(ViewKind::App, pages, "App".into(), super::super::SIZE, None);
        views.share(no, true).unwrap();
        let link = views.list()[1].shared.clone().unwrap().link;
        let mut ana = views.enter(link.rsplit('.').next().unwrap(), "Ana").ok().unwrap();
        ana.say(ROOM, true);
        assert!(ana.picture().unwrap().is_some());
    }
}
