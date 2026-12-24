//! Card #701: the board and the Autopilot dialog become `impl Ui` in moe-ui, one screen at a time. Each test here was written against the
//! shell's own board and stays green after it moves: the same selectors draw in the light and the dark theme, and the same drag, click and
//! switch change the same state.

use gpui::TestAppContext;
use moe_proto::Lane;

use super::{add_session, board_cards, moe, moe_rooted, new_card, settle};

fn click(vcx: &mut gpui::VisualTestContext, sel: &str) {
    let at = vcx.debug_bounds(sel.to_string().leak()).unwrap_or_else(|| panic!("{sel} drew nothing")).center();
    vcx.simulate_click(at, gpui::Modifiers::none());
    vcx.run_until_parked();
}

fn frame(vcx: &mut gpui::VisualTestContext) {
    for _ in 0..4 {
        vcx.executor().advance_clock(std::time::Duration::from_millis(300));
        vcx.run_until_parked();
        vcx.update(gpui::Window::simulate_next_frame);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
    }
    vcx.run_until_parked();
}

fn lane_of(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, project: &str, id: i64) -> Option<Lane> {
    board_cards(m, vcx, project).iter().find(|c| c.id == id).map(|c| c.lane)
}

/// The board of `project`, shown and drawn, with the cards `titles` in the inbox. Returns their ids.
fn show(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, project: &str, titles: &[&str]) -> Vec<i64> {
    let ids: Vec<i64> = titles.iter().map(|t| new_card(project, t)).collect();
    for id in &ids {
        super::adopt_card(m, vcx, *id);
    }
    m.update(vcx, |m, cx| {
        m.booting = false;
        m.open_board(project.into(), cx);
    });
    settle(m, vcx);
    let _ = board_cards(m, vcx, project);
    frame(vcx);
    ids
}

#[gpui::test]
fn the_board_draws_in_light_and_dark_and_the_details_switch_flips(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/701-render";
    let ids = show(&m, vcx, project, &["a loja", "o placar"]);
    for mode in ["light", "dark"] {
        m.update_in(vcx, |_, window, cx| {
            moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
            cx.notify();
        });
        frame(vcx);
        for sel in ["board-plain", "board-details-toggle", "orch-status", "lanes", "lane-inbox", "lane-building", "lane-validating", "lane-needs_you", "lane-ready", "lane-done", "lane-list-inbox"] {
            assert!(vcx.debug_bounds(sel).is_some(), "{mode}: {sel} draws");
        }
        for id in &ids {
            assert!(vcx.debug_bounds(format!("card-{id}").leak()).is_some(), "{mode}: card {id} draws in a lane");
        }
        let was = m.read_with(vcx, |m, _| m.board_details);
        click(vcx, "board-details-toggle");
        assert_eq!(m.read_with(vcx, |m, _| m.board_details), !was, "{mode}: the toggle flips the details");
        click(vcx, "board-details-toggle");
        assert_eq!(m.read_with(vcx, |m, _| m.board_details), was, "{mode}: and flips back");
    }
}

