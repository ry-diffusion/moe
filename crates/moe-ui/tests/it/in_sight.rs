//! The style "moe" (MOE-1556): each step is in sight in a box of its own, a command is seen running, and a step never
//! says more than what is known of it.

use moe_core::{Tool, ToolStatus};
use moe_kit::check::broken;
use moe_proto::{Command, Event, Item, Preference, SessionStatus};
use moe_ui::app::{State, app};
use moe_ui::fixture::{ITEMS, Scenario, TestHost, session, tool, transcript, window as state_of};
use moe_ui::settings::form;
use rune::{Env, Key, KeyEvent, Runtime};

const FRAME: f64 = 1.0 / 60.0;
/// The places of [`Scenario::InSight`].
const READ: usize = 3;
const WROTE: usize = 5;
const BUILD: usize = 8;

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn style(rt: &mut Runtime<State>, name: &str) {
    let preference = Preference::ChatStyle(name.into());
    rt.update(|s, tx| form::write(s, tx.clock(), Command::SetPreference { preference }));
    run(rt, 1.0);
}

fn opened(host: &TestHost, size: (f32, f32)) -> Runtime<State> {
    let mut state = state_of(vec![host.named("Exemplo")]);
    state.model.page = ITEMS;
    let mut rt = app(state).headless_runtime(size, Env::new(false, 1.0));
    run(&mut rt, 0.1);
    rt.click("session-s0");
    run(&mut rt, 1.0);
    rt
}

/// Tall enough for all of it.
fn whole(host: &TestHost) -> Runtime<State> {
    let mut rt = opened(host, (1200.0, 4000.0));
    style(&mut rt, "moe");
    rt
}

fn dump(rt: &Runtime<State>) -> String {
    let one = |e: &rune::ElementInfo| format!("{:?} {:?} {:?}\n", e.key, e.label, e.text);
    rt.elements().iter().map(one).collect()
}

fn says(rt: &Runtime<State>, what: &str) -> bool {
    dump(rt).contains(what)
}

/// The keys of what is drawn that begin with this, from the top.
fn keys(rt: &Runtime<State>, start: &str) -> Vec<String> {
    let all = rt.elements().into_iter().filter_map(|e| e.key);
    all.filter(|k| k.starts_with(start)).collect()
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    let all = rt.elements();
    let found = all.iter().find(|e| e.key.as_deref() == Some(key));
    found
        .unwrap_or_else(|| panic!("no {key}:\n{}", dump(rt)))
        .rect
}

fn high(rt: &Runtime<State>, at: usize) -> f32 {
    rect(rt, &format!("item-{at}"))[3]
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let [x, y, w, h] = rect(rt, key);
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    run(rt, 0.5);
}

/// The command at [`BUILD`] says so many lines, in this state.
fn build_says(host: &TestHost, lines: usize, status: ToolStatus) {
    let output = (1..=lines).map(|n| format!("linha {n}\n")).collect();
    let tool = Tool {
        command: Some("cargo build".into()),
        output,
        ..tool("s2/1", "execute", "cargo build", status)
    };
    host.emit(Event::ItemUpdated {
        session_id: "s0".into(),
        index: BUILD,
        item: Item::Tool(tool),
    });
}

#[test]
fn each_step_has_a_row_and_the_usual_style_comes_back_as_it_was() {
    // One that ended: no clock changes what it says.
    let host = TestHost::new(Scenario::InSightEnded);
    let mut rt = opened(&host, (1200.0, 4000.0));
    // The conversation with the place of each thing.
    let drawn = |rt: &Runtime<State>| {
        let talk = rt.elements().into_iter();
        let talk = talk.filter(|e| e.path.contains("rows-s0"));
        talk.map(|e| format!("{:?} {:?} {:?} {:?}", e.key, e.label, e.text, e.rect))
            .collect::<Vec<_>>()
    };
    let before = drawn(&rt);
    assert!(
        !keys(&rt, "steps-").is_empty(),
        "the usual style folds them"
    );
    style(&mut rt, "moe");
    assert_eq!(keys(&rt, "steps-"), [""; 0], "a step is folded with others");
    let tools = [
        "tool-2", "tool-3", "tool-4", "tool-5", "tool-6", "tool-8", "tool-9", "tool-10",
    ];
    assert_eq!(keys(&rt, "tool-"), tools);
    for what in [
        "src/loja.rs:1-6",
        "6 linhas",
        "3 em 2 arquivos",
        "+23",
        "linhas",
    ] {
        assert!(says(&rt, what), "{what} missing:\n{}", dump(&rt));
    }
    // One that no version knows, and the usual one.
    for usual in ["do-futuro", "claude"] {
        style(&mut rt, usual);
        assert_eq!(drawn(&rt), before, "{usual}");
    }
}

