//! MOE-1610, ADR 0238: a whole conversation goes from one computer to another and back. Two computers of a test, each with its database, its
//! folder of Moe, its folders of the engines and its copy of a repository, all of them temporary and invented. The store of a process is one,
//! so a computer takes it when something is asked of it: this binary owns it.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use moe_acp::AgentKind;
use moe_core::{FileKind, FileRef, Img, Item, Level};
use moe_db::Db;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{AgentCommand, Host};
use moe_host::hub::{Hub, InProcess};
use moe_host::moving::{self, Bring, Folders, Going, Left, Lock, Look, Place, Question, Receipt, Refused, Wait};
use moe_host::session::Session;
use moe_host::store;
use moe_proto::client::Client as _;
use moe_proto::{Command as Ask, ErrorCode, Event, MOVE_PIECE, MoveAsked, MoveLook, MovePackage, MoveReceipt, MoveSide, MoveState, MoveWait, ProtoError, Reason, Reply, SecretText};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use smol::block_on;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

const TOKEN: &str = "0b6c1f7e-1111-4222-8333-944445555666";
const ENGINES: [AgentKind; 3] = [AgentKind::Claude, AgentKind::Codex, AgentKind::Agy];

fn one() -> MutexGuard<'static, ()> {
    let one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    moe_host::lifecycle::NO_TIMERS.store(true, std::sync::atomic::Ordering::Relaxed);
    store::set_setting("test", moving::SETTING, "1");
    one
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn put(at: &Path, text: &str) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, text).unwrap();
}

fn read(at: &Path) -> String {
    std::fs::read_to_string(at).unwrap_or_else(|e| panic!("{}: {e}", at.display()))
}

fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !ready() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct Computer {
    dir: moe_tmp::TempPath,
    account: &'static str,
    falls: Option<&'static str>,
    free: u64,
    engine: bool,
    actor: Option<HostActor>,
    hub: Hub,
}

impl Computer {
    /// A computer with the repository, as the first commit left it.
    fn new(name: &str) -> Self {
        let dir = moe_tmp::TempPath::dir(&format!("moe-1610-{name}"));
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        git(&project, &["init", "-q", "-b", "main"]);
        for (k, v) in [("user.name", "A Person"), ("user.email", "person@example.com"), ("commit.gpgsign", "false"), ("core.excludesFile", "/dev/null"), ("core.hooksPath", ".git/hooks")] {
            git(&project, &["config", k, v]);
        }
        // Never reached: it only says which repository this is.
        git(&project, &["remote", "add", "origin", "https://example.com/people/house.git"]);
        put(&project.join("door.txt"), "red\n");
        put(&project.join("window.txt"), "open\n");
        put(&project.join("rooms/kitchen.txt"), "small\n");
        put(&project.join(".gitignore"), ".env\nbuild/\n");
        git(&project, &["add", "-A"]);
        let when = "2026-01-01T00:00:00Z";
        let out = Command::new("git").arg("-C").arg(&project).args(["commit", "-q", "-m", "the house"]).env("GIT_AUTHOR_DATE", when).env("GIT_COMMITTER_DATE", when).output().unwrap();
        assert!(out.status.success());
        let mut c = Self { dir, account: "person@example.com", falls: None, free: u64::MAX, engine: true, actor: None, hub: Hub::default() };
        c.opens();
        c
    }

    fn root(&self) -> PathBuf {
        self.dir.canonicalize().unwrap()
    }

    fn project(&self) -> PathBuf {
        self.root().join("project")
    }

    fn place(&self) -> Place {
        let root = self.root();
        let (account, free, engine) = (self.account, self.free, self.engine);
        Place {
            data: root.join("moe"),
            engines: Folders { claude: root.join("claude"), codex: root.join("codex"), agy: root.join("agy") },
            has: Arc::new(move |_| engine),
            account: Arc::new(move |_, _| (!account.is_empty()).then(|| account.to_string())),
            free: Arc::new(move |_| Some(free)),
            falls: self.falls,
        }
    }

    /// The process of Moe ends here and starts again, on the same files.
    fn opens(&mut self) {
        self.actor.take();
        self.takes_the_store();
        let mut host = Host::new();
        host.moving.place = self.place();
        host.projects = vec![self.project()];
        let agent = self.root().join("agent.sh");
        // Says yes to everything and writes down all it was told.
        put(&agent, r#"read l; echo "$l" >> "$1"; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read l; echo "$l" >> "$1"; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
n=3
while read l; do echo "$l" >> "$1"; echo '{"jsonrpc":"2.0","id":'$n',"result":{"stopReason":"end_turn"}}'; n=$((n+1)); done"#);
        host.agent_command = Some(AgentCommand { bin: "/bin/sh".into(), args: vec![agent.display().to_string(), self.root().join("told.txt").display().to_string()] });
        self.actor = Some(HostActor::start_with_budget(host, Duration::from_secs(120)));
        self.hub = Hub::default();
        let (h, hub, shell) = (self.actor.as_ref().unwrap().handle(), self.hub.clone(), Arc::new(Mutex::new(vec![])));
        let wake = h.clone();
        h.set_hook(move |host| host.serve_hub_headless(&hub, &shell));
        self.hub.set_waker(move || wake.wake());
        self.host(|h| {
            h.startup();
            let keys: Vec<String> = h.sessions.iter().map(|s| s.key.clone()).collect();
            let loaded = store::read("test", |db| store::load_transcripts(db, &keys)).unwrap();
            h.apply_loaded(loaded);
        });
    }

    fn takes_the_store(&self) {
        store::replace_db_for_test(Db::open(&self.root().join("moe.db")).unwrap());
    }

    fn h(&self) -> HostHandle {
        self.takes_the_store();
        self.actor.as_ref().unwrap().handle()
    }

    fn host<T: Send + 'static>(&self, f: impl FnOnce(&mut Host) -> T + Send + 'static) -> T {
        self.h().test_call("test", f).unwrap()
    }

    /// From now on Moe falls at `step`, or at none.
    fn falls_at(&mut self, step: Option<&'static str>) {
        self.falls = step;
        self.same_place();
    }

    fn same_place(&self) {
        let place = self.place();
        self.host(move |h| h.moving.place = place);
    }

    fn engine_file(&self, agent: AgentKind, cwd: &Path) -> PathBuf {
        let root = self.root();
        match agent {
            AgentKind::Claude => root.join("claude/projects").join(cwd.to_str().unwrap().replace(|c: char| !c.is_ascii_alphanumeric(), "-")).join(format!("{TOKEN}.jsonl")),
            AgentKind::Codex => root.join(format!("codex/sessions/2026/12/30/rollout-2026-12-30T10-11-12-{TOKEN}.jsonl")),
            AgentKind::Agy => root.join(format!("agy/conversations/{TOKEN}.db")),
        }
    }

    /// A conversation about the door, in the project itself, with all a conversation may have.
    fn talks(&self, agent: AgentKind, cwd: &Path) -> String {
        let file = self.engine_file(agent, cwd);
        match agent {
            AgentKind::Claude => put(&file, &format!("{{\"sessionId\":\"{TOKEN}\",\"said\":\"the door is blue\"}}\n")),
            AgentKind::Codex => put(&file, &format!("{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{TOKEN}\"}}}}\n{{\"said\":\"the door is blue\"}}\n")),
            AgentKind::Agy => {
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                let db = rusqlite::Connection::open(&file).unwrap();
                db.execute_batch("PRAGMA journal_mode = WAL; CREATE TABLE said(t); INSERT INTO said VALUES('the door is blue');").unwrap();
            }
        }
        let (cwd, data) = (cwd.to_path_buf(), self.root().join("moe"));
        self.host(move |h| {
            let mut s = Session::new(h.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed), agent, cwd, Level::Off);
            let given = moe_host::uploads::root(&data).join(&s.key).join("1-plan.txt");
            put(&given, "the plan of the house");
            s.title = "The door".into();
            // Antigravity has to confirm the model, which this agent does not.
            (s.model, s.perm_mode) = ((agent != AgentKind::Agy).then(|| "the-model".into()), "acceptEdits".into());
            s.t.resume = Some(TOKEN.into());
            let file = FileRef { path: given.display().to_string(), name: "plan.txt".into(), size: 21, kind: FileKind::File, unreachable: false };
            s.t.push_user_files("Paint the door blue".into(), vec![Img::new("image/png", b"a picture of the door".to_vec())], vec![file]);
            for i in 0..120 {
                s.t.items.push(Item::Agent { text: format!("coat {i}"), images: vec![] });
            }
            let key = s.key.clone();
            let id = h.adopt_session(s);
            h.save(id);
            key
        })
    }

    fn sid(&self, key: &str) -> u64 {
        let key = key.to_string();
        self.host(move |h| h.sessions.iter().find(|s| s.key == key).map(|s| s.id)).expect("the conversation is here")
    }

    fn of<T: Send + 'static>(&self, key: &str, f: impl FnOnce(&mut Session) -> T + Send + 'static) -> T {
        let id = self.sid(key);
        self.host(move |h| f(h.session_mut(id).unwrap()))
    }

    fn lock(&self, key: &str) -> Option<Lock> {
        self.of(key, |s| s.moving)
    }

    fn looks(&self) -> Look {
        block_on(moving::look(&self.h(), "example.com/people/house", AgentKind::Claude, None)).unwrap()
    }

    fn leaves(&self, key: &str, to: &Look) -> Result<Left, Refused> {
        block_on(moving::leave(&self.h(), self.sid(key), going(to, None)))
    }

    fn receives(&self, b: &Bring) -> Result<Receipt, Refused> {
        block_on(moving::receive(&self.h(), b.clone()))
    }

    /// Everything in the folder of moves.
    fn packages(&self) -> Vec<String> {
        let mut all: Vec<String> = std::fs::read_dir(self.root().join("moe/moves")).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        all.sort();
        all
    }

    /// What nobody may change: the folder of the person, its branches and its index.
    fn main_folder(&self) -> String {
        let p = self.project();
        let files = git(&p, &["ls-files", "-o", "-c", "-s", "--exclude-standard"]);
        format!("{}\n{}\n{}\n{files}\n{}", git(&p, &["rev-parse", "HEAD"]), git(&p, &["status", "--porcelain", "--ignored"]), git(&p, &["diff"]), read(&p.join("door.txt")))
    }

    fn refs(&self) -> String {
        git(&self.project(), &["for-each-ref", "--format=%(refname)"])
    }

    fn moves(&self) -> Vec<moe_db::moves::Move> {
        self.takes_the_store();
        store::read("test", |db| db.moves()).unwrap()
    }

    fn says(&self, key: &str, text: &str) -> String {
        let (sid, text) = (self.sid(key), text.to_string());
        let told = self.root().join("told.txt");
        let _ = std::fs::remove_file(&told);
        self.host(move |h| h.send_prompt(sid, text, vec![], vec![], None));
        let end = Instant::now() + Duration::from_secs(20);
        while !std::fs::read_to_string(&told).is_ok_and(|t| t.contains("session/prompt")) {
            let state = || self.of(key, |s| (s.agent, s.status(), s.queue.len(), s.queued.len(), s.t.items.iter().rev().take(2).cloned().collect::<Vec<_>>()));
            assert!(Instant::now() < end, "never told: {:?} {:?}", state(), std::fs::read_to_string(&told));
            std::thread::sleep(Duration::from_millis(10));
        }
        until("the turn ended", || !self.of(key, |s| s.turn_active()));
        read(&told)
    }
}

