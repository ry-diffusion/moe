//! The sheets of the board and its decisions, without a window: what is read and when, what each choice sends, and what stays after a refusal.

use moe_i18n::{I18n, Lang};
use moe_proto::client::Link;
use moe_proto::{Command, Event as Wire, MigrateScope, SettingsValues};
use moe_rune::app::Surface;
use moe_rune::bare::Bare;
use moe_rune::fixture::{Scenario, TestHost, window};
use moe_rune::load::Load;
use moe_rune::model::{Event, Read};

const A: &str = "/exemplo/proj-a";

fn on_board(host: &TestHost) -> Bare {
    let mut w = Bare::new(window(vec![host.named("a")]));
    w.at_row = Some(format!("project-{A}"));
    w.act("board-open");
    w
}

fn board(scenario: Scenario) -> (TestHost, Bare) {
    let host = TestHost::new(scenario);
    let w = on_board(&host);
    (host, w)
}

fn blocked(w: &Bare, id: &str) -> Option<String> {
    let action = moe_rune::actions::find(id).unwrap();
    action.blocked(w)
}

#[test]
fn the_count_of_done_cards_is_singular_for_one() {
    let says = |lang, n: i64| I18n::new(lang).ta("plain-done", &[("n", n.into())]);
    let plain = |s: String| s.replace(['\u{2068}', '\u{2069}'], "");
    assert_eq!(plain(says(Lang::PtBr, 1)), "1 pronto");
    assert_eq!(plain(says(Lang::PtBr, 2)), "2 prontos");
    assert_eq!(plain(says(Lang::En, 1)), "1 card done");
    assert_eq!(plain(says(Lang::En, 2)), "2 cards done");
}

#[test]
fn each_switch_and_limit_changes_at_once_and_is_undone() {
    let (host, mut w) = board(Scenario::Board);
    w.act("board-queue");
    assert_eq!(w.surface, Some(Surface::Queue));
    w.act("board-queue-toggle");
    w.limit(None, 7);
    w.limit(Some("oficina"), 3);
    let now = w.model.board_settings().unwrap();
    assert_eq!((now.queue, now.worker_limit), (false, 7));
    let all = w.model.machines();
    assert_eq!(all.iter().map(|m| m.limit).collect::<Vec<_>>(), [4, 3]);
    let project = A.to_string();
    assert_eq!(
        host.wrote(),
        [
            Command::SetStartQueue {
                project: project.clone(),
                on: false
            },
            Command::SetWorkerLimit { project, limit: 7 },
            Command::SetMachineWorkerLimit {
                machine: "oficina".into(),
                limit: 3
            },
        ]
    );
    w.act("undo");
    assert_eq!(w.model.machines()[1].limit, 0, "the last one is undone");
    // What is picked already sends nothing.
    let sent = host.wrote().len();
    w.limit(None, 7);
    w.limit(Some("oficina"), 65);
    assert_eq!(host.wrote().len(), sent);
}

#[test]
fn a_choice_that_was_refused_goes_back_and_says_why() {
    let (_, mut w) = board(Scenario::Refuses);
    w.act("board-autopilot");
    w.act("board-autopilot-toggle");
    assert!(!w.model.board_settings().unwrap().autopilot);
    w.act("board-gate");
    assert!(w.model.board_settings().unwrap().gate);
    let title = w.i18n.t("write-gate-failed");
    assert_eq!(w.told(&title), 1);
}

#[test]
fn the_council_decides_only_with_the_autopilot() {
    let (host, mut w) = board(Scenario::Board);
    let why = w.i18n.t("fsd-toast-needs-autopilot");
    assert_eq!(blocked(&w, "board-council"), Some(why.clone()));
    w.act("board-autopilot-toggle");
    w.act("board-council");
    assert!(w.model.board_settings().unwrap().fsd);
    w.act("board-autopilot-toggle");
    let now = w.model.board_settings().unwrap();
    assert!(!now.autopilot && !now.fsd);
    assert_eq!(blocked(&w, "board-council"), Some(why));
    // It is turned on elsewhere: the settings are read again.
    host.write(&Command::SetAutopilot {
        project: A.into(),
        on: true,
    });
    host.write(&Command::SetFsd {
        project: A.into(),
        on: true,
    });
    let values = SettingsValues::autopilot(true);
    host.emit(Wire::SettingsChanged {
        project: Some(A.into()),
        values,
    });
    w.turn();
    assert!(w.model.board_settings().unwrap().fsd);
}

#[test]
fn the_choice_is_on_the_screen_while_the_host_does_not_answer() {
    let (_, mut w) = board(Scenario::HoldsWrites);
    w.act("board-gate");
    assert!(!w.model.board_settings().unwrap().gate);
    assert!(w.model.settings.shown().unwrap().gate, "not told yet");
}

