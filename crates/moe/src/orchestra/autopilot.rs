use std::path::Path;
use std::sync::Arc;
use gpui::Context;
use moe_db::Card;
use moe_plugins::wit_ui::{Button, Color, Notification, Progress};
use serde_json::json;
use crate::app::Moe;
use moe_host::store;
use moe_host::orchestra::{project_key, short};
use moe_host::orchestra::autopilot::{load_tick, DbSource, Snapshot, TickReads, wip_of, SpawnGate, RestartStep, BundleNext, RestartNow, ANNOUNCE, RESTART_TOAST, Quiet};

impl Moe {
    /// A card landed on the base branch of an Autopilot project; counted for the batch toast
    /// and, for the Moe project, for the rebuild.
    pub(super) fn autopilot_landed(&mut self, id: i64, project: &Path) {
        self.host.autopilot_landed(id, project);
    }

    /// Runs soon, not now: callers are mid-change (`board_changed` fires inside spawn and move).
    pub fn autopilot_soon(&mut self, cx: &mut Context<Self>) {
        if self.host.autopilot.queued {
            return;
        }
        self.host.autopilot.queued = true;
        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |this, cx| {
                this.host.autopilot.queued = false;
                this.autopilot_tick(cx);
            });
        })
        .detach();
    }

    /// Every minute and after each board change. One batched read (cards, report revisions, blockers,
    /// design holds) and the slow probes (git, `df`) run in background tasks; the decisions (on the host) then run
    /// on the main thread over those two snapshots, without touching the database again.
    pub fn autopilot_tick(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.host.autopilot.ticking, true) {
            self.host.autopilot.rerun = true;
            return;
        }
        moe_host::orchestra::tmp_sweep::sweep_if_due(self.integrate_running());
        cx.spawn(async move |this, cx| {
            let reads = store::read_async("autopilot tick", |db| load_tick(&DbSource(db))).await.unwrap_or_default();
            let reads = Arc::new(reads);
            let task_reads = reads.clone();
            let wanted = this
                .update(cx, |this, cx| {
                    this.ensure_consequences(&task_reads.cards, &task_reads.revs, cx);
                    this.host.probe_requests(&task_reads)
                })
                .unwrap_or_default();
            let snapshot = cx.background_executor().spawn(async move { Snapshot::gather(wanted) }).await;
            let _ = this.update(cx, |this, cx| {
                this.autopilot_decide(snapshot, &reads, cx);
                this.host.autopilot.ticking = false;
                if std::mem::take(&mut this.host.autopilot.rerun) {
                    this.autopilot_tick(cx);
                }
            });
        })
        .detach();
    }

    fn autopilot_decide(&mut self, snapshot: Snapshot, reads: &TickReads, cx: &mut Context<Self>) {
        let (projects, data_free) = self.host.autopilot_probed(snapshot);
        for project in projects {
            // The project may have switched autopilot off while the snapshot was gathered.
            if self.host.autopilot_on(&project) {
                self.autopilot_project(&project, reads, data_free, cx);
            }
        }
        self.autopilot_restart(cx);
    }

    fn autopilot_project(&mut self, project: &Path, reads: &TickReads, data_free: Option<u64>, cx: &mut Context<Self>) {
        let Some(probe) = self.host.autopilot.probes.get(project).cloned() else { return };
        let key = project_key(project);
        let mut cards: Vec<Card> = reads.cards.iter().filter(|c| c.project == key).cloned().collect();
        // a. integrate one ready card (the host decides which, and why a project waits)
        if let Some(id) = self.host.autopilot_integrate_step(project, &probe, &cards, reads) {
            match self.board_tool("integrate", &json!({"project": project, "card": id}), None, cx) {
                Ok(m) => tracing::info!(card = id, "autopilot: integrating: {m}"),
                Err(e) => self.host.autopilot_skip(project, &format!("integrate #{id}: {}", short(&e, 160))),
            }
        }
        // c. spawn into free slots, d. disk
        let limit = match self.host.autopilot_spawn_gate(project, &probe, &cards, data_free) {
            SpawnGate::Stop => return,
            SpawnGate::DiskLow { free, min } => {
                // Free what can be freed first (finished cards' targets, idle integrate targets), then say how much (card #495).
                let busy = self.integrate_running();
                cx.spawn(async move |this, cx| {
                    let freed = cx.background_executor().spawn(async move { moe_host::orchestra::target_sweep::sweep_now(busy) }).await;
                    let _ = this.update(cx, |this, _| {
                        let (gb, freed_gb) = ((free >> 30) as i64, format!("{:.1}", freed as f64 / (1u64 << 30) as f64));
                        let key = if freed > 0 { "autopilot-disk-low-body-freed" } else { "autopilot-disk-low-body" };
                        let body = this.i18n.ta(key, &[("gb", gb.into()), ("need", ((min >> 30) as i64).into()), ("freed", freed_gb.into())]);
                        let title = this.i18n.t("autopilot-disk-low");
                        this.notify_user(&title, &body, 0);
                        this.notify("autopilot-disk-low", Notification { title, body: Some(body), color: Color::Amber, progress: Progress::None, sticky: true, buttons: vec![] });
                    });
                })
                .detach();
                return;
            }
            SpawnGate::Go { limit, disk_back } => {
                if disk_back {
                    self.toasts.dismiss(crate::toast::APP, "autopilot-disk-low");
                }
                limit
            }
        };
        for _ in 0..limit {
            if wip_of(&cards) >= limit {
                break;
            }
            // The first pass reads the tick's cards; a spawn refreshes the cache (board_changed), which later passes read.
            let fresh = cards.clone();
            let pass = self.host.autopilot_spawn_pass(&fresh, reads);
            for notice in pass.notices {
                self.notify_coordinator(project, notice, false, cx);
            }
            let Some((id, brief)) = pass.pick else { return };
            match self.spawn_worker_now(project, &json!({"project": project, "card": id, "brief": brief}), None, data_free, cx) {
                // The lease lands a moment later; the cards cache already shows the holder, so the loop sees the slot taken.
                Ok(rx) => {
                    // Ok also answers a card the consequences gate held (nothing was created): the log waits for the
                    // reply and says "spawned" only when it carries a session (card #486).
                    cx.spawn(async move |_, _| match rx.await {
                        Ok(Ok(reply)) if reply_has_session(&reply) => tracing::info!(card = id, "autopilot: worker spawned from the stored brief"),
                        Ok(Ok(_)) => tracing::info!(card = id, "autopilot: no worker created, the card is held for an answer"),
                        Ok(Err(e)) => tracing::warn!(card = id, error = %e, "autopilot: spawn failed"),
                        Err(_) => {}
                    })
                    .detach();
                    cards = self.host.project_cards(project);
                }
                Err(e) => return self.host.autopilot_skip(project, &format!("spawn #{id}: {}", short(&e, 160))),
            }
        }
    }

    /// The batch toast, bundle.sh and the guarded restart (Moe's own project only).
    fn autopilot_restart(&mut self, cx: &mut Context<Self>) {
        if let Some(mine) = self.host.take_batch_toast() {
            self.landed_toast(&mine);
        }
        let quiet = self.quiet(false, cx);
        match self.host.restart_step(|| quiet) {
            RestartStep::Nothing => {}
            RestartStep::Bundle { project, n } => {
                cx.spawn(async move |this, cx| {
                    let r = cx
                        .background_executor()
                        .spawn(async move { std::process::Command::new("./bundle.sh").current_dir(&project).output().map_err(|e| e.to_string()).and_then(|o| if o.status.success() { Ok(()) } else { Err(short(&String::from_utf8_lossy(&o.stderr), 400)) }) })
                        .await;
                    let _ = this.update(cx, |this, cx| this.bundle_done(n, r, cx));
                })
                .detach();
            }
            RestartStep::Announce { n } => {
                let title = self.i18n.ta("autopilot-restart-toast", &[("n", (n as i64).into())]);
                let button = Button { label: self.i18n.t("autopilot-postpone"), action: "autopilot-postpone".into() };
                self.notify(RESTART_TOAST, Notification { title, body: None, color: Color::Accent, progress: Progress::Indeterminate, sticky: true, buttons: vec![button] });
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(ANNOUNCE).await;
                    let _ = this.update(cx, Moe::autopilot_restart_now);
                })
                .detach();
                cx.notify();
            }
        }
    }

    fn bundle_done(&mut self, n: usize, r: Result<(), String>, cx: &mut Context<Self>) {
        match self.host.bundle_finished(n, r) {
            // A card landed while it ran: it is not in this build; build again.
            BundleNext::Rebuild => {}
            BundleNext::Built(landed) => self.landed_toast(&landed),
            BundleNext::Failed(e) => {
                let title = self.i18n.t("autopilot-build-failed");
                self.notify_user(&title, &e, 0);
                self.notify("autopilot-build-failed", Notification { title, body: Some(e), color: Color::Red, progress: Progress::None, sticky: true, buttons: vec![] });
            }
        }
        cx.notify();
    }

    /// "N changes landed": a macOS notification and a toast listing what is now there to try.
    fn landed_toast(&mut self, landed: &[(i64, String, bool)]) {
        if landed.is_empty() {
            return;
        }
        let title = self.i18n.ta("autopilot-landed", &[("n", (landed.len() as i64).into())]);
        let list = landed.iter().map(|(id, t, _)| format!("#{id} {t}")).collect::<Vec<_>>().join("\n");
        tracing::info!(n = landed.len(), "autopilot: a batch landed");
        self.notify_user(&title, &short(&list, 300), landed[0].0);
        self.notify("autopilot-landed", Notification { title, body: Some(list), color: Color::Green, progress: Progress::None, sticky: false, buttons: vec![] });
    }

    pub(crate) fn autopilot_postpone(&mut self, cx: &mut Context<Self>) {
        self.host.autopilot_postpone();
        self.toasts.dismiss(crate::toast::APP, RESTART_TOAST);
        cx.notify();
    }

    fn autopilot_restart_now(&mut self, cx: &mut Context<Self>) {
        // Postponed or already handled: no need to read the board.
        if self.host.autopilot.restart_at.is_none() {
            return;
        }
        let quiet = self.quiet(true, cx);
        match self.host.restart_now(|| quiet) {
            RestartNow::Skip => {}
            RestartNow::Cancelled(_) => self.toasts.dismiss(crate::toast::APP, RESTART_TOAST),
            // `restart` saves once (card #335).
            RestartNow::Go => cx.defer(crate::restart),
        }
    }

    /// What the window knows about being quiet, added to what the host knows ([`Host::quiet_base`]).
    fn quiet(&self, fresh_board: bool, cx: &Context<Self>) -> Quiet {
        let typed = !self.composer.read(cx).value().trim().is_empty();
        Quiet { typed_text: typed, popup_open: self.slash_open || self.chat_find_open || self.design_pick.is_some(), ..self.host.quiet_base(fresh_board) }
    }

    /// A macOS notification (and a log line) for something that needs the person.
    fn notify_user(&self, title: &str, body: &str, card: i64) {
        if self.notifications {
            crate::notify::post(&crate::notify::Note { title: title.into(), body: body.into(), target: crate::notify::Target::Card(card) });
        }
    }
}
#[cfg(test)]
mod tests {
    #[allow(clippy::wildcard_imports)]
    use moe_host::orchestra::autopilot::*;
    use super::*;
    use std::path::PathBuf;
    use std::time::Instant;
    use moe_host::orchestra::state::ProjectProbe;
    use std::collections::{HashMap, HashSet};
    use std::time::Duration;
    use moe_host::orchestra::state::{Autopilot, PROBE_MAX_AGE};
    use std::cell::Cell;

