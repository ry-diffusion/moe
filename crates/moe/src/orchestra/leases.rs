use gpui::Context;
use crate::app::Moe;

impl Moe {
    /// Brings an automatically archived session back (before a message reaches it); the host decides and writes.
    pub fn auto_unarchive(&mut self, sid: u64, cx: &mut Context<Self>) {
        if self.door_auto_unarchive(sid) {
            cx.notify();
        }
    }

    /// Every minute: renew leases of workers that are active, expire silent ones, and stop agents idle past
    /// `AGENT_TTL` (the next message reconnects and resumes them). The host decides each part; the shell starts
    /// what needs GPUI.
    pub fn leases_tick(&mut self, cx: &mut Context<Self>) {
        self.keep_awake_tick();
        if self.lid_warning_due() && self.notifications {
            crate::notify::post(&crate::notify::Note { title: self.i18n.t("lid-warning-title"), body: self.i18n.t("lid-warning-body"), target: crate::notify::Target::Lid });
        }
        for (project, text) in moe_host::orchestra::drain_gate_notices() {
            self.notify_coordinator(&project, text, true, cx);
        }
        // The Host decides the whole minute (idle compactions, idle and finished agents, the lease check-and-set); what only the
        // shell can do comes back by `Done` (see `apply_minute`).
        self.door_minute_pass(self.idle_compaction_enabled, self.auto_archive, std::time::SystemTime::now());
        self.wake_due(cx);
        self.retry_tick(cx);
        self.autopilot_tick(cx);
    }

    /// What the minute pass parked (card #510): the compactions that are due and a repaint.
    pub(crate) fn apply_minute(&mut self, compactions: Vec<u64>, repaint: bool, cx: &mut Context<Self>) {
        for sid in compactions {
            self.start_idle_compaction(sid, cx);
        }
        if repaint {
            cx.notify();
        }
    }

    pub(crate) fn leases_expired(&mut self, expired: Vec<moe_host::orchestra::leases::Expired>, cx: &mut Context<Self>) {
        for e in expired {
            for wid in e.workers {
                self.stop_fenced_worker(wid, cx);
            }
            // building → inbox, made by the store: plugins hear it like any move.
            self.card_lane_changed(e.card, "building");
            if let Some(w) = e.free_target {
                cx.background_executor().spawn(async move { moe_host::orchestra::clean_target(&w) }).detach();
            }
            if let Some((project, text, urgent)) = e.notice {
                self.notify_coordinator(&project, text, urgent, cx);
            }
            self.board_changed(cx);
        }
    }

    /// The one rule for a worker that is archived, ended or removed: a card it left in `needs_you` stops holding a
    /// WIP slot (other lanes expire through their lease). A lease write, awaited on moe-io; the board refreshes when it
    /// released something.
    pub fn release_orphaned_leases(&mut self, _cx: &mut Context<Self>) {
        self.door_release_orphaned_leases();
    }

    /// Stops the idle agents of cards past their work lane and archives the ones whose role is over (host).
    pub fn stop_finished_agents(&mut self, card_id: Option<i64>, cx: &mut Context<Self>) {
        if self.door_stop_finished_agents(card_id, self.auto_archive) {
            cx.notify();
        }
    }

    /// A worker whose card waits in `needs_you` starts a new turn: the card goes back to `building`.
    pub fn worker_resumed(&mut self, sid: u64, cx: &mut Context<Self>) {
        if let Some(id) = self.door_worker_resumed(sid) {
            let _ = self.move_card(id, "building", Some("o worker retomou"), cx);
        }
    }
}
#[cfg(test)]
mod tests {
    #[allow(clippy::wildcard_imports)]
    use moe_host::orchestra::leases::*;
    use moe_host::orchestra::AGENT_TTL;

    #[test]
    fn a_running_reviewer_renews_the_validating_lease() {
        assert!(keeps_lease("worker", "building", Some("k"), "k"));
        assert!(!keeps_lease("worker", "building", Some("other"), "k"));
        assert!(keeps_lease("reviewer", "validating", Some("k"), "r"));
        assert!(!keeps_lease("reviewer", "building", Some("k"), "r"));
        assert!(!keeps_lease("coordinator", "validating", None, "c"));
    }

