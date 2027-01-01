//! What is done to a session, by mouse and by keyboard: each action done, refused, and with the connection lost before the answer; the
//! selection of several, the questions before what does not come back, and what a remote connection cannot do.

use moe_proto::client::Link;
use moe_proto::{Command, Event};
use moe_ui::app::{Connection, State, Surface, app};
use moe_ui::bare::Bare;
use moe_ui::fixture::{Scenario, TestHost, session, window};
use moe_ui::model::{Event as Do, Patience};
use moe_ui::tree::archived;
use moe_ui::writes::End;
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, PhysicalInput, Runtime};

const FRAME: f64 = 1.0 / 60.0;

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

/// A window with the first session open.
fn open_in(connection: Connection) -> Runtime<State> {
    let mut rt =
        app(window(vec![connection])).headless_runtime((1200.0, 1100.0), Env::new(false, 1.0));
    run(&mut rt, 0.5);
    rt.click("session-s0");
    run(&mut rt, 0.5);
    rt
}

fn open(host: &TestHost) -> Runtime<State> {
    open_in(host.named("a"))
}

/// As [`open`]; what brings a session back needs one that is archived.
fn open_for(host: &TestHost, id: &str) -> Runtime<State> {
    let mut rt = open(host);
    if id == "session-unarchive" {
        let mut out = session(0);
        out.place.get_or_insert_default().archived = true;
        host.change(out);
        run(&mut rt, 0.5);
        assert!(get(&rt, "session-s0").is_none());
    }
    rt
}

fn remote(host: &TestHost) -> Connection {
    Connection {
        open_host: None,
        peer: None,
        ..host.named("a")
    }
}

fn get(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    let there = |e: &ElementInfo| !e.exiting && e.key.as_deref() == Some(key);
    rt.elements().into_iter().find(there)
}

fn says(rt: &Runtime<State>, words: &str) -> usize {
    let said =
        |e: &&ElementInfo| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(words));
    rt.elements().iter().filter(said).count()
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

fn middle(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = get(rt, key).unwrap_or_else(|| panic!("no {key}")).rect;
    (x + w / 2.0, y + h / 2.0)
}

fn click(rt: &mut Runtime<State>, key: &str) {
    assert!(get(rt, key).is_some(), "no {key}");
    rt.click(key);
    run(rt, 0.5);
}

fn click_with(rt: &mut Runtime<State>, key: &str, mods: Mods) {
    let (x, y) = middle(rt, key);
    rt.physical_input(PhysicalInput::Modifiers(mods));
    rt.pointer_move(x, y);
    run(rt, 0.1);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    run(rt, 0.3);
}

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = middle(rt, key);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    run(rt, 0.5);
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent::from(key));
    run(rt, 0.3);
}

fn command(rt: &mut Runtime<State>, c: char) {
    rt.key(KeyEvent {
        key: Key::Command(c),
        mods: Mods::CMD,
    });
    run(rt, 0.5);
}

fn typed(rt: &mut Runtime<State>, words: &str) {
    for c in words.chars() {
        rt.key(KeyEvent::from(Key::Text(c.into())));
        rt.frame(FRAME);
    }
    run(rt, 0.1);
}

fn up() -> Link {
    Link::Connected { head_seq: 1 }
}

fn down() -> Link {
    Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    }
}

/// An action, its place, what it says when it was not done, and why the made-up Host refuses it.
const ALL: [(&str, [&str; 2], &str, &str); 11] = [
    (
        "session-new",
        ["new", "new-chat"],
        "A conversa nova não foi aberta",
        "A pasta não existe mais.",
    ),
    (
        "session-rename",
        ["talk-more", "talk-rename"],
        "O nome não foi mudado",
        "Essa sessão não existe mais.",
    ),
    (
        "session-fork",
        ["talk-more", "talk-fork"],
        "A sessão não foi bifurcada",
        "Essa sessão não existe mais.",
    ),
    (
        "session-copy",
        ["talk-more", "talk-copy"],
        "A conversa não foi copiada",
        "Essa sessão não existe mais.",
    ),
    (
        "session-orchestrator",
        ["talk-more", "talk-orchestrator"],
        "Não virou orquestrador",
        "O projeto já tem um orquestrador.",
    ),
    (
        "session-stop",
        ["talk-more", "talk-stop"],
        "O agente não foi parado",
        "Essa sessão não existe mais.",
    ),
    (
        "session-archive",
        ["talk-more", "talk-archive"],
        "Não foi arquivada",
        "Essa sessão não existe mais.",
    ),
    (
        "session-unarchive",
        ["talk-more", "talk-unarchive"],
        "Não voltou para a lista",
        "Essa sessão não existe mais.",
    ),
    (
        "session-delete",
        ["talk-more", "talk-delete"],
        "Não foi apagada",
        "Essa sessão não existe mais.",
    ),
    (
        "folder-terminal",
        ["open-in", "open-in-terminal"],
        "A pasta não foi aberta",
        "Esse programa não está instalado",
    ),
    (
        "folder-files",
        ["open-in", "open-in-files"],
        "A pasta não foi aberta",
        "Esse programa não está instalado",
    ),
];

