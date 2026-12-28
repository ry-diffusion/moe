//! Card #1133 (ADR 0139): the local channel between the new app and the owner of the store. The Host here is a bare hub answered by hand, in
//! a temporary directory: nothing touches the user's data.

#![allow(clippy::disallowed_methods)] // tests may spawn unnamed threads
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use moe_daemon::auth::{Auth, AuthConfig, system_clock};
use moe_daemon::local::{LocalServer, open, open_for};
use moe_host::hub::{Client as _, Hub};
use moe_host::local::{my_uid, socket_path};
use moe_host::ownership::{Owner, Ownership, acquire};
use moe_host::ws_client::{Link, WsClient, WsConfig};
use moe_proto::{Command, Envelope, ErrorCode, Event, Reply};
use moe_tmp::TempPath;

struct Moe {
    hub: Hub,
    auth: Arc<Auth>,
    // Before the owner: the channel closes while the store is still held, as in the daemon.
    server: Option<LocalServer>,
    owner: Ownership,
}

/// Waits for a store another test's fork may still hold for an instant (see `ownership`'s own tests).
fn own(dir: &Path) -> Ownership {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        match acquire(dir, Owner::Desktop) {
            Ok(o) => return o,
            Err(e) => assert!(Instant::now() < end, "{e}"),
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

impl Moe {
    fn closed(dir: &Path) -> Self {
        let auth = Auth::new(moe_db::Db::memory().unwrap(), system_clock(), AuthConfig::default(), None);
        Self { hub: Hub::default(), auth, server: None, owner: own(dir) }
    }

    fn open(dir: &Path) -> Self {
        let mut moe = Self::closed(dir);
        moe.server = Some(moe.try_open().unwrap());
        moe
    }

    fn try_open(&self) -> std::io::Result<LocalServer> {
        open(&self.owner, &self.hub, Arc::new(Vec::new), &self.auth)
    }

    /// Answers every command that reached the Host with `Pong`; the commands.
    fn answer(&self) -> Vec<Command> {
        let all = self.hub.take_commands();
        all.into_iter()
            .map(|(client, id, cmd)| {
                self.hub.reply(client, id, Ok(Reply::Pong), 1);
                cmd
            })
            .collect()
    }

    fn audit(&self) -> Vec<(String, String, Option<String>)> {
        self.auth.audit_lines(1000).into_iter().map(|l| (l.kind, l.result, l.device_name)).collect()
    }
}

fn app(dir: &Path) -> WsClient {
    WsClient::connect(WsConfig::local(socket_path(dir)), None)
}

#[track_caller]
fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !ok() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn mode(p: &Path) -> u32 {
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

/// Sends `cmd`, lets the Host answer, and returns what came back and what reached the Host.
fn ask(moe: &Moe, app: &mut WsClient, cmd: Command) -> (Event, Vec<Command>) {
    let id = app.send(cmd);
    let (mut answer, mut reached) = (None, Vec::new());
    until("an answer", || {
        reached.extend(moe.answer());
        answer = answer.take().or_else(|| {
            app.poll().into_iter().map(|e: Envelope| e.event).find(|e| matches!(e, Event::Reply { id: i, .. } | Event::Error { id: Some(i), .. } if *i == id))
        });
        answer.is_some()
    });
    (answer.unwrap(), reached)
}

#[test]
fn the_app_connects_with_no_pairing_and_may_do_what_devices_may_not() {
    let dir = TempPath::dir("l1");
    let moe = Moe::open(&dir);
    let mut app = app(&dir);
    until("connected", || app.is_connected());
    assert_eq!(moe.auth.device_count(), 0, "no device was made");

    for cmd in [
        Command::SetGate { on: true },
        Command::SetAutopilot { project: "/exemplo".into(), on: false },
        Command::TermOpen { session_id: None, cwd: Some("/fora/de/todo/projeto".into()), title: None },
    ] {
        let (answer, reached) = ask(&moe, &mut app, cmd.clone());
        assert!(matches!(answer, Event::Reply { .. }), "{cmd:?}: {answer:?}");
        assert_eq!(reached, [cmd]);
    }
    // Far more than the 60 at once a device gets.
    for _ in 0..100 {
        app.send(Command::Ping);
    }
    let mut pongs = 0;
    until("every ping answered", || {
        moe.answer();
        for e in app.poll() {
            assert!(!matches!(e.event, Event::Error { .. }), "{e:?}");
            pongs += usize::from(matches!(e.event, Event::Reply { .. }));
        }
        pongs == 100
    });

    let lines = moe.audit();
    let of = |kind: &str| lines.iter().filter(|l| l.0 == kind).count();
    assert_eq!((of("local"), of("set_gate"), of("set_autopilot"), of("ping")), (1, 1, 1, 0), "writes are audited, reads are not: {lines:?}");
    assert!(lines.iter().all(|l| l.2.as_deref() == Some("local app")), "{lines:?}");
}

/// Card MOE-1106: the daemon answers some commands itself, while the Host still has others, whose numbers there are not the client's.
#[test]
fn an_answer_goes_to_the_command_it_is_for() {
    let dir = TempPath::dir("l1");
    let moe = Moe::open(&dir);
    // Another client moved the hub's numbers ahead of this one's.
    let mut other = moe.hub.connect_in_process();
    for _ in 0..3 {
        other.send(Command::Ping);
    }
    moe.answer();
    let mut app = app(&dir);
    until("connected", || app.is_connected());
    let ping = app.send(Command::Ping);
    let here: Vec<_> = (0..8).map(|_| app.send(Command::ListDevices)).collect();
    let mut got = Vec::new();
    let mut take = |app: &mut WsClient| {
        got.extend(app.poll().into_iter().filter_map(|e| match e.event {
            Event::Reply { id, reply } => Some((id, matches!(reply, Reply::Pong))),
            _ => None,
        }));
        got.clone()
    };
    until("the daemon's answers", || take(&mut app).len() == here.len());
    until("the Host's answer", || {
        moe.answer();
        take(&mut app).len() == here.len() + 1
    });
    let mut want: Vec<_> = here.into_iter().map(|id| (id, false)).collect();
    want.push((ping, true));
    assert_eq!(got, want);
}

#[test]
fn another_user_is_refused_before_a_byte_is_read() {
    let dir = TempPath::dir("l2");
    let mut moe = Moe::closed(&dir);
    // The channel of somebody else: for it, this process is the other user.
    moe.server = Some(open_for(&moe.owner, &moe.hub, Arc::new(Vec::new), &moe.auth, my_uid() + 1).unwrap());
    let app = app(&dir);
    until("the refusal in the log", || moe.audit().iter().any(|l| l.0 == "local" && l.1 == "denied"));
    until("a link that failed", || matches!(app.link(), Link::Reconnecting { .. }));
    assert!(!moe.audit().iter().any(|l| l.1 == "ok"), "nobody got in: {:?}", moe.audit());
    // Raw: the connection ends with nothing said.
    let mut raw = UnixStream::connect(socket_path(&dir)).unwrap();
    raw.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut said = Vec::new();
    std::io::Read::read_to_end(&mut raw, &mut said).unwrap();
    assert!(said.is_empty());
}

#[test]
fn a_browser_and_another_path_are_refused() {
    use tungstenite::client::IntoClientRequest as _;
    let dir = TempPath::dir("l3");
    let _moe = Moe::open(&dir);
    for (path, origin) in [("/v1", Some("http://localhost")), ("/v1/pair", None), ("/", None)] {
        let mut req = format!("ws://localhost{path}").into_client_request().unwrap();
        if let Some(o) = origin {
            req.headers_mut().insert("Origin", o.parse().unwrap());
        }
        let end = tungstenite::client(req, UnixStream::connect(socket_path(&dir)).unwrap());
        assert!(matches!(&end, Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r))) if r.status() == 403), "{path} {origin:?}");
    }
}

