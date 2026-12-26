//! What is done to a project or a group, by mouse and by keyboard: each action done, refused, and with the connection lost before the answer;
//! what is said before it is sent, and what a remote connection cannot do.

use std::path::PathBuf;

use moe_core::notice::{Button, Color, Notification, Progress};
use moe_proto::client::Link;
use moe_proto::{Command, LayoutOp, Notice, Slot};
use moe_rune::app::{Connection, State, Surface, app};
use moe_rune::bare::Bare;
use moe_rune::fixture::{Scenario, TestHost, window};
use moe_rune::model::Patience;
use moe_rune::tree::Row;
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

const FRAME: f64 = 1.0 / 60.0;
const A: &str = "project-/exemplo/proj-a";
const B: &str = "project-/exemplo/proj-b";
const PATH_A: &str = "/exemplo/proj-a";
const NEW: &str = "/exemplo/novo";

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn open_in(connection: Connection) -> Runtime<State> {
    let mut rt =
        app(window(vec![connection])).headless_runtime((1200.0, 1500.0), Env::new(false, 1.0));
    run(&mut rt, 0.5);
    rt
}

/// The first project has its orchestrator, `s1`, and there are two groups: `Loja` and `Casa`.
fn open(host: &TestHost) -> Runtime<State> {
    prepare(host);
    open_in(host.named("a"))
}

fn prepare(host: &TestHost) {
    // Closed, so what is after it is on screen.
    host.write(&layout(LayoutOp::SetOpened(
        "/exemplo/proj-b".into(),
        false,
    )));
    host.write(&Command::EditSidebar {
        edit: LayoutOp::CreateGroup("Casa".into()),
    });
    host.write(&Command::PromoteOrchestrator {
        session_id: "s1".into(),
        replace: false,
    });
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
    let mut all = rt.elements().into_iter();
    all.find(|e| e.focused).and_then(|e| e.key)
}

fn click(rt: &mut Runtime<State>, key: &str) {
    assert!(get(rt, key).is_some(), "no {key}");
    rt.click(key);
    run(rt, 0.5);
}

