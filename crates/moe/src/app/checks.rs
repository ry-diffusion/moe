//! Registration and delivery for persistent GitHub waits. Pending polls never call an agent.

use gpui::Context;
use serde_json::{Value, json};

use super::Moe;
use moe_host::check_watches::WatchStart;

impl Moe {
    pub(super) fn watch_pr(&mut self, sid: u64, args: &Value) -> Result<String, String> {
        let session = self.door_watch_session_key(sid)?;
        match args["action"].as_str().unwrap_or("start") {
            "list" => Ok(json!(self.door_watches_of(&session)).to_string()),
            "stop" => {
                let id = args["id"].as_str().ok_or("id is required to stop a monitor")?;
                self.door_watch_stop(&session, id)?;
                Ok(format!("Stopped check monitor {id}"))
            }
            "start" => {
                let repo = args["repo"].as_str().ok_or("repo is required (owner/repository)")?;
                let pr = args["pr"].as_u64().ok_or("pr is required (positive number)")?;
                match self.door_watch_start(&session, repo, pr, args["on_finish"].as_str().unwrap_or_default())? {
                    WatchStart::Existing(id) => Ok(format!("Monitor {id} already watches {repo}#{pr}. End your turn; Moe will notify this session once. Do not poll.")),
                    WatchStart::Registered(id) => {
                        tracing::info!(id, repo, pr, sid, "GitHub check monitor registered");
                        Ok(format!("Monitor {id} watches {repo}#{pr} every 30 seconds in Moe, survives restart, and expires after 24 hours. End your turn; Moe will notify this session once when checks pass/fail, the PR closes, or monitoring fails. Do not poll. Use watch_pr action=list or action=stop with this id."))
                    }
                }
            }
            _ => Err("action must be start, list or stop".into()),
        }
    }

    pub(super) fn start_check_monitor(&self) {
        self.door_start_check_timer();
    }

    /// The poll interval elapsed: the watches still waiting are probed on the host runtime.
    pub(super) fn check_tick(&self) {
        self.door_probe_pending_checks();
    }

    /// Applies what the probes found, saves it and delivers it to the sessions.
    pub(super) fn apply_check_results(&mut self, results: Vec<(String, Result<Option<String>, String>)>, cx: &mut Context<Self>) {
        if let Err(error) = self.door_apply_check_results(results) {
            tracing::error!(%error, "could not persist check result");
            return;
        }
        self.deliver_check_results(cx);
    }

    fn deliver_check_results(&mut self, cx: &mut Context<Self>) {
        let mut remove = vec![];
        for w in self.door_watches_all() {
            let marker = format!("[moe] GitHub checks monitor {}:", w.id);
            let exists = self.door_watch_session(&w.session, &marker).is_some();
            // A watch still waiting keeps its session as it is: an auto-archived worker must not
            // reappear on every poll, and the watch stays until the result arrives.
            if keeps_waiting(exists, w.result.is_some()) {
                continue;
            }
            if let Some(s) = self.door_watch_session(&w.session, &marker) {
                self.auto_unarchive(s.id, cx);
            }
            let Some(s) = self.door_watch_session(&w.session, &marker).filter(|s| !s.archived) else {
                remove.push(w.id);
                continue;
            };
            if w.result.is_none() || s.busy { continue; }
            let sid = s.id;
            // A saved completion can outlive removal of its wait if Moe exits between saves.
            if let Err(error) = self.door_watches_save() {
                tracing::error!(%error, "could not persist completion before delivery");
                return;
            }
            if !s.delivered {
                tracing::info!(id = w.id, sid, repo = w.repo, pr = w.pr, "GitHub check monitor completed");
                self.send_system(sid, w.message(), "note", cx);
                self.save(sid);
            }
            remove.push(w.id);
        }
        if !remove.is_empty() {
            if let Err(error) = self.door_watches_remove(&remove) { tracing::error!(%error, "could not remove completed check monitors"); }
            cx.notify();
        }
    }
}

/// A watch whose session exists but has no result yet changes nothing: the session is not
/// unarchived (an auto-archived worker would reappear on every 30 s poll) and the watch stays.
fn keeps_waiting(session_exists: bool, has_result: bool) -> bool {
    session_exists && !has_result
}

#[cfg(test)]
mod pending_watch_tests {
    use super::keeps_waiting;

    #[test]
    fn a_pending_watch_leaves_its_session_and_itself_alone() {
        assert!(keeps_waiting(true, false), "pending: no unarchive, not removed");
        assert!(!keeps_waiting(true, true), "result in: deliver (unarchiving if it was automatic)");
        assert!(!keeps_waiting(false, false), "no session: the watch is dropped");
        assert!(!keeps_waiting(false, true));
    }
}
