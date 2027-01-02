//! MOE-1610, ADR 0238: a window with no screen takes a whole conversation from one real Host to another and back. Each Host is a process of its own,
//! with its database, its folders and its copy of a repository, all temporary and invented, behind the real listener. A Host that falls is
//! killed, and opens again on the same files.

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use moe_acp::AgentKind;
use moe_app::connection;
use moe_core::{FileKind, FileRef, Img, Item, Level};
use moe_daemon::auth::{Auth, AuthConfig, system_clock};
use moe_daemon::net::{self, Config, Role};
use moe_daemon::policy::Scope;
use moe_host::actor::HostActor;
use moe_host::host::Host;
use moe_host::hub::Hub;
use moe_host::moving::{Folders, Place, SETTING};
use moe_host::session::Session;
use moe_host::store;
use moe_host::ws_client::{Secret, WsConfig};
use moe_i18n::Lang;
use moe_proto::ErrorCode;
use moe_ui::app::{State, Surface, app};
use moe_ui::moving::{self, Ended, Half, How, Phase, Stop};
use rune::{Env, Runtime};
use serde_json::{Value, json};

const HOST: &str = "MOE_TEST_MOVE_HOST";
const PORT: &str = "MOE_TEST_MOVE_PORT";
const OFF: &str = "MOE_TEST_MOVE_OFF";
const TOKEN: &str = "0b6c1f7e-1111-4222-8333-944445555666";
const ACCOUNT: &str = "person@example.com";
/// What a Host answers with begins so, among what the harness prints.
const SAYS: &str = "@@";

fn git(dir: &Path, args: &[&str]) -> String {
    let when = "2026-01-01T00:00:00Z";
    let mut git = Command::new("git");
    git.arg("-C").arg(dir).args(args);
    git.env("GIT_AUTHOR_DATE", when)
        .env("GIT_COMMITTER_DATE", when);
    let out = git.output().unwrap();
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "git {args:?}: {error}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn put(at: &Path, text: &str) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, text).unwrap();
}

fn read(at: &Path) -> String {
    std::fs::read_to_string(at).unwrap_or_else(|e| panic!("{}: {e}", at.display()))
}

/// The process of a Host. It ends with the test, which holds the other end of what it reads.
#[test]
fn a_host_of_these_tests() {
    let Some(dir) = std::env::var_os(HOST) else {
        return;
    };
    let dir = PathBuf::from(dir);
    let log = std::fs::File::options()
        .create(true)
        .append(true)
        .open(dir.join("host.log"));
    let filter = moe_daemon::log_filter("trace,rune=off,cosmic_text=off");
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(Mutex::new(log.unwrap()))
        .init();
    moe_host::lifecycle::NO_TIMERS.store(true, std::sync::atomic::Ordering::Relaxed);
    const { assert!(moe_host::IN_MEMORY_STORE, "never on the one of the person") };
    store::replace_db_for_test(moe_db::Db::open(&dir.join("moe.db")).unwrap());
    let off = std::env::var_os(OFF).is_some();
    store::set_setting("test", SETTING, if off { "0" } else { "1" });

    let place = |falls| Place {
        data: dir.join("moe"),
        engines: Folders {
            claude: dir.join("claude"),
            codex: dir.join("codex"),
            agy: dir.join("agy"),
        },
        has: Arc::new(|_| true),
        account: Arc::new(|_, _| Some(ACCOUNT.into())),
        free: Arc::new(|_| Some(u64::MAX)),
        falls,
    };
    let mut host = Host::new();
    host.moving.place = place(None);
    host.projects = vec![dir.join("project")];
    let actor = HostActor::start_with_budget(host, Duration::from_secs(120));
    let (h, hub) = (actor.handle(), Hub::default());
    let (served, shell) = (hub.clone(), Default::default());
    h.set_hook(move |host| host.serve_hub_headless(&served, &shell));
    let wake = h.clone();
    hub.set_waker(move || wake.wake());
    h.test_call("opens", |h| {
        h.startup();
        let keys: Vec<String> = h.sessions.iter().map(|s| s.key.clone()).collect();
        let loaded = store::read("test", |db| store::load_transcripts(db, &keys)).unwrap();
        h.apply_loaded(loaded);
    })
    .unwrap();

    let devices = moe_db::Db::open(&dir.join("devices.db")).unwrap();
    let auth = Auth::new(devices, system_clock(), AuthConfig::default(), None);
    let pair = |scope, name| {
        let (code, _) = auth.issue_code(scope).unwrap();
        let here = std::net::Ipv4Addr::LOCALHOST.into();
        let paired = auth.pair(here, code.expose(), name).unwrap();
        paired.token.expose().to_string()
    };
    let port = std::env::var(PORT).unwrap().parse().unwrap();
    let tokens = (port == 0).then(|| (pair(Scope::Control, "window"), pair(Scope::Read, "reader")));
    let server = net::start(hub, port, Config::new(auth.clone(), Role::Main)).unwrap();
    println!("\n{SAYS}{}", json!([server.addr().port(), tokens]));

    for line in std::io::stdin().lines() {
        let line = line.unwrap();
        let (what, of) = line.split_once(' ').unwrap();
        let of = of.to_string();
        let said = match what {
            "talk" => {
                let (cwd, data) = (dir.join("project"), dir.join("moe"));
                h.test_call("talks", move |h| talk(h, &cwd, &data, &of))
                    .unwrap()
            }
            "falls" => {
                let at: &'static str = Box::leak(of.into_boxed_str());
                let place = place(Some(at));
                h.test_call("falls", move |h| h.moving.place = place)
                    .unwrap();
                Value::Null
            }
            "state" => h.test_call("state", move |h| state(h, &of)).unwrap(),
            other => panic!("{other}"),
        };
        println!("\n{SAYS}{said}");
    }
    std::process::exit(0);
}

