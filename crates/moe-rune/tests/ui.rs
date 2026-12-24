//! The screen without a window, over the fixture.

use moe_kit::{
    AVATAR, BAR_H, BAR_LEFT, FLOAT_STRIP, FOOTER_ROW_H, GLYPH, GLYPH_LG, GLYPH_MD, LINE,
    PAD_SESSION, RAD_SM, ROW_AGENT, ROW_GAP, ROW_LIST, ROW_MAIN, SECTION_H, SEG_H, SEG_ICON_W,
    SIDEBAR_W, SP_2, TOAST_BOTTOM, TOAST_W,
};
use moe_rune::app::{State, app};
use moe_rune::fixture::{ITEMS, Scenario, state};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

const FRAME: f64 = 1.0 / 60.0;

fn window(state: State) -> Runtime<State> {
    let mut rt = app(state).headless_runtime((1200.0, 800.0), Env::new(false, 1.0));
    rt.frame(0.0);
    rt
}

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

/// What a person reads on screen, and the keys of the parts.
fn dump(rt: &Runtime<State>) -> String {
    rt.elements()
        .iter()
        .map(|e| format!("{:?} {:?} {:?}\n", e.key, e.label, e.text))
        .collect()
}

fn has(rt: &Runtime<State>, what: &str) -> bool {
    dump(rt).contains(what)
}

fn opened(scenario: Scenario) -> Runtime<State> {
    let mut rt = window(state(scenario));
    run(&mut rt, 0.1);
    rt.click("session-s0");
    rt.frame(FRAME);
    rt
}

#[test]
fn the_first_frame_already_has_the_structure_and_a_skeleton() {
    let rt = window(state(Scenario::NoAnswer));
    for part in [
        "sidebar",
        "sessions-skeleton",
        "conversation-none",
        "Busca e comandos",
    ] {
        assert!(has(&rt, part), "{part} missing:\n{}", dump(&rt));
    }
}

#[test]
fn a_list_that_never_comes_says_so_and_offers_to_try_again() {
    let mut rt = window(state(Scenario::NoAnswer));
    run(&mut rt, 10.2);
    assert!(
        has(&rt, "sessions-waiting")
            && has(&rt, "sessions-retry")
            && !has(&rt, "sessions-skeleton"),
        "{}",
        dump(&rt)
    );
    rt.click("sessions-retry");
    rt.frame(FRAME);
    assert!(has(&rt, "sessions-skeleton"), "{}", dump(&rt));
}

#[test]
fn a_list_that_fails_says_why() {
    let mut rt = window(state(Scenario::Fails));
    run(&mut rt, 0.1);
    assert!(
        has(&rt, "falha de exemplo") && has(&rt, "sessions-retry"),
        "{}",
        dump(&rt)
    );
}

#[test]
fn a_click_opens_the_conversation_at_its_end_with_only_the_rows_on_screen() {
    let mut rt = opened(Scenario::Ready);
    run(&mut rt, 0.5);
    assert!(has(&rt, &format!("item-{}", ITEMS - 1)), "{}", dump(&rt));
    let rows = rt
        .elements()
        .iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("item-")))
        .count();
    assert!((1..100).contains(&rows), "{rows} rows built");
}

#[test]
fn a_conversation_goes_from_nothing_to_a_skeleton_to_words() {
    let mut rt = opened(Scenario::ConversationNoAnswer);
    assert!(
        !has(&rt, "conversation-skeleton"),
        "a skeleton this early would flash"
    );
    run(&mut rt, 0.2);
    assert!(has(&rt, "conversation-skeleton"), "{}", dump(&rt));
    run(&mut rt, 10.0);
    assert!(
        has(&rt, "conversation-waiting") && has(&rt, "conversation-retry"),
        "{}",
        dump(&rt)
    );
}