/// What some of them ask before they leave.
fn finish(rt: &mut Runtime<State>, id: &str) {
    match id {
        "session-rename" => {
            typed(rt, "Outro nome");
            press(rt, Key::Enter);
        }
        "session-delete" => click(rt, "delete-yes"),
        _ => {}
    }
}

fn act(rt: &mut Runtime<State>, id: &str) {
    let [menu, item] = ALL.iter().find(|a| a.0 == id).unwrap().1;
    click(rt, menu);
    click(rt, item);
    finish(rt, id);
}

/// What the Host takes: the first session in the field of its own, and the others.
fn archives(first: &str, others: &[&str]) -> Command {
    Command::Archive {
        session_id: first.into(),
        session_ids: others.iter().map(|id| id.to_string()).collect(),
    }
}

fn title(rt: &Runtime<State>, id: &str) -> String {
    rt.state.model.session(id).unwrap().title.clone()
}

#[test]
fn the_shortcuts_start_and_rename_and_escape_gives_the_name_up() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    press(&mut rt, Key::Function(2));
    assert_eq!(focused(&rt).is_some(), get(&rt, "rename").is_some());
    typed(&mut rt, "Nada disso");
    press(&mut rt, Key::Escape);
    assert!(get(&rt, "rename").is_none() && host.wrote().is_empty());
    assert_eq!(title(&rt, "s0"), session(0).title);
    // Leaving the field keeps it, as in the current interface.
    press(&mut rt, Key::Function(2));
    typed(&mut rt, "Ao sair");
    click_with(&mut rt, "session-s1", Mods::NONE);
    assert_eq!(title(&rt, "s0"), "Ao sair");
    command(&mut rt, 'n');
    assert!(matches!(
        host.wrote().last(),
        Some(Command::NewSession { .. })
    ));
}

#[test]
fn the_plus_of_a_project_starts_there_and_a_second_one_waits() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    // Closed, so the next one is on screen.
    click(&mut rt, "fold-/exemplo/proj-a");
    // The rows under it are still on their way up.
    run(&mut rt, 1.5);
    host.set(Scenario::HoldsWrites);
    click_with(&mut rt, "new-in-/exemplo/proj-b", Mods::NONE);
    let there = |rt: &Runtime<State>| match &rt.state.model.pending[..] {
        [one] => {
            matches!(&one.command, Command::NewSession { cwd, .. } if cwd == "/exemplo/proj-b")
        }
        _ => false,
    };
    assert!(there(&rt), "{:?}", rt.state.model.pending);
    let folded = rt
        .state
        .model
        .rows
        .iter()
        .any(|r| r.key() == "project-/exemplo/proj-b" && r.folded() == Some(true));
    assert!(!folded, "the row itself was not pressed");
    command(&mut rt, 'n');
    assert!(there(&rt), "one at a time");
}

#[test]
fn a_right_click_has_the_same_menu_and_the_focus_goes_back_to_the_row() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    right_click(&mut rt, "session-s1");
    assert_eq!(rt.state.surface, Some(Surface::Row));
    for key in [
        "talk-rename",
        "talk-fork",
        "talk-copy",
        "talk-archive",
        "talk-delete",
    ] {
        assert!(get(&rt, key).is_some(), "no {key}");
    }
    assert!(get(&rt, "talk-stop").is_none(), "this one is not at work");
    assert!(get(&rt, "talk-reload").is_none(), "that is of the open one");
    press(&mut rt, Key::Escape);
    run(&mut rt, 0.5);
    assert_eq!(rt.state.surface, None);
    assert_eq!(focused(&rt).as_deref(), Some("session-s1"));
    right_click(&mut rt, "session-s1");
    click(&mut rt, "talk-archive");
    assert!(get(&rt, "session-s1").is_none() && get(&rt, "session-s0").is_some());
}

