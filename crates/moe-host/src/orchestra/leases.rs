

use crate::store;
use moe_core::HELPER;
use super::AGENT_TTL;
use crate::host::Host;

/// How long a helper that ended stays in the list, for the person to look at what it did. Asked again, it comes back with its history.
const HELPER_STAYS: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// Whether an active session keeps its card's lease alive: the worker that holds it, or the
/// reviewer while the card is in validating (gates and review can outlast the lease).
pub fn keeps_lease(role: &str, lane: &str, holder: Option<&str>, key: &str) -> bool {
    match role {
        "worker" => holder == Some(key),
        "reviewer" => lane == "validating",
        _ => false,
    }
}

/// Whether a worker or reviewer's agent process (holder + moe acp + claude/codex + MCPs)
/// should be shut down now to save memory/CPU while keeping the session resumable.
pub fn should_stop_finished_agent(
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
/// unarchive it by hand after an earlier automatic archive. `over`: a helper has no card, and its part is over: who started it is archived, or it ended [`HELPER_STAYS`] ago.
pub fn should_auto_archive(enabled: bool, role: &str, card_lane: Option<&str>, archived: bool, user_kept: bool, busy: bool, over: bool) -> bool {
    if !enabled || archived || user_kept || busy {
        return false;
    }
    match role {
        "worker" => matches!(card_lane, Some("ready" | "done")),
        "reviewer" => card_lane.is_some_and(|l| l != "validating"),
        HELPER | moe_core::MEMBER => over,
        _ => false,
    }
}

/// Whether an automatically archived worker comes back because its card needs it again
/// (`needs_you`/`building`). Reviewers are one per round, so they only return on a message.
pub fn should_auto_unarchive(role: &str, card_lane: Option<&str>, auto_archived: bool) -> bool {
    auto_archived
        && match role {
            "worker" => matches!(card_lane, Some("building" | "needs_you")),
            _ => false,
        }
}

/// Why a session is archived, kept in the settings table: `auto` (Moe archived it) or `kept`
/// (the user unarchived it after that, so Moe leaves it alone).
pub fn archive_flag(key: &str) -> Option<String> {
    store::setting(&format!("autoarch:{key}"))
}

pub fn set_archive_flag(key: &str, v: &str) {
    store::set_setting("archive flag", &format!("autoarch:{key}"), v);
}

/// A manual archive toggle: archiving clears the automatic state, unarchiving an automatic
/// archive remembers the user's choice.
pub fn note_manual_archive(key: &str, now_archived: bool) {
    match (now_archived, archive_flag(key).as_deref()) {
        (true, Some(f)) if !f.is_empty() => set_archive_flag(key, ""),
        (false, Some("auto")) => set_archive_flag(key, "kept"),
        _ => {}
    }
}

/// Pending work shields an idle agent only this long: a queue that never drains is a bug, not a reason to live forever.
pub const PENDING_TTL_CAP: std::time::Duration = std::time::Duration::from_secs(AGENT_TTL.as_secs() * 4);

/// Whether an idle agent should be stopped: queued or buffered messages keep it alive up to
/// `PENDING_TTL_CAP`; a sleeping account (`asleep` = its reset is still in the future) keeps it alive
/// without a cap, since a quota-reset wait is legitimately long.
pub fn ttl_expired(idle: std::time::Duration, has_pending: bool, asleep: bool) -> bool {
    !asleep && idle > AGENT_TTL && (!has_pending || idle > PENDING_TTL_CAP)
}



impl Host {
    /// Brings an automatically archived session back (before a message reaches it). Whether it came back.
    pub fn auto_unarchive(&mut self, sid: u64) -> bool {
        let Some(s) = self.sessions.iter_mut().find(|s| s.id == sid && s.archived) else { return false };
        if archive_flag(&s.key).as_deref() != Some("auto") {
            return false;
        }
        tracing::info!(sid, key = %s.key, "auto-unarchived: it needs something again");
        s.archived = false;
        set_archive_flag(&s.key, "");
        self.save(sid);
        true
    }

    /// The card of a worker moved: the automatically archived session that has it comes back if it is needed. A card may have had others
    /// before, one for each part of it: with nobody on the card, the last one comes.
    pub fn auto_unarchive_for_card(&mut self, card_id: i64, lane: &str) -> bool {
        let holder = self.cached_card(card_id).and_then(|c| c.session_key);
        let fit = self.sessions.iter().filter(|s| s.card_id == Some(card_id) && s.archived && holder.as_ref().is_none_or(|h| *h == s.key));
        let one = fit.filter(|s| should_auto_unarchive(&s.role, Some(lane), archive_flag(&s.key).as_deref() == Some("auto"))).max_by_key(|s| s.last_activity).map(|s| s.id);
        one.is_some_and(|id| self.auto_unarchive(id))
    }
}

// ---- the host's half of the lease tick (card #451, group leases) ----

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::SystemTime;

use crate::session::{IdleCompactState, Session};
use super::LEASE;

/// Heartbeats the live holders and expires the silent leases, in one awaited check-and-set on moe-io (a lease write is
/// never a fire-and-forget `send`: its result decides who owns the card, #314). The heartbeats go first in the same
/// job, as they always did. Returns the cards that expired.
pub async fn lease_tick_job(beats: Vec<(i64, i64)>) -> Vec<i64> {
    store::call("lease tick", move |db| {
        for (id, epoch) in beats {
            db.heartbeat(id, epoch, LEASE)?;
        }
        db.expire_leases(moe_db::now())
    })
    .await
    .unwrap_or_default()
}

/// A card nobody holds any more (an orphaned lease released): an awaited write on moe-io. The released cards come back.
pub async fn release_orphaned_job() -> Vec<i64> {
    store::call("release orphans", |db| db.release_orphaned_leases()).await.unwrap_or_default()
}

/// What an expired lease owes: the old workers are fenced, the target is freed, the coordinator hears it.
#[derive(Debug, PartialEq)]
pub struct Expired {
    pub card: i64,
    /// Every worker of the card, not the first session found: that can be its reviewer.
    pub workers: Vec<u64>,
    /// The card as the cache has it now; `None` when it is unknown.
    pub now: Option<moe_db::Card>,
    /// Idle now that the worker is fenced: freed as a move to the inbox does (ADR 0036).
    pub free_target: Option<PathBuf>,
    /// The coordinator's notice (project, text, urgent).
    pub notice: Option<(PathBuf, String, bool)>,
}

/// What the idle pass of a tick found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct IdleDue {
    /// Idle compaction is due now for these sessions.
    pub compact: Vec<u64>,
    /// At least one is scheduled (the shell repaints its countdown).
    pub any_scheduled: bool,
}

