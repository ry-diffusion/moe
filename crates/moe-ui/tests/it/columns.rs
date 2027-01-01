//! Conversations side by side (MOE-1572), by the keys and the presses of a person: which one is active, where the words go, what has no room and
//! what comes back. The rules are in docs/state-machines/columns.md.

use moe_core::tiles::Pane;
use moe_kit::check::broken;
use moe_proto::{Command, Event, Item};
use moe_ui::actions::find;
use moe_ui::app::{State, app};
use moe_ui::fixture::{Scenario, TestHost, session, window};
use moe_ui::kept;
use moe_ui::panel::slug;
use moe_ui::parts::part;
use moe_ui::watch::Place;
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, PhysicalInput, Runtime};

const FRAME: f64 = 1.0 / 60.0;
const WIDE: (f32, f32) = (2560.0, 1440.0);
pub(super) const SIDE: Mods = Mods {
    alt: true,
    ..Mods::CMD
};
const MOVE: Mods = Mods {
    shift: true,
    ..Mods::CMD
};

pub(super) fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

pub(super) fn at(
    host: &TestHost,
    size: (f32, f32),
    set: impl FnOnce(&mut State),
) -> Runtime<State> {
    let mut state = window(vec![host.named("a")]);
    // It opens by itself once in each project, which is for overview.rs.
    let been = ["a", "b", "c"].map(|p| format!("/exemplo/proj-{p}"));
    state.overview.opened.extend(been);
    set(&mut state);
    let mut rt = app(state).headless_runtime(size, Env::new(true, 1.0));
    run(&mut rt, 0.5);
    rt
}

/// The one that works, the one that asks and the one that ended, in this order; the last is the active one.
fn three(host: &TestHost) -> Runtime<State> {
    let mut rt = at(host, WIDE, |_| ());
    rt.click("session-s0");
    run(&mut rt, 0.5);
    for id in ["session-s2", "session-s9"] {
        press_with(&mut rt, id, Mods::CMD);
    }
    assert_eq!(keys(&rt), ["s0", "s2", "s9"]);
    rt
}

pub(super) fn keys(rt: &Runtime<State>) -> Vec<&str> {
    let all = rt.state.model.columns.all.iter();
    all.map(|c| c.key.as_str()).collect()
}

/// The ones that are drawn, from the left.
pub(super) fn drawn(rt: &Runtime<State>) -> Vec<String> {
    let mut all: Vec<_> = rt.elements();
    all.retain(|e| !e.exiting && e.role == "group");
    let of = |e: &ElementInfo| Some((e.rect[0], e.key.as_deref()?.strip_prefix("column-")?.into()));
    let mut all: Vec<(f32, String)> = all.iter().filter_map(of).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter()
        .map(|a| a.1)
        .filter(|k| k != "head")
        .collect()
}

pub(super) fn open(rt: &Runtime<State>) -> &str {
    rt.state.model.open.as_deref().unwrap_or_default()
}

pub(super) fn get(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    let is = |e: &ElementInfo| !e.exiting && e.key.as_deref() == Some(key);
    rt.elements().into_iter().find(is)
}

pub(super) fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    get(rt, key).unwrap_or_else(|| panic!("no {key}")).rect
}

pub(super) fn says(rt: &Runtime<State>, words: &str) -> bool {
    let seen = |e: &ElementInfo| !e.exiting && e.visible[3] > 1.0;
    let said = |e: &ElementInfo| seen(e) && e.text.as_deref().is_some_and(|t| t.contains(words));
    rt.elements().iter().any(said)
}

/// As a hand does it: frames go by while the button is down, and what the press began on has to be there when it ends.
pub(super) fn press_at(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    run(rt, 0.1);
    rt.pointer_up(x, y);
    run(rt, 0.4);
}

pub(super) fn middle([x, y, w, h]: [f32; 4]) -> (f32, f32) {
    (x + w / 2.0, y + h / 2.0)
}

pub(super) fn press(rt: &mut Runtime<State>, key: &str) {
    press_at(rt, middle(rect(rt, key)));
}

pub(super) fn press_with(rt: &mut Runtime<State>, key: &str, mods: Mods) {
    rt.physical_input(PhysicalInput::Modifiers(mods));
    press(rt, key);
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    run(rt, 0.3);
}

