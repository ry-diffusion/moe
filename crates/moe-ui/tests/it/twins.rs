//! The same project on two machines (MOE-1609): one row with the conversations of both, where the new ones start, and what waits for a machine
//! that is off.

use moe_proto::Command;
use moe_proto::client::Link;
use moe_ui::app::{State, app};
use moe_ui::fixture::{Scenario, TestHost, window};
use rune::{Env, Key, KeyEvent, Runtime};

const FRAME: f64 = 1.0 / 60.0;
const SHOP: &str = "/exemplo/proj-a";
const WIDE: (f32, f32) = (1200.0, 4000.0);

/// Two Moes of one account, with the first project in both. The window is at the computer of the first.
fn two() -> (TestHost, TestHost) {
    let host = |name| {
        let host = TestHost::new(Scenario::Ready).of(name);
        host.of_repository(SHOP, "exemplo.test/ana/loja")
    };
    let (um, dois) = (host("um"), host("dois"));
    um.on_the_line(&[("d-1", "Dois")]);
    (um, dois)
}

fn state(um: &TestHost, dois: &TestHost) -> State {
    let mut state = window(vec![um.named("Um")]);
    let far = dois.clone();
    state.goes_through(Box::new(move |_| far.named("").connect));
    state
}

fn open(state: State, size: (f32, f32)) -> Runtime<State> {
    let mut rt = app(state).headless_runtime(size, Env::new(false, 1.0));
    run(&mut rt, 1.0);
    rt
}

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn keys(rt: &Runtime<State>) -> Vec<String> {
    let all = rt.elements();
    let all = all.iter().filter(|e| !e.exiting);
    all.filter_map(|e| e.key.as_ref().map(ToString::to_string))
        .collect()
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

fn words(rt: &Runtime<State>) -> String {
    let all = rt.elements();
    let all = all.iter().filter(|e| !e.exiting);
    all.map(|e| format!("{:?} {:?}\n", e.label, e.text))
        .collect()
}

fn click(rt: &mut Runtime<State>, key: &str) {
    assert!(has(rt, key), "{key} is missing: {:#?}", keys(rt));
    rt.click(key);
    run(rt, 0.5);
}

/// The conversations that were started there: the folder and the words of each.
fn started(host: &TestHost) -> Vec<(String, Option<String>)> {
    let all = host.wrote().into_iter();
    all.filter_map(|c| match c {
        Command::NewSession { cwd, prompt, .. } => Some((cwd, prompt)),
        _ => None,
    })
    .collect()
}

fn down() -> Link {
    Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    }
}

/// The new conversations of the project start on the second machine.
fn on_dois(rt: &mut Runtime<State>) {
    click(rt, &format!("project-more-{SHOP}"));
    click(rt, "project-runs-on");
    click(rt, "runs-on-1");
}

#[test]
fn a_project_of_both_has_one_row_with_the_conversations_of_both() {
    let (um, dois) = two();
    let rt = open(state(&um, &dois), WIDE);
    for key in [
        "project-/exemplo/proj-a",
        "session-um-s0",
        "m1-session-dois-s0",
        "rail-/exemplo/proj-a",
        // The others have no repository, so each machine has its own.
        "project-/exemplo/proj-b",
        "m1-project-/exemplo/proj-b",
    ] {
        assert!(has(&rt, key), "{key}: {:#?}", keys(&rt));
    }
    for key in ["m1-project-/exemplo/proj-a", "m1-rail-/exemplo/proj-a"] {
        assert!(!has(&rt, key), "{key}");
    }
    // The one of the other machine says where it runs.
    assert!(words(&rt).contains("Dois"), "{}", words(&rt));
}

#[test]
fn new_conversations_start_where_the_project_was_put_and_the_old_ones_stay() {
    let (um, dois) = two();
    let mut rt = open(state(&um, &dois), WIDE);
    click(&mut rt, &format!("new-in-{SHOP}"));
    assert_eq!(started(&um), [(SHOP.to_string(), None)]);

    on_dois(&mut rt);
    let chose =
        |c: &Command| matches!(c, Command::RunProjectHere { project, .. } if project == SHOP);
    assert!(dois.wrote().iter().any(chose) && !um.wrote().iter().any(chose));
    assert!(has(&rt, "session-um-s0"), "it stays where it runs");
    assert!(!has(&rt, "project-/exemplo/proj-a"), "its row went");
    assert!(has(&rt, "m1-project-/exemplo/proj-a"));

    // The machine is taken up with a press on the row, and the plus is there.
    click(&mut rt, "m1-project-/exemplo/proj-a");
    assert_eq!(rt.state.model.connection, 1);
    click(&mut rt, &format!("new-in-{SHOP}"));
    assert_eq!(started(&dois), [(SHOP.to_string(), None)]);
    assert_eq!(started(&um).len(), 1);
}