/// A conversation about the door, in the project itself, with all a conversation may have.
fn talk(h: &mut Host, cwd: &Path, data: &Path, title: &str) -> Value {
    let id = h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut s = Session::new(id, AgentKind::Claude, cwd.into(), Level::Off);
    let given = moe_host::uploads::root(data)
        .join(&s.key)
        .join("1-plan.txt");
    put(&given, "the plan of the house");
    s.title = title.into();
    s.t.resume = Some(TOKEN.into());
    let file = FileRef {
        path: given.display().to_string(),
        name: "plan.txt".into(),
        size: 21,
        kind: FileKind::File,
        unreachable: false,
    };
    let picture = Img::new("image/png", b"a picture of the door".to_vec());
    s.t.push_user_files("Paint the door blue".into(), vec![picture], vec![file]);
    for i in 0..120 {
        s.t.items.push(Item::Agent {
            text: format!("coat {i}"),
            images: vec![],
        });
    }
    let key = s.key.clone();
    let id = h.adopt_session(s);
    h.save(id);
    json!(key)
}

fn state(h: &mut Host, key: &str) -> Value {
    let Some(s) = h.sessions.iter().find(|s| s.key == key) else {
        return Value::Null;
    };
    let Some(Item::User { images, files, .. }) = s.t.items.get(0) else {
        panic!("the first is the person's");
    };
    let hash = images[0].sha256().to_string();
    let picture = store::read("test", |db| db.get_blob(&hash)).flatten();
    json!({
        "answers": s.can_send() && h.connect_allowed(s.id),
        "title": s.title,
        "items": s.t.items.len(),
        "token": s.t.resume,
        "cwd": s.cwd,
        "project": h.project_of(s.id),
        "file": files[0].path,
        "picture": picture == Some(b"a picture of the door".to_vec()),
    })
}

struct Computer {
    dir: moe_tmp::TempPath,
    off: bool,
    port: u16,
    control: String,
    reads: String,
    process: Option<(Child, ChildStdin, BufReader<ChildStdout>)>,
}

impl Drop for Computer {
    fn drop(&mut self) {
        self.falls();
    }
}

impl Computer {
    /// A computer with the repository, as the first commit left it.
    fn new(name: &str) -> Self {
        Self::with(name, false)
    }

    fn with(name: &str, off: bool) -> Self {
        let dir = moe_tmp::TempPath::dir(&format!("moe-1610-{name}"));
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        git(&project, &["init", "-q", "-b", "main"]);
        for (k, v) in [
            ("user.name", "A Person"),
            ("user.email", ACCOUNT),
            ("commit.gpgsign", "false"),
            ("core.excludesFile", "/dev/null"),
            ("core.hooksPath", ".git/hooks"),
        ] {
            git(&project, &["config", k, v]);
        }
        // Never reached: it only says which repository this is.
        let of = "https://example.com/people/house.git";
        git(&project, &["remote", "add", "origin", of]);
        put(&project.join("door.txt"), "red\n");
        put(&project.join("window.txt"), "open\n");
        put(&project.join(".gitignore"), ".env\n");
        git(&project, &["add", "-A"]);
        git(&project, &["commit", "-q", "-m", "the house"]);
        let mut c = Self {
            dir,
            off,
            port: 0,
            control: String::new(),
            reads: String::new(),
            process: None,
        };
        c.opens();
        c
    }