fn going(to: &Look, whole: Option<bool>) -> Going {
    Going { by: "the window".into(), to: to.clone(), project: to.projects.first().cloned().unwrap_or_default(), profile: None, whole }
}

/// The window: it takes the package from one to the other.
fn carry(from: &Computer, to: &Computer, left: &Left) -> Bring {
    let at = to.place().inbox(&left.id);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::copy(from.place().outbox(&left.id), at).unwrap();
    Bring { id: left.id.clone(), sealed: left.sealed.clone(), project: to.project(), profile: None, words: false }
}

/// What is not committed: one changed, one new, one deleted, one that git ignores and one it ignores though it was added.
fn works(dir: &Path) {
    git(dir, &["switch", "-q", "-c", "paint/door"]);
    put(&dir.join("door.txt"), "primer\n");
    git(dir, &["commit", "-q", "-am", "the primer"]);
    put(&dir.join("door.txt"), "blue\n");
    put(&dir.join("rooms/hall.txt"), "new\n");
    std::fs::remove_file(dir.join("window.txt")).unwrap();
    put(&dir.join(".env"), "a secret");
    put(&dir.join("build/out.o"), "built");
}

fn has_the_work(dir: &Path) {
    assert_eq!(read(&dir.join("door.txt")), "blue\n");
    assert_eq!(read(&dir.join("rooms/hall.txt")), "new\n");
    assert!(!dir.join("window.txt").exists());
    assert!(!dir.join(".env").exists() && !dir.join("build").exists(), "what git ignores never goes");
    assert_eq!(git(dir, &["log", "-1", "--format=%s"]), "the primer", "what was not committed is not");
    let mut changed: Vec<String> = git(dir, &["status", "--porcelain", "-uall"]).lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    changed.sort();
    assert_eq!(changed, ["?? rooms/hall.txt", "D window.txt", "M door.txt"]);
    assert_eq!(git(dir, &["diff", "--cached", "--name-only"]), "", "and not staged");
}

fn answers(c: &Computer, key: &str) -> bool {
    let key = key.to_string();
    c.host(move |h| h.sessions.iter().find(|s| s.key == key).is_some_and(|s| s.can_send() && h.connect_allowed(s.id)))
}

#[test]
fn a_conversation_goes_whole_and_comes_back() {
    let _one = one();
    for agent in ENGINES {
        let (a, b) = (Computer::new(&format!("goes-a-{}", agent.code())), Computer::new(&format!("goes-b-{}", agent.code())));
        works(&a.project());
        let key = a.talks(agent, &a.project());
        let (there, here) = (b.main_folder(), a.main_folder());

        let left = a.leaves(&key, &b.looks()).unwrap();
        assert!(left.whole, "{agent:?}");
        assert_eq!(left.stays, [".env", "build/"], "what stays is said by name");
        assert_eq!(a.lock(&key), Some(Lock::Leaving));
        assert_eq!(a.packages(), [format!("{}.out", left.id)]);

        let bring = carry(&a, &b, &left);
        let receipt = b.receives(&bring).unwrap();
        assert_ne!(receipt.key, key, "a new key");
        assert_eq!(b.lock(&receipt.key), Some(Lock::Waiting));
        assert!(!answers(&a, &key) && !answers(&b, &receipt.key), "nobody answers in between");
        assert!(b.packages().is_empty());
        assert_eq!(b.receives(&bring).unwrap(), receipt, "asked again, the same");
        assert_eq!(block_on(moving::open(&b.h(), &left.id, "not the proof")), Err(Refused::Proof));

        let proof = block_on(moving::close(&a.h(), &left.id, &receipt)).unwrap();
        assert_eq!(a.lock(&key), Some(Lock::Moved));
        assert_eq!(block_on(moving::close(&a.h(), &left.id, &receipt)).unwrap(), proof);
        assert!(a.packages().is_empty());
        assert!(!a.refs().contains("refs/moe/moves"), "{}", a.refs());
        block_on(moving::open(&b.h(), &left.id, &proof)).unwrap();
        block_on(moving::open(&b.h(), &left.id, &proof)).unwrap();
        block_on(moving::settled(&a.h(), &left.id)).unwrap();
        assert!(answers(&b, &receipt.key) && !answers(&a, &key));
        assert!(matches!(block_on(moving::give_up(&a.h(), &left.id)), Err(Refused::State(_))));
        assert!(!b.refs().contains("refs/moe/moves"), "{}", b.refs());

        // All of it is there, and nothing of the person's was touched.
        let cwd = b.of(&receipt.key, |s| s.cwd.clone());
        has_the_work(&cwd);
        assert_eq!(git(&cwd, &["symbolic-ref", "--short", "HEAD"]), "paint/door");
        assert_eq!((b.main_folder(), a.main_folder()), (there, here));
        let (items, title, model, mode, files) = b.of(&receipt.key, |s| {
            let Some(Item::User { images, files, .. }) = s.t.items.get(0) else { panic!("the first is the person's") };
            (s.t.items.len(), s.title.clone(), s.model.clone(), s.perm_mode.clone(), (images[0].sha256().to_string(), files[0].path.clone()))
        });
        assert_eq!((items, title.as_str(), model.as_deref(), mode.as_str()), (121, "The door", (agent != AgentKind::Agy).then_some("the-model"), "acceptEdits"));
        assert_eq!(read(Path::new(&files.1)), "the plan of the house");
        assert!(files.1.contains(&receipt.key) && Path::new(&files.1).starts_with(b.root()));
        assert_eq!(store::read("test", |db| db.get_blob(&files.0)).flatten().unwrap(), b"a picture of the door");
        let file = b.engine_file(agent, &cwd);
        if agent == AgentKind::Agy {
            let said: String = rusqlite::Connection::open(&file).unwrap().query_row("SELECT t FROM said", [], |r| r.get(0)).unwrap();
            assert_eq!(said, "the door is blue");
        } else {
            assert_eq!(read(&file), read(&a.engine_file(agent, &a.project())));
        }
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&file.metadata().unwrap().permissions()) & 0o777, 0o600);

        // Its engine takes the same conversation up, in the new folder, and is told once where it is.
        let told = b.says(&receipt.key, "And the window?");
        assert!(told.contains(TOKEN) && told.contains(cwd.to_str().unwrap()), "{agent:?}: {told}");
        assert!(told.contains("came from another computer") && told.contains("`.env`"), "{told}");
        assert!(!told.contains("a secret"));
        assert!(!b.says(&receipt.key, "And the roof?").contains("came from another computer"), "once");

        // And back, as another move, to another key.
        put(&cwd.join("door.txt"), "green\n");
        let back = b.leaves(&receipt.key, &a.looks()).unwrap();
        let mut bring = carry(&b, &a, &back);
        let home = match a.receives(&bring) {
            // The file it left with is still in the place of these two, and is not written over.
            Err(Refused::EngineFileThere) if agent != AgentKind::Claude => {
                bring.words = true;
                a.receives(&bring).unwrap()
            }
            r => {
                assert_eq!(agent, AgentKind::Claude);
                r.unwrap()
            }
        };
        let proof = block_on(moving::close(&b.h(), &back.id, &home)).unwrap();
        block_on(moving::open(&a.h(), &back.id, &proof)).unwrap();
        assert!(answers(&a, &home.key) && !answers(&a, &key) && !answers(&b, &receipt.key));
        let cwd = a.of(&home.key, |s| s.cwd.clone());
        assert_eq!(read(&cwd.join("door.txt")), "green\n");
        // The branch is taken by the folder it left from.
        assert!(git(&cwd, &["symbolic-ref", "--short", "HEAD"]).starts_with("paint/door-moe-"));
        let told = a.says(&home.key, "Here again");
        assert_eq!(told.contains("Session migrated from"), agent != AgentKind::Claude, "the summary goes when the engine cannot take it up");
    }
}