fn middle(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = get(rt, key).unwrap_or_else(|| panic!("no {key}")).rect;
    (x + w / 2.0, y + h / 2.0)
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

/// Goes on with Tab until the part keyed `key` has the focus.
fn tab_to(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..30 {
        if focused(rt).as_deref() == Some(key) {
            return;
        }
        press(rt, Key::Tab);
    }
    panic!("Tab never reaches {key}: {:?}", focused(rt));
}

fn layout(edit: LayoutOp) -> Command {
    Command::EditSidebar { edit }
}

fn edits(name: Option<&str>, code: Option<&str>, icon: Option<&str>) -> Command {
    Command::EditProject {
        project: PATH_A.into(),
        name: name.map(Into::into),
        icon: icon.map(Into::into),
        code: code.map(Into::into),
    }
}

/// An action, the button of its menu, its place there, what it says when it was not done, and why the made-up Host refuses it.
const ALL: [(&str, &str, &str, &str, &str); 13] = [
    (
        "project-new",
        "new",
        "new-project",
        "O projeto novo não foi aberto",
        "Essa é a pasta de trabalho de um agente",
    ),
    (
        "project-add",
        "new",
        "new-folder",
        "A pasta não entrou na lista",
        "A pasta não existe mais.",
    ),
    (
        "group-new",
        "new",
        "new-group",
        "O grupo não foi criado",
        "Esse grupo não existe mais.",
    ),
    (
        "project-move",
        "project-more-/exemplo/proj-a",
        "project-move",
        "O projeto não foi movido",
        "Esse projeto saiu da lista.",
    ),
    (
        "project-edit",
        "project-more-/exemplo/proj-a",
        "project-edit",
        "O projeto não foi salvo",
        "Outro projeto já usa esse código.",
    ),
    (
        "project-branch",
        "project-more-/exemplo/proj-a",
        "project-branch",
        "O branch não foi trocado",
        "Esse branch não existe mais.",
    ),
    (
        "project-orchestrator",
        "project-more-/exemplo/proj-b",
        "project-open",
        "O orquestrador não ligou",
        "Esse projeto saiu da lista.",
    ),
    (
        "project-stop",
        "project-more-/exemplo/proj-a",
        "project-stop",
        "O orquestrador não foi desligado",
        "Essa sessão não existe mais.",
    ),
    (
        "project-remove",
        "project-more-/exemplo/proj-a",
        "project-remove",
        "O projeto não saiu da lista",
        "Esse projeto saiu da lista.",
    ),
    (
        "group-rename",
        "group-more-0",
        "group-rename",
        "O grupo não foi renomeado",
        "Esse grupo não existe mais.",
    ),
    (
        "group-up",
        "group-more-1",
        "group-up",
        "O grupo não foi movido",
        "Esse grupo não existe mais.",
    ),
    (
        "group-down",
        "group-more-0",
        "group-down",
        "O grupo não foi movido",
        "Esse grupo não existe mais.",
    ),
    (
        "group-delete",
        "group-more-0",
        "group-delete",
        "O grupo não foi apagado",
        "Esse grupo não existe mais.",
    ),
];

/// What each one sends.
fn sent(id: &str) -> Command {
    let project = || PATH_A.to_string();
    match id {
        "project-new" => Command::NewProject { path: NEW.into() },
        "project-add" => Command::AddProject { path: NEW.into() },
        "group-new" => layout(LayoutOp::CreateGroup("Estudo".into())),
        "project-move" => layout(LayoutOp::MoveProject {
            project: project(),
            to: Slot::Group(0),
            before: None,
        }),
        "project-edit" => edits(Some("Vitrine"), None, None),
        "project-branch" => Command::SwitchBranch {
            project: project(),
            branch: "ajuste/lista".into(),
        },
        "project-orchestrator" => Command::StartOrchestrator {
            project: "/exemplo/proj-b".into(),
        },
        "project-stop" => Command::Stop {
            session_id: "s1".into(),
            end: Some(true),
            reason: None,
            lane: None,
        },
        "project-remove" => Command::RemoveProject { project: project() },
        "group-rename" => layout(LayoutOp::RenameGroup(0, "Estudo".into())),
        "group-up" => layout(LayoutOp::MoveGroup(1, -1)),
        "group-down" => layout(LayoutOp::MoveGroup(0, 1)),
        "group-delete" => layout(LayoutOp::DeleteGroup(0)),
        other => panic!("{other}"),
    }
}

/// What some of them ask before they leave, answered with the pointer or with the keyboard.
fn finish(rt: &mut Runtime<State>, id: &str, by_keys: bool) {
    let answer = |rt: &mut Runtime<State>, key: &str| {
        if by_keys {
            tab_to(rt, key);
            press(rt, Key::Enter);
        } else {
            click(rt, key);
        }
    };
    match id {
        "project-new" | "project-add" => {
            assert!(rt.file_dialog().is_some(), "{id} asks for a folder");
            rt.resolve_file_dialog(Some(PathBuf::from(NEW))).unwrap();
        }
        "group-new" | "group-rename" => {
            typed(rt, "Estudo");
            press(rt, Key::Enter);
        }
        "project-edit" => {
            typed(rt, "Vitrine");
            press(rt, Key::Enter);
        }
        "project-move" => answer(rt, "move-group-0"),
        "project-branch" => answer(rt, "switch-ajuste/lista"),
        "project-remove" => answer(rt, "remove-project-yes"),
        _ => {}
    }
    run(rt, 0.5);
}

/// Does an action from the search, with the keyboard alone.
fn search(rt: &mut Runtime<State>, id: &str) {
    command(rt, 'k');
    let name = moe_rune::actions::find(id).unwrap().name(&rt.state.i18n);
    typed(rt, &name);
    let lit = format!("commands-option-{id}");
    // Something else may have these words too.
    for _ in 0..20 {
        if get(rt, &lit).is_some_and(|e| e.fill.a > 0.0) {
            break;
        }
        press(rt, Key::Down);
    }
    press(rt, Key::Enter);
    run(rt, 0.5);
}

fn act(rt: &mut Runtime<State>, id: &str) {
    let (_, menu, item, ..) = ALL.iter().find(|a| a.0 == id).unwrap();
    click(rt, menu);
    click(rt, item);
    finish(rt, id, false);
}

fn row_of(id: &str) -> Option<&'static str> {
    match id {
        "project-orchestrator" => Some(B),
        "group-up" => Some("section-1"),
        "group-rename" | "group-down" | "group-delete" => Some("section-0"),
        "project-new" | "project-add" | "group-new" => None,
        _ => Some(A),
    }
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    let rows = rt.elements().into_iter().filter(|e| e.role == "treeitem");
    let mut rows = rows.filter(|e| !e.exiting && e.key.as_deref() == Some(key));
    rows.next().and_then(|e| e.label).unwrap_or_default()
}