#[test]
fn a_conversation_that_fails_says_why() {
    let mut rt = opened(Scenario::ConversationFails);
    run(&mut rt, 0.1);
    assert!(
        has(&rt, "conversation-failed") && has(&rt, "falha de exemplo"),
        "{}",
        dump(&rt)
    );
}

/// How many frames the window asks for, or changes something in, during `secs`.
fn frames(rt: &mut Runtime<State>, secs: f64) -> usize {
    (0..(secs / FRAME) as usize)
        .filter(|_| {
            let asked = rt.animating() || rt.wake_deadline().is_some();
            rt.frame(FRAME) || asked
        })
        .count()
}

#[test]
fn a_still_window_asks_for_no_frame_in_any_state() {
    for scenario in [
        Scenario::Ready,
        Scenario::Fails,
        Scenario::Empty,
        Scenario::ConversationFails,
        Scenario::ConversationEmpty,
        Scenario::LosesLink,
    ] {
        let mut rt = window(state(scenario));
        run(&mut rt, 0.1);
        if has(&rt, "session-s0") {
            rt.click("session-s0");
        }
        run(&mut rt, 3.0);
        assert_eq!(frames(&mut rt, 11.0), 0, "{scenario:?}");
    }
}

#[test]
fn a_skeleton_asks_for_frames_only_while_it_is_there_and_none_with_reduce_motion() {
    for scenario in [Scenario::NoAnswer, Scenario::ConversationNoAnswer] {
        for reduced in [false, true] {
            let mut s = state(scenario);
            s.reduce_motion = reduced;
            let mut rt = window(s);
            run(&mut rt, 0.1);
            if scenario == Scenario::ConversationNoAnswer {
                rt.click("session-s0");
            }
            run(&mut rt, 3.0);
            assert!(has(&rt, "-skeleton"), "{}", dump(&rt));
            // The wait has a wake of its own, seconds away: what moves asks for the next frame.
            let next = rt.wake_deadline().map(|at| at - rt.clock());
            assert_eq!(
                rt.animating() || next.is_some_and(|secs| secs < 0.1),
                !reduced,
                "{scenario:?}: the next frame in {next:?}"
            );
            // After 10 s the skeleton gives way to words, and nothing is left moving.
            run(&mut rt, 9.0);
            assert!(!has(&rt, "-skeleton"), "{}", dump(&rt));
            assert_eq!(
                frames(&mut rt, 5.0),
                0,
                "{scenario:?} reduced {reduced}, after the skeleton"
            );
        }
    }
}

/// The scales the menu goes through while it opens, and its opacities.
fn opening(reduced: bool) -> (Vec<f32>, Vec<f32>) {
    let mut s = state(Scenario::Ready);
    s.reduce_motion = reduced;
    let mut rt = window(s);
    run(&mut rt, 1.0);
    rt.click("filter");
    let mut seen = (Vec::new(), Vec::new());
    for _ in 0..60 {
        rt.frame(FRAME);
        if let Some(menu) = rt
            .elements()
            .iter()
            .find(|e| e.key.as_deref() == Some("filter-menu-menu"))
        {
            seen.0.push(menu.scale);
            seen.1.push(menu.opacity);
        }
    }
    assert!(!seen.0.is_empty(), "no menu:\n{}", dump(&rt));
    seen
}

#[test]
fn the_menu_grows_past_its_size_and_with_reduce_motion_only_fades() {
    let (scales, _) = opening(false);
    assert!(
        scales[0] < 0.999 && scales.iter().any(|s| *s > 1.0001),
        "no spring: {scales:?}"
    );
    let (scales, opacities) = opening(true);
    assert!(
        scales.iter().all(|s| (s - 1.0).abs() < 0.0001),
        "moved: {scales:?}"
    );
    assert!(
        opacities[0] < 0.999 && opacities.last() == Some(&1.0),
        "no fade: {opacities:?}"
    );
}

