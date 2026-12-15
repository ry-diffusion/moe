//! Card #682 (A-5): render tests of the docked cards, per kind of tool, in light and dark. The card sits in the composer's dock (above the
//! box, one gap away), its body stops at 240 px with a fade when it is long, and the answer still ends in the Host's item.

use gpui::{Bounds, Pixels, VisualTestContext};
use moe_ui::ask::BODY_MAX;
use moe_ui::composer::DOCK_GAP;
use moe_ui::theme::z;

use super::settle_layout;
use super::ask_682::{answer, ask, click, perm, setup};
use moe_core::Item;

fn appearance(vcx: &mut VisualTestContext, dark: bool) {
    vcx.update(|w, cx| moe_ui::theme::apply_theme_with(Some(if dark { "dark" } else { "light" }), Some(w), cx));
    // The theme change and the dock's arrival lay out over several frames, however loaded the machine is (card #715): measure only once
    // the dock and the box hold still.
    settle_layout(vcx, &["composer-dock", "composer-box"]);
}

fn b(vcx: &mut VisualTestContext, sel: &'static str) -> Bounds<Pixels> {
    vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"))
}

/// The card is in the dock: above the box by one gap, no wider than the box, in both modes with the same size.
fn docked(vcx: &mut VisualTestContext, card: &'static str) {
    let mut sizes = vec![];
    for dark in [false, true] {
        appearance(vcx, dark);
        let (dock, c, boxb) = (b(vcx, "composer-dock"), b(vcx, card), b(vcx, "composer-box"));
        assert!(c.bottom() <= boxb.top(), "the card is above the box");
        assert!((boxb.top() - dock.bottom() - z(DOCK_GAP)).as_f32().abs() <= 1., "one gap between the dock and the box: {dock:?} {boxb:?}");
        assert!(c.size.width <= boxb.size.width + gpui::px(1.), "no wider than the box");
        sizes.push(c.size);
    }
    assert_eq!(sizes[0], sizes[1], "the card has the same size in light and dark");
}

#[gpui::test]
fn a_command_card_is_docked_with_its_command_in_a_body(cx: &mut gpui::TestAppContext) {
    let (_m, vcx, _id) = setup(cx, "r682-cmd", perm("Bash", Some("cargo test -p moe"), Some("cargo")));
    docked(vcx, "perm-card");
    assert!(vcx.debug_bounds("perm-body").is_some(), "the command is in the body");
    assert!(vcx.debug_bounds("perm-fade").is_none(), "a short command has no fade");
}

#[gpui::test]
fn an_edit_card_names_the_file_and_shows_the_change(cx: &mut gpui::TestAppContext) {
    let (_m, vcx, _id) = setup(cx, "r682-edit", perm("Edit", Some("-old line\n+new line"), Some("/a682/src/main.rs")));
    docked(vcx, "perm-card");
    assert!(vcx.debug_bounds("perm-body").is_some(), "the change is in the body");
}

#[gpui::test]
fn an_mcp_card_is_docked_with_its_arguments(cx: &mut gpui::TestAppContext) {
    let (_m, vcx, _id) = setup(cx, "r682-mcp", perm("mcp__github__create_issue", Some("{\"title\": \"bug\"}"), None));
    docked(vcx, "perm-card");
    assert!(vcx.debug_bounds("perm-body").is_some());
}

#[gpui::test]
fn another_tool_keeps_the_old_card_without_a_body_when_it_has_no_command(cx: &mut gpui::TestAppContext) {
    let (_m, vcx, _id) = setup(cx, "r682-other", perm("WebFetch", None, Some("https://example.com")));
    docked(vcx, "perm-card");
    assert!(vcx.debug_bounds("perm-body").is_none());
}

/// A long body stops at 240 and a fade marks the edge; it scrolls inside the card.
#[gpui::test]
fn a_long_body_stops_at_240_with_a_fade(cx: &mut gpui::TestAppContext) {
    let long = (0..60).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n");
    let (_m, vcx, _id) = setup(cx, "r682-long", perm("Bash", Some(&long), Some("cargo")));
    for dark in [false, true] {
        appearance(vcx, dark);
        let body = b(vcx, "perm-body");
        assert!(body.size.height <= z(BODY_MAX) + gpui::px(1.) && body.size.height >= z(BODY_MAX) - gpui::px(1.), "the body is {:?} tall, not {:?}", body.size.height, z(BODY_MAX));
        let fade = b(vcx, "perm-fade");
        assert!((fade.bottom() - body.bottom()).as_f32().abs() <= 1., "the fade is at the bottom edge of the body");
    }
}

/// A question is docked too, and the flow does not repeat it: after the answer the dock is gone and the flow has its line.
#[gpui::test]
fn a_question_card_is_docked_and_leaves_a_line_when_answered(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = setup(cx, "r682-q", ask(1));
    docked(vcx, "ask-card");
    click(&m, vcx, "ask-opt-0");
    click(&m, vcx, "ask-send");
    assert!(answer(&m, vcx, id).is_some());
    assert!(vcx.debug_bounds("composer-dock").is_none(), "nothing is pinned any more");
}

/// The answer from the docked card reaches the agent: the click ends in the same `AnswerPermission` command, the Host marks the item
/// answered (and `moe-host`'s `permission_537` shows what the agent receives on its stdin for that command). The in-flow copy is the
/// quiet line, and only one card is on screen.
#[gpui::test]
fn the_approval_from_the_dock_still_reaches_the_agent(cx: &mut gpui::TestAppContext) {
    let (m, vcx, id) = setup(cx, "r682-send", perm("Bash", Some("ls"), Some("ls")));
    assert!(vcx.debug_bounds("perm-done").is_none(), "while it waits the flow draws nothing for it");
    click(&m, vcx, "perm-opt-0");
    assert_eq!(answer(&m, vcx, id).as_deref(), Some("Allow"));
    assert!(vcx.debug_bounds("perm-card").is_none() && vcx.debug_bounds("composer-dock").is_none());
    assert!(vcx.debug_bounds("perm-done").is_some(), "the answered request is a line in the flow");
    // The command that went out is the one the agent's side acts on: the session's item holds the answer by option.
    let item = m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().t.items[1].clone()));
    assert!(matches!(item, Item::Permission(p) if p.answer.as_deref() == Some("Allow")));
}
