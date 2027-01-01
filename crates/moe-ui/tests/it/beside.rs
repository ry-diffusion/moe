//! The manager and the other panels of card MOE-1221: what each does with the Host, and that every state of it is drawn and keeps the rules of the
//! screens.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use moe_core::tiles::Pane;
use moe_kit::check::broken;
use moe_kit::{WINDOW, WINDOW_MIN};
use moe_proto::client::Link;
use moe_proto::{
    Command, Event as HostEvent, ViewAct, ViewDriver, ViewGuest, ViewInfo, ViewMode, ViewShare,
};
use moe_ui::agent_browser::{self, AgentPage, PageInput};
use moe_ui::app::{State, Surface, app};
use moe_ui::artifacts;
use moe_ui::bare::Bare;
use moe_ui::beside::Ask;
use moe_ui::browser::{self, Engine, EngineHas, Failed, Go, Opening, Opens, Page, Picked};
use moe_ui::design;
use moe_ui::fixture::{Scenario, TestHost, window};
use moe_ui::load::LoadError;
use moe_ui::model::Event;
use moe_ui::panel::{close, is_visible, show};
use moe_ui::parts::part;
use moe_ui::plugins;
use moe_ui::writes::End;
use rune::{Env, Runtime};
use serde_json::{Value, json};

fn opened(scenario: Scenario) -> (TestHost, Bare) {
    let host = TestHost::new(scenario);
    let mut w = Bare::new(window(vec![host.named("a")]));
    w.send(Event::Open("s0".into()));
    (host, w)
}

// ---- drawn ----

fn run(rt: &mut Runtime<State>, secs: f64) {
    const FRAME: f64 = 1.0 / 30.0;
    for _ in 0..(secs / FRAME) as usize {
        rt.frame(FRAME);
    }
}

const EVERY_WAY: [((f32, f32), bool); 4] = [
    (WINDOW, false),
    (WINDOW_MIN, true),
    (WINDOW, true),
    (WINDOW_MIN, false),
];

/// This panel over this Host, in both windows and both themes: after `secs` each of `parts` is there and no rule of the screens is broken.
#[track_caller]
fn drawn(pane: Pane, scenario: Scenario, secs: f64, then: fn(&mut State), parts: &[&str]) {
    looked(pane, scenario, None, secs, then, parts);
}

#[track_caller]
fn looked(
    pane: Pane,
    scenario: Scenario,
    link: Option<Link>,
    secs: f64,
    then: fn(&mut State),
    parts: &[&str],
) {
    for (size, dark) in EVERY_WAY {
        let host = TestHost::new(scenario).at_rest();
        let mut rt = app(window(vec![host.named("a")])).headless_runtime(size, Env::new(dark, 1.0));
        run(&mut rt, 0.5);
        rt.click("session-s0");
        run(&mut rt, 0.5);
        if let Some(link) = link.clone() {
            host.link(link);
        }
        rt.update(|s, _| {
            show(s, pane);
            then(s);
        });
        run(&mut rt, secs);
        let at = format!("{pane:?} in {scenario:?}, {size:?}, dark: {dark}");
        let has = |p: &str| {
            let all = rt.elements();
            all.iter().any(|e| {
                e.key.as_deref() == Some(p) || e.text.as_deref().is_some_and(|t| t.contains(p))
            })
        };
        for p in parts {
            assert!(has(p), "{at}: no {p}");
        }
        let found = broken(&rt, part);
        assert!(found.is_empty(), "{at}: {found:#?}");
        // A pane takes room from the row under the box: it stays one line, whose parts must not meet.
        let all = rt.elements();
        let row = [
            "composer-machine",
            "composer-tasks",
            "composer-model",
            "composer-mode",
        ];
        let row: Vec<_> = row
            .iter()
            .filter_map(|key| all.iter().find(|e| e.key.as_deref() == Some(*key)))
            .map(|e| e.rect)
            .collect();
        for two in row.windows(2) {
            let ([x, y, w, h], [x2, y2, _, h2]) = (two[0], two[1]);
            assert!(x + w <= x2 + 0.5, "{at}: the row under the box: {row:?}");
            let middles = (y + h / 2.0) - (y2 + h2 / 2.0);
            assert!(middles.abs() < 1.0, "{at}: a second line: {row:?}");
        }
    }
}

fn gone() -> Link {
    Link::Reconnecting {
        attempt: 1,
        reason: "gone".into(),
    }
}

// ---- the manager ----

#[test]
fn a_process_ends_only_after_a_yes_and_the_result_is_told() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-manager");
    let owners = &w.model.beside.used().expect("nothing is known").owners;
    let cargo = owners[1].processes[1].clone();
    w.end_process(&cargo, 2);
    assert_eq!(w.surface, Some(Surface::Doubt));
    assert!(host.wrote().is_empty(), "nothing before the answer");
    w.yes();
    let wrote = host.wrote();
    assert!(matches!(&wrote[..], [Command::EndProcess { pid: 201, name }] if name == "cargo"));
    assert!(matches!(w.model.notices[0].end, End::Done { .. }));
    assert_eq!(w.told("2 de 2 encerrados"), 1);
    let owners = &w.model.beside.used().unwrap().owners;
    assert_eq!(owners[1].processes.len(), 1, "it is asked for again");
}

#[test]
fn a_question_left_without_an_answer_does_nothing() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-manager");
    let tree = w.model.beside.used().unwrap().worktrees[1].clone();
    w.remove_worktree(&tree);
    w.surface = None;
    w.turn();
    assert!(host.wrote().is_empty());
}

#[test]
fn a_worktree_goes_after_a_yes_and_a_refusal_says_why() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-manager");
    let tree = w.model.beside.used().unwrap().worktrees[1].clone();
    w.remove_worktree(&tree);
    w.yes();
    assert!(matches!(
        host.wrote()[..],
        [Command::RemoveWorktree { card: 13 }]
    ));
    assert_eq!(w.model.beside.used().unwrap().worktrees.len(), 1);
    host.set(Scenario::BesideFails);
    w.remove_worktree(&tree);
    w.yes();
    assert_eq!(w.told("O worktree não foi apagado"), 1);
    assert_eq!(w.told("O worktree tem mudanças sem commit."), 1);
}

#[test]
fn the_folders_are_measured_only_when_the_person_asks() {
    let (_, mut w) = opened(Scenario::Beside);
    w.act("panel-manager");
    w.wait(10.0);
    assert!(w.model.beside.disk().is_none());
    w.measure();
    assert_eq!(w.model.beside.disk().unwrap().builds.len(), 2);
}

#[test]
fn a_session_stops_from_the_manager_after_a_yes() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-manager");
    let owner = w.model.beside.used().unwrap().owners[1].clone();
    w.stop_owner(&owner);
    assert!(host.wrote().is_empty());
    w.yes();
    assert!(matches!(&host.wrote()[..], [Command::Stop { session_id, .. }] if session_id == "s0"));
}

#[test]
fn the_manager_is_drawn_in_every_state() {
    let nothing: fn(&mut State) = |_| {};
    let all = Pane::Resources;
    let lines = ["use-total", "use-session-s0", "worktree-13", "use-measure"];
    drawn(all, Scenario::Beside, 1.0, nothing, &lines);
    let open = |s: &mut State| {
        for key in ["session-s0", "stray-400"] {
            s.inside.manager.open.insert(key.into());
        }
    };
    drawn(all, Scenario::Beside, 1.0, open, &["process-202"]);
    drawn(all, Scenario::BesideEmpty, 1.0, nothing, &["use-empty"]);
    drawn(all, Scenario::BesideNoAnswer, 12.0, nothing, &["use-slow"]);
    let failed = ["use-failed", "beside-retry"];
    drawn(all, Scenario::BesideFails, 1.0, nothing, &failed);
    looked(
        all,
        Scenario::Beside,
        Some(gone()),
        1.0,
        nothing,
        &["use-failed"],
    );
}

