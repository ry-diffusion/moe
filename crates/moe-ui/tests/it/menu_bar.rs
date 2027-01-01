//! The menu bar of the Mac is made from the registry of actions (MOE-1562). What the system does with it is not seen here.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use moe_i18n::{I18n, Lang};
use moe_proto::{Command, Preference};
use moe_ui::actions::{ACTIONS, find};
use moe_ui::app::{State, app};
use moe_ui::fixture::{Scenario, state};
use moe_ui::menu_bar::items;
use moe_ui::settings::form;
use rune::{Env, KeyPlatform, MenuItem, MenuLocation, Runtime, Shortcut};

const FRAME: f64 = 1.0 / 60.0;

/// With a shortcut and not in the bar: the bar has the system's own Undo, and the others are about a row of the list.
const ONLY_KEYS: [&str; 4] = ["undo", "selection-clear", "row-up", "row-down"];

fn open(state: State) -> Runtime<State> {
    let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0));
    run(&mut rt);
    rt
}

fn run(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(FRAME);
    }
}

/// The items that do something, also the ones inside another.
fn leaves(items: &[MenuItem<State>]) -> Vec<&MenuItem<State>> {
    let inside = |i| match MenuItem::children(i) {
        Some(all) => leaves(all),
        None if i.is_separator() => vec![],
        None => vec![i],
    };
    items.iter().flat_map(inside).collect()
}

fn is_enabled(rt: &Runtime<State>, id: &str) -> bool {
    let all = items(&rt.state);
    let all = leaves(&all);
    let item = all.iter().find(|i| i.item_id() == id);
    item.unwrap_or_else(|| panic!("no {id}")).is_enabled()
}

/// What the system does with a click on it.
fn pick(rt: &mut Runtime<State>, id: &str) -> bool {
    let all = items(&rt.state);
    let item = leaves(&all).into_iter().find(|i| i.item_id() == id);
    let item = item.unwrap_or_else(|| panic!("no {id}")).clone();
    let done = Rc::new(RefCell::new(false));
    let did = done.clone();
    rt.update(move |s, tx| *did.borrow_mut() = item.invoke(s, tx));
    run(rt);
    *done.borrow()
}

#[test]
fn each_item_is_an_action_with_its_name_and_its_shortcut_in_both_languages() {
    for lang in [Lang::En, Lang::PtBr] {
        let i = I18n::new(lang);
        let mut rt = open(state(Scenario::Ready));
        rt.update(move |s, _| s.i18n = I18n::new(lang));
        let all = items(&rt.state);
        let mut seen = BTreeSet::new();
        for item in leaves(&all) {
            let id = item.item_id();
            let a = find(id).unwrap_or_else(|| panic!("{id} is no action"));
            assert!(seen.insert(id.to_string()), "{id} is there twice");
            assert_eq!(item.title(), a.name(&i));
            let keys = Shortcut::parse_on(a.keys, KeyPlatform::Mac).ok();
            assert_eq!(keys.is_none(), a.keys.is_empty(), "{id}: {}", a.keys);
            assert_eq!(item.key_equivalent_shortcut(), keys.as_ref(), "{id}");
            assert_eq!(
                item.is_keys_first(),
                keys.is_some(),
                "{id}: the window has the key first"
            );
        }
        for a in ACTIONS.iter().filter(|a| !a.keys.is_empty()) {
            let there = seen.contains(a.id);
            assert_ne!(there, ONLY_KEYS.contains(&a.id), "{} has a shortcut", a.id);
        }
    }
}

#[test]
fn the_menus_of_the_bar_have_names_in_the_language_of_the_window() {
    let rt = open(state(Scenario::Ready));
    let all = items(&rt.state);
    let mut names: Vec<&str> = vec![];
    for item in &all {
        if let MenuLocation::Named(name) = item.location()
            && !names.contains(&name.as_str())
        {
            names.push(name);
        }
    }
    assert_eq!(
        names,
        [
            "File",
            "Edit",
            "View",
            "Conversation",
            "Project",
            "Panels",
            "Help"
        ]
    );
    // Each test is a process of its own, so nobody else names them here.
    let mut rt = rt;
    rt.update(|s, _| s.i18n = I18n::new(Lang::PtBr));
    let _ = State::new(Lang::PtBr, vec![]);
    let said: Vec<_> = names
        .iter()
        .map(|n| rune::labels::label(rune::Label::Menu(n)))
        .collect();
    assert_eq!(
        said,
        [
            "Arquivo",
            "Editar",
            "Visualizar",
            "Conversa",
            "Projeto",
            "Painéis",
            "Ajuda"
        ]
    );
    assert_eq!(
        rune::labels::label(rune::Label::Quit("Moe")),
        "Encerrar o Moe"
    );
}

#[test]
fn what_cannot_be_done_now_is_off_and_a_pick_does_what_the_action_does() {
    let mut rt = open(state(Scenario::Ready));
    assert!(
        !is_enabled(&rt, "session-rename"),
        "no conversation is open"
    );
    assert!(!pick(&mut rt, "session-rename"));
    let hidden = rt.state.sidebar_hidden;
    assert!(pick(&mut rt, "sidebar"));
    assert_ne!(rt.state.sidebar_hidden, hidden);
    assert!(pick(&mut rt, "sidebar"));

    rt.click("session-s0");
    run(&mut rt);
    assert!(is_enabled(&rt, "session-rename"));
}

#[test]
fn the_bar_is_told_only_when_it_changes() {
    let told = Rc::new(RefCell::new(0));
    let counts = told.clone();
    let mut s = state(Scenario::Ready);
    s.bar.tell = Some(Box::new(move |_| *counts.borrow_mut() += 1));
    let mut rt = open(s);
    run(&mut rt);
    let before = *told.borrow();
    assert!(before > 0);
    run(&mut rt);
    assert_eq!(*told.borrow(), before, "nothing changed");
    rt.click("session-s0");
    run(&mut rt);
    let with_talk = *told.borrow();
    assert!(with_talk > before, "an open conversation has more to do");

    // As the person changes it, in the settings.
    let preference = Preference::Language("en".into());
    rt.update(|s, tx| form::write(s, tx.clock(), Command::SetPreference { preference }));
    run(&mut rt);
    assert_eq!(rt.state.i18n.lang, Lang::En);
    assert!(*told.borrow() > with_talk, "another language");
}