/// Moe falls at every step of both sides, opens again, and the move comes to its end. At no moment do two answer.
#[test]
fn a_fall_at_any_step_leaves_it_to_be_finished() {
    let _one = one();
    for (side, at) in [("a", "held"), ("a", "code"), ("a", "sealed"), ("a", "packed"), ("b", "arriving"), ("b", "fetched"), ("b", "laid"), ("b", "remembered"), ("b", "uploaded"), ("b", "kept"), ("a", "closed"), ("b", "open")] {
        let (mut a, mut b) = (Computer::new(&format!("fall-a-{at}")), Computer::new(&format!("fall-b-{at}")));
        works(&a.project());
        let key = a.talks(AgentKind::Claude, &a.project());
        let there = b.main_folder();
        let look = b.looks();
        let both = |a: &Computer, b: &Computer| {
            let here = answers(a, &key);
            let other = b.host(|h| h.sessions.iter().any(|s| s.can_send()));
            assert!(!(here && other), "{at}: two answer");
            (here, other)
        };
        if side == "a" { a.falls_at(Some(at)) } else { b.falls_at(Some(at)) }
        let mut fell = 0;

        let left = match a.leaves(&key, &look) {
            Err(Refused::Fell) => {
                fell += 1;
                a.falls = None;
                a.opens();
                assert_eq!(a.lock(&key), Some(Lock::Leaving), "{at}");
                assert_eq!(both(&a, &b), (false, false));
                let id = a.moves()[0].id.clone();
                let left = block_on(moving::pack_again(&a.h(), &id)).unwrap_or_else(|e| panic!("{at}: {e}"));
                assert!(left.whole);
                assert_eq!(left.stays, [".env", "build/"]);
                assert_eq!(block_on(moving::pack_again(&a.h(), &id)).unwrap(), left, "{at}: the same answer");
                left
            }
            r => r.unwrap(),
        };
        let bring = carry(&a, &b, &left);
        let receipt = match b.receives(&bring) {
            Err(Refused::Fell) => {
                fell += 1;
                b.falls = None;
                b.opens();
                assert_eq!(both(&a, &b), (false, false));
                b.receives(&bring).unwrap_or_else(|e| panic!("{at}: {e}"))
            }
            r => r.unwrap(),
        };
        assert_eq!(both(&a, &b), (false, false));
        let proof = match block_on(moving::close(&a.h(), &left.id, &receipt)) {
            Err(Refused::Fell) => {
                fell += 1;
                a.falls = None;
                a.opens();
                assert_eq!(a.lock(&key), Some(Lock::Moved));
                assert_eq!(both(&a, &b), (false, false));
                block_on(moving::close(&a.h(), &left.id, &receipt)).unwrap()
            }
            r => r.unwrap(),
        };
        if let Err(e) = block_on(moving::open(&b.h(), &left.id, &proof)) {
            assert_eq!(e, Refused::Fell);
            fell += 1;
            b.falls = None;
            b.opens();
            block_on(moving::open(&b.h(), &left.id, &proof)).unwrap();
        }
        assert_eq!(fell, 1, "{at} is a step of it");
        assert_eq!(both(&a, &b), (false, true));
        // And after one more start of each, with nothing left on the disk.
        a.opens();
        b.opens();
        assert_eq!(both(&a, &b), (false, true));
        assert_eq!(b.host(|h| h.sessions.len()), 1, "{at}: once");
        has_the_work(&b.of(&receipt.key, |s| s.cwd.clone()));
        assert_eq!(b.main_folder(), there);
        for c in [&a, &b] {
            until("nothing is left", || c.packages().is_empty() && !c.refs().contains("refs/moe/moves"));
        }
        assert_eq!(git(&b.project(), &["worktree", "list", "--porcelain"]).matches("worktree ").count(), 2, "{at}: one copy");
        assert!(b.says(&receipt.key, "And now?").contains("came from another computer"), "{at}: told after a start too");
    }
}

/// Giving up before the end, from wherever it is, and also when Moe falls while it does.
#[test]
fn giving_up_leaves_both_as_they_were() {
    let _one = one();
    for at in ["held", "packed", "laid", "kept", "waiting", "undone", "dropped"] {
        let (mut a, mut b) = (Computer::new(&format!("up-a-{at}")), Computer::new(&format!("up-b-{at}")));
        works(&a.project());
        let key = a.talks(AgentKind::Claude, &a.project());
        let (here, there, refs, branches) = (a.main_folder(), b.main_folder(), b.refs(), a.refs());
        let remembered = read(&a.engine_file(AgentKind::Claude, &a.project()));
        let look = b.looks();
        if matches!(at, "held" | "packed" | "undone") { a.falls_at(Some(at)) } else { b.falls_at(Some(at)) }
        let left = a.leaves(&key, &look);
        if matches!(at, "held" | "packed") {
            assert_eq!(left, Err(Refused::Fell));
        }
        let id = store::read("test", |db| db.moves()).unwrap()[0].id.clone();
        if let Ok(left) = &left {
            let r = b.receives(&carry(&a, &b, left));
            assert_eq!(r.is_ok(), matches!(at, "waiting" | "undone" | "dropped"), "{at}: {r:?}");
            assert!(matches!(block_on(moving::give_up_there(&b.h(), &id, "not the proof")), Err(Refused::Proof) | Ok(None)));
        }
        for c in [&mut a, &mut b] {
            if !matches!(at, "undone" | "dropped") {
                c.falls = None;
            }
            c.opens();
        }
        let proof = match block_on(moving::give_up(&a.h(), &id)) {
            Err(Refused::Fell) => {
                a.falls = None;
                a.opens();
                block_on(moving::give_up(&a.h(), &id)).unwrap()
            }
            r => r.unwrap(),
        };
        assert!(answers(&a, &key), "{at}");
        if let Err(e) = block_on(moving::give_up_there(&b.h(), &id, &proof)) {
            assert_eq!(e, Refused::Fell);
            b.falls = None;
            b.opens();
            assert_eq!(block_on(moving::give_up_there(&b.h(), &id, &proof)), Ok(None));
        }
        assert_eq!((a.main_folder(), b.main_folder()), (here, there), "{at}");
        assert_eq!(read(&a.engine_file(AgentKind::Claude, &a.project())), remembered);
        assert_eq!(a.of(&key, |s| (s.t.items.len(), s.t.resume.clone())), (121, Some(TOKEN.into())));
        until("nothing is left", || a.packages().is_empty() && b.packages().is_empty() && b.refs() == refs && a.refs() == branches);
        assert!(b.host(|h| h.sessions.is_empty()), "{at}");
        assert_eq!(git(&b.project(), &["worktree", "list", "--porcelain"]).matches("worktree ").count(), 1, "{at}");
        assert!(!b.root().join("claude/projects").read_dir().is_ok_and(|mut d| d.next().is_some()), "{at}: the file of the engine is gone");
        assert!(!b.root().join("moe/uploads").read_dir().is_ok_and(|mut d| d.next().is_some()), "{at}: the uploaded files are gone");
        assert!(a.says(&key, "So it stays").contains(TOKEN), "{at}: it goes on here");
        // It may go later, as another move.
        a.falls_at(None);
        assert!(a.leaves(&key, &b.looks()).is_ok(), "{at}");
    }
}

#[test]
fn a_copy_somebody_changed_stays_when_the_move_is_given_up() {
    let _one = one();
    let (a, b) = (Computer::new("changed-a"), Computer::new("changed-b"));
    works(&a.project());
    let key = a.talks(AgentKind::Claude, &a.project());
    let left = a.leaves(&key, &b.looks()).unwrap();
    let receipt = b.receives(&carry(&a, &b, &left)).unwrap();
    let cwd = b.of(&receipt.key, |s| s.cwd.clone());
    // Ignored by git, and still somebody's.
    put(&cwd.join(".env"), "of this computer");
    let proof = block_on(moving::give_up(&a.h(), &left.id)).unwrap();
    assert_eq!(block_on(moving::give_up_there(&b.h(), &left.id, &proof)), Ok(Some(cwd.clone())));
    assert_eq!(read(&cwd.join(".env")), "of this computer");
    assert_eq!(read(&cwd.join("door.txt")), "blue\n");
    assert!(b.host(|h| h.sessions.is_empty()));
}

#[test]
fn two_that_ask_at_once_begin_one_move() {
    let _one = one();
    let (a, b) = (Computer::new("two-a"), Computer::new("two-b"));
    let key = a.talks(AgentKind::Claude, &a.project());
    let (look, sid) = (b.looks(), a.sid(&key));
    let h = a.h();
    let (x, y) = block_on(smol::future::zip(moving::leave(&h, sid, going(&look, None)), moving::leave(&h, sid, going(&look, None))));
    let (left, no) = if x.is_ok() { (x, y) } else { (y, x) };
    let left = left.unwrap();
    assert_eq!(no, Err(Refused::Already));
    assert_eq!(store::read("test", |db| db.moves()).unwrap().len(), 1);
    assert_eq!(a.lock(&key), Some(Lock::Leaving));
    // And two that bring the same package.
    let bring = carry(&a, &b, &left);
    let h = b.h();
    let (x, y) = block_on(smol::future::zip(moving::receive(&h, bring.clone()), moving::receive(&h, bring)));
    assert!(x.is_ok() && matches!(y, Err(Refused::Busy)) || y.is_ok() && matches!(x, Err(Refused::Busy)), "{x:?} {y:?}");
    assert_eq!(b.host(|h| h.sessions.len()), 1);
    // Closing and giving up at once: one holds, and the other says so.
    let receipt = x.or(y).unwrap();
    let h = a.h();
    let (closed, undone) = block_on(smol::future::zip(moving::close(&h, &left.id, &receipt), moving::give_up(&h, &left.id)));
    assert!(closed.is_ok() != undone.is_ok(), "{closed:?} {undone:?}");
}