pub(super) fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    run(rt, 0.4);
}

pub(super) fn types(rt: &mut Runtime<State>, words: &str) {
    for c in words.chars() {
        rt.key(KeyEvent::from(Key::Text(c.into())));
        rt.frame(FRAME);
    }
    run(rt, 0.1);
}

/// What is written and not sent to this one.
pub(super) fn draft(rt: &Runtime<State>, id: &str) -> String {
    let draft = rt.state.model.of(id).draft();
    draft.map_or_else(String::new, |d| d.text.text.clone())
}

fn says_in(host: &TestHost, id: &str, index: usize, text: &str) {
    host.emit(Event::ItemAppended {
        session_id: id.into(),
        index,
        item: Item::Agent {
            text: text.into(),
            images: vec![],
        },
    });
}

#[test]
fn one_press_in_another_column_makes_it_active_and_does_what_it_was_for() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = three(&host);
    assert_eq!(open(&rt), "s9", "the one that was opened is the active one");
    assert_eq!(drawn(&rt), ["s0", "s2", "s9"]);
    let all = rt.elements();
    let allow = all
        .iter()
        .find(|e| e.label.as_deref() == Some("Permitir uma vez"));
    let allow = middle(allow.expect("it asks where it is").rect);
    press_at(&mut rt, allow);
    assert_eq!(open(&rt), "s2");
    let wrote = format!("{:?}", host.wrote());
    assert!(wrote.contains("\"s2\""), "one press is enough: {wrote}");
    assert!(!wrote.contains("\"s9\"") && !wrote.contains("\"s0\""));
    assert_eq!(drawn(&rt), ["s0", "s2", "s9"], "and nothing moved");
}

#[test]
fn the_x_of_a_column_that_is_not_active_closes_it_at_the_first_press() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = three(&host);
    types(&mut rt, "nove");
    press(&mut rt, "column-close-s0");
    assert_eq!((keys(&rt), open(&rt)), (vec!["s2", "s9"], "s9"));
    types(&mut rt, " e mais");
    assert_eq!(draft(&rt, "s9"), "nove e mais", "the keyboard stayed");
    // A hand that leaves the X before it lets go closes nothing.
    let (x, y) = middle(rect(&rt, "column-close-s2"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    run(&mut rt, 0.1);
    rt.pointer_move(x, y + 300.0);
    rt.pointer_up(x, y + 300.0);
    run(&mut rt, 0.3);
    assert_eq!(keys(&rt), ["s2", "s9"]);
    press(&mut rt, "column-close-s2");
    assert!(keys(&rt).is_empty() && open(&rt) == "s9");
}

#[test]
fn the_keyboard_that_enters_a_column_is_never_lost() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = three(&host);
    let mut been = std::collections::HashSet::new();
    for _ in 0..200 {
        rt.key(KeyEvent::from(Key::Tab));
        run(&mut rt, 0.05);
        let focused = rt.elements().iter().any(|e| e.focused);
        assert!(focused, "in {}", open(&rt));
        been.insert(open(&rt).to_string());
    }
    assert_eq!(been.len(), 3, "it goes through all of them: {been:?}");
}

#[test]
fn words_go_where_the_person_is_and_each_column_keeps_its_own() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = three(&host);
    types(&mut rt, "nove");
    press(&mut rt, "composer-text-s0");
    types(&mut rt, "zero");
    assert_eq!(open(&rt), "s0");
    // On its words and not on its box: what is typed next is of it anyway.
    let [x, y, w, h] = rect(&rt, "column-s2");
    press_at(&mut rt, (x + w / 2.0, y + h * 0.4));
    types(&mut rt, "dois");
    assert_eq!(open(&rt), "s2");
    let all = ["s0", "s2", "s9"].map(|id| draft(&rt, id));
    assert_eq!(all, ["zero", "dois", "nove"]);
    press(&mut rt, "composer-text-s9");
    key(&mut rt, Key::Enter, Mods::NONE);
    let sent = host.wrote();
    let sent = format!("{sent:?}");
    assert!(sent.contains("\"s9\"") && sent.contains("nove"), "{sent}");
    assert!(!sent.contains("zero") && !sent.contains("dois"), "{sent}");
    assert_eq!(draft(&rt, "s0"), "zero");
}