    /// A store that only counts the queries a tick makes.
    struct Fake {
        cards: Vec<Card>,
        reads: Cell<usize>,
    }

    impl TickSource for Fake {
        fn cards(&self) -> moe_db::Result<Vec<Card>> {
            self.reads.set(self.reads.get() + 1);
            Ok(self.cards.clone())
        }
        fn revs(&self, _: &[i64]) -> moe_db::Result<HashMap<(i64, String), String>> {
            self.reads.set(self.reads.get() + 1);
            Ok(HashMap::new())
        }
        fn open_blockers(&self, ids: &[i64]) -> moe_db::Result<HashMap<i64, Vec<(i64, String)>>> {
            self.reads.set(self.reads.get() + 1);
            Ok(ids.iter().map(|id| (*id, vec![(0, "building".to_string())])).collect())
        }
        fn events_of_kind(&self, ids: &[i64], kind: &str, _: Option<&str>) -> moe_db::Result<HashMap<i64, Vec<moe_db::CardEvent>>> {
            self.reads.set(self.reads.get() + 1);
            Ok(ids.iter().map(|id| (*id, vec![moe_db::CardEvent { id: *id, card_id: *id, at: 0, kind: kind.into(), text: format!("t{id}") }])).collect())
        }
    }

    fn board(n: i64) -> Vec<Card> {
        (1..=n).map(|id| Card { id, project: "/p".into(), lane: ["inbox", "ready", "building", "done"][(id % 4) as usize].into(), ..Default::default() }).collect()
    }

