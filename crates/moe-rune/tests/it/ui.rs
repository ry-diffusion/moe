//! The screen without a window, over the fixture.

use moe_kit::{
    BAR_H, BAR_LEFT, FACE, FOOTER_ROW_H, GCOL_W, GLYPH, GLYPH_LG, GLYPH_MD, PAD_SESSION, ROW_AGENT,
    ROW_GAP, ROW_LIST, ROW_MAIN, SECTION_H, SIDEBAR_W, SP_2, TOAST_BOTTOM, TOAST_W,
};
use moe_proto::{Event, Item};
use moe_rune::app::{State, app};
use moe_rune::fixture::{ITEMS, Scenario, TestHost, state};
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
fn the_first_frame_already_has_the_structure_and_a_loader() {
    let rt = window(state(Scenario::NoAnswer));
    for part in ["sidebar", "sessions-loading", "home", "search"] {
        assert!(has(&rt, part), "{part} missing:\n{}", dump(&rt));
    }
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
fn a_conversation_goes_from_nothing_to_a_loader_to_words() {
    let mut rt = opened(Scenario::ConversationNoAnswer);
    assert!(
        !has(&rt, "conversation-loading"),
        "a loader this early would flash"
    );
    run(&mut rt, 0.2);
    assert!(has(&rt, "conversation-loading"), "{}", dump(&rt));
    run(&mut rt, 10.0);
    assert!(
        has(&rt, "conversation-waiting") && has(&rt, "conversation-retry"),
        "{}",
        dump(&rt)
    );
}

/// How many frames the window asks for, or changes something in, during `secs`. A wake counts when it comes due: the clock of the
/// rows waits half a minute, and until then it draws nothing.
fn frames(rt: &mut Runtime<State>, secs: f64) -> usize {
    (0..(secs / FRAME) as usize)
        .filter(|_| {
            let due = rt
                .wake_deadline()
                .is_some_and(|at| at - rt.clock() <= FRAME);
            let asked = rt.animating() || due;
            rt.frame(FRAME) || asked
        })
        .count()
}

/// With nothing at work a window is still. With sessions that run it is only with reduce motion, for their dots breathe.
fn still(scenario: Scenario, reduce_motion: bool) -> State {
    let mut host = TestHost::new(scenario);
    if !reduce_motion {
        host = host.at_rest();
    }
    let mut s = moe_rune::fixture::window(vec![host.named("Exemplo")]);
    s.reduce_motion = reduce_motion;
    s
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
        for reduced in [false, true] {
            let mut rt = window(still(scenario, reduced));
            run(&mut rt, 0.1);
            if has(&rt, "session-s0") {
                rt.click("session-s0");
            }
            run(&mut rt, 3.0);
            assert_eq!(frames(&mut rt, 11.0), 0, "{scenario:?} reduced {reduced}");
        }
    }
}