#[test]
fn a_column_that_is_not_active_shows_what_comes_and_scrolls_by_itself() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = three(&host);
    let total = moe_ui::fixture::transcript(Scenario::InSight).len();
    for n in 0..60 {
        says_in(&host, "s0", total + n, &format!("Chegou agora {n}\n\n"));
    }
    run(&mut rt, 1.0);
    assert!(says(&rt, "Chegou agora 59"), "it follows its end");
    assert_eq!(open(&rt), "s9");
    let (x, y) = middle(rect(&rt, "talk-s0"));
    rt.pointer_move(x, y);
    rt.wheel(x, y, 4000.0);
    run(&mut rt, 0.5);
    assert!(
        !says(&rt, "Chegou agora 59"),
        "the wheel is of what is under it"
    );
    assert_eq!(open(&rt), "s9", "and it is no press");
    let word = rt.elements().into_iter().find(|e| {
        let text = e.text.as_deref().unwrap_or_default();
        text.contains("Chegou agora") && (200.0..700.0).contains(&e.rect[1])
    });
    let word = word.unwrap();
    press_at(&mut rt, (x, y));
    assert_eq!(open(&rt), "s0");
    let now = rt.elements().into_iter().find(|e| e.text == word.text);
    assert!(
        (now.unwrap().rect[1] - word.rect[1]).abs() < 1.0,
        "the words stay where they were"
    );
}

#[test]
fn the_keys_go_between_them_move_them_and_close_them_but_never_the_last() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = three(&host);
    key(&mut rt, Key::Left, SIDE);
    assert_eq!(open(&rt), "s2");
    types(&mut rt, "ola");
    assert_eq!(draft(&rt, "s2"), "ola", "the keyboard went with it");
    // With words in the box these keys select them, as everywhere.
    key(&mut rt, Key::Left, MOVE);
    assert_eq!(keys(&rt), ["s0", "s2", "s9"]);
    types(&mut rt, "x");
    assert_eq!(draft(&rt, "s2"), "x");
    key(&mut rt, Key::Backspace, Mods::NONE);
    key(&mut rt, Key::Left, MOVE);
    assert_eq!(keys(&rt), ["s2", "s0", "s9"]);
    assert_eq!(drawn(&rt), ["s2", "s0", "s9"]);
    key(&mut rt, Key::Left, SIDE);
    assert_eq!(open(&rt), "s2", "there is nothing at its left");
    key(&mut rt, Key::Command('w'), Mods::CMD);
    assert_eq!((keys(&rt), open(&rt)), (vec!["s0", "s9"], "s0"));
    key(&mut rt, Key::Command('w'), Mods::CMD);
    assert!(keys(&rt).is_empty() && open(&rt) == "s9");
    key(&mut rt, Key::Command('w'), Mods::CMD);
    assert_eq!(open(&rt), "s9", "the last one stays");
}

#[test]
fn what_has_no_room_waits_and_comes_back_with_its_words() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = three(&host);
    press(&mut rt, "composer-text-s0");
    types(&mut rt, "fica");
    press(&mut rt, "composer-text-s9");
    rt.set_viewport((1280.0, 800.0), 1.0);
    run(&mut rt, 0.5);
    assert_eq!(
        drawn(&rt),
        ["s2", "s9"],
        "the active one and the one beside it"
    );
    assert_eq!(open(&rt), "s9");
    assert!(get(&rt, "tab-waits-s0").is_some(), "it waits over them");
    types(&mut rt, "aqui");
    assert_eq!(draft(&rt, "s9"), "aqui", "the keyboard stayed");
    let found = broken(&rt, part);
    assert!(found.is_empty(), "{found:#?}");
    press(&mut rt, "tab-waits-s0");
    assert_eq!(
        (open(&rt), drawn(&rt)),
        ("s0", vec!["s0".into(), "s2".into()])
    );
    key(&mut rt, Key::Right, SIDE);
    assert_eq!(
        (open(&rt), drawn(&rt)),
        ("s2", vec!["s0".into(), "s2".into()])
    );
    rt.set_viewport((900.0, 800.0), 1.0);
    run(&mut rt, 0.5);
    assert_eq!(open(&rt), "s2");
    assert!(get(&rt, "talk-s0").is_none() && get(&rt, "talk-s2").is_some());
    rt.set_viewport(WIDE, 1.0);
    run(&mut rt, 0.5);
    assert_eq!(drawn(&rt), ["s0", "s2", "s9"]);
    assert_eq!([draft(&rt, "s0"), draft(&rt, "s9")], ["fica", "aqui"]);
}