    #[test]
    fn finished_worker_and_reviewer_stop_rule() {
        // Worker stops once its card leaves building and nothing is active.
        assert!(!should_stop_finished_agent("worker", Some("building"), false, false, false, false, false));
        for lane in ["validating", "ready", "needs_you", "done"] {
            assert!(should_stop_finished_agent("worker", Some(lane), false, false, false, false, false), "worker should stop in {lane}");
        }
        assert!(should_stop_finished_agent("worker", None, false, false, false, false, false));
        // Still running, connecting, background tasks (#16), awake, or queued messages keep it alive.
        assert!(!should_stop_finished_agent("worker", Some("validating"), true, false, false, false, false));
        assert!(!should_stop_finished_agent("worker", Some("validating"), false, true, false, false, false));
        assert!(!should_stop_finished_agent("worker", Some("validating"), false, false, true, false, false));
        assert!(!should_stop_finished_agent("worker", Some("validating"), false, false, false, true, false));
        assert!(!should_stop_finished_agent("worker", Some("validating"), false, false, false, false, true));
        // Reviewer stays alive only while card is in validating.
        assert!(!should_stop_finished_agent("reviewer", Some("validating"), false, false, false, false, false));
        assert!(should_stop_finished_agent("reviewer", Some("ready"), false, false, false, false, false));
        assert!(should_stop_finished_agent("reviewer", Some("building"), false, false, false, false, false));
        assert!(should_stop_finished_agent("reviewer", Some("done"), false, false, false, false, false));
        // Coordinator and chat sessions are never stopped by this rule.
        assert!(!should_stop_finished_agent("coordinator", Some("done"), false, false, false, false, false));
        assert!(!should_stop_finished_agent("chat", None, false, false, false, false, false));
    }

    #[test]
    fn auto_archive_rule() {
        // enabled, role, lane, archived, user_kept, busy
        assert!(should_auto_archive(true, "worker", Some("done"), false, false, false));
        assert!(should_auto_archive(true, "worker", Some("ready"), false, false, false));
        assert!(!should_auto_archive(true, "worker", Some("validating"), false, false, false));
        assert!(!should_auto_archive(true, "worker", Some("building"), false, false, false));
        assert!(!should_auto_archive(true, "worker", Some("needs_you"), false, false, false));
        assert!(!should_auto_archive(true, "worker", None, false, false, false));
        assert!(should_auto_archive(true, "reviewer", Some("ready"), false, false, false));
        assert!(should_auto_archive(true, "reviewer", Some("building"), false, false, false));
        assert!(!should_auto_archive(true, "reviewer", Some("validating"), false, false, false));
        // Setting off, already archived, user's choice, or busy (running, queue, question, permission).
        assert!(!should_auto_archive(false, "worker", Some("done"), false, false, false));
        assert!(!should_auto_archive(true, "worker", Some("done"), true, false, false));
        assert!(!should_auto_archive(true, "worker", Some("done"), false, true, false));
        assert!(!should_auto_archive(true, "worker", Some("done"), false, false, true));
        // Coordinator, side and chat sessions are never archived.
        for role in ["coordinator", "side", "chat"] {
            assert!(!should_auto_archive(true, role, Some("done"), false, false, false), "{role}");
        }
    }

    #[test]
    fn auto_unarchive_rule() {
        assert!(should_auto_unarchive("worker", Some("building"), true));
        assert!(should_auto_unarchive("worker", Some("needs_you"), true));
        assert!(!should_auto_unarchive("worker", Some("done"), true));
        assert!(!should_auto_unarchive("worker", Some("ready"), true));
        assert!(!should_auto_unarchive("reviewer", Some("validating"), true), "a new reviewer is spawned per round");
        // Archived by the user: never brought back automatically.
        assert!(!should_auto_unarchive("worker", Some("building"), false));
        assert!(!should_auto_unarchive("coordinator", Some("building"), true));
    }

    #[test]
    fn ttl_skips_sessions_with_pending_work_or_asleep() {
        let d = std::time::Duration::from_secs;
        assert!(!ttl_expired(AGENT_TTL, false, false));
        assert!(ttl_expired(AGENT_TTL + d(1), false, false));
        assert!(!ttl_expired(AGENT_TTL + d(1), true, false), "pending messages keep it alive");
        assert!(!ttl_expired(AGENT_TTL + d(1), false, true), "asleep keeps it alive");
        assert!(!ttl_expired(PENDING_TTL_CAP, true, false), "pending work shields up to the cap");
        assert!(ttl_expired(PENDING_TTL_CAP + d(1), true, false), "a stuck queue cannot keep it alive forever");
        assert!(!ttl_expired(100 * AGENT_TTL, true, true), "a future quota reset is never cut short");
        assert!(ttl_expired(100 * AGENT_TTL, false, false), "stale/absent sleep gets no shelter");
    }
}
