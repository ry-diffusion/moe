//! How to begin, on a Moe nobody used yet (card MOE-1550).

use moe_proto::{Command, Preference};
use moe_ui::app::{State, app};
use moe_ui::fixture::{Scenario, TestHost, window};
use moe_ui::welcome::is_open;
use rune::{Env, Runtime};

const FRAME: f64 = 1.0 / 60.0;

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    run(rt, 0.6);
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    let all = rt.elements();
    let mut all = all.iter().filter(|e| !e.exiting);
    all.any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
}

fn open(scenario: Scenario) -> (TestHost, Runtime<State>) {
    let host = TestHost::new(scenario);
    let state = window(vec![host.named("a")]);
    let mut rt = app(state).headless_runtime((1200.0, 1600.0), Env::new(false, 1.0));
    run(&mut rt, 1.0);
    (host, rt)
}

fn chosen(host: &TestHost) -> Vec<Preference> {
    let all = host.wrote().into_iter();
    let one = |c| match c {
        Command::SetPreference { preference } => Some(preference),
        _ => None,
    };
    all.filter_map(one).collect()
}

#[test]
fn only_a_moe_nobody_used_begins_by_how_to() {
    assert!(is_open(&open(Scenario::New).1.state));
    // The first has projects, and the second is an older Host, or one where the person went on from it.
    assert!(!is_open(&open(Scenario::Ready).1.state));
    assert!(!is_open(&open(Scenario::Empty).1.state));
}

#[test]
fn an_engine_that_was_just_installed_is_seen_by_itself_and_is_the_one_of_new_conversations() {
    let (host, mut rt) = open(Scenario::New);
    click(&mut rt, "welcome-with-codex");
    assert!(says(&rt, "codex login") && says(&rt, "Fazer isso depois"));
    host.engine("codex", true, true);
    run(&mut rt, 6.0);
    assert!(!says(&rt, "codex login") && says(&rt, "Começar"));
    click(&mut rt, "welcome-done");
    assert!(!is_open(&rt.state));
    let codex = Preference::DefaultAgent("codex".into());
    assert_eq!(chosen(&host), [codex, Preference::Welcomed(true)]);
}

#[test]
fn what_does_not_work_is_not_chosen_and_it_does_not_insist() {
    let (host, mut rt) = open(Scenario::New);
    click(&mut rt, "welcome-with-agy");
    click(&mut rt, "welcome-done");
    assert_eq!(chosen(&host), [Preference::Welcomed(true)]);
    run(&mut rt, 6.0);
    assert!(!is_open(&rt.state));
    // It opens again when it is asked for.
    rt.click("more");
    run(&mut rt, 0.5);
    click(&mut rt, "more-welcome");
    assert!(is_open(&rt.state) && says(&rt, "Boas-vindas ao Moe"));
}