#[test]
fn the_team_and_the_council_are_picked_by_their_own_commands() {
    let (host, mut w) = board(Scenario::Board);
    w.act("board-team");
    assert!(w.model.sheets.engines.shown().is_some());
    w.pick("worker", Some("claude"), Some("claude-sonnet-5"));
    let council = moe_rune::sheets::COUNCIL[0];
    w.pick(council, Some("codex"), None);
    let now = w.model.board_settings().unwrap();
    assert_eq!(now.team["worker"].model.as_deref(), Some("claude-sonnet-5"));
    assert_eq!(now.council[council].agent.as_deref(), Some("codex"));
    assert!(matches!(
        host.wrote()[..],
        [Command::SetTeamPick { .. }, Command::SetCouncilPick { .. }]
    ));
    w.pick("worker", None, None);
    let now = w.model.board_settings().unwrap();
    assert_eq!(now.team["worker"], Default::default());
}

#[test]
fn from_another_computer_all_is_read_and_what_is_only_there_is_off() {
    let host = TestHost::new(Scenario::Board);
    let mut far = host.named("a");
    far.open_host = None;
    let mut w = Bare::new(window(vec![far]));
    w.at_row = Some(format!("project-{A}"));
    w.act("board-open");
    for id in ["queue-toggle", "autopilot-toggle", "gate", "council"] {
        let why = blocked(&w, &format!("board-{id}"));
        assert_eq!(why, Some(w.i18n.t("act-only-here")), "{id}");
    }
    w.act("board-queue");
    w.limit(None, 7);
    w.limit(Some("local"), 7);
    w.pick("worker", Some("codex"), None);
    w.base("ajuste/lista");
    w.act("board-rules");
    assert!(w.model.sheets.rules.shown().is_some());
    w.sheets.rules.text.replace_text("outra = 1\n");
    w.yes();
    assert!(host.wrote().is_empty());
    // A pull request can be watched from anywhere.
    w.act("board-watch");
    w.sheets.watch.url.replace_text("exemplo/proj-a#3");
    w.yes();
    assert!(matches!(host.wrote()[..], [Command::WatchPr { .. }]));
}

#[test]
fn refused_rules_stay_in_the_box_and_the_taken_ones_close_the_sheet() {
    let (host, mut w) = board(Scenario::Refuses);
    w.act("board-rules");
    let was = w.sheets.rules.text.text.clone();
    assert!(was.contains("min_free_gb"));
    w.yes();
    assert!(host.wrote().is_empty(), "nothing changed");
    let new = format!("{was}# mais\n");
    w.sheets.rules.text = rune::TextEdit::new(&new);
    w.yes();
    assert_eq!(w.surface, Some(Surface::Rules));
    assert_eq!(w.sheets.rules.text.text, new);
    assert_eq!(w.told(&w.i18n.t("write-rules-failed")), 1);
    // Closed and opened again, it is still there.
    w.surface = None;
    w.turn();
    w.act("board-rules");
    assert_eq!(w.sheets.rules.text.text, new);
    host.set(Scenario::Board);
    w.yes();
    assert_eq!(w.surface, None);
    assert_eq!(w.model.sheets.rules.shown(), Some(&new));
}

#[test]
fn rules_changed_elsewhere_are_not_written_over_in_silence() {
    let (host, mut w) = board(Scenario::Board);
    w.act("board-rules");
    let mine = "meu = 1\n";
    w.sheets.rules.text = rune::TextEdit::new(mine);
    assert!(!w.take_their_rules(), "they are the same still");
    host.write(&Command::SetProjectRules {
        project: A.into(),
        text: "deles = 1\n".into(),
    });
    w.act("board-rules");
    assert_eq!(w.sheets.rules.text.text, mine);
    assert!(w.take_their_rules());
    assert_eq!(w.sheets.rules.text.text, "deles = 1\n");
}

#[test]
fn a_pull_request_is_watched_paused_and_left() {
    let (host, mut w) = board(Scenario::Board);
    w.act("board-watch");
    w.yes();
    assert!(host.wrote().is_empty(), "there is no address yet");
    let url = "https://github.com/exemplo/proj-a/pull/3";
    w.sheets.watch.url.replace_text(url);
    w.sheets.watch.on = [false; 4];
    w.yes();
    assert!(host.wrote().is_empty(), "it would never tell");
    w.sheets.watch.on[2] = true;
    w.yes();
    let of = |w: &Bare, target: &str| {
        let all = w.model.sheets.watchers.shown().unwrap();
        all.iter().find(|x| x.target == target).cloned()
    };
    let new = of(&w, "exemplo/proj-a#3").unwrap();
    assert_eq!(new.triggers, ["review"]);
    assert_eq!(w.sheets.watch.url.text, "", "ready for the next one");
    let id = new.id;
    w.send(Event::Write(Command::PauseWatcher {
        id: id.clone(),
        paused: true,
    }));
    assert_eq!(of(&w, "exemplo/proj-a#3").unwrap().state, "paused");
    w.send(Event::Write(Command::RemoveWatcher { id }));
    assert_eq!(of(&w, "exemplo/proj-a#3"), None);
    host.set(Scenario::Refuses);
    w.sheets.watch.url.replace_text("isto não é um PR");
    w.yes();
    assert_eq!(w.sheets.watch.url.text, "isto não é um PR");
    assert_eq!(w.told(&w.i18n.t("write-watch-failed")), 1);
}