#[test]
fn what_was_read_stays_when_the_link_is_lost_and_comes_again_with_it() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-manager");
    host.link(gone());
    w.wait(5.0);
    assert!(w.model.beside.used().is_some());
    w.act("panel-manager");
    w.act("panel-side");
    let error = |w: &Bare| {
        let slot = w.model.beside.get(&Ask::Side("s0".into()));
        slot.unwrap().load.error().cloned()
    };
    assert_eq!(error(&w), Some(LoadError::Offline));
    host.link(Link::Connected { head_seq: 0 });
    w.wait(1.0);
    assert_eq!(error(&w), None);
}

// ---- the chat beside ----

#[test]
fn a_message_goes_beside_and_its_answer_comes_there() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-side");
    assert_eq!(w.model.beside.side("s0"), None, "nobody wrote yet");
    w.say_beside("  O que é o carrinho? ");
    let wrote = host.wrote();
    assert!(
        matches!(&wrote[..], [Command::SendSideChat { session_id, message }]
        if session_id == "s0" && message == "O que é o carrinho?")
    );
    assert_eq!(w.beside(), "", "the box is empty again");
    let side = w
        .model
        .beside
        .side("s0")
        .expect("it has no session")
        .to_string();
    assert!(w.model.conversations[&side].load.shown().is_some());
    assert_eq!(w.model.open.as_deref(), Some("s0"), "the main one stays");
}

#[test]
fn what_the_host_refuses_stays_in_the_box() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-side");
    host.set(Scenario::BesideFails);
    w.say_beside("Oi");
    assert_eq!(w.beside(), "Oi");
    assert_eq!(w.told("A conversa ao lado ainda está respondendo."), 1);
    host.link(gone());
    w.turn();
    w.say_beside("Oi de novo");
    assert_eq!(w.beside(), "Oi de novo", "nor what was not sent");
}

#[test]
fn what_is_typed_after_sending_stays_when_the_host_takes_the_message() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-side");
    host.set(Scenario::HoldsWrites);
    w.say_beside("Oi");
    assert_eq!(w.beside(), "Oi", "it stays until it is taken");
    w.write_beside("Oi, e mais isto");
    host.release(false);
    w.wait(0.5);
    assert!(w.model.pending.is_empty());
    assert_eq!(w.beside(), "Oi, e mais isto");
}

#[test]
fn the_settings_cover_the_panes_and_give_them_back() {
    let (_, mut w) = opened(Scenario::Beside);
    w.act("panel-terminal");
    assert!(is_visible(&w, Pane::Terminal));
    w.act("settings");
    assert!(w.settings.page.is_some());
    assert!(!is_visible(&w, Pane::Terminal), "the page is not over them");
    w.settings(|s, _| moe_ui::settings::form::close(s));
    assert!(is_visible(&w, Pane::Terminal));
}

#[test]
fn nothing_is_sent_beside_without_words() {
    let (host, mut w) = opened(Scenario::Beside);
    w.act("panel-side");
    w.say_beside("   ");
    assert!(host.wrote().is_empty());
}

#[test]
fn the_chat_beside_is_drawn_in_every_state() {
    let nothing: fn(&mut State) = |_| {};
    let all = Pane::Side;
    drawn(
        all,
        Scenario::Beside,
        1.0,
        nothing,
        &["Uma conversa", "side-send"],
    );
    drawn(all, Scenario::BesideNoAnswer, 12.0, nothing, &["side-slow"]);
    drawn(all, Scenario::BesideFails, 1.0, nothing, &["side-failed"]);
    looked(
        all,
        Scenario::Beside,
        Some(gone()),
        1.0,
        nothing,
        &["side-failed"],
    );
}

// ---- the design ----

/// The project's design, with the phone screen of it large and the pointer in the middle of its title.
fn large(scenario: Scenario) -> (TestHost, Bare) {
    let (host, mut w) = opened(scenario);
    w.act("panel-design");
    w.with(|s, _| design::open(s, 11));
    w.with(|s, _| design::over(s, (90.0, 24.0), (180.0, 320.0)));
    (host, w)
}

#[test]
fn a_frame_goes_to_the_message_with_its_picture_and_the_layer_that_was_picked() {
    let (_, mut w) = large(Scenario::Beside);
    w.write("Olhe isto");
    w.with(|s, _| design::press(s));
    assert_eq!(w.inside.design.large.as_ref().unwrap().picked, Some(21));
    w.wait(1.0);
    w.with(design::take);
    // Another thread reads the picture.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while w.model.draft().is_none_or(|d| d.images.is_empty()) {
        assert!(std::time::Instant::now() < end, "the picture never came");
        w.turn();
    }
    let draft = w.model.draft().expect("there is no draft");
    let words = &draft.text.text;
    assert!(
        words.starts_with("Olhe isto\n\nReferência de design: Loja, frame \"Carrinho\" (nó 11)"),
        "{words}"
    );
    assert!(words.contains("camada \"Título\" (nó 21)"), "{words}");
    assert_eq!(draft.images.len(), 1);
    assert_eq!(w.surface, None);
}

#[test]
fn a_comment_goes_where_the_pointer_was_and_a_refused_one_stays() {
    let (host, mut w) = large(Scenario::Beside);
    w.with(|s, _| design::turn_commenting(s));
    w.with(|s, _| design::press(s));
    w.with(|s, _| design::new_edit(s).replace_text("Maior aqui"));
    host.set(Scenario::BesideFails);
    w.with(|s, tx| design::comment(s, tx.clock()));
    let form = &w.inside.design;
    assert!(
        form.large.as_ref().unwrap().spot.is_some(),
        "it stays there"
    );
    host.set(Scenario::Beside);
    w.with(|s, tx| design::comment(s, tx.clock()));
    let last = host.wrote().pop();
    assert!(
        matches!(&last, Some(Command::AddDesignComment { frame: 11, page: 1, x: 180.0, y: 48.0, text, .. })
        if text == "Maior aqui"),
        "{last:?}"
    );
    assert_eq!(w.inside.design.large.as_ref().unwrap().spot, None);
    let d = design::design(&w).unwrap();
    assert_eq!(design::threads(d, 11).len(), 3, "it is there at once");
}

#[test]
fn a_comment_is_answered_and_resolved() {
    let (host, mut w) = large(Scenario::Beside);
    w.with(|s, _| design::turn_thread(s, 1));
    w.with(|s, _| design::reply_edit(s).replace_text(" Feito "));
    w.with(|s, tx| design::reply(s, tx.clock()));
    w.with(|s, tx| design::resolve(s, tx.clock(), 1, true));
    let wrote = host.wrote();
    assert!(matches!(&wrote[..], [
        Command::ReplyDesignComment { comment: 1, text, .. },
        Command::ResolveDesignComment { comment: 1, resolved: true, .. },
    ] if text == "Feito"));
    let d = design::design(&w).unwrap();
    let first = design::threads(d, 11)[0];
    assert_eq!((first.replies.len(), first.resolved), (2, true));
}

#[test]
fn what_is_known_of_a_document_goes_with_the_project() {
    let (_, mut w) = large(Scenario::Beside);
    w.surface = None;
    w.with(|s, _| design::choose_doc(s, "site".into()));
    assert_eq!(design::design(&w).unwrap().doc, "site");
    assert!(w.inside.design.large.is_none(), "closed, nothing is large");
}

#[test]
fn the_design_is_drawn_in_every_state() {
    let nothing: fn(&mut State) = |_| {};
    let all = Pane::Design;
    let has = ["design-frame-11", "comment-3", "design-preview"];
    drawn(all, Scenario::Beside, 1.0, nothing, &has);
    let empty = ["Esta página não tem camadas no topo."];
    drawn(all, Scenario::BesideEmpty, 1.0, nothing, &empty);
    drawn(
        all,
        Scenario::BesideNoAnswer,
        12.0,
        nothing,
        &["design-slow"],
    );
    drawn(all, Scenario::BesideFails, 1.0, nothing, &["design-failed"]);
    let link = Some(gone());
    looked(
        all,
        Scenario::Beside,
        link,
        1.0,
        nothing,
        &["design-failed"],
    );
}

