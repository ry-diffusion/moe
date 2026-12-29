//! What the panes beside a conversation do: the terminal and its tabs, the changes, the tasks and the activity.

use moe_core::tiles::Pane;
use moe_proto::Command;
use moe_proto::client::Link;
use moe_rune::app::Surface;
use moe_rune::bare::Bare;
use moe_rune::fixture::{Scenario, TestHost, window};
use moe_rune::model::Event;
use moe_rune::panel::is_visible;
use rune::{Key, Mods};

const FILE: &str = "src/loja/pedido.rs";

fn opened(host: &TestHost, pane: &str) -> Bare {
    let mut b = Bare::new(window(vec![host.named("a")]));
    b.send(Event::Open("s0".into()));
    b.act(pane);
    // A tab is asked for, opened, listed and read, one after the other.
    b.wait(0.1);
    b.turn();
    b
}

fn on(scenario: Scenario, pane: &str) -> (Bare, TestHost) {
    let host = TestHost::new(scenario);
    (opened(&host, pane), host)
}

fn wrote(host: &TestHost, is: impl Fn(&Command) -> bool) -> usize {
    host.wrote().iter().filter(|c| is(c)).count()
}

/// The words on the screen of the shell.
fn screen(b: &Bare) -> String {
    let rows = b.model.panes.screen().and_then(|s| s.rows.clone());
    let row = |r: &Vec<moe_proto::TermRun>| r.iter().map(|r| r.text.as_str()).collect::<String>();
    rows.unwrap_or_default()
        .iter()
        .map(row)
        .collect::<Vec<_>>()
        .join("\n")
}

fn opens(c: &Command) -> bool {
    matches!(c, Command::TermOpen { .. })
}

#[test]
fn the_terminal_opens_one_shell_by_itself_and_takes_what_is_typed() {
    let (mut b, host) = on(Scenario::Ready, "panel-terminal");
    assert_eq!(wrote(&host, opens), 1);
    for c in ["l", "s"] {
        assert!(b.in_terminal(Key::Text(c.into()), Mods::default()));
    }
    b.in_terminal(Key::Enter, Mods::default());
    assert_eq!(screen(&b), "proj-a $ ls\nproj-a $ ");
    b.paste_in_terminal("um\ndois");
    assert!(screen(&b).ends_with("proj-a $ um\nproj-a $ dois"));
    // The shortcuts of the window are not of the shell.
    let window = Mods {
        cmd: true,
        ctrl: true,
        shift: true,
        ..Mods::default()
    };
    assert!(!b.in_terminal(Key::Text("k".into()), window));
    assert_eq!(wrote(&host, opens), 1, "nobody gets a second one by itself");
}

#[test]
fn a_tab_is_opened_picked_and_closed_and_the_last_one_may_be_closed() {
    let (mut b, host) = on(Scenario::Ready, "panel-terminal");
    let first = b.model.panes.tab().unwrap().tab.clone();
    b.act("term-new");
    let second = b.model.panes.tab().unwrap().tab.clone();
    assert_ne!(first, second, "the new one is on show");
    b.act("term-close");
    b.yes();
    assert_eq!(b.model.panes.tab().unwrap().tab, first);
    b.act("term-close");
    b.yes();
    b.wait(4.0);
    assert!(b.model.panes.tab().is_none());
    assert_eq!(wrote(&host, opens), 2, "who closed the last one wants none");
}

#[test]
fn a_shell_that_lives_is_closed_only_after_a_yes_and_an_ended_one_at_once() {
    let (mut b, host) = on(Scenario::Ready, "panel-terminal");
    let closes = |c: &Command| matches!(c, Command::TermClose { .. });
    let first = b.model.panes.tab().unwrap().tab.clone();
    b.act("term-close");
    assert_eq!(b.surface, Some(Surface::CloseTab));
    assert_eq!(wrote(&host, closes), 0);
    // The question is about the tab it was asked for, not about the one that came on show meanwhile.
    host.write(&Command::TermOpen {
        session_id: Some("s0".into()),
        cwd: None,
        title: None,
    });
    b.wait(4.0);
    b.yes();
    assert_eq!(b.surface, None);
    let of_first = |c: &Command| matches!(c, Command::TermClose { tab } if *tab == first);
    assert_eq!((wrote(&host, closes), wrote(&host, of_first)), (1, 1));
    let second = b.model.panes.tab().unwrap().tab.clone();
    host.ends(&second);
    b.wait(4.0);
    b.act("term-close");
    assert_eq!(b.surface, None);
    assert_eq!(wrote(&host, closes), 2);
}

