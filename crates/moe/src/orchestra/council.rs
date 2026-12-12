use std::path::Path;
use gpui::Context;
use moe_db::Card;
use moe_proto::{ErrorCode, Overturned, ProtoError, Reply, RequestId, SettingsValues};
use crate::app::Moe;
use moe_host::store;
use moe_host::orchestra::autopilot_enabled;
use moe_host::orchestra::council::{set_fsd, budget, Subject, OverturnRefusal, ts};

impl Moe {
    /// Turns FSD on or off and says right away what changes, since it applies to running workers too.
    pub fn toggle_fsd(&mut self, project: &Path, on: bool, cx: &mut Context<Self>) {
        use moe_plugins::wit_ui::{Color, Notification, Progress};
        set_fsd(project, on);
        let title = self.i18n.t(if on { "fsd-toast-on" } else { "fsd-toast-off" });
        let mut body = if on { self.i18n.ta("fsd-toast-on-body", &[("k", (budget(project) / 1000).into())]) } else { self.i18n.t("fsd-toast-off-body") };
        if on && !autopilot_enabled(project, self.coordinator(project).is_some()) {
            body = format!("{body} {}", self.i18n.t("fsd-toast-needs-autopilot"));
        }
        self.notify("fsd-toggled", Notification { title, body: Some(body), color: if on { Color::Accent } else { Color::Amber }, progress: Progress::None, sticky: false, buttons: vec![] });
        self.board_changed(cx);
    }
}
impl Moe {
    /// Sends a question that is waiting for the user to the council, when FSD is on and the
    /// guardrails, the budget and the per-card limit allow. Otherwise nothing changes. The Host runs it all (card #511); the answer
    /// comes back through `Done`.
    pub(crate) fn council_consider(&mut self, card: &Card, subject: Subject, question: String) {
        self.door_council_consider(card.clone(), subject, question);
    }

    /// A tool-permission prompt of a worker in an FSD project.
    pub(crate) fn council_permission(&mut self, sid: u64, idx: usize) {
        let Some(project) = self.project_of(sid) else { return };
        self.door_council_permission(project, sid, idx);
    }

    /// Overturn (the `CouncilOverturn` command): the decision is marked, the card (if any) goes back to `needs_you` for
    /// the user. Refused at once when there is no such decision (`NotFound`) or it was overturned already (`Conflict`).
    /// The flag flips atomically on moe-io and everything after it depends on whether it did, so the flip is an awaited
    /// `store::call`, never a `send`, and the reply of command `rid` (client `cid`) goes out only after it landed.
    pub fn council_overturn(&mut self, cid: u64, rid: RequestId, id: i64, cx: &mut Context<Self>) {
        let refuse = move |this: &Moe, code: ErrorCode, message: &str| {
            this.hub.reply(cid, rid, Err(ProtoError::new(code, message)), ts());
            this.hub.flush(ts());
        };
        let checked = self.door_overturn_check(id);
        cx.spawn(async move |this, cx| {
            let (d, project) = match checked.await {
                Some(Ok(found)) => found,
                Some(Err(OverturnRefusal::NoSuchDecision)) => return drop(this.update(cx, |this, _| refuse(this, ErrorCode::NotFound, "there is no such council decision"))),
                Some(Err(OverturnRefusal::AlreadyOverturned)) => return drop(this.update(cx, |this, _| refuse(this, ErrorCode::Conflict, "the decision was overturned already"))),
                None => return drop(this.update(cx, |this, _| refuse(this, ErrorCode::Internal, "the host is not answering"))),
            };
            let flipped = store::call("overturn", move |db| db.overturn_council_decision(id)).await;
            let plan = if flipped == Some(true) { this.update(cx, |this, _| this.door_overturned(d, id)).ok() } else { None };
            let plan = match plan {
                Some(f) => f.await,
                None => None,
            };
            let _ = this.update(cx, move |this, cx| {
                let reply = match flipped {
                    Some(true) => {
                        this.council_overturned(plan, cx);
                        this.hub.settings_changed(Some(project), SettingsValues::council_overturned(id));
                        Ok(Reply::from(Overturned { decision: id, overturned: true }))
                    }
                    // Somebody else flipped it between the check and the write: the flip is the one atomic step.
                    Some(false) => Err(ProtoError::new(ErrorCode::Conflict, "the decision was overturned already")),
                    None => Err(ProtoError::new(ErrorCode::Internal, "the overturn could not be saved")),
                };
                this.hub.reply(cid, rid, reply, ts());
                this.hub.flush(ts());
            });
        })
        .detach();
    }

    fn council_overturned(&mut self, plan: Option<moe_host::orchestra::council::OverturnPlan>, cx: &mut Context<Self>) {
        if let Some(plan) = plan {
            if let Some((c, note)) = plan.card {
                self.move_card_task(c.id, "needs_you", Some(&note), cx).detach();
            }
            if let Some((wid, msg)) = plan.worker {
                self.send_system(wid, msg, "note", cx);
            }
        }
        // The decision list the board draws is cached: rebuild it, also when no card moved.
        self.refresh_board_async(cx);
        cx.notify();
    }
}
#[cfg(test)]
mod tests {
    #[allow(clippy::wildcard_imports)]
    use moe_host::orchestra::council::*;
    #[test]
    fn outcome_applies_only_to_the_state_the_council_saw() {
        use moe_host::orchestra::council::outcome_applies as ok;
        assert!(ok("needs_you", Some("needs_you"), 1, 1));
        assert!(!ok("needs_you", Some("building"), 1, 1));
        assert!(!ok("needs_you", Some("building"), 1, 2));
        assert!(!ok("needs_you", Some("needs_you"), 1, 2));
        assert!(!ok("needs_you", Some("inbox"), 1, 1));
        assert!(!ok("needs_you", None, 1, -1));
        assert!(!ok("building", Some("needs_you"), 1, 1));
    }

