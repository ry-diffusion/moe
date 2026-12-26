//! The panes beside a conversation: opening, moving, hiding and closing them, and which ones have room.

use moe_core::tiles::{Layout, Pane, Placement};
use moe_kit::{WINDOW, WINDOW_MIN};
use moe_rune::app::{State, app};
use moe_rune::bare::Bare;
use moe_rune::fixture::{Scenario, state};
use moe_rune::model::Event;
use moe_rune::panel::{columns, is_visible, layout, show};
use rune::{ElementInfo, Env, Runtime};

fn opened() -> Bare {
    let mut b = Bare::new(state(Scenario::Ready));
    b.send(Event::Open("s0".into()));
    b
}

fn at(b: &Bare, pane: Pane) -> Placement {
    layout(b).map_or(Placement::Closed, |l| l.placement(pane))
}

#[test]
fn a_pane_opens_comes_in_sight_and_closes_with_the_same_action() {
    let mut b = opened();
    b.act("panel-terminal");
    b.act("panel-activity");
    assert!(is_visible(&b, Pane::Activity) && !is_visible(&b, Pane::Terminal));
    b.act("panel-terminal");
    assert!(is_visible(&b, Pane::Terminal), "its tab comes in sight");
    b.act("panel-terminal");
    assert_eq!(at(&b, Pane::Terminal), Placement::Closed);
    assert!(is_visible(&b, Pane::Activity));
}

#[test]
fn a_pane_goes_where_it_is_told_and_back() {
    let mut b = opened();
    b.act("panel-terminal");
    b.act("panel-activity");
    for (id, to) in [
        ("panel-popup", Placement::Popup),
        ("panel-tile", Placement::Tile),
        ("panel-dock", Placement::Dock),
    ] {
        b.act(id);
        assert_eq!(at(&b, Pane::Activity), to, "{id}: the one touched last");
        assert_eq!(at(&b, Pane::Terminal), Placement::Dock, "{id}");
    }
    b.act("panel-split");
    assert!(is_visible(&b, Pane::Activity) && is_visible(&b, Pane::Terminal));
    b.act("panel-hide");
    assert!(!is_visible(&b, Pane::Activity) && !is_visible(&b, Pane::Terminal));
    b.act("panel-hide");
    assert!(is_visible(&b, Pane::Activity) && is_visible(&b, Pane::Terminal));
    b.act("panel-close");
    assert_eq!(at(&b, Pane::Activity), Placement::Closed);
}

#[test]
fn a_page_takes_the_place_of_the_conversation_and_leaves_its_panes_as_they_were() {
    let mut b = opened();
    b.act("panel-terminal");
    b.act("panel-changes");
    assert!(is_visible(&b, Pane::Changes) && !is_visible(&b, Pane::Terminal));
    b.act("panel-tasks");
    assert!(is_visible(&b, Pane::Tasks) && !is_visible(&b, Pane::Changes));
    b.act("nav-back");
    assert!(!is_visible(&b, Pane::Tasks) && is_visible(&b, Pane::Terminal));
    b.act("panel-changes");
    // What is asked for elsewhere is what is seen.
    b.send(Event::Open("s0".into()));
    assert!(!is_visible(&b, Pane::Changes) && is_visible(&b, Pane::Terminal));
}

#[test]
fn each_conversation_keeps_its_own_panes() {
    let mut b = opened();
    b.act("panel-terminal");
    b.send(Event::Open("s1".into()));
    assert!(!is_visible(&b, Pane::Terminal));
    b.send(Event::Open("s0".into()));
    assert!(is_visible(&b, Pane::Terminal));
}

#[test]
fn with_no_room_for_both_only_the_pane_in_use_is_there() {
    let mut l = Layout::default();
    assert_eq!(columns(&l, None, 422.0), [0]);
    l.toggle(Pane::Terminal, 0.8);
    l.toggle(Pane::Tasks, 0.8);
    l.make_tile(Pane::Tasks, 0.8);
    assert_eq!(columns(&l, None, 1200.0), [0, 1, 2]);
    assert_eq!(columns(&l, Some(Pane::Tasks), 700.0), [0, 2]);
    assert_eq!(columns(&l, Some(Pane::Tasks), 422.0), [2]);
    l.toggle_side(0.8);
    assert_eq!(columns(&l, Some(Pane::Tasks), 422.0), [0]);
}