#[test]
fn what_is_asked_of_a_machine_that_is_off_waits_for_it() {
    let (um, dois) = two();
    let mut rt = open(state(&um, &dois), WIDE);
    on_dois(&mut rt);
    click(&mut rt, "m1-project-/exemplo/proj-a");
    dois.link(down());
    run(&mut rt, 0.5);
    click(&mut rt, &format!("new-in-{SHOP}"));
    assert!(started(&dois).is_empty());
    assert!(
        words(&rt).contains("Dois está sem ligação"),
        "{}",
        words(&rt)
    );
    rt.key(KeyEvent::from(Key::Text("arruma o frete".into())));
    run(&mut rt, 0.1);
    click(&mut rt, "waits-wait");
    assert!(has(&rt, "waits-0"), "{:#?}", keys(&rt));
    assert!(words(&rt).contains("Espera Dois"));
    assert!(
        started(&um).is_empty(),
        "it never changes machine by itself"
    );

    // What waits is there in the next run.
    let kept = rt.state.seen().pages.expect("the lists came");
    assert!(kept.contains("arruma o frete"), "{kept}");

    dois.link(Link::Connected { head_seq: 1 });
    run(&mut rt, 1.0);
    let said = (SHOP.to_string(), Some("arruma o frete".to_string()));
    assert_eq!(started(&dois), [said]);
    assert!(!has(&rt, "waits-0"));
    assert!(words(&rt).contains("A máquina voltou"), "{}", words(&rt));
}

#[test]
fn the_person_may_run_it_here_instead_and_the_project_stays_where_it_was() {
    let (um, dois) = two();
    let mut rt = open(state(&um, &dois), WIDE);
    on_dois(&mut rt);
    click(&mut rt, "m1-project-/exemplo/proj-a");
    dois.link(down());
    run(&mut rt, 0.5);
    click(&mut rt, &format!("new-in-{SHOP}"));
    rt.key(KeyEvent::from(Key::Text("arruma o frete".into())));
    run(&mut rt, 0.1);
    click(&mut rt, "waits-on-0");
    let said = (SHOP.to_string(), Some("arruma o frete".to_string()));
    assert_eq!(started(&um), [said]);
    assert_eq!(rt.state.model.connection, 0);
    dois.link(Link::Connected { head_seq: 1 });
    run(&mut rt, 1.0);
    assert!(started(&dois).is_empty(), "it does not start twice");
    assert!(has(&rt, "m1-project-/exemplo/proj-a") || has(&rt, "project-/exemplo/proj-a"));
}

#[test]
fn one_that_does_not_start_stays_with_its_words() {
    let (um, dois) = two();
    let mut rt = open(state(&um, &dois), WIDE);
    on_dois(&mut rt);
    click(&mut rt, "m1-project-/exemplo/proj-a");
    dois.link(down());
    run(&mut rt, 0.5);
    click(&mut rt, &format!("new-in-{SHOP}"));
    rt.key(KeyEvent::from(Key::Text("arruma o frete".into())));
    run(&mut rt, 0.1);
    click(&mut rt, "waits-wait");
    dois.set(Scenario::Refuses);
    dois.link(Link::Connected { head_seq: 1 });
    run(&mut rt, 1.0);
    assert!(has(&rt, "waits-0"), "{:#?}", keys(&rt));
    assert!(words(&rt).contains("Não começou"), "{}", words(&rt));
    let tries = started(&dois).len();
    run(&mut rt, 5.0);
    assert_eq!(started(&dois).len(), tries, "it does not try by itself");
    click(&mut rt, "waits-0");
    click(&mut rt, "waits-forget");
    assert!(!has(&rt, "waits-0"));
}