/// Dozens of cards waiting for the user do not push the lanes off the window (card #1090).
#[gpui::test]
fn the_summary_stays_short_with_many_cards(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/1090-many";
    let titles: Vec<String> = (0..60).map(|n| format!("um título comprido de card esperando o usuário, número {n}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let one = show(&m, vcx, project, &titles[..1])[0];
    m.update(vcx, |m, cx| m.move_card_via_client(one, "needs_you", cx).expect("the card moves"));
    settle(&m, vcx);
    frame(vcx);
    let short = vcx.debug_bounds("board-plain").expect("the summary draws").size.height;
    for id in show(&m, vcx, project, &titles[1..]) {
        m.update(vcx, |m, cx| m.move_card_via_client(id, "needs_you", cx).expect("the card moves"));
    }
    settle(&m, vcx);
    frame(vcx);
    let long = vcx.debug_bounds("board-plain").expect("the summary draws").size.height;
    assert!(long <= short * 2.5, "{long:?} with 60 cards, {short:?} with one");
}

/// The Paused lane folds to a strip on a click, gives its room to the others, still takes a dropped card, and opens again (card #1092).
#[gpui::test]
fn the_paused_lane_folds_and_still_takes_a_card(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/1092-fold";
    let id = show(&m, vcx, project, &["guardar"])[0];
    let width = |vcx: &mut gpui::VisualTestContext, sel: &'static str| vcx.debug_bounds(sel).expect("the lane draws").size.width;
    let (open, inbox) = (width(vcx, "lane-paused"), width(vcx, "lane-inbox"));
    click(vcx, "lane-head-paused");
    frame(vcx);
    assert!(width(vcx, "lane-paused") < open * 0.5 && width(vcx, "lane-inbox") >= inbox && vcx.debug_bounds("lane-list-paused").is_none());
    let from = vcx.debug_bounds(format!("card-{id}").leak()).expect("the card draws").center();
    let to = vcx.debug_bounds("lane-paused").expect("the strip draws").center();
    vcx.simulate_mouse_down(from, gpui::MouseButton::Left, gpui::Modifiers::none());
    for step in 1..=8 {
        vcx.simulate_mouse_move(from + (to - from) * (step as f32 / 8.), gpui::MouseButton::Left, gpui::Modifiers::none());
        vcx.run_until_parked();
    }
    vcx.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::none());
    settle(&m, vcx);
    assert_eq!(lane_of(&m, vcx, project, id), Some(Lane::Paused), "the strip takes the card");
    assert!(m.read_with(vcx, |m, _| m.ui.paused_folded), "a drop does not open it");
    frame(vcx);
    click(vcx, "lane-head-paused");
    frame(vcx);
    assert!(vcx.debug_bounds("lane-list-paused").is_some() && vcx.debug_bounds(format!("card-{id}").leak()).is_some());
}

/// A card in `needs_you` that still has its worker says it holds a slot; one without a worker does not (card #1156).
#[gpui::test]
fn a_card_waiting_on_the_user_shows_that_it_holds_a_slot(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/1156-slot";
    let (held, free) = (new_card(project, "with a worker"), new_card(project, "no worker"));
    moe_host::store::with("test: lease", |db| db.lease(held, "c1156-worker", None, None, std::time::Duration::from_secs(600))).unwrap();
    for id in [held, free] {
        moe_host::store::with("test: needs_you", |db| db.move_card(id, "needs_you", None, None)).unwrap();
        super::adopt_card(&m, vcx, id);
    }
    show(&m, vcx, project, &[]);
    assert!(vcx.debug_bounds(format!("card-{free}").leak()).is_some(), "both cards draw");
    assert!(vcx.debug_bounds(format!("holds-slot-{held}").leak()).is_some());
    assert!(vcx.debug_bounds(format!("holds-slot-{free}").leak()).is_none());
}

/// A card dragged onto another lane is moved there (the write goes to the Host, the board shows the lane at once).
#[gpui::test]
fn dragging_a_card_onto_a_lane_moves_it(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/701-drag";
    let id = show(&m, vcx, project, &["arrastar"])[0];
    assert_eq!(lane_of(&m, vcx, project, id), Some(Lane::Inbox));
    let from = vcx.debug_bounds(format!("card-{id}").leak()).expect("the card draws").center();
    let to = vcx.debug_bounds("lane-building").expect("the lane draws").center();
    vcx.simulate_mouse_down(from, gpui::MouseButton::Left, gpui::Modifiers::none());
    for step in 1..=8 {
        let t = step as f32 / 8.;
        vcx.simulate_mouse_move(from + (to - from) * t, gpui::MouseButton::Left, gpui::Modifiers::none());
        vcx.run_until_parked();
    }
    vcx.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::none());
    settle(&m, vcx);
    assert_eq!(lane_of(&m, vcx, project, id), Some(Lane::Building), "the drop moved the card");
}

/// A click on a card with a worker opens the worker's session.
#[gpui::test]
fn clicking_a_card_opens_its_worker_session(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/701-open";
    let id = new_card(project, "abrir");
    let w = add_session(&m, vcx, "c701-worker", "worker", project);
    moe_host::store::with("test: lease", |db| db.lease(id, "c701-worker", None, None, std::time::Duration::from_secs(600))).unwrap();
    m.update(vcx, |m, _| m.session_mut(w).unwrap().card_id = Some(id));
    super::adopt_card(&m, vcx, id);
    m.update(vcx, |m, cx| m.open_board(project.into(), cx));
    settle(&m, vcx);
    let _ = board_cards(&m, vcx, project);
    frame(vcx);
    assert_ne!(m.update(vcx, |m, _| m.door_current_id()), Some(w));
    click(vcx, &format!("card-{id}"));
    settle(&m, vcx);
    assert_eq!(m.update(vcx, |m, _| m.door_current_id()), Some(w), "the click selected the worker");
}

