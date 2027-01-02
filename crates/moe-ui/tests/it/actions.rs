//! The registry of actions: nothing without words, no shortcut twice, nothing out of reach; and the search, the help and the menus drawn from it.

use moe_core::tiles::Pane;
use moe_i18n::{I18n, Lang};
use moe_proto::client::{Link, Refusal};
use moe_proto::{Command, GithubBoard};
use moe_ui::actions::{ACTIONS, Group, find, search};
use moe_ui::app::{State, Surface, app};
use moe_ui::bare::Bare;
use moe_ui::code::Unsaved;
use moe_ui::fixture::{Scenario, TestHost, state, window};
use moe_ui::panel;
use rune::{ElementInfo, Env, Key, KeyEvent, KeyPlatform, Mods, PhysicalInput, Runtime};

const FRAME: f64 = 1.0 / 60.0;
const PLATFORMS: [KeyPlatform; 3] = [KeyPlatform::Mac, KeyPlatform::Windows, KeyPlatform::Linux];

fn open(state: State) -> Runtime<State> {
    let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0));
    run(&mut rt, 0.5);
    rt
}

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

/// What is there, without what is only fading out.
fn get(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .cloned()
}

/// Whether something under the part keyed `key` says exactly `words`.
fn says(rt: &Runtime<State>, key: &str, words: &str) -> bool {
    let inside = |e: &&ElementInfo| {
        e.key.as_deref() == Some(key) || e.path.to_string().contains(&format!("{key}/"))
    };
    rt.elements()
        .iter()
        .filter(inside)
        .any(|e| e.label.as_deref() == Some(words) || e.text.as_deref() == Some(words))
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent::from(key));
    run(rt, 0.1);
}

/// `mod` and a character, as this platform sends it.
fn command(rt: &mut Runtime<State>, c: char) {
    let mods = Mods {
        cmd: true,
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Command(c),
        mods,
    });
    run(rt, 0.1);
}

fn typed(rt: &mut Runtime<State>, words: &str) {
    for c in words.chars() {
        rt.key(KeyEvent::from(Key::Text(c.into())));
        rt.frame(FRAME);
    }
    run(rt, 0.1);
}

/// The actions in the search, and the one that is lit.
fn listed(rt: &Runtime<State>) -> (Vec<String>, Option<String>) {
    let rows: Vec<_> = rt
        .elements()
        .iter()
        .filter_map(|e| {
            let id = e.key.as_deref()?.strip_prefix("commands-option-")?;
            Some((id.to_string(), e.fill.a))
        })
        .collect();
    let lit = rows.iter().filter(|r| r.1 > 0.0);
    // The light fades from one row to the next.
    let lit = lit.max_by(|a, b| a.1.total_cmp(&b.1)).map(|r| r.0.clone());
    (rows.into_iter().map(|r| r.0).collect(), lit)
}

#[test]
fn every_action_has_a_name_an_explanation_and_its_reasons_in_both_languages() {
    for lang in [Lang::PtBr, Lang::En] {
        let i = I18n::new(lang);
        let there = |id: &str| {
            let words = i.t(id);
            assert!(!words.trim().is_empty() && words != id, "{lang:?}: {id}");
        };
        for a in ACTIONS {
            there(&format!("act-{}", a.id));
            there(&format!("act-{}-help", a.id));
            for need in a.needs {
                there(need.why);
            }
        }
        for g in Group::ALL {
            assert!(!g.name(&i).starts_with("act-"), "{lang:?}: {g:?}");
        }
    }
}

/// Card MOE-1365.
#[test]
fn every_action_of_a_menu_has_an_icon() {
    // What opens a page or a picture, and no menu.
    let pages = ["board-queue", "picture-open", "artifact"];
    let of_menus = ACTIONS
        .iter()
        .filter(|a| a.path.len() == 2 && !pages.contains(&a.path[0]));
    let bare: Vec<_> = of_menus
        .filter(|a| a.icon().is_none())
        .map(|a| a.id)
        .collect();
    assert!(bare.is_empty(), "with no icon: {bare:?}");
}

