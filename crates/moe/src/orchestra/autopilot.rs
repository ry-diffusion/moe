use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use gpui::Context;
use moe_db::Card;
use moe_plugins::wit_ui::{Button, Color, Notification, Progress};
use serde_json::json;
use crate::app::Moe;
use crate::store;
use super::{base_branch, project_key, short, wip_limit};
use moe_host::orchestra::state::ProjectProbe;
use moe_host::orchestra::consequences::ConsequencesExt as _;
use moe_host::orchestra::autopilot::{is_moe_project, autopilot_enabled, load_tick, DbSource, Snapshot, ProbeExt, TickReads, ProbeRequest, integrate_waits, wip_of, disk_ok, forget_moved, Candidate, next_card, brief_of, restart_guard, ANNOUNCE, RESTART_TOAST, build_covers, POSTPONE, drain_built, ready_waiting, Quiet, age_from_key, IDLE_BEFORE_RESTART};

impl Moe {
    /// A card landed on the base branch of an Autopilot project; counted for the batch toast
    /// and, for the Moe project, for the rebuild.
    pub(super) fn autopilot_landed(&mut self, id: i64, project: &Path) {
        if !self.autopilot_on(project) {
            return;
        }
        let title = store::read("card", |db| db.card(id)).map_or_default(|c| c.title);
        self.host.autopilot.landed.push((id, title, is_moe_project(project)));
        // A new landing makes a finished build stale (unless its restart is already announced).
        if self.host.autopilot.restart_at.is_none() {
            self.host.autopilot.built = None;
        }
        tracing::info!(card = id, "autopilot: card landed");
    }