    /// The reads of a tick do not grow with the board: 5 queries for 4 cards and for 4000.
    #[test]
    fn a_tick_reads_a_constant_number_of_times_whatever_the_card_count() {
        let counts: Vec<usize> = [4, 40, 4000]
            .into_iter()
            .map(|n| {
                let fake = Fake { cards: board(n), reads: Cell::new(0) };
                let reads = load_tick(&fake).unwrap();
                assert_eq!(reads.cards.len(), n as usize);
                assert!(!reads.briefs.is_empty() && !reads.proposed.is_empty() && !reads.blockers.is_empty());
                fake.reads.get()
            })
            .collect();
        assert_eq!(counts, [5, 5, 5], "one read per kind of data, not per card");
    }

    #[test]
    fn wip_counts_workers_in_building_and_needs_you_only() {
        let c = |lane: &str, key: Option<&str>| Card { lane: lane.into(), session_key: key.map(Into::into), ..Default::default() };
        assert_eq!(wip_of(&[c("building", Some("k")), c("needs_you", Some("k")), c("validating", Some("k")), c("building", None), c("inbox", None)]), 2);
    }

    /// MCP tools reuse a tick's readings only while they are recent, and only when the tick really read them.
    #[test]
    fn recent_readings_are_reused_only_when_fresh_and_read() {
        let mut a = Autopilot::default();
        let p = PathBuf::from("/p");
        a.probes.insert(p.clone(), ProjectProbe { checked: true, head: "develop".into(), ..ProjectProbe::default() });
        assert_eq!(a.recent_head(&p), None, "no tick has finished");
        a.probed_at = Some(Instant::now());
        assert_eq!(a.recent_head(&p).as_deref(), Some("develop"));
        a.probes.insert(p.clone(), ProjectProbe::default());
        assert_eq!(a.recent_head(&p), None, "git was not read at that tick");
        assert_eq!(a.recent_data_free(), None);
        a.data_free = Some((Some(5 << 30), Instant::now()));
        assert_eq!(a.recent_data_free(), Some(5 << 30));
        a.data_free = Some((Some(5 << 30), Instant::now().checked_sub(PROBE_MAX_AGE * 2).unwrap()));
        assert_eq!(a.recent_data_free(), None, "stale: read again");
    }