#[test]
fn a_large_frame_is_drawn_with_what_was_said_of_it() {
    let all = Pane::Design;
    let open: fn(&mut State) = |s| design::open(s, 11);
    let has = ["frame-stage", "comment-pin-1", "frame-send"];
    drawn(all, Scenario::Beside, 1.5, open, &has);
    let said: fn(&mut State) = |s| {
        design::open(s, 12);
        design::open(s, 11);
        design::turn_thread(s, 1);
    };
    let has = ["comment-1", "comment-reply", "Vou tentar."];
    drawn(all, Scenario::Beside, 1.5, said, &has);
    drawn(all, Scenario::BesideNoAnswer, 1.0, open, &["Carregando…"]);
}

/// Down to the first part whole in sight whose key starts and ends like this, pressed with the pointer: `Runtime::click` lands every motion first,
/// and that alone takes a conversation back to its end.
#[track_caller]
fn press_down_at(rt: &mut Runtime<State>, middle: (f32, f32), start: &str, last: &str) {
    for _ in 0..60 {
        let all = rt.elements();
        let found = all.iter().find(|e| {
            let whole = e.visible[2] >= e.rect[2] - 0.5 && e.visible[3] >= e.rect[3] - 0.5;
            let key = e.key.as_deref().unwrap_or_default();
            key.starts_with(start) && key.ends_with(last) && whole
        });
        if let Some([x, y, wide, high]) = found.map(|e| e.visible) {
            let broke = broken(rt, part);
            assert!(broke.is_empty(), "{start} in sight: {broke:#?}");
            let (x, y) = (x + wide / 2.0, y + high / 2.0);
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            return run(rt, 1.0);
        }
        rt.wheel(middle.0, middle.1, -60.0);
        run(rt, 0.3);
    }
    let all = rt.elements();
    let keys = all
        .iter()
        .filter_map(|e| Some((e.key.as_deref()?, e.rect, e.visible)));
    let keys: Vec<_> = keys
        .filter(|k| k.0.starts_with(start) || k.0.starts_with("item-"))
        .collect();
    panic!("no {start}…{last} in sight from {middle:?}: {keys:?}");
}

#[test]
fn a_design_in_the_conversation_opens_its_frame_and_its_layer() {
    for (size, dark) in EVERY_WAY {
        for (last, layer) in [("-0", Some(22)), ("-1", None)] {
            let host = TestHost::new(Scenario::Artifacts).at_rest();
            let mut rt =
                app(window(vec![host.named("a")])).headless_runtime(size, Env::new(dark, 1.0));
            run(&mut rt, 0.5);
            rt.click("session-s0");
            run(&mut rt, 0.5);
            let all = rt.elements();
            let talk = all.iter().find(|e| e.key.as_deref() == Some("talk-s0"));
            let [x, y, w, h] = talk.expect("no conversation").visible;
            let middle = (x + w / 2.0, y + h / 2.0);
            // From the first message on.
            rt.wheel(middle.0, middle.1, 1_000_000.0);
            run(&mut rt, 1.5);
            press_down_at(&mut rt, middle, "design-", last);
            let s = &rt.state;
            assert!(is_visible(s, Pane::Design), "{size:?}");
            assert_eq!(s.surface, Some(Surface::Frame));
            let large = s.inside.design.large.as_ref().expect("nothing is large");
            assert_eq!((large.frame, large.picked), (11, layer), "{size:?}");
            let all = rt.elements();
            assert!(all.iter().any(|e| e.key.as_deref() == Some("frame-stage")));
            let found = broken(&rt, part);
            assert!(found.is_empty(), "{size:?}: {found:#?}");
        }
    }
}

#[test]
fn a_card_of_the_board_is_compared_with_its_frame() {
    // By the action, and by the name of the frame in the open card.
    for by_name in [false, true] {
        for (size, dark) in EVERY_WAY {
            let host = TestHost::new(Scenario::Board);
            let mut rt =
                app(window(vec![host.named("a")])).headless_runtime(size, Env::new(dark, 1.0));
            run(&mut rt, 1.0);
            rt.click("board-in-/exemplo/proj-a");
            run(&mut rt, 1.0);
            rt.update(|s, tx| {
                s.board.at = Some(12);
                let id = if by_name { "card-open" } else { "card-compare" };
                moe_ui::actions::find(id).unwrap().press(s, tx);
            });
            run(&mut rt, 1.0);
            if by_name {
                let middle = (size.0 / 2.0, size.1 / 2.0);
                press_down_at(&mut rt, middle, "design-of-", "0");
            }
            let s = &rt.state;
            assert_eq!(s.surface, Some(Surface::Frame));
            let large = s.inside.design.large.as_ref().expect("nothing is large");
            assert_eq!((large.frame, large.picked), (11, None));
            let all = rt.elements();
            assert!(all.iter().any(|e| e.key.as_deref() == Some("frame-stage")));
            let found = broken(&rt, part);
            assert!(found.is_empty(), "{size:?}: {found:#?}");
        }
    }
}

// ---- the plugins ----

#[test]
fn a_press_on_a_plugin_goes_to_it_and_what_it_asks_for_is_done() {
    let (host, mut w) = opened(Scenario::Beside);
    let bands = |w: &Bare| plugins::ui(w).expect("no plugin").bands.clone();
    assert_eq!(plugins::facts(&bands(&w)), ["Resumo", "Vendas 128"]);
    w.with(|s, tx| plugins::act(s, tx.clock(), "exemplo", "resumo"));
    w.wait(0.5);
    assert_eq!(plugins::facts(&bands(&w)), ["Vendas 128"]);
    w.with(|s, tx| plugins::act(s, tx.clock(), "exemplo", "conferir"));
    assert!(is_visible(&w, Pane::Plugin), "it asked for its screen");
    w.wait(0.5);
    assert!(w.model.beside.screen("exemplo", "painel").is_some());
    w.with(|s, tx| plugins::press(s, tx.clock(), "exemplo", 5));
    let wrote = host.wrote();
    assert!(
        matches!(&wrote[..], [
        Command::RunPluginAction { action: a, .. },
        Command::RunPluginAction { action: b, .. },
        Command::PressAgentBand { session_id, plugin, handle: 5 },
    ] if a == "resumo" && b == "conferir" && session_id == "s0" && plugin == "exemplo"),
        "{wrote:?}"
    );
}

#[test]
fn a_plugin_that_stopped_says_so() {
    let (host, mut w) = opened(Scenario::Beside);
    host.set(Scenario::BesideFails);
    w.with(|s, tx| plugins::act(s, tx.clock(), "exemplo", "resumo"));
    assert_eq!(
        w.told("O plugin está desligado ou parou depois de um erro."),
        1
    );
}

#[test]
fn the_plugins_are_drawn_in_every_state() {
    let nothing: fn(&mut State) = |_| {};
    let all = Pane::Plugin;
    let has = ["Uma venda falhou", "plugin-code-2-1"];
    drawn(all, Scenario::Beside, 1.5, nothing, &has);
    // In the small window the pane covers the conversation.
    let shut: fn(&mut State) = |s| close(s, Pane::Plugin);
    let has = ["plugin-notice-0", "agent-band-line", "plugin-tool-exemplo"];
    drawn(all, Scenario::Beside, 1.5, shut, &has);
    let band: fn(&mut State) = |s| {
        close(s, Pane::Plugin);
        s.inside.plugins.open = true;
        s.inside.plugins.which = "exemplo".into();
        s.surface = Some(Surface::Plugins);
    };
    let has = ["agent-band-0", "plugin-does-0"];
    drawn(all, Scenario::Beside, 1.5, band, &has);
    let empty = ["Nenhuma visualização de plugin disponível."];
    drawn(all, Scenario::BesideEmpty, 1.5, nothing, &empty);
    drawn(
        all,
        Scenario::BesideNoAnswer,
        12.0,
        nothing,
        &["plugin-slow"],
    );
    drawn(all, Scenario::BesideFails, 1.5, nothing, &["plugin-failed"]);
    let lost = ["plugin-failed", "beside-retry"];
    looked(all, Scenario::Beside, Some(gone()), 1.5, nothing, &lost);
}

// ---- the browser ----

/// A page that only writes down what it is told.
#[derive(Default)]
struct Made {
    went: RefCell<Vec<Go>>,
    address: RefCell<Option<String>>,
    picking: Cell<bool>,
    picked: RefCell<Option<Picked>>,
    opening: Cell<Option<Opening>>,
    refuses: Cell<bool>,
    hidden: Cell<bool>,
}