#[test]
fn a_shell_that_ended_gives_its_place_to_a_new_one_at_the_next_key() {
    let (mut b, host) = on(Scenario::Ready, "panel-terminal");
    let first = b.model.panes.tab().unwrap().tab.clone();
    host.ends(&first);
    b.wait(4.0);
    assert!(!b.model.panes.tab().unwrap().running);
    b.in_terminal(Key::Enter, Mods::default());
    let now = b.model.panes.tab().unwrap();
    assert!(now.running && now.tab != first);
}

#[test]
fn what_is_selected_in_the_terminal_is_copied() {
    let (mut b, _) = on(Scenario::Ready, "panel-terminal");
    let clipboard = rune::clipboard::memory();
    b.runtime().use_clipboard(&clipboard);
    b.select_in_terminal((0, 0), (5, 0));
    b.act("term-copy");
    let copied = clipboard.text().map(|t| t.to_string());
    assert_eq!(copied.as_deref(), Some("proj-a"));
}

#[test]
fn the_shell_is_told_its_size_once() {
    let (mut b, host) = on(Scenario::Ready, "panel-terminal");
    let sized = |c: &Command| matches!(c, Command::TermResize { .. });
    b.terminal_fits((80, 24));
    b.terminal_fits((80, 24));
    assert_eq!(wrote(&host, sized), 1);
    b.terminal_fits((100, 24));
    assert_eq!(wrote(&host, sized), 2);
}

#[test]
fn a_long_output_asks_for_one_screen_at_a_time() {
    let (mut b, host) = on(Scenario::Ready, "panel-terminal");
    let tab = b.model.panes.tab().unwrap().tab.clone();
    for n in 0..5_000 {
        host.says(&tab, &format!("linha {n}"));
    }
    b.turn();
    let all = screen(&b);
    assert!(all.ends_with("linha 4999"), "{all}");
    assert!(all.lines().count() <= 40, "only what is in sight comes");
}

#[test]
fn the_files_are_staged_and_committed_and_the_words_go_with_them() {
    let (mut b, host) = on(Scenario::Ready, "panel-changes");
    b.act("changes-commit");
    assert_eq!(b.changes_lack(), Some("changes-msg-needed"));
    b.commit_message("Arruma a vitrine");
    b.stage("src/loja/vitrine.rs", false);
    b.act("changes-commit");
    assert_eq!(b.changes_lack(), Some("changes-stage-needed"));
    b.act("changes-stage-all");
    b.act("changes-commit");
    let commit = Command::CommitChanges {
        session_id: "s0".into(),
        message: "Arruma a vitrine".into(),
        confirm: None,
    };
    assert!(host.wrote().contains(&commit));
    assert_eq!(b.told("Commit feito"), 1);
    b.act("changes-push");
    assert!(b.model.panes.changes.shown().unwrap().files.is_empty());
}

#[test]
fn the_list_of_changes_is_read_again_when_the_pane_comes_back() {
    let (mut b, host) = on(Scenario::Ready, "panel-changes");
    let files = |b: &Bare| b.model.panes.changes.shown().unwrap().files.len();
    let before = files(&b);
    b.act("panel-changes");
    // Somebody else commits while nobody looks, well inside the pace of the reads.
    host.write(&Command::CommitChanges {
        session_id: "s0".into(),
        message: "de fora".into(),
        confirm: None,
    });
    b.act("panel-changes");
    b.turn();
    // The one that was staged went with that commit.
    assert_eq!(files(&b), before - 1);
}

#[test]
fn a_commit_to_the_base_branch_asks_first() {
    let host = TestHost::new(Scenario::Ready).on_base();
    let mut b = opened(&host, "panel-changes");
    b.commit_message("Direto");
    b.act("changes-commit");
    assert_eq!(b.surface, Some(Surface::CommitBase));
    let commits = |c: &Command| matches!(c, Command::CommitChanges { .. });
    assert_eq!(wrote(&host, commits), 0);
    b.yes();
    let confirmed =
        |c: &Command| matches!(c, Command::CommitChanges { confirm: Some(b), .. } if b == "main");
    assert_eq!(wrote(&host, confirmed), 1);
}

