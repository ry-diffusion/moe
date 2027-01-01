//! The views (ADR 0197): the pages of the engine, owned by whoever owns the store, with or without a window. Each one is a view of its
//! own, with its hand (a person's touch takes it from the agent), its viewers and its end. The agents' `browser_*` tools, the commands
//! of a client and the `view` stream all come here.
//!
//! The engine is not trusted: what it says is bounded on the way in (`moe_engine::host`) and a picture is checked before it goes out.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use base64::Engine as _;
use moe_core::agent_page as words;
use moe_core::web::agent_address;
use moe_engine::wire::{Cast, Input, Nav, PICTURE_HEADER, PICTURE_MOST, Size, Viewer};
use moe_proto::{Command, ErrorCode, ProtoError, Reason, Reply, ViewAct, ViewDriver, ViewInfo, ViewKind, ViewShape, ViewsReply};
use serde_json::{Value, json};

use crate::policy::Scope;
use crate::streams::{Backend, Read};

mod direct;
mod draw;
mod mirror;
mod shares;
pub(crate) use draw::{Drawing, Holder};
pub(crate) use shares::{serve as serve_guest, serve_site};

/// More than these and the oldest that nobody holds or looks at goes.
const VIEWS: usize = 8;
/// Of the pages that programs serve. They cost nothing until somebody looks.
const SERVED: usize = 24;
/// A page's size until somebody who drives it says another.
pub const SIZE: Size = Size { width: 1280, height: 800, scale: 2.0 };
/// The page of a phone, whatever the room of who looks: a common one, held upright.
// shortcut: only the size is a phone's; the page is not told it is touched or on a phone, until the engine has a word for it.
const PHONE: Size = Size { width: 390, height: 844, scale: 2.0 };
/// Of a picture, each way, in pixels.
const CAST_SIDE: u32 = 1600;
const QUALITY: u8 = 60;
/// Nobody looks and nothing drives: first the page stands still, then it ends and only its address stays.
const FREEZE_AFTER: Duration = Duration::from_secs(60);
const SLEEP_AFTER: Duration = Duration::from_secs(30 * 60);
const TICK: Duration = Duration::from_millis(100);
const LOAD_WAIT: Duration = Duration::from_secs(15);
const WAIT_DEFAULT: f64 = 10.0;
const WAIT_MAX: f64 = 30.0;
const POLL: Duration = Duration::from_millis(10);

#[cfg(target_os = "macos")]
pub type Paint = Box<dyn Fn(moe_engine::host::Surface) + Send>;

/// Where the engine's own frames of a page go, for a window of the same process. `last` waits for who asks later.
#[derive(Default)]
pub struct Surfaces {
    #[cfg(target_os = "macos")]
    paint: Option<Paint>,
    #[cfg(target_os = "macos")]
    last: Option<moe_engine::host::Surface>,
}

pub type Slot = Arc<Mutex<Surfaces>>;

/// What draws views. `moe_engine::host::Engine` draws every page. An app that draws itself, or the screen of a device, is one of these with a
/// single view in it, given to [`Views::show`]: it has the ones with no body, and the others are only for pages.
pub trait Engine: Send + Sync {
    fn gone(&self) -> bool;
    fn size(&self, page: u64, size: Size);
    fn input(&self, page: u64, input: Input);
    /// `None`: nobody looks, so nothing has to be drawn.
    fn watch(&self, page: u64, cast: Option<Cast>);
    /// Whether a touch and the room of who looks do something: a test that runs is only looked at, as it is.
    fn takes(&self) -> bool {
        true
    }
    /// The newest picture, when it is not number `seen`: its number and the JPEG in base64.
    fn shot(&self, page: u64, seen: u64) -> Option<(u64, Arc<str>)>;

    fn open(&self, _url: &str, _size: Size, _slot: Slot) -> u64 {
        0
    }
    fn close(&self, _page: u64) {}
    fn freeze(&self, _page: u64, _frozen: bool) {}
    fn go(&self, _page: u64, _url: &str) {}
    fn nav(&self, _page: u64, _nav: Nav) {}
    fn run(&self, _page: u64, _body: &str) -> u64 {
        0
    }
    fn ran(&self, _page: u64, _seq: u64) -> Option<String> {
        None
    }
    fn loaded(&self, _page: u64) -> bool {
        true
    }
    fn refused(&self, _page: u64) -> Option<String> {
        None
    }
    fn console(&self, _page: u64) -> Vec<(String, String)> {
        Vec::new()
    }
    fn crashed(&self, _page: u64) -> bool {
        false
    }
    /// Address and title.
    fn at(&self, _page: u64) -> Option<(String, String)> {
        None
    }
    fn popups(&self, _page: u64) -> Vec<String> {
        Vec::new()
    }
}

/// Where the engine comes from.
pub trait Source: Send + Sync {
    /// Whether this computer has one and the person wants it.
    fn ready(&self) -> bool;
    fn start(&self) -> Result<Arc<dyn Engine>, String>;
}

/// Where a page of a design is each time it is opened: its address is good once. And the server's copy of the file that it goes into.
pub struct Opened {
    pub url: String,
    pub copy: String,
}

pub type Door = Box<dyn Fn() -> Result<Opened, String> + Send + Sync>;

/// A design of a project, in the editor's own page (ADR 0196).
struct Design {
    project: String,
    path: String,
    door: Door,
}

struct View {
    no: u16,
    /// `None`: asleep, or the engine ended. Looking or driving opens it again.
    page: Option<u64>,
    url: String,
    title: String,
    session: Option<String>,
    from: Option<u16>,
    /// The page a program serves at this port: it is there while the program is, and takes the place of none.
    served: Option<u16>,
    /// A person touched it and did not give it back.
    taken: bool,
    agent: bool,
    used: Instant,
    frozen: bool,
    size: Size,
    shape: ViewShape,
    /// The size the person gave it: then no room changes it.
    fixed: Option<(u16, u16)>,
    /// The viewer the page is drawn for.
    hand: Option<u64>,
    /// Who looks, and the pixels each has room for.
    looking: Vec<(u64, Option<(u32, u32)>)>,
    cast: Option<Cast>,
    slot: Slot,
    kind: ViewKind,
    /// What draws it, when it is not a page.
    own: Option<Arc<dyn Engine>>,
    design: Option<Arc<Design>>,
    /// The session of the agent that drew in it last.
    drawn: Option<String>,
    /// The server's copy of the design that its page went into last.
    copy: String,
    /// Why it did not open for the last who looked.
    trouble: Option<String>,
    share: Option<shares::Share>,
    mirror: Weak<mirror::Mirror>,
}

