//! Exits (card #633): what is leaving the screen, and the one timer that lets it go.
//!
//! The wait is a deadline from `moe_ui::exit` (the motion module's exit duration), armed as one timer on the executor: nothing
//! renders while it waits, and with nothing leaving there is no timer at all.

use std::time::{Duration, Instant};

use gpui::Context;

use super::Moe;

/// The timer that wakes the shell at the earliest exit deadline.
#[derive(Default)]
pub struct ExitWake {
    at: Option<Instant>,
    _task: Option<gpui::Task<()>>,
}

impl Moe {
    /// The earliest moment something that is leaving should be let go.
    fn next_exit_deadline(&self) -> Option<Instant> {
        [self.toasts.next_exit()].into_iter().flatten().min()
    }

    #[cfg(test)]
    pub(crate) fn exit_wake_idle(&self) -> bool {
        self.exit_wake.at.is_none()
    }

    /// Lets go of everything whose exit is over; true when anything went.
    pub(crate) fn sweep_exits(&mut self, now: Instant) -> bool {
        self.toasts.sweep(now)
    }

    /// Arms (or re-arms) the one timer for the earliest deadline; cancels it when nothing leaves.
    pub(crate) fn arm_exit_wake(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.next_exit_deadline() else {
            self.exit_wake = ExitWake::default();
            return;
        };
        if self.exit_wake.at == Some(at) {
            return;
        }
        let wait = at.saturating_duration_since(cx.background_executor().now()) + Duration::from_millis(1);
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| {
                this.exit_wake = ExitWake::default();
                let now = cx.background_executor().now();
                this.sweep_exits(now);
                this.arm_exit_wake(cx);
                cx.notify();
            })
            .ok();
        });
        self.exit_wake = ExitWake { at: Some(at), _task: Some(task) };
    }
}