/// Asks the second machine, which is off, for this.
fn ask(rt: &mut Runtime<State>, what: &str) {
    click(rt, &format!("new-in-{SHOP}"));
    rt.key(KeyEvent::from(Key::Text(what.into())));
    run(rt, 0.1);
    click(rt, "waits-wait");
}

#[test]
fn the_one_that_is_looked_at_stays_while_the_other_leaves_and_each_goes_once() {
    let (um, dois) = two();
    let mut rt = open(state(&um, &dois), WIDE);
    on_dois(&mut rt);
    click(&mut rt, "m1-project-/exemplo/proj-a");
    dois.link(down());
    run(&mut rt, 0.5);
    ask(&mut rt, "primeiro");
    ask(&mut rt, "segundo");
    click(&mut rt, "waits-1");
    dois.link(Link::Connected { head_seq: 1 });
    run(&mut rt, 1.0);
    let words = |host: &TestHost| -> Vec<String> {
        let all = started(host).into_iter();
        all.filter_map(|(_, words)| words).collect()
    };
    assert_eq!(words(&dois), ["primeiro"], "the other is being looked at");
    assert!(!has(&rt, "waits-0") && has(&rt, "waits-1"));
    rt.key(KeyEvent::from(Key::Text(" e mais".into())));
    run(&mut rt, 0.1);
    click(&mut rt, "waits-wait");
    run(&mut rt, 1.0);
    assert_eq!(words(&dois), ["primeiro", "segundo e mais"]);
    assert!(!has(&rt, "waits-1"));
    assert!(started(&um).is_empty());
}

#[test]
fn what_was_being_written_is_there_again_after_something_else_opened_over_it() {
    let (um, dois) = two();
    let mut rt = open(state(&um, &dois), WIDE);
    on_dois(&mut rt);
    click(&mut rt, "m1-project-/exemplo/proj-a");
    dois.link(down());
    run(&mut rt, 0.5);
    click(&mut rt, &format!("new-in-{SHOP}"));
    rt.key(KeyEvent::from(Key::Text("arruma o frete".into())));
    run(&mut rt, 0.1);
    // A notification of the system takes the person to another conversation.
    rt.update(|s, tx| {
        s.go(tx.clock(), moe_ui::watch::Place::Session("um-s1".into()));
    });
    run(&mut rt, 0.5);
    assert!(!has(&rt, "waits-wait"));
    click(&mut rt, "m1-project-/exemplo/proj-a");
    click(&mut rt, &format!("new-in-{SHOP}"));
    click(&mut rt, "waits-wait");
    assert!(words(&rt).contains("arruma o frete"), "{}", words(&rt));
}

/// The next run of the window, with what this one kept and the other machine off since before it opened.
#[test]
fn the_next_run_still_knows_where_the_project_runs_and_what_waits() {
    let (um, dois) = two();
    let mut rt = open(state(&um, &dois), WIDE);
    on_dois(&mut rt);
    click(&mut rt, "m1-project-/exemplo/proj-a");
    dois.link(down());
    run(&mut rt, 0.5);
    ask(&mut rt, "arruma o frete");
    let kept = rt.state.seen().twins.expect("there is something to keep");
    drop(rt);

    um.away("d-1", true);
    let mut next = state(&um, &dois);
    moe_ui::twins::back(&mut next, &kept);
    let mut rt = open(next, WIDE);
    assert!(has(&rt, "waits-0"), "{:#?}", keys(&rt));
    click(&mut rt, &format!("new-in-{SHOP}"));
    assert!(started(&um).is_empty(), "it runs on the other one");
    assert!(
        words(&rt).contains("Dois está sem ligação"),
        "{}",
        words(&rt)
    );
}

#[test]
fn a_phone_has_it_once_and_says_where_it_runs() {
    let (um, dois) = two();
    let mut rt = open(state(&um, &dois), (390.0, 844.0));
    click(&mut rt, "nav-projects");
    assert!(has(&rt, "projects-one-/exemplo/proj-a"));
    assert!(!has(&rt, "m1-projects-one-/exemplo/proj-a"));
    click(&mut rt, "projects-one-/exemplo/proj-a");
    click(&mut rt, "projects-runs-on");
    assert!(has(&rt, "runs-on-0") && has(&rt, "runs-on-1"));
}