struct OnScreen(Rc<Made>);

impl Page for OnScreen {
    fn go(&self, to: Go) -> Result<(), String> {
        if self.0.refuses.get() {
            return Err("not an address".into());
        }
        if let Go::To(url) = &to {
            *self.0.address.borrow_mut() = Some(url.clone());
        }
        self.0.went.borrow_mut().push(to);
        Ok(())
    }
    fn opening(&self) -> Opening {
        self.0.opening.get().unwrap_or(Opening::There)
    }
    fn address(&self) -> Option<String> {
        self.0.address.borrow().clone()
    }
    fn pick(&self, on: bool) {
        self.0.picking.set(on);
    }
    fn picked(&self) -> Option<Picked> {
        self.0.picked.borrow_mut().take()
    }
    fn hidden(&self, hidden: bool) {
        self.0.hidden.set(hidden);
    }
}

fn pages(made: &Rc<Made>) -> Opens {
    let made = made.clone();
    Rc::new(move |_, url, _| {
        let page = OnScreen(made.clone());
        page.go(Go::To(url.into()))?;
        Ok(Some(Box::new(page) as Box<dyn Page>))
    })
}

/// A window whose person has one tab, at this address.
fn tabbed(made: &Rc<Made>, words: &str) -> Bare {
    let (_, mut w) = opened(Scenario::Beside);
    w.browser.opens = Some(pages(made));
    w.with(|s, tx| browser::open(s, tx.clock(), words));
    w.turn();
    w
}

#[test]
fn a_page_opens_where_it_is_typed_and_moves() {
    let made = Rc::new(Made::default());
    let mut w = tabbed(&made, "example.com");
    w.with(|s, _| browser::turn(s, Go::Back));
    let to = Go::To("https://example.com".into());
    assert_eq!(*made.went.borrow(), [to, Go::Back]);
    *made.address.borrow_mut() = Some("https://example.com/a".into());
    w.turn();
    assert_eq!(
        browser::tab(&w).unwrap().address.text,
        "https://example.com/a"
    );
}

/// Card MOE-1300: a bad address took the whole app down.
#[test]
fn an_address_that_does_not_open_says_so_and_can_be_tried_again() {
    let made = Rc::new(Made::default());
    made.refuses.set(true);
    let mut w = tabbed(&made, "http://[");
    let failed = |w: &Bare| browser::tab(w).unwrap().failed.clone();
    // The first page and the next ones go different ways.
    for _ in 0..2 {
        assert_eq!(failed(&w), Some(Failed::Other("not an address".into())));
        made.refuses.set(false);
        w.with(|s, _| browser::go_to(s, "example.com"));
        w.turn();
        assert_eq!(failed(&w), None);
        made.refuses.set(true);
        w.with(|s, _| browser::go_to(s, "http://["));
        w.turn();
    }
    made.refuses.set(false);
    made.opening.set(Some(Opening::Failed));
    w.with(|s, _| browser::go_to(s, "example.com"));
    w.turn();
    let silent = Failed::Silent("https://example.com".into());
    assert_eq!(failed(&w), Some(silent));
    made.opening.set(None);
    w.with(|s, _| browser::go(s));
    w.turn();
    assert_eq!(failed(&w), None);
}

#[test]
fn a_picked_element_goes_to_the_message_and_giving_up_does_not() {
    let made = Rc::new(Made::default());
    let mut w = tabbed(&made, "example.com");
    let no = w.views.open;
    let picking = |w: &Bare| w.browser.tabs[0].picking;
    w.write("Mude isto");
    w.with(|s, _| browser::pick(s));
    assert!(made.picking.get());
    *made.picked.borrow_mut() = Some(Picked::Nothing);
    w.turn();
    assert!(!picking(&w) && !made.picking.get() && w.views.page);
    w.with(|s, _| browser::pick(s));
    *made.picked.borrow_mut() = Some(Picked::Element("[o botão]".into()));
    w.turn();
    let draft = w.model.draft().unwrap();
    assert_eq!(draft.text.text, "Mude isto\n\n[o botão]");
    assert!(
        !picking(&w) && !w.views.page,
        "the message is on the screen"
    );
    w.turn();
    assert!(made.hidden.get(), "out of sight nothing is drawn");
    w.with(|s, _| (s.views.page, s.views.open) = (true, no));
    w.turn();
    assert!(!made.hidden.get());
    w.with(|s, _| browser::pick(s));
    w.act("settings");
    w.turn();
    assert!(!made.picking.get() && made.hidden.get(), "nor picked");
}

/// Card MOE-1357: a site of the internet is a view of this window. No Host hears of it, and it is in the list of the project it was opened in.
#[test]
fn a_site_is_a_view_of_this_window_alone() {
    let host = TestHost::new(Scenario::Beside).at_rest();
    let mut state = window(vec![host.named("a")]);
    let made = Rc::new(Made::default());
    state.browser.opens = Some(pages(&made));
    // Tall enough for the tabs under every page of the project.
    let tall = (WINDOW.0, WINDOW.1 + 200.0);
    let mut rt = app(state).headless_runtime(tall, Env::new(false, 1.0));
    run(&mut rt, 0.5);
    let has = |rt: &Runtime<State>, key: &str| {
        let all = rt.elements();
        all.iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(key))
    };
    let opens = |rt: &mut Runtime<State>, words: &str| {
        rt.click("view-new-in");
        run(rt, 0.5);
        rt.update(|s, tx| {
            s.views.address.replace_text(words);
            moe_ui::views::go_new(s, tx.clock());
        });
        run(rt, 0.5);
        rt.state.views.open.expect("it is on the screen")
    };
    rt.click("rail-/exemplo/proj-a");
    run(&mut rt, 0.5);
    let one = opens(&mut rt, "exemplo.com/pedidos");
    let two = opens(&mut rt, "como centralizar uma div");
    assert!(one >= browser::OWN && two > one);
    let went: Vec<_> = made.went.borrow().clone();
    assert!(
        matches!(&went[..], [Go::To(a), Go::To(b)] if a == "https://exemplo.com/pedidos" && b.contains("centralizar")),
        "{went:?}"
    );
    let found = broken(&rt, part);
    assert!(found.is_empty(), "{found:#?}");
    assert!(has(&rt, &format!("view-live-{one}")) && has(&rt, "web-back"));
    rt.click(&format!("view-live-{one}"));
    run(&mut rt, 0.5);
    assert_eq!(browser::tab(&rt.state).map(|t| t.no), Some(one));
    // What the Host says of its own views takes nothing away from these.
    host.emit(HostEvent::ViewsChanged { views: Vec::new() });
    run(&mut rt, 0.5);
    assert_eq!(rt.state.views.open, Some(one));
    rt.click("rail-/exemplo/proj-b");
    run(&mut rt, 0.5);
    assert!(
        !has(&rt, &format!("view-live-{one}")),
        "it is of its project"
    );
    rt.click("rail-/exemplo/proj-a");
    run(&mut rt, 0.5);
    rt.click(&format!("view-live-{two}"));
    run(&mut rt, 0.5);
    rt.click("view-close");
    run(&mut rt, 0.5);
    assert_eq!(rt.state.browser.tabs.len(), 1);
    assert!(!has(&rt, &format!("view-live-{two}")) && !rt.state.views.page);

    // From another device there is none: a site is refused, as it was.
    rt.update(|s, _| s.model.local = false);
    rt.click("view-new-in");
    run(&mut rt, 0.5);
    rt.update(|s, tx| {
        s.views.address.replace_text("exemplo.com");
        moe_ui::views::go_new(s, tx.clock());
    });
    run(&mut rt, 0.5);
    assert!(rt.state.views.refused && rt.state.browser.tabs.len() == 1);
}

/// The engine of the browser, as a test says it is.
#[derive(Default)]
struct Files {
    there: Cell<bool>,
    installs: Cell<u32>,
}

