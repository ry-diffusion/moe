//! The new app over the local channel (ADR 0139), both ends in one process of its own: it opens connected with no pairing, says when no Moe is
//! open, comes back when one is, and no network socket exists at any moment.

use std::sync::Arc;
use std::time::{Duration, Instant};

use moe_acp::AgentKind;
use moe_core::Level;
use moe_daemon::auth::{Auth, AuthConfig, system_clock};
use moe_daemon::local::{LocalServer, open_with};
use moe_daemon::remote::Remote;
use moe_host::actor::HostActor;
use moe_host::host::Host;
use moe_host::hub::Hub;
use moe_host::ownership::{Owner, Ownership, acquire};
use moe_i18n::Lang;
use moe_rune::app::{State, app};
use moe_rune::bare::Bare;
use moe_rune::model::Event;
use moe_rune::writes::End;
use moe_rune_app::this_computer;
use rune::{Env, Key, Mods, Runtime};

use crate::common::alone;

#[test]
fn the_app_opens_connected_and_follows_the_owner_with_no_network_socket() {
    alone(
        "local_channel::the_app_opens_connected_and_follows_the_owner_with_no_network_socket",
        scenario,
    );
}

#[test]
fn what_is_done_to_sessions_is_taken_by_a_real_host() {
    alone(
        "local_channel::what_is_done_to_sessions_is_taken_by_a_real_host",
        session_actions,
    );
}