/// Changes the list of a package and makes its sizes and sha256 right again, as somebody who means harm would.
fn forge(at: &Path, change: impl FnOnce(&mut Value)) -> moving::Sealed {
    let all = std::fs::read(at).unwrap();
    let len = usize::try_from(u64::from_le_bytes(all[8..16].try_into().unwrap())).unwrap();
    let mut list: Value = serde_json::from_slice(&all[16..16 + len]).unwrap();
    change(&mut list);
    let list = serde_json::to_vec(&list).unwrap();
    let all = [&all[..8], &(list.len() as u64).to_le_bytes(), &list, &all[16 + len..]].concat();
    std::fs::write(at, &all).unwrap();
    moving::Sealed { size: all.len() as u64, sha256: Sha256::digest(&all).iter().map(|b| format!("{b:02x}")).collect() }
}

#[test]
fn a_package_that_is_not_what_it_says_writes_nothing() {
    let _one = one();
    let (a, b) = (Computer::new("forged-a"), Computer::new("forged-b"));
    works(&a.project());
    let key = a.talks(AgentKind::Codex, &a.project());
    let left = a.leaves(&key, &b.looks()).unwrap();
    let good = carry(&a, &b, &left);
    let at = b.place().inbox(&left.id);
    let (bytes, there, refs) = (std::fs::read(&at).unwrap(), b.main_folder(), b.refs());
    let nothing = |what: &str| {
        assert_eq!((b.main_folder(), b.refs()), (there.clone(), refs.clone()), "{what}");
        assert!(b.host(|h| h.sessions.is_empty()), "{what}");
        assert!(store::read("test", |db| db.moves()).unwrap().is_empty(), "{what}");
        assert_eq!(b.packages(), [format!("{}.in", left.id)], "{what}: the package stays, to be brought again");
        assert!(!b.root().join("codex").exists() && !b.root().join("outside").exists(), "{what}");
        assert_eq!(git(&b.project(), &["worktree", "list", "--porcelain"]).matches("worktree ").count(), 1, "{what}");
    };
    std::fs::write(&at, &bytes[..bytes.len() / 2]).unwrap();
    assert!(matches!(b.receives(&good), Err(Refused::Package(_))));
    nothing("cut");
    let mut other = bytes.clone();
    other[bytes.len() / 2] ^= 1;
    std::fs::write(&at, other).unwrap();
    assert!(matches!(b.receives(&good), Err(Refused::Package(_))));
    nothing("changed");

    type Change = Box<dyn FnOnce(&mut Value)>;
    fn part(list: &mut Value, kind: &str) -> usize {
        list["parts"].as_array().unwrap().iter().position(|p| p["kind"] == kind).unwrap()
    }
    let named = |kind: &'static str, name: &'static str| -> Change {
        Box::new(move |l| {
            let i = part(l, kind);
            l["parts"][i]["name"] = json!(name);
        })
    };
    let about = |what: &'static str, v: Value| -> Change { Box::new(move |l| l["about"][what] = v) };
    let code = |what: &'static str, v: Value| -> Change { Box::new(move |l| l["about"]["code"][what] = v) };
    let changes: Vec<(&str, Change)> = vec![
        ("an uploaded file that climbs", named("upload", "../../../outside")),
        ("an uploaded file of the disk", named("upload", "/tmp/outside")),
        ("a file of the engine that climbs", named("engine", "../../outside")),
        ("a file of the engine of another day", named("engine", "2026/12/../outside/rollout-1-x.jsonl")),
        ("an engine id that is a path", about("token", json!("../../outside"))),
        ("the id of another conversation", about("token", json!("ffffffff-1111-4222-8333-944445555666"))),
        ("an engine nobody has", about("engine", json!("outside"))),
        ("a folder that climbs", code("inside", json!("../../outside"))),
        ("a folder of the disk", code("inside", json!("/tmp/outside"))),
        ("the folder of git", code("inside", json!(".git/hooks"))),
        ("a commit that is an option", code("commit", json!("--output=outside"))),
        ("the commit of another", code("commit", json!("1".repeat(40)))),
        ("another tree", code("tree", json!("2".repeat(40)))),
        ("another move", about("id", json!("3".repeat(32)))),
    ];
    for (what, change) in changes {
        std::fs::write(&at, &bytes).unwrap();
        let bad = Bring { sealed: forge(&at, change), ..good.clone() };
        let r = b.receives(&bad);
        assert!(matches!(r, Err(Refused::Package(_))), "{what}: {r:?}");
        nothing(what);
    }
    std::fs::write(&at, &bytes).unwrap();
    let other = Bring { sealed: forge(&at, about("to", json!("4".repeat(32)))), ..good.clone() };
    assert_eq!(b.receives(&other), Err(Refused::NotForHere));
    std::fs::write(&at, &bytes).unwrap();
    let other = Bring { sealed: forge(&at, about("repository", json!("example.com/people/garden"))), ..good.clone() };
    assert_eq!(b.receives(&other), Err(Refused::OtherRepository));
    for id in ["../../outside", "", "x", &"A".repeat(32)] {
        assert_eq!(b.receives(&Bring { id: id.into(), ..good.clone() }), Err(Refused::Unknown));
    }
    // A branch with the name of an option gets a name of Moe's.
    std::fs::write(&at, &bytes).unwrap();
    let odd = Bring { sealed: forge(&at, code("branch", json!("--force"))), ..good };
    let receipt = b.receives(&odd).unwrap();
    assert!(git(&b.of(&receipt.key, |s| s.cwd.clone()), &["symbolic-ref", "--short", "HEAD"]).starts_with("moe-move-"));
}

#[test]
fn with_no_room_on_the_disk_nothing_is_written() {
    let _one = one();
    let (a, mut b) = (Computer::new("room-a"), Computer::new("room-b"));
    works(&a.project());
    let key = a.talks(AgentKind::Claude, &a.project());
    let left = a.leaves(&key, &b.looks()).unwrap();
    let bring = carry(&a, &b, &left);
    b.free = 1000;
    b.same_place();
    assert!(matches!(b.receives(&bring), Err(Refused::NoRoom { free: 1000, needs }) if needs > 1000));
    assert!(b.host(|h| h.sessions.is_empty()) && store::read("test", |db| db.moves()).unwrap().is_empty());
    assert_eq!(a.lock(&key), Some(Lock::Leaving));
    b.free = u64::MAX;
    b.same_place();
    b.receives(&bring).unwrap();
}

