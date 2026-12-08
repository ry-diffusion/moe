
use gpui::{Context, Window};
use moe_acp::AgentKind;
use moe_core::Img;
use serde_json::json;

use crate::session::PendingMessage;
use super::*;

impl Moe {
    /// Writes the queued messages and coordinator notices when they changed (ADR 0038). Call it
    /// after the queues change, and after a delivery: a crash mid-delivery keeps the old rows.
    pub fn persist_pending(&mut self) {
        let key_of = |this: &Self, id: u64| this.sessions.iter().find(|s| s.id == id).map(|s| s.key.clone());
        let mut snap = crate::pending::Snapshot::default();
        for s in self.sessions.iter().filter(|s| !s.queued.is_empty()) {
            snap.queued.insert(s.key.clone(), s.queued.iter().map(crate::pending::store_message).collect());
        }
        for s in self.sessions.iter().filter(|s| !s.queue.is_empty()) {
            snap.prompts.insert(s.key.clone(), s.queue.iter().cloned().collect());
        }
        for (id, notes) in self.coord_queue.iter().filter(|(_, n)| !n.is_empty()) {
            if let Some(k) = key_of(self, *id) {
                snap.coord_queue.insert(k, notes.clone());
            }
        }
        for (id, (_, items)) in self.coord_later.iter().filter(|(_, (_, i))| !i.is_empty()) {
            if let Some(k) = key_of(self, *id) {
                snap.coord_later.insert(k, crate::pending::store_routines(items));
            }
        }
        let json = snap.to_json();
        if json == self.pending_saved {
            return;
        }
        crate::store::save_pending(&json, snap.is_empty());
        self.pending_saved = json;
    }

    /// Puts back what a previous run left pending (once, after the sessions load). The digest
    /// held for the timer is folded into the coordinator's queue once, so it is not sent twice.
    /// Delivery is kicked off by `deliver_restored`.
    pub(super) fn restore_pending(&mut self) {
        let snap = crate::store::load_pending();
        self.pending_saved = snap.to_json();
        apply_pending(&snap, &mut self.sessions, &mut self.coord_queue);
    }

    /// Sends what `restore_pending` brought back to the sessions that are idle.
    pub(super) fn deliver_restored(&mut self, cx: &mut Context<Self>) {
        let coords: Vec<u64> = self.coord_queue.keys().copied().collect();
        for cid in coords {
            self.flush_coordinator(cid, cx);
        }
        let ids: Vec<u64> = self.sessions.iter().filter(|s| !s.queued.is_empty() || !s.queue.is_empty()).map(|s| s.id).collect();
        for sid in ids {
            self.send_queued(sid, cx);
        }
        self.persist_pending();
    }

    /// Sends the session's oldest local message once the agent is idle.
    pub fn send_queued(&mut self, sid: u64, cx: &mut Context<Self>) {
        if self.sleeping_until(sid).is_some() {
            return;
        }
        let Some(s) = self.session_mut(sid) else { return };
        if !s.can_send() || s.turn_active() || s.queued.iter().any(|m| m.steering) {
            return;
        }
        let handoff = s.queued.first().is_some_and(|m| m.system.as_deref() == Some("migrate"));
        if !handoff && let Some(blocks) = s.queue.pop_front() {
            self.send_blocks_next(sid, blocks, true, cx);
            self.persist_pending();
            return;
        }
        if s.queued.is_empty() {
            return;
        }
        let message = s.queued.remove(0);
        match message.system {
            Some(kind) => self.send_system(sid, message.text, &kind, cx),
            None => self.send_user(sid, message.text, message.images, cx),
        }
        // Cleared only now: the message is in the transcript (or back in the queue).
        self.save(sid);
        self.persist_pending();
    }

    pub(super) fn steer(&mut self, sid: u64, mid: u64, now: bool, cx: &mut Context<Self>) {
        self.auto_unarchive(sid, cx);
        let Some(s) = self.session_mut(sid) else { return };
        let (Some(client), Some(acp)) = (s.client.clone(), s.acp_id.clone()) else { return };
        let Some(message) = s.queued.iter_mut().find(|m| m.id == mid) else { return };
        message.steering = true;
        let blocks = steer_blocks(&message.text, &message.images);
        let generation = s.connection.generation();
        let rx = client.steer(&acp, &blocks, mid, now);
        cx.spawn(async move |this, cx| {
            let reply = moe_acp::flat(rx.await);
            this.update(cx, |this, cx| {
                let Some(s) = this.session_mut(sid).filter(|s| s.connection.is_current(generation)) else { return };
                match reply {
                    Ok(v) if v["pending"] == true => return,
                    Ok(_) => s.accept_steer(mid),
                    Err(e) => {
                        tracing::warn!(sid, error = %e, "steer refused; the message waits for the next turn");
                        if let Some(m) = s.queued.iter_mut().find(|m| m.id == mid) {
                            m.steering = false;
                            m.changing = false;
                        }
                    }
                }
                this.send_queued(sid, cx);
                cx.notify();
            })
            .ok();
        }).detach();
    }