impl Engine for Files {
    fn has(&self) -> EngineHas {
        if self.there.get() {
            return EngineHas::Installed {
                version: "1".into(),
            };
        }
        EngineHas::Absent {
            download: 141_000_000,
            disk: 359_000_000,
        }
    }
    fn on(&self) -> bool {
        true
    }
    fn set_on(&self, _: bool) {}
    fn install(&self, _: rune::Waker) {
        self.installs.set(self.installs.get() + 1);
    }
    fn cancel(&self) {}
    fn remove(&self) {}
}

fn page_of(view: u16, title: &str, blocked: bool) -> ViewInfo {
    ViewInfo {
        view,
        url: format!("http://localhost:{}/", 5000 + view),
        title: title.into(),
        served: true,
        blocked,
        ..ViewInfo::default()
    }
}

/// Card MOE-1353: what is missing is asked for where and when a program makes a page, and nothing is downloaded before the press.
#[test]
fn a_page_a_program_makes_is_said_once_and_asks_for_the_browser_there() {
    for (size, dark) in EVERY_WAY {
        let host = TestHost::new(Scenario::Beside).at_rest();
        let mut state = window(vec![host.named("a")]);
        let files = Rc::new(Files::default());
        state.browser.engine = Some(files.clone());
        let mut rt = app(state).headless_runtime(size, Env::new(dark, 1.0));
        run(&mut rt, 0.5);
        let served = |rt: &Runtime<State>| {
            let all = rt.state.model.notices.iter();
            let made = |n: &&moe_ui::writes::Notice| matches!(n.end, End::Served { .. });
            all.filter(made).count()
        };
        let tells = |rt: &mut Runtime<State>, views: &[ViewInfo]| {
            host.emit(HostEvent::ViewsChanged {
                views: views.to_vec(),
            });
            run(rt, 0.5);
        };
        tells(&mut rt, &[page_of(6, "vitest", true)]);
        assert_eq!(served(&rt), 1);
        // The list comes again for anything that changes in it.
        tells(&mut rt, &[page_of(6, "vitest 2", true)]);
        assert_eq!(served(&rt), 1);
        let found = broken(&rt, part);
        assert!(found.is_empty(), "{size:?}: {found:#?}");
        assert_eq!(files.installs.get(), 0, "nobody pressed");
        let key = |rt: &Runtime<State>, starts: &str| {
            let all = rt.elements();
            let mut keys = all.iter().filter_map(|e| e.key.clone());
            keys.find(|k| k.starts_with(starts))
        };
        let press = key(&rt, "open-view-").expect("nothing to press");
        rt.click(&press);
        run(&mut rt, 0.5);
        assert_eq!((files.installs.get(), served(&rt)), (1, 0));
        assert_eq!(rt.state.views.open, Some(6));
        assert!(key(&rt, "view-needs").is_some() && key(&rt, "view-screen").is_none());
        let found = broken(&rt, part);
        assert!(found.is_empty(), "{size:?}: {found:#?}");
        // It is there: the page takes the place of the request by itself.
        files.there.set(true);
        tells(&mut rt, &[page_of(6, "vitest", false)]);
        assert!(key(&rt, "view-needs").is_none() && key(&rt, "view-screen").is_some());
        // With the engine a press only opens.
        tells(
            &mut rt,
            &[page_of(6, "vitest", false), page_of(7, "loja", false)],
        );
        let press = key(&rt, "open-view-").expect("nothing to press");
        rt.click(&press);
        run(&mut rt, 0.5);
        assert_eq!((files.installs.get(), rt.state.views.open), (1, Some(7)));
    }
}

/// The person opens nothing to see a helper draw: the design comes beside the conversation it works for, and stays closed once it was closed.
#[test]
fn a_design_a_helper_draws_in_comes_beside_the_conversation_once() {
    let host = TestHost::new(Scenario::Helpers).at_rest();
    let state = window(vec![host.named("a")]);
    let mut rt = app(state).headless_runtime((1440.0, 860.0), Env::new(true, 1.0));
    run(&mut rt, 0.5);
    rt.click("session-s0");
    run(&mut rt, 0.5);
    let tells = |rt: &mut Runtime<State>, all: &[(u16, &str)]| {
        let of = |(view, by): &(u16, &str)| ViewInfo {
            view: *view,
            project: Some("/exemplo/proj-a".into()),
            design: Some(format!("design/{view}.figcraft")),
            drawn: (!by.is_empty()).then(|| by.to_string()),
            ..ViewInfo::default()
        };
        let views = all.iter().map(of).collect();
        host.emit(HostEvent::ViewsChanged { views });
        run(rt, 0.5);
    };
    let live = |rt: &Runtime<State>, file: &str| {
        let all = rt.elements();
        let bar = all.iter().any(|e| e.key.as_deref() == Some("design-live"));
        let said = |t: &Option<String>| t.as_deref().is_some_and(|t| t.contains(file));
        bar && all.iter().any(|e| said(&e.text))
    };
    // One the person opened, or that somebody else's agent draws in, is in the list and no more.
    tells(&mut rt, &[(7, ""), (8, "s5")]);
    assert!(!is_visible(&rt.state, Pane::Design));
    tells(&mut rt, &[(7, "h1"), (8, "s5")]);
    assert!(is_visible(&rt.state, Pane::Design));
    assert!(live(&rt, "design/7.figcraft · desenho de Yara"));
    rt.update(|s, _| close(s, Pane::Design));
    run(&mut rt, 0.5);
    tells(&mut rt, &[(7, "h1"), (8, "s5")]);
    assert!(!is_visible(&rt.state, Pane::Design), "closed, it stays so");
    // Another design is other news, and its own agent is a helper of nobody.
    tells(&mut rt, &[(7, "h1"), (9, "s0")]);
    assert!(is_visible(&rt.state, Pane::Design));
    assert!(live(&rt, "design/9.figcraft"));
}

/// Card MOE-1413: the ratio and the resolution of a page, which the next ones are given too, and that stay.
#[test]
fn a_view_is_given_a_size_and_the_next_ones_are_too() {
    let host = TestHost::new(Scenario::Beside).at_rest();
    let mut rt =
        app(window(vec![host.named("a")])).headless_runtime((1280.0, 860.0), Env::new(true, 1.0));
    run(&mut rt, 0.5);
    let views = |rt: &mut Runtime<State>, sizes: [Option<(u16, u16)>; 2]| {
        let of = |view, size| ViewInfo {
            size,
            driver: ViewDriver::Nobody,
            served: false,
            ..page_of(view, "Loja", false)
        };
        let views = vec![of(6, sizes[0]), of(7, sizes[1])];
        host.emit(HostEvent::ViewsChanged { views });
        run(rt, 0.5);
    };
    let sent = || {
        let all = host.wrote().into_iter();
        let all = all.filter_map(|c| match c {
            Command::ActOnView {
                view,
                act: ViewAct::Size(size),
            } => Some((view, size)),
            _ => None,
        });
        all.collect::<Vec<_>>()
    };
    let show = |rt: &mut Runtime<State>, view| {
        rt.update(|s, tx| {
            moe_ui::views::show(s, tx.clock(), moe_ui::tree::ViewId::Live(view));
        });
        run(rt, 0.5);
    };
    let pick = |rt: &mut Runtime<State>, key: &str| {
        rt.click("view-size");
        run(rt, 0.5);
        rt.click(key);
        run(rt, 0.5);
    };
    views(&mut rt, [None, None]);
    show(&mut rt, 6);
    assert_eq!(sent(), [], "nobody chose anything");
    pick(&mut rt, "view-ratio-16-9");
    assert_eq!(sent(), [(6, Some((1920, 1080)))]);
    views(&mut rt, [Some((1920, 1080)), None]);
    pick(&mut rt, "view-high-720");
    assert_eq!(sent()[1..], [(6, Some((1280, 720)))]);
    views(&mut rt, [Some((1280, 720)), None]);
    show(&mut rt, 7);
    assert_eq!(
        sent()[2..],
        [(7, Some((1280, 720)))],
        "the next one is like it"
    );
    let kept = rt.state.seen().pages.expect("the list came");
    let mut again = window(vec![TestHost::new(Scenario::Beside).named("a")]);
    moe_ui::kept::read(&mut again, &kept);
    assert_eq!(again.views.size, Some((1280, 720)));
    views(&mut rt, [Some((1280, 720)); 2]);
    pick(&mut rt, "view-size-free");
    assert_eq!(sent()[3..], [(7, None)]);
}