    fn root(&self) -> PathBuf {
        self.dir.canonicalize().unwrap()
    }

    fn opens(&mut self) {
        let root = self.root();
        let mut host = Command::new(std::env::current_exe().unwrap());
        host.args(["--exact", "moving::a_host_of_these_tests", "--nocapture"])
            .env(HOST, &root)
            .env(PORT, self.port.to_string())
            .env("HOME", root.join("home"))
            .env("SHELL", "/bin/sh")
            .env_remove("RUST_LOG")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        for var in ["DATA", "STATE", "CACHE", "CONFIG"] {
            host.env_remove(format!("XDG_{var}_HOME"));
        }
        if self.off {
            host.env(OFF, "1");
        }
        let mut child = host.spawn().unwrap();
        let (to, from) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        self.process = Some((child, to, BufReader::new(from)));
        let said = self.hears();
        self.port = said[0].as_u64().unwrap() as u16;
        if let Some(control) = said[1][0].as_str() {
            self.control = control.into();
            self.reads = said[1][1].as_str().unwrap().into();
        }
    }

    /// The process is killed, with whatever it was doing.
    fn falls(&mut self) {
        if let Some((mut child, ..)) = self.process.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn hears(&mut self) -> Value {
        let (_, _, from) = self.process.as_mut().unwrap();
        for line in from.lines() {
            if let Some(said) = line.unwrap().strip_prefix(SAYS) {
                return serde_json::from_str(said).unwrap();
            }
        }
        panic!("the Host ended: {}", read(&self.dir.join("host.log")));
    }

    fn asks(&mut self, what: &str, of: &str) -> Value {
        writeln!(self.process.as_mut().unwrap().1, "{what} {of}").unwrap();
        self.hears()
    }

    /// The key of a new conversation.
    fn talks(&mut self, title: &str) -> String {
        self.asks("talk", title).as_str().unwrap().into()
    }

    fn answers(&mut self, key: &str) -> bool {
        self.asks("state", key)["answers"] == true
    }

    /// What its engine remembers. `long`: it goes in some pieces.
    fn remembers(&self, long: bool) -> String {
        let cwd = self.root().join("project").display().to_string();
        let folder = cwd.replace(|c: char| !c.is_ascii_alphanumeric(), "-");
        let mut text = format!("{{\"sessionId\":\"{TOKEN}\",\"said\":\"the door is blue\"}}\n");
        let mut n = 7_u64;
        while long && text.len() < 1_600_000 {
            n = n
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            text.push_str(&format!("{{\"n\":\"{n:016x}\"}}\n"));
        }
        let at = self.root().join("claude/projects").join(folder);
        put(&at.join(format!("{TOKEN}.jsonl")), &text);
        text
    }

    /// Everything in the folder of moves.
    fn packages(&self) -> usize {
        std::fs::read_dir(self.root().join("moe/moves")).map_or(0, Iterator::count)
    }

    /// What nobody may see: the receipt and the proofs of every move it had.
    fn secrets(&self) -> Vec<String> {
        let db = moe_db::Db::open(&self.root().join("moe.db")).unwrap();
        let mut all = Vec::new();
        for m in db.moves().unwrap() {
            let body: Value = serde_json::from_str(&m.body).unwrap();
            for name in ["receipt", "close", "undo"] {
                let secret = body[name].as_str().filter(|s| s.len() >= 32);
                all.push(secret.unwrap_or_else(|| panic!("no {name}")).into());
            }
        }
        all
    }
}

/// What is not committed: one changed, one new, one deleted and one that git ignores.
fn works(c: &Computer) {
    let dir = c.root().join("project");
    git(&dir, &["switch", "-q", "-c", "paint/door"]);
    put(&dir.join("door.txt"), "blue\n");
    put(&dir.join("hall.txt"), "new\n");
    std::fs::remove_file(dir.join("window.txt")).unwrap();
    put(&dir.join(".env"), "a secret of the person");
}

/// What this process, which is the window, wrote in its log.
fn log() -> &'static Mutex<Vec<u8>> {
    #[derive(Clone)]
    struct Sink;
    impl std::io::Write for Sink {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            log().lock().unwrap().extend(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    static LOG: OnceLock<Mutex<Vec<u8>>> = OnceLock::new();
    static ON: OnceLock<()> = OnceLock::new();
    let log = LOG.get_or_init(Default::default);
    ON.get_or_init(|| {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(moe_daemon::log_filter("trace,rune=off,cosmic_text=off"))
            .with_ansi(false)
            .with_writer(|| Sink)
            .try_init();
    });
    log
}

type Window = Runtime<State>;

fn opened(all: [(&Computer, &str); 2]) -> Window {
    log();
    let to = |(c, token): (&Computer, &str)| {
        let mut cfg = WsConfig::new(format!("127.0.0.1:{}", c.port), Secret::new(token));
        cfg.backoff_max = Duration::from_millis(500);
        connection(cfg)
    };
    let state = State::new(Lang::PtBr, all.map(to).into());
    app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0))
}