/// The TCP and UDP sockets of this process, in any state.
fn network_sockets() -> Vec<String> {
    if cfg!(target_os = "linux") {
        let mine: Vec<String> = std::fs::read_dir("/proc/self/fd")
            .unwrap()
            .flatten()
            .filter_map(|e| std::fs::read_link(e.path()).ok())
            .filter_map(|l| {
                let l = l.to_string_lossy().into_owned();
                Some(l.strip_prefix("socket:[")?.strip_suffix(']')?.to_string())
            })
            .collect();
        ["tcp", "tcp6", "udp", "udp6"]
            .iter()
            .filter_map(|t| std::fs::read_to_string(format!("/proc/self/net/{t}")).ok())
            .flat_map(|t| t.lines().skip(1).map(str::to_string).collect::<Vec<_>>())
            .filter(|l| {
                let inode = l.split_whitespace().nth(9);
                inode.is_some_and(|i| mine.iter().any(|m| m == i))
            })
            .collect()
    } else {
        let pid = std::process::id().to_string();
        let out = std::process::Command::new("lsof")
            .args(["-nP", "-a", "-p", &pid, "-i"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.lines().skip(1).map(str::to_string).collect()
    }
}

pub(super) struct Moe {
    _server: LocalServer,
    _owner: Ownership,
    pub(super) remote: Arc<Remote>,
    actor: HostActor,
}

fn moe(title: &str) -> Moe {
    moe_with(&[title])
}

pub(super) fn moe_with(titles: &[&str]) -> Moe {
    const { assert!(moe_host::IN_MEMORY_STORE, "never on moe.db") };
    let mut host = Host::new();
    host.headless = true;
    // The window speaks the language of the Host of its computer.
    host.set_lang(Lang::PtBr);
    for title in titles {
        let id = host.insert_session(
            AgentKind::Claude,
            "/exemplo".into(),
            None,
            None,
            Level::default(),
            "default",
        );
        host.session_mut(id).unwrap().title = (*title).into();
    }
    let actor = HostActor::start(host);
    let (h, hub) = (actor.handle(), Hub::default());
    let (served, shell) = (hub.clone(), Default::default());
    h.set_hook(move |host| host.serve_hub_headless(&served, &shell));
    let wake = h.clone();
    hub.set_waker(move || wake.wake());
    let auth = Auth::new(
        moe_db::Db::memory().unwrap(),
        system_clock(),
        AuthConfig::default(),
        None,
    );
    let owner = acquire(&moe_db::data_dir(), Owner::Desktop).unwrap();
    let remote = Remote::headless(auth, hub, Arc::new(Vec::new));
    let server = open_with(&owner, &remote).unwrap();
    Moe {
        _server: server,
        _owner: owner,
        remote,
        actor,
    }
}

/// Frames until `what` is on screen.
fn until(rt: &mut Runtime<State>, what: &str) {
    let end = Instant::now() + Duration::from_secs(20);
    let words = |rt: &Runtime<State>| {
        rt.elements()
            .iter()
            .filter(|e| !e.exiting)
            .map(|e| format!("{:?} {:?} {:?}\n", e.key, e.label, e.text))
            .collect::<String>()
    };
    while !words(rt).contains(what) {
        assert!(Instant::now() < end, "{what} never came:\n{}", words(rt));
        std::thread::sleep(Duration::from_millis(10));
        rt.frame(0.01);
    }
}

fn scenario() {
    // The check itself sees a port when there is one.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    assert_eq!(network_sockets().len(), 1);
    drop(port);

    let first = moe("Sessão de exemplo");
    let window = || {
        let here = this_computer("Este computador".into(), moe_host::local::my_socket());
        app(State::new(Lang::PtBr, vec![here]))
            .headless_runtime((1200.0, 800.0), Env::new(false, 1.0))
    };
    let (mut a, mut b) = (window(), window());
    until(&mut a, "Sessão de exemplo");
    until(&mut b, "Sessão de exemplo");
    assert_eq!(network_sockets(), Vec::<String>::new());

    drop(first);
    until(&mut a, "O Moe não está aberto");
    until(&mut a, "connection-open");
    let _second = moe("Depois de reabrir");
    until(&mut a, "Depois de reabrir");
    until(&mut b, "Depois de reabrir");
    assert_eq!(network_sockets(), Vec::<String>::new());
}

/// Of each session of the Host: its key, its title, whether it is archived, and its role.
type Listed = Vec<(String, String, bool, String)>;

/// Turns until the Host has it so, with nothing refused on the way.
fn host_has(w: &mut Bare, moe: &Moe, what: &str, so: impl Fn(&Listed) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let list = moe.actor.handle().test_read("list", |h| {
            let one = |s: &moe_host::session::Session| {
                (s.key.clone(), s.title.clone(), s.archived, s.role.clone())
            };
            h.sessions.iter().map(one).collect::<Listed>()
        });
        let list = list.unwrap();
        let told = &w.model.notices;
        let done = |n: &moe_rune::writes::Notice| matches!(n.end, End::Done { .. });
        assert!(told.iter().all(done), "{what}: {told:?}");
        // The window has what the Host says of them too: the next action is about that.
        let known = |s: &(String, String, bool, String)| {
            let here = w.model.session(&s.0);
            here.is_some_and(|i| moe_rune::tree::archived(i) == s.2)
        };
        if so(&list) && w.model.pending.is_empty() && list.iter().all(known) {
            return;
        }
        assert!(Instant::now() < end, "{what}: {list:?}");
        std::thread::sleep(Duration::from_millis(5));
        w.wait(0.005);
    }
}

/// What the local channel lets this app do. That the Host takes every action is in `actions.rs`.
fn session_actions() {
    let moe = moe_with(&["Dois", "Um"]);
    let here = this_computer("Este computador".into(), moe_host::local::my_socket());
    let w = &mut Bare::new(State::new(Lang::PtBr, vec![here]));
    host_has(w, &moe, "both", |l| l.len() == 2);
    let key = |title: &str| {
        let all = w.model.listed().iter();
        let mut of = all.filter(|s| s.title == title);
        of.next().unwrap().session_id.clone()
    };
    let (one, two) = (key("Um"), key("Dois"));
    let out = |list: &Listed| {
        let archived = list.iter().filter(|s| s.2);
        archived.map(|s| s.1.clone()).collect::<Vec<_>>()
    };

    w.send(Event::Open(one.clone()));
    w.act("session-archive");
    host_has(w, &moe, "archive", |l| out(l) == ["Um"]);
    w.key(Key::Command('z'), Mods::CMD);
    host_has(w, &moe, "undo", |l| out(l).is_empty());
    w.act("session-rename");
    w.title(Some("Outro nome"));
    let named = |l: &Listed| l.iter().any(|s| s.0 == one && s.1 == "Outro nome");
    host_has(w, &moe, "rename", named);
    w.act("session-copy");
    host_has(w, &moe, "copy", |_| true);
    assert_eq!(w.told("Conversa copiada como Markdown"), 1);
    w.act("session-orchestrator");
    let leads = |l: &Listed| l.iter().any(|s| s.0 == one && s.3 == "coordinator");
    host_has(w, &moe, "orchestrator", leads);
    w.send(Event::Open(two.clone()));
    w.act("session-fork");
    host_has(w, &moe, "fork", |l| l.len() == 3);
    w.send(Event::Open(two.clone()));
    w.act("session-delete");
    w.yes();
    let gone = |l: &Listed| l.len() == 2 && l.iter().all(|s| s.0 != two);
    host_has(w, &moe, "delete", gone);
}
