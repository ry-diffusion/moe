//! The springs of `docs/research/rune-migration-plan.md`, given there as stiffness and damping ratio (the numbers of `m3-svelte`, Apache 2.0).
//! What bounces moves; a colour never bounces.

use rune::{Beat, El, LoopSpec, Sequence, Spring, SpringPair, Transition, Vec2};
use rune_kit::{Kit, KitExt};

use crate::values::{SP_2, SP_5};

/// The time a row says is looked at again this often.
pub const CLOCK_EVERY: f64 = 30.0;

/// The Appearance setting for motion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Feel {
    /// "Animado".
    #[default]
    Lively,
    /// "Discreto": the same springs, without the bounce.
    Discreet,
}

/// How this window moves. The parts read it from the [`Kit`], so nobody passes it around.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moves {
    pub feel: Feel,
    /// Reduce Motion. Rune by itself turns springs and entrances into a short fade; this is for what must vanish: ripple, wave, shine, shake.
    pub reduced: bool,
}

impl KitExt for Moves {
    fn derive(_: &Kit) -> Self {
        Self::default()
    }
}

pub fn moves(k: &Kit) -> Moves {
    *k.ext::<Moves>()
}

/// The same kit with nothing moving, for what waits on something that is said elsewhere.
pub fn still(k: &Kit) -> Kit {
    let mut k = k.clone();
    k.set_ext(Moves {
        reduced: true,
        ..moves(&k)
    });
    k
}

/// Unit mass: the angular frequency is the square root of the stiffness.
fn spring(stiffness: f32, damping_ratio: f32) -> Spring {
    Spring::from_omega_zeta(stiffness.sqrt(), damping_ratio)
}

impl Moves {
    fn moving(self, stiffness: f32, damping_ratio: f32) -> Spring {
        match self.feel {
            Feel::Lively => spring(stiffness, damping_ratio),
            Feel::Discreet => spring(stiffness, 1.0),
        }
    }

    /// `mover_rapido`: button, switch, tab, selection.
    pub fn fast(self) -> Spring {
        self.moving(800.0, 0.6)
    }

    /// `mover`: menu, card, panel.
    pub fn base(self) -> Spring {
        self.moving(380.0, 0.8)
    }

    /// One thing that becomes another over a large part of the window: what is read is there in a sixth of a second, and nothing bounces.
    pub fn swift(self) -> Spring {
        spring(1400.0, 1.0)
    }

    /// `mover_devagar`: a whole screen, a large window.
    pub fn slow(self) -> Spring {
        self.moving(200.0, 0.8)
    }
}

/// Whole seconds, such as the Host counts them, on the clock of the frames.
pub fn seconds(n: u32) -> f64 {
    f64::from(n)
}

/// `cor_rapida`: colour and transparency of small things.
pub fn colour_fast() -> Spring {
    spring(3800.0, 1.0)
}

/// `cor`.
pub fn colour_base() -> Spring {
    spring(1600.0, 1.0)
}

/// `cor_devagar`.
pub fn colour_slow() -> Spring {
    spring(800.0, 1.0)
}

/// Comes and goes with nothing but transparency.
pub fn fade() -> Transition {
    Transition::opacity().springs(SpringPair::new(colour_fast(), colour_fast()))
}

/// A page takes the place of another: it comes up a little, and the one that leaves only fades, so the eye goes to what is new.
pub fn page(k: &Kit, e: El) -> El {
    let comes = Transition::offset(0.0, SP_2).combined(Transition::opacity());
    let base = moves(k).base();
    let springs = SpringPair::new(base, colour_fast());
    e.transition(Transition::asymmetric(comes, Transition::opacity()).springs(springs))
}

/// A page that its line grows into: the line is its ground from the first frame, so the page itself has nothing to do.
pub fn opens(e: El) -> El {
    e.transition(Transition::asymmetric(Transition::none(), fade()))
}

/// What is read on that page comes when its title has arrived, or the title would fly over it.
pub fn follows(e: El) -> El {
    e.transition(fade()).enter_delay(0.08)
}

/// Something small that floats over a box and leads back to it: it comes up out of the box with a bounce, and goes back down with none.
pub fn rises(k: &Kit, e: El) -> El {
    let from = Transition::scale_anchor(0.8, Vec2::new(0.5, 1.0));
    let from = from.combined(Transition::offset(0.0, SP_5));
    let moves = moves(k);
    e.transition(from.springs(SpringPair::new(moves.fast(), moves.swift())))
}

/// Grows from `anchor` (a fraction of its own size, which may be outside it) and goes back there.
pub(crate) fn grow(k: &Kit, scale: f32, anchor: Vec2) -> Transition {
    let base = moves(k).base();
    Transition::scale_anchor(scale, anchor).springs(SpringPair::new(base, base))
}

/// Gives the overlay a `rune-kit` builder just put in the layer (its surface is the last thing it pushes) the plan's entrance.
/// `before` is the length of the layer before the builder ran.
pub(crate) fn grow_last(k: &Kit, layer: &mut Vec<El>, before: usize, anchor: Vec2) {
    if layer.len() > before
        && let Some(surface) = layer.pop()
    {
        let surface = crate::floating::popup(k, surface);
        layer.push(surface.transition(grow(k, 0.96, anchor)));
    }
}

const SHAKE: &[Beat] = &[
    Beat::new(0.0),
    Beat::new(0.06).translate(-6.0, 0.0),
    Beat::new(0.14).translate(5.0, 0.0),
    Beat::new(0.22).translate(-3.0, 0.0),
    Beat::new(0.30),
];

/// One short shake when an error shows up; still again after it, and not there at all with Reduce Motion.
pub(crate) fn shake(k: &Kit, e: El) -> El {
    if moves(k).reduced {
        e
    } else {
        e.looping(LoopSpec::sequence(Sequence::new(SHAKE).release()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The highest point of a 0 to 1 move, sampled every millisecond.
    fn peak(s: Spring) -> f32 {
        (0..2000)
            .map(|ms| s.sample(0.0, 0.0, 1.0, ms as f32 / 1000.0).0)
            .fold(0.0, f32::max)
    }

    #[test]
    fn what_moves_bounces_by_the_plans_amount_and_colour_never_does() {
        // The overshoot of a spring with damping ratio z is exp(-pi z / sqrt(1 - z^2)): the springs are the plan's, not lookalikes.
        let expected = |z: f32| 1.0 + (-std::f32::consts::PI * z / (1.0 - z * z).sqrt()).exp();
        let m = Moves::default();
        for (s, z) in [(m.fast(), 0.6), (m.base(), 0.8), (m.slow(), 0.8)] {
            assert!((peak(s) - expected(z)).abs() < 0.002, "{z}: {}", peak(s));
        }
        for s in [colour_fast(), colour_base(), colour_slow()] {
            assert!(peak(s) <= 1.0001, "{}", peak(s));
        }
    }

    #[test]
    fn discreet_arrives_without_passing_the_value() {
        let m = Moves {
            feel: Feel::Discreet,
            reduced: false,
        };
        for s in [m.fast(), m.base(), m.slow()] {
            assert!(peak(s) <= 1.0001 && peak(s) > 0.99, "{}", peak(s));
        }
    }
}