fn window(a: &Computer, b: &Computer) -> Window {
    opened([(a, &a.control), (b, &b.control)])
}

/// A window on a computer of these tests and on one of the network, which shows `code` to who pairs at `pair`.
fn window_far(a: &Computer, pair: &str, code: &str, far: &str) -> Window {
    use moe_proto::pair::{PairFrame, PairRequest, PairedFrame};
    use tungstenite::Message;
    let tcp = std::net::TcpStream::connect(pair).unwrap();
    let (mut ws, _) = tungstenite::client(format!("ws://{pair}/v1/pair"), tcp).unwrap();
    let pair = PairRequest {
        code: code.into(),
        name: "a trial".into(),
    };
    let ask = PairFrame { pair }.to_wire().unwrap();
    ws.send(Message::Binary(ask.into())).unwrap();
    let token = loop {
        if let Message::Binary(said) = ws.read().unwrap() {
            break PairedFrame::from_wire(&said).unwrap().paired.token;
        }
    };
    drop(ws);
    log();
    let to = |(at, token): (String, &str)| {
        let mut cfg = WsConfig::new(at, Secret::new(token));
        cfg.backoff_max = Duration::from_millis(500);
        connection(cfg)
    };
    let here = (format!("127.0.0.1:{}", a.port), a.control.as_str());
    let all = [here, (far.into(), token.as_str())].map(to);
    let state = State::new(Lang::PtBr, all.into());
    app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0))
}

/// By hand, with a Moe of its own on another computer that has the same house and a real engine. `MOE_TRIAL`: where it pairs, its code and where
/// it listens, with commas. The account there is another one, so only a summary goes, and the engine there answers from it.
#[test]
#[ignore = "needs another computer"]
fn a_conversation_goes_to_a_computer_of_the_network_and_its_engine_goes_on() {
    let trial = std::env::var("MOE_TRIAL").unwrap();
    let [pair, code, far] = trial.split(',').collect::<Vec<_>>()[..] else {
        panic!("{trial}")
    };
    let mut a = Computer::new("trial");
    works(&a);
    a.remembers(true);
    let key = a.talks("The door");
    let mut w = window_far(&a, pair, code, far);
    let start = Instant::now();
    until("how it would go", &mut [&mut w], |w| {
        let before = w[0].state.moving.before.as_ref();
        let failed =
            |b: &moving::Before| matches!(b.asked, Some(Err(_))) || matches!(b.look, Some(Err(_)));
        if before.is_none_or(failed) {
            look(&mut w[0].state, 0, key.clone(), 1);
            return false;
        }
        before.is_some_and(|b| b.how().is_some())
    });
    let before = w.state.moving.before.as_ref().unwrap();
    println!("{:?} after {:?}", before.how(), start.elapsed());
    assert!(matches!(before.how(), Some(How::Asks { other: true })));
    let start = Instant::now();
    // Its list of moves may still be on its way.
    until("it begins", &mut [&mut w], |w| {
        moving::go(&mut w[0].state, Some(false))
    });
    let Ended::Went { there, .. } = ends(&mut w) else {
        panic!("it stayed")
    };
    println!("it is there, after {:?}", start.elapsed());
    assert!(!a.answers(&key) && a.packages() == 0);

    let says = |w: &Window, words: &str| {
        let all = w.elements();
        let mut all = all.iter().filter_map(|e| e.text.as_deref());
        all.any(|t| t.to_lowercase().contains(words))
    };
    // From the card the conversation left where it was.
    for key in [format!("session-{key}"), "move-open".to_string()] {
        let there = |w: &Window| w.elements().iter().any(|e| e.key.as_deref() == Some(&key));
        until(&key, &mut [&mut w], |w| there(w[0]));
        w.click(&key);
    }
    until("it is open", &mut [&mut w], |w| says(w[0], "coat 119"));
    for e in w.elements() {
        if let Some(k) = e.key.filter(|k| k.contains("project-")) {
            println!("# {k} {:?}", e.text.or(e.label));
        }
    }
    let field = format!("composer-text-{there}");
    until("it may be written in", &mut [&mut w], |w| {
        w[0].elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(&field))
    });
    w.click(&field);
    let ask = "Before this computer, what was I asked to do, to what, and in which color? Answer in one short sentence, with no tool.";
    w.key(rune::KeyEvent::from(rune::Key::Text(ask.into())));
    w.key(rune::KeyEvent::from(rune::Key::Enter));
    let words = |w: &Window| {
        let all = w.elements().into_iter().filter_map(|e| e.text);
        all.filter(|t| t.len() > 30 && t != ask).collect::<Vec<_>>()
    };
    let (start, before) = (Instant::now(), words(&w));
    let mut said = Vec::new();
    // What it says is its account's too: one that may not use the engine says so.
    until("its engine says something", &mut [&mut w], |w| {
        said = words(w[0]);
        said.retain(|t| !before.contains(t));
        !said.is_empty()
    });
    println!("it said after {:?}: {said:?}", start.elapsed());

    let start = Instant::now();
    until("it may come back", &mut [&mut w], |w| {
        let before = w[0].state.moving.before.as_ref();
        let old = |b: &moving::Before| {
            b.session != there || matches!(b.asked, Some(Err(_))) || matches!(b.look, Some(Err(_)))
        };
        if before.is_none_or(old) {
            look(&mut w[0].state, 1, there.clone(), 0);
            return false;
        }
        moving::go(&mut w[0].state, Some(false))
    });
    let Ended::Went { there: back, .. } = ends(&mut w) else {
        panic!("it stayed there")
    };
    println!("it is back, after {:?}", start.elapsed());
    assert!(a.answers(&back) && !a.answers(&key));
    let project = a.root().join("project");
    assert_eq!(a.asks("state", &back)["project"], json!(project));
}

