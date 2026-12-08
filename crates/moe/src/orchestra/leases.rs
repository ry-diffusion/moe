use std::path::PathBuf;

use gpui::Context;

use crate::app::Moe;
use crate::store;
use super::{AGENT_TTL, LEASE};

/// Whether an active session keeps its card's lease alive: the worker that holds it, or the
/// reviewer while the card is in validating (gates and review can outlast the lease).
fn keeps_lease(role: &str, lane: &str, holder: Option<&str>, key: &str) -> bool {
    match role {
        "worker" => holder == Some(key),
        "reviewer" => lane == "validating",
        _ => false,
    }
}

/// Whether a worker or reviewer's agent process (holder + moe acp + claude/codex + MCPs)
/// should be shut down now to save memory/CPU while keeping the session resumable.
pub(crate) fn should_stop_finished_agent(
    role: &str,
    card_lane: Option<&str>,
    running: bool,
    connecting: bool,
    tasks_running: bool,
    awake: bool,
    has_queued: bool,
) -> bool {
    if running || connecting || tasks_running || awake || has_queued {
        return false;
    }
    match role {
        "worker" => card_lane != Some("building"),
        "reviewer" => card_lane != Some("validating"),
        _ => false,
    }
}

/// Whether a stopped worker/reviewer is archived on its own: its role is over (worker: card in
/// ready/done; reviewer: card out of validating), nothing is pending, and the user did not
/// unarchive it by hand after an earlier automatic archive.
pub(crate) fn should_auto_archive(enabled: bool, role: &str, card_lane: Option<&str>, archived: bool, user_kept: bool, busy: bool) -> bool {
    if !enabled || archived || user_kept || busy {
        return false;
    }
    match role {
        "worker" => matches!(card_lane, Some("ready" | "done")),
        "reviewer" => card_lane.is_some_and(|l| l != "validating"),
        _ => false,
    }
}

/// Whether an automatically archived worker comes back because its card needs it again
/// (`needs_you`/`building`). Reviewers are one per round, so they only return on a message.
pub(crate) fn should_auto_unarchive(role: &str, card_lane: Option<&str>, auto_archived: bool) -> bool {
    auto_archived
        && match role {
            "worker" => matches!(card_lane, Some("building" | "needs_you")),
            _ => false,
        }
}

/// Why a session is archived, kept in the settings table: `auto` (Moe archived it) or `kept`
/// (the user unarchived it after that, so Moe leaves it alone).
fn archive_flag(key: &str) -> Option<String> {
    store::setting(&format!("autoarch:{key}"))
}

fn set_archive_flag(key: &str, v: &str) {
    store::set_setting("archive flag", &format!("autoarch:{key}"), v);
}

/// A manual archive toggle: archiving clears the automatic state, unarchiving an automatic
/// archive remembers the user's choice.
pub(crate) fn note_manual_archive(key: &str, now_archived: bool) {
    match (now_archived, archive_flag(key).as_deref()) {
        (true, Some(f)) if !f.is_empty() => set_archive_flag(key, ""),
        (false, Some("auto")) => set_archive_flag(key, "kept"),
        _ => {}
    }
}

/// Pending work shields an idle agent only this long: a queue that never drains is a bug, not a reason to live forever.
pub(crate) const PENDING_TTL_CAP: std::time::Duration = std::time::Duration::from_secs(AGENT_TTL.as_secs() * 4);

/// Whether an idle agent should be stopped: queued or buffered messages keep it alive up to
/// `PENDING_TTL_CAP`; a sleeping account (`asleep` = its reset is still in the future) keeps it alive
/// without a cap, since a quota-reset wait is legitimately long.
pub(crate) fn ttl_expired(idle: std::time::Duration, has_pending: bool, asleep: bool) -> bool {
    !asleep && idle > AGENT_TTL && (!has_pending || idle > PENDING_TTL_CAP)
}

impl Moe {
    /// Brings an automatically archived session back (before a message reaches it).
    pub fn auto_unarchive(&mut self, sid: u64, cx: &mut Context<Self>) {
        let Some(s) = self.sessions.iter_mut().find(|s| s.id == sid && s.archived) else { return };
        if archive_flag(&s.key).as_deref() != Some("auto") {
            return;
        }
        tracing::info!(sid, key = %s.key, "auto-unarchived: it needs something again");
        s.archived = false;
        set_archive_flag(&s.key, "");
        self.save(sid);
        cx.notify();
    }

    /// The card of a worker/reviewer moved: its automatically archived sessions come back if it needs them.
    pub fn auto_unarchive_for_card(&mut self, card_id: i64, lane: &str, cx: &mut Context<Self>) {
        let ids: Vec<u64> = self
            .sessions
            .iter()
            .filter(|s| s.card_id == Some(card_id) && s.archived && should_auto_unarchive(&s.role, Some(lane), archive_flag(&s.key).as_deref() == Some("auto")))
            .map(|s| s.id)
            .collect();
        for id in ids {
            self.auto_unarchive(id, cx);
        }
    }