fn shares(on: bool, mode: ViewMode) -> Command {
    let direct = None;
    Command::ShareView {
        view: 6,
        on,
        mode,
        direct,
    }
}

/// Card MOE-1379: nothing is shared before the person said yes to what it means, and it is always on screen that it is.
#[test]
fn a_view_is_shared_by_a_link_and_says_who_is_in() {
    for (size, dark) in EVERY_WAY {
        let host = TestHost::new(Scenario::Beside).at_rest();
        let mut rt = app(window(vec![host.named("a")])).headless_runtime(size, Env::new(dark, 1.0));
        run(&mut rt, 0.5);
        let clipboard = rune::clipboard::memory();
        rt.use_clipboard(&clipboard);
        let mut page = page_of(6, "Loja", false);
        page.served = false;
        let tells = |rt: &mut Runtime<State>, shared: Option<ViewShare>| {
            let views = vec![ViewInfo {
                shared,
                ..page.clone()
            }];
            host.emit(HostEvent::ViewsChanged { views });
            run(rt, 0.5);
            let found = broken(rt, part);
            assert!(found.is_empty(), "{size:?}: {found:#?}");
        };
        let press = |rt: &mut Runtime<State>, key: &str| {
            rt.click(key);
            run(rt, 0.5);
        };
        let scrolls = |rt: &mut Runtime<State>, by: f32| {
            rt.wheel(size.0 / 2.0, size.1 / 2.0, by);
            run(rt, 1.0);
        };
        tells(&mut rt, None);
        rt.update(|s, tx| moe_ui::views::show(s, tx.clock(), moe_ui::tree::ViewId::Live(6)));
        run(&mut rt, 0.5);
        press(&mut rt, "view-share");
        assert!(host.wrote().is_empty(), "it only says what it is");
        let says_ip = |rt: &Runtime<State>| {
            let has = |t: &Option<String>| t.as_deref().is_some_and(|t| t.contains("IP"));
            rt.elements().iter().any(|e| has(&e.text))
        };
        let direct = |on| Command::ShareView {
            view: 6,
            on: true,
            mode: ViewMode::Together,
            direct: Some(on),
        };
        // Cards MOE-1406 and MOE-1414: they reach this computer with nothing between, and who does not want it finds where, folded.
        assert!(
            !rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("share-direct"))
        );
        press(&mut rt, "share-yes");
        assert_eq!(host.wrote(), [direct(true)]);
        let guest = |n, name: &str| ViewGuest {
            n,
            name: name.into(),
        };
        let link = "https://moe.example.com/v/#m.chave";
        let mut share = ViewShare {
            link: link.into(),
            until: 1_800_000_000,
            guests: vec![],
            ..ViewShare::default()
        };
        // A Host that does not know the way has nothing to turn on.
        tells(&mut rt, Some(share.clone()));
        assert!(
            !rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("share-direct"))
        );
        share.direct = Some(true);
        tells(&mut rt, Some(share.clone()));
        assert!(!says_ip(&rt), "it is folded");
        press(&mut rt, "share-more");
        assert!(says_ip(&rt), "and says what it shows");
        scrolls(&mut rt, -900.0);
        press(&mut rt, "share-direct");
        assert_eq!(host.wrote()[1..], [direct(false)]);
        // The next link is like it, also in another day.
        let kept = rt.state.seen().pages.expect("the list came");
        let mut again = window(vec![TestHost::new(Scenario::Beside).named("a")]);
        moe_ui::kept::read(&mut again, &kept);
        assert!(again.views.relayed);
        press(&mut rt, "share-more");
        scrolls(&mut rt, 900.0);
        share.direct = Some(false);
        tells(&mut rt, Some(share.clone()));
        press(&mut rt, "share-copy");
        assert_eq!(
            clipboard.text().map(|t| t.to_string()).as_deref(),
            Some(link)
        );
        share.guests = vec![guest(1, "Bia"), guest(2, "Caio")];
        tells(&mut rt, Some(share.clone()));
        let says = |rt: &Runtime<State>, words: &str| {
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
        };
        assert!(says(&rt, "Bia") && (says(&rt, "2 pessoas") || says(&rt, "2 vendo")));
        // Card MOE-1390: how they are in it changes with them there, and while it is presented the turn goes from one to the next.
        let view = |to| Command::PassTurn { view: 6, to };
        press(&mut rt, "share-mode-turns");
        (share.mode, share.turn, share.line) = (ViewMode::Turns, 1, vec![2]);
        tells(&mut rt, Some(share.clone()));
        assert!(says(&rt, "Com a vez: Bia. Na fila: Caio."));
        // In the smallest window what is in it scrolls.
        scrolls(&mut rt, -900.0);
        press(&mut rt, "share-next");
        press(&mut rt, "share-back");
        scrolls(&mut rt, 900.0);
        press(&mut rt, "share-mode-each");
        (share.mode, share.turn, share.line) = (ViewMode::Each, 0, vec![]);
        tells(&mut rt, Some(share.clone()));
        assert!(says(&rt, "servidor de desenvolvimento"));
        let wrote = host.wrote();
        assert_eq!(
            wrote[2..],
            [
                shares(true, ViewMode::Turns),
                view(None),
                view(Some(0)),
                shares(true, ViewMode::Each)
            ]
        );
        // A device that may only look is not told the link.
        share.link.clear();
        tells(&mut rt, Some(share));
        let copies = |e: &rune::ElementInfo| e.key.as_deref() == Some("share-copy");
        assert!(!rt.elements().iter().any(copies));
        press(&mut rt, "share-end");
        assert_eq!(host.wrote()[6..], [shares(false, ViewMode::Together)]);
        tells(&mut rt, None);
        assert!(!says(&rt, "2 pessoas") && !says(&rt, "2 vendo"));
    }
}

#[test]
fn what_already_ran_when_the_window_opened_is_no_news() {
    let mut views = moe_ui::views::Views::default();
    let tells = |views: &mut moe_ui::views::Views, list: Vec<ViewInfo>| {
        let event = HostEvent::ViewsChanged { views: list };
        views.heard(&moe_proto::Envelope {
            v: moe_proto::PROTOCOL,
            seq: 1,
            ts: 0,
            event,
        });
        views.made.take()
    };
    let first = vec![page_of(1, "vitest", false)];
    assert_eq!(tells(&mut views, first.clone()), None);
    let mut more = first;
    more.push(page_of(2, "loja", false));
    assert_eq!(tells(&mut views, more), Some((2, "loja".into())));
}

/// An agent's page with nothing behind it: it says what a test puts in it.
#[derive(Default)]
struct Driven {
    went: RefCell<Vec<String>>,
    loaded: Cell<bool>,
    /// What the scripts of the actions and waits answer, and what they were asked.
    says: RefCell<String>,
    ran: RefCell<Vec<String>>,
    taken: Cell<bool>,
    /// A page that is drawn in the window, and whether what draws it ended.
    surface: Option<rune::NativeSurface>,
    gone: Cell<bool>,
    /// What the person did in it, and how often it was told its size.
    inputs: RefCell<Vec<PageInput>>,
    sized: Cell<usize>,
}

struct Agents(Rc<Driven>);