#[test]
fn choosing_in_the_menu_filters_the_list_and_closes_it() {
    let mut rt = window(state(Scenario::Ready));
    run(&mut rt, 0.5);
    rt.click("filter");
    run(&mut rt, 0.5);
    rt.click("filter-running");
    run(&mut rt, 1.0);
    assert!(
        has(&rt, "session-s0")
            && has(&rt, "session-s5")
            && !has(&rt, "\"session-s1\"")
            && !has(&rt, "filter-all"),
        "{}",
        dump(&rt)
    );
}

#[test]
fn the_way_to_the_end_shows_only_away_from_it_and_covers_no_word() {
    let mut rt = opened(Scenario::Ready);
    run(&mut rt, 3.0);
    assert!(!has(&rt, "\"floating\""), "{}", dump(&rt));
    let rect = |rt: &Runtime<State>, key: &str| {
        rt.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no {key}"))
            .rect
    };
    let talk = rect(&rt, "talk-s0");
    rt.wheel(talk[0] + talk[2] / 2.0, talk[1] + 100.0, 2000.0);
    run(&mut rt, 3.0);
    let (floating, now) = (rect(&rt, "floating"), rect(&rt, "talk-s0"));
    assert_eq!(talk, now, "the words changed place");
    assert!(
        floating[1] >= now[1] + now[3] && floating[3] <= FLOAT_STRIP,
        "{floating:?} covers {now:?}"
    );
    // With the pointer: `Runtime::click` lands every motion first, and that alone takes the list back to its end.
    let [x, y, w, h] = rect(&rt, "latest");
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    run(&mut rt, 3.0);
    assert!(has(&rt, &format!("item-{}", ITEMS - 1)));
    assert!(!has(&rt, "\"floating\""), "{}", dump(&rt));
}

/// The codes that are links on screen: (target, words, tooltip).
fn chips(rt: &Runtime<State>) -> Vec<(String, String, String)> {
    rt.elements()
        .into_iter()
        .filter(|e| e.role == "link")
        .map(|e| {
            (
                e.key.unwrap_or_default(),
                e.accessible_name.or(e.label).or(e.text).unwrap_or_default(),
                e.help.unwrap_or_default(),
            )
        })
        .filter(|(target, _, _)| target.starts_with("card:"))
        .collect()
}

#[test]
fn the_code_of_a_card_that_exists_is_a_chip_with_its_title_and_no_other_is() {
    let mut rt = opened(Scenario::Ready);
    run(&mut rt, 0.5);
    let chip = |id: i64, words: &str, title: &str| {
        (format!("card:{id}"), words.to_string(), title.to_string())
    };
    let (a, b) = ("Medir a rolagem da lista", "Traduzir os avisos");
    let mut seen = chips(&rt);
    seen.sort();
    // One is in the person's bubble. The text also has two codes of no card, another project's number, inline code, an address and a code block.
    assert_eq!(
        seen,
        [
            chip(12, "#12", a),
            chip(12, "EXA-12", a),
            chip(31, "PRB-31", b),
            chip(31, "PRB-31", b),
        ],
        "{}",
        dump(&rt)
    );
}

#[test]
fn a_chip_opens_its_card_with_the_pointer_and_with_the_keyboard() {
    let mut rt = opened(Scenario::Ready);
    run(&mut rt, 0.5);
    let about = "EXA-12 · Fazendo · proj-a";
    rt.click("card:12");
    run(&mut rt, 0.5);
    assert!(has(&rt, about), "{}", dump(&rt));
    rt.click("card-close");
    run(&mut rt, 1.0);
    assert!(!has(&rt, about), "{}", dump(&rt));
    let key = |rt: &mut Runtime<State>, key| {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(FRAME);
    };
    let on_chip = |rt: &Runtime<State>| {
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some("card:12"))
    };
    for _ in 0..200 {
        if on_chip(&rt) {
            break;
        }
        key(&mut rt, Key::Tab);
    }
    assert!(on_chip(&rt), "Tab never reaches it");
    key(&mut rt, Key::Enter);
    run(&mut rt, 0.5);
    assert!(has(&rt, about), "{}", dump(&rt));
}