    /// Every minute: renew leases of workers that are active, expire silent ones, and stop
    /// agents idle past `AGENT_TTL` (the next message reconnects and resumes them).
    pub fn leases_tick(&mut self, cx: &mut Context<Self>) {
        self.keep_awake_tick();
        let now = std::time::SystemTime::now();
        let idle_on = self.idle_compaction_enabled;
        // Idle compaction: fire before the 1h prompt cache expires (at 90% = 54m), and keep
        // sessions armed for idle compaction alive past AGENT_TTL until they compact.
        let mut to_compact: Vec<u64> = vec![];
        let mut any_scheduled = false;
        for s in &self.sessions {
            // Asleep (plan limit out): a /compact would spend rounds against the limit.
            if self.is_asleep(s) {
                continue;
            }
            match s.idle_compact_state(idle_on, self.limits_for(s.agent, s.profile_id.as_deref()), now) {
                crate::session::IdleCompactState::Scheduled(at) if now >= at => to_compact.push(s.id),
                crate::session::IdleCompactState::Scheduled(_) => any_scheduled = true,
                _ => {}
            }
        }
        for sid in to_compact {
            self.start_idle_compaction(sid, cx);
        }
        // Not while background tasks run (results come back to this agent) or while idle compaction is armed/running.
        let now_secs = moe_db::now();
        // Asleep only while the reset is still ahead: a stale or missing entry gets no shelter from the TTL.
        let asleep_keys: Vec<bool> = self.sessions.iter().map(|s| self.sleep_until_of(s).is_some_and(|u| u > now_secs)).collect();
        let limits_by_sid: std::collections::HashMap<u64, Option<crate::limits::PlanLimits>> =
            self.sessions.iter().map(|s| (s.id, self.limits_for(s.agent, s.profile_id.as_deref()).cloned())).collect();
        for (s, asleep) in self.sessions.iter_mut().zip(asleep_keys).filter(|(s, _)| {
            s.client.is_some()
                && !s.working()
                && !s.t.tasks_running()
                && !matches!(
                    s.idle_compact_state(idle_on, limits_by_sid.get(&s.id).and_then(Option::as_ref), now),
                    crate::session::IdleCompactState::Scheduled(_) | crate::session::IdleCompactState::Running
                )
        }) {
            let idle = now.duration_since(s.last_activity).unwrap_or_default();
            let has_pending = !s.queued.is_empty() || !s.queue.is_empty();
            if ttl_expired(idle, has_pending, asleep) {
                if has_pending {
                    tracing::warn!(sid = s.id, key = %s.key, queued = s.queued.len(), queue = s.queue.len(), idle_secs = idle.as_secs(), "queue never drained: stopping the agent at the pending-work TTL cap");
                }
                tracing::info!(sid = s.id, key = %s.key, "agent idle past its TTL; stopping it (resumes on the next message)");
                crate::app::stop_agent(s);
                s.client = None;
                s.acp_id = None;
            }
        }
        self.stop_finished_agents(None, cx);
        if any_scheduled {
            cx.notify();
        }
        self.wake_due(cx);
        // A sleeping agent's workers keep their lease: silence while the quota is out is not abandonment.
        let asleep = |s: &crate::session::Session| self.is_asleep(s);
        // Waiting on its own background task counts, capped so a task that never ends still loses the card.
        let waits_on_task = |s: &crate::session::Session| s.client.is_some() && s.t.tasks_running() && now.duration_since(s.last_activity).is_ok_and(|d| d < 2 * LEASE);
        let mut beats: Vec<(i64, i64)> = vec![];
        for s in self.sessions.iter().filter(|s| matches!(s.role.as_str(), "worker" | "reviewer") && moe_core::sleep::renews_lease(s.running, s.connecting, asleep(s), waits_on_task(s))) {
            if let Some(c) = s.card_id.and_then(|c| self.cached_card(c))
                && keeps_lease(&s.role, &c.lane, c.session_key.as_deref(), &s.key)
            {
                beats.push((c.id, c.lease_epoch));
            }
        }
        self.release_orphaned_leases(cx);
        self.lease_tick(beats, cx);
        self.autopilot_tick(cx);
    }