#[test]
fn no_id_and_no_shortcut_is_taken_twice_on_any_system() {
    for (n, a) in ACTIONS.iter().enumerate() {
        for b in &ACTIONS[n + 1..] {
            assert_ne!(a.id, b.id);
            assert_ne!(a.path, b.path, "{} and {}", a.id, b.id);
            for on in PLATFORMS {
                let (a_keys, b_keys) = (a.keybind(), b.keybind());
                for x in a_keys.chords_on(on) {
                    let taken = b_keys.chords_on(on).iter().any(|y| x.same_keys(y, on));
                    assert!(!taken, "{} and {} on {on:?}", a.id, b.id);
                }
            }
        }
    }
    let keys = |on| find("search").unwrap().keycaps(on).concat();
    assert_eq!(keys(KeyPlatform::Mac), "⌘K");
    assert_eq!(keys(KeyPlatform::Linux), "CtrlK");
}

/// A scene of the drawer, with its page opened.
fn scene(name: &str) -> Runtime<State> {
    let scenes = app(state(Scenario::Ready)).spec.scenes;
    let mut s = state(Scenario::Ready);
    scenes
        .iter()
        .find(|x| x.0 == name)
        .expect("there is the scene")
        .1(&mut s);
    let mut rt = app(s).headless_runtime((1200.0, 3000.0), Env::new(false, 1.0));
    run(&mut rt, 2.0);
    rt
}