impl View {
    /// One that nobody has opened yet.
    fn new(no: u16, url: String, session: Option<String>) -> Self {
        Self {
            no,
            page: None,
            url,
            title: String::new(),
            session,
            from: None,
            served: None,
            taken: false,
            agent: false,
            used: Instant::now(),
            frozen: false,
            size: SIZE,
            shape: ViewShape::Computer,
            fixed: None,
            hand: None,
            looking: Vec::new(),
            cast: None,
            slot: Slot::default(),
            kind: ViewKind::Page,
            own: None,
            design: None,
            drawn: None,
            copy: String::new(),
            trouble: None,
            share: None,
            mirror: Weak::new(),
        }
    }

    /// What draws it: its own, or the browser engine there is.
    fn drawn_by(&self, engine: Option<&Arc<dyn Engine>>) -> Option<Arc<dyn Engine>> {
        self.own.as_ref().or(engine).cloned()
    }

    fn info(&self) -> ViewInfo {
        let driver = match (self.taken, self.agent) {
            (true, _) => ViewDriver::Person,
            (false, true) => ViewDriver::Agent,
            _ => ViewDriver::Nobody,
        };
        // What a program puts after the "?" may be its key: who looks has no use for it.
        let url = self.url.split('?').next().filter(|_| self.served.is_some());
        let design = self.design.as_ref();
        ViewInfo {
            view: self.no,
            // Whoever has the address of a design is let in.
            url: if design.is_some() { String::new() } else { url.unwrap_or(&self.url).to_string() },
            title: self.title.clone(),
            session_id: self.session.clone(),
            from: self.from,
            driver,
            kind: self.kind,
            shape: self.shape,
            size: self.fixed,
            project: design.map(|d| d.project.clone()),
            design: design.map(|d| d.path.clone()),
            drawn: self.drawn.clone(),
            served: self.served.is_some(),
            blocked: false,
            trouble: self.trouble.clone(),
            shared: self.share.as_ref().and_then(shares::Share::info),
        }
    }
}

#[derive(Default)]
struct State {
    engine: Option<Arc<dyn Engine>>,
    views: Vec<View>,
    next: u16,
    /// The pages agents draw in, which nobody is shown.
    drawn: Vec<draw::Drawn>,
    /// The copy of a design each agent was last in, by agent and file: its page may be gone, and the next one in another copy.
    last: HashMap<(String, std::path::PathBuf), String>,
    /// The designs the person was shown because an agent draws in them, by agent and file: one they closed stays closed.
    shown: HashSet<(String, std::path::PathBuf)>,
}

impl State {
    /// Lets the engine go when no page is left.
    fn rest(&mut self) {
        if self.drawn.is_empty() && self.views.iter().all(|v| v.page.is_none() || v.own.is_some()) {
            self.engine = None;
        }
    }
}

type Waker = Box<dyn Fn() -> bool + Send>;

