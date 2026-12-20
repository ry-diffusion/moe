//! Card #565: a restart reattaches each held agent exactly once, and what is sent or noticed while the attach is in flight is not
//! lost (ADR 0033 guard per session, ADR 0031/0032 callbacks tied to their connection, ADR 0066 notices wait for a ready coordinator).
//! The held agents are fake: bare sockets under a short temp HOME for the attach count, a shell agent over stdio for what reaches
//! the agent. In-memory store, temp folders; never the user's Moe. No sleeps, no retries.
// Held agents are Unix sockets and a shell agent: unix only.
#![cfg(unix)]

use std::os::unix::net::UnixListener;
use std::sync::Arc;

use futures::StreamExt as _;
use moe_acp::{AgentKind, Client};
use moe_core::Level;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{Change, Host};
use moe_host::session::Session;

/// The tests share one in-memory store and the process environment, so they run one at a time.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn session(id: u64, key: &str) -> Session {
    let mut s = Session::new(id, AgentKind::Claude, ".".into(), Level::Off);
    s.key = key.into();
    s.acp_id = Some(format!("acp-{id}"));
    s
}

struct Fake {
    dir: moe_tmp::TempPath,
    client: Arc<Client>,
    acp: String,
    _events: futures::channel::mpsc::UnboundedReceiver<moe_acp::Event>,
}

impl Fake {
    /// An agent that opens a session and answers each prompt by writing the line to `prompts.txt` and ending the turn.
    fn start(name: &str) -> Self {
        let dir = moe_tmp::TempPath::new(name, "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = r#"read l; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read l; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}'
n=3
while read l; do
  echo "$l" >> prompts.txt
  echo '{"jsonrpc":"2.0","id":'$n',"result":{"stopReason":"end_turn"}}'
  n=$((n+1))
done"#;
        let file = dir.join("agent.sh");
        std::fs::write(&file, script).unwrap();
        let (tx, events) = futures::channel::mpsc::unbounded();
        let client = Client::spawn_command_with_env("/bin/sh", &[file.display().to_string()], &dir, tx, &[]).unwrap();
        let (acp, _) = futures::executor::block_on(client.open_session(&dir, vec![], serde_json::json!({}))).unwrap();
        Self { dir, client, acp, _events: events }
    }