/// A window in which this action can be done.
fn ready_for(id: &str) -> Runtime<State> {
    // What is said about a review is on the page of an issue that has one, which the scenes of the drawer have.
    match id {
        "card-approve" => return scene("issue-disagreement"),
        "card-ask-change" | "card-refuse" => return scene("issue-ready"),
        _ => {}
    }
    // The items each kind of button is on.
    let of_item = ["message-", "run-", "watch-", "artifact", "file", "picture-"];
    let of_item = of_item.iter().any(|p| id.starts_with(p));
    let host = TestHost::new(match id.split('-').next() {
        Some("panel") if id == "panel-artifact" => Scenario::Artifacts,
        _ if id == "group-members" => Scenario::Group,
        _ if id == "conversation-contract" => Scenario::Helpers,
        _ if id.starts_with("hub-") => Scenario::Hub,
        _ if id == "card-limit" => Scenario::MachinesFull,
        _ if id.starts_with("card-step-") => Scenario::Drafts,
        Some("run" | "watch") => Scenario::Cards,
        Some("artifact" | "file" | "files" | "picture") => Scenario::Things,
        Some("board" | "card" | "code") => Scenario::Board,
        _ => Scenario::Ready,
    });
    let host = if ["account-page", "account-leave"].contains(&id) {
        host.in_account()
    } else {
        host
    };
    match id {
        "connection-retry" => host.link(Link::Refused(Refusal::Token)),
        "host-open" => host.link(Link::Absent),
        _ => {}
    }
    // The project is on another machine of the window too.
    let twins = ["project-runs-on", "session-move-to"]
        .contains(&id)
        .then(|| {
            let of = |host: TestHost, moves: &str| {
                let host = host.of_repository("/exemplo/proj-a", "exemplo.test/ana/loja");
                host.moves_as(moves)
            };
            let far = of(TestHost::new(Scenario::Ready).of("b"), "b");
            vec![of(host.clone(), "a").named("a"), far.named("b")]
        });
    let mut rt = open(window(twins.unwrap_or_else(|| vec![host.named("a")])));
    if of_item || ["conversation-script", "conversation-renew"].contains(&id) {
        // Its agent rests.
        rt.click("session-s1");
        run(&mut rt, 1.0);
    }
    let of_open = [
        "attach",
        "detail-",
        "conversation-",
        "nav-",
        "session-",
        "folder-",
        "selection-",
        "panel-",
        "term-",
        "changes-",
        "tasks-",
    ];
    // A bot is called beside a project (ADR 0198).
    let apart = [
        "session-open",
        "conversation-script",
        "conversation-renew",
        "conversation-contract",
    ]
    .contains(&id);
    if id == "conversation-contract" {
        rt.click("session-h0");
        run(&mut rt, 1.0);
    }
    if (of_open.iter().any(|p| id.starts_with(p)) && !apart) || id == "chat-bot" {
        rt.click("session-s0");
        run(&mut rt, 1.0);
    }
    if id == "code-save" {
        // Something is written in a file and not saved.
        let shop = ("/exemplo/proj-a".into(), None, "Cargo.toml".into());
        let base = "/// A loja.\npub fn total(itens: &[Item]) -> u64 {\n    itens.iter().map(|i| i.preco).sum()\n}\n";
        let (base, text) = (base.to_string(), format!("{base}// Mais\n"));
        rt.update(|s, _| {
            s.unsaved.insert(shop, Unsaved { base, text });
        });
        rt.click("rail-/exemplo/proj-a");
        run(&mut rt, 1.0);
        let all = rt.elements();
        if !all.iter().any(|e| e.key.as_deref() == Some("go-source")) {
            let mut keys = all.iter().filter_map(|e| e.key.clone());
            let part = keys.find(|k| k.starts_with("part-code"));
            rt.click(&part.expect("the part is there"));
            run(&mut rt, 1.0);
        }
        for key in ["go-source", "file-in-Cargo.toml"] {
            rt.click(key);
            run(&mut rt, 1.0);
        }
    }
    if id == "hub-old-chats" {
        rt.click("rail-hub");
        run(&mut rt, 1.0);
    }
    if id == "group-members" {
        // A conversation about no project is one of the old ones, listed in the Hub.
        rt.update(|s, _| s.surface = Some(Surface::OldChats));
        run(&mut rt, 0.5);
        rt.click("old-chat-s0");
        run(&mut rt, 1.0);
    }
    if id.starts_with("group-") && !matches!(id, "group-new" | "group-members") {
        // Closed, so the groups are on screen.
        rt.click("fold-/exemplo/proj-a");
        run(&mut rt, 1.0);
    }
    if ["hide", "close", "dock", "tile", "popup", "split"]
        .iter()
        .any(|w| id == format!("panel-{w}"))
    {
        for pane in [Pane::Side, Pane::Activity] {
            panel::show(&mut rt.state, pane);
        }
        run(&mut rt, 0.5);
    }
    let pane = match id.split('-').next() {
        Some("term") => Some(Pane::Terminal),
        Some("changes") => Some(Pane::Changes),
        Some("tasks") => Some(Pane::Tasks),
        _ => None,
    };
    if let Some(pane) = pane {
        if id == "changes-blast-on" {
            let off = Command::SetBlastRadius { on: false };
            host.write(&off);
        }
        rt.update(|s, _| {
            panel::show(s, pane);
            if ["changes-blast-on", "changes-audit"].contains(&id) {
                s.model.panes.blast_open = true;
            }
        });
        run(&mut rt, 1.0);
        if ["changes-select", "changes-copy"].contains(&id) {
            rt.click("change-src/loja/pedido.rs");
            run(&mut rt, 0.5);
        }
    }
    match id {
        "column-hidden" => side_by_side(&mut rt, &["s1", "s2"]),
        "tab-back" => {
            side_by_side(&mut rt, &["s1", "s2"]);
            rt.key(KeyEvent {
                key: Key::Command('w'),
                mods: Mods::CMD,
            });
            run(&mut rt, 0.5);
        }
        _ if id.starts_with("column-") => {
            side_by_side(&mut rt, &["s1"]);
            if id.ends_with("right") {
                rt.key(KeyEvent {
                    key: Key::Left,
                    mods: Mods::CMD | Mods::ALT,
                });
                run(&mut rt, 0.5);
            }
        }
        "conversation-latest" => {
            rt.wheel(700.0, 400.0, 2000.0);
            run(&mut rt, 1.0);
        }
        "nav-back" | "nav-forward" => {
            rt.click("session-s1");
            run(&mut rt, 0.5);
            if id == "nav-forward" {
                rt.click("back");
                run(&mut rt, 0.5);
            }
        }
        "row-fold" | "row-up" | "row-down" => {
            rt.state.at_row = Some("project-/exemplo/proj-b".into());
        }
        "project-new" | "project-add" | "group-new" => {}
        "overview" => {
            rt.click("rail-/exemplo/proj-a");
            run(&mut rt, 1.0);
        }
        "board-open" => rt.state.at_row = Some("project-/exemplo/proj-a".into()),
        // What is said about a review is on the page of an issue that has one, which the scenes of the drawer have.
        "card-approve" => return scene("issue-disagreement"),
        "card-ask-change" | "card-refuse" => return scene("issue-ready"),
        _ if id.starts_with("board-") || id.starts_with("card-") => {
            if id == "board-ask" {
                leads(&host, &mut rt);
            }
            if id == "board-council" {
                host.write(&Command::SetAutopilot {
                    project: "/exemplo/proj-a".into(),
                    on: true,
                });
            }
            if id == "card-join" {
                host.write(&Command::CreateBundle {
                    project: "/exemplo/proj-a".into(),
                    title: "Um pacote".into(),
                    spec: String::new(),
                    cards: vec![40],
                });
            }
            rt.click("board-in-/exemplo/proj-a");
            run(&mut rt, 1.0);
            rt.state.board.at = Some(match id {
                "card-start" | "card-limit" | "card-next" | "card-last" | "card-public"
                | "card-design" | "card-pick" | "card-bundle" => 41,
                "card-take-out" => 51,
                "card-step-up" => 83,
                "card-step-down" | "card-step-out" => 82,
                "card-join" => moe_ui::fixture::board::BUNDLE,
                "card-accept" => 14,
                "card-integrate" => 16,
                _ => 12,
            });
            // All the parts of the list do not fit.
            match id {
                "card-join" => rt.state.board.picked = [41].into(),
                "board-paused" | "card-integrate" | "card-take-out" => {
                    rt.wheel(700.0, 600.0, -300.0);
                }
                _ => {}
            }
            run(&mut rt, 0.5);
        }
        "group-up" | "group-down" => {
            for name in ["Um", "Dois"] {
                let edit = moe_proto::LayoutOp::CreateGroup(name.into());
                host.write(&moe_proto::Command::EditSidebar { edit });
            }
            // Closed, so the next group is on screen.
            let edit = moe_proto::LayoutOp::SetOpened("/exemplo/proj-b".into(), false);
            host.write(&moe_proto::Command::EditSidebar { edit });
            rt.click("more");
            run(&mut rt, 0.5);
            rt.click("more-reload");
            run(&mut rt, 0.5);
            rt.state.at_row = Some("section-1".into());
        }
        _ if id.starts_with("group-") => rt.state.at_row = Some("section-0".into()),
        _ if id.starts_with("project-") => {
            leads(&host, &mut rt);
            rt.state.at_row = Some("project-/exemplo/proj-a".into());
        }
        "session-unarchive" => {
            rt.click("talk-more");
            run(&mut rt, 0.5);
            rt.click("talk-archive");
            run(&mut rt, 0.5);
        }
        "selection-clear" => {
            rt.click("talk-more");
            run(&mut rt, 0.5);
            rt.click("talk-select");
            run(&mut rt, 0.5);
        }
        "undo" => {
            rt.state.at_row = Some("session-s1".into());
            rt.click("more");
            run(&mut rt, 0.5);
            rt.click("more-up");
            run(&mut rt, 0.5);
        }
        _ => {}
    }
    rt
}

