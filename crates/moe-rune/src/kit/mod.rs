//! The values and parts of the new interface. Stage 1 moves this folder into the crate `moe-kit` (ADR 0135 item 4), so it already keeps that
//! crate's rules: it knows no Host and no app state, and a colour, a measure or a spring is written here and nowhere else.

pub mod button;
pub mod floating;
pub mod lens;
pub mod menu;
pub mod motion;

use rune_kit::Kit;

pub const SIDEBAR_W: f32 = 280.0;
pub const SESSION_H: f32 = 52.0;
/// A guess for a row not measured yet; Rune corrects it when the row is laid out.
pub const MESSAGE_H: f32 = 72.0;
pub const TALK_W: f32 = 720.0;
pub const PAD: f32 = 16.0;
pub const GAP: f32 = 8.0;
pub const LINE: f32 = 1.0;

/// `rune-kit`'s neutral values with Moe's springs. Today's colours are ported in stage 1.
pub fn kit(dark: bool) -> Kit {
    let mut k = Kit::neutral(dark);
    k.motion.control = motion::move_fast();
    k.motion.overlay = motion::move_base();
    k.motion.disclosure = motion::move_base();
    k.motion = k
        .motion
        .press_motion(motion::move_fast(), motion::move_fast());
    k
}