#[test]
fn a_loader_asks_for_frames_only_while_it_is_there_and_none_with_reduce_motion() {
    for scenario in [Scenario::NoAnswer, Scenario::ConversationNoAnswer] {
        for reduced in [false, true] {
            let mut rt = window(still(scenario, reduced));
            run(&mut rt, 0.1);
            if scenario == Scenario::ConversationNoAnswer {
                rt.click("session-s0");
            }
            run(&mut rt, 3.0);
            assert!(has(&rt, "-loading"), "{}", dump(&rt));
            // The wait has a wake of its own, seconds away: what moves asks for the next frame.
            let next = rt.wake_deadline().map(|at| at - rt.clock());
            assert_eq!(
                rt.animating() || next.is_some_and(|secs| secs < 0.1),
                !reduced,
                "{scenario:?}: the next frame in {next:?}"
            );
            // After 10 s the loader gives way to words, and nothing is left moving.
            run(&mut rt, 9.0);
            assert!(!has(&rt, "-loading"), "{}", dump(&rt));
            assert_eq!(
                frames(&mut rt, 5.0),
                0,
                "{scenario:?} reduced {reduced}, after the loader"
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
fn the_way_to_the_end_shows_only_away_from_it_and_moves_no_word() {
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
    // It comes up and goes down: there is a while in which it is neither there nor away (MOE-1401).
    let moving = |rt: &mut Runtime<State>| {
        (0..180).any(|_| {
            rt.frame(1.0 / 60.0);
            let all = rt.elements();
            let e = all.iter().find(|e| e.key.as_deref() == Some("to-latest"));
            e.is_some_and(|e| e.exiting || e.opacity < 1.0)
        })
    };
    assert!(moving(&mut rt), "it was there at once");
    run(&mut rt, 3.0);
    assert!(has(&rt, "\"floating\""), "{}", dump(&rt));
    assert_eq!(talk, rect(&rt, "talk-s0"), "the words changed place");
    // With the pointer: `Runtime::click` lands every motion first, and that alone takes the list back to its end.
    let [x, y, w, h] = rect(&rt, "latest");
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    assert!(moving(&mut rt), "it was gone at once");
    run(&mut rt, 3.0);
    assert!(has(&rt, &format!("item-{}", ITEMS - 1)));
    assert!(!has(&rt, "\"floating\""), "{}", dump(&rt));
}

/// Card MOE-1412: what is written meanwhile is followed, and says of no way to an end that is in sight.
#[test]
fn an_answer_that_grows_keeps_the_end_in_sight_and_nothing_jumps() {
    let host = TestHost::new(Scenario::Ready);
    let mut rt = window(moe_rune::fixture::window(vec![host.named("a")]));
    run(&mut rt, 0.1);
    rt.click("session-s0");
    run(&mut rt, 3.0);
    let mut words = String::from("Começo.");
    let (mut seen, mut tops) = (Vec::new(), Vec::new());
    for n in 0..240 {
        if n % 6 == 0 {
            words.push_str(" Mais uma frase da resposta que cresce aos poucos.");
            if n % 48 == 0 {
                words.push_str("\n\n");
            }
            let item = Item::Agent {
                text: words.clone(),
                images: vec![],
            };
            let (session_id, index) = ("s0".into(), ITEMS);
            host.emit(if n == 0 {
                Event::ItemAppended {
                    session_id,
                    index,
                    item,
                }
            } else {
                Event::ItemUpdated {
                    session_id,
                    index,
                    item,
                }
            });
        }
        rt.frame(FRAME);
        let all = rt.elements();
        let of = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key));
        if of("to-latest").is_some() {
            seen.push(n);
        }
        tops.push(of(&format!("item-{}", ITEMS - 1)).map(|e| e.rect[1]));
    }
    assert!(
        seen.is_empty(),
        "the way to the end came and went: {seen:?}"
    );
    // What was above only goes up.
    let tops: Vec<f32> = tops.into_iter().flatten().collect();
    let down: Vec<_> = tops.windows(2).filter(|w| w[1] > w[0] + 0.5).collect();
    assert!(down.is_empty(), "it went back down: {down:?}");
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
    let about = "Comentários e atividade";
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
    near("sidebar, after the projects", x, GCOL_W);
    assert_eq!([y, h], [0.0, 800.0]);
    let bar = rect(&rt, "bar");
    near("bar starts after the sidebar", bar[0], GCOL_W + SIDEBAR_W);
    near("bar", bar[3], BAR_H);
    let toggle = rect(&rt, "sidebar-toggle");
    // A Mac has the window's own buttons over the column of the projects; anywhere else this one is there.
    let first = if cfg!(target_os = "macos") {
        BAR_LEFT.max(GCOL_W + SP_2)
    } else {
        (GCOL_W - GLYPH_LG) / 2.0
    };
    near("first button", toggle[0], first);
    near("button, wide", toggle[2], GLYPH_LG);
    near("button, high", toggle[3], GLYPH_LG);
    near("button, middle", toggle[1] + toggle[3] / 2.0, BAR_H / 2.0);
    let search = rect(&rt, "search");
    near("search, high", search[3], ROW_MAIN);
    near("search, top", search[1], BAR_H + SP_2);
    near("search, left", search[0], GCOL_W + SP_2);
    let (project, agent) = (
        rect(&rt, "project-/exemplo/proj-a"),
        rect(&rt, "session-s6"),
    );
    let (first, second) = (rect(&rt, "session-s0"), rect(&rt, "session-s1"));
    near("row, left", first[0], GCOL_W + SP_2);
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
    // The list gives the same key to what holds the row and the space above it.
    let all = rt.elements().into_iter();
    let section = all
        .filter(|e| e.role == "treeitem")
        .find(|e| e.key.as_deref() == Some("section-pinned"));
    near("section, high", section.unwrap().rect[3], SECTION_H);
    let drawn = |row: [f32; 4], size: f32| {
        let inside = |r: &[f32; 4]| r[1] >= row[1] && r[1] + r[3] <= row[1] + row[3];
        let all = rt.elements().into_iter().map(|e| e.rect);
        all.filter(inside)
            .filter(|r| r[0] >= GCOL_W)
            .find(|r| (r[2] - size).abs() < 0.1 && (r[3] - size).abs() < 0.1)
            .unwrap_or_else(|| panic!("nothing of {size} in {row:?}"))
    };
    let mark = drawn(first, GLYPH);
    let slot = GCOL_W + SP_2 + PAD_SESSION + (GLYPH_MD - GLYPH) / 2.0;
    near("engine, left", mark[0], slot);
    let more = rect(&rt, "more");
    near("account, high", more[3], FOOTER_ROW_H);
    near(
        "account, middle",
        more[1] + more[3] / 2.0,
        800.0 - BAR_H / 2.0,
    );
    near("face, left", drawn(more, FACE)[0], more[0] + SP_2);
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