    fn cand(id: i64, urgent: bool, at: i64) -> Candidate {
        Candidate { id, urgent, created_at: at, blocked: false, held: false }
    }

    #[test]
    fn the_picker_takes_urgent_first_then_the_oldest() {
        assert_eq!(next_card(&[cand(1, false, 20), cand(2, false, 10), cand(3, true, 30)]), Some(3));
        assert_eq!(next_card(&[cand(1, false, 20), cand(2, false, 10)]), Some(2));
        assert_eq!(next_card(&[cand(5, false, 10), cand(4, false, 10)]), Some(4), "ties by id");
        assert_eq!(next_card(&[]), None);
    }

    #[test]
    fn the_picker_skips_blocked_and_held_cards() {
        let blocked = Candidate { blocked: true, ..cand(1, true, 1) };
        let held = Candidate { held: true, ..cand(2, true, 2) };
        assert_eq!(next_card(&[blocked.clone(), held.clone(), cand(3, false, 3)]), Some(3));
        assert_eq!(next_card(&[blocked, held]), None);
    }

    #[test]
    fn the_restart_waits_for_a_quiet_moment() {
        let quiet = Quiet { idle: Duration::from_secs(121), typed_text: false, popup_open: false, youngest_agent: Some(Duration::from_secs(300)), integrating: false, validating: false };
        assert_eq!(restart_guard(&quiet), Ok(()));
        assert_eq!(restart_guard(&Quiet { youngest_agent: None, ..quiet }), Ok(()));
        assert_eq!(restart_guard(&Quiet { idle: Duration::from_secs(119), ..quiet }), Err(NotYet::Active));
        assert_eq!(restart_guard(&Quiet { typed_text: true, ..quiet }), Err(NotYet::TypedText));
        assert_eq!(restart_guard(&Quiet { popup_open: true, ..quiet }), Err(NotYet::Popup));
        assert_eq!(restart_guard(&Quiet { youngest_agent: Some(Duration::from_secs(60)), ..quiet }), Err(NotYet::FreshAgent));
        assert_eq!(restart_guard(&Quiet { integrating: true, ..quiet }), Err(NotYet::Integrating), "an integrate's gates must not be killed");
        assert_eq!(restart_guard(&Quiet { validating: true, ..quiet }), Err(NotYet::Validating), "a card's gates or reviewer are running");
    }

