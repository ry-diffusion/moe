//! What floats over the conversation (ADR 0176): the words pass under it, their end stops above it, and with "Reduce transparency" it is solid.
//! That the words on it are readable over anything is worked out in `moe-kit` (`floating.rs`).

use moe_kit::{SP_5, WINDOW, WINDOW_MIN};
use moe_proto::{Command, Preference};
use moe_rune::app::{State, app};
use moe_rune::fixture::{ITEMS, Scenario, TestHost, window};
use moe_rune::settings::form;
use rune::{ElementInfo, Env, Key, KeyEvent, Runtime};

const FRAME: f64 = 1.0 / 60.0;

fn run(rt: &mut Runtime<State>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn opened(scenario: Scenario, session: &str, size: (f32, f32), dark: bool) -> Runtime<State> {
    let state = window(vec![TestHost::new(scenario).named("Exemplo")]);
    let mut rt = app(state).headless_runtime(size, Env::new(dark, 1.0));
    run(&mut rt, 0.1);
    rt.click(&format!("session-{session}"));
    run(&mut rt, 1.0);
    rt
}

fn part(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    let all = rt.elements();
    all.into_iter().find(|e| e.key.as_deref() == Some(key))
}

#[track_caller]
fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    part(rt, key).unwrap_or_else(|| panic!("no {key}")).rect
}

fn low(r: [f32; 4]) -> f32 {
    r[1] + r[3]
}

/// Between the last row and what floats.
fn gap(rt: &Runtime<State>) -> f32 {
    rect(rt, "over-talk")[1] - low(rect(rt, &format!("item-{}", ITEMS - 1)))
}

/// Away from the end, with the pointer over the words.
fn leave(rt: &mut Runtime<State>) {
    let [x, y, w, _] = rect(rt, "talk-s0");
    rt.wheel(x + w / 2.0, y + 100.0, 1500.0);
    run(rt, 1.5);
}

#[test]
fn the_words_pass_under_the_box_and_end_right_above_it() {
    for (size, dark) in [
        (WINDOW, false),
        (WINDOW, true),
        (WINDOW_MIN, false),
        (WINDOW_MIN, true),
    ] {
        let at = format!("{size:?}, dark {dark}");
        let mut rt = opened(Scenario::Ready, "s0", size, dark);
        let (talk, over) = (rect(&rt, "talk-s0"), rect(&rt, "over-talk"));
        assert!((low(talk) - low(over)).abs() < 0.5, "{at}: not under it");
        // Nothing is kept free for a button that is not there.
        assert!((-0.5..SP_5).contains(&gap(&rt)), "{at}: {}", gap(&rt));
        leave(&mut rt);
        let (go, frame) = (rect(&rt, "floating"), rect(&rt, "composer"));
        assert!(low(go) <= frame[1], "{at}: {go:?} {frame:?}");
        assert_eq!(rect(&rt, "over-talk"), over, "{at}: the button takes room");
        let under = |r: [f32; 4]| {
            let rows = rt.elements().into_iter().filter(|e| {
                let row = e.key.as_deref().is_some_and(|k| k.starts_with("item-"));
                row && e.rect[1] < low(r) && low(e.rect) > r[1]
            });
            rows.count()
        };
        assert!(under(go) > 0 && under(frame) > 0, "{at}");
        for key in ["floating", "composer"] {
            let e = part(&rt, key).unwrap();
            assert!(e.backdrop_blur > 0.0 && e.fill.a < 1.0, "{at}: {key}");
        }
    }
}