/// What is read in the pane of this conversation.
fn in_pane(rt: &Runtime<State>, pane: Pane, id: &str) -> Vec<String> {
    let [x, y, w, h] = rect(rt, &format!("panel-{}-{id}", slug(pane)));
    let inside = |e: &ElementInfo| {
        let [a, b, c, d] = e.visible;
        !e.exiting && a >= x && b >= y && a + c <= x + w + 1.0 && b + d <= y + h + 1.0
    };
    let all = rt.elements().into_iter().filter(inside);
    let mut all: Vec<String> = all.filter_map(|e| e.text).collect();
    all.sort_unstable();
    all
}

/// MOE-1580: what is beside a conversation goes on in a tab that is not the active one, and no frame that only goes by draws it.
#[test]
fn a_pane_is_the_same_when_another_tab_is_the_active_one() {
    for (action, pane) in [
        ("panel-activity", Pane::Activity),
        ("panel-side", Pane::Side),
        ("panel-manager", Pane::Resources),
        ("panel-design", Pane::Design),
    ] {
        let host = TestHost::new(Scenario::Columns);
        let mut rt = three(&host);
        let show = find(action).expect("it is there");
        rt.update(|s, tx| show.press(s, tx));
        run(&mut rt, 1.0);
        let active = in_pane(&rt, pane, "s9");
        assert!(!active.is_empty(), "{action}");
        press(&mut rt, "composer-text-s0");
        run(&mut rt, 1.0);
        assert_eq!(open(&rt), "s0");
        assert_eq!(in_pane(&rt, pane, "s9"), active, "{action}");
        let found = broken(&rt, part);
        assert!(found.is_empty(), "{action}: {found:#?}");
        let before = moe_ui::columns::pages_drawn(&rt.state);
        run(&mut rt, 1.0);
        let drawn = moe_ui::columns::pages_drawn(&rt.state) - before;
        assert!(drawn <= 4, "{action}: {drawn} in 60 frames of nothing");
    }
}

/// A press in the pane of a tab that is not the active one is for the conversation of that tab.
#[test]
fn a_press_in_a_pane_is_for_its_own_conversation() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = three(&host);
    let show = find("panel-activity").expect("it is there");
    rt.update(|s, tx| show.press(s, tx));
    run(&mut rt, 0.5);
    press(&mut rt, "composer-text-s0");
    rt.update(|s, tx| show.press(s, tx));
    run(&mut rt, 1.0);
    let [s0, s9] = ["panel-activity-s0", "panel-activity-s9"];
    assert!(get(&rt, s0).is_some() && get(&rt, s9).is_some());
    let [x, _, w, _] = rect(&rt, s9);
    let close = |e: &ElementInfo| {
        e.key.as_deref() == Some("panel-close-activity") && (x..x + w).contains(&e.rect[0])
    };
    let close = rt.elements().into_iter().find(close).expect("it closes");
    press_at(&mut rt, middle(close.rect));
    run(&mut rt, 0.5);
    assert_eq!(open(&rt), "s9");
    assert!(get(&rt, s0).is_some() && get(&rt, s9).is_none());
}

/// The one that works, active, and beside it one that was never the active one, where a plan waits.
fn with_a_plan(host: &TestHost, size: (f32, f32)) -> Runtime<State> {
    let all =
        [("s0", 1.0), ("s1", 1.0)].map(|(id, share)| serde_json::json!({"id": id, "share": share}));
    let kept = serde_json::json!({"split": {"at": 0, "all": all}}).to_string();
    let mut rt = at(host, size, |s| {
        kept::read(s, &kept);
        s.back_to = Some(Place::Session("s0".into()));
    });
    run(&mut rt, 0.8);
    assert_eq!((keys(&rt), open(&rt)), (vec!["s0", "s1"], "s0"));
    rt
}

