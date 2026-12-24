//! The new interface over made-up data. `--list-scenes` names the states; Rune's headless flags (`--scene`, `--tree`, `--snap`, `--script`) work too.
//! `MOE_RUNE_LENS=1` draws the floating surface as glass, to measure it.

use moe_rune::app::app;
use moe_rune::fixture::{Scenario, state};

fn main() {
    let mut state = state(Scenario::Ready);
    state.lens = std::env::var_os("MOE_RUNE_LENS").is_some();
    app(state).run();
}
