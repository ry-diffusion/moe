use std::path::Path;
use gpui::Context;
use moe_db::Card;
use crate::app::Moe;
use moe_host::orchestra::consequences::{Revs, check_request, run_compute, DiffRevision, CheckNext, GateStep};

impl Moe {
    /// Starts the report for a card unless it is cached, running or failed (the host decides). The main thread does
    /// only the spec cache check (one DB read); git, fs and context capture run in background tasks, and a
    /// card takes a model slot only after the check decided it needs a report.
    fn request_consequences(&mut self, card: &Card, want_diff: bool, retry: bool, force: bool, revs: Option<&Revs>, cx: &mut Context<Self>) {
        let Some(start) = self.door_consequences_begin(card, want_diff, retry, force, revs) else { return };
        let card = card.clone();
        let failed = start.failed.clone();
        cx.spawn(async move |this, cx| {
            let task_card = card.clone();
            let (check, resolved) = cx.background_executor().spawn(async move { check_request(&task_card, want_diff, &failed, retry) }).await;
            let _ = this.update(cx, |this, cx| match this.door_consequences_checked(&start, want_diff, resolved, check) {
                CheckNext::Nothing => {}
                CheckNext::Unreported { card, kind } => this.proceed_unreported(&card, kind, "the claude CLI was not found", cx),
                CheckNext::Compute { kind, diff, rev } => this.spawn_compute(card, kind, diff, rev, start.spec_at_start, cx),
            });
        })
        .detach();
    }

    fn spawn_compute(&mut self, card: Card, kind: &'static str, diff: Option<DiffRevision>, rev: String, spec_at_start: String, cx: &mut Context<Self>) {
        let id = card.id;
        cx.spawn(async move |this, cx| {
            let outcome = cx.background_executor().spawn(async move { run_compute(card, kind, diff, rev) }).await;
            let _ = this.update(cx, |this, cx| {
                // Stale: the spec changed while the report was computed; the next board change recomputes.
                if let Some((card, kind, error)) = this.door_consequences_computed(id, &spec_at_start, outcome) {
                    this.proceed_unreported(&card, kind, &error, cx);
                }
                this.board_changed(cx);
            });
        })
        .detach();
    }

    /// Tell the orchestrator once that a card goes on without its report (never a permanent hold).
    pub(super) fn proceed_unreported(&mut self, card: &Card, kind: &'static str, why: &str, cx: &mut Context<Self>) {
        if let Some(text) = self.door_unreported_notice(card, kind, why) {
            self.notify_coordinator(Path::new(&card.project), text, false, cx);
        }
    }

    /// Runs on every board change: no git, fs or report-context work here, only the cached spec check.
    /// `all` is the board the caller just read: one read per board change.
    pub(crate) fn ensure_consequences(&mut self, all: &[Card], revs: &Revs, cx: &mut Context<Self>) {
        for (card, want_diff) in moe_host::orchestra::consequences::cards_to_check(all) {
            self.request_consequences(card, want_diff, false, false, Some(revs), cx);
        }
    }

    /// Pre-integrate pass, when a card reaches ready or a report needs recomputing.
    pub(super) fn consequences_before_integrate(&mut self, card: &Card, retry: bool, cx: &mut Context<Self>) {
        if card.branch.is_some() {
            // Reaching ready always checks git: the head just moved.
            self.request_consequences(card, true, retry, true, None, cx);
        }
    }

    /// The gate in front of a worker (`spawn_worker`, and so Autopilot). `Ok(None)`: start. `Ok(Some(msg))`:
    /// the card was sent to `needs_you`. `Err`: the report is not ready, retry.
    pub(crate) fn consequences_gate(&mut self, card: &Card, acknowledged: bool, cx: &mut Context<Self>) -> Result<Option<String>, String> {
        match self.door_consequences_gate_step(card, acknowledged) {
            GateStep::Start => Ok(None),
            GateStep::StartUnreported => {
                self.proceed_unreported(card, "spec", "analysis unavailable", cx);
                Ok(None)
            }
            GateStep::WaitForReport(msg) => {
                self.request_consequences(card, false, false, false, None, cx);
                Err(msg)
            }
            GateStep::Hold { question, council, reply } => {
                // The council sees the card as it is after this move (lane needs_you, current lease epoch).
                let held = self.move_card(card.id, "needs_you", Some(&question), cx)?;
                // With FSD on, the council answers it unless the impact is irreversible (ADR 0029).
                if council {
                    self.council_consider(&held, moe_host::orchestra::council::Subject::Gate, question, cx);
                }
                Ok(Some(reply))
            }
        }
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
