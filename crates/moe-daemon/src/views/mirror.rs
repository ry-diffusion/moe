//! The page itself for who comes by a link (card MOE-1392, ADR 0207), in the place of a picture of it. A script of Moe in the page says what it is
//! made of and what changes in it (`mirror/page.js`), this keeps what a guest needs to catch up, and their browser draws it
//! (`central/page/v/mirror.js`). A page that only a picture shows (a video, a drawing in three dimensions) says so, and then the pictures come as before.
//!
//! The page is not trusted: all of it is bytes for the guest's browser, bounded here, and that browser runs none of it.

use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use base64::Engine as _;
use moe_engine::wire::Input;
use tungstenite::Message;

use super::{Engine, Looking, Views, lock, shares};
use moe_proto::ViewMode;

/// `mirror/record.min.js` is rrweb's, of the same version as `central/page/v/replay.min.js`.
const SCRIPT: &str = concat!(include_str!("mirror/record.min.js"), "\n", include_str!("mirror/page.js"));
const TAKE: &str = "return globalThis.moeMirror ? await moeMirror.take() : \"none\"";
const ANEW: &str = "globalThis.moeMirror?.anew(); return \"\"";

/// The head of a message, as `mirror/page.js` writes it.
const NEW: u8 = 0x40;
const KIND: u8 = 0x3f;
const CHANGES: u8 = 0;
const FILE: u8 = 1;
const PICTURE: u8 = 2;
/// What is drawn in a canvas: four bytes of which one it is, and the picture.
const DRAWING: u8 = 3;
/// Fourth byte of a message to a guest: a picture begins with its length, which never has it.
const MARK: u8 = 0x40;

/// Of the files of one page and of what changed since it was last whole. `mirror/page.js` sends less of both.
const FILES_MOST: usize = 48 << 20;
const CHANGES_MOST: usize = 8 << 20;
/// Of what is drawn in the canvases of a page: how many, and their bytes.
const DRAWINGS_MOST: (usize, usize) = (256, 16 << 20);
/// With more changes than this to catch up with, who comes is sent the page whole again.
const LONG: usize = 1 << 20;
/// The script waits a second for something to tell, and its longest work is a file.
const ANSWER: Duration = Duration::from_secs(12);
const AIM: Duration = Duration::from_millis(400);
const SOON: Duration = Duration::from_millis(10);
const LATER: Duration = Duration::from_millis(100);

/// What there is of a page, for whoever has not had it.
#[derive(Default)]
struct Copy {
    /// The page can be copied, and it said so.
    shows: bool,
    /// The same, once it said anything.
    can: Option<bool>,
    /// Moves when another page is there: its files are others.
    page: u64,
    files: Vec<Message>,
    /// Moves when the page comes whole: what was before it is of no use.
    whole: u64,
    changes: Vec<Message>,
    /// The newest of each canvas, in the order they came, by its number in `drew`: one that was not sent yet is of no use after the next.
    drawings: Vec<(u64, Message)>,
    drew: u64,
    bytes: [usize; 2],
}

impl Copy {
    /// Another page: what is on the guests' screens stays until this one is there.
    fn starts(&mut self) {
        (self.page, self.whole, self.bytes) = (self.page + 1, self.whole + 1, [0; 2]);
        self.files.clear();
        self.changes.clear();
        self.drawings.clear();
    }

