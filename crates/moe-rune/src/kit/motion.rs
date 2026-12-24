//! The springs of `docs/research/rune-migration-plan.md`, given there as stiffness and damping ratio (the numbers of `m3-svelte`, Apache 2.0).
//! What bounces moves; a colour never bounces.

use rune::Spring;

/// Unit mass: the angular frequency is the square root of the stiffness.
fn spring(stiffness: f32, damping_ratio: f32) -> Spring {
    Spring::from_omega_zeta(stiffness.sqrt(), damping_ratio)
}

/// `mover_rapido`: button, switch, tab, selection.
pub fn move_fast() -> Spring {
    spring(800.0, 0.6)
}

/// `mover`: menu, card, panel.
pub fn move_base() -> Spring {
    spring(380.0, 0.8)
}

/// `cor_rapida`: colour and transparency of small things.
pub fn colour_fast() -> Spring {
    spring(3800.0, 1.0)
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
        assert!(
            (peak(move_fast()) - expected(0.6)).abs() < 0.002,
            "{}",
            peak(move_fast())
        );
        assert!(
            (peak(move_base()) - expected(0.8)).abs() < 0.002,
            "{}",
            peak(move_base())
        );
        assert!(peak(colour_fast()) <= 1.0001, "{}", peak(colour_fast()));
    }
}
