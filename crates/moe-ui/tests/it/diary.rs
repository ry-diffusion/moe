//! The diary of a project (card MOE-1548): what happened by its days, narrowed by kind, by person and by words, and the way to each thing.

use moe_ui::app::{State, Surface, app};
use moe_ui::fixture::{Scenario, TestHost, window};
use rune::{Env, Key, KeyEvent, Runtime};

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

/// The keys of what is listed, in its order.
fn listed(rt: &Runtime<State>) -> Vec<String> {
    let all = rt.elements();
    let keys = all.iter().filter(|e| !e.exiting);
    let keys = keys.filter_map(|e| e.key.as_deref());
    let keys = keys.filter_map(|k| k.strip_prefix("diary-at-"));
    keys.map(String::from).collect()
}

fn page(size: (f32, f32)) -> (TestHost, Runtime<State>) {
    let host = TestHost::new(Scenario::Board);
    let state = window(vec![host.named("Exemplo")]);
    let mut rt = app(state).headless_runtime(size, Env::new(false, 1.0));
    run(&mut rt, 0.5);
    click(&mut rt, "rail-/exemplo/proj-a");
    let part = |rt: &Runtime<State>| {
        let all = rt.elements();
        let mut keys = all.iter().filter_map(|e| e.key.clone());
        keys.find(|k| k.starts_with("part-docs"))
    };
    let there = rt.elements();
    if !there.iter().any(|e| e.key.as_deref() == Some("go-logbook")) {
        let part = part(&rt).expect("the part is there");
        click(&mut rt, &part);
    }
    click(&mut rt, "go-logbook");
    (host, rt)
}

#[test]
fn what_happened_is_by_its_days_and_a_filter_narrows_it() {
    let (_host, mut rt) = page((1600.0, 1400.0));
    assert!(says(&rt, "Hoje · ") && says(&rt, "Ontem · "));
    assert_eq!(listed(&rt).len(), 7);
    click(&mut rt, "diary-of-decision");
    assert_eq!(listed(&rt), ["docs/adr/0002-precos.md"]);
    assert!(
        !says(&rt, "Hoje · "),
        "a day with nothing left is not there"
    );
    // The same one again lets it go.
    click(&mut rt, "diary-of-decision");
    click(&mut rt, "diary-by-Lia");
    assert_eq!(listed(&rt).len(), 2);
    click(&mut rt, "diary-by-Lia");
    click(&mut rt, "diary-search");
    for c in "pagamento".chars() {
        rt.key(KeyEvent::from(Key::Text(c.to_string().into())));
        rt.frame(FRAME);
    }
    run(&mut rt, 0.3);
    assert_eq!(listed(&rt).len(), 2, "by the title of the card too");
}

#[test]
fn a_thing_opens_what_it_is_about() {
    let (_host, mut rt) = page((1600.0, 1400.0));
    click(&mut rt, "diary-at-docs/logbook/2026-12-26-noite.md");
    let open = rt.state.files.path.as_deref();
    assert_eq!(open, Some("docs/logbook/2026-12-26-noite.md"));
    assert!(listed(&rt).is_empty());
    // What is looked for is still beside it, and brings the list back.
    click(&mut rt, "diary-of-done");
    assert_eq!(
        (rt.state.files.path.as_deref(), listed(&rt).len()),
        (None, 1)
    );
    let done = format!("diary-at-{}", listed(&rt)[0]);
    click(&mut rt, &done);
    assert_eq!(rt.state.surface, Some(Surface::Card(13)));
}
