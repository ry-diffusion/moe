//! Every machine of the person at once in one window (ADR 0233): the lists together, one that falls, and what stays of each.

use moe_proto::client::Link;
use moe_proto::{Event, SessionInfo, SessionStatus};
use moe_ui::app::{Connection, State, app};
use moe_ui::bare::Bare;
use moe_ui::fixture::{ITEMS, Scenario, TestHost, item, window};
use moe_ui::model::Event as Do;
use rune::{Env, Runtime};

const FRAME: f64 = 1.0 / 60.0;

/// Two Moes with the same projects and other conversations.
fn two() -> (TestHost, TestHost) {
    let host = || TestHost::new(Scenario::Ready);
    (host().of("um"), host().of("dois"))
}

/// The window is at the computer of the first, and reaches the second from there.
fn on(um: &TestHost, dois: &TestHost) -> State {
    let far = Connection {
        open_host: None,
        ..dois.named("Dois")
    };
    window(vec![um.named("Um"), far])
}

fn open(state: State, size: (f32, f32)) -> Runtime<State> {
    let mut rt = app(state).headless_runtime(size, Env::new(false, 1.0));
    run(&mut rt, 0.5);
    rt
}

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil().max(2.0) as usize {
        rt.frame(FRAME);
    }
}

fn dump(rt: &Runtime<State>) -> String {
    let all = rt.elements();
    let all = all.iter().filter(|e| !e.exiting);
    all.map(|e| format!("{:?} {:?} {:?}\n", e.key, e.label, e.text))
        .collect()
}

#[track_caller]
fn see(rt: &Runtime<State>, there: &[&str], gone: &[&str]) {
    let words = dump(rt);
    for part in there {
        assert!(words.contains(part), "{part} is missing:\n{words}");
    }
    for part in gone {
        assert!(!words.contains(part), "{part} is there:\n{words}");
    }
}

fn down() -> Link {
    Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    }
}

fn up() -> Link {
    Link::Connected { head_seq: 1 }
}

/// A conversation of the list of this Moe, as another window would change it.
fn first(of: &str, status: SessionStatus) -> SessionInfo {
    let mut s = moe_ui::fixture::session(0);
    (s.session_id, s.status) = (format!("{of}-s0"), status);
    s.title = "Conversa mudada".into();
    s
}

#[test]
fn the_lists_of_both_are_together_each_under_its_name() {
    let (um, dois) = two();
    let rt = open(on(&um, &dois), (1200.0, 4000.0));
    assert_eq!((um.connected(), dois.connected()), (1, 1));
    see(
        &rt,
        &[
            "machine-0",
            "machine-1",
            "session-um-s0",
            "m1-session-dois-s0",
            "Dois",
        ],
        &["Sem ligação agora"],
    );
}

#[test]
fn two_machines_with_the_same_folder_have_two_rows() {
    let (um, dois) = two();
    let rt = open(on(&um, &dois), (1200.0, 4000.0));
    let all = rt.elements();
    let keys: Vec<_> = all.iter().filter_map(|e| e.key.clone()).collect();
    for key in ["project-/exemplo/proj-a", "m1-project-/exemplo/proj-a"] {
        let count = keys.iter().filter(|k| k.as_str() == key).count();
        assert_eq!(count, 1, "{key}");
    }
    for key in ["rail-/exemplo/proj-a", "m1-rail-/exemplo/proj-a"] {
        assert!(keys.iter().any(|k| k.as_str() == key), "{key}");
    }
}

#[test]
fn one_that_falls_says_it_and_keeps_what_was_read_and_the_other_goes_on() {
    let (um, dois) = two();
    let mut rt = open(on(&um, &dois), (1200.0, 4000.0));
    dois.link(down());
    run(&mut rt, 0.1);
    see(
        &rt,
        &["Sem ligação agora", "session-um-s0", "m1-session-dois-s0"],
        &["connection-trouble"],
    );
    // The one in use works as it did.
    um.emit(Event::SessionUpserted {
        session: first("um", SessionStatus::Idle),
    });
    rt.click("session-um-s0");
    run(&mut rt, 0.5);
    see(
        &rt,
        &["Conversa mudada", &format!("item-{}", ITEMS - 1)],
        &[],
    );
    dois.link(up());
    run(&mut rt, 0.1);
    see(&rt, &["m1-session-dois-s0"], &["Sem ligação agora"]);
    assert_eq!((um.connected(), dois.connected()), (1, 1));
    // And the other way around: the one in use falls, and the other does not notice.
    um.link(down());
    run(&mut rt, 0.1);
    see(&rt, &["connection-trouble", "m1-session-dois-s0"], &[]);
    rt.click("m1-session-dois-s0");
    run(&mut rt, 0.5);
    assert_eq!(rt.state.model.open.as_deref(), Some("dois-s0"));
    see(
        &rt,
        &[&format!("item-{}", ITEMS - 1)],
        &["connection-trouble"],
    );
}