/// The box of this style has a colour of its own, which must not make it solid.
#[test]
fn the_box_blurs_in_the_antigravity_style_too() {
    for (size, dark) in [(WINDOW, false), (WINDOW_MIN, true)] {
        let mut rt = opened(Scenario::Ready, "s0", size, dark);
        let style = Preference::ChatStyle("antigravity".into());
        rt.update(|s, tx| form::write(s, tx.clock(), Command::SetPreference { preference: style }));
        run(&mut rt, 4.0);
        let at = format!("{size:?}, dark {dark}");
        assert!((-0.5..SP_5).contains(&gap(&rt)), "{at}: {}", gap(&rt));
        leave(&mut rt);
        let glass = |rt: &Runtime<State>| {
            ["composer", "floating"].map(|key| {
                let e = part(rt, key).unwrap_or_else(|| panic!("{at}: no {key}"));
                (e.backdrop_blur > 0.0, e.fill.a < 1.0)
            })
        };
        assert_eq!(glass(&rt), [(true, true); 2], "{at}");
        let fill = |rt: &Runtime<State>, key| part(rt, key).unwrap().fill;
        assert_ne!(fill(&rt, "composer"), fill(&rt, "floating"), "{at}");
        rt.set_system_reduced_transparency(true);
        run(&mut rt, 1.0);
        assert_eq!(glass(&rt), [(false, false); 2], "{at}");
    }
}

#[test]
fn the_end_stays_above_the_box_in_every_frame_while_it_grows_and_shrinks() {
    let mut rt = opened(Scenario::Ready, "s0", WINDOW, false);
    let was = gap(&rt);
    rt.click("composer-text-s0");
    let held = |rt: &mut Runtime<State>, what: &str| {
        for n in 0..40 {
            rt.frame(FRAME);
            assert!(gap(rt) > -0.5, "{what}, frame {n}: {}", gap(rt));
            assert!(part(rt, "floating").is_none(), "{what}, frame {n}");
        }
        assert!((gap(rt) - was).abs() < 1.0, "{what}: {} {was}", gap(rt));
    };
    rt.key(KeyEvent::from(Key::Text("uma\nduas\ntrês\nquatro".into())));
    held(&mut rt, "it grew");
    rt.update(|s, _| s.model.draft_mut().unwrap().text.replace_text(""));
    held(&mut rt, "it shrank");
}

#[test]
fn what_is_read_stays_where_it_is_while_the_box_grows_and_a_wheel_over_the_box_scrolls_it() {
    let mut rt = opened(Scenario::Ready, "s0", WINDOW, true);
    leave(&mut rt);
    let rows = |rt: &Runtime<State>| -> Vec<(String, [f32; 4])> {
        let all = rt.elements().into_iter();
        let rows = all.filter_map(|e| Some((e.key.filter(|k| k.starts_with("item-"))?, e.rect)));
        rows.collect()
    };
    let was = rows(&rt);
    rt.update(|s, _| {
        let text = &mut s.model.draft_mut().unwrap().text;
        text.replace_text("uma\nduas\ntrês");
    });
    run(&mut rt, 1.0);
    let now = rows(&rt);
    let same = was.iter().filter(|r| now.contains(r)).count();
    assert!(same > 2 && same + 2 >= was.len(), "{was:?}\n{now:?}");
    let [x, y, w, h] = rect(&rt, "composer-send");
    rt.wheel(x + w / 2.0, y + h / 2.0, 300.0);
    run(&mut rt, 1.0);
    assert_ne!(rows(&rt), now, "the wheel over the box did nothing");
}

#[test]
fn with_reduce_transparency_all_of_it_is_solid() {
    let mut rt = opened(Scenario::Ready, "s0", WINDOW, true);
    leave(&mut rt);
    // With the pointer: `Runtime::click` lands every motion first, and that alone takes the conversation back to its end.
    let [x, y, w, h] = rect(&rt, "composer-mode");
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    run(&mut rt, 1.0);
    let keys = ["composer", "floating", "mode-menu"];
    let glass = |rt: &Runtime<State>| {
        keys.map(|key| {
            let e = part(rt, key).unwrap_or_else(|| panic!("no {key}"));
            (e.backdrop_blur > 0.0, e.fill.a < 1.0)
        })
    };
    assert_eq!(glass(&rt), [(true, true); 3]);
    rt.set_system_reduced_transparency(true);
    run(&mut rt, 1.0);
    assert_eq!(glass(&rt), [(false, false); 3]);
}