    /// Takes one line of what the page said; `false`: it is too much, or is no such thing.
    fn hears(&mut self, line: &str) -> bool {
        let Some((head, rest)) = line.split_at_checked(2) else { return false };
        let (Ok(head), Ok(rest)) = (u8::from_str_radix(head, 16), base64::engine::general_purpose::STANDARD.decode(rest)) else { return false };
        let mut all = vec![head, 0, 0, MARK];
        all.extend(rest);
        match head & KIND {
            PICTURE => {
                self.shows = all.get(4) == Some(&0);
                self.can = Some(self.shows);
                if !self.shows {
                    (self.whole, self.bytes[0]) = (self.whole + 1, 0);
                    self.changes.clear();
                    self.drawings.clear();
                }
            }
            CHANGES => {
                if head & NEW != 0 {
                    (self.whole, self.bytes[0]) = (self.whole + 1, 0);
                    self.changes.clear();
                    self.drawings.clear();
                }
                self.bytes[0] += all.len();
                self.changes.push(Message::binary(all));
            }
            FILE => {
                self.bytes[1] += all.len();
                self.files.push(Message::binary(all));
            }
            DRAWING if all.len() > 8 => {
                let new = Message::binary(all);
                self.drawings.retain(|(_, old)| of_canvas(old) != of_canvas(&new));
                self.drew += 1;
                self.drawings.push((self.drew, new));
                let bytes = |of: &[(u64, Message)]| of.iter().map(|(_, m)| m.len()).sum::<usize>();
                while self.drawings.len() > DRAWINGS_MOST.0 || bytes(&self.drawings) > DRAWINGS_MOST.1 {
                    self.drawings.remove(0);
                }
            }
            _ => return false,
        }
        self.bytes[0] <= CHANGES_MOST && self.bytes[1] <= FILES_MOST
    }
}

fn of_canvas(m: &Message) -> Option<Vec<u8>> {
    match m {
        Message::Binary(all) => Some(all.get(4..8)?.to_vec()),
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct Mirror(Mutex<Copy>);

/// How far one guest is in it.
#[derive(Default)]
pub(super) struct Copied {
    of: Arc<Mirror>,
    page: u64,
    files: usize,
    whole: u64,
    changes: usize,
    drawn: u64,
    /// How far from where they pressed the thing they pressed is, until they let go.
    off: (f32, f32),
}

impl Copied {
    /// The next message for this guest. `Err`: a picture is what shows the page.
    fn next(&mut self) -> Result<Option<Message>, ()> {
        let copy = lock(&self.of.0);
        if !copy.shows {
            return Err(());
        }
        if self.page != copy.page {
            (self.page, self.files) = (copy.page, 0);
        }
        if self.whole != copy.whole {
            (self.whole, self.changes) = (copy.whole, 0);
        }
        // The files first: what comes after them has them in it.
        let (from, at) = if self.files < copy.files.len() { (&copy.files, &mut self.files) } else { (&copy.changes, &mut self.changes) };
        let next = from.get(*at).cloned();
        *at += usize::from(next.is_some());
        if next.is_some() || self.changes == 0 {
            return Ok(next);
        }
        // What is drawn in a page they have.
        let new = copy.drawings.iter().find(|(n, _)| *n > self.drawn);
        Ok(new.map(|(n, m)| {
            self.drawn = *n;
            m.clone()
        }))
    }

    /// Whether they have a page to look at, or are being sent one.
    fn began(&self) -> bool {
        self.changes > 0 || self.files > 0
    }
}

/// What a guest is to be sent now.
pub(super) enum Next {
    Picture,
    Copy(Option<Message>),
}

impl Looking {
    /// The next message of the copy of the page, or that the pictures are what this guest gets.
    pub(super) fn copy(&mut self) -> Next {
        let Some(copied) = &mut self.copied else { return Next::Picture };
        let next = copied.next();
        // Until the first of it is there a picture is better than nothing.
        let copies = next.as_ref().is_ok_and(|n| n.is_some() || copied.began());
        if self.room.is_some() && self.pictures == copies {
            (self.pictures, self.seen) = (!copies, 0);
            self.views.draw_for(self.no, self.mine());
        }
        if copies { Next::Copy(next.unwrap_or_default()) } else { Next::Picture }
    }

    /// Follows the page for this guest from now on, or no longer.
    pub(super) fn copies(&mut self, on: bool) {
        if !on {
            // The pictures again, from the newest: the page stays on their screen until it is there.
            if self.copied.take().is_some() && self.room.is_some() && !self.pictures {
                (self.pictures, self.seen) = (true, 0);
                self.views.draw_for(self.no, self.mine());
            }
        } else if self.copied.is_none() {
            self.copied = self.views.mirror(self.no).map(|of| Copied { of, ..Copied::default() });
        }
    }

    /// Whether it is a page of a site, which may be copied.
    pub(super) fn is_a_page(&self) -> bool {
        lock(&self.views.state).views.iter().any(|v| v.no == self.no && v.own.is_none() && v.design.is_none())
    }

    /// Whether the page that is there now can be copied. `None`: it did not say yet, or this guest has the pictures.
    pub(super) fn can_copy(&self) -> Option<bool> {
        lock(&self.copied.as_ref()?.of.0).can
    }

    /// Chooses the option `n` of the list `on` of the copy. Who may press a key may do this.
    pub(super) fn picks(&mut self, on: u32, n: u32) {
        if self.copied.is_some() {
            let body = format!("globalThis.moeMirror?.pick({on}, {n})");
            self.does(&Input::Key("Enter".into()), |engine, page| {
                engine.run(page, &body);
            });
        }
    }

    /// A press on `(x, y)` of the thing `on` of the copy, in parts of its size: the same thing may be elsewhere in the page itself, whose letters
    /// are other ones. The moves after it and the end of the press go as far aside.
    pub(super) fn aimed(&mut self, on: Option<(u32, f32, f32)>, input: Input) -> Input {
        let Some(copied) = &mut self.copied else { return input };
        if let (Some((on, fx, fy)), Input::Down { x, y }) = (on, &input) {
            let ask = format!("return globalThis.moeMirror?.at({on}, {fx}, {fy}) ?? \"\"");
            let said = self.views.of(self.no).and_then(|(engine, page)| answer(engine.as_ref(), page, &ask, AIM)).unwrap_or_default();
            let there = said.split_once(' ').and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)));
            copied.off = there.filter(|(a, b)| a.is_finite() && b.is_finite()).map_or((0.0, 0.0), |(a, b)| (a - x, b - y));
        }
        let (dx, dy) = copied.off;
        match input {
            Input::Down { x, y } => Input::Down { x: x + dx, y: y + dy },
            Input::Move { x, y } => Input::Move { x: x + dx, y: y + dy },
            Input::Up { x, y } => {
                copied.off = (0.0, 0.0);
                Input::Up { x: x + dx, y: y + dy }
            }
            other => other,
        }
    }
}