#[test]
fn several_are_selected_and_archived_together_and_come_back_together() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    click_with(&mut rt, "session-s1", Mods::CMD | Mods::SHIFT);
    assert_eq!(rt.state.picked, ["s0", "s1"], "the open one goes along");
    assert_eq!(rt.state.model.open.as_deref(), Some("s0"));
    assert_eq!(says(&rt, "2 selecionados"), 1);
    press(&mut rt, Key::Escape);
    assert!(rt.state.picked.is_empty() && get(&rt, "selection").is_none());
    click_with(&mut rt, "session-s0", Mods::NONE);
    click_with(&mut rt, "session-s2", Mods::SHIFT);
    assert_eq!(rt.state.picked, ["s0", "s1", "s2"]);
    right_click(&mut rt, "session-s1");
    assert!(get(&rt, "talk-rename").is_none(), "only for one");
    assert_eq!(says(&rt, "Arquivar (3)"), 1);
    press(&mut rt, Key::Escape);
    click(&mut rt, "bulk-archive");
    assert!(get(&rt, "session-s1").is_none() && get(&rt, "selection").is_none());
    command(&mut rt, 'z');
    for key in ["session-s0", "session-s1", "session-s2"] {
        assert!(get(&rt, key).is_some(), "{key} did not come back");
    }
    let three = || archives("s0", &["s1", "s2"]);
    assert_eq!(host.wrote(), [three(), three()]);
}

#[test]
fn deleting_asks_first_says_what_is_lost_and_cancel_deletes_nothing() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    click(&mut rt, "talk-more");
    click(&mut rt, "talk-delete");
    assert_eq!(says(&rt, "Não dá para desfazer"), 1);
    assert_eq!(says(&rt, "Apagar “Revisar a navegação 1”?"), 1);
    assert!(host.wrote().is_empty());
    click(&mut rt, "delete-no");
    assert!(host.wrote().is_empty() && get(&rt, "session-s0").is_some());
    click_with(&mut rt, "session-s1", Mods::CMD | Mods::SHIFT);
    click(&mut rt, "bulk-delete");
    assert_eq!(says(&rt, "Apagar 2 sessões?"), 1);
    click(&mut rt, "delete-yes");
    let gone = vec!["s0".to_string(), "s1".to_string()];
    let delete = Command::DeleteSessions { session_ids: gone };
    assert_eq!(host.wrote(), [delete]);
    assert!(get(&rt, "session-s0").is_none() && get(&rt, "session-s1").is_none());
}

#[test]
fn what_is_only_for_this_computer_is_off_on_a_remote_one_and_says_why() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open_in(remote(&host));
    let why = "Só dá para fazer no computador onde o Moe roda.";
    click(&mut rt, "talk-more");
    assert!(get(&rt, "talk-delete").unwrap().disabled);
    assert_eq!(says(&rt, why), 1);
    rt.click("talk-delete");
    run(&mut rt, 0.3);
    assert_ne!(rt.state.surface, Some(Surface::Delete));
    press(&mut rt, Key::Escape);
    run(&mut rt, 0.5);
    assert!(get(&rt, "folder").unwrap().disabled);
    click(&mut rt, "open-in");
    assert_eq!(says(&rt, why), 5);
    press(&mut rt, Key::Escape);
    // The rest is done from anywhere.
    act(&mut rt, "session-archive");
    assert_eq!(host.wrote().len(), 1);
}

/// Goes with the arrows to what is keyed `key`.
fn arrow_to(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..30 {
        if focused(rt).as_deref() == Some(key) {
            return;
        }
        press(rt, Key::Down);
    }
    panic!("the arrows never reach {key}: {:?}", focused(rt));
}

