//! Transcripts are read in the background after launch (card #285), so the window opens on the
//! session rows alone. Until a session's transcript is in, it shows a loading state, is not saved
//! (it would overwrite the stored transcript with an empty one) and nothing is sent to it: sends
//! wait in its queue and go out once it loads (ADR 0038: queues are restored before any send).

use gpui::Context;

use super::*;
use moe_host::store::LoadedTranscript;

impl Moe {
    /// Opens a session whose transcript is not in yet: loads it now.
    pub(super) fn ensure_loaded(&mut self, sid: u64, cx: &mut Context<Self>) {
        // The Host marks it loading and reads it off-thread (posted, nothing to wait for; card #507).
        self.door_ensure_loaded(sid);
        cx.notify();
    }

    pub(super) fn apply_loaded(&mut self, loaded: Vec<LoadedTranscript>, cx: &mut Context<Self>) {
        let ids = self.door_apply_loaded(loaded);
        // The Host takes the transcripts in order with every other message (card #538); the window follows when it answers.
        cx.spawn(async move |this, cx| {
            let Some(ids) = ids.await else { return };
            this.update(cx, |this, cx| {
                // Reads parked for a transcript that just came in: the actor serves them after this message.
                if moe_host::read::host_sessions_enabled() {
                    this.sync_session_mirror(cx);
                }
                if !this.launched {
                    return;
                }
                // Opened mid-run (archived): attach if its agent lives on, and send what waited for it.
                for id in ids {
                    this.reattach(id, cx);
                    this.send_queued(id, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// After the launch load: what used to run in `Moe::new` once the transcripts were in memory.
    pub(super) fn finish_launch(&mut self, probe: moe_host::lifecycle::LaunchProbe, cx: &mut Context<Self>) {
        self.launched = true;
        self.door_fill_branches(probe.branches);
        // Agents that kept running under their holders while Moe was closed.
        let alive: Vec<u64> = self.sessions().all().filter(|s| probe.alive.contains(s.key())).map(moe_proto::SessionRead::id).collect();
        for id in alive {
            self.reattach(id, cx);
        }
        // The launch resume is the Host's (card #562): the same one the daemon runs.
        self.door_resume_on_launch();
        self.deliver_restored(cx);
        self.restore_last_view(cx);
        // From here on the screen is saved when it changes (card #625); the first write is the one that stood.
        self.save_last_view();
        // Followers that attached before the launch finished refetch what they hold (ADR 0049: Resync).
        if moe_host::read::host_sessions_enabled() {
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
        let mut snap = moe_host::pending::Snapshot::default();
        snap.queued.insert("abc".into(), vec![moe_host::pending::store_message(&moe_host::session::PendingMessage::new("hi".into(), vec![], None))]);
        let mut cq = std::collections::HashMap::new();
        moe_host::host::apply_pending(&snap, &mut sessions, &mut cq);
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
