//! The new interface over made-up data. `--list-scenes` names the states; Rune's headless flags (`--scene`, `--tree`, `--snap`, `--script`) work too.
//! `MOE_RUNE_GLASS=solid` or `lens` draws what floats with that surface instead of the blur, to measure it.

use moe_kit::check::hold;
use moe_kit::floating::Glass;
use moe_rune::app::{State, app};
use moe_rune::fixture::{Scenario, state};
use moe_rune::parts::part;
use rune::Runtime;

fn main() {
    let mut state = state(Scenario::Ready);
    match std::env::var("MOE_RUNE_GLASS").as_deref() {
        Ok("solid") => state.glass = Glass::Solid,
        Ok("lens") => state.glass = Glass::Lens,
        _ => {}
    }
    // Nobody works in this window, so what breaks a rule of the screen stops it, once it is still.
    let hold = |rt: &Runtime<State>| {
        if !rt.animating() {
            hold(rt, part, "the window of made-up data");
        }
    };
    app(state).on_frame_drawn(hold).run();
}