#[test]
fn a_plan_in_a_column_that_is_not_active_comes_there_and_is_answered_there() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = with_a_plan(&host, WIDE);
    assert!(
        says(&rt, "Nada começa antes do seu sim."),
        "it came by itself"
    );
    let [left, _, w, _] = rect(&rt, "column-s1");
    let note = rect(&rt, "artifact-note");
    assert!((left..left + w).contains(&note[0]), "in its own column");
    let state = rect(&rt, "column-state");
    assert!(
        (left..left + w).contains(&state[0]),
        "its head says that it waits"
    );
    press(&mut rt, "composer-text-s0");
    types(&mut rt, "fica aqui");
    assert_eq!((open(&rt), draft(&rt, "s0").as_str()), ("s0", "fica aqui"));
    assert!(
        says(&rt, "Nada começa antes do seu sim."),
        "it stays in sight"
    );
    press(&mut rt, "artifact-start");
    run(&mut rt, 0.5);
    let wrote = host.wrote();
    let [
        Command::AnswerPlan {
            session_id,
            index: 5,
            go: true,
            ..
        },
    ] = &wrote[..]
    else {
        panic!("one answer, of one press: {wrote:?}");
    };
    assert_eq!(session_id, "s1");
    assert_eq!(draft(&rt, "s0"), "fica aqui");
}

#[test]
fn a_plan_does_not_cover_the_conversation_of_a_narrow_column_and_takes_no_keyboard() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = with_a_plan(&host, (1280.0, 800.0));
    assert!(get(&rt, "artifact-start").is_none());
    assert!(says(&rt, "Espera por você"), "its card says so");
    press(&mut rt, "composer-text-s0");
    types(&mut rt, "antes ");
    rt.set_viewport(WIDE, 1.0);
    run(&mut rt, 0.8);
    assert!(
        get(&rt, "artifact-start").is_some(),
        "it comes with the room"
    );
    types(&mut rt, "depois");
    assert_eq!(
        (open(&rt), draft(&rt, "s0").as_str()),
        ("s0", "antes depois")
    );
    assert!(host.wrote().is_empty());
}

/// Only the button with how many there are is more than with one conversation.
#[test]
fn a_phone_shows_one_of_the_tabs() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = at(&host, (390.0, 844.0), |s| {
        s.back_to = Some(Place::Session("s0".into()));
    });
    run(&mut rt, 0.5);
    let before = tree(&rt);
    let wide = three(&host);
    let mut rt = wide;
    press(&mut rt, "composer-text-s0");
    rt.set_viewport((390.0, 844.0), 1.0);
    run(&mut rt, 1.0);
    assert!(drawn(&rt).is_empty());
    for gone in ["column-close", "columns-menu", "columns-hidden"] {
        assert!(get(&rt, gone).is_none(), "{gone}");
    }
    let now = tree(&rt);
    let names = |all: &[String]| -> Vec<String> {
        let all = all.iter().filter_map(|e| e.split(' ').next());
        all.map(String::from).collect()
    };
    let (before, now) = (names(&before), names(&now));
    let more: Vec<_> = now.iter().filter(|e| !before.contains(e)).collect();
    assert_eq!(more, ["tabs-menu-trigger", "tabs", "label"]);
    assert_eq!(now.len(), before.len() + 3);
}

/// What is on the screen of the phone, with its places.
fn tree(rt: &Runtime<State>) -> Vec<String> {
    let all = rt.elements().into_iter().filter(|e| !e.exiting);
    let one = |e: ElementInfo| {
        let [x, y, w, h] = e.rect.map(f32::round);
        let key = e.key?;
        (w > 0.0 && y < 844.0).then(|| format!("{key} {x} {y} {w} {h}"))
    };
    all.filter_map(one).collect()
}