#[test]
fn several_are_selected_with_the_keyboard_alone() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    let in_tree = |rt: &Runtime<State>| {
        let at = rt.elements().into_iter().find(|e| e.focused);
        at.is_some_and(|e| e.role == "treeitem")
    };
    for _ in 0..30 {
        if in_tree(&rt) {
            break;
        }
        press(&mut rt, Key::Tab);
    }
    press(&mut rt, Key::Home);
    let menu = KeyEvent::from(Key::ContextMenu);
    let shift_f10 = KeyEvent {
        key: Key::Function(10),
        mods: Mods::SHIFT,
    };
    for (row, key) in [("session-s1", menu), ("session-s2", shift_f10)] {
        arrow_to(&mut rt, row);
        rt.key(key);
        run(&mut rt, 0.5);
        assert_eq!(rt.state.surface, Some(Surface::Row), "{row}");
        arrow_to(&mut rt, "talk-select");
        press(&mut rt, Key::Enter);
        run(&mut rt, 0.5);
        assert_eq!(rt.state.surface, None);
        assert_eq!(focused(&rt).as_deref(), Some(row), "back on the row");
    }
    assert_eq!(
        rt.state.picked,
        ["s0", "s1", "s2"],
        "the open one goes along"
    );
    assert_eq!(says(&rt, "3 selecionados"), 1);
    assert!(host.wrote().is_empty());
}

/// The window with nothing drawn, on the first session; what brings a session back needs one that is archived.
fn bare(host: &TestHost, id: &str) -> Bare {
    let mut w = Bare::new(window(vec![host.named("a")]));
    w.send(Do::Open("s0".into()));
    if id == "session-unarchive" {
        let mut out = session(0);
        out.place.get_or_insert_default().archived = true;
        host.change(out);
        w.turn();
        assert!(!listed(&w, "s0"));
    }
    w
}

fn listed(w: &Bare, id: &str) -> bool {
    w.rows().contains(&format!("session-{id}"))
}

/// What some of them ask before they leave.
fn answer(w: &mut Bare, id: &str) {
    match id {
        "session-rename" => w.title(Some("Outro nome")),
        "session-delete" => w.yes(),
        _ => {}
    }
}

fn does(w: &mut Bare, id: &str) {
    w.act(id);
    answer(w, id);
}

fn undo(w: &mut Bare) {
    w.key(Key::Command('z'), Mods::CMD);
}