    #[test]
    fn the_setting_defaults_to_on_only_with_an_orchestrator() {
        assert!(setting_value(None, true));
        assert!(!setting_value(None, false));
        assert!(!setting_value(Some("0"), true), "an explicit off wins");
        assert!(setting_value(Some("1"), false), "an explicit on wins");
        assert!(!setting_value(Some(""), false));
    }

    #[test]
    fn a_session_key_tells_its_age() {
        let fresh = moe_host::store::new_key();
        assert!(age_from_key(&fresh).unwrap() < Duration::from_secs(5));
        assert_eq!(age_from_key("not hex"), None);
    }

    #[test]
    fn integrate_waits_for_a_clean_checkout_on_the_base_branch() {
        assert_eq!(checkout_blocker("develop", Some("develop"), false), None);
        assert_eq!(checkout_blocker("main", None, false), None, "no base set: the integrate tool decides");
        assert!(checkout_blocker("feature", Some("develop"), false).is_some());
        assert!(checkout_blocker("develop", Some("develop"), true).is_some());
    }

    #[test]
    fn a_failed_spawn_is_not_retried_until_the_card_leaves_the_inbox() {
        let mut failed: HashSet<i64> = [7, 8].into();
        forget_moved(&mut failed, [7, 9].into_iter());
        assert_eq!(failed, [7].into(), "8 left the inbox");
        let held = Candidate { held: failed.contains(&7), ..cand(7, true, 1) };
        assert_eq!(next_card(&[held, cand(9, false, 2)]), Some(9));
    }

    #[test]
    fn only_integratable_ready_cards_hold_things_back() {
        let card = |id, lane: &str, branch: Option<&str>| Card { id, lane: lane.into(), branch: branch.map(Into::into), ..Card::default() };
        let cards = [card(1, "ready", Some("b")), card(2, "ready", None), card(3, "building", Some("b"))];
        assert!(ready_waiting(&cards, |_| false));
        assert!(!ready_waiting(&cards, |id| id == 1), "blocked by an open dependency");
        assert!(!ready_waiting(&cards[1..], |_| false), "no branch, nothing to merge");
    }

    #[test]
    fn a_restart_applies_only_what_the_build_contained() {
        let mut landed = vec![1, 2, 3];
        drain_built(&mut landed, 2);
        assert_eq!(landed, vec![3], "the card that landed during the announce waits for the next build");
        drain_built(&mut landed, 9);
        assert_eq!(landed, Vec::<i32>::new());
    }

    #[test]
    fn a_build_is_stale_when_a_card_landed_during_it() {
        assert!(build_covers(2, 2));
        assert!(!build_covers(3, 2));
    }