/// The Autopilot button opens the dialog, and its switch turns the Autopilot on for the project.
#[gpui::test]
fn the_autopilot_button_opens_the_dialog_and_its_switch_turns_it_on(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe_rooted(cx);
    let project = "/nonexistent/701-autopilot";
    show(&m, vcx, project, &["ligar"]);
    m.update(vcx, |m, cx| {
        m.board_details = true;
        cx.notify();
    });
    frame(vcx);
    let path = std::path::Path::new(project);
    let had = moe_host::orchestra::autopilot_enabled(path, false);
    // The dialog draws in both themes (the light one first, then the dark one on top of it).
    for mode in ["dark", "light"] {
        m.update_in(vcx, |_, window, cx| {
            moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
            cx.notify();
        });
        frame(vcx);
    }
    click(vcx, "board-autopilot");
    // The dialog arrives a frame or two after the click, however loaded the machine is, and its entrance moves it: draw until its
    // switch holds still for a few frames.
    let (mut last, mut still) = (None, 0);
    for _ in 0..400 {
        let now = vcx.debug_bounds("ap-dlg-autopilot");
        still = if now.is_some() && now == last { still + 1 } else { 0 };
        if still >= 5 {
            break;
        }
        last = now;
        vcx.executor().advance_clock(std::time::Duration::from_millis(16));
        vcx.run_until_parked();
        vcx.update(gpui::Window::simulate_next_frame);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
    }
    for sel in ["ap-dlg-autopilot", "ap-dlg-gate", "ap-dlg-council"] {
        assert!(vcx.debug_bounds(sel).is_some(), "the dialog draws {sel}");
    }
    click(vcx, "ap-dlg-autopilot");
    settle(&m, vcx);
    assert_ne!(moe_host::orchestra::autopilot_enabled(path, false), had, "the switch wrote the setting");
}

/// Card #732: a card mirrored by a plugin shows its external link as a chip, an icon and the number, never the raw "backboard:665".
#[gpui::test]
fn a_cards_external_link_is_a_chip_with_an_icon_and_the_number(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/732-link";
    let id = moe_host::store::with("test: add linked card", |db| db.add_card(&moe_db::NewCard { project: project.into(), title: "Loja".into(), external_id: Some("backboard:665".into()), ..Default::default() })).expect("card added");
    super::adopt_card(&m, vcx, id);
    m.update(vcx, |m, cx| {
        m.booting = false;
        m.open_board(project.into(), cx);
    });
    settle(&m, vcx);
    let cards = board_cards(&m, vcx, project);
    assert_eq!(cards.iter().find(|c| c.id == id).and_then(|c| c.external_id.clone()).as_deref(), Some("backboard:665"), "the stored id keeps its prefix");
    for mode in ["light", "dark"] {
        m.update_in(vcx, |_, window, cx| {
            moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
            cx.notify();
        });
        frame(vcx);
        let card = vcx.debug_bounds(format!("card-{id}").leak()).expect("the card");
        let (chip, icon) = (vcx.debug_bounds("link-chip-665").expect("the chip is named by the number alone"), vcx.debug_bounds("link-chip-icon-665").expect("with an icon"));
        assert!(chip.left() >= card.left() && chip.right() <= card.right() && chip.top() >= card.top() && chip.bottom() <= card.bottom(), "{mode}: on the card: {chip:?} {card:?}");
        assert!(icon.left() >= chip.left() && icon.right() < chip.right(), "{mode}: the icon leads: {icon:?} {chip:?}");
        assert!(chip.size.width < moe_ui::theme::z(70.), "{mode}: an icon and \"665\", not the raw id: {:?}", chip.size.width);
    }
    // What the chip says, from the same resolver the board uses: the number, without the plugin's prefix.
    let link = m.read_with(vcx, |m, _| moe_ui::link_chip::resolve(m, "backboard:665")).expect("a link");
    assert_eq!(link.label, "665");
    assert_eq!(link.owner.as_deref(), Some("Backboard"));
    assert!(!link.tip().contains("backboard:"));
}

/// Card MOE-1160: a card someone took on GitHub shows who has it and the number of its issue, on the card, in both themes.
#[gpui::test]
fn a_card_with_a_person_says_who_has_it(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/1160-person";
    let id = new_card(project, "com alguém");
    let free = new_card(project, "sem ninguém");
    moe_host::store::with("test: person", move |db| db.set_github_seen(id, Some(7), "{}").and_then(|()| db.set_card_person(id, Some("ana")))).expect("saved");
    for id in [id, free] {
        super::adopt_card(&m, vcx, id);
    }
    m.update(vcx, |m, cx| {
        m.booting = false;
        m.open_board(project.into(), cx);
    });
    settle(&m, vcx);
    assert_eq!(board_cards(&m, vcx, project).iter().find(|c| c.id == id).and_then(|c| c.person.clone()).as_deref(), Some("ana"));
    for mode in ["light", "dark"] {
        m.update_in(vcx, |_, window, cx| {
            moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
            cx.notify();
        });
        frame(vcx);
        let card = vcx.debug_bounds(format!("card-{id}").leak()).expect("the card");
        for sel in [format!("card-person-{id}"), format!("card-issue-{id}-7")] {
            let chip = vcx.debug_bounds(sel.clone().leak()).unwrap_or_else(|| panic!("{mode}: {sel} draws"));
            assert!(chip.left() >= card.left() && chip.right() <= card.right() && chip.bottom() <= card.bottom(), "{mode}: {sel} is on the card: {chip:?} {card:?}");
        }
        assert!(vcx.debug_bounds(format!("card-person-{free}").leak()).is_none());
    }
}