impl AgentPage for Agents {
    fn go(&self, url: &str) {
        self.0.went.borrow_mut().push(url.into());
    }
    fn loaded(&self) -> bool {
        self.0.loaded.get()
    }
    fn refused(&self) -> Option<String> {
        None
    }
    fn run(&self, body: &str, done: Box<dyn FnOnce(String)>) {
        self.0
            .ran
            .borrow_mut()
            .push(body.lines().next().unwrap_or_default().into());
        done(
            if body.starts_with("const arg") && !body.contains(r#""op":"snapshot""#) {
                self.0.says.borrow().clone()
            } else if body.contains("innerWidth") && !body.starts_with("const arg") {
                r#"{"url":"http://localhost:3000/","title":"T","width":800,"height":600}"#.into()
            } else {
                r#"{"url":"http://localhost:3000/","title":"T","lines":["button \"Save\" [ref=e1]"],"truncated":false}"#.into()
            },
        );
    }
    fn console(&self) -> Vec<(String, String)> {
        vec![("log".into(), "hi".into()), ("error".into(), "a\nb".into())]
    }
    fn taken(&self) -> bool {
        self.0.taken.get()
    }
    fn give_back(&self) {
        self.0.taken.set(false);
    }
    fn surface(&self) -> Option<rune::NativeSurface> {
        self.0.surface.clone()
    }
    fn gone(&self) -> bool {
        self.0.gone.get()
    }
    fn resize(&self, _width: f32, _height: f32, _scale: f32) {
        self.0.sized.set(self.0.sized.get() + 1);
    }
    fn input(&self, input: PageInput) {
        self.0.inputs.borrow_mut().push(input);
    }
}

/// Puts the page of this session's agent on the screen.
fn looks(s: &mut State, session: &str) {
    let mut all = s.browser.agent.listed();
    let one = all.find(|v| v.session_id.as_deref() == Some(session));
    let no = one.map(|v| v.view);
    drop(all);
    (s.views.page, s.views.open) = (true, no);
}

/// A conversation whose agent has a page open and loaded.
fn driving() -> (Bare, Rc<Driven>) {
    let (_, mut w) = opened(Scenario::Beside);
    let driven = Rc::new(Driven::default());
    driven.loaded.set(true);
    let made = driven.clone();
    w.browser.agent.opens = Some(Rc::new(move |_, _, _| {
        Ok(Some(Box::new(Agents(made.clone())) as Box<dyn AgentPage>))
    }));
    let open = asked(&mut w, "browser_open", json!({"url": "localhost:3000"}));
    w.turn();
    heard(&open).unwrap();
    (w, driven)
}

