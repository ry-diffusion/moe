//! Transcripts are read in the background after launch (card #285), so the window opens on the
//! session rows alone. Until a session's transcript is in, it shows a loading state, is not saved
//! (it would overwrite the stored transcript with an empty one) and nothing is sent to it: sends
//! wait in its queue and go out once it loads (ADR 0038: queues are restored before any send).

use gpui::Context;

use super::*;
use crate::session::Session;
use crate::store::LoadedTranscript;

impl Session {
    /// Whether a message may go to the agent now.
    pub fn can_send(&self) -> bool {
        self.transcript_loaded
    }

    /// Puts a loaded transcript in. A transcript that could not be parsed is backed up, and the
    /// session carries on empty (never saved over the row if even the backup failed).
    pub fn apply_transcript(&mut self, loaded: Result<moe_core::Transcript, (String, String)>) {
        self.transcript_loading = false;
        if self.transcript_loaded {
            return;
        }
        match loaded {
            Ok(t) => self.t = t,
            Err((error, raw)) => {
                if !crate::store::back_up_unreadable(&self.key, &error, &raw) {
                    self.transcript_unreadable = true;
                }
            }
        }
        self.transcript_loaded = true;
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
        cx.spawn(async move |this, cx| {
            let loaded = crate::store::read_async("load transcripts", move |db| crate::store::load_transcripts(db, &keys)).await;
            this.update(cx, |this, cx| {
                this.apply_loaded(loaded.unwrap_or_default(), cx);
                this.finish_launch(cx);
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
                s.apply_transcript(l.t);
                ids.push(s.id);
            }
        }
        // A session that was not found in the database stays unloaded and unsaved: nothing to overwrite.
        for s in &mut self.sessions {
            s.transcript_loading = false;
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
    fn finish_launch(&mut self, cx: &mut Context<Self>) {
        self.launched = true;
        for id in self.sessions.iter().map(|s| s.id).collect::<Vec<_>>() {
            self.reattach(id, cx);
        }
        self.resume_unbriefed_workers(cx);
        self.resume_in_flight(cx);
        self.deliver_restored(cx);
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