/// Each beside the one before, and the last one active.
fn side_by_side(rt: &mut Runtime<State>, all: &[&str]) {
    rt.click("session-s0");
    for id in all {
        let [x, y, w, h] = get(rt, &format!("session-{id}")).unwrap().rect;
        rt.physical_input(PhysicalInput::Modifiers(Mods::CMD));
        rt.pointer_move(x + w / 2.0, y + h / 2.0);
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
        run(rt, 0.5);
    }
}

/// The first project has its orchestrator.
fn leads(host: &TestHost, rt: &mut Runtime<State>) {
    let mut session = moe_ui::fixture::session(1);
    session.place.as_mut().unwrap().role = "coordinator".into();
    host.emit(moe_proto::Event::SessionUpserted { session });
    run(rt, 0.2);
}

/// The key of a menu that each row has, on the row the action is about.
fn row_menu(rt: &Runtime<State>, menu: &str) -> Option<String> {
    if ["card-more", "card-at"].contains(&menu) {
        return Some(format!("{menu}-{}", rt.state.board.at?));
    }
    let row = rt.state.at_row.as_deref()?;
    match menu {
        "project-more" => Some(format!("{menu}-{}", row.strip_prefix("project-")?)),
        "group-more" => Some(format!("{menu}-{}", row.strip_prefix("section-")?)),
        _ => None,
    }
}

/// Where this part ends, from the top of the window.
fn rect_end(all: &[ElementInfo], key: &str) -> f32 {
    let part = all.iter().find(|e| e.key.as_deref() == Some(key));
    part.map_or(0.0, |e| e.rect[1] + e.rect[3])
}

