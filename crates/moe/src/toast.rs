//! Toasts drawn in the corner of the window. The model (`Toasts`, `route`) is `moe_ui::toast`.

use std::time::Instant;

use gpui::Context;
use moe_core::notice::{NoteOp, Notification, Progress};

pub use moe_ui::toast::*;

use crate::app::Moe;

impl Moe {
    /// The × of a toast: it leaves with its exit, then the sweep removes it.
    pub(crate) fn dismiss_toast(&mut self, plugin: &str, id: &str, cx: &mut Context<Self>) {
        let (now, reduce) = (cx.background_executor().now(), moe_ui::motion::Motion::reduce(cx));
        if self.toasts.leave(plugin, id, now, reduce) {
            self.arm_exit_wake(cx);
        }
        cx.notify();
    }

    /// Raises a toast from the app itself; button clicks route to `Moe::app_toast_action`.
    pub fn notify(&mut self, id: &str, n: Notification) {
        let now = self.boot_started.elapsed().as_millis() as u64;
        self.toasts.set(APP, id, n, now);
    }

    /// Applies plugin notification changes and expires old toasts; true when the stack changed.
    pub(crate) fn pump_toasts(&mut self, clock: Instant, reduce: bool) -> bool {
        let now = self.boot_started.elapsed().as_millis() as u64;
        let ops = self.take_plugin_notes();
        let mut changed = !ops.is_empty();
        for op in ops {
            match op {
                // A dismissal leaves with its exit (card #633); the sweep removes it.
                NoteOp::Dismiss { plugin, id } => {
                    self.toasts.leave(&plugin, &id, clock, reduce);
                }
                op @ NoteOp::Set { .. } => self.toasts.apply(op, now),
            }
        }
        // A queued write that failed: the cache shows the new value, so tell the user it is not on disk.
        for (what, error) in moe_host::store::take_failed_writes() {
            let body = self.i18n.ta("write-failed-body", &[("what", what.into()), ("error", error.as_str().into())]);
            let n = Notification { title: self.i18n.t("write-failed"), body: Some(body), color: moe_core::notice::Color::Red, progress: Progress::None, sticky: true, buttons: vec![] };
            self.notify(&format!("write-failed-{what}"), n);
            changed = true;
        }
        // The title bar's "Slow I/O" indicator (card #302) reads iostats on this tick; repaint when it flips.
        let slow = self.io_warning && moe_host::iostats::slow_io();
        if slow != self.io_slow {
            self.io_slow = slow;
            changed = true;
        }
        let changed = self.toasts.expire_leaving(now, clock, reduce) || changed;
        self.tell_notices();
        changed
    }

    /// Tells the Host what is on screen when it changed, so its clients list the same notices (card #1124).
    fn tell_notices(&mut self) {
        let shown = self.toasts.shown();
        if shown != self.notices_told {
            self.notices_told.clone_from(&shown);
            self.hpost("notices_shown", move |host| host.notices_shown(shown));
        }
    }
}