#[test]
fn a_click_on_a_project_opens_its_orchestrator_and_starts_it_only_once() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    click(&mut rt, A);
    assert_eq!(rt.state.model.open.as_deref(), Some("s1"));
    assert!(host.wrote().is_empty(), "it was there already");
    assert!(get(&rt, "session-s1").is_none(), "the project is its row");
    assert!(get(&rt, "session-s0").is_some(), "the row did not close");
    host.set(Scenario::HoldsWrites);
    click(&mut rt, B);
    click(&mut rt, B);
    assert_eq!(rt.state.model.pending.len(), 1);
    host.release(false);
    run(&mut rt, 0.5);
    assert_eq!(host.wrote(), [sent("project-orchestrator")]);
}

#[test]
fn a_right_click_and_the_keyboard_open_the_same_menu_as_the_button() {
    let items = |rt: &Runtime<State>| -> Vec<String> {
        let all = rt.elements().into_iter();
        all.filter(|e| !e.exiting && e.role == "menuitem")
            .filter_map(|e| e.key)
            .collect()
    };
    for (row, button, surface) in [
        (A, "project-more-/exemplo/proj-a", Surface::Project),
        ("section-0", "group-more-0", Surface::Group),
    ] {
        let mut rt = open(&TestHost::new(Scenario::Ready));
        click(&mut rt, button);
        assert_eq!(rt.state.surface, Some(surface));
        let of_button = items(&rt);
        assert!(of_button.len() > 2, "{of_button:?}");
        press(&mut rt, Key::Escape);
        run(&mut rt, 0.5);
        assert_eq!(rt.state.surface, None);
        assert_eq!(focused(&rt).as_deref(), Some(row));
        rt.key(KeyEvent {
            key: Key::Function(10),
            mods: Mods::SHIFT,
        });
        run(&mut rt, 0.5);
        assert_eq!(items(&rt), of_button, "{row} by keyboard");
        press(&mut rt, Key::Escape);
        run(&mut rt, 0.5);
        right_click(&mut rt, row);
        assert_eq!(items(&rt), of_button, "{row} by right click");
    }
}

#[test]
fn a_code_that_is_taken_or_wrong_says_why_before_it_is_saved() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    click(&mut rt, "project-more-/exemplo/proj-a");
    click(&mut rt, "project-edit");
    press(&mut rt, Key::Tab);
    for (code, why) in [
        ("prb", "PRB já é o código de proj-b"),
        ("X", "O código tem de 2 a 5 letras"),
        ("AB1", "O código tem de 2 a 5 letras"),
    ] {
        command(&mut rt, 'a');
        typed(&mut rt, code);
        assert_eq!(says(&rt, why), 1, "{code}");
        assert!(get(&rt, "project-save").unwrap().disabled, "{code}");
        press(&mut rt, Key::Enter);
        assert_eq!(rt.state.surface, Some(Surface::EditProject), "{code}");
    }
    assert!(host.wrote().is_empty());
    command(&mut rt, 'a');
    typed(&mut rt, "vit");
    click(&mut rt, "project-save");
    assert_eq!(host.wrote(), [edits(None, Some("VIT"), None)]);
    // It can be taken back.
    command(&mut rt, 'z');
    assert_eq!(host.wrote()[1], edits(None, Some("EXA"), None));
}

