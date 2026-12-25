//! Each rule of `check.rs` refuses a screen that breaks it, and takes the same screen without the defect.

use moe_kit::check::{CUT, Part, Rule, Said, broken, hold, watch};
use moe_kit::containers::{ListRow, list_row};
use moe_kit::feedback::skeleton;
use moe_kit::motion::Moves;
use rune::{AppSpec, Cx, El, Env, Runtime, ScrollSpec, col, el, row, text};

/// In a key, a name or a text of a person.
const PRIVATE: &str = "segredo-de-alguem";

fn parts(key: &str) -> Option<Part> {
    match key {
        "save" => Some(Part::new("save")),
        "branch" => Some(Part::theirs("branch")),
        "caret" => Some(Part::small("caret")),
        _ => None,
    }
}

fn press(key: &str, name: &str) -> El {
    let e = row().key(key.to_string()).size(80.0, 30.0).role("button");
    e.label(name.to_string()).focusable(true)
}

fn over(role: &'static str) -> El {
    el().absolute(0.0, 0.0).size(50.0, 50.0).role(role)
}

/// The screen with one defect; the same name with `ok` before it has none.
fn view(case: &&'static str, _: &mut Cx<&'static str>) -> El {
    let k = &moe_kit::kit(false, Moves::default());
    let words = || text("palavras que passam da largura da caixa").nowrap();
    let old = || list_row(k, "l", "save", ListRow::default()).label("old");
    let inside = match *case {
        "ok" => col()
            .child(press("save", "Salvar").child(text("Salvar")))
            .child(press("caret", "Abrir").size(10.0, 10.0))
            .child(press("branch", "x").child(words().truncate().w(60.0)))
            .child(
                col()
                    .size(100.0, 40.0)
                    .scroll(ScrollSpec::default())
                    .child(el().h(300.0))
                    .child(press("save", "Salvar")),
            )
            .child(row().w(60.0).opacity(0.0).child(words().w_full()))
            .child(row().w(60.0).trace_name(CUT).child(words().w_full()))
            .child(over("menu").child(over("menu"))),
        "text-spills" => row().w(60.0).child(words().w_full()),
        "text-clipped" => row().w(60.0).clip_rounded(0.0).child(words()),
        "text-of-ours" => press("save", "Salvar").child(words().truncate().w(60.0)),
        "past-the-window" => press("save", "Salvar").absolute(370.0, 0.0),
        "clipped" => row()
            .size(40.0, 40.0)
            .clip_rounded(0.0)
            .child(press("save", "Salvar").absolute(0.0, 0.0)),
        "small" => press("save", "Salvar").size(10.0, 10.0),
        "no-name" => press("save", " "),
        "unknown" => press(PRIVATE, PRIVATE).child(text(PRIVATE)),
        "two-open" => el().child(over("menu")).child(over("dialog")),
        "over-old" => col().child(skeleton(k, 2)).child(old()),
        "ok-loading" => col()
            .child(col().busy(true).child(skeleton(k, 2)).child(skeleton(k, 2)))
            .child(press("save", "Salvar")),
        "twice" => col().child(press("save", "a")).child(press("save", "b")),
        other => panic!("{other}"),
    };
    col().size(400.0, 300.0).child(inside)
}

fn window(case: &'static str) -> Runtime<&'static str> {
    let spec = AppSpec::without_init("check", (400.0, 300.0), view).with_state(case);
    let mut rt = spec.headless_runtime((400.0, 300.0), Env::new(false, 1.0));
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

#[test]
fn each_defect_is_found_and_a_right_screen_has_none() {
    for case in ["ok", "ok-loading"] {
        hold(&window(case), parts, case);
    }
    for (case, rule) in [
        ("text-spills", Rule::TextCut),
        ("text-clipped", Rule::TextCut),
        ("text-of-ours", Rule::TextCut),
        ("past-the-window", Rule::OutOfSight),
        ("clipped", Rule::OutOfSight),
        ("small", Rule::TooSmall),
        ("no-name", Rule::NoName),
        ("unknown", Rule::Unknown),
        ("two-open", Rule::TwoOpen),
        ("over-old", Rule::LoadingOverOld),
        ("twice", Rule::KeyTwice),
    ] {
        let found = broken(&window(case), parts);
        assert!(found.iter().any(|b| b.rule == rule), "{case}: {found:?}");
    }
}

#[test]
#[should_panic(expected = "in the scene: ")]
fn a_test_stops_at_a_defect_and_says_the_scene() {
    hold(&window("small"), parts, "the scene");
}

#[test]
fn a_persons_window_goes_on_and_logs_a_place_once_with_nothing_private() {
    let rt = window("unknown");
    let found = broken(&rt, parts);
    assert!(
        format!("{found:?}").contains(PRIVATE),
        "a test has to say which"
    );
    let mut said = Said::default();
    let lines = said.new_ones(&found);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        !lines[0].contains(PRIVATE) && lines[0].ends_with("button"),
        "{lines:?}"
    );
    assert!(
        said.new_ones(&found).is_empty(),
        "the same place is said once"
    );
    let mut watched = watch(parts);
    watched(&rt);
    watched(&rt);
}