#[test]
fn going_to_a_conversation_of_each_reads_each_once() {
    let (um, dois) = two();
    let mut rt = open(on(&um, &dois), (1200.0, 4000.0));
    rt.click("session-um-s0");
    run(&mut rt, 0.5);
    rt.click("m1-session-dois-s0");
    run(&mut rt, 0.5);
    assert_eq!(rt.state.model.connection, 1);
    see(&rt, &["session-dois-s0", "m0-session-um-s0"], &[]);
    // Neither would answer now: what is shown is what was read.
    um.set(Scenario::NoAnswer);
    dois.set(Scenario::NoAnswer);
    rt.click("m0-session-um-s0");
    run(&mut rt, 0.1);
    assert_eq!(rt.state.model.open.as_deref(), Some("um-s0"));
    see(
        &rt,
        &[&format!("item-{}", ITEMS - 1)],
        &["conversation-loading"],
    );
    assert_eq!((um.connected(), dois.connected()), (1, 1));
}

#[test]
fn back_and_forward_go_from_one_machine_to_the_other() {
    let (um, dois) = two();
    let mut rt = open(on(&um, &dois), (1200.0, 4000.0));
    rt.click("session-um-s0");
    run(&mut rt, 0.3);
    rt.click("m1-session-dois-s0");
    run(&mut rt, 0.3);
    rt.click("session-dois-s1");
    run(&mut rt, 0.3);
    let at = |rt: &Runtime<State>| rt.state.model.open.clone().unwrap_or_default();
    for to in ["dois-s0", "um-s0"] {
        rt.click("back");
        run(&mut rt, 0.3);
        assert_eq!(at(&rt), to);
    }
    for to in ["dois-s0", "dois-s1"] {
        rt.click("forward");
        run(&mut rt, 0.3);
        assert_eq!(at(&rt), to);
    }
}

#[test]
fn what_comes_to_the_one_that_is_not_in_use_shows_and_what_waits_there_is_told() {
    let (um, dois) = two();
    let mut rt = open(on(&um, &dois), (1200.0, 4000.0));
    dois.emit(Event::SessionUpserted {
        session: first("dois", SessionStatus::Running),
    });
    run(&mut rt, 0.1);
    see(&rt, &["Conversa mudada"], &[]);
    let mut asks = first("dois", SessionStatus::Running);
    asks.title = "Pergunta de lá".into();
    asks.place.get_or_insert_default().waiting = true;
    dois.emit(Event::SessionUpserted { session: asks });
    rt.update(|s, _| s.home = true);
    run(&mut rt, 0.3);
    see(
        &rt,
        &["m1-home-talk-dois-s0", "proj-a · Pergunta de lá", "Dois · "],
        &[],
    );
    rt.click("m1-home-talk-dois-s0");
    run(&mut rt, 0.3);
    assert_eq!(rt.state.model.open.as_deref(), Some("dois-s0"));
    assert_eq!(rt.state.model.connection, 1);
}

/// Consequence review of MOE-1608: what is typed is kept by the number of the connection and the conversation, and here the keys of the
/// conversations are the same on both.
#[test]
fn what_is_typed_in_one_machine_is_not_in_the_other() {
    let (um, dois) = (
        TestHost::new(Scenario::Ready),
        TestHost::new(Scenario::Ready),
    );
    let mut w = Bare::new(on(&um, &dois));
    let words = |w: &Bare| w.model.draft().map(|d| d.text.text.clone());
    w.send(Do::Open("s1".into()));
    w.write("para o Um");
    w.send(Do::Connect(1));
    w.send(Do::Open("s1".into()));
    assert_eq!(words(&w).as_deref(), Some(""));
    w.write("para o Dois");
    w.send(Do::Connect(0));
    assert_eq!(words(&w).as_deref(), Some("para o Um"));
    w.send(Do::Connect(1));
    assert_eq!(words(&w).as_deref(), Some("para o Dois"));
}

#[test]
fn one_that_is_not_in_use_asks_for_nothing_but_lists() {
    let (um, dois) = two();
    let mut w = Bare::new(on(&um, &dois));
    w.send(Do::Connect(1));
    w.send(Do::Open("dois-s0".into()));
    w.send(Do::Connect(0));
    let before = dois.sent().len();
    // A whole conversation is not read for items that were lost while nobody looks.
    dois.emit(Event::ItemAppended {
        session_id: "dois-s0".into(),
        index: ITEMS + 50,
        item: item(0),
    });
    w.wait(30.0);
    let asked = dois.sent()[before..].to_vec();
    assert!(asked.is_empty(), "{asked:?}");
    w.send(Do::Connect(1));
    let asked = dois.sent()[before..].to_vec();
    let reads = asked
        .iter()
        .filter(|c| matches!(c, moe_proto::Command::GetTranscriptPage { .. }));
    assert_eq!(reads.count(), 1, "{asked:?}");
}

