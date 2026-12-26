//! Card #697: a bundle is one card on the board with its members inside (ADR 0095). Headless: the render in the light and the dark theme with
//! 0, some and all members done, the fold, a card dragged into a bundle, a member dragged out (a gesture of its own), the "Bundle" menu
//! and the details. The membership rule is `moe_core::bundle`'s; the writes are the MCP's `apply_edit`.

use gpui::TestAppContext;
use moe_proto::Lane;

use super::{adopt_card, board_cards, moe, new_card, settle};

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

fn sel(prefix: &str, id: i64) -> &'static str {
    format!("{prefix}-{id}").leak()
}

/// Opens the board of `project` and draws it.
fn open(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, project: &str) {
    m.update(vcx, |m, cx| {
        m.booting = false;
        m.open_board(project.into(), cx);
    });
    settle(m, vcx);
    let _ = board_cards(m, vcx, project);
    frame(vcx);
}

/// `n` inbox cards and a bundle of the first `members` of them, all in the database and the Host's cache: `(bundle, members, others)`.
fn bundle_of(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, project: &str, members: usize, others: usize) -> (i64, Vec<i64>, Vec<i64>) {
    let all: Vec<i64> = (0..members + others).map(|i| new_card(project, &format!("card {i}"))).collect();
    let (ms, rest) = all.split_at(members);
    let ms = ms.to_vec();
    let pack = if ms.is_empty() { 0 } else { moe_host::store::with("test: bundle", |db| db.create_bundle(project, "o pacote", "meta", &ms)).expect("bundle made") };
    for id in all.iter().copied().chain((pack != 0).then_some(pack)) {
        adopt_card(m, vcx, id);
    }
    (pack, ms, rest.to_vec())
}

/// Moves the card in the database (a member only moves once its bundle is done) and shows the new state on the board.
fn put_in_lane(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, id: i64, lane: &str) {
    moe_host::store::with("test: move", |db| db.move_card(id, lane, None, None).map(|_| ())).expect("moved");
    adopt_card(m, vcx, id);
}

fn themes(m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext, mut check: impl FnMut(&str, &mut gpui::VisualTestContext)) {
    for mode in ["light", "dark"] {
        m.update_in(vcx, |_, window, cx| {
            moe_ui::theme::apply_theme_with(Some(mode), Some(window), cx);
            cx.notify();
        });
        frame(vcx);
        check(mode, vcx);
    }
}

/// A bundle of three with `done` of them done: the bundle is a card, the members are rows inside it (never loose cards), and the header says
/// how many are done. In both themes.
fn draws_with_members(cx: &mut TestAppContext, project: &str, done: usize) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let (pack, members, _) = bundle_of(&m, vcx, project, 3, 0);
    if done > 0 {
        // The real data: a bundle lands in done, its completed members follow it and the rest wait in the inbox (shown "Back in the inbox").
        put_in_lane(&m, vcx, pack, "done");
        for id in members.iter().take(done) {
            put_in_lane(&m, vcx, *id, "done");
        }
    }
    open(&m, vcx, project);
    themes(&m, vcx, |mode, vcx| {
        assert!(vcx.debug_bounds(sel("card", pack)).is_some(), "{mode}: the bundle draws as a card");
        assert!(vcx.debug_bounds(sel("pack-head", pack)).is_some(), "{mode}: with its header");
        assert!(vcx.debug_bounds(format!("pack-progress-{pack}-{done}-3").leak()).is_some(), "{mode}: the header says {done}/3");
        for (n, id) in members.iter().enumerate() {
            assert!(vcx.debug_bounds(sel("member", *id)).is_some(), "{mode}: member {id} is a row inside the bundle");
            assert!(vcx.debug_bounds(sel("card", *id)).is_none(), "{mode}: member {id} is not also a loose card");
            let state = if n < done { "done" } else if done > 0 { "back" } else { "todo" };
            assert!(vcx.debug_bounds(format!("member-{id}-{state}").leak()).is_some(), "{mode}: member {id} is {state}");
        }
    });
}