    pub fn queue_action(&mut self, sid: u64, mid: u64, action: QueueAction, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.session_mut(sid) else { return };
        let Some(idx) = s.queued.iter().position(|m| m.id == mid && !m.changing) else { return };
        let restore = matches!(action, QueueAction::Edit | QueueAction::TakeBack);
        if s.queued[idx].steering {
            let (Some(c), Some(acp)) = (&s.client, &s.acp_id) else { return };
            s.queued[idx].changing = true;
            let generation = s.connection.generation();
            let rx = c.change_steer(acp, mid, action == QueueAction::SendNow);
            cx.spawn_in(window, async move |this, cx| {
                let r = moe_acp::flat(rx.await);
                this.update_in(cx, |this, window, cx| {
                    let Some(s) = this.session_mut(sid).filter(|s| s.connection.is_current(generation)) else { return };
                    let Some(idx) = s.queued.iter().position(|m| m.id == mid) else { return };
                    s.queued[idx].changing = false;
                    match r {
                        Ok(v) if v["resendFailed"].is_string() => {
                            s.queued[idx].steering = false;
                            this.send_queued(sid, cx);
                        }
                        Ok(v) if v["applied"] == true => {
                            if action != QueueAction::SendNow {
                                let message = s.queued.remove(idx);
                                if restore {
                                    this.restore_message(message, window, cx);
                                }
                                this.send_queued(sid, cx);
                            }
                        }
                        _ => {
                            let take_back = action == QueueAction::TakeBack;
                            s.queued[idx].take_back_failed = take_back;
                            window.push_notification(this.i18n.t(if take_back { "queue-take-back-failed" } else { "queue-change-failed" }), cx);
                        }
                    }
                    cx.notify();
                }).ok();
            }).detach();
        } else if action == QueueAction::SendNow {
            if s.running && s.agent == AgentKind::Claude {
                self.steer(sid, mid, true, cx);
            } else {
                let message = s.queued.remove(idx);
                s.queued.insert(0, message);
                if s.running {
                    self.cancel_turn(sid, cx);
                } else {
                    self.send_queued(sid, cx);
                }
            }
        } else {
            let message = s.queued.remove(idx);
            if restore {
                self.restore_message(message, window, cx);
            }
        }
        self.persist_pending();
        cx.notify();
    }

    fn restore_message(&mut self, message: PendingMessage, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.composer.read(cx).value().to_string();
        let text = [message.text, draft].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
        self.restore_attachments(message.images, false);
        self.composer.update(cx, |s, cx| {
            crate::app::fill_composer(s, text, window, cx);
        });
    }

    pub fn jump_to_latest(&mut self, cx: &mut Context<Self>) {
        self.follow = true;
        self.list.set_follow_mode(gpui::FollowMode::Tail);
        cx.notify();
    }
}

/// Content blocks for `_moe/steer`: appends each design reference's `prompt_block` to the text,
/// matching `send_user_inner`, followed by the image blocks.
fn steer_blocks(text: &str, images: &[Img]) -> Vec<serde_json::Value> {
    let mut blocks = Vec::new();
    let sent = crate::design_ref::prompt_text_with_designs(text, images);
    if !sent.is_empty() {
        blocks.push(json!({"type": "text", "text": sent}));
    }
    blocks.extend(images.iter().map(Img::to_block));
    blocks
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use moe_core::{DesignMeta, Img};

    use super::steer_blocks;

    fn design_img() -> Img {
        let mut im = Img::new("image/png", vec![0x89, b'P', b'N', b'G']);
        im.design = Some(Arc::new(DesignMeta {
            doc: "doc-1".into(),
            doc_name: "Checkout.figcraft".into(),
            frame: 10,
            frame_name: "Hero".into(),
            layer: Some((42, "Buy button".into())),
            facts: "160×44 fill #0066ff radius 8".into(),
            context: "{\"role\":\"cta\"}".into(),
        }));
        im
    }

    #[test]
    fn steer_blocks_appends_design_prompt_block_with_text() {
        let blocks = steer_blocks("Make this pill-shaped", &[design_img()]);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0]["type"], "text");
        let sent = blocks[0]["text"].as_str().expect("text block");
        assert!(sent.starts_with("Make this pill-shaped\n\n[Design reference]\n"));
        assert!(sent.contains("document: Checkout.figcraft"));
        assert!(sent.contains("frame: Hero (id 10)"));
        assert!(sent.contains("layer: Buy button (id 42)"));
        assert!(sent.contains("details: 160×44 fill #0066ff radius 8"));
        assert!(sent.contains("design_context: {\"role\":\"cta\"}"));
        assert_eq!(blocks[1]["type"], "image");
        assert_eq!(blocks[1]["mimeType"], "image/png");
    }

    #[test]
    fn steer_blocks_emits_design_prompt_block_without_user_text() {
        let blocks = steer_blocks("", &[design_img()]);
        assert_eq!(blocks.len(), 2);
        let sent = blocks[0]["text"].as_str().expect("text block");
        assert!(sent.starts_with("[Design reference]\n"));
        assert!(sent.contains("document: Checkout.figcraft"));
        assert!(sent.contains("layer: Buy button (id 42)"));
        assert_eq!(blocks[1]["type"], "image");
    }

    #[test]
    fn steer_blocks_keeps_plain_messages_unchanged() {
        let blocks = steer_blocks("Hello", &[Img::new("image/png", vec![1, 2, 3])]);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0], serde_json::json!({"type": "text", "text": "Hello"}));
        assert_eq!(blocks[1]["type"], "image");

        let only_img = steer_blocks("", &[Img::new("image/png", vec![1, 2, 3])]);
        assert_eq!(only_img.len(), 1);
        assert_eq!(only_img[0]["type"], "image");
    }
}