pub struct Views {
    source: Box<dyn Source>,
    state: Mutex<State>,
    /// One start at a time, with `state` free meanwhile.
    starting: Mutex<()>,
    version: AtomicU64,
    wakers: Mutex<Vec<Waker>>,
    ids: AtomicU64,
    /// Where a link of this computer begins, while it is in an account.
    door: Mutex<Option<String>>,
    me: Weak<Views>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Views {
    pub fn new(source: Box<dyn Source>) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            source,
            state: Mutex::default(),
            starting: Mutex::default(),
            version: AtomicU64::new(0),
            wakers: Mutex::default(),
            ids: AtomicU64::new(1),
            door: Mutex::default(),
            me: me.clone(),
        })
    }

    /// Whether the agents' tools are served here: there is an engine to start, or pages of one already.
    pub fn ready(&self) -> bool {
        self.source.ready() || lock(&self.state).engine.is_some()
    }

    /// Moves when a view opens, closes, goes elsewhere or changes hands.
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    /// `wake` is called after each change for as long as it says `true`.
    pub fn on_change(&self, wake: Waker) {
        lock(&self.wakers).push(wake);
    }

    fn changed(&self) {
        self.version.fetch_add(1, Ordering::AcqRel);
        lock(&self.wakers).retain(|wake| wake());
    }

    /// Ends every page and the engine: its owner is stopping.
    pub fn shutdown(&self) {
        let mut state = lock(&self.state);
        state.views.clear();
        state.drawn.clear();
        state.engine = None;
    }

    pub fn list(&self) -> Vec<ViewInfo> {
        let blocked = !self.ready();
        let info = |v: &View| ViewInfo { blocked: blocked && v.page.is_none() && v.own.is_none(), ..v.info() };
        lock(&self.state).views.iter().map(info).collect()
    }

    /// The same, for a device of this `scope`: whoever has the link of a share may touch, so one that only looks is not given it.
    pub fn list_for(&self, scope: Scope) -> Vec<ViewInfo> {
        let mut all = self.list();
        if scope != Scope::Control {
            all.iter_mut().filter_map(|v| v.shared.as_mut()).for_each(|s| s.link.clear());
        }
        all
    }

    fn engine(&self) -> Result<Arc<dyn Engine>, String> {
        let _one = lock(&self.starting);
        if let Some(engine) = lock(&self.state).engine.clone().filter(|e| !e.gone()) {
            return Ok(engine);
        }
        // shortcut: the thread that asked waits for the start (about a second, 20 at most); start on a thread of its own if it shows.
        let engine = self.source.start()?;
        let mut state = lock(&self.state);
        state.engine = Some(engine.clone());
        // The pages of an engine that ended went with it.
        state.views.iter_mut().filter(|v| v.own.is_none()).for_each(|v| (v.page, v.cast) = (None, None));
        state.drawn.clear();
        drop(state);
        tick(self.me.clone(), Arc::downgrade(&engine));
        Ok(engine)
    }

    /// A new view of `url`, an address of this computer.
    pub fn open(&self, url: &str, session: Option<String>, from: Option<u16>) -> Result<u16, String> {
        self.open_as(url, session, from, ViewShape::Computer)
    }

    fn open_as(&self, url: &str, session: Option<String>, from: Option<u16>, shape: ViewShape) -> Result<u16, String> {
        let url = agent_address(url)?;
        self.engine()?;
        let mut state = lock(&self.state);
        make_room(&mut state)?;
        state.next = state.next.wrapping_add(1).max(1);
        let no = state.next;
        let size = size_of(shape, None);
        state.views.push(View { from, shape, size, ..View::new(no, url, session) });
        wake(&mut state, no);
        drop(state);
        self.changed();
        Ok(no)
    }

    /// A design of a project: the view there is of it, or a new one, which opens when somebody looks.
    pub fn design(&self, project: &str, path: &str, door: Door) -> Result<u16, String> {
        let mut state = lock(&self.state);
        let same = |v: &&View| v.design.as_ref().is_some_and(|d| d.project == project && d.path == path);
        if let Some(there) = state.views.iter().find(same) {
            return Ok(there.no);
        }
        make_room(&mut state)?;
        state.next = state.next.wrapping_add(1).max(1);
        let no = state.next;
        let title = std::path::Path::new(path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let design = Design { project: project.into(), path: path.into(), door };
        state.views.push(View { kind: ViewKind::App, title, design: Some(Arc::new(design)), ..View::new(no, String::new(), None) });
        drop(state);
        self.changed();
        Ok(no)
    }

    /// The file a design is now, from its page, which is opened when it sleeps, and the server's copy it is of. `None`: no view is of it.
    pub fn saved(&self, project: &str, path: &str) -> Option<Result<(Vec<u8>, String), String>> {
        let same = |v: &&View| v.design.as_ref().is_some_and(|d| d.project == project && d.path == path);
        let no = lock(&self.state).views.iter().find(same)?.no;
        let copy = || lock(&self.state).views.iter().find(|v| v.no == no).map(|v| v.copy.clone()).unwrap_or_default();
        Some(self.file_of(no).map(|bytes| (bytes, copy())))
    }

    fn file_of(&self, no: u16) -> Result<Vec<u8>, String> {
        // It is in the page's hands by `moe-save`, and comes in pieces: what a script says has an end.
        const ASK: &str = r#"
const said = document.documentElement.dataset;
delete said.moeSaved;
delete said.moeFailed;
document.dispatchEvent(new Event("moe-save"));
for (let n = 0; n < 160 && said.moeSaved === undefined && said.moeFailed === undefined; n++) await new Promise((r) => setTimeout(r, 50));
return JSON.stringify([said.moeSaved?.length ?? 0, said.moeFailed ?? ""]);"#;
        const PIECE: usize = 1 << 19;
        let until = Instant::now() + LOAD_WAIT;
        let (whole, why) = loop {
            // A page that is still loading has nobody to hear it.
            match serde_json::from_str::<(usize, String)>(&self.asked(no, ASK)?) {
                Ok((0, why)) if why.is_empty() && Instant::now() < until => {}
                Ok(said) => break said,
                Err(_) if Instant::now() < until => std::thread::sleep(POLL),
                Err(_) => break (0, String::new()),
            }
        };
        if whole == 0 {
            return Err(if why.is_empty() { "the editor did not answer".into() } else { why });
        }
        let mut all = String::with_capacity(whole);
        while all.len() < whole {
            let piece = self.asked(no, &format!("return document.documentElement.dataset.moeSaved.slice({}, {});", all.len(), all.len() + PIECE))?;
            if piece.is_empty() {
                return Err("the editor did not give the whole file".into());
            }
            all.push_str(&piece);
        }
        base64::engine::general_purpose::STANDARD.decode(all).map_err(|e| e.to_string())
    }

    /// A program under Moe serves this page: it is a view from now on, and is opened only when somebody looks (card MOE-1352).
    pub fn serve(&self, port: u16, url: &str, title: String, session: Option<String>) {
        let mut state = lock(&self.state);
        if state.views.iter().filter(|v| v.served.is_some()).count() >= SERVED || state.views.iter().any(|v| v.served == Some(port)) {
            return;
        }
        state.next = state.next.wrapping_add(1).max(1);
        let no = state.next;
        state.views.push(View { served: Some(port), title, ..View::new(no, url.into(), session) });
        drop(state);
        self.changed();
    }

    /// The engine was installed, removed or turned on or off: what cannot be opened can now, or the other way.
    pub(crate) fn follow_engine(&self, was: &mut Option<bool>) {
        let now = Some(self.ready());
        if std::mem::replace(was, now).is_some_and(|was| Some(was) != now) {
            self.changed();
        }
    }

    fn is_awake(&self, no: u16) -> bool {
        lock(&self.state).views.iter().any(|v| v.no == no && v.page.is_some() && !v.frozen)
    }

    /// The page's size is the one of who has the hand, or of any viewer while nobody drives it; the pictures are as large as the largest
    /// room of who looks.
    fn draw_for(&self, no: u16, me: Mine) {
        let mut state = lock(&self.state);
        let engine = state.engine.clone();
        let Some(v) = state.views.iter_mut().find(|v| v.no == no) else { return };
        let Some(engine) = v.drawn_by(engine.as_ref()) else { return };
        let pixels = |s: Size| {
            let side = |points: u32| ((points as f32 * s.scale) as u32).min(CAST_SIDE);
            (side(s.width), side(s.height))
        };
        if let Some(mine) = v.looking.iter_mut().find(|(id, _)| *id == me.id) {
            mine.1 = me.room.filter(|_| me.pictures).map(pixels);
        }
        let Some(page) = v.page else { return };
        let drives = !me.guest && (v.hand == Some(me.id) || (v.hand.is_none() && !v.agent && !v.taken));
        if let Some(room) = me.room.filter(|_| drives && engine.takes() && v.shape == ViewShape::Computer && v.fixed.is_none())
            && room != v.size
        {
            v.resized(room);
            engine.size(page, room);
        }
        recast(engine.as_ref(), page, v);
    }

    /// Whoever looks hears why there is nothing to see, or that there is now.
    fn failed(&self, no: u16, why: Option<String>) {
        let mut state = lock(&self.state);
        let Some(view) = state.views.iter_mut().find(|v| v.no == no && v.trouble != why) else { return };
        if let Some(why) = &why {
            tracing::warn!(view = no, why, "a view did not open");
        }
        view.trouble = why;
        drop(state);
        self.changed();
    }

    /// Its program is gone.
    pub fn unserve(&self, port: u16) {
        let no = lock(&self.state).views.iter().find(|v| v.served == Some(port)).map(|v| v.no);
        if let Some(no) = no {
            self.close(no);
        }
    }

    pub fn close(&self, no: u16) -> bool {
        let mut state = lock(&self.state);
        let Some(at) = state.views.iter().position(|v| v.no == no) else { return false };
        let gone = state.views.remove(at);
        if let (Some(engine), Some(page)) = (gone.drawn_by(state.engine.as_ref()), gone.page) {
            engine.close(page);
        }
        state.rest();
        drop(state);
        self.changed();
        true
    }

    /// Makes sure the view's page is there and awake, then hands it over.
    fn with<T>(&self, no: u16, f: impl FnOnce(&dyn Engine, u64, &mut View) -> T) -> Result<T, String> {
        let own = lock(&self.state).views.iter().find(|v| v.no == no).and_then(|v| v.own.clone());
        let asleep = |v: &&View| v.no == no && v.page.is_none();
        let design = lock(&self.state).views.iter().find(asleep).and_then(|v| v.design.clone());
        // It starts the editor's server: not with the views held, and before the engine, which is let go while it has no page.
        let opened = design.filter(|_| self.ready()).map(|d| (d.door)()).transpose()?;
        let engine = own.map_or_else(|| self.engine(), Ok)?;
        let mut state = lock(&self.state);
        // Another who looks may have opened it meanwhile: it is in the copy of that one.
        if let Some((view, opened)) = state.views.iter_mut().find(|v| v.no == no && v.page.is_none()).zip(opened) {
            (view.url, view.copy) = (opened.url, opened.copy);
        }
        wake(&mut state, no);
        let view = state.views.iter_mut().find(|v| v.no == no).ok_or("there is no such view")?;
        let page = view.page.ok_or("the page did not open")?;
        view.used = Instant::now();
        Ok(f(engine.as_ref(), page, view))
    }

    /// An app or a device shows its screen: it is a view until [`Views::close`], which is called when it ends. Nothing brings one yet: the
    /// socket of `moe view run` and the simulators come here (card MOE-1352, MOE-1596).
    pub fn show(&self, kind: ViewKind, screen: Arc<dyn Engine>, title: String, size: Size, session: Option<String>) -> u16 {
        let mut state = lock(&self.state);
        state.next = state.next.wrapping_add(1).max(1);
        let no = state.next;
        state.views.push(View { kind, title, size, page: Some(0), own: Some(screen), ..View::new(no, String::new(), session) });
        drop(state);
        self.changed();
        no
    }

    fn act(&self, no: u16, act: &ViewAct) -> Result<(), String> {
        let page = lock(&self.state).views.iter().any(|v| v.no == no && v.own.is_none() && v.design.is_none());
        if !page && !matches!(act, ViewAct::Give) {
            return Err("it is not a page".into());
        }
        match act {
            ViewAct::Give => {
                let mut state = lock(&self.state);
                let view = state.views.iter_mut().find(|v| v.no == no).ok_or("there is no such view")?;
                (view.taken, view.hand) = (false, None);
                view.used = Instant::now();
            }
            ViewAct::Go(url) => {
                let url = agent_address(url)?;
                self.with(no, |engine, page, view| {
                    view.leaves_for(&url);
                    (view.taken, view.url) = (true, url.clone());
                    engine.go(page, &url);
                })?;
            }
            // Who looks says its room again after it, which is what the page of a computer is drawn for.
            ViewAct::Shape(_) | ViewAct::Size(_) => self.with(no, |engine, page, view| {
                match act {
                    ViewAct::Shape(shape) => view.shape = *shape,
                    ViewAct::Size(size) => {
                        let side = |n: u16| n.clamp(320, 2560);
                        (view.shape, view.fixed) = (ViewShape::Computer, size.map(|(w, h)| (side(w), side(h))));
                    }
                    _ => {}
                }
                view.resized(size_of(view.shape, view.fixed));
                engine.size(page, view.size);
                recast(engine, page, view);
            })?,
            ViewAct::Back | ViewAct::Forward | ViewAct::Reload => {
                let nav = match act {
                    ViewAct::Back => Nav::Back,
                    ViewAct::Forward => Nav::Forward,
                    _ => Nav::Reload,
                };
                self.with(no, |engine, page, view| {
                    view.taken = true;
                    view.share.iter_mut().for_each(shares::Share::is_the_persons);
                    engine.nav(page, nav);
                })?;
            }
        }
        self.changed();
        Ok(())
    }

    /// The commands about views, answered here (the Host knows nothing of them) as `scope` may hear it: `None` for every other command.
    pub fn command(&self, cmd: &Command, scope: Scope) -> Option<Result<Reply, ProtoError>> {
        let done = match cmd {
            Command::ListViews => Ok(()),
            Command::OpenView { url, session_id, shape } if self.ready() => self.open_as(url, session_id.clone(), None, *shape).map(drop),
            Command::OpenView { .. } => Err("this Moe has no browser engine installed".into()),
            Command::CloseView { view } => {
                self.close(*view).then_some(()).ok_or_else(|| "there is no such view".into())
            }
            Command::ActOnView { view, act } => self.act(*view, act),
            Command::ShareView { on: true, .. } if lock(&self.door).is_none() => {
                return Some(Err(ProtoError::because(ErrorCode::NotAvailable, Reason::NoAccount, "this computer is in no account")));
            }
            Command::ShareView { view, on, mode, direct } => self.share(*view, *on, *mode, *direct),
            Command::PassTurn { view, to } => self.pass_turn(*view, *to),
            _ => return None,
        };
        Some(
            done.map(|()| Reply::Views(ViewsReply { views: self.list_for(scope) }))
                .map_err(|why| ProtoError::new(ErrorCode::NotAvailable, why)),
        )
    }

    /// Someone starts to look at a view. Dropping what comes back stops it.
    pub fn look(&self, no: u16) -> Option<Looking> {
        let views = self.me.upgrade()?;
        let id = self.ids.fetch_add(1, Ordering::Relaxed);
        let mut state = lock(&self.state);
        let view = state.views.iter_mut().find(|v| v.no == no)?;
        view.looking.push((id, None));
        view.used = Instant::now();
        Some(Looking { views, no, id, room: None, pictures: false, seen: 0, guest: None, others: None, copied: None })
    }

    /// Whether the engine's own frames are what it is drawn with: not one that draws itself, which gives pictures.
    pub fn is_of_engine(&self, no: u16) -> bool {
        lock(&self.state).views.iter().any(|v| v.no == no && v.own.is_none())
    }

    /// The engine's own frames of a view go to `paint`, for a window in this process.
    #[cfg(target_os = "macos")]
    pub fn paint(&self, no: u16, paint: Paint) {
        let slot = lock(&self.state).views.iter().find(|v| v.no == no).map(|v| v.slot.clone());
        let Some(slot) = slot else { return };
        let mut slot = lock(&slot);
        if let Some(last) = slot.last.take() {
            paint(last);
        }
        slot.paint = Some(paint);
    }

    /// Pages that were asked for, addresses and titles that moved, and what nobody uses any more.
    fn follow(&self) {
        let mut state = lock(&self.state);
        let Some(engine) = state.engine.clone() else { return };
        let mut changed = false;
        let mut popups = Vec::new();
        for v in &mut state.views {
            let Some(page) = v.page.filter(|_| v.own.is_none()) else { continue };
            // A design has the name of its file, and its address is nobody's to see.
            if let Some((url, title)) = engine.at(page).filter(|_| v.design.is_none()) {
                if !url.is_empty() && url != v.url {
                    (v.url, changed) = (url, true);
                }
                if title != v.title {
                    (v.title, changed) = (title, true);
                }
            }
            let asked = engine.popups(page);
            if v.share.as_ref().is_some_and(shares::Share::is_a_guests) {
                // A guest sees one view: what they open is in it, or nowhere.
                if let Some(url) = asked.iter().find(|url| v.share.as_ref().is_some_and(|s| s.has(url))) {
                    engine.go(page, url);
                }
            } else {
                popups.extend(asked.into_iter().map(|url| (url, v.session.clone(), v.no)));
            }
            changed |= shares::follow(v, engine.as_ref(), page);
            let idle = if v.looking.is_empty() { v.used.elapsed() } else { Default::default() };
            if idle >= SLEEP_AFTER && !v.taken {
                engine.close(page);
                (v.page, v.cast, v.agent) = (None, None, false);
                changed = true;
            } else if idle >= FREEZE_AFTER && !v.frozen {
                engine.freeze(page, true);
                v.frozen = true;
            }
        }
        draw::follow(&mut state.drawn, engine.as_ref());
        if engine.gone() {
            state.views.iter_mut().filter(|v| v.own.is_none()).for_each(|v| (v.page, v.cast) = (None, None));
            state.drawn.clear();
            changed = true;
        }
        state.rest();
        drop(state);
        for (url, session, from) in popups {
            if let Err(why) = self.open(&url, session, Some(from)) {
                tracing::info!(%why, "a page asked for another that did not open");
            }
        }
        if changed {
            self.changed();
        }
    }
}