#[test]
fn a_command_keeps_its_room_while_it_runs_and_folds_only_after_a_rest() {
    let host = TestHost::new(Scenario::InSight);
    let mut rt = whole(&host);
    build_says(&host, 0, ToolStatus::Running);
    run(&mut rt, 0.5);
    let room = high(&rt, BUILD);
    for lines in [1, 4, 30, 400] {
        build_says(&host, lines, ToolStatus::Running);
        run(&mut rt, 0.5);
        assert_eq!(high(&rt, BUILD), room, "it jumped at {lines} lines");
        assert!(
            says(&rt, &format!("linha {lines}\"")),
            "the last line is not there"
        );
    }
    build_says(&host, 400, ToolStatus::Done);
    run(&mut rt, 2.0);
    assert_eq!(
        high(&rt, BUILD),
        room,
        "it folded under the eyes of who reads it"
    );
    assert!(says(&rt, "400 linhas"));
    run(&mut rt, 8.0);
    assert!(high(&rt, BUILD) < room, "it never folded");
    for line in ["linha 398", "linha 400"] {
        assert!(says(&rt, line), "it folded to less than its last lines");
    }
}

#[test]
fn a_step_that_lost_its_agent_says_neither_that_it_runs_nor_that_it_ended() {
    let host = TestHost::new(Scenario::InSight);
    let mut rt = whole(&host);
    assert!(says(&rt, "Executando") && !says(&rt, "Sem resposta"));
    let mut gone = session(0);
    gone.status = SessionStatus::Idle;
    host.change(gone);
    run(&mut rt, 1.0);
    assert!(says(&rt, "Sem resposta"), "{}", dump(&rt));
    for lie in ["Executando", "Executou cargo", "Aguardando o resultado"] {
        assert!(!says(&rt, lie), "{lie}: {}", dump(&rt));
    }
}

/// MOE-1561.
#[test]
fn a_step_the_person_stopped_says_so_in_every_style_and_not_that_it_failed() {
    let host = TestHost::new(Scenario::InSightEnded);
    let mut rt = whole(&host);
    let output = "linha 1\n".into();
    for (status, said, caption) in [
        (ToolStatus::Failed, "Interrompido", "1 interrompido"),
        (ToolStatus::Done, "Sem resposta", "1 sem resposta"),
    ] {
        let tool = Tool {
            command: Some("cargo build".into()),
            output: String::clone(&output),
            cut: true,
            ..tool("s2/1", "execute", "cargo build", status)
        };
        host.emit(Event::ItemUpdated {
            session_id: "s0".into(),
            index: BUILD,
            item: Item::Tool(tool),
        });
        for name in ["moe", "claude", "antigravity"] {
            style(&mut rt, name);
            let told = match name {
                "moe" => said,
                // The steps are folded in one line, which counts it.
                _ => caption,
            };
            assert!(says(&rt, told), "{name}: {told}\n{}", dump(&rt));
            for lie in ["Falha ao executar", "Falhou", "com falha"] {
                assert!(!says(&rt, lie), "{name}: {lie}\n{}", dump(&rt));
            }
        }
    }
}

/// What the agent was told was shown, and not the terminal (2027-01-01).
#[test]
fn a_step_that_typed_in_the_terminal_shows_its_tab_as_it_goes_and_leads_to_it() {
    let host = TestHost::new(Scenario::InSightTyped);
    let mut rt = whole(&host);
    assert!(says(&rt, "No terminal") && says(&rt, "npm run dev"));
    assert!(says(&rt, "servidor pronto em 212 ms"), "{}", dump(&rt));
    assert!(!says(&rt, "tab_id"), "{}", dump(&rt));
    let room = high(&rt, 2);
    host.says("t1", "GET / 200");
    run(&mut rt, 2.5);
    assert!(says(&rt, "GET / 200"), "{}", dump(&rt));
    assert_eq!(high(&rt, 2), room, "it jumped");
    press(&mut rt, "term-open-2");
    run(&mut rt, 1.0);
    assert!(!keys(&rt, "term-tab-t1").is_empty(), "{}", dump(&rt));
}

#[test]
fn a_line_with_no_blank_stays_in_its_box() {
    let host = TestHost::new(Scenario::InSightTyped);
    let rt = whole(&host);
    let [x, _, w, _] = rect(&rt, "item-1");
    let long = rt.elements().into_iter();
    let long: Vec<_> = long
        .filter(|e| e.text.as_deref().is_some_and(|t| t.contains("a1b2c3d4e5")))
        .collect();
    assert!(!long.is_empty());
    for e in long {
        assert!(e.rect[0] + e.rect[2] <= x + w + 0.5, "{:?}", e.rect);
        assert!(e.rect[3] > 30.0, "it is cut, not wrapped: {:?}", e.rect);
        let first = rect(&rt, "item-1")[1];
        assert!(
            e.rect[1] - first < 50.0,
            "its first row is empty: {:?}",
            e.rect
        );
    }
}

