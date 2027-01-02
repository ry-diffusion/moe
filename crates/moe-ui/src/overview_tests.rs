//! What each project delivered stays its own, whatever is read of another one (MOE-1584).

use rune::{Env, Runtime};

use crate::app::{State, app};
use crate::files::{self, Shelf};
use crate::fixture::overview::host_of_two;
use crate::fixture::window;
use crate::model::{Event, Read};

const PROJECTS: [&str; 2] = ["/exemplo/proj-a", "/exemplo/proj-b"];

fn run(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(0.016);
    }
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    let all = rt.elements();
    let mut all = all.iter().filter(|e| !e.exiting);
    all.any(|e| e.text.as_deref() == Some(words))
}

#[test]
fn what_is_read_of_another_project_leaves_the_deliveries_of_the_page() {
    let host = host_of_two();
    let state = window(vec![host.named("a")]);
    let mut rt = app(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
    run(&mut rt);
    let (a, b) = (PROJECTS[0].to_string(), PROJECTS[1].to_string());
    let of = a.clone();
    rt.update(move |s, tx| {
        s.send(tx.clock(), Event::Focus(Some(of)));
        files::open(s, tx.clock(), Shelf::Overview);
    });
    run(&mut rt);
    let today = "No ar desde as dez. Os testes passaram nos dois sistemas.";
    let its = |rt: &Runtime<State>| {
        let d = rt.state.model.sheets.diary(PROJECTS[0]);
        let d = d.and_then(|d| d.shown()).expect("it is there");
        d.entries.iter().any(|e| e.text == today)
    };
    let shown = |rt: &Runtime<State>| {
        let all = rt.elements();
        let is = |e: &&rune::ElementInfo| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("overview-done-"))
        };
        all.iter().filter(is).count()
    };
    let first = shown(&rt);
    assert!(its(&rt));
    for read in [
        Read::Council(b.clone()),
        Read::Rules(b.clone()),
        Read::Diary(b.clone()),
    ] {
        rt.update(move |s, tx| {
            s.send(tx.clock(), Event::Again(read));
        });
        run(&mut rt);
        assert!(its(&rt));
        assert_eq!(shown(&rt), first);
        assert!(!says(&rt, "Traduzir os avisos"), "it is of the other one");
    }

    let asked = host.sent().into_iter().filter(
        |c| matches!(c, moe_proto::Command::GetDiary { project } if project == PROJECTS[0]),
    );
    assert_eq!(asked.count(), 1, "it was never lost");

    // The page of the other project has what that one delivered.
    rt.update(move |s, tx| {
        s.send(tx.clock(), Event::Focus(Some(b)));
        files::open(s, tx.clock(), Shelf::Overview);
    });
    run(&mut rt);
    assert!(says(&rt, "Traduzir os avisos"));
}