#[test]
fn what_git_ignores_stays_and_is_said_by_name() {
    let _one = one();
    let (a, b) = (Computer::new("ignored-a"), Computer::new("ignored-b"));
    let p = a.project();
    works(&p);
    put(&p.join("rooms/.env"), "another secret");
    put(&p.join("forced/.env"), "added by force");
    git(&p, &["add", "-f", "forced/.env"]);
    std::fs::create_dir_all(p.join("garden")).unwrap();
    git(&p.join("garden"), &["init", "-q"]);
    put(&p.join("garden/tree.txt"), "tall");
    for args in [vec!["add", "-A"], vec!["-c", "user.name=x", "-c", "user.email=x@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "a tree"]] {
        git(&p.join("garden"), &args);
    }
    let key = a.talks(AgentKind::Claude, &p.join("rooms"));
    let (refs, objects) = (a.refs(), git(&p, &["count-objects"]));
    let asked = block_on(moving::ask(&a.h(), a.sid(&key))).unwrap();
    assert!(asked.bytes > 1000, "{}", asked.bytes);
    assert_eq!((a.lock(&key), a.refs(), git(&p, &["count-objects"]), a.moves().len(), a.packages().len()), (None, refs, objects, 0, 0), "asking changes nothing");
    let left = a.leaves(&key, &b.looks()).unwrap();
    assert_eq!(asked.stays, left.stays, "said before it goes");
    assert_eq!(left.stays, [".env", "build/", "forced/.env", "garden/", "rooms/.env"]);
    let all = std::fs::read(&left.package).unwrap();
    for secret in ["another secret", "a secret", "added by force"] {
        assert!(!all.windows(secret.len()).any(|w| w == secret.as_bytes()), "{secret}");
    }
    let receipt = b.receives(&carry(&a, &b, &left)).unwrap();
    let cwd = b.of(&receipt.key, |s| s.cwd.clone());
    assert!(cwd.ends_with("rooms"), "the folder it was in");
    let top = cwd.parent().unwrap();
    assert!(!top.join("forced").exists() && !top.join("garden/tree.txt").exists() && !cwd.join(".env").exists());
    assert_eq!(read(&cwd.join("hall.txt")), "new\n");
}

/// The usual way to take a secret out of git, before the commit that says so.
#[test]
fn a_secret_just_taken_out_of_git_stays() {
    let _one = one();
    let (a, b) = (Computer::new("secret-a"), Computer::new("secret-b"));
    let p = a.project();
    put(&p.join("keys/house.key"), "of an example");
    git(&p, &["add", "-A"]);
    git(&p, &["commit", "-q", "-m", "a key"]);
    put(&p.join("keys/house.key"), "the real key");
    git(&p, &["rm", "-q", "-r", "--cached", "keys"]);
    put(&p.join(".gitignore"), ".env\nbuild/\nkeys/\n");
    let key = a.talks(AgentKind::Claude, &p);
    let asked = block_on(moving::ask(&a.h(), a.sid(&key))).unwrap();
    let left = a.leaves(&key, &b.looks()).unwrap();
    assert_eq!((asked.stays, &left.stays), (vec!["keys/".to_string()], &vec!["keys/".to_string()]));
    let receipt = b.receives(&carry(&a, &b, &left)).unwrap();
    let cwd = b.of(&receipt.key, |s| s.cwd.clone());
    assert!(!cwd.join("keys").exists());
    assert_eq!(read(&cwd.join(".gitignore")), ".env\nbuild/\nkeys/\n");
    let blob = git(&p, &["hash-object", "keys/house.key"]);
    for c in [&a, &b] {
        let has = Command::new("git").arg("-C").arg(c.project()).args(["cat-file", "-e", &blob]).output().unwrap();
        assert!(!has.status.success(), "git never kept it");
    }
}

#[test]
fn two_of_one_folder_arrive_each_on_its_branch() {
    let _one = one();
    let (a, mut b) = (Computer::new("pair-a"), Computer::new("pair-b"));
    works(&a.project());
    let keys = [a.talks(AgentKind::Claude, &a.project()), a.talks(AgentKind::Claude, &a.project()), a.talks(AgentKind::Claude, &a.project())];
    let look = b.looks();
    let bring = keys.map(|k| carry(&a, &b, &a.leaves(&k, &look).unwrap()));
    // One falls before it has its branch, and two others arrive at once.
    b.falls_at(Some("fetched"));
    assert_eq!(b.receives(&bring[0]), Err(Refused::Fell));
    b.falls = None;
    b.opens();
    let h = b.h();
    let (x, y) = block_on(smol::future::zip(moving::receive(&h, bring[1].clone()), moving::receive(&h, bring[2].clone())));
    let mut on = vec![];
    for r in [x.unwrap(), y.unwrap(), b.receives(&bring[0]).unwrap()] {
        let cwd = b.of(&r.key, |s| s.cwd.clone());
        has_the_work(&cwd);
        on.push(git(&cwd, &["symbolic-ref", "--short", "HEAD"]));
    }
    assert!(on.contains(&"paint/door".to_string()), "{on:?}");
    on.sort();
    on.dedup();
    assert_eq!(on.len(), 3, "{on:?}");
}

/// What was said on the other computer, and after it came back, is in what goes the next time.
#[test]
fn one_that_went_and_came_back_goes_again_with_the_last_it_said() {
    let _one = one();
    let (a, b) = (Computer::new("again-a"), Computer::new("again-b"));
    let goes = |from: &Computer, to: &Computer, key: &str| {
        let left = from.leaves(key, &to.looks()).unwrap();
        let receipt = to.receives(&carry(from, to, &left)).unwrap();
        let proof = block_on(moving::close(&from.h(), &left.id, &receipt)).unwrap();
        block_on(moving::open(&to.h(), &left.id, &proof)).unwrap();
        let file = to.engine_file(AgentKind::Claude, &to.of(&receipt.key, |s| s.cwd.clone()));
        (receipt.key, file)
    };
    let says = |file: &Path, what: &str| put(file, &format!("{}{{\"sessionId\":\"{TOKEN}\",\"said\":\"{what}\"}}\n", read(file)));
    let key = a.talks(AgentKind::Claude, &a.project());
    let (key, file) = goes(&a, &b, &key);
    says(&file, "green there");
    let (key, file) = goes(&b, &a, &key);
    says(&file, "and white here");
    // The one it left with is the last that somebody wrote in.
    let first = a.engine_file(AgentKind::Claude, &a.project());
    std::thread::sleep(Duration::from_millis(20));
    put(&first, &read(&first));
    let (_, file) = goes(&a, &b, &key);
    let all = read(&file);
    assert!(all.contains("green there") && all.contains("and white here"), "{all}");
}

/// Codex has one place for a conversation: an older move does not delete what a newer one put there.
#[test]
fn giving_up_again_does_not_touch_the_move_that_came_after() {
    let _one = one();
    let (a, mut b) = (Computer::new("twice-a"), Computer::new("twice-b"));
    let key = a.talks(AgentKind::Codex, &a.project());
    let gives_up = |b: &Computer, id: &str| {
        let proof = block_on(moving::give_up(&a.h(), id)).unwrap();
        assert_eq!(block_on(moving::give_up_there(&b.h(), id, &proof)), Ok(None));
    };
    let first = a.leaves(&key, &b.looks()).unwrap();
    b.receives(&carry(&a, &b, &first)).unwrap();
    gives_up(&b, &first.id);
    // Another fell before it put the file.
    let second = a.leaves(&key, &b.looks()).unwrap();
    b.falls_at(Some("laid"));
    assert_eq!(b.receives(&carry(&a, &b, &second)), Err(Refused::Fell));
    b.falls = None;
    b.opens();
    block_on(moving::give_up(&a.h(), &second.id)).unwrap();
    let third = a.leaves(&key, &b.looks()).unwrap();
    b.receives(&carry(&a, &b, &third)).unwrap();
    let file = b.engine_file(AgentKind::Codex, &b.project());
    assert!(file.is_file());
    gives_up(&b, &first.id);
    gives_up(&b, &second.id);
    assert!(file.is_file(), "it is of the third");
    gives_up(&b, &third.id);
    assert!(!file.exists());
}

/// The repository of the destination is behind, ahead, or has nothing in common but its address.
#[test]
fn the_code_arrives_whatever_the_other_repository_has() {
    let _one = one();
    for with in ["behind", "ahead", "a branch of the same name", "nothing of it", "a hook"] {
        let (a, b) = (Computer::new("apart-a"), Computer::new("apart-b"));
        let p = b.project();
        works(&a.project());
        match with {
            "ahead" => {
                put(&p.join("roof.txt"), "flat\n");
                git(&p, &["add", "-A"]);
                git(&p, &["commit", "-q", "-m", "a roof"]);
            }
            "a branch of the same name" => {
                git(&p, &["switch", "-q", "-c", "paint/door"]);
                put(&p.join("door.txt"), "yellow\n");
                git(&p, &["commit", "-q", "-am", "another door"]);
            }
            "nothing of it" => {
                git(&p, &["switch", "-q", "--orphan", "other"]);
                put(&p.join("door.txt"), "none\n");
                git(&p, &["add", "-A"]);
                git(&p, &["commit", "-q", "-m", "another house"]);
                git(&p, &["branch", "-q", "-D", "main"]);
            }
            "a hook" => {
                for hook in ["post-checkout", "reference-transaction", "post-index-change"] {
                    let at = p.join(".git/hooks").join(hook);
                    put(&at, "#!/bin/sh\necho ran >> \"$(git rev-parse --git-common-dir)/../../ran.txt\"\n");
                    std::fs::set_permissions(&at, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
                }
            }
            _ => {}
        }
        let (there, branches) = (b.main_folder(), git(&p, &["for-each-ref", "refs/heads"]));
        let key = a.talks(AgentKind::Claude, &a.project());
        let left = a.leaves(&key, &b.looks()).unwrap();
        let bring = carry(&a, &b, &left);
        // What ran for the git of this test does not count.
        let _ = std::fs::remove_file(b.root().join("ran.txt"));
        let receipt = b.receives(&bring).unwrap_or_else(|e| panic!("{with}: {e}"));
        assert!(!b.root().join("ran.txt").exists(), "a hook of the project ran");
        let cwd = b.of(&receipt.key, |s| s.cwd.clone());
        has_the_work(&cwd);
        let on = git(&cwd, &["symbolic-ref", "--short", "HEAD"]);
        assert_eq!(on.starts_with("paint/door-moe-"), with == "a branch of the same name", "{with}: {on}");
        assert_eq!(b.main_folder(), there, "{with}");
        for was in branches.lines() {
            assert!(git(&p, &["for-each-ref", "refs/heads"]).contains(was), "{with}: {was}");
        }
    }
}

/// Where the project keeps its hooks in a folder of the repository, the package brings them.
#[test]
fn a_hook_that_comes_in_the_package_does_not_run() {
    let _one = one();
    let (a, b) = (Computer::new("hooks-a"), Computer::new("hooks-b"));
    let ran = b.root().join("ran.txt");
    for hook in ["post-checkout", "reference-transaction", "post-index-change"] {
        let at = a.project().join("hooks").join(hook);
        put(&at, &format!("#!/bin/sh\necho \"$0 $*\" >> '{}'\n", ran.display()));
        std::fs::set_permissions(&at, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }
    git(&b.project(), &["config", "core.hooksPath", "hooks"]);
    let key = a.talks(AgentKind::Claude, &a.project());
    let left = a.leaves(&key, &b.looks()).unwrap();
    let receipt = b.receives(&carry(&a, &b, &left)).unwrap();
    assert!(b.of(&receipt.key, |s| s.cwd.clone()).join("hooks/post-checkout").is_file());
    let proof = block_on(moving::give_up(&a.h(), &left.id)).unwrap();
    assert_eq!(block_on(moving::give_up_there(&b.h(), &left.id, &proof)), Ok(None));
    assert!(!ran.exists(), "{}", read(&ran));
}

/// Two copies of the project on the other computer, and the person picks the one that is behind.
#[test]
fn it_goes_to_any_copy_of_the_project_that_is_offered() {
    let _one = one();
    for ahead_first in [true, false] {
        let (a, b) = (Computer::new("copies-a"), Computer::new("copies-b"));
        let (p, second) = (b.project(), b.root().join("second"));
        git(&b.root(), &["clone", "-q", p.to_str().unwrap(), "second"]);
        git(&second, &["remote", "set-url", "origin", "https://example.com/people/house.git"]);
        // What the origin stands on is in the first copy alone.
        works(&a.project());
        git(&p, &["fetch", "-q", a.project().to_str().unwrap(), "paint/door:refs/heads/seen"]);
        // And loose in the second, where no branch leads to it.
        git(&second, &["fetch", "-q", "--no-write-fetch-head", p.to_str().unwrap(), "seen"]);
        let all = if ahead_first { vec![p.clone(), second.clone()] } else { vec![second.clone(), p.clone()] };
        let offered = all.clone();
        b.host(move |h| h.projects = all);
        let look = b.looks();
        assert_eq!(look.projects, offered);
        assert_eq!(look.commits, [git(&second, &["rev-parse", "HEAD"])], "what both have, and no more");
        for project in [second, p] {
            let key = a.talks(AgentKind::Claude, &a.project());
            let left = a.leaves(&key, &look).unwrap();
            let receipt = b.receives(&Bring { project, ..carry(&a, &b, &left) }).unwrap();
            has_the_work(&b.of(&receipt.key, |s| s.cwd.clone()));
        }
    }
}

#[test]
fn a_repository_with_no_commit_inside_the_project_stays() {
    let _one = one();
    let (a, b) = (Computer::new("empty-a"), Computer::new("empty-b"));
    let p = a.project();
    works(&p);
    for name in ["experiments", "odd [name]*"] {
        put(&p.join(name).join("try.txt"), "a try");
        git(&p.join(name), &["init", "-q"]);
    }
    let key = a.talks(AgentKind::Claude, &p);
    let asked = block_on(moving::ask(&a.h(), a.sid(&key))).unwrap();
    assert_eq!(asked.stays, [".env", "build/", "experiments/", "odd [name]*/"]);
    let left = a.leaves(&key, &b.looks()).unwrap();
    assert_eq!(left.stays, asked.stays);
    let receipt = b.receives(&carry(&a, &b, &left)).unwrap();
    let cwd = b.of(&receipt.key, |s| s.cwd.clone());
    has_the_work(&cwd);
    assert!(!cwd.join("experiments").exists());
    assert_eq!(read(&p.join("experiments/try.txt")), "a try");
}

/// The commits it said it had went away before the package came.
#[test]
fn code_that_stands_on_what_is_not_there_is_refused() {
    let _one = one();
    let (a, b, c) = (Computer::new("gone-a"), Computer::new("gone-b"), Computer::new("gone-c"));
    works(&a.project());
    let p = b.project();
    git(&p, &["switch", "-q", "--orphan", "other"]);
    put(&p.join("x.txt"), "x\n");
    git(&p, &["add", "-A"]);
    git(&p, &["commit", "-q", "-m", "x"]);
    git(&p, &["branch", "-q", "-D", "main"]);
    git(&p, &["reflog", "expire", "--expire=now", "--all"]);
    git(&p, &["gc", "-q", "--prune=now"]);
    let key = a.talks(AgentKind::Claude, &a.project());
    let look = Look { commits: c.looks().commits, ..b.looks() };
    let left = a.leaves(&key, &look).unwrap();
    let r = b.receives(&carry(&a, &b, &left));
    assert!(matches!(r, Err(Refused::Git(_))), "{r:?}");
    assert!(b.host(|h| h.sessions.is_empty()) && store::read("test", |db| db.moves()).unwrap().is_empty());
}

#[test]
fn one_at_work_waits_and_says_for_what() {
    let _one = one();
    let (a, b) = (Computer::new("busy-a"), Computer::new("busy-b"));
    let key = a.talks(AgentKind::Claude, &a.project());
    let look = b.looks();
    let sid = a.sid(&key);
    let refused = |what: &str, want: Refused| {
        assert_eq!(a.leaves(&key, &look), Err(want), "{what}");
        assert_eq!(a.lock(&key), None, "{what}: nothing changed");
        assert!(store::read("test", |db| db.moves()).unwrap().is_empty(), "{what}");
    };
    a.of(&key, |s| s.running = true);
    refused("a turn", Refused::Waits(vec![Wait::Turn]));
    assert!(a.of(&key, |s| s.running), "the turn goes on");
    a.of(&key, |s| s.running = false);
    a.of(&key, |s| s.queued.push(moe_host::session::PendingMessage::new("later".into(), vec![], None)));
    refused("a message in line", Refused::Waits(vec![Wait::Message]));
    a.of(&key, |s| s.queued.clear());
    a.host(move |h| {
        let mut helper = Session::new(900, AgentKind::Claude, "/nowhere".into(), Level::Off);
        (helper.parent, helper.running) = (Some(sid), true);
        h.sessions.push(helper);
    });
    refused("a helper", Refused::Waits(vec![Wait::Helper]));
    a.host(|h| h.sessions.retain(|s| s.id != 900));
    a.of(&key, |s| s.card_id = Some(7));
    refused("one of an issue", Refused::Stays);
    a.of(&key, |s| s.card_id = None);
    for role in ["coordinator", "worker", "side"] {
        a.of(&key, move |s| s.role = role.into());
        refused(role, Refused::Stays);
    }
    a.of(&key, |s| s.role = "chat".into());
    let p = a.project();
    put(&p.join(".git/MERGE_HEAD"), &git(&p, &["rev-parse", "HEAD"]));
    assert!(matches!(a.leaves(&key, &look), Err(Refused::Git(why)) if why.contains("merge")));
    std::fs::remove_file(p.join(".git/MERGE_HEAD")).unwrap();
    store::set_setting("test", moving::SETTING, "0");
    refused("off", Refused::Off);
    store::set_setting("test", moving::SETTING, "1");
    assert!(a.leaves(&key, &look).is_ok());
}

#[test]
fn another_account_is_asked_and_the_answer_is_kept_on_both_sides() {
    let _one = one();
    for (account, asked) in [("other@example.com", Question::OtherAccount), ("", Question::UnknownAccount)] {
        for whole in [true, false] {
            let (a, mut b) = (Computer::new("account-a"), Computer::new("account-b"));
            b.account = account;
            b.same_place();
            let key = a.talks(AgentKind::Claude, &a.project());
            let (look, sid) = (b.looks(), a.sid(&key));
            assert_eq!(a.leaves(&key, &look), Err(Refused::Account(asked)));
            assert_eq!(a.lock(&key), None);
            let left = block_on(moving::leave(&a.h(), sid, going(&look, Some(whole)))).unwrap();
            assert_eq!(left.whole, whole);
            let kept = |side: &'static str| {
                let m = store::read("test", |db| db.moves()).unwrap().into_iter().find(|m| m.side == side).unwrap();
                let body: Value = serde_json::from_str(&m.body).unwrap();
                (body["asked"].clone(), body["answer"].clone())
            };
            let want = (serde_json::to_value(asked).unwrap(), json!(whole));
            assert_eq!(kept("out"), want);
            let receipt = b.receives(&carry(&a, &b, &left)).unwrap();
            assert_eq!(kept("in"), want);
            let proof = block_on(moving::close(&a.h(), &left.id, &receipt)).unwrap();
            block_on(moving::open(&b.h(), &left.id, &proof)).unwrap();
            let told = b.says(&receipt.key, "Hello");
            assert_eq!(told.contains(TOKEN), whole, "{told}");
            assert!(!told.contains("account-switch"), "Moe never says yes for the person");
            assert_eq!(told.contains("Session migrated from"), !whole);
        }
    }
    // With no engine there it goes with its summary, and nobody is asked.
    let (a, mut b) = (Computer::new("account-a"), Computer::new("account-b"));
    b.engine = false;
    b.account = "";
    b.same_place();
    let key = a.talks(AgentKind::Claude, &a.project());
    let left = a.leaves(&key, &b.looks()).unwrap();
    assert!(!left.whole);
    b.receives(&carry(&a, &b, &left)).unwrap();
}

/// A window on both computers, as their commands see it.
struct Window {
    name: &'static str,
    a: InProcess,
    b: InProcess,
}

impl Window {
    fn new(name: &'static str, who: &str, a: &Computer, b: &Computer) -> Self {
        Self { name, a: a.hub.connect_in_process().named(who), b: b.hub.connect_in_process().named(who) }
    }

    fn ask(client: &mut InProcess, of: &Computer, cmd: Ask) -> Result<Reply, ProtoError> {
        of.takes_the_store();
        let (kind, id) = (cmd.kind(), client.send(cmd));
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            for env in client.poll() {
                match env.event {
                    Event::Reply { id: of, reply } if of == id => return Ok(reply),
                    Event::Error { id: Some(of), error } if of == id => return Err(error),
                    _ => {}
                }
            }
            assert!(Instant::now() < end, "{kind} was never answered");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn leads(&mut self, a: &Computer, b: &Computer, id: &str) -> Result<(), ProtoError> {
        let lead = || Ask::LeadMove { id: id.into(), window: self.name.into(), on: true };
        let (one, two) = (lead(), lead());
        Self::ask(&mut self.a, a, one)?;
        Self::ask(&mut self.b, b, two).map(|_| ())
    }

    fn begins(&mut self, a: &Computer, b: &Computer, key: &str) -> MovePackage {
        let MoveAsked { waits, repository, agent, remembers, .. } = Self::ask(&mut self.a, a, Ask::AskMove { session_id: key.into() }).unwrap().into_response().unwrap();
        assert!(waits.is_empty() && remembers);
        let to: MoveLook = Self::ask(&mut self.b, b, Ask::LookMove { repository, agent, profile: None }).unwrap().into_response().unwrap();
        let project = to.projects[0].clone();
        let left = Self::ask(&mut self.a, a, Ask::LeaveMove { session_id: key.into(), window: self.name.into(), to, project, profile: None, whole: None });
        let left = left.unwrap().into_response().unwrap();
        self.leads(a, b, &id_of(&left)).unwrap();
        left
    }

    fn puts(&mut self, b: &Computer, left: &MovePackage, offset: u64, data: SecretText) -> Result<u64, ProtoError> {
        let put = Ask::PutMove { id: left.id.clone(), offset, size: left.size, data };
        Self::ask(&mut self.b, b, put).map(|r| r.into_response::<moe_proto::MoveHeld>().unwrap().bytes)
    }

    fn reads(&mut self, a: &Computer, left: &MovePackage, offset: u64) -> Result<SecretText, ProtoError> {
        let read = Ask::ReadMove { id: left.id.clone(), offset };
        Self::ask(&mut self.a, a, read).map(|r| r.into_response::<moe_proto::MovePiece>().unwrap().data)
    }

    /// Goes on from what is there.
    fn carries(&mut self, a: &Computer, b: &Computer, left: &MovePackage) -> usize {
        let (mut at, mut pieces) = (self.puts(b, left, 0, SecretText::default()).unwrap(), 0);
        while at < left.size {
            let piece = self.reads(a, left, at).unwrap();
            let now = self.puts(b, left, at, piece).unwrap();
            assert!(now > at);
            (at, pieces) = (now, pieces + 1);
        }
        pieces
    }

    fn receives(&mut self, b: &Computer, left: &MovePackage) -> Result<MoveReceipt, ProtoError> {
        let MovePackage { id, size, sha256, .. } = left.clone();
        let receive = Ask::ReceiveMove { id, size, sha256, project: b.project().display().to_string(), profile: None, words: false };
        Self::ask(&mut self.b, b, receive).map(|r| r.into_response().unwrap())
    }

    fn proof(r: Result<Reply, ProtoError>) -> SecretText {
        r.unwrap().into_response::<moe_proto::MoveProof>().unwrap().proof
    }

    fn sides(client: &mut InProcess, of: &Computer) -> Vec<MoveSide> {
        Self::ask(client, of, Ask::ListMoves).unwrap().into_response::<moe_proto::Moves>().unwrap().moves
    }
}

fn id_of(left: &MovePackage) -> String {
    left.id.clone()
}

fn why(r: Result<impl std::fmt::Debug, ProtoError>) -> (ErrorCode, Option<Reason>) {
    let e = r.expect_err("it was done");
    (e.code, e.reason)
}

/// Big enough for more than two pieces, and nothing git makes smaller.
fn is_big(dir: &Path) {
    let mut x = 1u64;
    let noise: Vec<u8> = (0..MOVE_PIECE * 2)
        .map(|_| {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (x >> 56) as u8
        })
        .collect();
    std::fs::write(dir.join("noise.bin"), noise).unwrap();
}

#[test]
fn a_window_takes_a_conversation_by_commands_in_pieces() {
    let _one = one();
    let (a, b) = (Computer::new("window-a"), Computer::new("window-b"));
    works(&a.project());
    is_big(&a.project());
    let key = a.talks(AgentKind::Claude, &a.project());
    let mut w = Window::new("w-1", "device-1", &a, &b);
    let left = w.begins(&a, &b, &key);
    assert!(left.whole && left.stays == [".env", "build/"]);

    // What is not the next piece is not written, and the answer says where that is.
    let first = w.reads(&a, &left, 0).unwrap();
    assert_eq!(w.puts(&b, &left, 7, first.clone()), Ok(0));
    assert_eq!(w.puts(&b, &left, 0, first.clone()), Ok(MOVE_PIECE as u64));
    assert_eq!(w.puts(&b, &left, 0, first.clone()), Ok(MOVE_PIECE as u64), "said twice, it is there once");
    let over = SecretText(format!("{}AAAA", first.0));
    assert_eq!(why(w.puts(&b, &left, MOVE_PIECE as u64, over)), (ErrorCode::BadRequest, Some(Reason::MovePackageBad)));
    assert_eq!(why(w.puts(&b, &left, MOVE_PIECE as u64, SecretText("*".into()))), (ErrorCode::BadRequest, Some(Reason::MovePackageBad)));
    // It falls, and another connection of the same window goes on from there.
    let mut w = Window::new("w-1", "device-1", &a, &b);
    assert_eq!(why(w.reads(&a, &left, 0)), (ErrorCode::Conflict, Some(Reason::MoveLed)), "it does not lead yet");
    w.leads(&a, &b, &left.id).unwrap();
    assert!(w.carries(&a, &b, &left) >= 2);
    let end = w.reads(&a, &left, left.size).unwrap();
    assert_eq!(end.0, "", "nothing after its end");
    assert!(w.reads(&a, &left, left.size + 1).is_err());
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&b.place().inbox(&left.id).metadata().unwrap().permissions()) & 0o777, 0o600);

    let receipt = w.receives(&b, &left).unwrap();
    assert_eq!(why(w.puts(&b, &left, 0, first)), (ErrorCode::Conflict, Some(Reason::MoveWrongState)), "it came already");
    let open = |proof| Ask::OpenMove { id: left.id.clone(), proof };
    assert_eq!(why(Window::ask(&mut w.b, &b, open(SecretText("no".into())))), (ErrorCode::Forbidden, Some(Reason::MoveProof)));
    let other = MoveReceipt { proof: SecretText("no".into()), ..receipt.clone() };
    assert_eq!(why(Window::ask(&mut w.a, &a, Ask::CloseMove { receipt: other })), (ErrorCode::Forbidden, Some(Reason::MoveProof)));
    let proof = Window::proof(Window::ask(&mut w.a, &a, Ask::CloseMove { receipt: receipt.clone() }));
    assert_eq!(why(w.reads(&a, &left, 0)), (ErrorCode::Conflict, Some(Reason::MoveWrongState)), "the package is read only while it is packed");
    assert!(!answers(&a, &key) && !answers(&b, &receipt.key));
    assert_eq!(Window::ask(&mut w.b, &b, open(proof)), Ok(Reply::Ack));
    assert_eq!(Window::ask(&mut w.a, &a, Ask::SettleMove { id: left.id.clone() }), Ok(Reply::Ack));
    assert!(answers(&b, &receipt.key) && !answers(&a, &key));
    has_the_work_and(&b.of(&receipt.key, |s| s.cwd.clone()), "noise.bin");

    let (here, there) = (Window::sides(&mut w.a, &a), Window::sides(&mut w.b, &b));
    let [out] = &here[..] else { panic!("{here:?}") };
    let [came] = &there[..] else { panic!("{there:?}") };
    assert_eq!((out.out, out.state, out.session_id.as_str(), out.other.as_str(), out.mine), (true, MoveState::Settled, key.as_str(), receipt.key.as_str(), true));
    assert_eq!((came.out, came.state, came.session_id.as_str(), came.other.as_str()), (false, MoveState::Open, receipt.key.as_str(), key.as_str()));
}

fn has_the_work_and(dir: &Path, more: &str) {
    assert_eq!(read(&dir.join("door.txt")), "blue\n");
    assert!(dir.join(more).exists());
}

#[test]
fn only_who_began_it_reads_the_package_and_one_window_leads() {
    let _one = one();
    let (a, b) = (Computer::new("who-a"), Computer::new("who-b"));
    let key = a.talks(AgentKind::Claude, &a.project());
    let mut w = Window::new("w-1", "device-1", &a, &b);
    let left = w.begins(&a, &b, &key);
    let sees = |c: &mut InProcess| Window::sides(c, &a).pop().map(|m| (m.state, m.mine, m.led));
    assert_eq!(sees(&mut w.a), Some((MoveState::Packed, true, false)));

    // Another window of the same device, and another device that controls.
    let mut same = Window::new("w-2", "device-1", &a, &b);
    let mut other = Window::new("w-3", "device-2", &a, &b);
    assert_eq!((sees(&mut same.a), sees(&mut other.a)), (Some((MoveState::Packed, true, true)), Some((MoveState::Packed, false, true))));
    let give_up = || Ask::GiveUpMove { id: left.id.clone() };
    for (who, client) in [("same", &mut same), ("other", &mut other)] {
        assert_eq!(why(client.leads(&a, &b, &left.id)), (ErrorCode::Conflict, Some(Reason::MoveLed)), "{who}");
        assert_eq!(why(client.reads(&a, &left, 0)), (ErrorCode::Conflict, Some(Reason::MoveLed)), "{who}");
        assert_eq!(why(client.puts(&b, &left, 0, SecretText("aGk=".into()))), (ErrorCode::Conflict, Some(Reason::MoveLed)), "{who}");
        assert_eq!(why(Window::ask(&mut client.a, &a, give_up())), (ErrorCode::Conflict, Some(Reason::MoveLed)), "{who}");
    }
    // The first one closes: the others may lead, and still only who began it reads.
    drop(w);
    other.leads(&a, &b, &left.id).unwrap();
    let refused = other.reads(&a, &left, 0);
    assert!(matches!(&refused, Err(e) if e.code == ErrorCode::Forbidden && e.message.contains("began")), "{refused:?}");
    assert_eq!(Window::ask(&mut other.a, &a, Ask::LeadMove { id: left.id.clone(), window: "w-3".into(), on: false }), Ok(Reply::Ack));
    Window::ask(&mut other.b, &b, Ask::LeadMove { id: left.id.clone(), window: "w-3".into(), on: false }).unwrap();
    same.leads(&a, &b, &left.id).unwrap();
    assert!(!same.reads(&a, &left, 0).unwrap().0.is_empty());
    // And any of them gives it up, when it leads.
    drop(same);
    other.leads(&a, &b, &left.id).unwrap();
    let proof = Window::proof(Window::ask(&mut other.a, &a, give_up()));
    assert!(Window::ask(&mut other.b, &b, Ask::DropMove { id: left.id.clone(), proof }).is_ok());
    assert!(answers(&a, &key) && a.packages().is_empty() && b.packages().is_empty());
    // One that says no name begins nothing and reads nothing.
    let mut nobody = a.hub.connect_in_process();
    assert_eq!(why(Window::ask(&mut nobody, &a, Ask::ListMoves)).0, ErrorCode::Forbidden);
}

#[test]
fn a_window_whose_line_fell_leads_both_of_its_moves_again_while_a_step_of_one_is_at_work() {
    let _one = one();
    let (a, b) = (Computer::new("both-a"), Computer::new("both-b"));
    let (one, two) = (a.talks(AgentKind::Claude, &a.project()), a.talks(AgentKind::Claude, &a.project()));
    let mut w = Window::new("w-1", "device-1", &a, &b);
    let (one, two) = (w.begins(&a, &b, &one), w.begins(&a, &b, &two));
    let data = w.reads(&a, &one, 0).unwrap();

    // The first piece of one is being written, for as long as the disk takes to answer.
    let (at_work, goes_on) = (Arc::new(std::sync::atomic::AtomicBool::new(false)), Arc::new(std::sync::atomic::AtomicBool::new(false)));
    let (says, waits) = (at_work.clone(), goes_on.clone());
    let free = move |_: &Path| {
        says.store(true, std::sync::atomic::Ordering::SeqCst);
        let end = Instant::now() + Duration::from_secs(60);
        while !waits.load(std::sync::atomic::Ordering::SeqCst) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(2));
        }
        Some(u64::MAX)
    };
    let place = Place { free: Arc::new(free), ..b.place() };
    b.host(move |h| h.moving.place = place);
    w.b.send(Ask::PutMove { id: one.id.clone(), offset: 0, size: one.size, data });
    until("the piece is being written", || at_work.load(std::sync::atomic::Ordering::SeqCst));

    // The line falls, and the same window is there again as another connection.
    drop(w);
    let mut w = Window::new("w-1", "device-1", &a, &b);
    w.leads(&a, &b, &two.id).unwrap();
    w.leads(&a, &b, &one.id).expect("nobody else leads it");
    // Another one does not take it meanwhile.
    let mut other = Window::new("w-2", "device-1", &a, &b);
    assert_eq!(why(other.leads(&a, &b, &one.id)).1, Some(Reason::MoveLed));
    goes_on.store(true, std::sync::atomic::Ordering::SeqCst);
    until("the piece was written", || w.puts(&b, &one, 0, SecretText::default()).is_ok_and(|held| held > 0));
}