    #[test]
    fn failure_reason_skips_the_codex_banner_and_the_echoed_prompt() {
        let banner = "OpenAI Codex v0.172.0\n--------\nworkdir: /tmp\nmodel: gpt-5\nprovider: openai\napproval: never\nsandbox: read-only\n--------\nuser\nYou are the engineering member of a council.\nAnswer with A) or B).\n";
        let err = format!("{banner}mcp startup: no servers\nERROR: unexpected status 401 Unauthorized: token expired\n");
        let r = moe_host::orchestra::council::failure_reason("exit status: 1", "", &err);
        assert_eq!(r, "exit status: 1: ERROR: unexpected status 401 Unauthorized: token expired");
        // Nothing after the prompt: only the status, never the banner or prompt.
        assert_eq!(moe_host::orchestra::council::failure_reason("exit status: 1", "", banner), "exit status: 1");
        // Plain stdout message from another CLI.
        assert_eq!(moe_host::orchestra::council::failure_reason("exit status: 1", "Credit balance is too low\n", ""), "exit status: 1: Credit balance is too low");
        assert!(moe_host::orchestra::council::failure_reason("s", "", &format!("ERROR: {}", "x".repeat(900))).len() < 320);
    }

    #[test]
    fn council_codex_config_keeps_only_the_model_choice() {
        let user = "model = \"m1\"\nmodel_reasoning_effort = \"xhigh\"\nnotify = [\"x\"]\nmodel_provider = \"p\"\n[model_providers.p]\nbase_url = \"http://h\"\n[mcp_servers.a]\ncommand = \"a\"\n";
        let kept: toml::Value = moe_host::orchestra::council::model_config(user).parse().unwrap();
        assert_eq!(kept["model"].as_str(), Some("m1"));
        assert_eq!(kept["model_providers"]["p"]["base_url"].as_str(), Some("http://h"));
        for gone in ["mcp_servers", "notify", "model_reasoning_effort"] {
            assert!(kept.get(gone).is_none(), "{gone}");
        }
        assert_eq!(moe_host::orchestra::council::model_config("not toml ["), "");
    }

    use super::*;

    #[test]
    fn a_gate_council_started_after_the_move_to_needs_you_applies() {
        // The Gate path hands the council the card returned by move_card: lane needs_you, current epoch.
        let held = moe_db::Card { lane: "needs_you".into(), lease_epoch: 0, ..Default::default() };
        let now = held.clone();
        assert!(outcome_applies(&held.lane, Some(&now.lane), held.lease_epoch, now.lease_epoch));
    }

    #[test]
    fn moved_by_names_the_latest_move_or_lease() {
        let ev = [("move", "needs_you → building"), ("lease", "leased to k (epoch 2, attempt 1)"), ("note", "x")];
        assert_eq!(moved_by(ev.iter().copied()), "leased to k (epoch 2, attempt 1)");
        assert_eq!(moved_by([("note", "x")].into_iter()), "unknown");
    }

    #[test]
    fn a_council_outcome_only_acts_on_a_card_still_in_needs_you() {
        for lane in ["inbox", "building", "validating", "ready", "done"] {
            assert!(!outcome_applies("needs_you", Some(lane), 1, 1), "{lane}");
        }
        assert!(!outcome_applies("needs_you", None, 1, -1), "a card that vanished is not acted on");
    }

    #[test]
    fn overturned_decisions_do_not_count_against_a_card() {
        let db = moe_db::Db::memory().unwrap();
        let a = db.add_council_decision(5, "p", "q1", "A) x", "r").unwrap();
        db.add_council_decision(5, "p", "q2", "B) y", "r").unwrap();
        db.add_council_decision(6, "p", "q3", "A) z", "r").unwrap();
        assert_eq!(live_count(&db.council_decisions("p").unwrap(), 5), 2);
        db.overturn_council_decision(a).unwrap();
        assert_eq!(live_count(&db.council_decisions("p").unwrap(), 5), 1);
    }

    #[test]
    fn the_budget_counts_councils_still_running() {
        let one = CALLS * CALL_ESTIMATE;
        assert!(council_fits(0, 0, one));
        assert!(!council_fits(0, 1, one), "one in flight already takes the whole budget");
        assert!(council_fits(0, 4, 5 * one));
        assert!(!council_fits(0, 5, 5 * one), "five concurrent escalations no longer all pass");
        assert!(!council_fits(one, 0, one));
    }

    #[test]
    fn output_paths_differ_per_call() {
        assert_ne!(output_path("a"), output_path("a"));
    }

    #[test]
    fn parallel_spent_updates_are_not_lost() {
        let dir = moe_tmp::TempPath::new("moe-spent-test", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.db");
        moe_db::Db::open(&path).unwrap();
        let hs: Vec<_> = (0..8).map(|_| { let p = path.clone(); std::thread::spawn(move || { let db = moe_db::Db::open(&p).unwrap(); for _ in 0..25 { db.add_to_setting("k", 10).unwrap(); } }) }).collect();
        for h in hs { h.join().unwrap(); }
        assert_eq!(moe_db::Db::open(&path).unwrap().setting("k").unwrap().as_deref(), Some("2000"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_gate_and_permission_framings_make_the_conservative_option_a() {
        for s in [Subject::Gate, Subject::Permission { sid: 1, idx: 0 }] {
            let f = preset(&s).unwrap();
            assert_eq!((f.conservative(), f.options.len(), f.guarded), ('A', 2, false));
        }
        assert!(preset(&Subject::Escalation).is_none(), "free text is framed by a model");
    }

}
