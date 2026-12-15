//! Main-thread stall detector: a guard that logs a warning when the step it covers takes
//! longer than 100 ms (a frame is 16 ms; beyond this the window visibly hangs).

use crate::time::Instant;
use std::time::Duration;

const LIMIT: Duration = Duration::from_millis(100);

pub struct Slow(&'static str, Instant);

/// `let _g = slow::guard("save");` — the warning names the step when the scope ends slowly.
pub fn guard(step: &'static str) -> Slow {
    Slow(step, Instant::now())
}

impl Drop for Slow {
    fn drop(&mut self) {
        let took = self.1.elapsed();
        if took > LIMIT {
            tracing::warn!(step = self.0, ms = took.as_millis() as u64, "slow step on the main thread");
        }
    }
}
