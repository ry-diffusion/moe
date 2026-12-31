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
use moe_host::ws_client::{Secret, WsConfig};
use moe_i18n::Lang;
use moe_rune::app::{State, app};
use moe_rune_app::{connection, pair_to_read};
use rune::{Env, Runtime};

const CHILD: &str = "MOE_TEST_RUNE_CHILD";
const NAME: &str = "real_host::a_session_and_its_conversation_come_from_a_real_host";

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

fn shown(rt: &Runtime<State>) -> String {
    let one = |e: &rune::ElementInfo| format!("{:?} {:?} {:?}\n", e.key, e.label, e.text);
    rt.elements().iter().map(one).collect()
}

/// Frames until `what` is on screen.
fn until(rt: &mut Runtime<State>, what: &str) {
    let end = Instant::now() + Duration::from_secs(20);
    while !shown(rt).contains(what) {
        assert!(Instant::now() < end, "{what} never came:\n{}", shown(rt));
        std::thread::sleep(Duration::from_millis(10));
        rt.frame(0.01);
    }
}

fn words(text: &str) -> Item {
    Item::User {
        text: text.into(),
        images: vec![],
        files: vec![],
        at: 0,
        system: None,
    }
}

fn scenario() {
    const { assert!(moe_host::IN_MEMORY_STORE, "never on moe.db") };
    let mut host = Host::new();
    host.headless = true;
    host.add_project("/exemplo".into());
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
    // More than a page, so the first part comes only when it is scrolled to.
    s.t.items = (0..400).map(|n| words(&format!("Linha {n}"))).collect();
    // The words of an answer are one row; a chapter keeps the rest apart.
    s.t.items.push(Item::Chapter {
        title: "Fim da parte".into(),
    });
    s.t.items.push(words("Olá, coração"));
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
    // The local channel gives control with no pairing; here a device that has it stands for that.
    let (code, _) = auth.issue_code(Scope::Control).unwrap();
    let here = std::net::Ipv4Addr::LOCALHOST.into();
    let controls = auth.pair(here, code.expose(), "local").unwrap().token;
    let controls = Secret::new(controls.expose());
    let server = net::start(hub, 0, Config::new(auth, Role::Main)).unwrap();

    let opened = |token: Secret| {
        let cfg = WsConfig::new(server.addr().to_string(), token);
        let state = State::new(Lang::PtBr, vec![connection(cfg)]);
        let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0));
        until(&mut rt, "Sessão de exemplo");
        rt.click(&format!("session-{key}"));
        until(&mut rt, "Olá, coração");
        rt
    };
    let mut rt = opened(token);

    // Live: an answer grows and a step brings a change and a picture.
    let live = move |act: fn(&mut moe_core::Transcript)| {
        let done = h.test_call("live", move |host| {
            act(&mut host.session_mut(id).unwrap().t)
        });
        done.unwrap();
        h.wake();
    };
    live(|t| {
        t.items.push(Item::Agent {
            text: "Vou".into(),
            images: vec![],
        });
    });
    until(&mut rt, "Some(\"Vou\")");
    live(|t| {
        if let Some(Item::Agent { text, .. }) = t.items.last_mut() {
            text.push_str(" mudar a loja");
        }
    });
    until(&mut rt, "Vou mudar a loja");
    live(|t| {
        let mut edit = moe_rune::fixture::tool(
            "e1",
            "edit",
            "Edit /exemplo/loja.rs",
            moe_core::ToolStatus::Done,
        );
        edit.diffs = vec![moe_core::Diff {
            path: "/exemplo/loja.rs".into(),
            old: Some("antes".into()),
            new: "depois".into(),
            at: None,
        }];
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30"><rect width="40" height="30" fill="red"/></svg>"#;
        edit.images = vec![moe_core::Img::new("image/svg+xml", svg.to_vec())];
        t.items.push(Item::Tool(edit));
    });
    until(&mut rt, "tool-403");
    rt.click("tool-403");
    until(&mut rt, "+ depois");
    // The bytes of a picture need control (ADR 0064): a device that only reads is told that there is none for it.
    until(&mut rt, "Imagem indisponível");
    // Not saved yet, and it comes: a live picture is asked for as soon as its step is on screen.
    let mut local = opened(controls);
    until(&mut local, "tool-403");
    local.click("tool-403");
    until(&mut local, "Imagem 1");

    // What the agent asks is answered by who may, and a device that only reads is told why not; what it wrote stays with it.
    live(|t| t.items.push(moe_rune::fixture::wants_to_run()));
    until(&mut rt, "perm-option-0");
    rt.click("perm-option-0");
    until(&mut rt, "A resposta não foi enviada");
    assert!(shown(&rt).contains("perm-option-0"));
    let field = format!("composer-text-{key}");
    rt.click(&field);
    rt.key(rune::KeyEvent::from(rune::Key::Text("olá, à ação".into())));
    rt.key(rune::KeyEvent::from(rune::Key::Enter));
    until(&mut rt, "A mensagem não foi enviada");
    let written = rt.state.model.draft().map(|d| d.text.text.clone());
    assert_eq!(written.as_deref(), Some("olá, à ação"));
    rt.click("composer-machine");
    // What this device may not read of the project's tasks is not said there, and the computers are.
    until(&mut rt, "machine-set");
    rt.key(rune::KeyEvent::from(rune::Key::Escape));
    // Neither the model nor the mode is offered to it.
    assert!(!shown(&rt).contains("composer-mode"));
    until(&mut local, "perm-option-0");
    local.click("perm-option-0");
    let end = Instant::now() + Duration::from_secs(20);
    while shown(&rt).contains("perm-option-0") {
        assert!(Instant::now() < end, "the answer never came");
        std::thread::sleep(Duration::from_millis(10));
        rt.frame(0.01);
        local.frame(0.01);
    }

    // The part before the first page.
    let first = |rt: &Runtime<State>| shown(rt).contains("\"Linha 0\"");
    let end = Instant::now() + Duration::from_secs(20);
    while !first(&rt) {
        assert!(
            Instant::now() < end,
            "the start never came:\n{}",
            shown(&rt)
        );
        rt.wheel(800.0, 400.0, 3_000.0);
        std::thread::sleep(Duration::from_millis(5));
        rt.frame(0.01);
    }
}