/// The key itself, or the first one in sight of those each item has (`message-fork-<item>`), scrolling up to it.
fn in_sight(rt: &mut Runtime<State>, key: &str) -> Option<String> {
    let of_items = [
        "message-",
        "run-",
        "watch-",
        "artifact",
        "file",
        "picture-open",
        "board-in",
        "card-at",
        "card-start",
        "card-limit",
        "card-integrate",
        "panel-place",
        "panel-close",
    ];
    // The one the action is about, when that is said.
    let known = |e: &ElementInfo| e.key.as_deref() == Some(key);
    if !of_items.iter().any(|p| key.starts_with(p)) || rt.elements().iter().any(known) {
        return Some(key.into());
    }
    let start = format!("{key}-");
    for _ in 0..30 {
        let all = rt.elements();
        // What floats over the conversation covers what is under it.
        let over = all.iter().find(|e| e.key.as_deref() == Some("over-talk"));
        let free = over.map_or(f32::MAX, |e| e.rect[1]);
        let is = |e: &&ElementInfo| {
            let [_, y, w, h] = e.visible;
            // It is pressed in its middle.
            let middle = e.rect[1] + e.rect[3] / 2.0;
            // The bar covers the first of them.
            let top = y.max(rect_end(&all, "bar"));
            let seen = w > 8.0 && h > 8.0 && (top..(y + h).min(free)).contains(&middle);
            e.key.as_deref().is_some_and(|k| k.starts_with(&start)) && seen
        };
        if let Some(e) = all.iter().find(is) {
            return e.key.as_ref().map(ToString::to_string);
        }
        rt.wheel(700.0, 400.0, 200.0);
        run(rt, 0.3);
    }
    None
}

#[test]
fn every_action_is_where_it_says_at_most_two_clicks_away_with_its_own_name() {
    are_where_they_say(0);
}

/// The other half of them: the two run at once.
#[test]
fn every_other_action_is_where_it_says_at_most_two_clicks_away_with_its_own_name() {
    are_where_they_say(1);
}

fn are_where_they_say(half: usize) {
    for a in ACTIONS.iter().skip(half).step_by(2) {
        assert!((1..=2).contains(&a.path.len()), "{}: {:?}", a.id, a.path);
        let mut rt = ready_for(a.id);
        if a.id != "session-beside" {
            assert_eq!(a.blocked(&rt.state), None, "{}", a.id);
        }
        let (last, before) = a.path.split_last().unwrap();
        // The menu of the open conversation has nothing to open beside it: the one of the row of another has.
        let of_row = a.id == "session-beside";
        if of_row {
            let [x, y, w, h] = get(&rt, "session-s1").unwrap().rect;
            rt.secondary_down(x + w / 2.0, y + h / 2.0);
            rt.secondary_up(x + w / 2.0, y + h / 2.0);
            run(&mut rt, 0.5);
        }
        for key in before.iter().filter(|_| !of_row) {
            let of_row = row_menu(&rt, key);
            let key = of_row.as_deref().unwrap_or(key);
            let key = in_sight(&mut rt, key).unwrap_or_else(|| panic!("{}: no {key}", a.id));
            let key = key.as_str();
            // With the pointer: `Runtime::click` lands every motion first, and that alone takes a conversation back to its end.
            let [x, y, w, h] = get(&rt, key)
                .unwrap_or_else(|| panic!("{}: no {key}", a.id))
                .rect;
            let (x, y) = (x + w / 2.0, y + h / 2.0);
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            run(&mut rt, 0.5);
        }
        let last = in_sight(&mut rt, last).unwrap_or_else(|| panic!("{} is not on any item", a.id));
        let last = last.as_str();
        let place = get(&rt, last).unwrap_or_else(|| {
            let (open, at) = (&rt.state.surface, rt.state.board.at);
            panic!("{} is not at {:?}: {open:?} of {at:?}", a.id, a.path)
        });
        let [_, _, w, h] = place.visible;
        assert!(w > 1.0 && h > 1.0, "{} is out of sight", a.id);
        // A list is the place of what is done to its rows, and has a name of its own.
        // So have a picture, a card and the head of a lane, which are their own buttons.
        let named = ["list", "tree", "tablist"].contains(&place.role);
        let own = ["picture-open", "card-open", "board-paused"].contains(&a.id);
        if !named && !own {
            let i = &rt.state.i18n;
            // The button of the members counts them, as today.
            let name = match a.id {
                "group-members" => i.ta("group-members", &[("n", 3_u64.into())]),
                _ => a.name(i),
            };
            assert!(says(&rt, last, &name), "{last} does not say {name}");
        }
    }
}