#[test]
fn the_line_between_two_is_dragged_by_hand_and_by_keys_and_a_double_press_makes_them_equal() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = three(&host);
    let wide =
        |rt: &Runtime<State>| ["s0", "s2", "s9"].map(|k| rect(rt, &format!("column-{k}"))[2]);
    let equal = wide(&rt);
    assert!((equal[0] - equal[2]).abs() < 2.0, "{equal:?}");
    let [x, y, w, h] = rect(&rt, "column-s0");
    let (x, y) = (x + w + 4.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for n in 1..=10 {
        rt.pointer_move(x - 12.0 * n as f32, y);
        rt.frame(FRAME);
    }
    rt.pointer_up(x - 120.0, y);
    run(&mut rt, 0.3);
    let moved = wide(&rt);
    assert!((equal[0] - moved[0] - 120.0).abs() < 4.0, "{moved:?}");
    // As far as it goes, no column is narrower than can be read.
    let x = x - 120.0;
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for n in 1..=10 {
        rt.pointer_move(x - 60.0 * n as f32, y);
        rt.frame(FRAME);
    }
    rt.pointer_up(x - 600.0, y);
    run(&mut rt, 0.3);
    assert!(wide(&rt)[0] >= moe_kit::COLUMN_MIN - 1.0, "{:?}", wide(&rt));
    let [x, _, w, _] = rect(&rt, "column-s0");
    for _ in 0..2 {
        rt.pointer_move(x + w + 4.0, y);
        rt.pointer_down(x + w + 4.0, y);
        rt.pointer_up(x + w + 4.0, y);
        run(&mut rt, 0.05);
    }
    run(&mut rt, 0.3);
    let again = wide(&rt);
    // The hand that let go is a point or two from the middle of the line.
    assert!(
        (again[0] - again[1]).abs() < 4.0 && (again[1] - again[2]).abs() < 4.0,
        "{again:?}"
    );
}

#[test]
fn a_row_carried_to_an_edge_opens_at_that_side_and_in_the_middle_nothing_changes() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = at(&host, WIDE, |_| ());
    rt.click("session-s0");
    run(&mut rt, 0.5);
    let carry = |rt: &mut Runtime<State>, row: &str, over: &str, part: f32| {
        let (x, y) = middle(rect(rt, row));
        let [left, _, w, _] = rect(rt, over);
        let to = (left + w * part, 400.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        for n in 1..=10 {
            let part = n as f32 / 10.0;
            rt.pointer_move(x + (to.0 - x) * part, y + (to.1 - y) * part);
            rt.frame(FRAME);
        }
        run(rt, 0.1);
        let shown = get(rt, "lands").is_some();
        rt.pointer_up(to.0, to.1);
        run(rt, 0.5);
        shown
    };
    assert!(carry(&mut rt, "session-s2", "talk-s0", 0.02));
    assert_eq!((keys(&rt), open(&rt)), (vec!["s2", "s0"], "s2"));
    assert!(!carry(&mut rt, "session-s1", "column-s0", 0.5));
    assert_eq!(keys(&rt), ["s2", "s0"]);
    assert!(carry(&mut rt, "session-s1", "column-s0", 0.95));
    assert_eq!((keys(&rt), open(&rt)), (vec!["s2", "s0", "s1"], "s1"));
}

#[test]
fn the_agent_a_step_started_opens_beside_by_its_menu_and_by_a_press_with_cmd() {
    let host = TestHost::new(Scenario::Helpers);
    let mut rt = at(&host, WIDE, |_| ());
    rt.click("session-s0");
    run(&mut rt, 1.0);
    press_with(&mut rt, "helper-h0", Mods::CMD);
    assert_eq!((keys(&rt), open(&rt)), (vec!["s0", "h0"], "h0"));
    key(&mut rt, Key::Left, SIDE);
    let (x, y) = middle(rect(&rt, "helper-h1"));
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    run(&mut rt, 0.5);
    press(&mut rt, "session-beside");
    assert_eq!((keys(&rt), open(&rt)), (vec!["s0", "h1", "h0"], "h1"));
}

/// Nothing closes by itself: with as many as there may be the person says whether the oldest one goes.
#[test]
fn a_ninth_asks_whether_the_oldest_closes_for_it() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = three(&host);
    for n in 4..=8 {
        press_with(&mut rt, "board-in-/exemplo/proj-a", Mods::NONE);
        press_with(&mut rt, "session-s1", Mods::CMD);
        assert_eq!((keys(&rt).len(), open(&rt)), (n, "s1"));
    }
    let all: Vec<String> = keys(&rt).into_iter().map(String::from).collect();
    press_with(&mut rt, "session-s8", Mods::CMD);
    assert!(says(&rt, "Já há oito abas, o máximo."));
    assert!(broken(&rt, part).is_empty());
    press(&mut rt, "tabs-full-no");
    run(&mut rt, 0.4);
    assert_eq!(
        (keys(&rt), open(&rt)),
        (all.iter().map(|k| k.as_str()).collect(), "s1")
    );
    press_with(&mut rt, "session-s8", Mods::CMD);
    press(&mut rt, "tabs-full-yes");
    run(&mut rt, 0.4);
    assert_eq!((keys(&rt).len(), open(&rt)), (8, "s8"));
    let gone: Vec<_> = all
        .iter()
        .filter(|k| !keys(&rt).contains(&k.as_str()))
        .collect();
    assert_eq!(gone.len(), 1, "one went: {gone:?}");
}