#[test]
fn the_button_of_the_plugins_is_in_the_row_under_the_box_while_it_fits() {
    let at = |size| {
        let rt = opened(Scenario::Beside, "s0", size, false);
        let middle = |key| rect(&rt, key)[1] + rect(&rt, key)[3] / 2.0;
        let (folder, plugins) = (middle("composer-folder"), middle("composer-plugins"));
        assert!((middle("composer-model") - folder).abs() < 1.0);
        plugins - folder
    };
    assert!(at(WINDOW).abs() < 1.0, "{}", at(WINDOW));
    let narrow = at(WINDOW_MIN);
    assert!(narrow.abs() < 1.0 || narrow > 10.0, "{narrow}");
}

/// The graphics card's time and the processor's for a frame of a long conversation that scrolls at 120 Hz, at 2x, solid and blurred in turns.
/// `cargo nextest run --release -p moe-rune --run-ignored only -E 'test(measure_the_frame)' --no-capture`, on a machine with a card.
#[test]
#[ignore = "a measurement, not a check"]
fn measure_the_frame_with_and_without_blur() {
    use moe_kit::floating::Glass;
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
    use rune::wgpu::PollType;
    use std::time::Instant;

    const FRAMES: usize = 24;
    let ms = |from: Instant| from.elapsed().as_secs_f64() * 1000.0;
    let Some(gpu) = Gpu::test_headless() else {
        return;
    };
    println!("{}", gpu.adapter.get_info().name);
    for size in [WINDOW, (2560.0, 1440.0)] {
        let pixels = ((size.0 * 2.0) as u32, (size.1 * 2.0) as u32);
        let target = Offscreen::new(&gpu.device, pixels.0, pixels.1);
        let mut sides = [Glass::Solid, Glass::Frosted].map(|glass| {
            let mut state = window(vec![TestHost::new(Scenario::Ready).named("Exemplo")]);
            state.glass = glass;
            let mut rt = app(state).headless_runtime(size, Env::new(true, 2.0));
            run(&mut rt, 0.1);
            rt.click("session-s0");
            run(&mut rt, 1.0);
            leave(&mut rt);
            let renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
            (glass, rt, renderer, Vec::new(), Vec::new())
        });
        for round in 0..14 {
            for (_, rt, renderer, card, processor) in &mut sides {
                let [x, y, w, _] = rect(rt, "talk-s0");
                let mut commands = gpu.device.create_command_encoder(&Default::default());
                let from = Instant::now();
                for _ in 0..FRAMES {
                    let by = if round % 2 == 0 { 8.0 } else { -8.0 };
                    rt.wheel(x + w / 2.0, y + 100.0, by);
                    rt.frame(1.0 / 120.0);
                    let (atlas, all) = (&mut rt.text.atlas, &rt.instances);
                    renderer.prepare(&gpu.device, &gpu.queue, atlas, all, pixels);
                    renderer.draw(&mut commands, &target.view, [1.0; 4]);
                }
                let commands = commands.finish();
                let worked = ms(from) / FRAMES as f64;
                gpu.device.poll(PollType::wait_indefinitely()).unwrap();
                let from = Instant::now();
                gpu.queue.submit([commands]);
                gpu.device.poll(PollType::wait_indefinitely()).unwrap();
                if round > 1 {
                    card.push(ms(from) / FRAMES as f64);
                    processor.push(worked);
                }
            }
        }
        for (glass, _, _, mut card, mut processor) in sides {
            let middle = |all: &mut Vec<f64>| {
                all.sort_by(f64::total_cmp);
                (all[all.len() / 2], all[all.len() - 1])
            };
            let (card, processor) = (middle(&mut card), middle(&mut processor));
            println!(
                "{size:?} {glass:?}: card {card:.3?} ms, processor {processor:.3?} ms (middle, worst)"
            );
        }
    }
}