/// One more fits: the first that nobody has or looks at goes when there are too many.
fn make_room(state: &mut State) -> Result<(), String> {
    if state.views.iter().filter(|v| v.served.is_none()).count() < VIEWS {
        return Ok(());
    }
    let free = |v: &View| v.served.is_none() && !v.taken && v.looking.is_empty();
    let at = state.views.iter().position(free).ok_or("too many views are open")?;
    let gone = state.views.remove(at);
    if let (Some(engine), Some(page)) = (&state.engine, gone.page) {
        engine.close(page);
    }
    Ok(())
}

/// Opens the page of a view that has none and lets a frozen one run.
fn wake(state: &mut State, no: u16) {
    let Some(engine) = state.engine.clone() else { return };
    let Some(v) = state.views.iter_mut().find(|v| v.no == no && v.own.is_none()) else { return };
    match v.page {
        None => {
            v.page = Some(engine.open(&v.url, v.size, v.slot.clone()));
            v.frozen = false;
            if let Some(page) = v.page
                && v.cast.is_some()
            {
                engine.watch(page, v.cast);
            }
        }
        Some(page) if v.frozen => {
            engine.freeze(page, false);
            v.frozen = false;
        }
        Some(_) => {}
    }
}

/// What script `seq` of the page said; nothing when it does not end.
fn heard(engine: &dyn Engine, page: u64, seq: u64, until: Instant) -> String {
    loop {
        if let Some(said) = engine.ran(page, seq) {
            return said;
        }
        if engine.gone() || engine.crashed(page) || Instant::now() >= until {
            return String::new();
        }
        std::thread::sleep(POLL);
    }
}

