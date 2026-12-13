//! Registration and delivery for persistent GitHub waits. Pending polls never call an agent.

use gpui::Context;

use super::Moe;

impl Moe {
    pub(super) fn start_check_monitor(&self) {
        self.door_start_check_timer();
    }

    /// The poll interval elapsed: the Host probes the watches that are due (card #562); the window refreshes its list.
    pub(super) fn check_tick(&self, cx: &mut Context<Self>) {
        self.refresh_watchers(cx);
    }
}