#[test]
fn an_icon_is_picked_or_given_back_and_nothing_changed_sends_nothing() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    let edit = |rt: &mut Runtime<State>| {
        click(rt, "project-more-/exemplo/proj-a");
        click(rt, "project-edit");
    };
    edit(&mut rt);
    click(&mut rt, "project-save");
    assert!(host.wrote().is_empty() && rt.state.surface.is_none());
    edit(&mut rt);
    click(&mut rt, "project-icon-pick");
    let icon = "/exemplo/logo.png";
    rt.resolve_file_dialog(Some(PathBuf::from(icon))).unwrap();
    run(&mut rt, 0.2);
    assert_eq!(says(&rt, "logo.png"), 1);
    click(&mut rt, "project-save");
    edit(&mut rt);
    click(&mut rt, "project-icon-auto");
    click(&mut rt, "project-save");
    let wanted = [edits(None, None, Some(icon)), edits(None, None, Some(""))];
    assert_eq!(host.wrote(), wanted);
}

#[test]
fn giving_up_a_folder_or_a_question_sends_nothing() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    click(&mut rt, "new");
    click(&mut rt, "new-folder");
    rt.resolve_file_dialog(None).unwrap();
    run(&mut rt, 0.3);
    click(&mut rt, "project-more-/exemplo/proj-a");
    click(&mut rt, "project-remove");
    assert_eq!(says(&rt, "Remover “proj-a” da lista?"), 1);
    assert_eq!(says(&rt, "A pasta e as sessões continuam no computador"), 1);
    click(&mut rt, "remove-project-no");
    assert!(host.wrote().is_empty() && get(&rt, A).is_some());
    assert!(rt.state.model.notices.is_empty());
}

#[test]
fn a_group_cannot_have_the_name_of_another_nor_none() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    click(&mut rt, "new");
    click(&mut rt, "new-group");
    assert!(get(&rt, "group-save").unwrap().disabled, "still empty");
    typed(&mut rt, "loja");
    assert_eq!(says(&rt, "Já existe um grupo com esse nome."), 1);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.surface, Some(Surface::NameGroup));
    press(&mut rt, Key::Escape);
    assert!(host.wrote().is_empty());
}

#[test]
fn the_branch_shows_under_the_pointer_and_opens_the_choice() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    let chip = "branch-/exemplo/proj-a";
    assert!(get(&rt, chip).is_none(), "not before it is looked at");
    let (x, y) = middle(&rt, A);
    rt.pointer_move(x, y);
    run(&mut rt, 1.0);
    assert!(label(&rt, A).contains("main"), "{}", label(&rt, A));
    let (x, y) = middle(&rt, chip);
    rt.pointer_move(x, y);
    run(&mut rt, 0.1);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    run(&mut rt, 0.5);
    assert_eq!(rt.state.surface, Some(Surface::Branch));
    click(&mut rt, "switch-ajuste/lista");
    assert_eq!(host.wrote(), [sent("project-branch")]);
    // The one in use again changes nothing.
    click(&mut rt, "project-more-/exemplo/proj-a");
    click(&mut rt, "project-branch");
    click(&mut rt, "switch-ajuste/lista");
    assert_eq!(host.wrote().len(), 1);
}

/// The name in the row of the first project has all its letters.
fn name_is_whole(rt: &Runtime<State>, when: &str) {
    let [x, y, w, h] = get(rt, A).unwrap().rect;
    let all = rt.elements();
    let name = all.iter().find(|e| {
        let [ex, ey, ..] = e.rect;
        let inside = ex >= x && ex < x + w && ey >= y && ey < y + h;
        inside && !e.exiting && e.text.as_deref() == Some("proj-a")
    });
    let name = name.unwrap_or_else(|| panic!("{when}: no name"));
    assert!(!name.text_cut, "{when}: cut at {:?}", name.rect);
}

#[test]
fn a_short_project_name_is_never_cut() {
    let mut rt = open(&TestHost::new(Scenario::Ready));
    name_is_whole(&rt, "at rest");
    let (x, y) = middle(&rt, A);
    rt.pointer_move(x, y);
    run(&mut rt, 1.0);
    name_is_whole(&rt, "under the pointer, with its branch and its buttons");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    run(&mut rt, 0.5);
    name_is_whole(&rt, "pressed");
    // Its menu gives the focus back to the row, and the pointer is somewhere else: nothing of what shows under the pointer takes room.
    right_click(&mut rt, A);
    rt.pointer_move(900.0, 700.0);
    press(&mut rt, Key::Escape);
    run(&mut rt, 1.0);
    name_is_whole(&rt, "after its menu closed");
}