/// Follows the engine until it is let go.
fn tick(views: Weak<Views>, engine: Weak<dyn Engine>) {
    let work = move || {
        while engine.strong_count() > 0 {
            std::thread::sleep(TICK);
            let Some(views) = views.upgrade() else { return };
            views.follow();
        }
    };
    if let Err(e) = std::thread::Builder::new().name("moe-views".into()).spawn(work) {
        tracing::error!(error = %e, "no thread to follow the views");
    }
}

/// One viewer of one view: what it says, and the pictures it has not seen.
pub struct Looking {
    views: Arc<Views>,
    no: u16,
    id: u64,
    room: Option<Size>,
    /// Whether it wants pictures: not one that draws the engine's surface.
    pictures: bool,
    seen: u64,
    /// Their number, for one who came by the link.
    guest: Option<u8>,
    /// It draws where the others point, or needs the size of the page, and the last of it that it was told.
    others: Option<Option<(u64, Size)>>,
    /// The page itself, for a guest whose browser draws it.
    copied: Option<mirror::Copied>,
}

/// What a viewer said of itself.
#[derive(Clone, Copy)]
struct Mine {
    id: u64,
    guest: bool,
    room: Option<Size>,
    pictures: bool,
}

/// What a page is drawn for before anybody's room is known, or whatever it is.
fn size_of(shape: ViewShape, fixed: Option<(u16, u16)>) -> Size {
    match (shape, fixed) {
        (ViewShape::Phone, _) => PHONE,
        (_, None) => SIZE,
        // A large one is seen smaller than it is: more points for each would only cost.
        (_, Some((width, height))) => Size { width: width.into(), height: height.into(), scale: if width > 1440 { 1.0 } else { 2.0 } },
    }
}

/// The largest room a page is given, in points: a wide screen whole. And the pixels of its longer side, past which each point gets fewer.
const ROOM_MOST: u32 = 5120;
const PIXELS_MOST: f32 = 7680.0;

fn bounded(room: Size) -> Size {
    let (width, height) = (room.width.clamp(200, ROOM_MOST), room.height.clamp(200, ROOM_MOST));
    let scale = if room.scale.is_finite() { room.scale.clamp(1.0, 3.0) } else { 1.0 };
    Size { width, height, scale: scale.min(PIXELS_MOST / width.max(height) as f32) }
}

impl Looking {
    fn mine(&self) -> Mine {
        Mine { id: self.id, guest: self.guest.is_some(), room: self.room, pictures: self.pictures }
    }

    /// `may`: whether the device may touch, as its scope is now.
    pub fn say(&mut self, said: Viewer, may: bool) {
        match said {
            Viewer::Room(room) => (self.room, self.pictures) = (Some(bounded(room)), true),
            Viewer::Surface(room) => (self.room, self.pictures) = (Some(bounded(room)), false),
            Viewer::Input(input) if may => return self.touch(input),
            Viewer::Input(_) => return,
            Viewer::Others => return self.others = Some(None),
        }
        let (no, mine, views) = (self.no, self.mine(), self.views.clone());
        let work = move || {
            let why = views.with(no, |_, _, _| ()).err();
            views.failed(no, why);
            views.draw_for(no, mine);
        };
        // Starting an engine or an editor takes a second, and who looks may be the thread that draws the window.
        if self.views.is_awake(self.no) {
            work();
        } else if let Err(e) = std::thread::Builder::new().name("moe-view-opens".into()).spawn(work) {
            tracing::error!(error = %e, "no thread to open a view");
        }
    }

    /// A touch takes the page, and from then on it is drawn for who touched.
    fn touch(&mut self, input: Input) {
        self.does(&input, |engine, page| engine.input(page, input.clone()));
    }

    /// Does something to the page, if who looks may do `input` to it now.
    fn does(&mut self, input: &Input, act: impl FnOnce(&dyn Engine, u64)) {
        // Moving a pointer over a page takes nothing.
        let takes = !matches!(input, Input::Move { .. });
        let done = self.views.with(self.no, |engine, page, view| {
            let size = view.size;
            if view.share.as_mut().is_some_and(|s| !s.lets(self.id, self.guest, input, size)) || !engine.takes() {
                return (false, false);
            }
            act(engine, page);
            let news = takes && !view.taken;
            if takes {
                view.taken = true;
            }
            // The page stays as it is drawn for the person when it is a guest who touches it.
            let hand = takes && self.guest.is_none() && view.hand.replace(self.id) != Some(self.id);
            (news, hand)
        });
        let Ok((news, hand)) = done else { return };
        // After the touch, which was said in the points of the page as it was.
        if hand {
            self.views.draw_for(self.no, self.mine());
        }
        if news {
            self.views.changed();
        }
    }