#[test]
fn the_base_branch_is_picked_and_the_sheet_closes() {
    let (host, mut w) = board(Scenario::Board);
    w.act("board-base");
    w.base("ajuste/lista");
    assert_eq!(w.surface, None);
    let now = w.model.board_settings().unwrap();
    assert_eq!(now.base.as_deref(), Some("ajuste/lista"));
    assert_eq!(host.wrote().len(), 1);
}

#[test]
fn a_decision_of_the_council_is_overturned_here_or_elsewhere() {
    let (host, mut w) = board(Scenario::Board);
    w.act("board-decisions");
    assert!(w.sheets.decisions);
    let over = |w: &Bare| {
        let all = w.model.sheets.council.shown().unwrap();
        all.iter().map(|d| (d.id, d.overturned)).collect::<Vec<_>>()
    };
    assert_eq!(over(&w), [(2, false), (1, true)], "the newest first");
    host.write(&Command::SetAutopilot {
        project: A.into(),
        on: true,
    });
    host.emit(Wire::SettingsChanged {
        project: Some(A.into()),
        values: SettingsValues {
            council_overturned: Some(2),
            autopilot: Some(true),
            ..SettingsValues::default()
        },
    });
    w.turn();
    assert_eq!(over(&w), [(2, true), (1, true)]);
    assert!(w.model.board_settings().unwrap().autopilot);
    let (_, mut w) = board(Scenario::Board);
    w.act("board-decisions");
    w.send(Event::Write(Command::CouncilOverturn { decision: 2 }));
    assert_eq!(over(&w), [(2, true), (1, true)]);
    w.act("board-decisions");
    assert!(!w.sheets.decisions, "the cards are back");
}

#[test]
fn a_decision_of_the_project_is_read_whole() {
    let (_, mut w) = board(Scenario::Board);
    w.act("board-decisions");
    let all = w.model.sheets.adrs.shown().unwrap();
    assert_eq!(all.iter().map(|a| a.number).collect::<Vec<_>>(), [2, 1]);
    w.adr(1);
    let (number, text) = w.model.sheets.adr.as_ref().unwrap();
    assert_eq!(*number, 1);
    assert!(text.shown().unwrap().contains("servidor"));
}

#[test]
fn all_the_sessions_of_a_project_go_to_another_engine() {
    let (host, mut w) = board(Scenario::Board);
    w.at_row = Some(format!("project-{A}"));
    w.act("project-migrate");
    assert_eq!(w.surface, Some(Surface::Migrate));
    w.yes();
    assert!(host.wrote().is_empty(), "nobody said where to");
    w.migrates(MigrateScope::Workers, "codex", Some("codex-um"));
    w.yes();
    assert_eq!(w.surface, None);
    assert_eq!(
        host.wrote(),
        [Command::MigrateSessions {
            project: A.into(),
            scope: MigrateScope::Workers,
            agent: "codex".into(),
            model: Some("codex-um".into()),
        }]
    );
}

#[test]
fn what_failed_or_was_lost_is_read_again() {
    let (host, mut w) = board(Scenario::SheetsFail);
    w.act("board-watch");
    assert!(matches!(w.model.sheets.watchers.load, Load::Failed { .. }));
    host.set(Scenario::Board);
    w.send(Event::Again(Read::Watchers(A.into())));
    assert_eq!(w.model.sheets.watchers.shown().unwrap().len(), 2);

    let host = TestHost::new(Scenario::Board);
    let mut w = on_board(&host);
    host.link(Link::Absent);
    w.turn();
    w.act("board-queue");
    assert!(w.model.sheets.machines.load.is_offline());
    host.link(Link::Connected { head_seq: 1 });
    w.turn();
    w.wait(1.0);
    assert_eq!(w.model.machines().len(), 2);
}

#[test]
fn another_project_has_nothing_of_the_one_before() {
    let (_, mut w) = board(Scenario::Board);
    w.act("board-watch");
    w.act("board-decisions");
    w.surface = None;
    w.at_row = Some("project-/exemplo/proj-b".into());
    w.act("board-open");
    assert!(!w.sheets.decisions);
    w.act("board-rules");
    assert!(w.model.sheets.watchers.shown().is_none());
}

#[test]
fn what_is_typed_while_the_rules_are_on_their_way_is_not_taken_as_saved() {
    let (host, mut w) = board(Scenario::Board);
    w.act("board-rules");
    let was = w.sheets.rules.text.text.clone();
    let sent = format!("{was}# mais\n");
    w.sheets.rules.text = rune::TextEdit::new(&sent);
    host.set(Scenario::HoldsWrites);
    w.yes();
    let more = format!("{sent}# e outra\n");
    w.sheets.rules.text = rune::TextEdit::new(&more);
    host.set(Scenario::Board);
    host.release(false);
    w.turn();
    assert_eq!(w.surface, Some(Surface::Rules), "not all of it was saved");
    assert_eq!(w.sheets.rules.text.text, more);
    assert_eq!(w.model.sheets.rules.shown(), Some(&sent));
    w.yes();
    assert_eq!(w.surface, None);
    assert_eq!(w.model.sheets.rules.shown(), Some(&more));
}