impl Host {
    pub fn sleep_until_of(&self, s: &Session) -> Option<i64> {
        self.sleeps.until(&moe_core::sleep::key(s.agent.code(), s.profile_id.as_deref()))
    }

    fn limits_of(&self, s: &Session) -> Option<&crate::limits::PlanLimits> {
        self.profile_limits.get(&(s.agent, s.profile_id.clone()))
    }

    /// Idle compaction: fires before the 1h prompt cache expires (90% = 54m). The Host starts it for `compact` (card #563).
    pub fn idle_compactions_due(&self, idle_on: bool, now: SystemTime) -> IdleDue {
        let mut due = IdleDue::default();
        for s in &self.sessions {
            // Asleep (plan limit out): a /compact would spend rounds against the limit.
            if self.sleep_until_of(s).is_some() {
                continue;
            }
            match s.idle_compact_state(idle_on, self.limits_of(s), now) {
                IdleCompactState::Scheduled(at) if now >= at => due.compact.push(s.id),
                IdleCompactState::Scheduled(_) => due.any_scheduled = true,
                _ => {}
            }
        }
        due
    }

    /// Fires a silent `/compact` while a Claude session is idle (just before the 1h prompt cache expires). The edit decides (idle,
    /// connected, not asleep) and the `/compact` goes out in the same actor message.
    pub fn start_idle_compaction(&mut self, sid: u64) {
        let asleep = self.session(sid).is_some_and(|s| self.sleep_until_of(s).is_some());
        if let Some(crate::edit::Edited::Started(true)) = self.edit(sid, crate::edit::SessionEdit::StartIdleCompaction { asleep }) {
            self.send_blocks(sid, vec![serde_json::json!({"type": "text", "text": "/compact"})]);
        }
    }