/// What a script says, when it does within `limit`.
fn answer(engine: &dyn Engine, page: u64, body: &str, limit: Duration) -> Option<String> {
    let (seq, until) = (engine.run(page, body), Instant::now() + limit);
    loop {
        if let Some(said) = engine.ran(page, seq) {
            return Some(said);
        }
        if engine.gone() || engine.crashed(page) || Instant::now() >= until {
            return None;
        }
        std::thread::sleep(SOON);
    }
}

impl Views {
    /// The engine and the page of a view, while it is awake.
    fn of(&self, no: u16) -> Option<(Arc<dyn Engine>, u64)> {
        let state = lock(&self.state);
        let page = state.views.iter().find(|v| v.no == no)?.page?;
        Some((state.engine.clone()?, page))
    }

    /// What copies the page of a view, for as long as somebody has it. `None`: it is no page.
    fn mirror(&self, no: u16) -> Option<Arc<Mirror>> {
        let mut state = lock(&self.state);
        let view = state.views.iter_mut().find(|v| v.no == no && v.own.is_none() && v.design.is_none())?;
        if let Some(there) = view.mirror.upgrade() {
            let long = lock(&there.0).bytes[0] > LONG;
            let page = view.page.zip(state.engine.clone()).filter(|_| long);
            if let Some((page, engine)) = page {
                engine.run(page, ANEW);
            }
            return Some(there);
        }
        let mirror = Arc::new(Mirror::default());
        view.mirror = Arc::downgrade(&mirror);
        let (views, of) = (self.me.clone(), view.mirror.clone());
        let mut on = false;
        let work = move || while follow(&views, no, &of, &mut on).is_some() {};
        std::thread::Builder::new().name("moe-mirror".into()).spawn(work).inspect_err(|e| tracing::error!(error = %e, "no thread to copy a page")).ok()?;
        Some(mirror)
    }

