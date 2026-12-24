//! The interface against a real Host over the real listener: an in-memory store, a throwaway HOME, made-up words.

use std::time::{Duration, Instant};

use moe_acp::AgentKind;
use moe_core::{Item, Level};
use moe_daemon::auth::{Auth, AuthConfig, system_clock};
use moe_daemon::cli::PairingWindow;
use moe_daemon::net::{self, Config, Role};
use moe_daemon::policy::Scope;
use moe_host::actor::HostActor;
use moe_host::host::Host;
use moe_host::hub::Hub;
use moe_host::ws_client::{WsClient, WsConfig};
use moe_i18n::Lang;
use moe_rune::app::{State, app};
use moe_rune_app::pair_to_read;
use rune::{Env, Runtime};

const CHILD: &str = "MOE_TEST_RUNE_CHILD";
const NAME: &str = "a_session_and_its_conversation_come_from_a_real_host";

#[test]
fn a_session_and_its_conversation_come_from_a_real_host() {
    if std::env::var_os(CHILD).is_some() {
        return scenario();
    }
    let home = moe_tmp::TempPath::new("rune-host", "");
    std::fs::create_dir_all(&*home).unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child
        .args(["--exact", NAME, "--nocapture"])
        .env(CHILD, "1")
        .env("HOME", &*home);
    for var in [
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
    ] {
        child.env_remove(var);
    }
    assert!(child.status().unwrap().success());
}

/// Frames until `what` is on screen.
fn until(rt: &mut Runtime<State>, what: &str) {
    let end = Instant::now() + Duration::from_secs(20);
    let words = |rt: &Runtime<State>| {
        rt.elements()
            .iter()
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
    const { assert!(moe_host::IN_MEMORY_STORE, "never on moe.db") };
    let mut host = Host::new();
    host.headless = true;
    let id = host.insert_session(
        AgentKind::Claude,
        "/exemplo".into(),
        None,
        None,
        Level::default(),
        "default",
    );
    let s = host.session_mut(id).unwrap();
    s.title = "Sessão de exemplo".into();
    s.t.items.push(Item::Agent {
        text: "Olá, coração".into(),
        images: vec![],
    });
    s.transcript_loaded = true;
    let key = s.key.clone();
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
    let writer = PairingWindow::open(&auth, Scope::Control, 0).unwrap();
    assert!(
        pair_to_read(&writer.addr().to_string(), writer.code()).is_err(),
        "a device that can write was taken"
    );
    let reader = PairingWindow::open(&auth, Scope::Read, 0).unwrap();
    let token = pair_to_read(&reader.addr().to_string(), reader.code()).unwrap();
    let server = net::start(hub, 0, Config::new(auth, Role::Main)).unwrap();

    let cfg = WsConfig::new(server.addr().to_string(), token);
    let state = State::new(
        Lang::PtBr,
        Box::new(move |waker| Box::new(WsClient::connect(cfg, Some(waker)))),
    );
    let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0));
    until(&mut rt, "Sessão de exemplo");
    rt.click(&format!("session-{key}"));
    until(&mut rt, "Olá, coração");
}