#[test]
fn no_two_parts_share_a_key() {
    let mut rt = opened(Scenario::Ready);
    run(&mut rt, 0.5);
    assert!(rt.duplicate_keys().is_empty(), "{:?}", rt.duplicate_keys());
}

/// The search button of the sidebar as it is drawn, frame by frame: (width, corner radius) in points. It is held for half a second and let go.
/// `ElementInfo::scale` leaves the press out, so this reads the shapes sent to the painter; and it does so at 8 pixels a point, because at 1 the
/// bounce is smaller than the rounding to whole pixels.
fn pressing(reduced: bool) -> Vec<(f32, f32)> {
    const PIXELS: f32 = 8.0;
    let mut s = state(Scenario::Ready);
    s.reduce_motion = reduced;
    let mut rt = app(s).headless_runtime((1200.0, 800.0), Env::new(false, PIXELS));
    run(&mut rt, 1.0);
    let [x, y, w, h] = rt
        .elements()
        .iter()
        .find(|e| e.key.as_deref() == Some("search"))
        .unwrap()
        .rect;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let drawn = |rt: &Runtime<State>| {
        let here = |r: [f32; 4]| {
            (r[0] + r[2] / 2.0 - cx).abs() < 1.5
                && (r[1] + r[3] / 2.0 - cy).abs() < 1.5
                && (r[2] / w - 1.0).abs() < 0.1
        };
        let shape = rt
            .instances
            .iter()
            .find(|i| here(i.rect.map(|v| v / PIXELS)))
            .expect("the button is not drawn");
        (shape.rect[2] / PIXELS, shape.radii[0] / PIXELS)
    };
    // A quiet button is drawn only under the pointer.
    rt.pointer_move(cx, cy);
    run(&mut rt, 0.5);
    rt.pointer_down(cx, cy);
    let mut seen = Vec::new();
    for i in 0..90 {
        if i == 45 {
            rt.pointer_up(cx, cy);
        }
        rt.frame(FRAME);
        seen.push(drawn(&rt));
    }
    seen
}

#[test]
fn the_button_shrinks_and_springs_back_and_with_reduce_motion_does_not_travel() {
    let seen = pressing(false);
    let (held, released) = seen.split_at(45);
    let (small, rest) = (held[44], released[44]);
    assert!(
        (small.0 / rest.0 - 0.96).abs() < 0.005
            && (small.1 - RAD_SM / 2.0).abs() < 0.5
            && (rest.1 - RAD_SM).abs() < 0.5,
        "it did not follow the press: {seen:?}"
    );
    // Past the value and back, on the way in and on the way out.
    assert!(
        held.iter().any(|s| s.0 < small.0 * 0.999) && released.iter().any(|s| s.0 > rest.0 * 1.001),
        "the size has no spring: {seen:?}"
    );
    assert!(
        held.iter().any(|s| s.1 < small.1 - 0.1) && released.iter().any(|s| s.1 > rest.1 + 0.1),
        "the corners have no spring: {seen:?}"
    );
    let seen = pressing(true);
    assert!(
        seen.iter().all(|s| (s.0 / seen[0].0 - 1.0).abs() < 0.001),
        "it changed size: {seen:?}"
    );
    assert!(
        !seen
            .iter()
            .any(|s| s.1 > RAD_SM / 2.0 + LINE && s.1 < RAD_SM - LINE),
        "the corners travelled: {seen:?}"
    );
}