#[gpui::test]
fn a_bundle_with_no_member_done_draws_in_light_and_dark(cx: &mut TestAppContext) {
    draws_with_members(cx, "/nonexistent/697-none", 0);
}

#[gpui::test]
fn a_bundle_with_some_members_done_draws_in_light_and_dark(cx: &mut TestAppContext) {
    draws_with_members(cx, "/nonexistent/697-some", 1);
}

#[gpui::test]
fn a_bundle_with_every_member_done_draws_in_light_and_dark(cx: &mut TestAppContext) {
    draws_with_members(cx, "/nonexistent/697-all", 3);
}

/// The bundle folds to its header and opens again; its members are hidden while folded and nothing is lost.
#[gpui::test]
fn a_bundle_folds_and_opens(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/697-fold";
    let (pack, members, _) = bundle_of(&m, vcx, project, 2, 0);
    open(&m, vcx, project);
    assert!(vcx.debug_bounds(sel("member", members[0])).is_some());
    click(vcx, sel("pack-head", pack));
    frame(vcx);
    assert!(vcx.debug_bounds(sel("pack-head", pack)).is_some(), "the header stays");
    assert!(members.iter().all(|id| vcx.debug_bounds(sel("member", *id)).is_none()), "the members fold away");
    assert!(members.iter().all(|id| vcx.debug_bounds(sel("card", *id)).is_none()), "and do not fall out into the lane");
    click(vcx, sel("pack-head", pack));
    frame(vcx);
    assert!(members.iter().all(|id| vcx.debug_bounds(sel("member", *id)).is_some()), "the bundle opens again");
}

fn drag(vcx: &mut gpui::VisualTestContext, from: gpui::Point<gpui::Pixels>, to: gpui::Point<gpui::Pixels>) {
    vcx.simulate_mouse_down(from, gpui::MouseButton::Left, gpui::Modifiers::none());
    for step in 1..=8 {
        let t = step as f32 / 8.;
        vcx.simulate_mouse_move(from + (to - from) * t, gpui::MouseButton::Left, gpui::Modifiers::none());
        vcx.run_until_parked();
    }
    vcx.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::none());
    vcx.run_until_parked();
}

fn pack_of(id: i64) -> Option<i64> {
    super::db_card(id).pack_id
}

/// A card dragged onto a bundle in the inbox joins it: the database, the Host's cache and the board agree.
#[gpui::test]
fn dragging_a_card_into_a_bundle_adds_it(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/697-drag-in";
    let (pack, members, others) = bundle_of(&m, vcx, project, 2, 1);
    let loose = others[0];
    open(&m, vcx, project);
    assert_eq!(pack_of(loose), None);
    let from = vcx.debug_bounds(sel("card", loose)).expect("the card draws").center();
    let to = vcx.debug_bounds(sel("pack-head", pack)).expect("the bundle draws").center();
    drag(vcx, from, to);
    settle(&m, vcx);
    moe_host::store::flush();
    assert_eq!(pack_of(loose), Some(pack), "the drop added the card to the bundle");
    assert_eq!(pack_of(members[0]), Some(pack), "the others stayed");
    settle(&m, vcx);
    let cards = board_cards(&m, vcx, project);
    assert_eq!(cards.iter().find(|c| c.id == loose).and_then(|c| c.pack_id), Some(pack), "the board read the new membership");
    frame(vcx);
    assert!(vcx.debug_bounds(sel("member", loose)).is_some(), "and draws it inside the bundle");
    assert!(vcx.debug_bounds(sel("card", loose)).is_none(), "no longer in the lane");
}