#[test]
fn the_folder_and_the_socket_are_of_this_user_only() {
    let dir = TempPath::dir("l4");
    let folder: PathBuf = dir.join("local");
    std::fs::create_dir(&folder).unwrap();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o777)).unwrap();
    let mut moe = Moe::open(&dir);
    assert_eq!((mode(&folder), mode(&socket_path(&dir))), (0o700, 0o600), "a loose folder of ours is closed");
    moe.server = None;
    assert!(!socket_path(&dir).exists(), "a clean stop removes it");
    // A folder that is a link to somewhere else is not used.
    let elsewhere = TempPath::dir("l4b");
    std::fs::remove_dir(&folder).unwrap();
    std::os::unix::fs::symlink(&*elsewhere, &folder).unwrap();
    assert!(moe.try_open().is_err());
    assert_eq!(std::fs::read_dir(&*elsewhere).unwrap().count(), 0);
}

#[test]
fn an_old_socket_is_replaced_only_when_nobody_answers() {
    let dir = TempPath::dir("l5");
    let moe = Moe::closed(&dir);
    let path = socket_path(&dir);
    std::fs::create_dir(path.parent().unwrap()).unwrap();
    // Somebody answers: left alone, and still there.
    let live = UnixListener::bind(&path).unwrap();
    assert_eq!(moe.try_open().err().map(|e| e.kind()), Some(std::io::ErrorKind::AddrInUse));
    assert!(UnixStream::connect(&path).is_ok());
    // Its process is gone (closing the listener leaves the file, as a kill does): replaced.
    drop(live);
    assert!(path.exists());
    let server = moe.try_open().unwrap();
    let app = app(&dir);
    until("connected", || app.is_connected());
    drop(app);
    drop(server);
    // Not a socket at all: not ours to remove.
    std::fs::write(&path, "um arquivo").unwrap();
    assert!(moe.try_open().is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "um arquivo");
}