    /// Stops the agents idle past `AGENT_TTL` (the next message reconnects and resumes them). Not while background
    /// tasks run, nor while idle compaction is armed or running; a sleeping account is sheltered only until its reset.
    pub fn halt_idle_agents(&mut self, idle_on: bool, now: SystemTime) {
        let now_secs = moe_db::now();
        let asleep: Vec<bool> = self.sessions.iter().map(|s| self.sleep_until_of(s).is_some_and(|u| u > now_secs)).collect();
        let limits: std::collections::HashMap<u64, Option<crate::limits::PlanLimits>> = self.sessions.iter().map(|s| (s.id, self.limits_of(s).cloned())).collect();
        for (s, asleep) in self.sessions.iter_mut().zip(asleep).filter(|(s, _)| {
            s.client.is_some()
                && !s.working()
                && !s.t.tasks_running()
                && !matches!(s.idle_compact_state(idle_on, limits.get(&s.id).and_then(Option::as_ref), now), IdleCompactState::Scheduled(_) | IdleCompactState::Running)
        }) {
            let idle = now.duration_since(s.last_activity).unwrap_or_default();
            let has_pending = !s.queued.is_empty() || !s.queue.is_empty();
            if ttl_expired(idle, has_pending, asleep) {
                if has_pending {
                    tracing::warn!(sid = s.id, key = %s.key, queued = s.queued.len(), queue = s.queue.len(), idle_secs = idle.as_secs(), "queue never drained: stopping the agent at the pending-work TTL cap");
                }
                tracing::info!(sid = s.id, key = %s.key, "agent idle past its TTL; stopping it (resumes on the next message)");
                s.halt_agent();
            }
        }
    }

    /// The (card, epoch) pairs whose lease the live holders renew now. A sleeping agent's workers keep their lease:
    /// silence while the quota is out is not abandonment. Waiting on its own background task counts, capped so a
    /// task that never ends still loses the card.
    pub fn lease_beats(&self, now: SystemTime) -> Vec<(i64, i64)> {
        // Card #824: a run_task of the session still queued or running counts too (the run ends on its own; its note resumes the agent).
        let runs = crate::run_task::live_sessions();
        let waits_on_task = |s: &Session| (s.client.is_some() && s.t.tasks_running() && now.duration_since(s.last_activity).is_ok_and(|d| d < 2 * LEASE)) || runs.contains(&s.key);
        let mut beats = vec![];
        for s in self.sessions.iter().filter(|s| matches!(s.role.as_str(), "worker" | "reviewer") && moe_core::sleep::renews_lease(s.running, s.connecting, self.sleep_until_of(s).is_some(), waits_on_task(s))) {
            if let Some(c) = s.card_id.and_then(|c| self.cached_card(c))
                && keeps_lease(&s.role, &c.lane, c.session_key.as_deref(), &s.key)
            {
                beats.push((c.id, c.lease_epoch));
            }
        }
        beats
    }

    /// Claims the tick's moe-io slot: `false` when a heartbeat job is already queued (the tick does not stack another).
    pub fn lease_tick_begin(&mut self) -> bool {
        !std::mem::replace(&mut self.lease_tick_inflight, true)
    }

    pub fn lease_tick_end(&mut self) {
        self.lease_tick_inflight = false;
    }