/// Frames of each window until it is so.
fn until(what: &str, all: &mut [&mut Window], mut is: impl FnMut(&mut [&mut Window]) -> bool) {
    let end = Instant::now() + Duration::from_secs(120);
    while !is(all) {
        if Instant::now() > end {
            let stops = all.iter().map(|w| {
                let trips = w.state.moving.trips.iter();
                trips
                    .map(|t| (t.phase(), t.stop.clone()))
                    .collect::<Vec<_>>()
            });
            panic!("never: {what}: {:?}", stops.collect::<Vec<_>>());
        }
        std::thread::sleep(Duration::from_millis(4));
        for w in &mut *all {
            w.frame(0.02);
        }
    }
}

/// As the person asks it: one whose question is off the screen is forgotten.
fn look(s: &mut State, from: usize, key: String, to: usize) {
    moving::look(s, from, key, to);
    s.surface = Some(Surface::MoveTo);
}

/// Looks at how it would go and says to go.
fn begins(w: &mut Window, from: usize, key: &str) {
    let to = 1 - from;
    until("both are there", &mut [w], |w| {
        // A line that is not there yet says so, and the question is asked again.
        let before = w[0].state.moving.before.as_ref();
        let failed =
            |b: &moving::Before| matches!(b.asked, Some(Err(_))) || matches!(b.look, Some(Err(_)));
        if before.is_none_or(|b| b.session != key || failed(b)) {
            look(&mut w[0].state, from, key.into(), to);
            return false;
        }
        before.is_some_and(|b| b.how() == Some(How::Whole))
    });
    assert!(moving::go(&mut w.state, None));
}

fn ends(w: &mut Window) -> Ended {
    until("it ends", &mut [w], |w| !w[0].state.moving.ended.is_empty());
    assert!(w.state.moving.trips.is_empty());
    w.state.moving.ended.pop().unwrap()
}

fn half(w: &mut Window) -> Half {
    let mut found = None;
    until("what was left is told", &mut [w], |w| {
        let all = moving::halves(&w[0].state).into_iter();
        found = all.clone().find(|h| (h.finish || h.give_up) && !h.led);
        found.is_some()
    });
    found.unwrap()
}

fn has_the_work(dir: &Path, door: &str) {
    assert_eq!(read(&dir.join("door.txt")), door);
    assert_eq!(read(&dir.join("hall.txt")), "new\n");
    assert!(!dir.join("window.txt").exists());
    assert!(!dir.join(".env").exists(), "what git ignores never goes");
}

