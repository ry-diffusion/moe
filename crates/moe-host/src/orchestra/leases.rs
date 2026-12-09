

use crate::store;
use super::AGENT_TTL;
use crate::host::Host;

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
/// unarchive it by hand after an earlier automatic archive.
pub fn should_auto_archive(enabled: bool, role: &str, card_lane: Option<&str>, archived: bool, user_kept: bool, busy: bool) -> bool {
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

    /// The card of a worker/reviewer moved: its automatically archived sessions come back if it needs them.
    pub fn auto_unarchive_for_card(&mut self, card_id: i64, lane: &str) -> bool {
        let ids: Vec<u64> = self
            .sessions
            .iter()
            .filter(|s| s.card_id == Some(card_id) && s.archived && should_auto_unarchive(&s.role, Some(lane), archive_flag(&s.key).as_deref() == Some("auto")))
            .map(|s| s.id)
            .collect();
        ids.into_iter().fold(false, |any, id| self.auto_unarchive(id) | any)
    }
}