    /// The newest picture this viewer has not had, with its header. `Err`: the view is gone.
    #[allow(clippy::result_unit_err)] // there is one reason
    pub fn picture(&mut self) -> Result<Option<Vec<u8>>, ()> {
        let state = lock(&self.views.state);
        let v = state.views.iter().find(|v| v.no == self.no).ok_or(())?;
        if self.guest.is_some() && !v.share.as_ref().is_some_and(|s| s.has_in(self.id)) {
            return Err(());
        }
        let (Some(engine), Some(page), true) = (v.drawn_by(state.engine.as_ref()), v.page, self.pictures) else {
            return Ok(None);
        };
        let size = v.size;
        let taken = engine.shot(page, self.seen);
        // Asked after the picture, which the engine makes after it says where the page is: one of another site never goes out.
        let away = self.guest.is_some() && !shares::is_home(v, engine.as_ref(), page);
        drop(state);
        let Some((n, jpeg)) = taken.filter(|_| !away) else { return Ok(None) };
        self.seen = n;
        let Ok(jpeg) = base64::engine::general_purpose::STANDARD.decode(jpeg.as_bytes()) else {
            return Ok(None);
        };
        if jpeg.len() > PICTURE_MOST || !jpeg.starts_with(&[0xff, 0xd8]) {
            return Ok(None);
        }
        let mut all = Vec::with_capacity(PICTURE_HEADER + jpeg.len());
        all.extend(u32::try_from(jpeg.len()).unwrap_or_default().to_le_bytes());
        all.extend((size.width as u16).to_le_bytes());
        all.extend((size.height as u16).to_le_bytes());
        all.extend(jpeg);
        Ok(Some(all))
    }
}

fn recast(engine: &dyn Engine, page: u64, v: &mut View) {
    let wanted = v.looking.iter().filter_map(|(_, room)| *room);
    let cast = wanted
        .reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))
        .map(|(width, height)| Cast { quality: QUALITY, width, height });
    if cast != v.cast {
        v.cast = cast;
        engine.watch(page, cast);
    }
}

impl Drop for Looking {
    fn drop(&mut self) {
        let mut state = lock(&self.views.state);
        let engine = state.engine.clone();
        let Some(v) = state.views.iter_mut().find(|v| v.no == self.no) else { return };
        v.looking.retain(|(id, _)| *id != self.id);
        v.used = Instant::now();
        let left = v.share.as_mut().is_some_and(|s| s.leaves(self.id, self.guest));
        if v.hand == Some(self.id) {
            v.hand = None;
        }
        if let (Some(engine), Some(page)) = (v.drawn_by(engine.as_ref()), v.page) {
            recast(engine.as_ref(), page, v);
        }
        drop(state);
        if left {
            self.views.changed();
        }
    }
}

/// The `view` stream (ADR 0197): pictures go out, the newest only, and what the viewer says comes in, a JSON value on a line.
pub(crate) struct Viewing {
    looking: Looking,
    input: Vec<u8>,
    may: bool,
    out: Vec<u8>,
    at: usize,
    consumed: usize,
    broken: bool,
}

/// More than a viewer has to say without ending a line.
const LINE_MOST: usize = 64 * 1024;

impl Viewing {
    pub(crate) fn new(looking: Looking) -> Self {
        Self { looking, input: Vec::new(), may: false, out: Vec::new(), at: 0, consumed: 0, broken: false }
    }
}

impl Backend for Viewing {
    fn may_control(&mut self, may: bool) {
        self.may = may;
    }

    fn write(&mut self, data: &[u8]) {
        self.consumed += data.len();
        self.input.extend_from_slice(data);
        while let Some(end) = self.input.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.input.drain(..=end).collect();
            match serde_json::from_slice::<Viewer>(&line) {
                Ok(said) => self.looking.say(said, self.may),
                Err(e) => tracing::debug!(error = %e, "a viewer said what is not understood"),
            }
        }
        self.broken |= self.input.len() > LINE_MOST;
    }

    fn read(&mut self, max: usize) -> Read {
        if self.broken {
            return Read::Done(Some("input_overflow".into()));
        }
        // A picture goes whole, then the newest there is: what came meanwhile is never sent.
        if self.at == self.out.len() {
            if let Some(who) = self.looking.who() {
                (self.out, self.at) = (who, 0);
                return self.read(max);
            }
            match self.looking.picture() {
                Ok(Some(next)) => (self.out, self.at) = (next, 0),
                Ok(None) => return Read::Idle,
                Err(()) => return Read::Done(Some("closed".into())),
            }
        }
        let end = self.out.len().min(self.at + max);
        let chunk = self.out[self.at..end].to_vec();
        self.at = end;
        Read::Data(chunk)
    }

    fn consumed(&mut self) -> usize {
        std::mem::take(&mut self.consumed)
    }
}

/// The agents' tools, on the thread of the call.
impl Views {
    fn of_session(&self, session: &str) -> Option<(u16, bool)> {
        let state = lock(&self.state);
        let mine = state.views.iter().filter(|v| v.session.as_deref() == Some(session) && v.own.is_none());
        // The one it drives; else the newest of its session.
        let all: Vec<&View> = mine.collect();
        let v = all.iter().rev().find(|v| v.agent).or(all.last())?;
        Some((v.no, v.taken))
    }

    fn script(&self, no: u16, body: &str) -> Result<String, String> {
        self.with(no, |_, _, view| view.agent = true)?;
        self.asked(no, body)
    }

    /// What a script says in the page; nothing when it does not end.
    fn asked(&self, no: u16, body: &str) -> Result<String, String> {
        let (page, seq) = self.with(no, |engine, page, _| (page, engine.run(page, body)))?;
        let engine = self.engine()?;
        Ok(heard(engine.as_ref(), page, seq, Instant::now() + LOAD_WAIT))
    }

    pub fn tool(&self, session: &str, tool: &str, args: &Value) -> Result<String, String> {
        if args.to_string().len() > words::MOST_ASKED {
            return Err(format!("too much text in one call (at most {} bytes): nothing was done. Use a shorter text", words::MOST_ASKED));
        }
        let at = self.of_session(session);
        if at.is_some_and(|(_, taken)| taken) && words::ACTS.contains(&tool) {
            return Err(words::TAKEN.into());
        }
        if tool == "browser_open" {
            return self.tool_open(session, at.map(|(no, _)| no), args);
        }
        let (no, _) = at.ok_or(words::NO_PAGE)?;
        match tool {
            "browser_snapshot" => {
                let max = args["max_chars"].as_u64().unwrap_or(20_000).clamp(1000, 100_000);
                words::tree(&self.script(no, &words::script(&json!({ "op": "snapshot", "max": max })))?)
            }
            "browser_console" => {
                let all = self.with(no, |engine, page, _| engine.console(page))?;
                Ok(words::console(all, args["level"].as_str()))
            }
            "browser_click" | "browser_type" | "browser_press" | "browser_select" => {
                let asked = words::request(tool, args)?;
                let said = self.script(no, &words::script(&asked))?;
                words::acted(&said).map(|(told, _)| told)
            }
            "browser_wait" => {
                let mut asked = words::condition(args)?;
                asked["op"] = json!("wait");
                let body = words::script(&asked);
                let secs = args["timeout_ms"].as_f64().map_or(WAIT_DEFAULT, |ms| ms / 1000.0);
                let until = Instant::now() + Duration::from_secs_f64(secs.clamp(0.0, WAIT_MAX));
                let mut url = Value::Null;
                loop {
                    // Nothing comes back while the page goes elsewhere: that is not met yet.
                    let mut met = false;
                    if let Ok(v) = words::parsed(&self.script(no, &body)?) {
                        met = v["met"] == true;
                        url = v["url"].clone();
                    }
                    if met || Instant::now() >= until {
                        return Ok(format!("{}\nmet: {met}\nurl: {url}", words::UNTRUSTED));
                    }
                    std::thread::sleep(TICK);
                }
            }
            _ => Err(format!("unknown tool {tool}")),
        }
    }

