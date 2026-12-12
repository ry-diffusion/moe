use moe_db::Card;
use crate::app::Moe;
use moe_host::orchestra::consequences::Revs;

impl Moe {
    /// Runs on every board change: the Host starts the reports that are due (card #511: the checks, the model calls and the notices run on
    /// the actor; this only hands it the board the caller just read).
    pub(crate) fn ensure_consequences(&mut self, all: &[Card], revs: &Revs) {
        self.door_consequences_ensure(all.to_vec(), revs.clone());
    }

    /// Pre-integrate pass, when a card reaches ready or a report needs recomputing.
    pub(super) fn consequences_before_integrate(&mut self, card: &Card, retry: bool) {
        self.door_consequences_before_integrate(card.clone(), retry);
    }

    /// The gate in front of a worker (`spawn_worker`, and so Autopilot), decided on the Host: the answer arrives when the actor has it
    /// (nothing here waits). `Ok(None)`: start. `Ok(Some(msg))`: the card was sent to `needs_you`. `Err`: the report is not ready, retry.
    pub(crate) fn consequences_gate(&self, card: &Card, acknowledged: bool) -> impl std::future::Future<Output = Result<Option<String>, String>> + Send + 'static + use<> {
        let card = card.clone();
        let reply = self.hcall_async("consequences_gate", move |host| host.consequences_gate(&card, acknowledged));
        async move { reply.await.unwrap_or_else(|| Err("moe is closing".into())) }
    }
}
#[cfg(test)]
mod tests {
    #[allow(clippy::wildcard_imports)]
    use moe_host::orchestra::consequences::*;
    use super::*;
    use std::time::Duration;

    fn card(title: &str, spec: &str) -> Card {
        Card { title: title.into(), spec: spec.into(), ..Default::default() }
    }

    #[test]
    fn key_and_ack_follow_the_spec_only() {
        let c = card("t", "spec");
        let mut moved = c.clone();
        moved.branch = Some("moe/card-1".into());
        moved.lane = "ready".into();
        assert_eq!(spec_key(&c), spec_key(&moved));
        assert_eq!(ack_mark(&c), ack_mark(&moved));
        assert_ne!(ack_mark(&c), ack_mark(&card("t", "other spec")));
        assert_eq!(spec_key(&c), moe_core::consequences::spec_rev("t", "spec"));
    }

    #[test]
    fn needs_work_only_without_a_cached_current_report() {
        assert!(needs_work(None, "r1", false, false), "no report yet");
        assert!(needs_work(Some("r0"), "r1", false, false), "spec changed");
        assert!(!needs_work(Some("r1"), "r1", false, false), "no change: no work, no git");
        assert!(!needs_work(None, "r1", true, false), "failed before");
        assert!(!needs_work(None, "r1", false, true), "already running");
    }

    #[test]
    fn cached_cards_never_starve_the_ones_that_need_a_report() {
        // Three ready cards, the first two cached: checks hold no slot, so the third still gets one.
        let computing = 0;
        let needs: Vec<bool> = [Some("r"), Some("r"), None].iter().map(|c| needs_work(*c, "r", false, false)).collect();
        assert_eq!(needs, [false, false, true]);
        assert!(slot_free(computing), "cached cards took no slot");
        assert!(!slot_free(MAX_INFLIGHT), "but a full house still waits");
    }

    #[test]
    fn ready_cards_are_not_rechecked_against_git_on_every_board_change() {
        assert!(should_check(false, None, false), "never checked");
        assert!(!should_check(false, Some(Duration::from_secs(1)), false), "just checked");
        assert!(should_check(false, Some(RECHECK), false), "stale check");
        assert!(should_check(false, Some(Duration::from_secs(1)), true), "forced on reaching ready");
        assert!(!should_check(true, None, true), "never twice at once");
    }

    #[test]
    fn diff_report_ordering_and_decisions() {
        assert_eq!(diff_outcome(false, false), DiffOutcome::Report, "ready card, not merged");
        assert_eq!(diff_outcome(false, true), DiffOutcome::Report);
        assert_eq!(diff_outcome(true, true), DiffOutcome::AlreadyMerged, "merged into the base: silent");
        assert_eq!(diff_outcome(true, false), DiffOutcome::Empty, "really empty");
        assert!(settles_revision(&Ok(Computed::AlreadyMerged)), "stops the respawn loop");
        assert!(settles_revision(&Err("x".into())));
        assert!(!settles_revision(&Ok(Computed::Stored)));
        assert!(skip_diff_report(5, Some(5)), "mid-integrate: base is moving");
        assert!(!skip_diff_report(5, Some(6)));
        assert!(!skip_diff_report(5, None));
    }

    #[test]
    fn work_never_waits_forever_for_a_report() {
        assert!(proceeds_unreported(false, true, false), "gate off");
        assert!(proceeds_unreported(true, false, false), "no claude CLI");
        assert!(proceeds_unreported(true, true, true), "analysis failed");
        assert!(!proceeds_unreported(true, true, false), "report can still arrive");
    }
}
