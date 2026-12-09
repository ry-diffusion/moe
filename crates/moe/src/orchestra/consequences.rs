use std::collections::HashSet;
use std::path::Path;
use std::time::Instant;
use gpui::Context;
use moe_core::consequences::{self as cq, Gate};
use moe_db::Card;
use crate::app::Moe;
use crate::store;
use super::short;
use moe_host::orchestra::consequences::{Revs, skip_diff_report, should_check, spec_key, load, needs_work, check_request, Check, slot_free, DiffRevision, run_compute, Outcome, settles_revision, Computed, gate_enabled, ack_stored, spec_report, ConsequencesExt, record_ack};

impl Moe {
    /// Starts the report for a card unless it is cached, running or failed. The main thread does only
    /// the spec cache check (one DB read); git, fs and context capture run in background tasks, and a
    /// card takes a model slot only after the check decided it needs a report.
    fn request_consequences(&mut self, card: &Card, want_diff: bool, retry: bool, force: bool, revs: Option<&Revs>, cx: &mut Context<Self>) {
        let kind = if want_diff { "diff" } else { "spec" };
        let id = card.id;
        if want_diff && skip_diff_report(id, self.host.integrating) {
            return;
        }
        let key = (id, kind);
        let busy = self.host.consequences.checking.contains(&key) || self.host.consequences.inflight.contains(&key);
        let since = self.host.consequences.checked.get(&key).map(Instant::elapsed);
        if !should_check(busy, if want_diff { since } else { None }, force || retry) {
            return;
        }
        if !want_diff {
            let rev = spec_key(card);
            // With the preloaded revisions no DB read happens here; the background check re-reads the cache anyway.
            let cached = match revs {
                Some(r) => r.get(id, kind).map(str::to_owned),
                None => load(id, kind).map(|(r, _)| r),
            };
            if !needs_work(cached.as_deref(), &rev, self.host.consequences.failed.contains(&(id, rev.clone())), false) {
                return;
            }
        }
        self.host.consequences.checking.insert(key);
        self.host.consequences.checked.insert(key, Instant::now());
        let failed: HashSet<String> = self.host.consequences.failed.iter().filter(|(c, _)| *c == id).map(|(_, r)| r.clone()).collect();
        let card = card.clone();
        let spec_at_start = spec_key(&card);
        cx.spawn(async move |this, cx| {
            let task_card = card.clone();
            let (check, resolved) = cx.background_executor().spawn(async move { check_request(&task_card, want_diff, &failed, retry) }).await;
            let _ = this.update(cx, |this, cx| {
                this.host.consequences.checking.remove(&key);
                if want_diff {
                    match resolved {
                        Some(diff) => this.host.consequences.resolved.insert(id, diff),
                        None => this.host.consequences.resolved.remove(&id),
                    };
                }
                let current = store::read("card", |db| db.card(id));
                let stale = current.as_ref().is_none_or(|c| spec_key(c) != spec_at_start);
                match check {
                    Check::Skip => {}
                    Check::Unavailable { kind } => {
                        if !stale && let Some(card) = &current {
                            this.proceed_unreported(card, kind, "the claude CLI was not found", cx);
                        }
                    }
                    Check::Compute { kind, diff, rev } => {
                        if stale || !slot_free(this.host.consequences.inflight.len()) {
                            // No slot (or the spec moved): forget the check so the next board change retries.
                            this.host.consequences.checked.remove(&(id, kind));
                            return;
                        }
                        this.host.consequences.inflight.insert((id, kind));
                        this.spawn_compute(card, kind, diff, rev, spec_at_start, cx);
                    }
                }
            });
        })
        .detach();
    }