#[test]
fn closing_leaves_alone_a_socket_that_took_its_place_and_does_not_hang() {
    let dir = TempPath::dir("l6");
    let mut moe = Moe::open(&dir);
    let path = socket_path(&dir);
    // Moved, not removed, so the new file cannot get the same inode number.
    std::fs::rename(&path, dir.join("old")).unwrap();
    let _other = UnixListener::bind(&path).unwrap();
    let (tx, closed) = std::sync::mpsc::channel();
    let server = moe.server.take();
    std::thread::spawn(move || {
        drop(server);
        let _ = tx.send(());
    });
    closed.recv_timeout(Duration::from_secs(10)).expect("closing waited for a loop it could not reach");
    assert!(UnixStream::connect(&path).is_ok(), "the other socket is still there");
}

#[test]
fn two_apps_at_once_get_their_own_answers_and_the_same_events() {
    let dir = TempPath::dir("l7");
    let moe = Moe::open(&dir);
    let (mut a, mut b) = (app(&dir), app(&dir));
    until("both connected", || a.is_connected() && b.is_connected());
    // Both clients count their ids from 1: an answer that went to the wrong one would fit there.
    assert!(matches!(ask(&moe, &mut a, Command::Ping).0, Event::Reply { .. }));
    assert!(b.poll().is_empty(), "b asked nothing");
    assert!(matches!(ask(&moe, &mut b, Command::SetGate { on: true }).0, Event::Reply { .. }));
    assert!(a.poll().is_empty(), "a was told nothing of it");
    moe.hub.resync_sessions(1);
    for app in [&mut a, &mut b] {
        until("the event", || app.poll().iter().any(|e| matches!(e.event, Event::Resync { .. })));
    }
    drop(a);
    assert!(matches!(ask(&moe, &mut b, Command::Ping).0, Event::Reply { .. }), "one leaving does not disturb the other");
}

#[test]
fn the_app_waits_for_an_owner_and_comes_back_after_a_restart_without_repeating_a_command() {
    let dir = TempPath::dir("l8");
    let mut app = app(&dir);
    until("nobody there", || app.link() == Link::Absent);
    let moe = Moe::open(&dir);
    until("connected by itself", || app.is_connected());
    ask(&moe, &mut app, Command::Ping);
    // In flight when the owner ends.
    let lost = app.send(Command::SetGate { on: true });
    until("the command at the Host", || !moe.hub.take_commands().is_empty());
    drop(moe);
    until("nobody there again", || app.link() == Link::Absent);
    let events = app.poll();
    assert!(events.iter().any(|e| matches!(&e.event, Event::Error { id: Some(i), error } if *i == lost && error.code == ErrorCode::NotAvailable)), "{events:?}");

    // The new run is already past the numbers the app saw, so resuming by number would skip or repeat events.
    let moe = Moe::closed(&dir);
    moe.hub.retain_events(16);
    for _ in 0..8 {
        moe.hub.resync_sessions(1);
    }
    let _server = moe.try_open().unwrap();
    until("connected again", || app.is_connected());
    let mut got = Vec::new();
    until("told to read everything again", || {
        got.extend(app.poll());
        !got.is_empty()
    });
    assert!(matches!(got[0].event, Event::Resync { .. }), "{got:?}");
    assert_eq!(moe.hub.take_commands().len(), 0, "the lost command was not sent again");
}
