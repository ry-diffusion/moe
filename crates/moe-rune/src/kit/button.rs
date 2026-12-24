//! `rune-kit`'s button with the plan's press: it shrinks a little and its corners get straighter, and both spring back on release.

use rune::El;
use rune_kit::{Button, Kit};

use super::motion;

pub const ROUND: f32 = 14.0;
pub const PRESSED: f32 = 6.0;
const SHRINK: f32 = 0.96;

/// `pressed` is the caller's, told by `El::on_pressing_change` on what this returns. Rune has press tracks for scale and colour but none for the
/// corner radius, so the corners need one commit at each end of the press.
pub fn button(k: &Kit, b: Button, pressed: bool) -> El {
    b.build(k)
        .radius(if pressed { PRESSED } else { ROUND })
        .motion(motion::move_fast())
        .press_scale(SHRINK)
}