    fn spawn_compute(&mut self, card: Card, kind: &'static str, diff: Option<DiffRevision>, rev: String, spec_at_start: String, cx: &mut Context<Self>) {
        let id = card.id;
        cx.spawn(async move |this, cx| {
            let outcome = cx.background_executor().spawn(async move { run_compute(card, kind, diff, rev) }).await;
            let _ = this.update(cx, |this, cx| {
                this.host.consequences.inflight.remove(&(id, kind));
                // Stale: the spec changed while the report was computed; the next board change recomputes.
                let current = store::read("card", |db| db.card(id));
                let stale = current.as_ref().is_none_or(|c| spec_key(c) != spec_at_start);
                let Outcome { kind, rev, result } = outcome;
                if settles_revision(&result) && !(stale && result.is_err()) {
                    this.host.consequences.failed.insert((id, rev.clone()));
                }
                match result {
                    Ok(Computed::Stored) => {
                        this.host.consequences.failed.remove(&(id, rev));
                        tracing::info!(card = id, kind, "consequences: report stored");
                    }
                    Ok(Computed::AlreadyMerged) => {
                        tracing::info!(card = id, kind, "consequences: already merged; settled without a report");
                    }
                    Err(error) => {
                        tracing::warn!(card = id, kind, error = %error, "consequences: report unavailable; work proceeds without it");
                        if !stale && let Some(card) = &current {
                            this.proceed_unreported(card, kind, &error, cx);
                        }
                    }
                }
                this.board_changed(cx);
            });
        })
        .detach();
    }

    /// Tell the orchestrator once that a card goes on without its report (never a permanent hold).
    pub(super) fn proceed_unreported(&mut self, card: &Card, kind: &'static str, why: &str, cx: &mut Context<Self>) {
        if !gate_enabled() || !self.host.consequences.told.insert((card.id, kind)) {
            return;
        }
        tracing::warn!(card = card.id, kind, why, "consequences: no report; work proceeds without it");
        self.notify_coordinator(Path::new(&card.project), format!("Consequences report unavailable for card #{} ({kind}: {}); it proceeds without one.", card.id, short(why, 160)), false, cx);
    }

    /// Runs on every board change: no git, fs or report-context work here, only the cached spec check.
    /// `all` is the board the caller just read: one read per board change.
    pub(crate) fn ensure_consequences(&mut self, all: &[Card], revs: &Revs, cx: &mut Context<Self>) {
        for card in all.iter().filter(|c| matches!(c.lane.as_str(), "inbox" | "ready")) {
            if super::is_worker_worktree(Path::new(&card.project)) {
                continue;
            }
            self.request_consequences(card, card.lane == "ready", false, false, Some(revs), cx);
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
        if !gate_enabled() {
            return Ok(None);
        }
        let stored_ack = ack_stored(card);
        let Some(report) = spec_report(card) else {
            if self.host.consequences.unavailable(card.id, &spec_key(card)) {
                self.proceed_unreported(card, "spec", "analysis unavailable", cx);
                return Ok(None);
            }
            self.request_consequences(card, false, false, false, None, cx);
            return Err(format!("card #{} has no consequences report yet; Moe is computing it (a cheap model, about a minute). Try again then.", card.id));
        };
        if acknowledged {
            record_ack(card, &report, stored_ack);
        }
        let acked = acknowledged || stored_ack;
        let Gate::Ask(question) = cq::gate(&report, true, acked) else { return Ok(None) };
        // With FSD on, the council answers it unless the impact is irreversible (ADR 0029).
        tracing::info!(card = card.id, max = report.max_axis(), irreversible = report.irreversible, "consequences gate: card goes to needs_you");
        // The council sees the card as it is after this move (lane needs_you, current lease epoch).
        let held = self.move_card(card.id, "needs_you", Some(&question), cx)?;
        if !report.irreversible {
            self.council_consider(&held, moe_host::orchestra::council::Subject::Gate, question, cx);
        }
        Ok(Some(format!("card #{} was not started: its consequences are high (max friction {}/5{}), so it waits in needs_you for the user. If the user says to go ahead, call spawn_worker again with acknowledged=true.", card.id, report.max_axis(), if report.irreversible { ", irreversible" } else { "" })))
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
        assert_eq!(spec_key(&c), cq::spec_rev("t", "spec"));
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