#[test]
fn the_comments_go_to_the_agent_and_stay_when_the_host_refuses() {
    let (mut b, host) = on(Scenario::Ready, "panel-changes");
    b.open_change(FILE);
    b.comment(5, "Falta um teste.");
    b.comment(5, "Falta um teste aqui.");
    assert_eq!(b.comments(), 1, "a line has one");
    host.set(Scenario::Refuses);
    b.review();
    assert_eq!(b.comments(), 1);
    host.set(Scenario::Ready);
    b.review();
    assert_eq!(b.comments(), 0);
    let told = |c: &Command| matches!(c, Command::ReviewChanges { comments, .. } if comments[0].path == FILE && comments[0].comment == "Falta um teste aqui.");
    assert_eq!(wrote(&host, told), 2);
    b.open_change(FILE);
    b.comment(5, "   ");
    assert_eq!(b.comments(), 0, "no words, no comment");
}

#[test]
fn an_open_file_shows_what_the_agent_rewrote_though_the_counts_are_the_same() {
    let (mut b, host) = on(Scenario::Ready, "panel-changes");
    b.open_change(FILE);
    let has = |b: &Bare, words: &str| format!("{:?}", b.model.panes.lines).contains(words);
    assert!(has(&b, "vitrine.item(0)"));
    let files = |b: &Bare| b.model.panes.changes.shown().unwrap().files.clone();
    let before = files(&b);
    host.rewrites("vitrine.novo");
    b.wait(6.0);
    assert_eq!(files(&b), before);
    assert!(has(&b, "vitrine.novo(0)") && !has(&b, "vitrine.item"));
}

#[test]
fn what_else_the_changes_touch_goes_to_the_box_as_a_question() {
    let (mut b, _) = on(Scenario::Ready, "panel-changes");
    b.act("changes-blast");
    b.write("Antes, olhe a vitrine.");
    b.act("changes-audit");
    let words = b.model.draft().map(|d| d.text.text.clone()).unwrap();
    assert!(words.starts_with("Antes, olhe a vitrine.\n\n"), "{words}");
    assert!(words.contains("src/loja/vitrine.rs"), "{words}");
}

/// Card MOE-1295: the changes are the same before and after, so they do not say that a radius refused in between can be asked for again.
#[test]
fn a_radius_refused_while_it_was_off_comes_once_it_is_on() {
    let (mut b, host) = on(Scenario::Ready, "panel-changes");
    let mut other = opened(&host, "panel-changes");
    let turn = |b: &mut Bare, on| b.send(Event::Write(Command::SetBlastRadius { on }));
    turn(&mut other, false);
    b.act("changes-blast");
    assert!(b.model.panes.blast.load.error().is_some());
    turn(&mut b, true);
    b.wait(0.1);
    assert!(b.model.panes.blast.shown().is_some());
}

#[test]
fn a_task_of_the_project_runs_and_one_that_asks_for_a_yes_asks() {
    let (mut b, host) = on(Scenario::Ready, "panel-tasks");
    let ran = |name: &'static str, yes| {
        move |c: &Command| {
            matches!(c, Command::RunTask { name: n, args, approved, .. }
                if n == name && args == "-p loja" && *approved == yes)
        }
    };
    b.run_task("nextest", "-p loja");
    assert_eq!(wrote(&host, ran("nextest", false)), 1);
    b.run_task("publicar", "-p loja");
    assert_eq!(b.surface, Some(Surface::RunTask));
    assert_eq!(wrote(&host, ran("publicar", true)), 0);
    b.yes();
    assert_eq!(wrote(&host, ran("publicar", true)), 1);
}

#[test]
fn the_file_of_the_tasks_is_saved_only_when_it_is_right_and_only_here() {
    let (mut b, host) = on(Scenario::Ready, "panel-tasks");
    b.act("tasks-edit");
    assert!(!b.save_tasks("[[task]"), "it says what is wrong");
    let saves = |c: &Command| matches!(c, Command::SetProjectTasks { .. });
    assert_eq!(wrote(&host, saves), 0);
    assert!(b.save_tasks("[[task]]\nname = \"a\"\ncmd = \"echo a\"\n"));
    assert_eq!(wrote(&host, saves), 1);

    let mut far = host.named("longe");
    far.open_host = None;
    let mut b = Bare::new(window(vec![far]));
    b.send(Event::Open("s0".into()));
    b.act("panel-tasks");
    let edit = moe_rune::actions::find("tasks-edit").unwrap();
    assert_eq!(edit.blocked(&b), Some(b.i18n.t("act-only-here")));
}