/// A card that cannot join (it is in building) dropped on the bundle is moved to the inbox like on the lane, never added.
#[gpui::test]
fn a_card_that_cannot_join_is_not_added_by_a_drop(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/697-drag-no";
    let (pack, _, others) = bundle_of(&m, vcx, project, 1, 1);
    let busy = others[0];
    put_in_lane(&m, vcx, busy, "building");
    open(&m, vcx, project);
    let from = vcx.debug_bounds(sel("card", busy)).expect("the card draws").center();
    let to = vcx.debug_bounds(sel("pack-head", pack)).expect("the bundle draws").center();
    drag(vcx, from, to);
    settle(&m, vcx);
    moe_host::store::flush();
    assert_eq!(pack_of(busy), None, "a card in building does not join a bundle");
}

/// A member dragged out of its bundle and dropped on the inbox leaves it: a gesture of its own, the same rule as the MCP's `remove`.
#[gpui::test]
fn dragging_a_member_out_takes_it_out_of_the_bundle(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/697-drag-out";
    let (pack, members, _) = bundle_of(&m, vcx, project, 2, 0);
    open(&m, vcx, project);
    let out = members[1];
    let from = vcx.debug_bounds(sel("member", out)).expect("the member draws").center();
    // Another lane first: a member does not run alone, so nothing changes.
    let building = vcx.debug_bounds("lane-building").expect("the lane draws").center();
    drag(vcx, from, building);
    settle(&m, vcx);
    moe_host::store::flush();
    assert_eq!(pack_of(out), Some(pack), "dropped on building: still a member");
    assert_eq!(super::db_card(out).lane, "inbox");
    // The inbox lane below the bundle's card: it leaves.
    frame(vcx);
    let from = vcx.debug_bounds(sel("member", out)).expect("the member still draws").center();
    let lane = vcx.debug_bounds("lane-inbox").expect("the lane draws");
    let to = gpui::point(lane.center().x, lane.bottom() - gpui::px(24.));
    drag(vcx, from, to);
    settle(&m, vcx);
    moe_host::store::flush();
    assert_eq!(pack_of(out), None, "dropped on the inbox: out of the bundle");
    assert_eq!(pack_of(members[0]), Some(pack), "the other member stays");
    assert!(super::db_card(out).note.is_none_or(|n| !n.contains("landed")), "a plain card again");
    settle(&m, vcx);
    let _ = board_cards(&m, vcx, project);
    frame(vcx);
    assert!(vcx.debug_bounds(sel("card", out)).is_some(), "it draws as a card of the lane");
    assert!(vcx.debug_bounds(sel("member", out)).is_none(), "and not inside the bundle");
}

/// Ctrl/⌘-click picks inbox cards and the "Bundle" menu entry makes one bundle of them, through the same function as `board_bundle`.
#[gpui::test]
fn the_bundle_menu_joins_the_picked_cards(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/697-menu";
    let (_, _, ids) = bundle_of(&m, vcx, project, 0, 3);
    open(&m, vcx, project);
    let picks = vcx.update(|_, cx| gpui::Modifiers::secondary_key(cx));
    for id in &ids[..2] {
        let at = vcx.debug_bounds(sel("card", *id)).expect("the card draws").center();
        vcx.simulate_click(at, picks);
        vcx.run_until_parked();
    }
    let picked = m.read_with(vcx, |m, _| m.ui.board.picked.clone());
    assert_eq!(picked, ids[..2].iter().copied().collect(), "the two clicked cards are picked, the third is not");
    // The menu of the third card asks to bundle the picked ones with it.
    let cards = board_cards(&m, vcx, project);
    let card = cards.iter().find(|c| c.id == ids[2]).unwrap().clone();
    let entries = moe_ui::board::join_menu(&moe_i18n::I18n::new(moe_i18n::Lang::PtBr), &cards, &picked, &card);
    let [moe_ui::board::MenuEntry::Item { label, act: Some(act), disabled: false, .. }] = &entries[..] else { panic!("one entry: {entries:?}") };
    assert_eq!(label, "Juntar 3 issues num pacote");
    m.update(vcx, |m, cx| m.run_board_act(std::path::Path::new(project), act.clone(), cx));
    settle(&m, vcx);
    moe_host::store::flush();
    let made: Vec<_> = ids.iter().map(|id| pack_of(*id)).collect();
    assert!(made[0].is_some() && made.iter().all(|p| *p == made[0]), "the three cards are members of one bundle: {made:?}");
    let pack = super::db_card(made[0].unwrap());
    assert!(pack.bundle && pack.lane == "inbox" && pack.title.starts_with("Pacote: "), "{pack:?}");
    settle(&m, vcx);
    let _ = board_cards(&m, vcx, project);
    frame(vcx);
    assert!(vcx.debug_bounds(sel("card", pack.id)).is_some(), "the new bundle draws");
    assert!(ids.iter().all(|id| vcx.debug_bounds(sel("member", *id)).is_some()), "with the three inside");
}