    fn tool_open(&self, session: &str, at: Option<u16>, args: &Value) -> Result<String, String> {
        let url = agent_address(args["url"].as_str().unwrap_or_default())?;
        let no = match at {
            Some(no) => {
                self.with(no, |engine, page, view| {
                    view.leaves_for(&url);
                    (view.agent, view.url) = (true, url.clone());
                    engine.go(page, &url);
                })?;
                no
            }
            None => {
                let no = self.open(&url, Some(session.to_string()), None)?;
                self.with(no, |_, _, view| view.agent = true)?;
                no
            }
        };
        self.changed();
        let until = Instant::now() + LOAD_WAIT;
        let (loaded, refused) = loop {
            let (loaded, refused) = self.with(no, |engine, page, _| (engine.loaded(page), engine.refused(page)))?;
            if loaded || Instant::now() >= until {
                break (loaded, refused);
            }
            std::thread::sleep(POLL);
        };
        let refused = refused.map_or_else(String::new, |to| format!("\nrefused (not an address of this computer): {to:?}"));
        if !loaded {
            return Ok(format!(
                "{}\nloaded: false (nothing after {} s; is the server running?){refused}",
                words::UNTRUSTED,
                LOAD_WAIT.as_secs()
            ));
        }
        let v = words::parsed(&self.script(no, words::ABOUT_JS)?)?;
        Ok(format!(
            "{}\nloaded: true\nurl: {}\ntitle: {}\nviewport: {}x{}{refused}",
            words::UNTRUSTED,
            v["url"],
            v["title"],
            v["width"],
            v["height"]
        ))
    }
}

/// The engine of this computer: the one installed under the data folder, or the program `MOE_ENGINE_PROGRAM` names while it is developed.
pub struct Installed {
    data: std::path::PathBuf,
    /// A daemon with no window has no setting to turn it on: its being installed is the choice.
    headless: bool,
}

impl Installed {
    pub fn new(data: &std::path::Path, headless: bool) -> Self {
        Self { data: data.to_path_buf(), headless }
    }
}

/// The programs this Moe carries: `Resources/engine` of its bundle, or where `MOE_ENGINE_PROGRAMS` says.
pub fn carried_programs() -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("MOE_ENGINE_PROGRAMS").map(std::path::PathBuf::from).or_else(|| {
        let exe = std::env::current_exe().ok()?;
        Some(exe.parent()?.parent()?.join("Resources/engine"))
    })?;
    moe_engine::install::PROGRAMS.iter().all(|p| dir.join(p).is_file()).then_some(dir)
}

/// The installed engine's program, with the programs this Moe carries put in it, for who starts one.
pub fn engine_program(data: &std::path::Path, headless: bool) -> Result<std::path::PathBuf, String> {
    use moe_engine::install;
    // The agents' engine and the person's may be started at once, and putting the programs signs them.
    static ONE: Mutex<()> = Mutex::new(());
    if let Some(program) = std::env::var_os("MOE_ENGINE_PROGRAM") {
        return Ok(program.into());
    }
    let pin = install::pin().ok_or("there is no engine for this system yet")?;
    let root = install::root(data);
    let program = install::installed(&root, &pin).ok_or("the engine is not installed")?;
    let _one = lock(&ONE);
    // A newer Moe brings newer programs.
    if let Some(programs) = carried_programs() {
        install::refresh(&root, &pin, &programs).map_err(|e| e.to_string())?;
    } else if !headless {
        return Err("this Moe does not carry the engine programs".into());
    }
    Ok(program)
}