    fn autopilot_on(&self, project: &Path) -> bool {
        autopilot_enabled(project, self.coordinator(project).is_some())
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

    fn skip(&mut self, project: &Path, why: &str) {
        if self.host.autopilot.last_skip.insert(project_key(project), why.into()).as_deref() != Some(why) {
            tracing::info!(project = %project.display(), why, "autopilot: skipped");
        }
    }

    /// Every minute and after each board change. One batched read (cards, report revisions, blockers,
    /// design holds) and the slow probes (git, `df`) run in background tasks; the decisions then run on
    /// the main thread over those two snapshots, without touching the database again.
    pub fn autopilot_tick(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.host.autopilot.ticking, true) {
            self.host.autopilot.rerun = true;
            return;
        }
        super::tmp_sweep::sweep_if_due();
        cx.spawn(async move |this, cx| {
            let reads = store::read_async("autopilot tick", |db| load_tick(&DbSource(db))).await.unwrap_or_default();
            let reads = Arc::new(reads);
            let task_reads = reads.clone();
            let wanted = this
                .update(cx, |this, cx| {
                    this.ensure_consequences(&task_reads.cards, &task_reads.revs, cx);
                    this.probe_requests(&task_reads)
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

    /// The projects Autopilot works on, from the tick's cards (no DB read).
    fn probe_requests(&self, reads: &TickReads) -> Vec<ProbeRequest> {
        let mut projects: Vec<&str> = reads.cards.iter().map(|c| c.project.as_str()).collect();
        projects.sort_unstable();
        projects.dedup();
        projects
            .into_iter()
            .map(PathBuf::from)
            .filter(|p| p.is_dir() && self.autopilot_on(p) && !super::is_worker_worktree(p))
            .map(|project| {
                let key = project_key(&project);
                let has_ready = reads.cards.iter().any(|c| c.project == key && c.lane == "ready");
                ProbeRequest { base: base_branch(&project), project, has_ready }
            })
            .collect()
    }

    fn autopilot_decide(&mut self, snapshot: Snapshot, reads: &TickReads, cx: &mut Context<Self>) {
        let Snapshot { probes, data_free } = snapshot;
        self.host.autopilot.probes = probes;
        self.host.autopilot.probed_at = Some(Instant::now());
        self.host.autopilot.data_free = Some((data_free, Instant::now()));
        let projects: Vec<PathBuf> = self.host.autopilot.probes.keys().cloned().collect();
        for project in projects {
            // The project may have switched autopilot off while the snapshot was gathered.
            if self.autopilot_on(&project) {
                self.autopilot_project(&project, reads, data_free, cx);
            }
        }
        self.autopilot_restart(cx);
    }

    fn autopilot_project(&mut self, project: &Path, reads: &TickReads, data_free: Option<u64>, cx: &mut Context<Self>) {
        let Some(probe) = self.host.autopilot.probes.get(project).cloned() else { return };
        let key = project_key(project);
        let mut cards: Vec<Card> = reads.cards.iter().filter(|c| c.project == key).cloned().collect();
        // a. integrate one ready card at a time, only into a clean checkout on the base branch:
        // a refused integrate would otherwise send the ready card back to building.
        // The gates run in the project checkout: its volume counts, not Moe's data volume.
        let low_disk = integrate_waits(probe.free, probe.integrate_min_free, self.host.autopilot.nospace_free);
        if !low_disk {
            self.host.autopilot.nospace_free = None;
        }
        let blocker = probe.blocker();
        if let Some(why) = blocker.filter(|_| cards.iter().any(|c| c.lane == "ready")) {
            self.skip(project, why);
        } else if low_disk && cards.iter().any(|c| c.lane == "ready") {
            // The gates would run out of space halfway: wait for room instead.
            self.skip(project, "low disk: integrate waits");
        } else if self.host.integrating.is_none()
            && let Some(c) = cards.iter().find(|c| c.lane == "ready" && c.branch.is_some() && moe_host::orchestra::consequences::ready_diff_revision_in(c, &self.host.consequences, &reads.revs).is_some() && reads.blockers.get(&c.id).is_none_or(Vec::is_empty))
        {
            match self.board_tool("integrate", &json!({"project": project, "card": c.id}), None, cx) {
                Ok(m) => tracing::info!(card = c.id, "autopilot: integrating: {m}"),
                Err(e) => self.skip(project, &format!("integrate #{}: {}", c.id, short(&e, 160))),
            }
        }
        // c. spawn into free slots
        let limit = wip_limit(project);
        if wip_of(&cards) >= limit || !cards.iter().any(|c| c.lane == "inbox") {
            return;
        }
        if base_branch(project).is_none() {
            return self.skip(project, "no base branch set");
        }
        // d. disk
        let min = probe.min_free;
        if let Some(free) = data_free.filter(|f| !disk_ok(*f, min)) {
            if !self.host.autopilot.disk_low {
                self.host.autopilot.disk_low = true;
                tracing::warn!(free, "autopilot: low disk; not starting workers");
                let body = self.i18n.ta("autopilot-disk-low-body", &[("gb", ((free >> 30) as i64).into()), ("need", ((min >> 30) as i64).into())]);
                let title = self.i18n.t("autopilot-disk-low");
                self.notify_user(&title, &body, 0);
                self.notify("autopilot-disk-low", Notification { title, body: Some(body), color: Color::Amber, progress: Progress::None, sticky: true, buttons: vec![] });
            }
            return self.skip(project, "low disk");
        }
        if std::mem::take(&mut self.host.autopilot.disk_low) {
            tracing::info!("autopilot: disk space is back; resuming");
            self.toasts.dismiss(crate::toast::APP, "autopilot-disk-low");
        }
        for _ in 0..limit {
            if wip_of(&cards) >= limit {
                break;
            }
            // The first pass reads the tick's cards; a spawn refreshes the cache (board_changed), which later passes read.
            let fresh = cards.clone();
            forget_moved(&mut self.host.autopilot.spawn_failed, fresh.iter().filter(|c| c.lane == "inbox").map(|c| c.id));
            let pending_ids: std::collections::HashSet<i64> = fresh.iter().filter(|c| self.host.consequences.pending(c, &reads.revs)).map(|c| c.id).collect();
            let report_pending = |c: &moe_db::Card| pending_ids.contains(&c.id);
            let cands: Vec<Candidate> = fresh
                .iter()
                .filter(|c| c.lane == "inbox" && c.session_key.is_none())
                .map(|c| Candidate {
                    id: c.id,
                    urgent: c.urgent,
                    created_at: c.created_at,
                    blocked: reads.blockers.get(&c.id).is_some_and(|b| !b.is_empty()),
                    held: self.host.autopilot.spawn_failed.contains(&c.id) || report_pending(c) || reads.proposed.contains(&c.id),
                })
                .collect();
            // A card without its report waits for the orchestrator; it is told once.
            let held: Vec<i64> = fresh.iter().filter(|c| c.lane == "inbox" && c.session_key.is_none() && report_pending(c)).map(|c| c.id).filter(|id| cands.iter().any(|k| k.id == *id && !k.blocked) && !self.host.autopilot.spawn_failed.contains(id) && !reads.proposed.contains(id)).collect();
            for id in held {
                if self.host.autopilot.held_told.insert(id) {
                    tracing::info!(card = id, "autopilot: held until its consequences report is ready");
                    let why = "its report is not ready. Moe will not start it without a report; retry spawn_worker once it appears, or disable the consequences gate.";
                    self.notify_coordinator(project, format!("Autopilot: card #{id} is held: {why}"), false, cx);
                }
            }
            // A card without a brief waits for the orchestrator; it is told once.
            let mut cands = cands;
            let id = loop {
                let Some(id) = next_card(&cands) else { return };
                if brief_of(&fresh, id, &reads.briefs).is_some() {
                    break id;
                }
                if self.host.autopilot.briefless_told.insert(id) {
                    tracing::info!(card = id, "autopilot: no brief stored; leaving the card for the orchestrator");
                    self.notify_coordinator(project, format!("Autopilot: card #{id} has no brief yet; Autopilot will not start it. Spawn it yourself with spawn_worker (its brief is then kept for re-spawns)."), false, cx);
                }
                cands.retain(|c| c.id != id);
            };
            let brief = brief_of(&fresh, id, &reads.briefs).unwrap_or_default();
            match self.spawn_worker_now(project, &json!({"project": project, "card": id, "brief": brief}), None, data_free, cx) {
                // The lease lands a moment later; the cards cache already shows the holder, so the loop sees the slot taken.
                Ok(_) => {
                    tracing::info!(card = id, "autopilot: worker spawned from the stored brief");
                    cards = self.project_cards(project);
                }
                Err(e) => return self.skip(project, &format!("spawn #{id}: {}", short(&e, 160))),
            }
        }
    }

    /// The batch toast, bundle.sh and the guarded restart (Moe's own project only).
    fn autopilot_restart(&mut self, cx: &mut Context<Self>) {
        // Other projects: one batch toast once nothing else is waiting to merge.
        if self.host.integrating.is_none() && self.host.autopilot.landed.iter().any(|l| !l.2) && !self.integration_pending(None) {
            let (rest, mine): (Vec<_>, Vec<_>) = std::mem::take(&mut self.host.autopilot.landed).into_iter().partition(|l| l.2);
            self.host.autopilot.landed = rest;
            self.landed_toast(&mine);
        }
        if !self.host.autopilot.landed.iter().any(|l| l.2) {
            return;
        }
        let Some(project) = self.moe_project() else { return };
        let quiet_board = self.host.integrating.is_none() && !self.integration_pending(Some(&project));
        if self.host.autopilot.built.is_none() && !self.host.autopilot.bundling && quiet_board {
            self.host.autopilot.bundling = true;
            let n = self.host.autopilot.landed.len();
            tracing::info!(n, "autopilot: running bundle.sh in the background");
            let dir = project.clone();
            cx.spawn(async move |this, cx| {
                let r = cx
                    .background_executor()
                    .spawn(async move { std::process::Command::new("./bundle.sh").current_dir(&dir).output().map_err(|e| e.to_string()).and_then(|o| if o.status.success() { Ok(()) } else { Err(short(&String::from_utf8_lossy(&o.stderr), 400)) }) })
                    .await;
                let _ = this.update(cx, |this, cx| this.bundle_done(n, r, cx));
            })
            .detach();
        }
        let Some(n) = self.host.autopilot.built else { return };
        if self.host.autopilot.restart_at.is_some() || self.host.autopilot.postponed_until.is_some_and(|t| Instant::now() < t) {
            return;
        }
        match restart_guard(&self.quiet(false, cx)) {
            Ok(()) => {
                tracing::info!(n, "autopilot: announcing the restart in 30 s");
                self.host.autopilot.restart_at = Some(Instant::now() + ANNOUNCE);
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
            Err(why) => tracing::debug!(?why, "autopilot: restart waits for a quiet moment"),
        }
    }

    fn bundle_done(&mut self, n: usize, r: Result<(), String>, cx: &mut Context<Self>) {
        self.host.autopilot.bundling = false;
        match r {
            Ok(()) => {
                tracing::info!(n, "autopilot: bundle.sh succeeded");
                if !build_covers(self.host.autopilot.landed.len(), n) {
                    // A card landed while it ran: it is not in this build; build again.
                    tracing::info!(n, landed = self.host.autopilot.landed.len(), "autopilot: more cards landed during the build; rebuilding");
                    cx.notify();
                    return;
                }
                self.host.autopilot.built = Some(n);
                let landed = self.host.autopilot.landed.clone();
                self.landed_toast(&landed);
            }
            Err(e) => {
                tracing::warn!(error = %e, "autopilot: bundle.sh failed; not restarting");
                self.host.autopilot.landed.clear();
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
        tracing::info!("autopilot: restart postponed 15 minutes");
        self.host.autopilot.restart_at = None;
        self.host.autopilot.postponed_until = Some(Instant::now() + POSTPONE);
        self.toasts.dismiss(crate::toast::APP, RESTART_TOAST);
        cx.notify();
    }

    fn autopilot_restart_now(&mut self, cx: &mut Context<Self>) {
        // Postponed in the meantime (restart_at cleared), or something started: skip this round.
        if self.host.autopilot.restart_at.take().is_none() {
            return;
        }
        if let Err(why) = restart_guard(&self.quiet(true, cx)) {
            tracing::info!(?why, "autopilot: restart cancelled, the app is busy again");
            self.toasts.dismiss(crate::toast::APP, RESTART_TOAST);
            return;
        }
        tracing::info!("autopilot: restarting to apply the new build");
        // Only what the build contained is applied; later landings stay for the next build.
        let n = self.host.autopilot.built.take().unwrap_or_default();
        drain_built(&mut self.host.autopilot.landed, n);
        // `restart` saves once (card #335).
        cx.defer(crate::restart);
    }

    /// A ready card Autopilot will integrate (its project is on, the card unblocked, the checkout clean on the base branch):
    /// the only kind worth waiting for before a build or a batch toast.
    fn integration_pending(&self, only: Option<&Path>) -> bool {
        // From the board caches (refreshed on every card change): this only decides whether to wait or to announce.
        self.cards_project_paths().into_iter().filter(|p| only.is_none_or(|o| o == p.as_path()) && p.is_dir() && self.autopilot_on(p)).any(|p| {
            let clean = ProjectProbe::clean_or_unknown(self.host.autopilot.probes.get(&p));
            clean && ready_waiting(&self.project_cards(&p), |id| self.host.card_meta.get(&id).is_none_or(|m| !m.blockers.is_empty()))
        })
    }

    /// The Moe project among the projects Autopilot works on, if any.
    fn moe_project(&self) -> Option<PathBuf> {
        self.cards_project_paths().into_iter().find(|p| is_moe_project(p) && self.autopilot_on(p))
    }

    /// Every project with a card, sorted, from the cards cache.
    fn cards_project_paths(&self) -> Vec<PathBuf> {
        let mut projects: Vec<&str> = self.host.cards_sorted.iter().map(|c| c.project.as_str()).collect();
        projects.sort_unstable();
        projects.dedup();
        projects.into_iter().map(PathBuf::from).collect()
    }

    /// `fresh_board`: ask the database whether a card is validating (the restart itself); otherwise the
    /// cards cache answers (the announcement, which `autopilot_restart_now` checks again).
    fn quiet(&self, fresh_board: bool, cx: &Context<Self>) -> Quiet {
        let now = Instant::now();
        let typed = !self.composer.read(cx).value().trim().is_empty();
        let youngest = self
            .host.sessions
            .iter()
            .filter(|s| matches!(s.role.as_str(), "worker" | "reviewer") && !s.archived && s.client.is_some())
            .filter_map(|s| age_from_key(&s.key))
            .min();
        Quiet {
            idle: self.host.autopilot.last_input.map_or(IDLE_BEFORE_RESTART, |t| now.duration_since(t)),
            typed_text: typed,
            popup_open: self.slash_open || self.chat_find_open || self.design_pick.is_some(),
            youngest_agent: youngest,
            integrating: self.host.integrating.is_some(),
            validating: if fresh_board { store::read("cards", |db| db.cards(None)).unwrap_or_default().iter().any(|c| c.lane == "validating") } else { self.host.cards_sorted.iter().any(|c| c.lane == "validating") },
        }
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
        use super::*;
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
        let fresh = crate::store::new_key();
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