#[test]
fn each_action_sends_one_command_and_does_it() {
    for (id, ..) in ALL {
        let host = TestHost::new(Scenario::Ready);
        let mut w = bare(&host, id);
        let clipboard = rune::clipboard::memory();
        w.runtime().use_clipboard(&clipboard);
        does(&mut w, id);
        let wrote = host.wrote();
        assert_eq!(wrote.len(), 1, "{id}: {wrote:?}");
        assert!(w.model.pending.is_empty(), "{id}");
        assert_eq!(w.surface, None, "{id}");
        let open = w.model.open.clone();
        match (id, &wrote[0]) {
            ("session-new", Command::NewSession { cwd, .. }) => {
                assert_eq!(cwd, "/exemplo/proj-a");
                assert_eq!(open.as_deref(), Some("new60"));
                assert!(listed(&w, "new60"));
            }
            ("session-fork", Command::ForkSession { session_id }) => {
                assert_eq!(session_id, "s0");
                assert_eq!(open.as_deref(), Some("new60"));
            }
            ("session-rename", Command::RenameSession { title, .. }) => {
                assert_eq!(title, "Outro nome");
                assert_eq!(w.model.session("s0").unwrap().title, "Outro nome");
            }
            ("session-copy", Command::ExportSession { .. }) => {
                let copied = clipboard.text().map(|t| t.to_string());
                assert!(copied.is_some_and(|t| t.starts_with("# s0")));
                assert_eq!(w.told("Conversa copiada como Markdown"), 1);
            }
            ("session-orchestrator", Command::PromoteOrchestrator { replace, .. }) => {
                assert!(!replace);
                assert_eq!(w.told("Agora é o orquestrador do projeto"), 1);
            }
            ("session-stop", Command::Stop { end: None, .. }) => {
                assert_eq!(w.told("Agente parado"), 1);
            }
            ("session-archive", archive) => {
                assert_eq!(*archive, archives("s0", &[]));
                assert!(!listed(&w, "s0"));
                assert_eq!(w.told("Arquivada"), 1);
                undo(&mut w);
                assert!(listed(&w, "s0"), "undone");
                assert_eq!(host.wrote()[1..], [archives("s0", &[])]);
            }
            ("session-unarchive", unarchive) => {
                assert_eq!(*unarchive, archives("s0", &[]));
                assert!(listed(&w, "s0"));
                assert_eq!(w.told("De volta à lista"), 1);
                undo(&mut w);
                assert!(!listed(&w, "s0"), "undone");
            }
            ("session-delete", Command::DeleteSessions { session_ids }) => {
                assert_eq!(session_ids, &["s0"]);
                assert!(open.is_none() && !listed(&w, "s0"));
                let back =
                    |n: &moe_ui::writes::Notice| matches!(n.end, End::Done { undo: Some(_) });
                assert!(!w.model.notices.iter().any(back));
            }
            ("folder-terminal", Command::OpenFolder { app: Some(app), .. }) => {
                assert_eq!(app, "Terminal");
                // The button repeats it, and so does its shortcut.
                w.act("folder-open");
                let shift = Mods {
                    shift: true,
                    ..Mods::CMD
                };
                w.key(Key::Command('o'), shift);
                assert_eq!(host.wrote()[1..], [wrote[0].clone(), wrote[0].clone()]);
            }
            ("folder-files", Command::OpenFolder { app: None, .. }) => {}
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn a_refused_action_goes_back_and_says_why() {
    for (id, _, failed, why) in ALL {
        let host = TestHost::new(Scenario::Refuses);
        let mut w = bare(&host, id);
        does(&mut w, id);
        w.wait(12.0);
        assert_eq!((w.told(failed), w.told(why)), (1, 1), "{id}");
        assert_eq!(host.wrote().len(), 1, "{id} is not sent again");
        assert_eq!(w.model.open.as_deref(), Some("s0"), "{id}");
        assert_eq!(listed(&w, "s0"), id != "session-unarchive", "{id}");
        let title = &w.model.session("s0").unwrap().title;
        assert_eq!(*title, session(0).title, "{id}");
    }
}

#[test]
fn an_action_whose_answer_was_lost_is_said_once_and_never_sent_again() {
    for (id, _, failed, _) in ALL {
        let host = TestHost::new(Scenario::HoldsWrites);
        host.link(up());
        let mut w = bare(&host, id);
        does(&mut w, id);
        w.wait(10.5);
        let slow = w.model.pending.iter().map(|p| p.patience);
        assert_eq!(slow.collect::<Vec<_>>(), [Patience::Slow], "{id}");
        host.link(down());
        w.turn();
        let harmless = id == "session-copy" || id.starts_with("folder-");
        let said = if harmless {
            "Nada foi enviado"
        } else {
            "Confira na lista"
        };
        assert_eq!((w.told(failed), w.told(said)), (1, 1), "{id}");
        host.link(up());
        w.turn();
        assert!(host.wrote().is_empty(), "{id} was sent again");
        assert!(w.model.pending.is_empty(), "{id}");
        let archived = w.model.session("s0").is_some_and(archived);
        assert_eq!(archived, id == "session-unarchive", "{id}");
    }
}

#[test]
fn every_action_is_found_and_done_from_the_search() {
    for (id, ..) in ALL {
        let host = TestHost::new(Scenario::Ready);
        let mut w = bare(&host, id);
        w.find_and_do(id);
        answer(&mut w, id);
        assert_eq!(host.wrote().len(), 1, "{id}");
    }
}

#[test]
fn an_orchestrator_is_replaced_only_after_a_yes() {
    let host = TestHost::new(Scenario::Ready);
    let mut w = bare(&host, "");
    let mut old = session(1);
    old.place.get_or_insert_default().role = "coordinator".into();
    host.emit(Event::SessionUpserted { session: old });
    w.turn();
    w.act("session-orchestrator");
    assert_eq!(w.surface, Some(Surface::Replace));
    assert!(host.wrote().is_empty());
    w.yes();
    let replace = Command::PromoteOrchestrator {
        session_id: "s0".into(),
        replace: true,
    };
    assert_eq!(host.wrote(), [replace]);
    assert_eq!(w.surface, None);
    let old = w.model.session("s1");
    assert!(old.is_some_and(archived), "the old one is archived");
}

#[test]
fn with_no_connection_nothing_is_sent_and_it_says_so() {
    let host = TestHost::new(Scenario::Ready);
    host.link(up());
    let mut w = bare(&host, "");
    host.link(down());
    w.turn();
    w.act("session-archive");
    assert!(listed(&w, "s0") && host.wrote().is_empty());
    assert_eq!(w.told("Nada foi enviado"), 1);
}

#[test]
fn what_cannot_be_undone_does_not_take_the_undo_of_what_can() {
    let blocked = |w: &Bare| {
        let undo = moe_ui::actions::find("undo").unwrap();
        undo.blocked(w).is_some()
    };
    for (id, words) in [
        ("session-copy", "Conversa copiada como Markdown"),
        ("session-stop", "Agente parado"),
    ] {
        let mut w = bare(&TestHost::new(Scenario::Ready), id);
        w.act(id);
        assert_eq!(w.told(words), 1);
        assert!(blocked(&w), "{id} is not undone");
        let mut w = bare(&TestHost::new(Scenario::Ready), id);
        w.act("session-archive");
        w.act(id);
        assert_eq!((w.told("Arquivada"), w.told(words)), (1, 1));
        assert!(!listed(&w, "s0"));
        undo(&mut w);
        assert!(listed(&w, "s0"), "after {id}");
    }
    // Neither do refusals, which stay until they are closed.
    let host = TestHost::new(Scenario::Ready);
    let mut w = bare(&host, "");
    w.act("session-archive");
    host.set(Scenario::Refuses);
    for _ in 0..3 {
        w.act("session-copy");
    }
    host.set(Scenario::Ready);
    undo(&mut w);
    assert!(listed(&w, "s0"), "after three refusals");
    // A session that is gone does not come back.
    w.act("session-archive");
    does(&mut w, "session-delete");
    assert!(blocked(&w));
}

#[test]
fn the_actions_that_ask_are_done_with_the_keyboard_alone() {
    for (id, yes) in [
        ("session-rename", None),
        ("session-delete", Some("delete-yes")),
        ("session-orchestrator", Some("replace-yes")),
    ] {
        let host = TestHost::new(Scenario::Ready);
        let mut rt = open_for(&host, id);
        if id == "session-orchestrator" {
            let mut old = session(1);
            old.place.get_or_insert_default().role = "coordinator".into();
            host.emit(Event::SessionUpserted { session: old });
            run(&mut rt, 0.2);
        }
        command(&mut rt, 'k');
        let name = moe_ui::actions::find(id).unwrap().name(&rt.state.i18n);
        typed(&mut rt, &name);
        press(&mut rt, Key::Enter);
        run(&mut rt, 0.5);
        if let Some(yes) = yes {
            assert!(host.wrote().is_empty(), "{id} asks first");
            for _ in 0..5 {
                if focused(&rt).as_deref() == Some(yes) {
                    break;
                }
                press(&mut rt, Key::Tab);
            }
            assert_eq!(focused(&rt).as_deref(), Some(yes));
            press(&mut rt, Key::Enter);
        } else {
            finish(&mut rt, id);
            assert_eq!(title(&rt, "s0"), "Outro nome");
            assert_eq!(focused(&rt).as_deref(), Some("talk-more"));
        }
        let wrote = host.wrote();
        assert_eq!(wrote.len(), 1, "{id}");
        let sent = match id {
            "session-rename" => matches!(wrote[0], Command::RenameSession { .. }),
            "session-delete" => matches!(wrote[0], Command::DeleteSessions { .. }),
            _ => matches!(wrote[0], Command::PromoteOrchestrator { replace: true, .. }),
        };
        assert!(sent, "{id}: {wrote:?}");
        let undo = |e: &ElementInfo| e.key.as_deref().is_some_and(|k| k.starts_with("undo-"));
        assert!(
            id != "session-delete" || !rt.elements().iter().any(undo),
            "what is deleted does not come back"
        );
    }
}

#[test]
fn the_button_of_the_folder_opens_it_where_it_was_opened_last() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    act(&mut rt, "folder-terminal");
    click(&mut rt, "folder");
    let wrote = host.wrote();
    assert!(matches!(&wrote[0], Command::OpenFolder { app: Some(app), .. } if app == "Terminal"));
    assert_eq!(wrote[1..], [wrote[0].clone()]);
}