#[test]
fn the_wheel_over_a_terminal_moves_the_conversation_and_the_box_still_writes() {
    let host = TestHost::new(Scenario::InSight);
    let mut rt = opened(&host, (1200.0, 700.0));
    style(&mut rt, "moe");
    let [x, y, w, h] = rect(&rt, &format!("item-{BUILD}"));
    rt.wheel(x + w / 2.0, y + h - 30.0, 200.0);
    run(&mut rt, 1.5);
    let moved = rect(&rt, &format!("item-{BUILD}"))[1] - y;
    assert!(moved.abs() > 100.0, "the terminal kept the wheel: {moved}");
    rt.click("composer-text-s0");
    rt.key(KeyEvent::from(Key::Text("segue".into())));
    run(&mut rt, 0.5);
    assert!(says(&rt, "segue"), "{}", dump(&rt));
}

#[test]
fn the_rest_of_the_code_comes_with_a_press_and_so_does_what_was_read() {
    let host = TestHost::new(Scenario::InSight);
    let mut rt = whole(&host);
    assert!(!says(&rt, "longe_custa_o_dobro"));
    press(&mut rt, &format!("more-{WROTE}"));
    assert!(says(&rt, "longe_custa_o_dobro"), "{}", dump(&rt));
    press(&mut rt, &format!("more-{WROTE}"));
    assert!(!says(&rt, "longe_custa_o_dobro"));
    assert!(!says(&rt, "use std::io;"));
    press(&mut rt, &format!("tool-{READ}"));
    assert!(says(&rt, "use std::io;"), "{}", dump(&rt));
}

/// What a frame costs in each style, over a long conversation full of steps.
/// `cargo nextest run -p moe-ui --run-ignored only -E 'test(measure_the_styles)' --no-capture`
#[test]
#[ignore = "a measurement, not a check"]
fn measure_the_styles() {
    let host = TestHost::new(Scenario::InSightEnded);
    let mut rt = opened(&host, (1200.0, 800.0));
    let turn = transcript(Scenario::InSightEnded);
    for (n, item) in turn.iter().cycle().take(turn.len() * 150).enumerate() {
        host.emit(Event::ItemAppended {
            session_id: "s0".into(),
            index: turn.len() + n,
            item: item.clone(),
        });
    }
    run(&mut rt, 2.0);
    for name in ["claude", "moe"].repeat(3) {
        style(&mut rt, name);
        run(&mut rt, 1.0);
        let [x, y, w, h] = rect(&rt, "talk-s0");
        let mut frames = Vec::new();
        for n in 0..240 {
            let by = if n < 120 { 90.0 } else { -90.0 };
            rt.wheel(x + w / 2.0, y + h / 2.0, by);
            let since = std::time::Instant::now();
            rt.frame(FRAME);
            frames.push(since.elapsed().as_secs_f64() * 1000.0);
        }
        rt.click("composer-text-s0");
        let since = std::time::Instant::now();
        for _ in 0..40 {
            rt.key(KeyEvent::from(Key::Text("a".into())));
            rt.frame(FRAME);
        }
        let letter = since.elapsed().as_secs_f64() * 1000.0 / 40.0;
        frames.sort_by(f64::total_cmp);
        let at = |part: usize| frames[frames.len() * part / 100];
        println!(
            "{name}: scrolling {:.1} ms in the middle, {:.1} at 95%; a letter {letter:.1} ms",
            at(50),
            at(95)
        );
    }
}

/// Every step open, as wide as the smallest window, a middle and a usual one, and high enough to press them all: nothing cut, nothing out of sight, each part with its name.
#[test]
fn the_open_steps_keep_the_rules_of_every_screen() {
    for (size, scenario) in [
        ((moe_kit::WINDOW_MIN.0, 6000.0), Scenario::InSight),
        ((1000.0, 6000.0), Scenario::InSightFailed),
        ((1200.0, 4000.0), Scenario::InSightFailed),
        ((1200.0, 4000.0), Scenario::Steps),
    ] {
        let mut rt = opened(&TestHost::new(scenario), size);
        style(&mut rt, "moe");
        for key in keys(&rt, "tool-") {
            rt.click(&key);
            run(&mut rt, 0.3);
        }
        run(&mut rt, 1.0);
        let found = broken(&rt, moe_ui::parts::part);
        assert!(found.is_empty(), "{size:?} {scenario:?}: {found:#?}");
    }
}