/// Nothing of what was carried is in a log of the two Hosts, or of the window.
fn nothing_is_told(a: &Computer, b: &Computer) {
    let window = String::from_utf8_lossy(&log().lock().unwrap()).into_owned();
    assert!(window.contains("a conversation goes to another machine"));
    let logs = [&a, &b].map(|c| read(&c.root().join("host.log")));
    assert!(logs[0].contains("a step of a move"), "the steps are logged");
    let mut secrets = [a.secrets(), b.secrets()].concat();
    assert!(secrets.len() >= 6);
    secrets.extend([&a.control, &a.reads, &b.control, &b.reads].map(Clone::clone));
    let said = [
        "the door is blue",
        "Paint the door",
        "coat 17",
        "the plan of the house",
        "a secret of the person",
        ACCOUNT,
    ];
    secrets.extend(said.map(String::from));
    for (who, log) in [("a", &logs[0]), ("b", &logs[1]), ("the window", &window)] {
        for (i, secret) in secrets.iter().enumerate() {
            assert!(!log.contains(secret.as_str()), "{who} tells the secret {i}");
        }
        // A piece of a package is a line of hundreds of thousands.
        let longest = log.lines().map(str::len).max().unwrap_or_default();
        assert!(longest < 20_000, "{who} has a line of {longest}");
    }
}

#[test]
fn a_whole_conversation_goes_from_one_real_host_to_another_and_comes_back() {
    let (mut a, mut b) = (Computer::new("goes-a"), Computer::new("goes-b"));
    works(&a);
    let remembers = a.remembers(true);
    let key = a.talks("The door");
    let mut w = window(&a, &b);
    begins(&mut w, 0, &key);
    let mut carried = Vec::new();
    until("it goes", &mut [&mut w], |w| {
        if let Some(Phase::Carrying { done, of }) =
            w[0].state.moving.trips.first().map(|t| t.phase())
        {
            assert!(done <= of);
            carried.push(done);
        }
        !w[0].state.moving.ended.is_empty()
    });
    carried.dedup();
    assert!(carried.len() >= 4, "it goes in pieces: {carried:?}");
    let Ended::Went { there, .. } = ends(&mut w) else {
        panic!("it stayed")
    };
    assert_ne!(there, key);
    assert!(!a.answers(&key) && b.answers(&there), "only there");
    let is = b.asks("state", &there);
    assert_eq!(is["title"], "The door");
    assert_eq!((&is["items"], &is["token"]), (&json!(121), &json!(TOKEN)));
    assert_eq!(is["picture"], true);
    let file = PathBuf::from(is["file"].as_str().unwrap());
    assert!(file.starts_with(b.root()), "{}", file.display());
    assert_eq!(read(&file), "the plan of the house");
    let cwd = PathBuf::from(is["cwd"].as_str().unwrap());
    assert!(cwd.starts_with(b.root()));
    // It is of the project there, and not of a folder of Moe: the list of the window has it in its place.
    let project = b.root().join("project");
    assert_eq!(is["project"], json!(project));
    let own = |k: &str| k.contains("project-") && k.contains("/worktrees/");
    until("it is listed in its project", &mut [&mut w], |w| {
        let all = w[0].elements();
        !all.iter().filter_map(|e| e.key.as_deref()).any(own)
    });
    has_the_work(&cwd, "blue\n");
    let folder = cwd
        .display()
        .to_string()
        .replace(|c: char| !c.is_ascii_alphanumeric(), "-");
    let engine = b.root().join("claude/projects").join(folder);
    let engine = read(&engine.join(format!("{TOKEN}.jsonl")));
    assert!(engine == remembers, "what the engine remembers");
    assert_eq!((a.packages(), b.packages()), (0, 0), "nothing stays behind");

    put(&cwd.join("door.txt"), "green\n");
    begins(&mut w, 1, &there);
    let Ended::Went { there: back, .. } = ends(&mut w) else {
        panic!("it stayed")
    };
    assert!(a.answers(&back) && !a.answers(&key) && !b.answers(&there));
    let is = a.asks("state", &back);
    assert_eq!(is["items"], 121);
    has_the_work(Path::new(is["cwd"].as_str().unwrap()), "green\n");
    assert_eq!((a.packages(), b.packages()), (0, 0));
    until("nothing is left", &mut [&mut w], |w| {
        moving::halves(&w[0].state).is_empty()
    });
    nothing_is_told(&a, &b);
}

#[test]
fn an_origin_that_falls_at_any_step_finishes_when_it_opens_again() {
    falls_at(true, &["held", "code", "sealed", "packed", "closed"]);
}

#[test]
fn a_destination_that_falls_while_it_arrives_finishes_when_it_opens_again() {
    falls_at(false, &["arriving", "fetched", "laid", "remembered"]);
}

#[test]
fn a_destination_that_falls_at_the_end_finishes_when_it_opens_again() {
    falls_at(false, &["uploaded", "open", "kept", "open"]);
}