impl Source for Installed {
    fn ready(&self) -> bool {
        if !cfg!(any(target_os = "macos", target_os = "linux")) {
            return false;
        }
        if std::env::var_os("MOE_ENGINE_PROGRAM").is_some() {
            return true;
        }
        let chosen = self.headless || (moe_engine::install::enabled(&self.data) && carried_programs().is_some());
        chosen
            && moe_engine::install::pin().is_some_and(|pin| {
                moe_engine::install::installed(&moe_engine::install::root(&self.data), &pin).is_some()
            })
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn start(&self) -> Result<Arc<dyn Engine>, String> {
        let program = engine_program(&self.data, self.headless)?;
        Ok(Arc::new(moe_engine::host::Engine::start(&program).map_err(|e| e.to_string())?))
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    fn start(&self) -> Result<Arc<dyn Engine>, String> {
        Err("there is no engine for this system yet".into())
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl Engine for moe_engine::host::Engine {
    fn open(&self, url: &str, size: Size, slot: Slot) -> u64 {
        #[cfg(target_os = "linux")]
        let frame = {
            let _ = slot;
            Box::new(|_: moe_engine::host::Surface| {})
        };
        #[cfg(target_os = "macos")]
        let frame = Box::new(move |surface| {
            let mut slot = lock(&slot);
            match &slot.paint {
                Some(paint) => paint(surface),
                None => slot.last = Some(surface),
            }
        });
        self.open(url, size, moe_engine::host::Sinks { frame, news: Box::new(|| {}) })
    }
    fn close(&self, page: u64) {
        self.close(page);
    }
    fn go(&self, page: u64, url: &str) {
        self.go(page, url);
    }
    fn nav(&self, page: u64, nav: Nav) {
        self.nav(page, nav);
    }
    fn run(&self, page: u64, body: &str) -> u64 {
        self.run(page, body)
    }
    fn ran(&self, page: u64, seq: u64) -> Option<String> {
        self.ran(page, seq)
    }
    fn loaded(&self, page: u64) -> bool {
        self.loaded(page)
    }
    fn refused(&self, page: u64) -> Option<String> {
        self.refused(page)
    }
    fn console(&self, page: u64) -> Vec<(String, String)> {
        self.console(page)
    }
    fn crashed(&self, page: u64) -> bool {
        self.crashed(page)
    }
    fn gone(&self) -> bool {
        self.gone()
    }
    fn size(&self, page: u64, size: Size) {
        self.size(page, size);
    }
    fn input(&self, page: u64, input: Input) {
        self.input(page, input);
    }
    fn watch(&self, page: u64, cast: Option<Cast>) {
        self.watch(page, cast);
    }
    fn freeze(&self, page: u64, frozen: bool) {
        self.freeze(page, frozen);
    }
    fn shot(&self, page: u64, seen: u64) -> Option<(u64, Arc<str>)> {
        self.shot(page, seen)
    }
    fn at(&self, page: u64) -> Option<(String, String)> {
        self.at(page)
    }
    fn popups(&self, page: u64) -> Vec<String> {
        self.popups(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoEngine;

    impl Source for NoEngine {
        fn ready(&self) -> bool {
            false
        }
        fn start(&self) -> Result<Arc<dyn Engine>, String> {
            Err("no engine".into())
        }
    }

    /// An app that draws itself, as far as the views see it.
    #[derive(Default)]
    struct App(Mutex<Vec<String>>);

    impl App {
        fn heard(&self, what: String) {
            lock(&self.0).push(what);
        }
    }

    impl Engine for App {
        fn gone(&self) -> bool {
            false
        }
        fn size(&self, _: u64, size: Size) {
            self.heard(format!("{}x{}", size.width, size.height));
        }
        fn input(&self, _: u64, input: Input) {
            self.heard(format!("{input:?}"));
        }
        fn watch(&self, _: u64, cast: Option<Cast>) {
            self.heard(if cast.is_some() { "looks" } else { "nobody" }.into());
        }
        fn shot(&self, _: u64, seen: u64) -> Option<(u64, Arc<str>)> {
            (seen < 1).then(|| (1, base64::engine::general_purpose::STANDARD.encode([0xff, 0xd8, 9]).into()))
        }
    }

    /// A page was no wider than 2048 points, and half of an ultrawide screen stayed empty.
    #[test]
    fn a_wide_screen_is_filled_and_a_huge_one_gets_fewer_pixels() {
        let room = |width, height, scale| bounded(Size { width, height, scale });
        let is = |s: Size| (s.width, s.height, s.scale);
        assert_eq!(is(room(3100, 1290, 1.0)), (3100, 1290, 1.0));
        assert_eq!(is(room(1728, 1000, 2.0)), (1728, 1000, 2.0));
        assert_eq!(is(room(5120, 1440, 2.0)), (5120, 1440, 1.5));
        assert_eq!(is(room(90_000, 1, f32::NAN)), (5120, 200, 1.0));
    }

    /// Card MOE-1352: what an app or a simulator needs is only this.
    #[test]
    fn an_app_shows_its_screen_with_no_browser_engine() {
        let views = Views::new(Box::new(NoEngine));
        let app = Arc::new(App::default());
        let size = Size { width: 390, height: 844, scale: 2.0 };
        let no = views.show(ViewKind::App, app.clone(), "Meu app".into(), size, Some("s1".into()));
        let info = views.list().remove(0);
        assert_eq!((info.kind, info.title.as_str(), info.blocked, info.session_id.as_deref()), (ViewKind::App, "Meu app", false, Some("s1")));
        let mut look = views.look(no).unwrap();
        look.say(Viewer::Room(Size { width: 400, height: 700, scale: 2.0 }), true);
        let picture = look.picture().unwrap().expect("its picture");
        assert_eq!(picture, [3, 0, 0, 0, 144, 1, 188, 2, 0xff, 0xd8, 9], "how long it is, the size, and the picture");
        look.say(Viewer::Input(Input::Text("oi".into())), true);
        assert_eq!(views.list()[0].driver, ViewDriver::Person);
        assert_eq!(*lock(&app.0), ["400x700", "looks", "Text(\"oi\")"]);
        // It is no page: it goes nowhere, and an agent's browser is not it.
        assert!(views.act(no, &ViewAct::Back).is_err() && views.act(no, &ViewAct::Give).is_ok());
        assert_eq!(views.tool("s1", "browser_snapshot", &json!({})).unwrap_err(), words::NO_PAGE);
        drop(look);
        assert_eq!(lock(&app.0).last().map(String::as_str), Some("nobody"));
        assert!(views.close(no) && views.list().is_empty());
    }

    /// Card MOE-1353: the person downloads the engine after the page was made, and every window hears of it.
    #[test]
    fn a_page_that_waited_for_the_engine_is_told_again_when_it_is_there() {
        struct Later(Arc<std::sync::atomic::AtomicBool>);
        impl Source for Later {
            fn ready(&self) -> bool {
                self.0.load(Ordering::Relaxed)
            }
            fn start(&self) -> Result<Arc<dyn Engine>, String> {
                Err("no engine".into())
            }
        }
        let there = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let views = Views::new(Box::new(Later(there.clone())));
        views.serve(5173, "http://localhost:5173/", "vitest".into(), None);
        let (mut was, says) = (None, |views: &Views| (views.list()[0].served, views.list()[0].blocked));
        assert_eq!(says(&views), (true, true));
        let before = views.version();
        (0..2).for_each(|_| views.follow_engine(&mut was));
        assert_eq!(views.version(), before, "nothing changed");
        there.store(true, Ordering::Relaxed);
        views.follow_engine(&mut was);
        assert!(views.version() > before && says(&views) == (true, false));
    }

    /// A page in the real engine, by hand: MOE_ENGINE_PROGRAM, MOE_VIEW_URL, MOE_VIEW_OUT.
    #[test]
    #[ignore = "needs the engine installed"]
    fn a_page_of_the_real_engine_is_drawn() {
        let var = |name: &str| std::env::var(name).expect(name);
        let out = std::path::PathBuf::from(var("MOE_VIEW_OUT"));
        let views = Views::new(Box::new(Installed::new(&out.join("data"), true)));
        let no = views.open(&var("MOE_VIEW_URL"), None, None).unwrap();
        let mut look = views.look(no).unwrap();
        // As a large window of a dense screen.
        look.say(Viewer::Room(Size { width: 1280, height: 800, scale: 2.0 }), true);
        let began = Instant::now();
        let mut last = Vec::new();
        while began.elapsed() < Duration::from_secs(12) {
            if let Ok(Some(picture)) = look.picture() {
                last = picture;
                println!("{} ms: {} bytes", began.elapsed().as_millis(), last.len());
                assert!(last.ends_with(&[0xff, 0xd9]), "the picture is cut");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let console = views.with(no, |engine, page, _| engine.console(page)).unwrap();
        println!("{console:?}");
        std::fs::write(out.join("page.jpg"), &last[moe_engine::wire::PICTURE_HEADER..]).unwrap();
        views.shutdown();
    }

    /// What `moe browser` says on another machine is what the Host looks for in the log.
    #[test]
    fn the_host_and_moe_browser_have_the_same_words() {
        assert_eq!(moe_engine::playwright::KEPT, moe_host::saved_views::KEPT);
    }
}
