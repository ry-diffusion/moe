//! The GitHub check monitors of the registry, as `Host` methods (card #464, ADR 0061): the shell registers, lists, stops and
//! delivers them through typed calls and never touches `check_watches` or the sessions itself.

use moe_core::Item;

use crate::checks::{self, Watch};
use crate::host::Host;

/// What `watch_pr action=start` did.
#[derive(Debug, PartialEq, Eq)]
pub enum WatchStart {
    /// This session already watches that PR under this id.
    Existing(String),
    Registered(String),
}

/// What delivering a finished watch needs to know about its session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WatchSession {
    pub id: u64,
    pub archived: bool,
    /// A turn is in flight or messages are queued: delivery waits.
    pub busy: bool,
    /// The completion note is already in the transcript.
    pub delivered: bool,
}

impl Host {
    /// The key of a live (not archived) session, for the monitors it owns.
    pub fn watch_session_key(&self, sid: u64) -> Result<String, String> {
        self.sessions.iter().find(|s| s.id == sid && !s.archived).map(|s| s.key.clone()).ok_or_else(|| "calling session is gone".to_string())
    }

    pub fn watches_of(&self, session: &str) -> Vec<Watch> {
        self.check_watches.iter().filter(|w| w.session == session).cloned().collect()
    }

    pub fn watch_stop(&mut self, session: &str, id: &str) -> Result<(), String> {
        let mut next = self.check_watches.clone();
        next.retain(|w| !(w.session == session && w.id == id));
        if next.len() == self.check_watches.len() {
            return Err("no such monitor in this session".into());
        }
        checks::save(&next)?;
        self.check_watches = next;
        Ok(())
    }

    pub fn watch_start(&mut self, session: &str, repo: &str, pr: u64, on_finish: &str) -> Result<WatchStart, String> {
        if let Some(w) = self.check_watches.iter().find(|w| w.session == session && w.repo == repo && w.pr == pr) {
            return Ok(WatchStart::Existing(w.id.clone()));
        }
        if self.check_watches.len() >= checks::LIMIT {
            return Err(format!("at most {} check monitors can run at once", checks::LIMIT));
        }
        let watch = Watch::new(session.to_string(), repo, pr, on_finish)?;
        let id = watch.id.clone();
        let mut next = self.check_watches.clone();
        next.push(watch);
        checks::save(&next)?;
        self.check_watches = next;
        Ok(WatchStart::Registered(id))
    }

    /// The watches still waiting for a result.
    pub fn watches_pending(&self) -> Vec<Watch> {
        self.check_watches.iter().filter(|w| w.result.is_none()).cloned().collect()
    }

    /// Applies probe results (a canceled/replaced wait ignores an older in-flight query) and saves when something changed.
    /// `Err` when the save failed.
    pub fn apply_check_results(&mut self, results: Vec<(String, Result<Option<String>, String>)>) -> Result<(), String> {
        let mut changed = false;
        for (id, result) in results {
            if let Some(w) = self.check_watches.iter_mut().find(|w| w.id == id) {
                let before = w.clone();
                w.apply(result);
                changed |= *w != before;
            }
        }
        if changed { checks::save(&self.check_watches) } else { Ok(()) }
    }

    pub fn watches_all(&self) -> Vec<Watch> {
        self.check_watches.clone()
    }

    /// The session of a watch (by its key) as delivery sees it; `marker` is the start of the completion note.
    pub fn watch_session(&self, key: &str, marker: &str) -> Option<WatchSession> {
        let s = self.sessions.iter().find(|s| s.key == key)?;
        let delivered = s.t.items.iter().any(|item| matches!(item, Item::User { text, system: Some(kind), .. } if kind == "note" && text.starts_with(marker)));
        Some(WatchSession { id: s.id, archived: s.archived, busy: s.turn_active() || !s.queued.is_empty(), delivered })
    }

    /// Saves the registry as it is (before a delivery).
    pub fn watches_save(&self) -> Result<(), String> {
        checks::save(&self.check_watches)
    }

    /// Drops the delivered or orphaned watches and saves.
    pub fn watches_remove(&mut self, ids: &[String]) -> Result<(), String> {
        self.check_watches.retain(|w| !ids.contains(&w.id));
        checks::save(&self.check_watches)
    }
}