#[test]
fn a_list_that_does_not_come_says_so_and_can_be_asked_for_again() {
    for (menu, item, read) in [
        (
            "project-more-/exemplo/proj-a",
            "project-branch",
            "switch-main",
        ),
        ("more", "more-notices", "told-Moe-asks"),
    ] {
        let host = TestHost::new(Scenario::Ready);
        let mut rt = open(&host);
        host.set(Scenario::NoAnswer);
        click(&mut rt, menu);
        click(&mut rt, item);
        assert!(get(&rt, "sheet-skeleton").is_some(), "{item}");
        run(&mut rt, 11.0);
        assert!(get(&rt, "sheet-waiting").is_some(), "{item}");
        host.set(Scenario::Fails);
        click(&mut rt, "read-retry");
        assert!(get(&rt, "sheet-failed").is_some(), "{item}");
        host.set(Scenario::Ready);
        click(&mut rt, "read-retry");
        assert!(get(&rt, read).is_some(), "{item}");
        assert!(get(&rt, "sheet-failed").is_none(), "{item}");
    }
}

#[test]
fn what_is_only_for_this_computer_is_off_on_a_remote_one_and_says_why() {
    let host = TestHost::new(Scenario::Ready);
    prepare(&host);
    let far = Connection {
        open_host: None,
        ..host.named("a")
    };
    let mut rt = open_in(far);
    let why = "Só dá para fazer no computador onde o Moe roda.";
    for (menu, off, on) in [
        (
            "new",
            &["new-project", "new-folder", "new-group", "new-idea"][..],
            &["new-chat", "new-bot"][..],
        ),
        (
            "project-more-/exemplo/proj-a",
            &[
                "project-move",
                "project-edit",
                "project-migrate",
                "project-remove",
            ],
            &["project-branch", "project-open", "project-stop"],
        ),
        (
            "group-more-0",
            &["group-rename", "group-down", "group-delete"],
            &[],
        ),
    ] {
        click(&mut rt, menu);
        let open = rt.state.surface;
        assert_eq!(says(&rt, why), off.len(), "{menu}");
        for key in off {
            assert!(get(&rt, key).unwrap().disabled, "{key}");
            rt.click(key);
            run(&mut rt, 0.2);
            assert_eq!(rt.state.surface, open, "{key} did something");
        }
        for key in on {
            assert!(!get(&rt, key).unwrap().disabled, "{key}");
        }
        press(&mut rt, Key::Escape);
        run(&mut rt, 0.5);
    }
    assert!(host.wrote().is_empty() && rt.file_dialog().is_none());
    act(&mut rt, "project-branch");
    assert_eq!(host.wrote(), [sent("project-branch")]);
}

/// The window with nothing drawn.
fn bare(host: &TestHost) -> Bare {
    prepare(host);
    Bare::new(window(vec![host.named("a")]))
}

/// What some of them ask before they leave.
fn answer(w: &mut Bare, id: &str) {
    match id {
        "project-new" | "project-add" => w.picked(Some(NEW)),
        "group-new" | "group-rename" => {
            w.name("Estudo");
            w.yes();
        }
        "project-edit" => {
            w.name("Vitrine");
            w.yes();
        }
        "project-move" => w.put(Slot::Group(0)),
        "project-branch" => w.switch("ajuste/lista"),
        "project-remove" => w.yes(),
        _ => {}
    }
}

fn does(w: &mut Bare, id: &str) {
    w.at_row = row_of(id).map(Into::into);
    w.act(id);
    answer(w, id);
}

/// The names of the groups, from the top.
fn groups(w: &Bare) -> Vec<String> {
    let of = w.model.grouped().and_then(|p| p.layout.as_ref());
    let all = of.map(|l| l.groups.iter().map(|g| g.name.clone()));
    all.into_iter().flatten().collect()
}

