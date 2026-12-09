//! Transcripts are read in the background after launch (card #285), so the window opens on the
//! session rows alone. Until a session's transcript is in, it shows a loading state, is not saved
//! (it would overwrite the stored transcript with an empty one) and nothing is sent to it: sends
//! wait in its queue and go out once it loads (ADR 0038: queues are restored before any send).

use gpui::Context;

use super::*;
use crate::session::Session;
use crate::store::LoadedTranscript;

/// What the launch asks the system about each session, off the UI thread.
pub(super) struct LaunchProbe {
    /// Keys whose agent still runs under its holder.
    alive: std::collections::HashSet<String>,
    /// Git branch of the working directory, for the rows saved without one.
    branches: std::collections::HashMap<String, String>,
}

/// `(key, cwd, archived, needs_branch)` per session. Also mints the tokens of sessions whose agent
/// is not running (card #287), so they exist before anything reattaches or connects.
fn launch_probe(sessions: &[(String, std::path::PathBuf, bool, bool)]) -> LaunchProbe {
    let started = std::time::Instant::now();
    let mut alive = std::collections::HashSet::new();
    let mut branches = std::collections::HashMap::new();
    for (key, cwd, _, needs_branch) in sessions {
        if moe_acp::hold::alive(key) {
            alive.insert(key.clone());
        }
        if *needs_branch && let Some(b) = crate::session::git_branch(cwd) {
            branches.insert(key.clone(), b);
        }
    }
    let rows: Vec<(&str, bool, bool)> = sessions.iter().map(|(k, _, archived, _)| (k.as_str(), *archived, alive.contains(k))).collect();
    let keys = super::startup_token_keys(&rows);
    if let Some(n) = crate::store::with("session tokens at startup", |db| db.ensure_session_tokens(&keys, moe_mcp::new_token)) {
        tracing::info!(minted = n, "session tokens ensured at startup");
    }
    tracing::info!(alive = alive.len(), branches = branches.len(), ms = started.elapsed().as_millis() as u64, "launch probe done");
    LaunchProbe { alive, branches }
}

impl Session {
    /// Whether a message may go to the agent now.
    pub fn can_send(&self) -> bool {
        self.transcript_loaded
    }

    /// Puts a loaded transcript in. A transcript that could not be parsed is backed up, and the
    /// session carries on empty (never saved over the row if even the backup failed). True when a
    /// parsed transcript was put in.
    pub fn apply_transcript(&mut self, loaded: Result<moe_core::Transcript, (String, String)>) -> bool {
        self.transcript_loading = false;
        if self.transcript_loaded {
            return false;
        }
        let ok = loaded.is_ok();
        match loaded {
            Ok(t) => self.t = t,
            Err((error, raw)) => {
                if !crate::store::back_up_unreadable(&self.key, &error, &raw) {
                    self.transcript_unreadable = true;
                }
            }
        }
        self.transcript_loaded = true;
        ok
    }
}