#[test]
fn a_pane_out_of_sight_asks_for_nothing_and_a_refusal_says_why() {
    let (mut b, host) = on(Scenario::Refuses, "panel-terminal");
    assert!(b.model.panes.tab().is_none());
    assert_eq!(b.told("O terminal não abriu"), 1);
    b.wait(4.0);
    assert_eq!(wrote(&host, opens), 1, "it does not insist");
    b.act("panel-terminal");
    assert!(!is_visible(&b, Pane::Terminal));
    assert!(!b.model.panes.need.terminal);
}

#[test]
fn what_failed_comes_when_it_is_asked_again() {
    let (mut b, host) = on(Scenario::PanelsFail, "panel-changes");
    assert!(b.model.panes.changes.load.error().is_some());
    host.set(Scenario::Ready);
    let read = moe_rune::model::Read::Panel(moe_rune::panes::Ask::Changes("s0".into()));
    b.send(Event::Again(read));
    assert_eq!(b.model.panes.changes.shown().unwrap().files.len(), 3);
}

#[test]
fn without_a_connection_what_was_read_stays_and_the_rest_comes_with_it() {
    let (mut b, host) = on(Scenario::Ready, "panel-changes");
    let files = |b: &Bare| b.model.panes.changes.shown().map(|c| c.files.len());
    host.link(Link::Absent);
    b.wait(4.0);
    assert_eq!(files(&b), Some(3), "it can still be read");
    b.act("panel-tasks");
    assert!(b.model.panes.tasks.shown().is_none());
    let asks = host.wrote().len();
    host.link(Link::Connected { head_seq: 1 });
    b.wait(4.0);
    assert!(b.model.panes.tasks.shown().is_some());
    assert_eq!(files(&b), Some(3));
    assert_eq!(host.wrote().len(), asks, "nothing is done by itself");
}

#[test]
fn what_is_typed_without_a_connection_never_reaches_the_shell() {
    let (mut b, host) = on(Scenario::Ready, "panel-terminal");
    host.link(Link::Absent);
    b.wait(0.1);
    b.paste_in_terminal("rm a.txt\n");
    b.in_terminal(Key::Text("x".into()), Mods::default());
    b.in_terminal(Key::Enter, Mods::default());
    host.link(Link::Connected { head_seq: 1 });
    b.wait(4.0);
    let typed = |c: &Command| matches!(c, Command::TermInput { .. });
    assert_eq!(wrote(&host, typed), 0);
    b.in_terminal(Key::Text("y".into()), Mods::default());
    b.wait(0.1);
    assert_eq!(wrote(&host, typed), 1, "and then it takes keys again");
    assert!(screen(&b).ends_with("$ y"), "{}", screen(&b));
}

const THEIRS: &str = "[[task]]\nname = \"deles\"\ncmd = \"echo a\"\n";
const MINE: &str = "[[task]]\nname = \"meu\"\ncmd = \"echo b\"\n";

#[test]
fn the_file_of_the_tasks_is_the_one_the_project_has_now() {
    let (mut b, host) = on(Scenario::Ready, "panel-tasks");
    b.act("panel-tasks");
    host.writes_tasks(THEIRS);
    b.act("panel-tasks");
    b.wait(0.1);
    b.act("tasks-edit");
    assert_eq!(b.tasks_file(), Some(THEIRS), "read again with the pane");

    // Written by somebody else while it is open: untouched it follows, and what was written here is not lost.
    host.writes_tasks("");
    b.wait(6.0);
    assert_eq!(b.tasks_file(), Some(""));
    b.write_tasks(MINE);
    assert!(!b.take_their_tasks(), "nobody else wrote");
    host.writes_tasks(THEIRS);
    b.wait(6.0);
    assert_eq!(b.tasks_file(), Some(MINE));
    assert!(b.take_their_tasks(), "it says so");
    assert_eq!(b.tasks_file(), Some(THEIRS));
}

#[test]
fn another_conversation_does_not_throw_away_what_was_written_in_the_file_of_the_tasks() {
    let (mut b, _) = on(Scenario::Ready, "panel-tasks");
    b.act("tasks-edit");
    b.write_tasks(MINE);
    b.send(Event::Open("s8".into()));
    b.wait(0.1);
    assert_eq!(
        b.tasks_file(),
        None,
        "the one of another project is not here"
    );
    b.send(Event::Open("s0".into()));
    b.act("panel-tasks");
    b.wait(0.1);
    assert_eq!(b.tasks_file(), Some(MINE));
    assert!(b.save_tasks(MINE));
}