    /// The minute pass, whole on the actor (card #510): the idle compactions that are due, the idle agents that stop, the finished
    /// agents, then the leases. The heartbeats and the expiry are one awaited check-and-set on moe-io (#314) run off the actor; its result
    /// comes back as a mailbox message, so the flag "a heartbeat job is queued?" is decided inside one message and two passes never stack.
    /// What only the shell can do (fence a worker, notify, repaint) is parked in [`crate::work::Done`].
    pub fn minute_pass(&mut self, idle_on: bool, auto_archive: bool, now: SystemTime) {
        self.auto_archive = auto_archive;
        let due = self.idle_compactions_due(idle_on, now);
        self.halt_idle_agents(idle_on, now);
        let archived = self.stop_finished_agents(None, auto_archive);
        // Card #563: the compactions start here, so the daemon runs them too; only the repaint is for a window.
        let started = !due.compact.is_empty();
        for sid in due.compact {
            self.start_idle_compaction(sid);
        }
        if started || due.any_scheduled || archived {
            self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).repaint = true;
            self.changes.notify(crate::host::Change::Done);
        }
        self.lease_pass(now);
    }

    /// The lease half of the minute pass: the orphans are released and the beats go out with the expiry, each one an awaited write on
    /// moe-io off the actor. The order is the one the shell had: beats read, orphans, then the tick (which does not stack).
    pub fn lease_pass(&mut self, now: SystemTime) {
        let beats = self.lease_beats(now);
        self.release_orphans();
        let Some(me) = self.mailbox.clone() else {
            tracing::debug!("lease pass skipped: the host has no mailbox");
            return;
        };
        if !self.lease_tick_begin() {
            return;
        }
        self.runtime
            .spawn(async move {
                let expired = lease_tick_job(beats).await;
                me.post_named("lease_landed", move |h| h.lease_landed(expired));
            })
            .detach();
    }

    /// Releases the cards no live session holds any more (an awaited write on moe-io, off the actor); the board is re-read when it
    /// released something.
    pub fn release_orphans(&self) {
        let Some(me) = self.mailbox.clone() else { return };
        self.runtime
            .spawn(async move {
                if !release_orphaned_job().await.is_empty() {
                    me.post_named("orphans_released", Host::board_dirty);
                }
            })
            .detach();
    }

    /// The tick's write landed: the slot is free again and what each expired card owes is parked for the shell.
    pub fn lease_landed(&mut self, expired: Vec<i64>) {
        self.lease_tick_end();
        for owed in self.expired_leases(expired) {
            self.apply_expired(owed);
        }
    }

    /// Does what an expired lease owes (card #562, ADR 0067), on the Host, so the app and the daemon end in the same state: the old
    /// workers are fenced, the target is freed, the plugins hear the move to the inbox and the coordinator is told. The window only repaints.
    /// Idempotent: a halted worker stays halted, a freed target has nothing left to delete, and the plugins hear a move only when the
    /// lane they were told about differs from the one the store has.
    pub fn apply_expired(&mut self, e: Expired) {
        for wid in e.workers {
            if self.session(wid).is_some_and(|s| s.running) {
                self.cancel_turn(wid);
            }
            self.halt_fenced_worker(wid);
        }
        if let Some(dir) = e.free_target {
            self.runtime.spawn(async move { smol::unblock(move || super::clean_target(&dir)).await }).detach();
        }
        // The store moved the card building → inbox itself: the cache is refreshed from it, and the plugins hear it like any move.
        if let Some(card) = crate::store::read("expired card", |db| db.card(e.card)) {
            self.put_card_in_cache(&card);
            // The epoch the store bumped to is the expiry's identity: told once.
            if self.expiry_told.insert(e.card, card.lease_epoch) == Some(card.lease_epoch) {
                tracing::debug!(card = e.card, epoch = card.lease_epoch, "this expiry was already told; nothing to do twice");
                self.board_dirty();
                return;
            }
            if let Some(from) = super::cards::moved_from("building", &card) {
                self.plugins.card_moved(&card, from);
            }
        }
        if let Some((project, text, urgent)) = e.notice {
            self.notify_coordinator(&project, text, urgent);
        }
        self.board_dirty();
    }

    /// The board changed under the shell (a lease released): it re-reads the board and repaints.
    pub fn board_dirty(&mut self) {
        self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).board_dirty = true;
        self.changes.notify(crate::host::Change::Done);
    }

    /// What each expired card owes (fencing: the old worker is stopped, its epoch can no longer write).
    pub fn expired_leases(&self, expired: Vec<i64>) -> Vec<Expired> {
        expired
            .into_iter()
            .map(|id| {
                let workers: Vec<u64> = self.sessions.iter().filter(|s| s.card_id == Some(id) && s.role == "worker").map(|s| s.id).collect();
                let now = self.cached_card(id);
                let free_target = now.as_ref().filter(|c| super::cards::frees_target("building", &c.lane)).and_then(|c| c.worktree.clone().map(PathBuf::from));
                let notice = now.as_ref().map(|c| (PathBuf::from(&c.project), if workers.is_empty() { format!("card {id_code} \"{}\": it was in building with no worker; it is back in the inbox and Autopilot is starting a new one", c.title, id_code = store::code_of(id)) } else { format!("card {id_code} \"{}\": its worker went silent and lost the lease; it is back in the inbox", c.title, id_code = store::code_of(id)) }, c.urgent));
                Expired { card: id, workers, now, free_target, notice }
            })
            .collect()
    }

    /// A worker that lost its card: its agent stops so it can't keep writing to the worktree (conversation kept).
    /// The shell cancels a running turn first.
    pub fn halt_fenced_worker(&mut self, wid: u64) {
        if let Some(s) = self.session_mut(wid) {
            s.halt_agent();
        }
        self.save(wid);
    }

    /// Stops the agent process of any idle worker/reviewer whose card has moved past its work lane (keeping the
    /// session, transcript and resume token so a message resumes it) and archives the ones whose role is over. The
    /// lane comes from the cards cache; only a card the cache lacks is read. Whether anything changed.
    pub fn stop_finished_agents(&mut self, card_id: Option<i64>, auto: bool) -> bool {
        let (stopped, archived) = self.stop_finished_pass(card_id, auto);
        for id in &archived {
            if let Some(s) = self.session(*id) {
                set_archive_flag(&s.key, "auto");
            }
            self.save(*id);
        }
        stopped || !archived.is_empty()
    }

    /// The deciding half of [`Self::stop_finished_agents`]: halts the agents and marks the sessions archived in memory;
    /// returns whether an agent stopped and which sessions were archived (the caller writes them).
    fn stop_finished_pass(&mut self, card_id: Option<i64>, auto: bool) -> (bool, Vec<u64>) {
        let mut stopped = false;
        let current = self.current;
        // A pending GitHub check watch will resume its session: not finished yet.
        let watching: Vec<String> = self.watching_session_keys();
        let mut archived = vec![];
        let cards = self.cards_by_id.clone();
        let gone: HashSet<u64> = self.sessions.iter().filter(|s| s.archived).map(|s| s.id).collect();
        // One that goes on by itself later, when the plan has room or after an error, did not end.
        let goes: HashSet<u64> = self.sessions.iter().filter(|s| matches!(s.role.as_str(), HELPER | moe_core::MEMBER) && self.helper_goes(s.id)).map(|s| s.id).collect();
        let seen: HashMap<String, SystemTime> = self.sessions.iter().filter(|s| !s.archived && s.role == "worker").map(|s| (s.key.clone(), s.last_activity)).collect();
        for s in &mut self.sessions {
            if !matches!(s.role.as_str(), "worker" | "reviewer" | HELPER | moe_core::MEMBER) {
                continue;
            }
            if card_id.is_some() && s.card_id != card_id {
                continue;
            }
            let lane = s.card_id.and_then(|cid| cards.get(&cid).map(|c| c.lane.clone()).or_else(|| store::read("card", |db| db.card(cid)).map(|c| c.lane)));
            // A worker that came after has the card: what this one did on it is over.
            let holder = s.card_id.and_then(|cid| cards.get(&cid)?.session_key.as_ref()).filter(|h| s.role == "worker" && **h != s.key);
            let lane = if holder.and_then(|h| seen.get(h)).is_some_and(|at| *at > s.last_activity) { Some("done".to_string()) } else { lane };
            if s.client.is_some() && should_stop_finished_agent(&s.role, lane.as_deref(), s.running, s.connecting, s.t.tasks_running(), s.t.awake.is_some(), !s.queued.is_empty()) {
                tracing::info!(sid = s.id, key = %s.key, role = %s.role, card = ?s.card_id, lane = ?lane, "stopping finished worker/reviewer agent process");
                s.halt_agent();
                stopped = true;
            }
            if s.client.is_none() {
                // Stopped (now or before): archive it if its role is over (never the one on screen).
                let busy = watching.contains(&s.key) || s.working() || s.t.tasks_running() || !s.queued.is_empty()
                    || s.t.items.iter().any(|it| matches!(it, moe_core::Item::Permission(p) if p.answer.is_none()));
                let kept = auto && !s.archived && archive_flag(&s.key).as_deref() == Some("kept");
                let ended = !goes.contains(&s.id) && s.last_activity.elapsed().is_ok_and(|d| d > HELPER_STAYS);
                let over = ended || s.parent.is_some_and(|p| gone.contains(&p));
                if current != Some(s.id) && should_auto_archive(auto, &s.role, lane.as_deref(), s.archived, kept, busy, over) {
                    tracing::info!(sid = s.id, role = %s.role, card = ?s.card_id, lane = ?lane, "auto-archiving finished worker/reviewer");
                    s.archived = true;
                    archived.push(s.id);
                }
            }
        }
        (stopped, archived)
    }

    /// [`Self::worker_resumed`], and the move too (card #510): the card goes back to `building` on the actor and what follows the move is
    /// parked for the shell ([`crate::work::Done::card_moves`]); the coordinator hears it through the plan, as through any move.
    pub fn worker_resumed_moves(&mut self, sid: u64) {
        let Some(id) = self.worker_resumed(sid) else { return };
        match self.move_card_planned(id, "building", Some("o worker retomou")) {
            Ok(moved) => {
                self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).card_moves.push(moved);
                self.changes.notify(crate::host::Change::Done);
            }
            Err(e) => tracing::warn!(card = id, error = %e, "the resumed worker's card did not move"),
        }
    }

    /// A worker whose card waits in `needs_you` starts a new turn: the card goes back to `building` and the heal
    /// attempts reset. Returns the card the shell moves (the coordinator hears it through the move).
    pub fn worker_resumed(&mut self, sid: u64) -> Option<i64> {
        let s = self.sessions.iter().find(|s| s.id == sid && s.role == "worker")?;
        let c = s.card_id.and_then(|c| self.cached_card(c))?;
        if c.lane == "needs_you" && c.session_key.as_deref() == Some(s.key.as_str()) {
            tracing::info!(sid, card = c.id, "worker resumed; card back to building");
            let cid = c.id;
            store::send("heal reset", move |db| db.reset_heal_attempts(cid));
            return Some(cid);
        }
        None
    }
}