fn get(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    let all = rt.elements();
    all.into_iter().find(|e| e.key.as_deref() == Some(key))
}

fn drawn(size: (f32, f32), then: impl Fn(&mut State)) -> Runtime<State> {
    drawn_in(Scenario::Ready, size, then)
}

fn drawn_in(of: Scenario, size: (f32, f32), then: impl Fn(&mut State)) -> Runtime<State> {
    let mut rt = app(state(of)).headless_runtime(size, Env::new(false, 1.0));
    run(&mut rt);
    if of == Scenario::Group {
        // It is in the list of chats: the first half of the switch.
        let [x, y, w, h] = get(&rt, "tabs").expect("the switch").rect;
        rt.pointer_down(x + w / 4.0, y + h / 2.0);
        rt.pointer_up(x + w / 4.0, y + h / 2.0);
        run(&mut rt);
    }
    rt.click("session-s0");
    run(&mut rt);
    rt.update(|s, _| then(s));
    run(&mut rt);
    rt
}

fn run(rt: &mut Runtime<State>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn the_box_of_the_message_is_there_with_a_pane_beside_it_and_gives_way_in_the_smallest_window() {
    let opens = |s: &mut State| show(s, Pane::Terminal);
    let rt = drawn(WINDOW, opens);
    assert!(get(&rt, "composer").is_some() && get(&rt, "panel-close-terminal").is_some());
    let mut rt = drawn(WINDOW_MIN, opens);
    assert!(get(&rt, "composer").is_none() && get(&rt, "panel-close-terminal").is_some());
    rt.click("panel-close-terminal");
    run(&mut rt);
    assert!(get(&rt, "composer").is_some());
}

#[test]
fn a_pane_and_the_members_of_a_group_chat_do_not_share_a_place() {
    let rt = drawn_in(Scenario::Group, WINDOW, |s| show(s, Pane::Terminal));
    let members = get(&rt, "members").expect("the members").rect;
    let pane = get(&rt, "panel-terminal-s0").expect("the pane").rect;
    assert!(
        pane[0] + pane[2] <= members[0] + 1.0,
        "{pane:?} {members:?}"
    );
    assert!(members[0] + members[2] <= WINDOW.0 + 1.0, "{members:?}");
    assert!(get(&rt, "panel-close-terminal").is_some());
}

#[test]
fn a_floating_pane_goes_with_its_head_and_never_out_of_the_window() {
    let mut rt = drawn(WINDOW, |s| {
        show(s, Pane::Terminal);
        moe_rune::panel::place(s, Pane::Terminal, Placement::Popup);
    });
    let place = |rt: &Runtime<State>| get(rt, "panel-terminal-s0").unwrap().rect;
    let [x, y, w, _] = place(&rt);
    let (px, py) = (x + w / 2.0, y + 20.0);
    let drag = |rt: &mut Runtime<State>, to: (f32, f32)| {
        rt.pointer_move(px, py);
        rt.pointer_down(px, py);
        for part in [0.5, 1.0] {
            rt.pointer_move(px + to.0 * part, py + to.1 * part);
            rt.frame(1.0 / 60.0);
        }
        rt.pointer_up(px + to.0, py + to.1);
        run(rt);
    };
    drag(&mut rt, (-40.0, 30.0));
    let now = place(&rt);
    assert!((now[0] - x + 40.0).abs() < 1.0 && (now[1] - y - 30.0).abs() < 1.0);
    drag(&mut rt, (-40.0, 3000.0));
    let [_, y, _, h] = place(&rt);
    assert!(y + h <= WINDOW.1 + 1.0, "{y} {h}");
}
