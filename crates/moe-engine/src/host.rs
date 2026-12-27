//! Starts the engine and speaks with it. Everything that comes back is checked: the engine runs what pages give it.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::CString;
use std::fs::{DirBuilder, File};
use std::io::{self, BufReader, Read as _};
use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError, channel, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::wire::{self, Cast, FromEngine, Hand, Input, Nav, News, Shape, Size, ToEngine, VERSION};

#[cfg_attr(target_os = "macos", path = "host/mach.rs")]
#[cfg_attr(target_os = "linux", path = "host/linux.rs")]
mod frames;

pub use frames::Surface;

const START: Duration = Duration::from_secs(20);
const END: Duration = Duration::from_secs(2);
/// How many console entries of a page are kept, and how long each may be.
const KEPT: usize = 200;
const LONGEST: usize = 2000;
/// Of what a script said, in bytes.
const ANSWER: usize = 1 << 20;
/// Messages that may wait for an engine to read them; with more, it is stuck.
const WAITING: usize = 1024;
/// Of a picture, in base64. A larger one is dropped: the engine is not trusted.
const SHOT_MOST: usize = 2 << 20;
/// Pages a page asked for and Moe did not take yet.
const POPUPS: usize = 4;

/// Downloads and file questions a page made and Moe did not take yet.
const NEWS: usize = 16;

/// What an engine for a person (ADR 0203) is started with. An agents' engine has none of it.
pub struct Person {
    /// Kept between runs, and of this user alone.
    pub profile: PathBuf,
    pub downloads: PathBuf,
    /// A clipboard of the engine's own in place of the person's, for tests.
    pub own_clipboard: bool,
}

/// Where a page's frames go, and what is called when there is something new to read.
pub struct Sinks {
    pub frame: Box<dyn Fn(Surface) + Send>,
    pub news: Box<dyn Fn() + Send>,
}

struct Page {
    sinks: Sinks,
    /// The load under way, and the last one that ended.
    load: u64,
    ended: u64,
    refused: Option<String>,
    console: VecDeque<(String, String)>,
    /// The scripts asked for and not yet answered; only their answers are taken.
    asked: HashSet<u64>,
    ran: HashMap<u64, String>,
    crashed: bool,
    url: String,
    title: String,
    /// The newest picture, and how many came.
    shot: Option<(u64, Arc<str>)>,
    popups: Vec<String>,
    /// How much of a person's page is here while it is on its way, why it did not come, and the pointer over it.
    loading: Option<f32>,
    failed: Option<String>,
    cursor: Shape,
    news: Vec<News>,
}

impl Page {
    fn new(sinks: Sinks) -> Self {
        Self {
            sinks,
            load: 1,
            ended: 0,
            refused: None,
            console: VecDeque::new(),
            asked: HashSet::new(),
            ran: HashMap::new(),
            crashed: false,
            url: String::new(),
            title: String::new(),
            shot: None,
            popups: Vec::new(),
            loading: None,
            failed: None,
            cursor: Shape::Default,
            news: Vec::new(),
        }
    }
}

#[derive(Default)]
struct Shared {
    pages: Mutex<HashMap<u64, Page>>,
    gone: AtomicBool,
}

impl Shared {
    fn pages(&self) -> MutexGuard<'_, HashMap<u64, Page>> {
        self.pages.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Engine {
    /// To the thread that writes to the engine: nothing here ever waits for it to read.
    to: SyncSender<ToEngine>,
    child: Mutex<Child>,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    /// The engine's folder for this run; nothing of a page is kept in it.
    run: PathBuf,
    ids: AtomicU64,
}

impl Engine {
    /// Starts `program` (the one inside the installed bundle) and waits until it is ready.
    pub fn start(program: &Path) -> io::Result<Self> {
        Self::started(program, None)
    }

    /// An engine for the person's own pages (ADR 0203): the network is open and the profile is kept.
    pub fn start_for_a_person(program: &Path, person: &Person) -> io::Result<Self> {
        std::fs::create_dir_all(&person.profile)?;
        std::fs::set_permissions(&person.profile, std::fs::Permissions::from_mode(0o700))?;
        Self::started(program, Some(person))
    }