impl Moe {
    /// Launch: loads the transcripts of every session that is not archived (archived ones load when
    /// opened), then reattaches, resumes and delivers what was pending.
    pub(super) fn load_transcripts_at_launch(&mut self, cx: &mut Context<Self>) {
        let keys: Vec<String> = self.sessions.iter().filter(|s| !s.archived && !s.transcript_loaded).map(|s| s.key.clone()).collect();
        for s in self.sessions.iter_mut().filter(|s| keys.contains(&s.key)) {
            s.transcript_loading = true;
        }
        // The probe (a socket connect per session, git for rows without a branch) runs beside the read.
        let probe_for: Vec<(String, std::path::PathBuf, bool, bool)> = self.sessions.iter().map(|s| (s.key.clone(), s.cwd.clone(), s.archived, s.branch_name.is_none())).collect();
        cx.spawn(async move |this, cx| {
            let probe = cx.background_executor().spawn(async move { launch_probe(&probe_for) });
            let loaded = crate::store::read_async("load transcripts", move |db| crate::store::load_transcripts(db, &keys)).await;
            let probe = probe.await;
            this.update(cx, |this, cx| {
                this.apply_loaded(loaded.unwrap_or_default(), cx);
                this.finish_launch(probe, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Opens a session whose transcript is not in yet: loads it now.
    pub(super) fn ensure_loaded(&mut self, sid: u64, cx: &mut Context<Self>) {
        let Some(s) = self.session_mut(sid) else { return };
        if s.transcript_loaded || s.transcript_loading {
            return;
        }
        s.transcript_loading = true;
        let keys = vec![s.key.clone()];
        cx.spawn(async move |this, cx| {
            let loaded = crate::store::read_async("load transcript", move |db| crate::store::load_transcripts(db, &keys)).await;
            this.update(cx, |this, cx| this.apply_loaded(loaded.unwrap_or_default(), cx)).ok();
        })
        .detach();
        cx.notify();
    }

    fn apply_loaded(&mut self, loaded: Vec<LoadedTranscript>, cx: &mut Context<Self>) {
        let mut ids = vec![];
        for l in loaded {
            if let Some(s) = self.sessions.iter_mut().find(|s| s.key == l.key) {
                // What the load read is on disk as it is: a restart need not save it again (card #336).
                if s.apply_transcript(l.t)
                    && let Some(seed) = l.seed
                {
                    crate::store::seed_loaded(&s.key, &s.t, seed);
                }
                ids.push(s.id);
            }
        }
        // A session that was not found in the database stays unloaded and unsaved: nothing to overwrite.
        for s in &mut self.sessions {
            s.transcript_loading = false;
        }
        // Reads parked for a transcript that just came in.
        if super::read::host_sessions_enabled() {
            self.sync_session_mirror(cx);
        } else if !self.hub.idle() {
            self.pump_in_process(cx);
        }
        if !self.launched {
            return;
        }
        // Opened mid-run (archived): attach if its agent lives on, and send what waited for it.
        for id in ids {
            self.reattach(id, cx);
            self.send_queued(id, cx);
        }
        cx.notify();
    }

    /// After the launch load: what used to run in `Moe::new` once the transcripts were in memory.
    fn finish_launch(&mut self, probe: LaunchProbe, cx: &mut Context<Self>) {
        self.launched = true;
        for s in &mut self.sessions {
            if s.branch_name.is_none() {
                s.branch_name = probe.branches.get(&s.key).cloned();
            }
        }
        // Agents that kept running under their holders while Moe was closed.
        let alive: Vec<u64> = self.sessions.iter().filter(|s| probe.alive.contains(&s.key)).map(|s| s.id).collect();
        for id in alive {
            self.reattach(id, cx);
        }
        self.resume_unbriefed_workers(cx);
        self.resume_in_flight(cx);
        self.deliver_restored(cx);
        // Followers that attached before the launch finished refetch what they hold (ADR 0049: Resync).
        if super::read::host_sessions_enabled() {
            self.hub.resync_sessions(u64::try_from(moe_db::now()).unwrap_or(0) * 1000);
            self.sync_session_mirror(cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_acp::AgentKind;

    fn unloaded(key: &str) -> Session {
        let mut s = Session::new(7, AgentKind::Claude, std::path::PathBuf::from("/tmp"), moe_core::Level::default());
        s.key = key.into();
        s.transcript_loaded = false;
        s
    }

    /// ADR 0038: the queues are back before anything is sent, and a session whose transcript is
    /// still loading cannot send, so what was restored waits for it (`send_queued` checks `can_send`).
    #[test]
    fn pending_queues_are_restored_before_the_first_send_can_happen() {
        let mut sessions = vec![unloaded("abc")];
        let mut snap = crate::pending::Snapshot::default();
        snap.queued.insert("abc".into(), vec![crate::pending::store_message(&crate::session::PendingMessage::new("hi".into(), vec![], None))]);
        let mut cq = std::collections::HashMap::new();
        super::super::queue::apply_pending_for_test(&snap, &mut sessions, &mut cq);
        assert_eq!(sessions[0].queued.len(), 1, "restored");
        assert!(!sessions[0].can_send(), "but nothing may go out until the transcript is in");
        let mut t = moe_core::Transcript::default();
        t.push_user("earlier".into(), vec![]);
        sessions[0].apply_transcript(Ok(t));
        assert!(sessions[0].can_send());
        assert_eq!(sessions[0].queued.len(), 1, "the restored message is still there to send");
    }

    /// A session opened mid-load shows the loading state, then the items.
    #[test]
    fn a_session_opened_mid_load_waits_then_has_its_items() {
        let mut s = unloaded("k");
        assert!(!s.transcript_loaded && s.t.items.is_empty() && !s.can_send());
        s.transcript_loading = true;
        let mut t = moe_core::Transcript::default();
        t.push_user("one".into(), vec![]);
        s.apply_transcript(Ok(t));
        assert!(s.transcript_loaded && !s.transcript_loading && s.can_send());
        assert_eq!(s.t.items.len(), 1);
        // A second, late delivery of the same load changes nothing.
        s.apply_transcript(Ok(moe_core::Transcript::default()));
        assert_eq!(s.t.items.len(), 1);
    }
}