    #[test]
    fn low_disk_is_under_the_configured_minimum() {
        let min = FREE_MARGIN_BYTES + WORKER_COST_BYTES;
        assert!(!disk_ok(min - 1, min));
        assert!(disk_ok(min, min));
        let d = moe_tmp::TempPath::new("moe-minfree", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        assert_eq!(min_free_bytes(&d), min, "default: the worker cost plus 2 GB");
        std::fs::write(d.join(".moe/worktree.toml"), "min_free_gb = 9\n").unwrap();
        assert_eq!(min_free_bytes(&d), 9 << 30);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn integrate_waits_for_room_and_for_growth_after_enospc() {
        let (min, gb) = (5 << 30, 1u64 << 30);
        assert!(integrate_waits(Some(4 * gb), min, None), "below the minimum");
        assert!(!integrate_waits(Some(6 * gb), min, None));
        assert!(integrate_waits(Some(6 * gb), min, Some(6 * gb)), "above the minimum but ENOSPC at the same free space: no loop");
        assert!(!integrate_waits(Some(7 * gb), min, Some(6 * gb)), "space grew: retry");
        assert!(!integrate_waits(None, min, Some(6 * gb)), "unreadable free space never blocks");
    }

    #[test]
    fn the_snapshot_decides_the_checkout_blocker_like_the_inputs_do() {
        let probe = |head: &str, base: Option<&str>, dirty| ProjectProbe { head: head.into(), base: base.map(Into::into), dirty, ..ProjectProbe::default() };
        assert_eq!(probe("develop", Some("develop"), false).blocker(), None);
        assert_eq!(probe("feature", Some("develop"), false).blocker(), checkout_blocker("feature", Some("develop"), false));
        assert!(probe("develop", Some("develop"), true).blocker().is_some());
        assert_eq!(probe("", None, false).blocker(), None, "no base set: the integrate tool decides");
    }

    #[test]
    fn a_missing_or_unchecked_probe_still_counts_as_pending() {
        assert!(ProjectProbe::clean_or_unknown(None), "no tick yet");
        let unchecked = ProjectProbe { base: Some("develop".into()), ..ProjectProbe::default() };
        assert!(unchecked.blocker().is_some() && ProjectProbe::clean_or_unknown(Some(&unchecked)), "taken with no ready card");
        let dirty = ProjectProbe { checked: true, head: "develop".into(), base: Some("develop".into()), dirty: true, ..ProjectProbe::default() };
        assert!(!ProjectProbe::clean_or_unknown(Some(&dirty)), "a checked dirty checkout is a real blocker");
        let clean = ProjectProbe { dirty: false, ..dirty };
        assert!(ProjectProbe::clean_or_unknown(Some(&clean)));
    }

    #[test]
    fn a_project_without_ready_cards_costs_no_git() {
        let dir = std::env::temp_dir().join("moe-no-such-project-243");
        let probe = ProjectProbe::gather(&ProbeRequest { project: dir, base: Some("develop".into()), has_ready: false });
        assert!(!probe.checked && probe.head.is_empty() && !probe.dirty);
    }

    #[test]
    fn an_unreadable_checkout_with_a_ready_card_blocks_the_integrate() {
        let dir = std::env::temp_dir().join("moe-no-such-project-243");
        let probe = ProjectProbe::gather(&ProbeRequest { project: dir, base: Some("develop".into()), has_ready: true });
        assert!(probe.blocker().is_some());
    }

    #[test]
    fn the_moe_project_is_the_one_with_crates_moe_and_bundle_sh() {
        let d = moe_tmp::TempPath::new("moe-selfupdate", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("crates/moe")).unwrap();
        assert!(!is_moe_project(&d));
        std::fs::write(d.join("bundle.sh"), "").unwrap();
        assert!(is_moe_project(&d));
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// Whether a `spawn_worker_now` reply describes a created session (a gate hold is plain text, not that JSON).
fn reply_has_session(reply: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(reply).is_ok_and(|v| v["session_id"].as_str().is_some_and(|k| !k.is_empty()))
}

#[cfg(test)]
mod reply_tests {
    use super::reply_has_session;

    #[test]
    fn only_a_reply_with_a_session_counts_as_spawned() {
        assert!(reply_has_session(r#"{"session_id":"abc","card":1}"#));
        assert!(!reply_has_session(r#"{"session_id":"","card":1}"#));
        assert!(!reply_has_session("Held: the consequences need an answer"));
    }
}