#[test]
fn opening_takes_the_place_of_the_active_one_and_goes_to_one_that_is_there() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = three(&host);
    press(&mut rt, "session-s0");
    assert_eq!((keys(&rt), open(&rt)), (vec!["s0", "s2", "s9"], "s0"));
    press(&mut rt, "session-s1");
    assert_eq!((keys(&rt), open(&rt)), (vec!["s1", "s2", "s9"], "s1"));
}

#[test]
fn a_page_over_them_changes_none_and_opening_beside_gives_them_back() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = three(&host);
    rt.update(|s, _| s.inbox = true);
    run(&mut rt, 0.5);
    assert!(drawn(&rt).is_empty());
    press_with(&mut rt, "session-s1", Mods::CMD);
    assert_eq!((keys(&rt), open(&rt)), (vec!["s0", "s2", "s9", "s1"], "s1"));
    assert_eq!(drawn(&rt).len(), 4);
}

#[test]
fn a_menu_that_is_open_takes_the_press() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = three(&host);
    press(&mut rt, "columns-menu");
    assert!(get(&rt, "column-only").is_some());
    let at = middle(rect(&rt, "column-s0"));
    press_at(&mut rt, at);
    assert!(rt.state.surface.is_none() && open(&rt) == "s9");
    press(&mut rt, "columns-menu");
    press(&mut rt, "column-only");
    assert!(keys(&rt).is_empty() && open(&rt) == "s9");
}

#[test]
fn the_next_run_has_the_same_columns_without_the_ones_that_are_gone() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = three(&host);
    press(&mut rt, "composer-text-s2");
    let left = rt.state.seen();
    let pages = left.pages.expect("the list is there");
    let mut same = at(&host, WIDE, |s| {
        kept::read(s, &pages);
        s.back_to = left.place.clone();
    });
    run(&mut same, 0.5);
    assert_eq!((keys(&same), open(&same)), (vec!["s0", "s2", "s9"], "s2"));
    assert_eq!(drawn(&same), ["s0", "s2", "s9"]);
    assert!(get(&same, "talk-s0").is_some(), "its words came");
    // One was archived since.
    let other = TestHost::new(Scenario::Columns);
    let mut gone = session(2);
    gone.place.get_or_insert_default().archived = true;
    other.change(gone);
    let fewer = at(&other, WIDE, |s| {
        kept::read(s, &pages);
        s.back_to = left.place.clone();
    });
    assert_eq!((keys(&fewer), open(&fewer)), (vec!["s0", "s9"], "s0"));
    // What cannot be read goes alone: the folds and the pages are as they were.
    let mut broken: serde_json::Value = serde_json::from_str(&pages).unwrap();
    broken["split"] = serde_json::json!({"at": 7, "all": [{"id": "s0", "share": -1}]});
    broken["side"] = false.into();
    let rt = at(&host, WIDE, |s| kept::read(s, &broken.to_string()));
    assert!(keys(&rt).is_empty() && rt.state.sidebar_hidden);
}

#[test]
fn a_conversation_that_is_archived_leaves_its_column() {
    let host = TestHost::new(Scenario::Columns);
    let mut rt = three(&host);
    let mut out = session(0);
    out.place.get_or_insert_default().archived = true;
    host.change(out);
    run(&mut rt, 0.5);
    assert_eq!((keys(&rt), open(&rt)), (vec!["s2", "s9"], "s9"));
    let deletes = |c: &Command| matches!(c, Command::DeleteSessions { .. });
    assert!(!host.wrote().iter().any(deletes));
}

fn archives(rt: &mut Runtime<State>, host: &TestHost, i: usize) {
    let mut out = session(i);
    out.place.get_or_insert_default().archived = true;
    host.change(out);
    run(rt, 0.5);
}