/// "Details" opens the bundle's spec and log and each member's, read off the UI thread.
#[gpui::test]
fn the_details_show_the_bundle_and_each_member_with_their_logs(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/697-detail";
    let (pack, members, _) = bundle_of(&m, vcx, project, 2, 0);
    open(&m, vcx, project);
    click(vcx, sel("pack-detail", pack));
    for _ in 0..40 {
        settle(&m, vcx);
        if m.read_with(vcx, |m, _| m.ui.board.pack_detail.as_ref().is_some_and(|d| !d.parts.is_empty())) {
            break;
        }
        vcx.executor().advance_clock(std::time::Duration::from_millis(50));
    }
    frame(vcx);
    assert!(vcx.debug_bounds("pack-detail-panel").is_some(), "the panel draws");
    let d = m.read_with(vcx, |m, _| m.ui.board.pack_detail.clone()).expect("open");
    assert_eq!((d.pack, d.parts.len()), (pack, 3), "the bundle, then each member");
    assert_eq!(d.parts.iter().map(|p| p.id).collect::<Vec<_>>(), [vec![pack], members.clone()].concat());
    assert!(d.parts[0].spec.contains("meta") && !d.parts[0].spec.contains("Membros do pacote"), "the bundle's own text, not the composed list");
    assert!(d.parts[1].spec.is_empty() || !d.parts[1].spec.contains("meta"));
    assert!(d.parts.iter().all(|p| p.log.iter().any(|(_, t)| t.contains("bundle"))), "every log says it joined or made the bundle: {:?}", d.parts);
    click(vcx, "pack-detail-close");
    assert!(vcx.debug_bounds("pack-detail-panel").is_none(), "closed");
    let _ = Lane::Inbox;
}

/// Hiding the members never loses a card: the done lane draws the newest 30, so an old done bundle is not drawn and its member (back in the
/// inbox) stays a card of its lane.
#[gpui::test]
fn a_member_whose_bundle_is_not_drawn_stays_in_its_lane(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/697-undrawn";
    let (pack, members, _) = bundle_of(&m, vcx, project, 1, 0);
    put_in_lane(&m, vcx, pack, "done");
    for i in 0..moe_proto::lanes::DONE_LANE_MAX {
        let id = new_card(project, &format!("old {i}"));
        put_in_lane(&m, vcx, id, "done");
    }
    open(&m, vcx, project);
    assert!(vcx.debug_bounds(sel("card", pack)).is_none(), "the old bundle is left out of the done lane");
    assert!(vcx.debug_bounds(sel("card", members[0])).is_some(), "its member is still a card of the inbox lane");
    assert!(vcx.debug_bounds(sel("member", members[0])).is_none());
}