    /// Whether the page is in the site that is shared, and everybody is in the same one.
    fn is_copied(&self, no: u16, said: Option<&str>) -> Option<bool> {
        let state = lock(&self.state);
        let view = state.views.iter().find(|v| v.no == no)?;
        let share = view.share.as_ref()?;
        let (Some(engine), Some(page)) = (&state.engine, view.page) else { return Some(false) };
        Some(share.mode() != ViewMode::Each && shares::is_home(view, engine.as_ref(), page) && said.is_none_or(|site| share.has(site)))
    }
}

/// One turn of asking the page, whose script is put there by the first. `None`: nobody has the copy any more, or there is nothing to copy.
fn follow(views: &Weak<Views>, no: u16, mirror: &Weak<Mirror>, on: &mut bool) -> Option<()> {
    let views = views.upgrade()?;
    let home = mirror.upgrade().and(views.is_copied(no, None))?;
    let page = views.of(no).filter(|_| home);
    let Some((engine, page)) = page else {
        std::thread::sleep(LATER);
        return Some(());
    };
    let said = if *on { answer(engine.as_ref(), page, TAKE, ANSWER) } else { Some("none".into()) };
    let mirror = mirror.upgrade()?;
    match said.as_deref() {
        // Another page than before, or the first.
        Some("none") => {
            lock(&mirror.0).starts();
            let said = answer(engine.as_ref(), page, SCRIPT, ANSWER);
            *on = said.as_deref() == Some("on");
            if !*on {
                tracing::info!(view = no, said = said.unwrap_or_default(), "a page is not copied");
                lock(&mirror.0).shows = false;
                std::thread::sleep(LATER * 10);
            }
        }
        // It said where it is itself: a page of another site never goes out.
        Some(said) if !said.is_empty() => {
            let mut lines = said.split('\n');
            if views.is_copied(no, lines.next())? {
                let mut copy = lock(&mirror.0);
                if !lines.all(|line| copy.hears(line)) {
                    // Too much since it was whole, or no sense in it: from the start.
                    tracing::info!(view = no, bytes = ?copy.bytes, "the copy of a page starts again");
                    let files = copy.bytes[1] > FILES_MOST;
                    copy.changes.clear();
                    (copy.whole, copy.bytes[0], copy.shows) = (copy.whole + 1, 0, copy.shows && !files);
                    drop(copy);
                    engine.run(page, ANEW);
                }
            }
        }
        Some(_) => {}
        None => std::thread::sleep(LATER),
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, VecDeque};

    use moe_engine::wire::{Cast, Size, Viewer};
    use moe_proto::Command;

    use super::super::{Slot, Source};
    use super::*;
    use crate::policy::Scope;

    const SITE: &str = "http://localhost:3000";

    /// A page that says what the test gives it to say.
    #[derive(Default)]
    struct Page {
        says: Mutex<VecDeque<String>>,
        ran: Mutex<HashMap<u64, String>>,
        did: Mutex<Vec<String>>,
        at: Mutex<String>,
        n: Mutex<u64>,
        /// Its script is in it: not after it went to another page.
        on: Mutex<bool>,
    }

    impl Page {
        fn say(&self, site: &str, lines: &[(u8, &[u8])]) {
            let line = |(head, bytes): &(u8, &[u8])| format!("{head:02x}{}", base64::engine::general_purpose::STANDARD.encode(bytes));
            let all: Vec<String> = std::iter::once(site.into()).chain(lines.iter().map(line)).collect();
            lock(&self.says).push_back(all.join("\n"));
        }
        fn did(&self) -> Vec<String> {
            std::mem::take(&mut lock(&self.did))
        }
    }

    impl Engine for Page {
        fn gone(&self) -> bool {
            false
        }
        fn open(&self, url: &str, _: Size, _: Slot) -> u64 {
            url.clone_into(&mut lock(&self.at));
            1
        }
        fn go(&self, _: u64, url: &str) {
            url.clone_into(&mut lock(&self.at));
        }
        fn at(&self, _: u64) -> Option<(String, String)> {
            Some((lock(&self.at).clone(), "Loja".into()))
        }
        fn size(&self, _: u64, _: Size) {}
        fn input(&self, _: u64, input: Input) {
            lock(&self.did).push(format!("{input:?}"));
        }
        fn watch(&self, _: u64, cast: Option<Cast>) {
            lock(&self.did).push(if cast.is_some() { "pictures" } else { "no pictures" }.into());
        }
        fn shot(&self, _: u64, seen: u64) -> Option<(u64, Arc<str>)> {
            (seen < 1).then(|| (1, base64::engine::general_purpose::STANDARD.encode([0xff, 0xd8, 9]).into()))
        }
        fn run(&self, _: u64, body: &str) -> u64 {
            let mut n = lock(&self.n);
            *n += 1;
            let said = if body == SCRIPT {
                *lock(&self.on) = true;
                "on".into()
            } else if body == TAKE {
                if *lock(&self.on) { lock(&self.says).pop_front().unwrap_or_default() } else { "none".into() }
            } else if body == ANEW {
                lock(&self.did).push("anew".into());
                String::new()
            } else if body.contains("moeMirror?.pick(") {
                lock(&self.did).push(body.into());
                String::new()
            } else if body.contains("moeMirror?.at(7,") {
                "150.5 40".into()
            } else {
                String::new()
            };
            lock(&self.ran).insert(*n, said);
            *n
        }
        fn ran(&self, _: u64, seq: u64) -> Option<String> {
            lock(&self.ran).remove(&seq)
        }
    }

    struct One(Arc<Page>);
    impl Source for One {
        fn ready(&self) -> bool {
            true
        }
        fn start(&self) -> Result<Arc<dyn Engine>, String> {
            Ok(self.0.clone())
        }
    }

    fn shared() -> (Arc<Page>, Arc<Views>, u16, String) {
        let page = Arc::new(Page::default());
        let views = Views::new(Box::new(One(page.clone())));
        let no = views.open(&format!("{SITE}/"), None, None).unwrap();
        views.set_door(Some("https://moe.example/v/#mac.".into()));
        views.command(&Command::ShareView { view: no, on: true, mode: ViewMode::Together, direct: None }, Scope::Control).unwrap().unwrap();
        let link = views.list().remove(0).shared.unwrap().link;
        (page, views, no, link.rsplit('.').next().unwrap().into())
    }

    fn comes(views: &Views, key: &str) -> Looking {
        let mut guest = views.enter(key, "Ana").ok().unwrap();
        guest.say(Viewer::Room(Size { width: 400, height: 700, scale: 1.0 }), true);
        guest.copies(true);
        guest
    }

    /// What comes until `n` messages did: their heads and their bytes.
    fn takes(guest: &mut Looking, n: usize) -> Vec<(u8, Vec<u8>)> {
        let (until, mut all) = (Instant::now() + Duration::from_secs(5), Vec::new());
        while all.len() < n {
            assert!(Instant::now() < until, "{all:?}");
            match guest.copy() {
                Next::Copy(Some(m)) => {
                    let bytes = m.into_data();
                    assert_eq!(bytes[1..4], [0, 0, MARK]);
                    all.push((bytes[0], bytes[4..].to_vec()));
                }
                _ => std::thread::sleep(SOON),
            }
        }
        all
    }

    fn becomes(guest: &mut Looking, copies: bool) {
        let until = Instant::now() + Duration::from_secs(5);
        while matches!(guest.copy(), Next::Copy(_)) != copies {
            assert!(Instant::now() < until);
            std::thread::sleep(SOON);
        }
    }

    const CAN: (u8, &[u8]) = (PICTURE, &[0]);
    const CANNOT: (u8, &[u8]) = (PICTURE, &[1]);

    #[test]
    fn a_guest_has_the_page_itself_and_pictures_when_it_cannot_be_copied() {
        let (page, views, no, key) = shared();
        let mut ana = comes(&views, &key);
        assert!(matches!(ana.copy(), Next::Picture) && ana.picture().unwrap().is_some(), "a picture until the page is there");
        page.say(SITE, &[CAN, (FILE | NEW, b"font"), (CHANGES | NEW, b"whole"), (CHANGES, b"more")]);
        let all: Vec<(u8, Vec<u8>)> = vec![(FILE | NEW, b"font".into()), (CHANGES | NEW, b"whole".into()), (CHANGES, b"more".into())];
        assert_eq!(takes(&mut ana, 3), all);
        assert_eq!(page.did(), ["pictures", "no pictures"], "nobody needs one now");
        assert_eq!(ana.picture(), Ok(None));
        // Who comes later has the same, and then both what is new.
        let mut bia = comes(&views, &key);
        assert_eq!(takes(&mut bia, 3), all);
        page.say(SITE, &[(CHANGES, b"news")]);
        for guest in [&mut ana, &mut bia] {
            assert_eq!(takes(guest, 1), [(CHANGES, b"news".to_vec())]);
        }
        // Whole again: what was not sent yet is of no use, and the files are still theirs.
        page.say(SITE, &[(CHANGES, b"late"), (CHANGES | NEW, b"again")]);
        assert_eq!(takes(&mut ana, 1), [(CHANGES | NEW, b"again".to_vec())]);
        let mut caio = comes(&views, &key);
        assert_eq!(takes(&mut caio, 2), [(FILE | NEW, b"font".to_vec()), (CHANGES | NEW, b"again".to_vec())]);

        // A drawing: pictures. And the page again after it.
        page.say(SITE, &[CANNOT]);
        becomes(&mut ana, false);
        assert!(ana.picture().unwrap().is_some());
        page.say(SITE, &[CAN, (CHANGES | NEW, b"back")]);
        assert_eq!(takes(&mut ana, 1), [(CHANGES | NEW, b"back".to_vec())]);

        // Another page has other files, and what was there stays until it comes.
        *lock(&page.on) = false;
        page.say(SITE, &[CAN, (FILE | NEW, b"photo"), (CHANGES | NEW, b"second")]);
        assert_eq!(takes(&mut ana, 2), [(FILE | NEW, b"photo".to_vec()), (CHANGES | NEW, b"second".to_vec())]);

        assert_eq!((ana.is_a_page(), ana.can_copy()), (true, Some(true)));

        // Each by themselves, or the pictures all the same: nobody has this one. The page is not asked for ever.
        page.did();
        for mut guest in [ana, bia, caio] {
            guest.copies(false);
            assert!(matches!(guest.copy(), Next::Picture) && guest.picture().unwrap().is_some());
            assert_eq!(guest.can_copy(), None);
        }
        assert_eq!(page.did()[0], "pictures");
        let mirror = || lock(&views.state).views.iter().find(|v| v.no == no).unwrap().mirror.strong_count();
        let until = Instant::now() + Duration::from_secs(5);
        while mirror() > 0 {
            assert!(Instant::now() < until);
            std::thread::sleep(SOON);
        }
    }

    #[test]
    fn a_guest_has_the_newest_of_each_drawing_after_the_page_it_is_in() {
        let (page, views, _, key) = shared();
        let mut ana = comes(&views, &key);
        let drawing = |id: u8, what: &str| [&[0, 0, 0, id, 0x3f, 0x80, 0, 0], what.as_bytes()].concat();
        let (one, two, late) = (drawing(1, "one"), drawing(2, "two"), drawing(1, "late"));
        page.say(SITE, &[CAN, (CHANGES | NEW, b"whole"), (DRAWING | NEW, &one), (DRAWING | NEW, &two), (DRAWING | NEW, &late), (CHANGES, b"more")]);
        let all = [(CHANGES | NEW, b"whole".to_vec()), (CHANGES, b"more".to_vec()), (DRAWING | NEW, two), (DRAWING | NEW, late.clone())];
        assert_eq!(takes(&mut ana, 4), all);
        let mut bia = comes(&views, &key);
        assert_eq!(takes(&mut bia, 4), all, "who comes later has them too");
        page.say(SITE, &[(DRAWING | NEW, &one)]);
        assert_eq!(takes(&mut ana, 1), [(DRAWING | NEW, one.clone())]);
        // Whole again: they are drawn again after it, and not before.
        page.say(SITE, &[(DRAWING | NEW, &late), (CHANGES | NEW, b"again")]);
        assert_eq!(takes(&mut ana, 1), [(CHANGES | NEW, b"again".to_vec())]);
        page.say(SITE, &[(DRAWING | NEW, &one)]);
        assert_eq!(takes(&mut ana, 1), [(DRAWING | NEW, one)]);

        let mut copy = Copy::default();
        assert!(!copy.hears("43AAAAAA=="), "a drawing says of which canvas it is, and has something in it");
        for id in 0..=u32::try_from(DRAWINGS_MOST.0).unwrap() {
            assert!(copy.hears(&format!("43{}", base64::engine::general_purpose::STANDARD.encode([&id.to_be_bytes()[..], b"what is drawn"].concat()))));
        }
        assert_eq!(copy.drawings.len(), DRAWINGS_MOST.0);
    }

    #[test]
    fn only_the_site_that_is_shared_is_copied_and_only_so_much() {
        let (page, views, _, key) = shared();
        let mut ana = comes(&views, &key);
        page.say("http://localhost:5432", &[CAN, (CHANGES | NEW, b"secrets")]);
        page.say(SITE, &[CAN, (CHANGES | NEW, b"mine")]);
        assert_eq!(takes(&mut ana, 1), [(CHANGES | NEW, b"mine".to_vec())]);
        page.did();
        for junk in ["zz", "0", "00not base64", "09AAAA", "é"] {
            assert!(!Copy::default().hears(junk), "{junk}");
        }
        // Too much since it was whole: it is asked for whole.
        let piece = vec![7; 600_000];
        for _ in 0..=CHANGES_MOST / piece.len() {
            page.say(SITE, &[(CHANGES, &piece)]);
        }
        let until = Instant::now() + Duration::from_secs(10);
        while !page.did().contains(&"anew".to_string()) {
            assert!(Instant::now() < until);
            std::thread::sleep(SOON);
        }
    }

    #[test]
    fn who_may_touch_the_page_chooses_from_its_lists() {
        let (page, views, no, key) = shared();
        let mut ana = comes(&views, &key);
        page.did();
        views.share(no, true, ViewMode::Turns, None).unwrap();
        ana.picks(7, 2);
        assert!(!page.did().iter().any(|d| d.contains("pick")), "it is not their turn");
        views.share(no, true, ViewMode::Together, None).unwrap();
        ana.picks(7, 2);
        assert_eq!(page.did(), ["globalThis.moeMirror?.pick(7, 2)"]);
        assert_eq!(views.list()[0].driver, moe_proto::ViewDriver::Person);
    }

    #[test]
    fn a_press_goes_to_the_thing_it_was_on() {
        let (page, views, _, key) = shared();
        let mut ana = comes(&views, &key);
        page.did();
        let mut does = |on, input| {
            let input = ana.aimed(on, input);
            ana.say(Viewer::Input(input), true);
        };
        let (x, y) = (100.0, 60.0);
        does(Some((7, 0.5, 0.5)), Input::Down { x, y });
        does(None, Input::Up { x, y });
        does(Some((9, 0.5, 0.5)), Input::Down { x, y });
        does(None, Input::Up { x, y });
        assert_eq!(page.did(), ["Down { x: 150.5, y: 40.0 }", "Up { x: 150.5, y: 40.0 }", "Down { x: 100.0, y: 60.0 }", "Up { x: 100.0, y: 60.0 }"]);
    }
}