#[test]
fn the_search_finds_by_name_and_explanation_whatever_the_accents_and_the_case() {
    let i = I18n::new(Lang::PtBr);
    let ids = |q: &str| search(&i, q).iter().map(|a| a.id).collect::<Vec<_>>();
    assert_eq!(ids("").len(), ACTIONS.len());
    for q in ["conexao", "CONEXÃO", "conexáo", "  Conexão "] {
        assert_eq!(ids(q)[0], "connection-retry", "{q}");
    }
    // Only its explanation has the word.
    assert_eq!(ids("mouse sessao"), ["conversation-summary"]);
    // By name before by explanation.
    let reload = ids("recarregar");
    assert_eq!(reload, ["sessions-reload", "conversation-reload"]);
    assert!(ids("xyz").is_empty());
}

#[test]
fn the_shortcut_opens_the_search_at_once_and_the_keyboard_does_the_rest() {
    let mut rt = open(state(Scenario::Ready));
    command(&mut rt, 'k');
    assert_eq!(rt.state.surface, Some(Surface::Search));
    let (all, lit) = listed(&rt);
    assert_eq!(lit.as_deref(), Some("session:s2"), "{all:?}");
    press(&mut rt, Key::Down);
    assert_eq!(listed(&rt).1.as_deref(), Some("session-open"));
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Up);
    // Around the end, over nothing that is off.
    assert_eq!(listed(&rt).1.as_deref(), Some("account-join"));
    typed(&mut rt, "andamento");
    assert_eq!(rt.state.query.text, "andamento");
    let (some, lit) = listed(&rt);
    assert_eq!(some, ["filter-running", "busy"]);
    assert_eq!(lit.as_deref(), Some("filter-running"));
    press(&mut rt, Key::Enter);
    run(&mut rt, 1.0);
    assert_eq!(rt.state.surface, None);
    assert!(get(&rt, "search-dialog").is_none() && get(&rt, "session-s1").is_none());
    // It opens empty again.
    command(&mut rt, 'k');
    assert_eq!(rt.state.query.text, "");
    // And the same shortcut closes it.
    command(&mut rt, 'k');
    assert_eq!(rt.state.surface, None);
}

#[test]
fn a_click_in_the_search_does_the_action_and_closes_it() {
    let mut rt = open(state(Scenario::Ready));
    rt.click("search");
    run(&mut rt, 0.5);
    rt.click("commands-option-filter-running");
    run(&mut rt, 1.0);
    assert_eq!(rt.state.surface, None);
    assert!(get(&rt, "session-s0").is_some() && get(&rt, "session-s1").is_none());
}

#[test]
fn what_cannot_be_done_is_dimmed_says_why_and_does_nothing() {
    let mut rt = open(state(Scenario::SearchNoAnswer));
    rt.click("search");
    run(&mut rt, 0.5);
    typed(&mut rt, "recarregar a conversa");
    let row = "commands-option-conversation-reload";
    let off = get(&rt, row).unwrap();
    assert!(off.disabled, "{off:?}");
    assert!(says(&rt, row, "Abra uma conversa primeiro."));
    assert_eq!(listed(&rt).1, None);
    press(&mut rt, Key::Enter);
    rt.click(row);
    run(&mut rt, 0.1);
    assert_eq!(rt.state.surface, Some(Surface::Search));
    // A menu has only what can be done.
    press(&mut rt, Key::Escape);
    run(&mut rt, 1.0);
    rt.click("more");
    run(&mut rt, 0.5);
    assert!(get(&rt, "more-reload").is_some() && get(&rt, "talk-more").is_none());
    assert!(get(&rt, "more-connection-retry").is_none() && get(&rt, "more-host-open").is_none());
    // Nor does the shortcut do it.
    assert!(
        find("conversation-reload")
            .unwrap()
            .blocked(&rt.state)
            .is_some()
    );
}

