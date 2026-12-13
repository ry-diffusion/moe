//! The shell side of the automatic continue after a transient turn failure (card #458, #508). The decisions, the timer, the
//! reachability probe and the booking all run on the Host's actor (`moe_host::retry_host`); this file only posts the turn end and,
//! (card #563) the Host also sends the continue and the notice itself, so the daemon does the same.

use gpui::Context;
use moe_host::retry_host::now_secs;

use super::Moe;

impl Moe {

    /// Asks the Host to send the continues that are due (the minute tick calls it). Never waits.
    pub fn retry_tick(&mut self, _cx: &mut Context<Self>) {
        self.door_retry_tick(now_secs());
    }
}