    fn started(program: &Path, person: Option<&Person>) -> io::Result<Self> {
        let name = random()?;
        let run = std::env::temp_dir().join(format!("moe-engine-{name}"));
        private_folder(&run)?;
        let service = format!("dev.moe.frames.{name}");
        let receiver = frames::Receiver::new(&CString::new(service.clone())?)?;
        let mut command = Command::new(program);
        // Moe's environment may hold keys, and the engine runs what pages give it.
        command.env_clear().env("PATH", "/usr/bin:/bin");
        for name in ["HOME", "TMPDIR", "USER", "LANG"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        match person {
            None => {
                command.arg(format!("--profile={}", run.display()));
            }
            Some(person) => {
                command.arg(joined("--person=", &person.profile));
                command.arg(joined("--downloads=", &person.downloads));
                if person.own_clipboard {
                    command.arg("--own-clipboard");
                }
            }
        }
        let mut child = command
            .arg(format!("--frames={service}"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
        let (Some(stdin), Some(stdout)) = (stdin, stdout) else {
            return Err(io::Error::other("no pipes"));
        };
        let shared = Arc::new(Shared::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (heard, pid, until) = (shared.clone(), child.id(), stop.clone());
        std::thread::Builder::new()
            .name("moe-engine-frames".into())
            .spawn(move || {
                while !until.load(Ordering::Relaxed) {
                    if let Some((page, surface)) = receiver.next(pid)
                        && let Some(page) = heard.pages().get(&page)
                    {
                        (page.sinks.frame)(surface);
                    }
                }
            })?;
        let (ready, started) = channel();
        let heard = shared.clone();
        std::thread::Builder::new()
            .name("moe-engine-said".into())
            .spawn(move || listen(BufReader::new(stdout), &heard, &ready))?;
        let (to, waiting) = sync_channel(WAITING);
        std::thread::Builder::new()
            .name("moe-engine-say".into())
            .spawn(move || tell(stdin, &waiting))?;
        let engine = Self {
            to,
            child: Mutex::new(child),
            shared,
            stop,
            run,
            ids: AtomicU64::new(1),
        };
        match started.recv_timeout(START) {
            Ok(VERSION) => Ok(engine),
            Ok(other) => Err(io::Error::other(format!(
                "the engine speaks version {other}, Moe {VERSION}"
            ))),
            Err(_) => Err(io::Error::other(frames::why(program))),
        }
    }

    pub fn pid(&self) -> u32 {
        self.child
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .id()
    }

    /// Whether the engine ended: nothing of it answers any more.
    pub fn gone(&self) -> bool {
        self.shared.gone.load(Ordering::Relaxed)
    }

    fn say(&self, what: ToEngine) {
        // A dead engine takes nothing more; `gone` says so. A full queue is one that stopped reading.
        if matches!(self.to.try_send(what), Err(TrySendError::Full(_))) {
            self.shared.gone.store(true, Ordering::Relaxed);
            self.kill();
        }
    }

    pub fn open(&self, url: &str, size: Size, sinks: Sinks) -> u64 {
        let page = self.ids.fetch_add(1, Ordering::Relaxed);
        self.shared.pages().insert(page, Page::new(sinks));
        let url = url.into();
        self.say(ToEngine::Open {
            page,
            load: 1,
            url,
            size,
        });
        page
    }

    pub fn close(&self, page: u64) {
        self.shared.pages().remove(&page);
        self.say(ToEngine::Close { page });
    }

    pub fn go(&self, page: u64, url: &str) {
        let Some(load) = self.shared.pages().get_mut(&page).map(|p| {
            p.load += 1;
            p.refused = None;
            p.crashed = false;
            (p.failed, p.loading) = (None, Some(0.0));
            p.load
        }) else {
            return;
        };
        let url = url.into();
        self.say(ToEngine::Go { page, load, url });
    }

    /// Asks for a script to be run; [`Self::ran`] gives what it said.
    pub fn run(&self, page: u64, body: &str) -> u64 {
        let seq = self.ids.fetch_add(1, Ordering::Relaxed);
        let body = body.into();
        if let Some(p) = self.shared.pages().get_mut(&page) {
            p.asked.insert(seq);
        }
        self.say(ToEngine::Run { page, seq, body });
        seq
    }

    pub fn ran(&self, page: u64, seq: u64) -> Option<String> {
        self.shared.pages().get_mut(&page)?.ran.remove(&seq)
    }

    pub fn size(&self, page: u64, size: Size) {
        self.say(ToEngine::Size { page, size });
    }

    pub fn input(&self, page: u64, input: Input) {
        self.say(ToEngine::Input { page, input });
    }

    pub fn watch(&self, page: u64, cast: Option<Cast>) {
        self.say(ToEngine::Watch { page, cast });
    }

    pub fn nav(&self, page: u64, nav: Nav) {
        if let Some(p) = self.shared.pages().get_mut(&page) {
            (p.failed, p.refused) = (None, None);
        }
        self.say(ToEngine::Nav { page, nav });
    }

    pub fn freeze(&self, page: u64, frozen: bool) {
        self.say(ToEngine::Freeze { page, frozen });
    }

    pub fn hand(&self, page: u64, hand: Hand) {
        self.say(ToEngine::Hand { page, hand });
    }

    /// Answers [`News::Files`]; with no path the person gave up.
    pub fn chose(&self, page: u64, ask: u64, paths: Vec<String>) {
        self.say(ToEngine::Chose { page, ask, paths });
    }

    pub fn loading(&self, page: u64) -> Option<f32> {
        self.shared.pages().get(&page)?.loading
    }

    pub fn failed(&self, page: u64) -> Option<String> {
        self.shared.pages().get(&page)?.failed.clone()
    }

    pub fn cursor(&self, page: u64) -> Shape {
        let pages = self.shared.pages();
        pages.get(&page).map(|p| p.cursor).unwrap_or_default()
    }

    pub fn news(&self, page: u64) -> Vec<News> {
        let mut pages = self.shared.pages();
        pages
            .get_mut(&page)
            .map_or_else(Vec::new, |p| std::mem::take(&mut p.news))
    }

    /// The newest picture, when it is not the one of number `seen`: its number and the JPEG in base64.
    pub fn shot(&self, page: u64, seen: u64) -> Option<(u64, Arc<str>)> {
        let pages = self.shared.pages();
        pages.get(&page)?.shot.clone().filter(|(n, _)| *n != seen)
    }

    /// Where the page is and its title.
    pub fn at(&self, page: u64) -> Option<(String, String)> {
        let pages = self.shared.pages();
        pages.get(&page).map(|p| (p.url.clone(), p.title.clone()))
    }

    pub fn popups(&self, page: u64) -> Vec<String> {
        let mut pages = self.shared.pages();
        pages
            .get_mut(&page)
            .map_or_else(Vec::new, |p| std::mem::take(&mut p.popups))
    }

    pub fn loaded(&self, page: u64) -> bool {
        self.shared
            .pages()
            .get(&page)
            .is_some_and(|p| p.ended == p.load)
    }

    pub fn refused(&self, page: u64) -> Option<String> {
        self.shared.pages().get(&page)?.refused.clone()
    }

    pub fn crashed(&self, page: u64) -> bool {
        self.shared.pages().get(&page).is_some_and(|p| p.crashed)
    }

    pub fn console(&self, page: u64) -> Vec<(String, String)> {
        let pages = self.shared.pages();
        pages
            .get(&page)
            .map_or_else(Vec::new, |p| p.console.iter().cloned().collect())
    }

    /// Kills the engine with no warning, as a fault of it would.
    pub fn kill(&self) {
        let _ = self
            .child
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .kill();
    }
}

/// A name nobody can guess: the temporary folder may be everybody's (`/tmp` on Linux).
fn random() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(format!("{:032x}", u128::from_ne_bytes(bytes)))
}

fn joined(option: &str, path: &Path) -> std::ffi::OsString {
    let mut all = std::ffi::OsString::from(option);
    all.push(path);
    all
}

/// Only this user may enter it, and one that is already there is somebody else's.
fn private_folder(folder: &Path) -> io::Result<()> {
    DirBuilder::new().mode(0o700).create(folder)
}

fn tell(mut to: ChildStdin, waiting: &Receiver<ToEngine>) {
    for what in waiting {
        if wire::write(&mut to, &what).is_err() {
            break;
        }
    }
}

fn listen(mut from: impl io::BufRead, shared: &Shared, ready: &Sender<u32>) {
    while let Some(said) = wire::read::<FromEngine>(&mut from) {
        if let FromEngine::Ready { version } = said {
            let _ = ready.send(version);
        } else {
            take(&mut shared.pages(), said);
        }
    }
    shared.gone.store(true, Ordering::Relaxed);
    for page in shared.pages().values() {
        (page.sinks.news)();
    }
}

fn short(mut text: String) -> String {
    if let Some((end, _)) = text.char_indices().nth(LONGEST) {
        text.truncate(end);
    }
    text
}

fn take(pages: &mut HashMap<u64, Page>, said: FromEngine) {
    let id = match &said {
        FromEngine::Ready { .. } => return,
        FromEngine::Loaded { page, .. }
        | FromEngine::Refused { page, .. }
        | FromEngine::Ran { page, .. }
        | FromEngine::Console { page, .. }
        | FromEngine::Crashed { page }
        | FromEngine::Shot { page, .. }
        | FromEngine::At { page, .. }
        | FromEngine::Popup { page, .. }
        | FromEngine::Loading { page, .. }
        | FromEngine::Failed { page, .. }
        | FromEngine::Cursor { page, .. }
        | FromEngine::Downloaded { page, .. }
        | FromEngine::Denied { page }
        | FromEngine::Files { page, .. } => *page,
    };
    let Some(page) = pages.get_mut(&id) else {
        return;
    };
    match said {
        FromEngine::Loaded { load, .. } if load == page.load => page.ended = load,
        FromEngine::Refused { url, .. } => page.refused = Some(short(url)),
        FromEngine::Ran { seq, mut said, .. } if page.asked.remove(&seq) => {
            let mut end = said.len().min(ANSWER);
            while !said.is_char_boundary(end) {
                end -= 1;
            }
            said.truncate(end);
            page.ran.insert(seq, said);
        }
        FromEngine::Console { level, text, .. } => {
            if ["debug", "log", "info", "warn", "error"].contains(&level.as_str()) {
                if page.console.len() == KEPT {
                    page.console.pop_front();
                }
                page.console.push_back((level, short(text)));
            }
            // Asked for when it is wanted: a page that logs without end wakes nothing.
            return;
        }
        FromEngine::Crashed { .. } => page.crashed = true,
        FromEngine::Shot { jpeg, .. } if jpeg.len() <= SHOT_MOST => {
            let n = page.shot.as_ref().map_or(0, |(n, _)| *n) + 1;
            page.shot = Some((n, jpeg.into()));
            // Whoever looks asks for it; a page that moves wakes nothing else.
            return;
        }
        FromEngine::At { url, title, .. } => {
            if let Some(url) = url {
                page.url = short(url);
            }
            if let Some(title) = title {
                page.title = short(title);
            }
        }
        FromEngine::Popup { url, .. } if page.popups.len() < POPUPS => page.popups.push(short(url)),
        FromEngine::Loading { progress, .. } => {
            // A new load has not failed yet.
            if progress.is_some() && page.loading.is_none() {
                page.failed = None;
            }
            page.loading = progress.map(|done| done.clamp(0.0, 1.0));
        }
        FromEngine::Failed { why, .. } => (page.failed, page.loading) = (Some(short(why)), None),
        FromEngine::Cursor { shape, .. } => page.cursor = shape,
        FromEngine::Downloaded { name, done, .. } if page.news.len() < NEWS => {
            let name = short(name);
            page.news.push(News::Downloaded { name, done });
        }
        FromEngine::Denied { .. } if page.news.len() < NEWS => page.news.push(News::Denied),
        FromEngine::Files { ask, many, .. } if page.news.len() < NEWS => {
            page.news.push(News::Files { ask, many });
        }
        _ => return,
    }
    (page.sinks.news)();
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.say(ToEngine::Quit);
        self.stop.store(true, Ordering::Relaxed);
        let child = self.child.get_mut().unwrap_or_else(PoisonError::into_inner);
        let until = Instant::now() + END;
        while matches!(child.try_wait(), Ok(None)) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&self.run);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_engine_says_is_bounded_and_only_of_its_pages() {
        let sinks = Sinks {
            frame: Box::new(|_| {}),
            news: Box::new(|| {}),
        };
        let mut pages = HashMap::from([(1, Page::new(sinks))]);
        pages.get_mut(&1).unwrap().load = 2;
        pages.get_mut(&1).unwrap().asked.insert(299);
        for seq in 0..300 {
            let (page, level) = (1, "log".into());
            let text = "é".repeat(3000);
            take(&mut pages, FromEngine::Console { page, level, text });
            let level = "shout".into();
            take(
                &mut pages,
                FromEngine::Console {
                    page,
                    level,
                    text: String::new(),
                },
            );
            take(
                &mut pages,
                FromEngine::Ran {
                    page,
                    seq,
                    said: String::new(),
                },
            );
            take(&mut pages, FromEngine::Crashed { page: 9 });
        }
        take(&mut pages, FromEngine::Loaded { page: 1, load: 1 });
        let page = &pages[&1];
        assert_eq!(
            (page.console.len(), page.ran.len(), page.ended),
            (KEPT, 1, 0)
        );
        assert_eq!(page.console[0].1.chars().count(), LONGEST);
        // Only what was asked, once, and cut.
        pages.get_mut(&1).unwrap().asked.insert(7);
        for said in ["é".repeat(ANSWER), "junk".into()] {
            take(
                &mut pages,
                FromEngine::Ran {
                    page: 1,
                    seq: 7,
                    said,
                },
            );
        }
        assert_eq!(pages[&1].ran[&7], "é".repeat(ANSWER / 2));
    }

    #[test]
    fn the_folder_of_a_run_is_new_and_of_this_user_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = moe_tmp::TempPath::dir("moe-engine-folder");
        let (one, other) = (random().unwrap(), random().unwrap());
        assert!(one.len() == 32 && one != other, "{one} {other}");
        let run = dir.path().join(one);
        private_folder(&run).unwrap();
        let mode = std::fs::metadata(&run).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        let taken = private_folder(&run).unwrap_err();
        assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
    }

    /// An engine that says it is ready, writes down its environment and never reads.
    #[test]
    fn an_engine_that_stops_reading_is_killed_and_it_sees_little_of_moes_environment() {
        use std::os::unix::fs::PermissionsExt;
        let dir = moe_tmp::TempPath::dir("moe-engine-deaf");
        let (program, saw) = (dir.path().join("engine"), dir.path().join("env"));
        let script = format!(
            "#!/bin/sh\nenv > '{}'\necho '{{\"Ready\":{{\"version\":{VERSION}}}}}'\nexec sleep 60\n",
            saw.display()
        );
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Set by cargo in every test.
        assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
        let engine = Engine::start(&program).unwrap();
        let saw = std::fs::read_to_string(saw).unwrap();
        for name in saw.lines().filter_map(|l| Some(l.split_once('=')?.0)) {
            let may = [
                "HOME", "TMPDIR", "USER", "LANG", "PATH", "PWD", "SHLVL", "_",
            ];
            assert!(may.contains(&name), "the engine has {name}");
        }
        let text = "a".repeat(64 << 10);
        let started = Instant::now();
        for _ in 0..WAITING * 2 {
            engine.input(1, Input::Text(text.clone()));
        }
        assert!(engine.gone());
        drop(engine);
        assert!(started.elapsed() < END, "{:?}", started.elapsed());
    }
}