#[test]
fn escape_closes_and_the_focus_goes_back_to_where_it_was() {
    for (c, dialog) in [('k', "search-dialog"), ('/', "help-dialog")] {
        let mut rt = open(state(Scenario::Ready));
        for _ in 0..3 {
            press(&mut rt, Key::Tab);
        }
        let focused = |rt: &Runtime<State>| {
            rt.elements()
                .iter()
                .find(|e| e.focused)
                .map(|e| e.path.to_string())
        };
        let before = focused(&rt);
        assert!(before.is_some(), "nothing takes the focus");
        command(&mut rt, c);
        assert!(get(&rt, dialog).is_some(), "{dialog} did not open");
        assert_ne!(focused(&rt), before, "the focus stayed behind {dialog}");
        press(&mut rt, Key::Escape);
        run(&mut rt, 1.0);
        assert_eq!(rt.state.surface, None);
        assert!(get(&rt, dialog).is_none(), "{dialog} stayed");
        assert_eq!(focused(&rt), before, "after {dialog}");
    }
}

#[test]
fn the_help_has_every_action_under_its_group_with_its_shortcut() {
    let mut rt = open(state(Scenario::Ready));
    rt.click("more");
    run(&mut rt, 0.5);
    rt.click("more-help");
    run(&mut rt, 1.0);
    assert_eq!(rt.state.surface, Some(Surface::Help));
    let i = I18n::new(Lang::PtBr);
    // One is of a switch that is off here, and nothing says that it is there.
    assert!(get(&rt, "help-session-move-to").is_none());
    for a in ACTIONS.iter().filter(|a| a.id != "session-move-to") {
        let key = format!("help-{}", a.id);
        assert!(says(&rt, &key, &a.name(&i)), "{key} has no name");
        assert!(says(&rt, &key, &a.help(&i)), "{key} has no explanation");
        for cap in a.keycaps(KeyPlatform::current()) {
            assert!(says(&rt, &key, &cap), "{key} does not show {cap}");
        }
    }
    for g in Group::ALL {
        assert!(says(&rt, "help-dialog", &g.name(&i)), "{g:?}");
    }
    assert!(rt.duplicate_keys().is_empty(), "{:?}", rt.duplicate_keys());
}

/// The scale and the opacity of a dialog, frame by frame, while it opens and then while it closes.
fn moving(reduced: bool, c: char, dialog: &str) -> [Vec<(f32, f32)>; 2] {
    let mut s = state(Scenario::Ready);
    s.reduce_motion = reduced;
    let mut rt = open(s);
    let watch = |rt: &mut Runtime<State>| {
        let mut seen = Vec::new();
        for _ in 0..90 {
            rt.frame(FRAME);
            let all = rt.elements();
            let panel = all.iter().find(|e| e.key.as_deref() == Some(dialog));
            seen.extend(panel.map(|e| (e.scale, e.opacity)));
        }
        seen
    };
    let mods = Mods {
        cmd: true,
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Command(c),
        mods,
    });
    let opening = watch(&mut rt);
    rt.key(KeyEvent::from(Key::Escape));
    let closing = watch(&mut rt);
    assert!(closing.len() < 90, "{dialog} never left");
    [opening, closing]
}

#[test]
fn both_dialogs_grow_and_shrink_and_with_reduce_motion_only_fade() {
    for (c, dialog) in [('k', "search-dialog"), ('/', "help-dialog")] {
        for way in moving(false, c, dialog) {
            assert!(way.iter().any(|s| s.0 < 0.99), "{dialog}: {way:?}");
        }
        for way in moving(true, c, dialog) {
            assert!(
                way.iter().all(|s| (s.0 - 1.0).abs() < 0.0001),
                "{dialog} moved: {way:?}"
            );
            assert!(way.iter().any(|s| s.1 < 0.99), "{dialog} did not fade");
        }
    }
}