#[test]
fn a_board_keeps_its_tab_when_the_conversation_it_took_the_place_of_is_archived() {
    // By one that is in another tab, and in a new one.
    for way in ["list", "beside"] {
        for many in [3, 2] {
            let host = TestHost::new(Scenario::Columns);
            let mut rt = three(&host);
            if many == 2 {
                press(&mut rt, "column-close-s0");
            }
            press(&mut rt, "composer-text-s2");
            press(&mut rt, "board-in-/exemplo/proj-a");
            run(&mut rt, 0.5);
            archives(&mut rt, &host, 2);
            assert!(rt.state.model.board.is_some() && rt.state.model.open.is_none());
            assert_eq!(keys(&rt).len(), many, "{way}, {many}");
            match way {
                "list" => press(&mut rt, "session-s9"),
                _ => press_with(&mut rt, "session-s1", Mods::CMD),
            }
            run(&mut rt, 0.5);
            let now = if way == "beside" { "s1" } else { "s9" };
            assert_eq!(open(&rt), now, "{way}, {many}");
            assert!(get(&rt, &format!("talk-{now}")).is_some(), "{way}, {many}");
            let more = usize::from(way == "beside");
            assert_eq!(keys(&rt).len(), many + more, "{way}, {many}");
            press(&mut rt, &format!("composer-text-{now}"));
            types(&mut rt, "aqui");
            assert_eq!(draft(&rt, now), "aqui", "{way}, {many}");
        }
    }
}

#[test]
fn the_active_one_that_is_archived_under_a_page_leaves_the_page_there() {
    let host = TestHost::new(Scenario::Columns);
    for page in ["settings", "create-app"] {
        let mut rt = three(&host);
        rt.update(|s, tx| find(page).expect("it is there").press(s, tx));
        run(&mut rt, 0.5);
        let covers = |rt: &Runtime<State>| {
            let s = &rt.state;
            let set = s.settings.page.is_some();
            (set, s.model.create.shown)
        };
        let was = covers(&rt);
        assert!(drawn(&rt).is_empty() && was != (false, false));
        archives(&mut rt, &host, 9);
        assert_eq!(keys(&rt), ["s0", "s2"]);
        assert!(drawn(&rt).is_empty());
        assert_eq!(covers(&rt), was, "{page:?}");
        host.change(session(9));
    }
}

/// `cargo nextest run -p moe-ui --run-ignored only -E 'test(measure_the_columns)' --no-capture`
#[test]
#[ignore = "a measurement, not a check"]
fn measure_the_columns() {
    let turn = moe_ui::fixture::transcript(Scenario::InSightEnded);
    for many in [1, 3, 1, 3] {
        let host = TestHost::new(Scenario::Columns);
        let mut rt = at(&host, (3440.0, 1440.0), |_| ());
        rt.click("session-s0");
        run(&mut rt, 0.5);
        let all = &["s0", "s9", "s1"][..many];
        for id in &all[1..] {
            press_with(&mut rt, &format!("session-{id}"), Mods::CMD);
        }
        let first = moe_ui::fixture::transcript(Scenario::InSight).len();
        let mut ends = [first, turn.len(), moe_ui::fixture::ITEMS];
        for (at, id) in all.iter().enumerate() {
            for (n, item) in turn.iter().cycle().take(turn.len() * 150).enumerate() {
                host.emit(Event::ItemAppended {
                    session_id: (*id).into(),
                    index: ends[at] + n,
                    item: item.clone(),
                });
            }
            ends[at] += turn.len() * 150;
        }
        run(&mut rt, 2.0);
        let mut frames = Vec::new();
        for n in 0..240 {
            for (at, id) in all.iter().enumerate() {
                if n % 4 == 0 {
                    says_in(
                        &host,
                        id,
                        ends[at],
                        "Mais uma linha do que o agente diz.\n\n",
                    );
                    ends[at] += 1;
                }
            }
            let since = std::time::Instant::now();
            rt.frame(FRAME);
            frames.push(since.elapsed().as_secs_f64() * 1000.0);
        }
        frames.sort_by(f64::total_cmp);
        let at = |part: usize| frames[frames.len() * part / 100];
        println!(
            "{many}: {:.2} ms in the middle, {:.2} at 95%, {:.2} at most",
            at(50),
            at(95),
            at(99)
        );
    }
}