#[test]
fn each_action_sends_one_command_and_the_list_has_it() {
    for (id, ..) in ALL {
        let host = TestHost::new(Scenario::Ready);
        let mut w = bare(&host);
        does(&mut w, id);
        assert_eq!(host.wrote(), [sent(id)], "{id}");
        assert!(w.model.pending.is_empty(), "{id}");
        assert_eq!(w.surface, None, "{id}");
        let open = w.model.open.clone();
        let there = |key: &str| w.rows().iter().any(|r| r == key);
        match id {
            "project-new" => {
                assert!(there("project-/exemplo/novo"));
                assert_eq!(open.as_deref(), Some("new60"), "its orchestrator");
            }
            "project-add" => {
                assert!(there("project-/exemplo/novo") && open.is_none());
                assert_eq!(w.told("Projeto na lista"), 1);
            }
            "group-new" => assert_eq!(groups(&w), ["Loja", "Casa", "Estudo"]),
            "project-move" => assert_eq!(w.told("Projeto movido"), 1),
            "project-edit" => {
                let named = |r: &Row| matches!(r, Row::Project { path, name, .. } if path == PATH_A && name == "Vitrine");
                assert!(w.model.rows.iter().any(named));
            }
            "project-branch" => assert_eq!(w.told("Branch trocado"), 1),
            "project-orchestrator" => assert_eq!(open.as_deref(), Some("new60")),
            "project-stop" => assert_eq!(w.told("Orquestrador desligado"), 1),
            "project-remove" => {
                assert_eq!(w.told("Projeto fora da lista"), 1);
                assert!(w.model.session("s0").is_some(), "its sessions stay");
            }
            "group-rename" => assert_eq!(groups(&w), ["Estudo", "Casa"]),
            "group-up" | "group-down" => assert_eq!(groups(&w), ["Casa", "Loja"]),
            "group-delete" => assert_eq!(groups(&w), ["Casa"]),
            other => panic!("{other}"),
        }
    }
}

#[test]
fn an_undo_never_reaches_the_group_that_took_the_place_of_another() {
    for id in ["group-rename", "group-new", "group-down", "project-move"] {
        // The answers come before the next one leaves, or all at the end.
        for held in [false, true] {
            let host = TestHost::new(Scenario::Ready);
            prepare(&host);
            // Where taking back its move would put it.
            host.write(&layout(LayoutOp::MoveProject {
                project: PATH_A.into(),
                to: Slot::Group(1),
                before: None,
            }));
            let mut w = Bare::new(window(vec![host.named("a")]));
            if held {
                host.set(Scenario::HoldsWrites);
            }
            does(&mut w, id);
            if !held {
                let undo = moe_rune::actions::find("undo").unwrap();
                assert!(undo.blocked(&w).is_none(), "{id} can be undone");
            }
            does(&mut w, "group-delete");
            host.set(Scenario::Ready);
            host.release(false);
            w.turn();
            assert!(w.model.pending.is_empty(), "{id}, held: {held}");
            let both = [sent(id), sent("group-delete")];
            assert_eq!(host.wrote(), both, "{id}, held: {held}");
            w.key(Key::Command('z'), Mods::CMD);
            assert_eq!(host.wrote(), both, "{id}, held: {held}: undone elsewhere");
        }
    }
}

#[test]
fn a_refused_action_goes_back_and_says_why() {
    for (id, _, _, failed, why) in ALL {
        let host = TestHost::new(Scenario::Refuses);
        let mut w = bare(&host);
        let before = w.model.rows.clone();
        does(&mut w, id);
        w.wait(1.0);
        assert_eq!((w.told(failed), w.told(why)), (1, 1), "{id}");
        assert_eq!(host.wrote().len(), 1, "{id} is not sent again");
        assert_eq!(w.model.open, None, "{id}");
        assert_eq!(w.model.rows, before, "{id}");
    }
}