    /// Heartbeats the live holders and expires the silent leases, in one awaited check-and-set on moe-io (a lease
    /// write is never a fire-and-forget `send`: its result decides who owns the card). The heartbeats go first
    /// in the same job, as they always did. The UI thread only reacts to the cards that expired.
    fn lease_tick(&mut self, beats: Vec<(i64, i64)>, cx: &mut Context<Self>) {
        if self.lease_tick_inflight {
            return;
        }
        self.lease_tick_inflight = true;
        cx.spawn(async move |this, cx| {
            let expired = store::call("lease tick", move |db| {
                for (id, epoch) in beats {
                    db.heartbeat(id, epoch, LEASE)?;
                }
                db.expire_leases(moe_db::now())
            })
            .await
            .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.lease_tick_inflight = false;
                this.leases_expired(expired, cx);
            });
        })
        .detach();
    }

    fn leases_expired(&mut self, expired: Vec<i64>, cx: &mut Context<Self>) {
        for id in expired {
            // Fencing: the old worker is stopped; its epoch can no longer write.
            // Every worker of the card, not the first session found: that can be its reviewer.
            let workers: Vec<u64> = self.sessions.iter().filter(|s| s.card_id == Some(id) && s.role == "worker").map(|s| s.id).collect();
            for wid in workers {
                self.stop_fenced_worker(wid, cx);
            }
            // building → inbox, made by the store: plugins hear it like any move.
            self.card_lane_changed(id, "building");
            if let Some(c) = self.cached_card(id) {
                // The worker is fenced above, so the target is idle: free it as a move to the inbox does (ADR 0036).
                if super::cards::frees_target("building", &c.lane)
                    && let Some(w) = c.worktree.clone().map(PathBuf::from)
                {
                    cx.background_executor().spawn(async move { super::clean_target(&w) }).detach();
                }
                self.notify_coordinator(&PathBuf::from(&c.project), format!("card #{id} \"{}\": its worker went silent and lost the lease; it is back in the inbox", c.title), c.urgent, cx);
            }
            self.board_changed(cx);
        }
    }

    /// The one rule for a worker that is archived, ended or removed: a card it left in
    /// `needs_you` stops holding a WIP slot (other lanes expire through their lease). A lease write, so it is
    /// awaited on moe-io; the board refreshes when it released something.
    pub fn release_orphaned_leases(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let released = store::call("release orphans", |db| db.release_orphaned_leases()).await.unwrap_or_default();
            if !released.is_empty() {
                let _ = this.update(cx, crate::app::Moe::board_changed);
            }
        })
        .detach();
    }

    /// Stops the agent process of any idle worker/reviewer whose card has moved past its work
    /// lane (keeping the session, transcript and resume token intact so future messages resume it).
    pub fn stop_finished_agents(&mut self, card_id: Option<i64>, cx: &mut Context<Self>) {
        let mut stopped = false;
        let (auto, current) = (self.auto_archive, self.current);
        // A pending GitHub check watch will resume its session: not finished yet.
        let watching: Vec<String> = self.check_watches.iter().map(|w| w.session.clone()).collect();
        let mut archived = vec![];
        // The lane comes from the cards cache (refreshed on every board change); only a card the cache lacks is read.
        let cards = self.cards_by_id.clone();
        for s in &mut self.sessions {
            if !matches!(s.role.as_str(), "worker" | "reviewer") {
                continue;
            }
            if card_id.is_some() && s.card_id != card_id {
                continue;
            }
            let lane = s.card_id.and_then(|cid| cards.get(&cid).map(|c| c.lane.clone()).or_else(|| store::read("card", |db| db.card(cid)).map(|c| c.lane)));
            if s.client.is_some() && should_stop_finished_agent(&s.role, lane.as_deref(), s.running, s.connecting, s.t.tasks_running(), s.t.awake.is_some(), !s.queued.is_empty()) {
                tracing::info!(sid = s.id, key = %s.key, role = %s.role, card = ?s.card_id, lane = ?lane, "stopping finished worker/reviewer agent process");
                crate::app::stop_agent(s);
                s.client = None;
                s.acp_id = None;
                stopped = true;
            }
            if s.client.is_none() {
                // Stopped (now or before): archive it if its role is over (never the one on screen).
                let busy = watching.contains(&s.key) || s.working() || s.t.tasks_running() || !s.queued.is_empty()
                    || s.t.items.iter().any(|it| matches!(it, moe_core::Item::Permission(p) if p.answer.is_none()));
                let kept = auto && !s.archived && archive_flag(&s.key).as_deref() == Some("kept");
                if current != Some(s.id) && should_auto_archive(auto, &s.role, lane.as_deref(), s.archived, kept, busy) {
                    tracing::info!(sid = s.id, role = %s.role, card = ?s.card_id, lane = ?lane, "auto-archiving finished worker/reviewer");
                    s.archived = true;
                    set_archive_flag(&s.key, "auto");
                    archived.push(s.id);
                }
            }
        }
        for id in &archived {
            self.save(*id);
        }
        if stopped || !archived.is_empty() {
            cx.notify();
        }
    }

    /// A worker whose card waits in `needs_you` starts a new turn: the card goes back to
    /// `building` (and the coordinator hears it through `move_card`).
    pub fn worker_resumed(&mut self, sid: u64, cx: &mut Context<Self>) {
        let Some(s) = self.sessions.iter().find(|s| s.id == sid && s.role == "worker") else { return };
        let Some(c) = s.card_id.and_then(|c| self.cached_card(c)) else { return };
        if c.lane == "needs_you" && c.session_key.as_deref() == Some(s.key.as_str()) {
            tracing::info!(sid, card = c.id, "worker resumed; card back to building");
            let cid = c.id;
            store::send("heal reset", move |db| db.reset_heal_attempts(cid));
            let _ = self.move_card(c.id, "building", Some("o worker retomou"), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