    fn prompts(&self) -> String {
        std::fs::read_to_string(self.dir.join("prompts.txt")).unwrap_or_default()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.client.terminate();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Waits until session `sid` has ended its turn (the Host says so with `Change::Sessions`); a turn that never ends fails the test.
fn wait_turn_end(h: &HostHandle, changes: &mut futures::channel::mpsc::UnboundedReceiver<Change>, sid: u64) {
    loop {
        if h.test_read("idle", move |host| host.session(sid).is_some_and(|s| !s.running && s.turn_started.is_none())).unwrap() {
            return;
        }
        let next = smol::block_on(smol::future::or(async { changes.next().await }, async {
            smol::Timer::after(std::time::Duration::from_secs(30)).await;
            None
        }));
        assert!(next.is_some(), "the turn of session {sid} never ended");
    }
}

fn landing(fake: &Fake) -> (Arc<Client>, futures::channel::mpsc::UnboundedReceiver<moe_acp::Event>) {
    let (_tx, rx) = futures::channel::mpsc::unbounded();
    (fake.client.clone(), rx)
}

/// The launch asks for each held session's attach twice, the way the shell does: `finish_launch` (the sessions whose holder the probe
/// found) and the transcript load (`apply_loaded`, for the ids that came in) both end in `door_reattach` → `Host::reattach`, on the
/// actor with its mailbox, off-thread attach and all. Each holder must see exactly one attach. (The window's two callers cannot run
/// without a window; this drives the call both make. The daemon launches through `finish_launch` only.)
#[test]
fn a_launch_reattaches_each_held_session_exactly_once() {
    let _one = lock();
    // Short on purpose: a unix socket path tops out near 100 bytes on macOS.
    let home = std::path::PathBuf::from(format!("/tmp/m565-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    #[allow(unsafe_code)]
    // SAFETY: every test of this file holds `ONE_AT_A_TIME`, so nothing reads the environment while it changes.
    unsafe {
        std::env::set_var("HOME", &home);
    };
    std::fs::create_dir_all(moe_acp::hold::run_dir()).unwrap();
    assert!(moe_acp::hold::run_dir().starts_with(&home), "the sockets live under the temp HOME");

    let keys = ["h1", "h2", "h3"];
    let holders: Vec<UnixListener> = keys.iter().map(|k| UnixListener::bind(moe_acp::hold::sock_path(k)).unwrap()).collect();
    let actor = HostActor::start({
        let mut host = Host::new();
        for (i, k) in keys.iter().enumerate() {
            host.sessions.push(session(i as u64 + 1, k));
        }
        host
    });
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    let ids: Vec<u64> = (1..=keys.len() as u64).collect();
    // Path one: the launch's resume.
    for id in &ids {
        let id = *id;
        h.post(move |host| host.reattach(id));
    }
    // Hold the actor so the second ask runs after every attach has reached its holder but before any landing is taken: the order of the
    // log (two "reattaching to held agent" within 5 ms). Without the guard the second ask would attach again here.
    let (release, held) = std::sync::mpsc::channel::<()>();
    h.post(move |_| {
        let _ = held.recv();
    });
    // Path two: the transcript load.
    for id in &ids {
        let id = *id;
        h.post(move |host| host.reattach(id));
    }
    // Each holder sees its first attach (`alive()` probes connect and hang up without a word; an attach writes its hello line).
    let mut first = [false; 3];
    for (seen, l) in first.iter_mut().zip(&holders) {
        while !*seen {
            let (stream, _) = l.accept().unwrap();
            let mut hello = String::new();
            std::io::BufRead::read_line(&mut std::io::BufReader::new(stream), &mut hello).unwrap();
            *seen = hello.contains("\"attach\"");
        }
    }
    release.send(()).unwrap();
    // Every session ends with one attach landed: its client is set and the in-flight mark is gone.
    loop {
        if h.test_read("landed", |host| host.sessions.iter().all(|s| s.client.is_some() && !s.reattaching)).unwrap() {
            break;
        }
        let next = smol::block_on(smol::future::or(async { changes.next().await }, async {
            smol::Timer::after(std::time::Duration::from_secs(30)).await;
            None
        }));
        assert!(next.is_some(), "the reattaches never landed");
    }
    // Both asks are done on the actor and every connect has completed: nothing but the first attach may be left at the holders.
    h.test_read("barrier", |_| ()).unwrap();
    for (k, l) in keys.iter().zip(&holders) {
        l.set_nonblocking(true).unwrap();
        let mut more = 0;
        while let Ok((stream, _)) = l.accept() {
            stream.set_nonblocking(false).unwrap();
            let mut hello = String::new();
            std::io::BufRead::read_line(&mut std::io::BufReader::new(stream), &mut hello).unwrap();
            more += usize::from(hello.contains("\"attach\""));
        }
        assert_eq!(more, 0, "holder {k} saw a second attach");
    }
    let _ = std::fs::remove_dir_all(&home);
}

/// ADR 0031/0032: the close of a replaced connection is not the agent's exit and raises no detach. Its `Exited` arrives under the old
/// generation and the Host refuses it: the session keeps its client, no error item. The same event on the current generation
/// does detach (so the test tells the two apart).
#[test]
fn a_replaced_connection_closing_is_neither_an_exit_nor_a_detach() {
    let _one = lock();
    let fake = Fake::start("moe-565-replaced");
    let mut host = Host::new();
    let mut s = session(1, "r1");
    s.client = Some(fake.client.clone());
    s.running = true;
    host.sessions.push(s);
    let lang = moe_i18n::Lang::detect();
    let old = host.sessions[0].connection.generation();
    host.sessions[0].connection.advance();
    let items = host.sessions[0].t.items.len();
    let taken = host.take_event(1, old, moe_acp::Event::Exited("boom".into()), lang);
    assert!(taken.is_none(), "an event of the replaced connection is dropped");
    let s = &host.sessions[0];
    assert!(s.client.is_some() && s.running && s.acp_id.is_some(), "no detach, no exit: the session is untouched");
    assert_eq!(s.t.items.len(), items, "no error item");
    // The current connection ending is a real exit and does reach the session.
    let now = host.sessions[0].connection.generation();
    assert!(host.take_event(1, now, moe_acp::Event::Exited("boom".into()), lang).is_some());
    assert!(host.sessions[0].client.is_none(), "the current connection's end is taken");
}

/// A prompt sent while the attach is in flight waits in the queue (no second holder, nothing sent to a client that is not there) and goes
/// out to the agent when the attach lands, once.
#[test]
fn a_prompt_sent_during_the_reattach_reaches_the_agent_when_it_lands() {
    let _one = lock();
    let fake = Fake::start("moe-565-prompt");
    let actor = HostActor::start({
        let mut host = Host::new();
        let mut s = session(1, "p565");
        s.acp_id = Some(fake.acp.clone());
        s.cwd = fake.dir.to_path_buf();
        s.reattaching = true;
        host.sessions.push(s);
        host
    });
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    h.post(|host| host.send_prompt(1, "hello during the reattach".into(), vec![], vec![], None));
    let (queued, allowed) = h.test_read("state", |host| (host.session(1).unwrap().queue.len(), host.connect_allowed(1))).unwrap();
    assert!(queued == 1 && !allowed, "queued, and no holder spawned over the attach: queued={queued} allowed={allowed}");
    assert_eq!(fake.prompts(), "", "nothing reaches an agent that is not linked yet");
    let generation = h.test_call("gen", |host| host.session(1).unwrap().connection.generation()).unwrap();
    let attached = Some(Ok(landing(&fake)));
    h.post(move |host| host.reattach_landed(1, generation, attached));
    wait_turn_end(&h, &mut changes, 1);
    let sent = fake.prompts();
    assert_eq!(sent.matches("hello during the reattach").count(), 1, "delivered once: {sent}");
}

/// ADR 0066 through the real landing: a notice for a coordinator that is still reattaching stays queued, and the landing wakes the
/// coordinator with it exactly once.
#[test]
fn a_notice_during_the_reattach_waits_for_the_ready_coordinator() {
    let _one = lock();
    moe_host::store::flush();
    let fake = Fake::start("moe-565-notice");
    let project = fake.dir.to_path_buf();
    let actor = HostActor::start({
        let mut host = Host::new();
        let mut s = session(2, "coord-565");
        s.role = "coordinator".into();
        s.acp_id = Some(fake.acp.clone());
        s.cwd = project.clone();
        s.reattaching = true;
        host.sessions.push(s);
        host
    });
    let h = actor.handle();
    let mut changes = h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
    let p = project.clone();
    h.post(move |host| host.notify_coordinator(&p, "card #565 needs you".into(), true));
    let held = h.test_read("held", |host| host.coord_queue.get(&2).cloned().unwrap_or_default()).unwrap();
    assert_eq!(held, ["URGENT: card #565 needs you"], "kept for the coordinator, not lost");
    assert_eq!(fake.prompts(), "");
    let generation = h.test_call("gen", |host| host.session(2).unwrap().connection.generation()).unwrap();
    let attached = Some(Ok(landing(&fake)));
    h.post(move |host| host.reattach_landed(2, generation, attached));
    wait_turn_end(&h, &mut changes, 2);
    assert_eq!(fake.prompts().matches("card #565 needs you").count(), 1, "{}", fake.prompts());
    assert!(h.test_read("queue", |host| host.coord_queue.get(&2).is_none_or(Vec::is_empty)).unwrap());
}