#[test]
fn every_action_is_found_and_done_from_the_search() {
    for (id, ..) in ALL {
        let host = TestHost::new(Scenario::Ready);
        let mut w = bare(&host);
        w.at_row = row_of(id).map(Into::into);
        w.find_and_do(id);
        answer(&mut w, id);
        assert_eq!(host.wrote(), [sent(id)], "{id}");
    }
}

#[test]
fn an_action_whose_answer_was_lost_is_said_once_and_never_sent_again() {
    for (id, _, _, failed, _) in ALL {
        let host = TestHost::new(Scenario::HoldsWrites);
        host.link(Link::Connected { head_seq: 1 });
        let mut w = bare(&host);
        does(&mut w, id);
        w.wait(10.5);
        let slow = w.model.pending.iter().map(|p| p.patience);
        assert_eq!(slow.collect::<Vec<_>>(), [Patience::Slow], "{id}");
        host.link(Link::Reconnecting {
            attempt: 1,
            reason: "gone".into(),
        });
        w.turn();
        assert_eq!((w.told(failed), w.told("Confira na lista")), (1, 1), "{id}");
        host.link(Link::Connected { head_seq: 1 });
        w.turn();
        assert!(host.wrote().is_empty(), "{id} was sent again");
        assert!(w.model.pending.is_empty(), "{id}");
    }
}

#[test]
fn the_actions_that_ask_are_done_with_the_keyboard_alone() {
    for id in [
        "group-new",
        "project-move",
        "project-edit",
        "project-branch",
        "project-remove",
    ] {
        let host = TestHost::new(Scenario::Ready);
        let mut rt = open(&host);
        rt.state.at_row = row_of(id).map(Into::into);
        search(&mut rt, id);
        finish(&mut rt, id, true);
        assert_eq!(host.wrote(), [sent(id)], "{id}");
        // The row has the new name.
        match id {
            "group-new" => assert!(label(&rt, "section-2").starts_with("Estudo")),
            "project-edit" => assert!(label(&rt, A).starts_with("Vitrine")),
            _ => {}
        }
    }
}

#[test]
fn an_open_notice_is_answered_or_dismissed_and_stays_when_the_host_refuses() {
    let (owner, id) = (String::from("Moe"), String::from("asks"));
    let dismiss = Command::DismissNotice {
        owner: owner.clone(),
        id: id.clone(),
    };
    let action = "go".into();
    let answer = Command::ActNotice { owner, id, action };
    for (press_on, wanted, scenario) in [
        ("told-go-Moe-asks", answer, Scenario::Ready),
        ("told-close-Moe-asks", dismiss, Scenario::Refuses),
    ] {
        let host = TestHost::new(scenario);
        let mut rt = open(&host);
        search(&mut rt, "notices");
        assert_eq!(says(&rt, "A tradução terminou"), 1);
        assert!(get(&rt, "told-close-Moe-over").is_none(), "that is over");
        tab_to(&mut rt, press_on);
        press(&mut rt, Key::Enter);
        run(&mut rt, 0.5);
        assert_eq!(host.wrote(), [wanted]);
        let refused = scenario == Scenario::Refuses;
        assert_eq!(get(&rt, press_on).is_some(), refused, "{press_on}");
        assert_eq!(says(&rt, "Esse aviso já saiu."), usize::from(refused));
    }
}

#[test]
fn what_the_owner_tells_shows_in_the_corner_until_it_is_over() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    let notice = |id: &str, progress, buttons| Notice {
        owner: "Moe".into(),
        id: id.into(),
        notice: Notification {
            title: format!("Aviso {id}"),
            body: None,
            color: Color::Accent,
            progress,
            sticky: true,
            buttons,
        },
        at: 0,
        open: true,
    };
    let postpone = Button {
        label: "Adiar".into(),
        action: "later".into(),
    };
    let restarts = notice("restart", Progress::Indeterminate, vec![postpone]);
    // Progress with nothing to press is the title bar's.
    let runs = notice("runs", Progress::Fraction(0.5), vec![]);
    rt.update(|s, _| s.shows(vec![restarts, runs]));
    run(&mut rt, 0.5);
    assert_eq!(says(&rt, "Aviso restart"), 1);
    assert_eq!(says(&rt, "Aviso runs"), 0);
    click(&mut rt, "said-later-Moe-restart");
    let answer = Command::ActNotice {
        owner: "Moe".into(),
        id: "restart".into(),
        action: "later".into(),
    };
    assert_eq!(host.wrote(), [answer]);
    rt.update(|s, _| s.shows(vec![]));
    run(&mut rt, 1.0);
    assert_eq!(says(&rt, "Aviso restart"), 0);
}