#[test]
fn the_list_waits_for_a_conversation_that_was_asked_to_leave_and_is_not_written_down_yet() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let _one = one();
    for goes in [true, false] {
        let (a, b) = (Computer::new(&format!("asked-a-{goes}")), Computer::new(&format!("asked-b-{goes}")));
        let key = a.talks(AgentKind::Claude, &a.project());
        let mut w = Window::new("w-1", "device-1", &a, &b);
        let to = Ask::LookMove { repository: "example.com/people/house".into(), agent: "claude".into(), profile: None };
        let to: MoveLook = Window::ask(&mut w.b, &b, to).unwrap().into_response().unwrap();

        // Who is signed in takes long to be known. On another account it does not go without an answer.
        let (at_work, goes_on) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (says, waits) = (at_work.clone(), goes_on.clone());
        let account = move |_: AgentKind, _: Option<&Path>| {
            says.store(true, SeqCst);
            let end = Instant::now() + Duration::from_secs(60);
            while !waits.load(SeqCst) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(2));
            }
            Some(if goes { "person@example.com" } else { "other@example.com" }.to_string())
        };
        let place = Place { account: Arc::new(account), ..a.place() };
        a.host(move |h| h.moving.place = place);
        let project = to.projects[0].clone();
        w.a.send(Ask::LeaveMove { session_id: key.clone(), window: "w-1".into(), to, project, profile: None, whole: None });
        until("it is being looked at", || at_work.load(SeqCst));

        // The line falls and is back before that ends. To say that there is no move would be to say that nothing changed.
        drop(w);
        let mut w = Window::new("w-1", "device-1", &a, &b);
        let asked = w.a.send(Ask::ListMoves);
        let mut said = || {
            w.a.poll().into_iter().find_map(|env| match env.event {
                Event::Reply { id, reply } if id == asked => Some(reply.into_response::<moe_proto::Moves>().unwrap().moves),
                Event::Error { id: Some(id), error } if id == asked => panic!("{error:?}"),
                _ => None,
            })
        };
        let end = Instant::now() + Duration::from_millis(400);
        while Instant::now() < end {
            assert_eq!(said(), None, "nobody knows yet");
            std::thread::sleep(Duration::from_millis(5));
        }
        goes_on.store(true, SeqCst);
        let mut moves = None;
        until("the list", || {
            moves = said();
            moves.is_some()
        });
        let moves = moves.unwrap();
        if !goes {
            assert!(moves.is_empty() && answers(&a, &key), "it did not go, and nothing changed");
            continue;
        }
        assert_eq!(moves.len(), 1);
        assert!(moves[0].mine && moves[0].session_id == key && matches!(moves[0].state, MoveState::Packing | MoveState::Packed));
        until("it leads it", || w.leads(&a, &b, &moves[0].id).is_ok());
        assert!(Window::ask(&mut w.a, &a, Ask::PackMove { id: moves[0].id.clone() }).is_ok());
    }
}