/// "Take out of bundle" with the bundle already in building: the board adds no rule, the outcome is what the MCP's remove gives.
#[gpui::test]
fn taking_a_member_out_while_the_bundle_builds_is_what_the_mcp_does(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/697-building";
    let (pack, members, _) = bundle_of(&m, vcx, project, 2, 0);
    put_in_lane(&m, vcx, pack, "building");
    // The MCP's way, on the first member.
    let said = moe_host::store::with("test: mcp remove", |db| Ok(moe_host::orchestra::bundle::apply_edit(db, &moe_host::orchestra::project_key(std::path::Path::new(project)), &moe_host::orchestra::bundle::BundleEdit::Change { pack, add: vec![], remove: vec![members[0]], note: None }))).unwrap();
    // The board's, on the second.
    m.update(vcx, |m, cx| m.run_board_act(std::path::Path::new(project), moe_ui::board::BoardAct::Bundle(moe_proto::lanes::BundleOp::Remove { pack, card: members[1] }), cx));
    settle(&m, vcx);
    moe_host::store::flush();
    assert_eq!(said.is_ok(), pack_of(members[0]).is_none(), "the MCP: {said:?}");
    assert_eq!(pack_of(members[1]), pack_of(members[0]), "the board gets the same outcome as the MCP");
}

/// Card #719: a member of one bundle dropped on another is refused and the person is told why, in a toast; nothing changes on the board.
/// An accepted drop shows no toast.
#[gpui::test]
fn a_refused_bundle_drop_says_why_in_a_toast_and_changes_nothing(cx: &mut TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    let project = "/nonexistent/719-refused";
    m.update(vcx, |m, _| m.i18n = moe_i18n::I18n::new(moe_i18n::Lang::En));
    let (a, a_members, _) = bundle_of(&m, vcx, project, 1, 1);
    let (b, b_members, others) = bundle_of(&m, vcx, project, 1, 1);
    let loose = others[0];
    open(&m, vcx, project);
    let toast = |m: &gpui::Entity<crate::app::Moe>, vcx: &mut gpui::VisualTestContext| {
        m.update(vcx, |m, _| m.toasts.visible().0.iter().filter(|t| t.id == "bundle-refused").map(|t| (t.n.title.clone(), t.n.body.clone().unwrap_or_default())).collect::<Vec<_>>())
    };
    // An accepted gesture: no toast.
    let from = vcx.debug_bounds(sel("card", loose)).expect("the card draws").center();
    let to = vcx.debug_bounds(sel("pack-head", b)).expect("the bundle draws").center();
    drag(vcx, from, to);
    settle(&m, vcx);
    moe_host::store::flush();
    assert_eq!(pack_of(loose), Some(b));
    assert!(toast(&m, vcx).is_empty(), "an accepted drop shows no toast");
    // A member of bundle `a` dropped on bundle `b`: refused.
    let moved = a_members[0];
    let (before_a, before_b) = (pack_of(moved), pack_of(b_members[0]));
    let from = vcx.debug_bounds(sel("member", moved)).expect("the member draws").center();
    let to = vcx.debug_bounds(sel("pack-head", b)).expect("the bundle draws").center();
    drag(vcx, from, to);
    settle(&m, vcx);
    moe_host::store::flush();
    let shown = toast(&m, vcx);
    assert_eq!(shown.len(), 1, "the refusal is a toast: {shown:?}");
    let (title, body) = &shown[0];
    assert_eq!(title, "Could not change the bundle");
    assert_eq!(body, &format!("Issue {moved_code} is already in bundle {a_code}; take it out of that one first.", moved_code = moe_host::store::code_of(moved), a_code = moe_host::store::code_of(a)));
    assert_eq!((pack_of(moved), pack_of(b_members[0])), (before_a, before_b), "nothing changed");
    assert_eq!(pack_of(moved), Some(a));
    assert_eq!(pack_of(loose), Some(b));
    // In Portuguese.
    m.update(vcx, |m, _| {
        m.i18n = moe_i18n::I18n::new(moe_i18n::Lang::PtBr);
        m.bundle_refused(Some(moe_core::bundle::JoinRefusal::InOtherBundle { id: moved, other: a }), "");
    });
    let shown = toast(&m, vcx);
    assert_eq!(shown[0].0, "Não foi possível mudar o pacote");
    assert!(shown[0].1.contains(&format!("já está no pacote {a_code}", a_code = moe_host::store::code_of(a))), "{shown:?}");
}