#[test]
fn a_board_goes_on_github_only_over_the_dry_run_of_the_same_choices() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(window(vec![host.named("a")]));
    rt.click("session-s0");
    run(&mut rt, 1.0);
    rt.click("talk-more");
    run(&mut rt, 0.5);
    rt.click("talk-github");
    run(&mut rt, 1.0);
    assert_eq!(rt.state.surface, Some(Surface::Github));
    assert_eq!(rt.state.github.repo.text, "exemplo/proj-a");
    assert!(get(&rt, "github-on").is_none(), "nothing was shown yet");
    let sent = |on, people: &[&str]| Command::SetGithubBoard {
        project: "/exemplo/proj-a".into(),
        board: GithubBoard {
            on,
            repo: "exemplo/proj-a".into(),
            number: None,
            people: people.iter().map(|p| p.to_string()).collect(),
        },
    };
    rt.click("github-preview");
    run(&mut rt, 0.5);
    assert_eq!(host.wrote(), [sent(false, &["ana"])]);
    assert!(says(&rt, "dry-run", "2 cards viram issues"));
    // Other choices than the ones shown: these are shown first.
    rt.state.github.people.replace_text("ana, bia");
    rt.click("github-on");
    run(&mut rt, 0.5);
    assert_eq!(host.wrote().last(), Some(&sent(false, &["ana", "bia"])));
    rt.click("github-on");
    run(&mut rt, 0.5);
    assert_eq!(host.wrote().last(), Some(&sent(true, &["ana", "bia"])));
    // A number that is not one goes nowhere.
    rt.state.github.number.replace_text("quatro");
    let before = host.wrote().len();
    rt.click("github-preview");
    run(&mut rt, 0.5);
    assert_eq!(host.wrote().len(), before);
}

/// MOE-1472: the menu of a conversation of Claude has the script, on or off, and not while the agent works.
#[test]
fn a_conversation_passes_to_the_script_from_its_menu() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(window(vec![host.named("a")]));
    let menu = |rt: &mut Runtime<State>, row: &str| {
        rt.click(row);
        run(rt, 1.0);
        rt.click("talk-more");
        run(rt, 0.5);
        get(rt, "talk-script").unwrap()
    };
    assert!(menu(&mut rt, "session-s0").disabled, "it works");
    rt.state.surface = None;
    run(&mut rt, 0.5);
    for on in [true, false] {
        assert!(!menu(&mut rt, "session-s1").disabled);
        rt.click("talk-script");
        run(&mut rt, 0.5);
        let set = Command::SetSessionModel {
            session_id: "s1".into(),
            agent: None,
            model: None,
            effort: None,
            script: Some(on),
            stop: false,
        };
        assert_eq!(host.wrote().last(), Some(&set));
    }
}

/// MOE-1475: what the agent left in the background is named before it stops, and only a yes stops it.
#[test]
fn what_runs_in_the_background_is_asked_about_before_the_tools_change() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(window(vec![host.named("a")]));
    rt.click("session-s1");
    run(&mut rt, 1.0);
    let stops = |host: &TestHost| {
        let of = |c: &Command| match c {
            Command::SetSessionModel { stop, .. } => Some(*stop),
            _ => None,
        };
        host.wrote().iter().filter_map(of).collect::<Vec<_>>()
    };
    for (key, sent) in [
        ("stops-no", vec![false]),
        ("stops-yes", vec![false, false, true]),
    ] {
        host.set(Scenario::Refuses);
        rt.click("talk-more");
        run(&mut rt, 0.5);
        rt.click("talk-script");
        run(&mut rt, 1.0);
        assert_eq!(rt.state.surface, Some(Surface::Stops));
        host.set(Scenario::Ready);
        rt.click(key);
        run(&mut rt, 1.0);
        assert_eq!((rt.state.surface, stops(&host)), (None, sent));
    }
}

#[test]
fn opening_a_session_starts_with_all_of_them_and_nothing_else() {
    let mut w = Bare::new(state(Scenario::Ready));
    w.key(Key::Command('o'), Mods::CMD);
    let all = w.lines();
    assert!(
        all.len() > 5 && all.iter().all(|k| k.starts_with("session:")),
        "{all:?}"
    );
    w.look_for("salvar 2");
    w.in_search(Key::Enter);
    assert_eq!(w.model.open.as_deref(), Some("s1"));
}

#[test]
fn a_refused_connection_is_asked_again_from_the_menu() {
    let host = TestHost::new(Scenario::Ready);
    host.link(Link::Refused(Refusal::Token));
    let mut w = Bare::new(window(vec![host.named("a")]));
    let before = host.connected();
    w.act("connection-retry");
    assert_eq!((host.connected(), w.surface), (before + 1, None));
}