#[test]
fn the_search_finds_what_is_on_every_machine_and_says_which() {
    let (um, dois) = two();
    let mut w = Bare::new(on(&um, &dois));
    w.act("search");
    w.look_for("dois");
    let keys = w.lines();
    assert!(
        keys.iter().any(|k| k.starts_with("session:dois-")),
        "{keys:?}"
    );
    w.look_for("proj-a");
    let keys = w.lines();
    for key in ["project:/exemplo/proj-a", "m1-project:/exemplo/proj-a"] {
        assert!(keys.iter().any(|k| k == key), "{key}: {keys:?}");
    }
}

#[test]
fn a_phone_has_the_projects_of_both_and_goes_into_each() {
    let (um, dois) = two();
    let mut rt = open(on(&um, &dois), (390.0, 844.0));
    rt.click("nav-projects");
    run(&mut rt, 0.5);
    see(
        &rt,
        &[
            "projects-one-/exemplo/proj-a",
            "m1-projects-one-/exemplo/proj-a",
        ],
        &[],
    );
    rt.click("m1-projects-one-/exemplo/proj-a");
    run(&mut rt, 0.5);
    assert_eq!(rt.state.model.connection, 1);
    assert_eq!(rt.state.within.as_deref(), Some("/exemplo/proj-a"));
    see(&rt, &["· Dois"], &[]);
    dois.link(down());
    rt.click("nav-up");
    run(&mut rt, 0.5);
    see(
        &rt,
        &["projects-one-/exemplo/proj-a", "connection-trouble"],
        &[],
    );
}

#[test]
fn what_the_last_run_left_is_gone_back_to_on_the_machine_it_is_on() {
    let (um, dois) = two();
    dois.set(Scenario::NoAnswer);
    let mut state = on(&um, &dois);
    state.back_to = Some(moe_ui::watch::Place::Session("dois-s1".into()));
    let mut w = Bare::new(state);
    assert_eq!(w.model.open, None, "it did not say what it has yet");
    assert_eq!(w.seen().place, None, "and what was kept still stands");
    dois.set(Scenario::Ready);
    dois.release(false);
    w.turn();
    assert_eq!(w.model.open.as_deref(), Some("dois-s1"));
    assert_eq!(w.model.connection, 1);
}

/// A Moe that reaches the others of the account by their ids.
fn through(hub: &TestHost, far: &TestHost) -> State {
    let mut state = window(vec![hub.named("Um")]);
    let far = far.clone();
    state.goes_through(Box::new(move |_| far.named("").connect));
    state
}

#[test]
fn how_each_machine_was_left_is_kept_by_its_id_and_one_that_did_not_come_loses_nothing() {
    let (um, dois) = two();
    um.on_the_line(&[("d-1", "Notebook")]);
    let mut state = through(&um, &dois);
    let kept = r#"{"pages": {"/exemplo/proj-a": {"on": "board"}},
        "machines": {
            "d-1": {"pages": {"/exemplo/proj-a": {"on": "inbox"}}, "folds": {"section-pinned": true}},
            "d-9": {"pages": {"/exemplo/proj-a": {"on": "talk", "id": "x"}}, "folds": {}}}}"#;
    moe_ui::kept::read(&mut state, kept);
    let texts = r#"[{"on": "d-1", "of": "/exemplo/proj-a", "copy": null, "path": "a.rs", "base": "1", "text": "2"}]"#;
    moe_ui::code::read_unsaved(&mut state, texts);
    let mut w = Bare::new(state);
    use moe_ui::kept::Page;
    let page = |w: &Bare| w.pages.get("/exemplo/proj-a").cloned();
    assert_eq!(page(&w), Some(Page::Board));
    assert!(w.unsaved.is_empty());
    w.send(Do::Connect(1));
    assert_eq!(page(&w), Some(Page::Inbox));
    assert_eq!(w.unsaved.len(), 1, "what was written there is there");
    let written = w.seen().pages.expect("the list came");
    for part in [r#""d-1":{"#, r#""d-9":{"#, r#""on":"inbox""#, r#""id":"x""#] {
        assert!(written.contains(part), "{part}: {written}");
    }
}

#[test]
fn one_that_is_off_at_the_start_is_connected_when_it_comes() {
    let (um, dois) = two();
    um.on_the_line(&[("d-1", "Notebook")]);
    um.away("d-1", true);
    let mut w = Bare::new(through(&um, &dois));
    assert_eq!(dois.connected(), 0);
    um.away("d-1", false);
    w.wait(25.0);
    assert_eq!(dois.connected(), 1);
    w.send(Do::Open("um-s0".into()));
    w.send(Do::Connect(1));
    assert!(w.rows().contains(&"session-dois-s0".to_string()));
}

#[test]
fn the_look_of_the_window_is_the_one_of_its_own_computer_whichever_is_in_use() {
    let (um, dois) = two();
    let mut w = Bare::new(on(&um, &dois));
    let own = |w: &Bare| w.model.own().map(|p| p.appearance.clone());
    let here = own(&w);
    assert!(here.is_some());
    w.send(Do::Connect(1));
    assert!(!w.model.local);
    assert_eq!(own(&w), here);
}