fn falls_at(of_a: bool, steps: &[&str]) {
    let (mut a, mut b) = (Computer::new("falls-a"), Computer::new("falls-b"));
    works(&a);
    a.remembers(false);
    let mut w = window(&a, &b);
    for (i, at) in steps.iter().copied().enumerate() {
        let key = a.talks(at);
        if of_a { &mut a } else { &mut b }.asks("falls", at);
        begins(&mut w, 0, &key);
        until(at, &mut [&mut w], |w| {
            let m = &w[0].state.moving;
            let refused = m.before.as_ref().and_then(|b| b.refused.as_ref());
            let stop = m.trips.first().and_then(|t| t.stop.as_ref());
            let fell = |e: &moe_proto::ProtoError| e.code == ErrorCode::Internal;
            refused.is_some_and(fell) || matches!(stop, Some(Stop::Refused(e)) if fell(e))
        });
        let host = if of_a { &mut a } else { &mut b };
        host.falls();
        host.opens();
        let here = a.answers(&key);
        assert!(!here, "{at}: nobody answers while it is in the middle");
        // The same window goes on, or another that knows nothing.
        let other = i % 2 == 1;
        if other {
            w = window(&a, &b);
        }
        if at == "open" && other {
            // All that is missing is to tell the origin, and the person has nothing to do.
            until("both said", &mut [&mut w], |w| {
                let moved = moving::hold(&w[0].state, 0, &key);
                matches!(
                    moved,
                    Some(moving::Hold::Moved {
                        machine: Some(1),
                        ..
                    })
                )
            });
            assert!(moving::halves(&w.state).is_empty());
            continue;
        }
        let id = match w.state.moving.trips.first() {
            Some(t) => t.id.clone(),
            None => half(&mut w).id,
        };
        assert!(moving::finish(&mut w.state, &id, false), "{at}");
        let Ended::Went { there, .. } = ends(&mut w) else {
            panic!("{at}: it stayed")
        };
        assert!(!a.answers(&key) && b.answers(&there), "{at}");
        let is = b.asks("state", &there);
        assert_eq!(is["items"], 121, "{at}");
        has_the_work(Path::new(is["cwd"].as_str().unwrap()), "blue\n");
        assert_eq!((a.packages(), b.packages()), (0, 0), "{at}");
    }
    nothing_is_told(&a, &b);
}

#[test]
fn a_host_killed_in_the_middle_goes_on_by_itself() {
    let (mut a, mut b) = (Computer::new("killed-a"), Computer::new("killed-b"));
    works(&a);
    a.remembers(true);
    let mut w = window(&a, &b);
    let carrying = |p: Phase| matches!(p, Phase::Carrying { done, .. } if done > 0);
    let arriving = |p: Phase| p == Phase::Arriving;
    let ending = |p: Phase| p == Phase::Ending;
    let cases: [(bool, fn(Phase) -> bool); 5] = [
        (true, carrying),
        (false, carrying),
        (false, arriving),
        (true, ending),
        (false, ending),
    ];
    for (i, (of_a, at)) in cases.into_iter().enumerate() {
        let key = a.talks("The door");
        begins(&mut w, 0, &key);
        until("it is there", &mut [&mut w], |w| {
            let trip = w[0].state.moving.trips.first();
            trip.is_some_and(|t| at(t.phase()))
        });
        let host = if of_a { &mut a } else { &mut b };
        host.falls();
        until("the window knows", &mut [&mut w], |w| {
            let trip = w[0].state.moving.trips.first();
            trip.is_some_and(|t| t.stop == Some(Stop::Away))
        });
        let host = if of_a { &mut a } else { &mut b };
        host.opens();
        let Ended::Went { there, .. } = ends(&mut w) else {
            panic!("{i}: it stayed")
        };
        assert!(!a.answers(&key) && b.answers(&there), "{i}");
        assert_eq!((a.packages(), b.packages()), (0, 0), "{i}");
    }
    nothing_is_told(&a, &b);
}