#[cfg(test)]
mod host_tests {
    use super::*;
    use moe_acp::AgentKind;
    use moe_core::Level;

    fn session(id: u64, key: &str, role: &str, card: i64) -> Session {
        let mut s = Session::new(id, AgentKind::Claude, PathBuf::from("/tmp"), Level::default());
        s.key = key.into();
        s.role = role.into();
        s.card_id = Some(card);
        s
    }

    fn cached(h: &mut Host, id: i64, lane: &str, holder: Option<&str>) {
        let c = moe_db::Card { id, title: "t".into(), project: "/tmp/leases-host".into(), lane: lane.into(), session_key: holder.map(str::to_string), lease_epoch: 3, worktree: Some("/tmp/wt".into()), ..Default::default() };
        h.put_card_in_cache(&c);
    }

    #[test]
    fn the_tick_does_not_stack_a_second_heartbeat_job() {
        let mut h = Host::new();
        assert!(h.lease_tick_begin());
        assert!(!h.lease_tick_begin());
        h.lease_tick_end();
        assert!(h.lease_tick_begin());
    }

    #[test]
    fn only_a_running_holder_renews_and_a_stale_holder_does_not() {
        let mut h = Host::new();
        cached(&mut h, 7, "building", Some("w"));
        let mut mine = session(1, "w", "worker", 7);
        mine.running = true;
        let mut other = session(2, "w2", "worker", 7);
        other.running = true;
        let idle = session(3, "w", "worker", 7);
        h.sessions = vec![mine, other, idle].into();
        assert_eq!(h.lease_beats(SystemTime::now()), vec![(7, 3)], "the running holder only");
    }