/// Puts a stored snapshot back on the sessions. A digest becomes one note at the end of the
/// coordinator's queue (no timer is re-armed, so it is not sent twice).
fn apply_pending(snap: &crate::pending::Snapshot, sessions: &mut [crate::session::Session], coord_queue: &mut HashMap<u64, Vec<String>>) {
    if snap.is_empty() {
        return;
    }
    let id_of = |sessions: &[crate::session::Session], key: &str| sessions.iter().find(|s| s.key == key).map(|s| s.id);
    for (key, msgs) in &snap.queued {
        if let Some(s) = sessions.iter_mut().find(|s| &s.key == key) {
            s.queued = msgs.iter().map(crate::pending::load_message).collect();
        } else {
            tracing::warn!(key, n = msgs.len(), "pending messages for a session that no longer exists; dropped");
        }
    }
    for (key, blocks) in &snap.prompts {
        if let Some(s) = sessions.iter_mut().find(|s| &s.key == key) {
            s.queue = blocks.iter().cloned().collect();
        }
    }
    for (key, notes) in &snap.coord_queue {
        if let Some(id) = id_of(sessions, key) {
            coord_queue.entry(id).or_default().extend(notes.iter().cloned());
        } else {
            tracing::warn!(key, "pending coordinator notices for a session that no longer exists; dropped");
        }
    }
    for (key, items) in &snap.coord_later {
        if let Some(id) = id_of(sessions, key) {
            let digest = crate::orchestra::notices::digest(&crate::pending::load_routines(items));
            coord_queue.entry(id).or_default().push(digest);
        } else {
            tracing::warn!(key, "pending digest for a session that no longer exists; dropped");
        }
    }
    tracing::info!(queued = snap.queued.len(), notices = snap.coord_queue.len(), digests = snap.coord_later.len(), "pending queues restored");
}

#[cfg(test)]
pub(super) fn apply_pending_for_test(snap: &crate::pending::Snapshot, sessions: &mut [crate::session::Session], coord_queue: &mut HashMap<u64, Vec<String>>) {
    apply_pending(snap, sessions, coord_queue);
}

#[cfg(test)]
mod pending_tests {
    use super::*;
    use crate::pending::*;

    #[test]
    fn restore_keeps_queue_order_and_folds_the_digest_into_the_notices() {
        let mut s = crate::session::Session::new(7, AgentKind::Claude, std::path::PathBuf::from("/tmp"), moe_core::Level::default());
        s.key = "abc".into();
        let mut sessions = vec![s];
        let mut snap = Snapshot::default();
        let msgs = [("one", None), ("two", Some("note")), ("three", None)].map(|(t, sys)| store_message(&crate::session::PendingMessage::new(t.into(), vec![], sys)));
        snap.queued.insert("abc".into(), msgs.to_vec());
        snap.coord_queue.insert("abc".into(), vec!["first".into()]);
        snap.coord_later.insert("abc".into(), vec![StoredRoutine { key: "1".into(), line: "#1 → done".into() }]);
        let mut cq = HashMap::new();
        apply_pending(&Snapshot::from_json(&snap.to_json()), &mut sessions, &mut cq);
        let q: Vec<_> = sessions[0].queued.iter().map(|m| (m.text.as_str(), m.system.as_deref())).collect();
        assert_eq!(q, [("one", None), ("two", Some("note")), ("three", None)]);
        let notes = &cq[&7];
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0], "first");
        assert!(notes[1].contains("#1"));
    }
}