#[test]
fn an_action_says_what_it_did_or_why_not() {
    let (mut w, driven) = driving();
    let save = json!({"target": {"role": "button", "name": "Save"}});
    *driven.says.borrow_mut() =
        r#"{"used":{"role":"button","name":"Save","nth":0},"url":"u"}"#.into();
    let click = asked(&mut w, "browser_click", save.clone());
    let click = heard(&click).unwrap();
    assert!(
        click.starts_with("[untrusted") && click.contains(r#""name":"Save""#),
        "{click}"
    );
    let ran = driven.ran.borrow().last().cloned().unwrap();
    assert!(ran.contains(r#""op":"click""#), "{ran}");

    *driven.says.borrow_mut() = r#"{"error":"the element is disabled"}"#.into();
    let no = asked(&mut w, "browser_click", save.clone());
    assert!(heard(&no).unwrap_err().contains("disabled"));
    *driven.says.borrow_mut() = String::new();
    let lost = asked(&mut w, "browser_click", save);
    assert!(heard(&lost).unwrap_err().contains("may have happened"));

    let ran = driven.ran.borrow().len();
    for (tool, args) in [
        ("browser_click", json!({"target": {"role": "button"}})),
        ("browser_type", json!({"target": {"ref": "e1"}})),
        ("browser_press", json!({"key": "F5"})),
        (
            "browser_select",
            json!({"target": {"ref": "e1"}, "values": [1]}),
        ),
        ("browser_wait", json!({"text": "a", "url": "b"})),
        ("browser_wait", json!({})),
    ] {
        let bad = asked(&mut w, tool, args);
        assert!(heard(&bad).is_err(), "{tool}");
    }
    assert_eq!(driven.ran.borrow().len(), ran, "a bad call reaches no page");
}

#[test]
fn a_wait_ends_when_it_is_met_or_late() {
    let (mut w, driven) = driving();
    *driven.says.borrow_mut() = r#"{"met":false,"url":"u"}"#.into();
    let wait = asked(&mut w, "browser_wait", json!({"text": "Saved"}));
    w.turn();
    assert!(wait.lock().unwrap().is_none());
    *driven.says.borrow_mut() = r#"{"met":true,"url":"u"}"#.into();
    w.wait(1.0);
    assert!(heard(&wait).unwrap().contains("met: true"));

    *driven.says.borrow_mut() = r#"{"met":false,"url":"u"}"#.into();
    let late = asked(
        &mut w,
        "browser_wait",
        json!({"text": "Never", "timeout_ms": 2000}),
    );
    w.wait(40.0);
    assert!(heard(&late).unwrap().contains("met: false"));
}

#[test]
fn a_page_the_person_took_over_is_only_read() {
    let (mut w, driven) = driving();
    *driven.says.borrow_mut() = r#"{"did":"moved the focus","url":"u"}"#.into();
    driven.taken.set(true);
    let tab = json!({"key": "Tab"});
    let held = asked(&mut w, "browser_press", tab.clone());
    assert!(heard(&held).unwrap_err().contains("took over"));
    let open = asked(&mut w, "browser_open", json!({"url": "localhost:1"}));
    assert!(heard(&open).unwrap_err().contains("took over"));
    let tree = asked(&mut w, "browser_snapshot", json!({}));
    assert!(heard(&tree).is_ok());

    driven.taken.set(false);
    let free = asked(&mut w, "browser_press", tab);
    assert!(heard(&free).unwrap().contains("moved the focus"));
}

type Said = Arc<Mutex<Option<Result<String, String>>>>;

fn asked(w: &mut Bare, tool: &'static str, args: Value) -> Said {
    let said = Said::default();
    let put = said.clone();
    let answer: agent_browser::Answer = Box::new(move |r| *put.lock().unwrap() = Some(r));
    w.with(|s, tx| agent_browser::call(s, tx, "s0", tool, &args, answer));
    said
}

fn heard(said: &Said) -> Result<String, String> {
    said.lock().unwrap().take().expect("no answer")
}

#[test]
fn an_agent_drives_a_page_of_its_own() {
    let (_, mut w) = opened(Scenario::Beside);
    let driven = Rc::new(Driven::default());
    let made = driven.clone();
    w.browser.agent.opens = Some(Rc::new(move |_, url, _| {
        let page = Agents(made.clone());
        page.go(url);
        Ok(Some(Box::new(page) as Box<dyn AgentPage>))
    }));
    let early = asked(&mut w, "browser_snapshot", json!({}));
    assert!(heard(&early).unwrap_err().contains("browser_open"));
    let far = asked(
        &mut w,
        "browser_open",
        json!({"url": "https://example.com"}),
    );
    assert!(heard(&far).unwrap_err().contains("refused"));
    assert!(driven.went.borrow().is_empty());

    let open = asked(&mut w, "browser_open", json!({"url": "localhost:3000"}));
    w.turn();
    assert!(open.lock().unwrap().is_none(), "it waits for the load");
    driven.loaded.set(true);
    w.turn();
    let open = heard(&open).unwrap();
    assert!(
        open.starts_with("[untrusted") && open.contains("viewport: 800x600"),
        "{open}"
    );
    assert_eq!(*driven.went.borrow(), ["http://localhost:3000"]);

    let tree = asked(&mut w, "browser_snapshot", json!({}));
    let tree = heard(&tree).unwrap();
    assert!(
        tree.starts_with("[untrusted") && tree.contains("button \"Save\""),
        "{tree}"
    );
    let errors = asked(&mut w, "browser_console", json!({"level": "error"}));
    let errors = heard(&errors).unwrap();
    assert!(errors.starts_with("[untrusted"), "{errors}");
    assert!(
        errors.ends_with(r#"error: "a\nb""#) && !errors.contains("hi"),
        "{errors}"
    );

    // A load that never ends is answered all the same.
    driven.loaded.set(false);
    let slow = asked(&mut w, "browser_open", json!({"url": "localhost:1"}));
    w.wait(16.0);
    assert!(heard(&slow).unwrap().contains("loaded: false"));
}

#[test]
fn the_view_of_the_agent_gives_back_and_closes() {
    let host = TestHost::new(Scenario::Beside).at_rest();
    let driven = Rc::new(Driven::default());
    let made = driven.clone();
    let mut state = window(vec![host.named("a")]);
    state.browser.agent.opens = Some(Rc::new(move |_, _, _| {
        Ok(Some(Box::new(Agents(made.clone())) as Box<dyn AgentPage>))
    }));
    let mut rt = app(state).headless_runtime(WINDOW, Env::new(false, 1.0));
    run(&mut rt, 0.5);
    rt.click("session-s0");
    run(&mut rt, 0.5);
    rt.update(|s, tx| {
        let open = json!({"url": "localhost:3000"});
        agent_browser::call(s, tx, "s0", "browser_open", &open, Box::new(|_| {}));
        looks(s, "s0");
    });
    driven.taken.set(true);
    run(&mut rt, 0.5);
    let found = broken(&rt, part);
    assert!(found.is_empty(), "{found:#?}");
    rt.click("web-give");
    run(&mut rt, 0.5);
    assert!(!driven.taken.get());
    rt.click("view-close");
    run(&mut rt, 0.5);
    assert!(rt.state.browser.agent.listed().next().is_none());
}

#[test]
fn a_page_of_the_engine_that_ended_can_be_started_again() {
    let host = TestHost::new(Scenario::Beside).at_rest();
    let made = Rc::new(RefCell::new(Vec::new()));
    let all = made.clone();
    let mut state = window(vec![host.named("a")]);
    state.browser.agent.opens = Some(Rc::new(move |_, _, _| {
        let driven = Rc::new(Driven {
            surface: Some(rune::NativeSurface::new()),
            ..Driven::default()
        });
        all.borrow_mut().push(driven.clone());
        Ok(Some(Box::new(Agents(driven)) as Box<dyn AgentPage>))
    }));
    let mut rt = app(state).headless_runtime(WINDOW, Env::new(false, 1.0));
    run(&mut rt, 0.5);
    rt.click("session-s0");
    run(&mut rt, 0.5);
    rt.update(|s, tx| {
        let open = json!({"url": "localhost:3000"});
        agent_browser::call(s, tx, "s0", "browser_open", &open, Box::new(|_| {}));
        looks(s, "s0");
    });
    run(&mut rt, 0.5);
    let has = |rt: &Runtime<State>, key: &str| {
        rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
    };
    assert!(has(&rt, "web-surface-s0"));
    made.borrow()[0].gone.set(true);
    rt.update(|_, _| {});
    run(&mut rt, 0.5);
    assert!(!has(&rt, "web-surface-s0"));
    let found = broken(&rt, part);
    assert!(found.is_empty(), "{found:#?}");
    rt.click("web-restart");
    run(&mut rt, 0.5);
    assert_eq!(made.borrow().len(), 2);
    assert!(has(&rt, "web-surface-s0"));
}

#[test]
fn each_agent_has_a_page_told_its_size_and_the_wheel_goes_its_way() {
    let host = TestHost::new(Scenario::Beside).at_rest();
    let made = Rc::new(RefCell::new(Vec::new()));
    let all = made.clone();
    let mut state = window(vec![host.named("a")]);
    state.browser.agent.opens = Some(Rc::new(move |_, _, _| {
        let driven = Rc::new(Driven {
            surface: Some(rune::NativeSurface::new()),
            ..Driven::default()
        });
        all.borrow_mut().push(driven.clone());
        Ok(Some(Box::new(Agents(driven)) as Box<dyn AgentPage>))
    }));
    let mut rt = app(state).headless_runtime(WINDOW, Env::new(false, 1.0));
    run(&mut rt, 0.5);
    for session in ["s0", "s1"] {
        rt.update(|s, tx| {
            let open = json!({"url": "localhost:3000"});
            agent_browser::call(s, tx, session, "browser_open", &open, Box::new(|_| {}));
        });
    }
    for session in ["s0", "s1"] {
        rt.update(|s, _| looks(s, session));
        run(&mut rt, 0.5);
    }
    let sized: Vec<usize> = made.borrow().iter().map(|d| d.sized.get()).collect();
    assert!(sized.iter().all(|n| *n > 0), "{sized:?}");

    let all = rt.elements();
    let page = all
        .iter()
        .find(|e| e.key.as_deref() == Some("web-surface-s1"));
    let [x, y, wide, high] = page.expect("no page").visible;
    let (x, y) = (x + wide / 2.0, y + high / 2.0);
    // `wheel` only scrolls; this one reaches `on_wheel`.
    rt.wheel_xy(x, y, 0.0, -60.0);
    run(&mut rt, 0.3);
    let went = made.borrow()[1].inputs.borrow().clone();
    let down = |i: &PageInput| matches!(i, PageInput::Wheel { dy, .. } if *dy > 0.0);
    assert!(went.iter().any(down), "{went:?}");
}

#[test]
fn a_text_that_would_end_the_engine_is_refused() {
    let (mut w, driven) = driving();
    let ran = driven.ran.borrow().len();
    let text = "a".repeat(5 << 20);
    let args = json!({"target": {"ref": "e1"}, "text": text});
    let no = asked(&mut w, "browser_type", args);
    assert!(heard(&no).unwrap_err().contains("shorter"));
    assert_eq!(driven.ran.borrow().len(), ran);
}

#[test]
fn a_tab_is_drawn_in_every_state() {
    let fails: Opens = Rc::new(|_, _, _| Err("sem rede".into()));
    let there = pages(&Rc::default());
    for (opens, what) in [(fails, "web-again"), (there, "web-pick")] {
        for (size, dark) in EVERY_WAY {
            let host = TestHost::new(Scenario::Beside).at_rest();
            let mut state = window(vec![host.named("a")]);
            state.browser.opens = Some(opens.clone());
            let mut rt = app(state).headless_runtime(size, Env::new(dark, 1.0));
            run(&mut rt, 0.5);
            rt.update(|s, tx| browser::open(s, tx.clock(), "example.com"));
            run(&mut rt, 1.0);
            let all = rt.elements();
            assert!(
                all.iter().any(|e| e.key.as_deref() == Some(what)),
                "{size:?}: no {what}"
            );
            let found = broken(&rt, part);
            assert!(found.is_empty(), "{what}, {size:?}: {found:#?}");
        }
    }
}

// ---- the artifacts ----

#[test]
fn the_pane_shows_the_last_artifact_and_switches_to_another_and_to_a_version() {
    let (_, mut w) = opened(Scenario::Artifacts);
    w.act("panel-artifact");
    let all: Vec<(String, u32)> = artifacts::all(&w)
        .iter()
        .map(|(_, a)| (a.id.clone(), a.version))
        .collect();
    let now = |w: &Bare| artifacts::shown(w).map(|(_, a)| (a.id.clone(), a.version));
    assert_eq!(now(&w).as_ref(), all.last(), "the last one made");
    assert_eq!(artifacts::versions(&w), [2, 1]);
    w.with(|s, _| artifacts::show(s, "conta".into(), Some(1)));
    assert_eq!(now(&w), Some(("conta".into(), 1)));
    let first = all[0].clone();
    w.with(|s, _| artifacts::show(s, first.0.clone(), None));
    assert_eq!(now(&w).unwrap().0, first.0);
    let newest: Vec<&str> = artifacts::newest(&w).iter().map(|a| &*a.id).collect();
    assert_eq!(newest.first().copied(), all.last().map(|a| &*a.0));
    w.with(|s, _| artifacts::show(s, "gone".into(), Some(9)));
    assert_eq!(now(&w).as_ref(), all.last(), "what is gone gives its place");
}

#[test]
fn the_artifact_is_drawn_in_every_state() {
    let all = Pane::Artifact;
    let nothing: fn(&mut State) = |_| {};
    drawn(
        all,
        Scenario::Artifacts,
        1.5,
        nothing,
        &["artifact-switch", "copy-artifact"],
    );
    let menu: fn(&mut State) = |s| s.surface = Some(Surface::ArtifactSwitch);
    drawn(all, Scenario::Artifacts, 1.5, menu, &["artifact-switch-0"]);
    drawn(
        all,
        Scenario::Ready,
        1.0,
        nothing,
        &["Ainda não há artefato"],
    );
    // What the conversation already brought stays.
    let has = ["artifact-switch", "copy-artifact"];
    looked(all, Scenario::Artifacts, Some(gone()), 1.5, nothing, &has);
}