    #[test]
    fn an_expired_lease_names_every_worker_and_frees_the_target() {
        let mut h = Host::new();
        cached(&mut h, 7, "inbox", None);
        h.sessions = vec![session(1, "w", "worker", 7), session(2, "r", "reviewer", 7), session(3, "w9", "worker", 8)].into();
        let e = h.expired_leases(vec![7]);
        assert_eq!(e.len(), 1);
        assert_eq!((e[0].card, e[0].workers.clone(), e[0].free_target.clone()), (7, vec![1], Some(PathBuf::from("/tmp/wt"))));
        let (project, text, urgent) = e[0].notice.clone().expect("notice");
        assert_eq!((project, urgent), (PathBuf::from("/tmp/leases-host"), false));
        assert!(text.contains("lost the lease"));
        // No worker session at all: the notice does not blame one.
        h.sessions.clear();
        let text = h.expired_leases(vec![7])[0].notice.clone().expect("notice").1;
        assert!(text.contains("no worker"), "{text}");
    }

    #[test]
    fn a_finished_worker_is_archived_only_when_auto_archive_is_on_and_it_is_not_on_screen() {
        let mut h = Host::new();
        cached(&mut h, 7, "done", Some("w"));
        h.sessions = vec![session(1, "host-leases-w", "worker", 7), session(2, "host-leases-r", "reviewer", 7)].into();
        h.current = Some(2);
        // The pass only decides (the caller writes), so the test touches no global store state.
        assert_eq!(h.stop_finished_pass(Some(7), false), (false, vec![]), "setting off: nothing happens");
        assert_eq!(h.stop_finished_pass(Some(7), true), (false, vec![1]));
        assert!(h.sessions[0].archived && !h.sessions[1].archived, "the session on screen stays");
        assert_eq!(h.stop_finished_pass(Some(8), true), (false, vec![]), "another card is not touched");
    }

