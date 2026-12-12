//! Registration and delivery for persistent GitHub waits. Pending polls never call an agent.

use gpui::Context;

use super::Moe;
use moe_host::check_watches::CheckDelivery;

impl Moe {
    pub(super) fn start_check_monitor(&self) {
        self.door_start_check_timer();
    }

    /// The poll interval elapsed: the watches still waiting are probed on the host runtime.
    pub(super) fn check_tick(&self) {
        self.door_probe_pending_checks();
    }

    /// Applies what the probes found on the Host, which decides the delivery on its live state (card #535: a decision never reads the
    /// snapshot); the answer comes back later and the shell sends the notes, which needs the window.
    pub(super) fn apply_check_results(&mut self, results: Vec<(String, Result<Option<String>, String>)>, cx: &mut Context<Self>) {
        let plan = self.door_check_results(results);
        cx.spawn(async move |this, cx| {
            let Some(plan) = plan.await else { return };
            this.update(cx, |this, cx| this.deliver_check_results(plan, cx)).ok();
        })
        .detach();
    }

    fn deliver_check_results(&mut self, plan: Result<CheckDelivery, String>, cx: &mut Context<Self>) {
        let plan = match plan {
            Ok(plan) => plan,
            Err(error) => {
                tracing::error!(%error, "could not persist check result");
                return;
            }
        };
        for note in plan.notes {
            self.send_system(note.sid, note.message, "note", cx);
            self.save(note.sid);
        }
        if !plan.remove.is_empty() {
            self.door_watches_remove(plan.remove);
        }
        cx.notify();
    }
}