#[test]
fn off_what_moved_is_still_said() {
    let _one = one();
    let (a, b) = (Computer::new("off-a"), Computer::new("off-b"));
    let key = a.talks(AgentKind::Claude, &a.project());
    let left = a.leaves(&key, &b.looks()).unwrap();
    let receipt = b.receives(&carry(&a, &b, &left)).unwrap();
    let proof = block_on(moving::close(&a.h(), &left.id, &receipt)).unwrap();
    block_on(moving::open(&b.h(), &left.id, &proof)).unwrap();
    block_on(moving::settled(&a.h(), &left.id)).unwrap();
    let mut w = Window::new("w-1", "device-1", &a, &b);
    for (client, of, state, other) in [(&mut w.a, &a, MoveState::Settled, receipt.key.as_str()), (&mut w.b, &b, MoveState::Open, key.as_str())] {
        of.takes_the_store();
        store::set_setting("test", moving::SETTING, "0");
        let said: moe_proto::Moves = Window::ask(client, of, Ask::ListMoves).unwrap().into_response().unwrap();
        assert!(!said.on, "none begins");
        assert_eq!(said.moves.iter().map(|m| (m.state, m.other.as_str())).collect::<Vec<_>>(), [(state, other)]);
        assert_eq!(why(Window::ask(client, of, Ask::AskMove { session_id: if state == MoveState::Open { receipt.key.clone() } else { key.clone() } })).1, Some(Reason::MoveOff));
    }
}