    /// A card done in parts has a worker for each: three of the same name were in the list (2027-01-02).
    #[test]
    fn only_the_worker_that_has_the_card_stays_and_comes_back() {
        let mut h = Host::new();
        cached(&mut h, 7_001, "building", Some("host-leases-p3"));
        let part = |id: u64, ago: u64| {
            let mut s = session(id, &format!("host-leases-p{id}"), "worker", 7_001);
            s.last_activity = SystemTime::now() - std::time::Duration::from_secs(ago);
            s
        };
        h.sessions = vec![part(1, 300), part(2, 200), part(3, 100), part(4, 50)].into();
        assert_eq!(h.stop_finished_pass(Some(7_001), true), (false, vec![1, 2]), "one that began after who has it is starting: it stays");
        h.sessions.truncate(3);
        for s in &mut h.sessions {
            s.archived = true;
            set_archive_flag(&s.key, "auto");
        }
        assert!(h.auto_unarchive_for_card(7_001, "building"));
        assert_eq!(h.sessions.iter().map(|s| s.archived).collect::<Vec<_>>(), [true, true, false]);
        h.sessions[2].archived = true;
        set_archive_flag("host-leases-p3", "auto");
        cached(&mut h, 7_001, "needs_you", None);
        assert!(h.auto_unarchive_for_card(7_001, "needs_you"));
        assert_eq!(h.sessions.iter().map(|s| s.archived).collect::<Vec<_>>(), [true, true, false], "with nobody on it, the last one");
    }

    #[test]
    fn a_helper_is_archived_after_who_started_it() {
        let mut h = Host::new();
        let mut mate = session(2, "host-leases-m", HELPER, 0);
        (mate.card_id, mate.parent) = (None, Some(1));
        h.sessions = vec![session(1, "host-leases-b", "chat", 7), mate].into();
        assert_eq!(h.stop_finished_pass(None, true), (false, vec![]), "who started it is there");
        h.sessions[0].archived = true;
        assert_eq!(h.stop_finished_pass(None, true), (false, vec![2]));
        assert!(h.sessions[1].archived);
    }

    /// An orchestrator is never archived: what it asked for stayed in the list for good (2026-12-31).
    #[test]
    fn a_helper_that_ended_a_while_ago_is_archived_with_who_started_it_still_there() {
        let mut h = Host::new();
        let mate = |id: u64, ended: std::time::Duration| {
            let mut s = session(id, &format!("host-leases-m{id}"), HELPER, 0);
            (s.card_id, s.parent, s.last_activity) = (None, Some(1), SystemTime::now() - ended);
            s
        };
        let long = HELPER_STAYS * 2;
        let (mut works, mut waits) = (mate(4, long), mate(5, long));
        works.running = true;
        waits.queued.push(crate::session::PendingMessage::new("mais".into(), vec![], None));
        h.sessions = vec![session(1, "host-leases-o", "coordinator", 7), mate(2, long), mate(3, HELPER_STAYS / 2), works, waits].into();
        assert_eq!(h.stop_finished_pass(None, true), (false, vec![2]), "not the one that just ended, nor who has something to do");
    }

    #[test]
    fn a_resumed_worker_takes_its_card_out_of_needs_you_only_when_it_holds_it() {
        let mut h = Host::new();
        cached(&mut h, 7, "needs_you", Some("w"));
        h.sessions = vec![session(1, "w", "worker", 7), session(2, "x", "worker", 7)].into();
        assert_eq!(h.worker_resumed(1), Some(7));
        assert_eq!(h.worker_resumed(2), None, "not the holder");
        cached(&mut h, 7, "building", Some("w"));
        assert_eq!(h.worker_resumed(1), None, "already building");
    }
}