#[test]
fn one_that_was_left_is_given_up_and_stays_where_it_was() {
    let (mut a, mut b) = (Computer::new("stays-a"), Computer::new("stays-b"));
    works(&a);
    a.remembers(false);
    for (of_a, at) in [
        (true, "packed"),
        (false, "fetched"),
        (false, "kept"),
        (false, "dropped"),
        (true, "undone"),
    ] {
        let key = a.talks(at);
        let mut w = window(&a, &b);
        let gives_up = matches!(at, "dropped" | "undone");
        // One that is given up had arrived.
        b.asks("falls", if gives_up { "kept" } else { at });
        if of_a {
            a.asks("falls", at);
        }
        begins(&mut w, 0, &key);
        let stopped = |w: &mut [&mut Window]| {
            let m = &w[0].state.moving;
            let stop = m.trips.first().is_some_and(|t| t.stop.is_some());
            stop || m.before.as_ref().is_some_and(|b| b.refused.is_some())
        };
        until(at, &mut [&mut w], stopped);
        b.falls();
        b.opens();
        if gives_up {
            b.asks("falls", if of_a { "none" } else { at });
            w = window(&a, &b);
            let id = half(&mut w).id;
            assert!(moving::give_up(&mut w.state, &id));
            until("it falls again", &mut [&mut w], stopped);
        }
        for host in [&mut a, &mut b] {
            host.falls();
            host.opens();
        }
        w = window(&a, &b);
        if at == "dropped" {
            // It was let go already: nothing is left to say.
            until("both said", &mut [&mut w], |w| {
                moving::places(&w[0].state, 0, "none").is_empty() && w[0].state.moving.on() == 2
            });
            assert!(moving::halves(&w.state).is_empty());
        } else {
            let id = half(&mut w).id;
            assert!(moving::give_up(&mut w.state, &id), "{at}");
            let ended = ends(&mut w);
            assert!(matches!(ended, Ended::Stayed { .. }), "{at}: {ended:?}");
        }
        assert!(a.answers(&key), "{at}: it goes on where it was");
        assert_eq!((a.packages(), b.packages()), (0, 0), "{at}");
        let db = moe_db::Db::open(&b.root().join("moe.db")).unwrap();
        let waits = |m: &moe_db::moves::Move| matches!(m.state.as_str(), "waiting" | "open");
        assert!(!db.moves().unwrap().iter().any(waits), "{at}");
    }
    nothing_is_told(&a, &b);
}

#[test]
fn two_windows_do_not_lead_the_same_one() {
    let (mut a, mut b) = (Computer::new("two-a"), Computer::new("two-b"));
    works(&a);
    a.remembers(false);
    let key = a.talks("The door");
    b.asks("falls", "kept");
    let (mut one, mut two) = (window(&a, &b), window(&a, &b));
    begins(&mut one, 0, &key);
    until("the other sees it is led", &mut [&mut one, &mut two], |w| {
        moving::halves(&w[1].state).iter().any(|h| h.led)
    });
    until("it falls", &mut [&mut one, &mut two], |w| {
        w[0].state.moving.trips[0].stop.is_some()
    });
    drop(one);
    b.falls();
    b.opens();
    let mut one = window(&a, &b);
    let id = half(&mut one).id;
    assert_eq!(half(&mut two).id, id);
    for w in [&mut one, &mut two] {
        assert!(moving::finish(&mut w.state, &id, false));
    }
    until("one of them ends it", &mut [&mut one, &mut two], |w| {
        w.iter().any(|w| !w.state.moving.ended.is_empty())
    });
    let led = |w: &Window| {
        let trip = w.state.moving.trips.first();
        trip.is_some_and(|t| t.stop == Some(Stop::Led))
    };
    assert!(led(&one) != led(&two), "the other was told, and waited");
    let other = if led(&one) { &mut one } else { &mut two };
    moving::leave(&mut other.state, &id);
    until("nothing is left there", &mut [other], |w| {
        moving::halves(&w[0].state).is_empty()
    });
    assert!(!a.answers(&key));
    nothing_is_told(&a, &b);
}

#[test]
fn a_device_that_reads_and_a_host_that_is_off_show_nothing() {
    let (mut a, b) = (Computer::new("reads-a"), Computer::new("reads-b"));
    let off = Computer::with("off", true);
    a.remembers(false);
    let key = a.talks("The door");
    let mut w = opened([(&a, &a.reads), (&b, &b.reads)]);
    until("it is refused", &mut [&mut w], |w| {
        // The first connection takes off what was on the screen before it.
        let before = w[0].state.moving.before.as_ref();
        let asked = before.and_then(|b| b.asked.as_ref());
        let refused = asked.and_then(|a| a.as_ref().err().map(|e| e.code));
        if before.is_none() || refused.is_some_and(|code| code != ErrorCode::Forbidden) {
            look(&mut w[0].state, 0, key.clone(), 1);
        }
        refused == Some(ErrorCode::Forbidden)
    });
    assert!(!moving::go(&mut w.state, None));
    assert_eq!(w.state.moving.on(), 0);
    assert!(a.answers(&key));

    let mut w = window(&a, &off);
    until("the one that is on said it", &mut [&mut w], |w| {
        w[0].state.moving.on() == 1
    });
    for _ in 0..50 {
        w.frame(0.02);
    }
    assert_eq!(w.state.moving.on(), 1);
    assert!(moving::halves(&w.state).is_empty());
    assert_eq!(moving::hold(&w.state, 0, &key), None);
}