#[test]
fn a_package_that_came_wrong_is_carried_again_and_a_full_disk_takes_none() {
    let _one = one();
    let (a, mut b) = (Computer::new("again-a"), Computer::new("again-b"));
    let key = a.talks(AgentKind::Claude, &a.project());
    let mut w = Window::new("w-1", "device-1", &a, &b);
    let left = w.begins(&a, &b, &key);
    w.carries(&a, &b, &left);
    let at = b.place().inbox(&left.id);
    let mut bytes = std::fs::read(&at).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&at, bytes).unwrap();
    assert_eq!(why(w.receives(&b, &left)), (ErrorCode::BadRequest, Some(Reason::MovePackageBad)));
    assert!(b.packages().is_empty(), "it is not kept");
    assert_eq!(w.carries(&a, &b, &left), 1);
    // One of another size was there.
    std::fs::write(&at, vec![0; left.size as usize + 1]).unwrap();
    w.carries(&a, &b, &left);
    w.receives(&b, &left).unwrap();

    let second = a.talks(AgentKind::Codex, &a.project());
    let left = w.begins(&a, &b, &second);
    b.free = 1000;
    b.same_place();
    let piece = w.reads(&a, &left, 0).unwrap();
    assert_eq!(why(w.puts(&b, &left, 0, piece)), (ErrorCode::Conflict, Some(Reason::MoveNoRoom)));
    assert!(b.packages().is_empty());
}

#[test]
fn what_it_waits_for_is_said_and_off_every_command_refuses() {
    let _one = one();
    let (a, b) = (Computer::new("off-a"), Computer::new("off-b"));
    let key = a.talks(AgentKind::Claude, &a.project());
    let mut w = Window::new("w-1", "device-1", &a, &b);
    let to = MoveLook { host: "1a".repeat(16), repository: "example.com/people/house".into(), projects: vec!["/p".into()], ..MoveLook::default() };
    a.of(&key, |s| s.running = true);
    let asked = Window::ask(&mut w.a, &a, Ask::AskMove { session_id: key.clone() }).unwrap().into_response::<MoveAsked>().unwrap();
    assert_eq!(asked, MoveAsked { waits: vec![MoveWait::Turn], ..MoveAsked::default() });
    a.of(&key, |s| s.running = false);

    let (off, id) = ((ErrorCode::NotAvailable, Some(Reason::MoveOff)), "0f".repeat(16));
    let leave = || Ask::LeaveMove { session_id: key.clone(), window: "w-1".into(), to: to.clone(), project: "/p".into(), profile: None, whole: None };
    let turn = |c: &Computer, on: &str| {
        c.takes_the_store();
        store::set_setting("test", moving::SETTING, on);
    };
    turn(&a, "0");
    turn(&b, "0");
    for cmd in [Ask::ListMoves, Ask::AskMove { session_id: key.clone() }, Ask::LookMove { repository: to.repository.clone(), agent: "claude".into(), profile: None }, leave()] {
        let kind = cmd.kind();
        assert_eq!(why(Window::ask(&mut w.a, &a, cmd)), off, "{kind}");
    }
    w.leads(&a, &b, &id).unwrap();
    let put = Ask::PutMove { id, offset: 0, size: 2, data: SecretText("aGk=".into()) };
    assert_eq!(why(Window::ask(&mut w.b, &b, put)), off);
    assert!(a.packages().is_empty() && b.packages().is_empty());

    // One that began before it was turned off is still ended, and is said until it is.
    turn(&a, "1");
    turn(&b, "1");
    let left = w.begins(&a, &b, &key);
    turn(&a, "0");
    turn(&b, "0");
    assert_eq!(Window::sides(&mut w.a, &a).len(), 1);
    assert_eq!(why(Window::ask(&mut w.b, &b, Ask::ListMoves)), off, "nothing of it came there");
    Window::proof(Window::ask(&mut w.a, &a, Ask::GiveUpMove { id: left.id }));
    assert_eq!(Window::sides(&mut w.a, &a)[0].state, MoveState::Undone);
    assert!(answers(&a, &key));
}