/// Where things are, in points, against the values `moe-kit` copied from the current interface (its own test compares those with the source).
#[test]
fn the_frame_and_the_sidebar_have_the_places_of_the_current_interface() {
    let mut rt = window(state(Scenario::Refuses));
    run(&mut rt, 0.5);
    rt.click("session-s0");
    run(&mut rt, 1.0);
    let rect = |rt: &Runtime<State>, key: &str| {
        let all = rt.elements();
        let part = all.iter().find(|e| e.key.as_deref() == Some(key));
        part.unwrap_or_else(|| panic!("no {key}")).rect
    };
    let near = |what: &str, is: f32, wanted: f32| {
        println!("| {what} | {wanted:.1} | {is:.1} |");
        assert!((is - wanted).abs() < 0.6, "{what}: {is}, not {wanted}");
    };
    let [x, y, w, h] = rect(&rt, "sidebar");
    near("sidebar", w, SIDEBAR_W);
    assert_eq!([x, y, h], [0.0, 0.0, 800.0]);
    let bar = rect(&rt, "bar");
    near("bar starts after the sidebar", bar[0], SIDEBAR_W);
    near("bar", bar[3], BAR_H);
    let toggle = rect(&rt, "sidebar-toggle");
    near("first button", toggle[0], BAR_LEFT);
    near("button, wide", toggle[2], GLYPH_LG);
    near("button, high", toggle[3], GLYPH_LG);
    near("button, middle", toggle[1] + toggle[3] / 2.0, BAR_H / 2.0);
    let tabs = rect(&rt, "tabs");
    near("switch, wide", tabs[2], 2.0 * SEG_ICON_W);
    near("switch, high", tabs[3], SEG_H);
    near("switch ends", tabs[0] + tabs[2], SIDEBAR_W - SP_2);
    let search = rect(&rt, "search");
    near("search, high", search[3], ROW_MAIN);
    near("search, top", search[1], BAR_H + SP_2);
    near("search, left", search[0], SP_2);
    let (project, agent) = (
        rect(&rt, "project-/exemplo/proj-a"),
        rect(&rt, "session-s6"),
    );
    let (first, second) = (rect(&rt, "session-s0"), rect(&rt, "session-s1"));
    near("row, left", first[0], SP_2);
    near("row, wide", first[2], SIDEBAR_W - 2.0 * SP_2);
    near("row, high", first[3], ROW_LIST);
    near("rows, apart", second[1] - first[1], ROW_LIST + ROW_GAP);
    near("project, high", project[3], ROW_LIST);
    near("agent, high", agent[3], ROW_AGENT);
    near(
        "agent under its project",
        agent[1] - project[1],
        ROW_LIST + ROW_GAP,
    );
    near("section, high", rect(&rt, "section-pinned")[3], SECTION_H);
    let drawn = |row: [f32; 4], size: f32| {
        let inside = |r: &[f32; 4]| r[1] >= row[1] && r[1] + r[3] <= row[1] + row[3];
        let all = rt.elements().into_iter().map(|e| e.rect);
        all.filter(inside)
            .find(|r| (r[2] - size).abs() < 0.1 && (r[3] - size).abs() < 0.1)
            .unwrap_or_else(|| panic!("nothing of {size} in {row:?}"))
    };
    let mark = drawn(first, GLYPH);
    let slot = SP_2 + PAD_SESSION + (GLYPH_MD - GLYPH) / 2.0;
    near("engine, left", mark[0], slot);
    let more = rect(&rt, "more");
    near("account, high", more[3], FOOTER_ROW_H);
    near(
        "account, middle",
        more[1] + more[3] / 2.0,
        800.0 - BAR_H / 2.0,
    );
    near("avatar, left", drawn(more, AVATAR)[0], more[0] + SP_2);
    // A refused move, for the notice.
    rt.state.at_row = Some("session-s0".into());
    let alt = Mods {
        alt: true,
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Down,
        mods: alt,
    });
    run(&mut rt, 2.0);
    let notice = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("notice-")));
    let [x, y, w, h] = notice.expect("no notice").rect;
    near("notice, wide", w, TOAST_W);
    near("notice, right", 1200.0 - x - w, moe_kit::SP_4);
    near("notice, bottom", 800.0 - y - h, TOAST_BOTTOM);
}
