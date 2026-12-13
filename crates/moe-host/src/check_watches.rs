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

/// One completion to put in a session's transcript (the shell sends it: it needs the window).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckNote {
    pub sid: u64,
    pub id: String,
    pub repo: String,
    pub pr: u64,
    pub message: String,
}

/// What the Host decided after a round of probe results: the notes to deliver and the watches to drop afterwards.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CheckDelivery {
    pub notes: Vec<CheckNote>,
    pub remove: Vec<String>,
}

/// A watch whose session exists but has no result yet changes nothing: the session is not
/// unarchived (an auto-archived worker would reappear on every 30 s poll) and the watch stays.
pub fn keeps_waiting(session_exists: bool, has_result: bool) -> bool {
    session_exists && !has_result
}

impl Host {
    /// `watch_pr` whole, on the actor (card #535): the caller's key, then list, stop or start. A decision here reads the live registry, so
    /// it is one message and never a snapshot read.
    pub fn watch_pr(&mut self, sid: u64, args: &serde_json::Value) -> Result<String, String> {
        let session = self.watch_session_key(sid)?;
        match args["action"].as_str().unwrap_or("start") {
            "list" => Ok(serde_json::json!(self.watches_of(&session)).to_string()),
            "stop" => {
                let id = args["id"]
                    .as_str()
                    .ok_or("id is required to stop a monitor")?;
                self.watch_stop(&session, id)?;
                Ok(format!("Stopped check monitor {id}"))
            }
            "start" => {
                let repo = args["repo"]
                    .as_str()
                    .ok_or("repo is required (owner/repository)")?;
                let pr = args["pr"]
                    .as_u64()
                    .ok_or("pr is required (positive number)")?;
                match self.watch_start(
                    &session,
                    repo,
                    pr,
                    args["on_finish"].as_str().unwrap_or_default(),
                )? {
                    WatchStart::Existing(id) => Ok(format!(
                        "Monitor {id} already watches {repo}#{pr}. End your turn; Moe will notify this session once. Do not poll."
                    )),
                    WatchStart::Registered(id) => {
                        tracing::info!(id, repo, pr, sid, "GitHub check monitor registered");
                        Ok(format!(
                            "Monitor {id} watches {repo}#{pr} every 30 seconds in Moe, survives restart, and expires after 24 hours. End your turn; Moe will notify this session once when checks pass/fail, the PR closes, or monitoring fails. Do not poll. Use watch_pr action=list or action=stop with this id."
                        ))
                    }
                }
            }
            _ => Err("action must be start, list or stop".into()),
        }
    }

    /// Applies what the probes found, saves it and decides the delivery: which finished watches send a note (and to which session, which
    /// comes back from an automatic archive first) and which are dropped. All on the live registry and sessions, in one message.
    /// The registry is saved before any note goes out, so a completion outlives a quit between the note and the removal.
    pub fn check_results(
        &mut self,
        results: Vec<(String, Result<Option<String>, String>)>,
    ) -> Result<CheckDelivery, String> {
        self.apply_check_results(results)?;
        let mut plan = CheckDelivery::default();
        for w in self.check_watches.clone() {
            let marker = format!("[moe] GitHub checks monitor {}:", w.id);
            let exists = self.watch_session(&w.session, &marker).is_some();
            if keeps_waiting(exists, w.result.is_some()) {
                continue;
            }
            if let Some(s) = self.watch_session(&w.session, &marker) {
                self.auto_unarchive(s.id);
            }
            let Some(s) = self
                .watch_session(&w.session, &marker)
                .filter(|s| !s.archived)
            else {
                plan.remove.push(w.id);
                continue;
            };
            if w.result.is_none() || s.busy {
                continue;
            }
            if !s.delivered {
                tracing::info!(
                    id = w.id,
                    sid = s.id,
                    repo = w.repo,
                    pr = w.pr,
                    "GitHub check monitor completed"
                );
                plan.notes.push(CheckNote {
                    sid: s.id,
                    id: w.id.clone(),
                    repo: w.repo.clone(),
                    pr: w.pr,
                    message: w.message(),
                });
            }
            plan.remove.push(w.id);
        }
        if !plan.notes.is_empty() {
            checks::save(&self.check_watches).inspect_err(
                |error| tracing::error!(%error, "could not persist completion before delivery"),
            )?;
        }
        Ok(plan)
    }

    /// The key of a live (not archived) session, for the monitors it owns.
    fn watch_session_key(&self, sid: u64) -> Result<String, String> {
        self.sessions
            .iter()
            .find(|s| s.id == sid && !s.archived)
            .map(|s| s.key.clone())
            .ok_or_else(|| "calling session is gone".to_string())
    }

    fn watches_of(&self, session: &str) -> Vec<Watch> {
        self.check_watches
            .iter()
            .filter(|w| w.session == session)
            .cloned()
            .collect()
    }

    fn watch_stop(&mut self, session: &str, id: &str) -> Result<(), String> {
        let mut next = self.check_watches.clone();
        next.retain(|w| !(w.session == session && w.id == id));
        if next.len() == self.check_watches.len() {
            return Err("no such monitor in this session".into());
        }
        checks::save(&next)?;
        self.check_watches = next;
        Ok(())
    }

    fn watch_start(
        &mut self,
        session: &str,
        repo: &str,
        pr: u64,
        on_finish: &str,
    ) -> Result<WatchStart, String> {
        if let Some(w) = self
            .check_watches
            .iter()
            .find(|w| w.session == session && w.repo == repo && w.pr == pr)
        {
            return Ok(WatchStart::Existing(w.id.clone()));
        }
        if self.check_watches.len() >= checks::LIMIT {
            return Err(format!(
                "at most {} check monitors can run at once",
                checks::LIMIT
            ));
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
        self.check_watches
            .iter()
            .filter(|w| w.result.is_none())
            .cloned()
            .collect()
    }

    /// Applies probe results (a canceled/replaced wait ignores an older in-flight query) and saves when something changed.
    /// `Err` when the save failed.
    fn apply_check_results(
        &mut self,
        results: Vec<(String, Result<Option<String>, String>)>,
    ) -> Result<(), String> {
        let mut changed = false;
        for (id, result) in results {
            if let Some(w) = self.check_watches.iter_mut().find(|w| w.id == id) {
                let before = w.clone();
                w.apply(result);
                changed |= *w != before;
            }
        }
        if changed {
            checks::save(&self.check_watches)
        } else {
            Ok(())
        }
    }

    /// The session of a watch (by its key) as delivery sees it; `marker` is the start of the completion note.
    fn watch_session(&self, key: &str, marker: &str) -> Option<WatchSession> {
        let s = self.sessions.iter().find(|s| s.key == key)?;
        let delivered = s.t.items.iter().any(|item| matches!(item, Item::User { text, system: Some(kind), .. } if kind == "note" && text.starts_with(marker)));
        Some(WatchSession {
            id: s.id,
            archived: s.archived,
            busy: s.turn_active() || !s.queued.is_empty(),
            delivered,
        })
    }

    /// Drops the delivered or orphaned watches and saves.
    pub fn watches_remove(&mut self, ids: &[String]) -> Result<(), String> {
        self.check_watches.retain(|w| !ids.contains(&w.id));
        checks::save(&self.check_watches)
    }
}