/// Card MOE-1259: a press in the column narrows the list to a project, shows its orchestrator and who works on it; the list goes after what is opened.
#[test]
fn the_column_of_projects_goes_to_one_and_back_to_all() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    assert!(get(&rt, B).is_some() && get(&rt, "go-board").is_none());
    click(&mut rt, "rail-/exemplo/proj-a");
    assert_eq!(
        rt.state.model.open.as_deref(),
        Some("s1"),
        "its orchestrator"
    );
    assert!(get(&rt, B).is_none(), "only one project");
    for key in [A, "go-board", "go-changes", "team", "team-s1"] {
        assert!(get(&rt, key).is_some(), "no {key}");
    }
    // Its row and the column say who it is, not the name of the project again.
    assert!(
        get(&rt, A)
            .unwrap()
            .label
            .unwrap()
            .starts_with("Orquestrador")
    );
    // Who works on it is under a part that opens when asked for.
    let all = rt.elements();
    let part = all.iter().filter_map(|e| e.key.clone());
    let part = part.into_iter().find(|k| k.starts_with("part-project"));
    click(&mut rt, &part.unwrap());
    // Turned away and back.
    click(&mut rt, "go-team");
    assert!(get(&rt, "team").is_none());
    click(&mut rt, "go-team");
    // The changes are a page: the column stays, and the same item brings the conversation back.
    click(&mut rt, "go-changes");
    assert!(moe_rune::panel::is_visible(
        &rt.state,
        moe_core::tiles::Pane::Changes
    ));
    assert!(get(&rt, "project-page").is_some() && get(&rt, "team").is_some());
    click(&mut rt, "go-changes");
    assert!(get(&rt, "project-page").is_none());
    // The board of the project, and back to the conversation.
    click(&mut rt, "go-board");
    assert_eq!(rt.state.model.board.as_deref(), Some(PATH_A));
    click(&mut rt, "go-board");
    assert_eq!(rt.state.model.open.as_deref(), Some("s1"));
    // What is opened elsewhere takes the list with it.
    rt.update(|s, tx| {
        let there = s.go(tx.clock(), moe_rune::watch::Place::Session("s8".into()));
        assert!(there);
    });
    run(&mut rt, 0.5);
    assert_eq!(rt.state.model.focused(), Some("/exemplo/proj-b"));
    click(&mut rt, "rail-home");
    assert_eq!(rt.state.model.focused(), None);
    assert!(get(&rt, A).is_some() && get(&rt, B).is_some());
    assert_eq!(
        rt.state.model.open.as_deref(),
        Some("s8"),
        "nothing else moved"
    );
}

/// The menu of a project opens from the column too, while the list is of another one.
#[test]
fn the_menu_of_a_project_opens_from_the_column() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = open(&host);
    click(&mut rt, "rail-/exemplo/proj-a");
    right_click(&mut rt, "rail-/exemplo/proj-b");
    assert_eq!(rt.state.surface, Some(Surface::Project));
    assert!(get(&rt, "project-edit").is_some());
}

#[test]
fn the_list_of_the_product_is_of_one_project_from_the_start() {
    let host = TestHost::new(Scenario::Ready);
    let mut state = window(vec![host.named("a")]);
    state.model.narrow = true;
    let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0));
    run(&mut rt, 1.0);
    assert!(rt.state.model.focused().is_some());
    // All of them are still a press away, and what is opened there takes the list to its project.
    click(&mut rt, "rail-home");
    assert_eq!(rt.state.model.focused(), None);
    rt.update(|s, tx| {
        assert!(s.go(tx.clock(), moe_rune::watch::Place::Session("s8".into())));
    });
    run(&mut rt, 0.5);
    assert_eq!(rt.state.model.focused(), Some("/exemplo/proj-b"));
}
