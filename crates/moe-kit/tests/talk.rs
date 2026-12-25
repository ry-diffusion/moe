//! The line of something done to a card, in a wide and in a narrow conversation.

use moe_kit::icons;
use moe_kit::motion::Moves;
use moe_kit::talk::{Done, chip, done_line, ink_icon};
use rune::{AppSpec, Cx, El, Env, Runtime, col};

fn view(wide: &f32, _: &mut Cx<f32>) -> El {
    let k = &moe_kit::kit(false, Moves::default());
    let ink = k.c.text_muted;
    let state = |name: &'static str| chip(k, name.to_string(), ink).key(name);
    let done = Done {
        icon: ink_icon(&icons::LIST_CHECKS, ink),
        headline: "Card movido".into(),
        live: false,
        failed: false,
        title: Some("um título bem comprido ".repeat(12)),
        chips: vec![state("Em construção"), state("Pronto pra integrar")],
        leads: false,
    };
    // The root is always as wide as the window.
    let line = done_line(k, "line".into(), done).w_full();
    col().child(col().w(*wide).child(line))
}

/// Where the two chips are, `[x, y, w, h]`.
fn chips(wide: f32) -> [[f32; 4]; 2] {
    let spec = AppSpec::without_init("talk", (900.0, 300.0), view).with_state(wide);
    let mut rt: Runtime<f32> = spec.headless_runtime((900.0, 300.0), Env::new(false, 1.0));
    rt.frame(0.0);
    let all = rt.elements();
    ["Em construção", "Pronto pra integrar"].map(|key| {
        let chip = all.iter().find(|e| e.key.as_deref() == Some(key));
        chip.unwrap().rect
    })
}

#[test]
fn the_title_of_a_card_gives_its_room_before_the_chips_take_a_second_line() {
    let [from, to] = chips(800.0);
    assert_eq!(from[1], to[1], "a long title broke the line of the chips");
    assert!(to[0] + to[2] <= 800.5, "{to:?}");

    let [from, to] = chips(300.0);
    assert!(to[1] > from[1], "{from:?} {to:?}");
    assert!(from[0] + from[2] <= 300.5 && to[0] + to[2] <= 300.5);
}
