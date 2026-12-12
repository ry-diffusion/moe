
use gpui::{Context, Window};
use moe_core::Img;
use serde_json::json;

use moe_host::session::PendingMessage;
use moe_host::queue::{ChangeDone, Next, QueuePlan, SteerDone};
use super::*;

impl Moe {
    /// Writes the queued messages and coordinator notices when they changed (ADR 0038); the host owns the rule.
    pub fn persist_pending(&mut self) {
        self.door_persist_pending();
    }

    /// Puts back what a previous run left pending, as the Host does at startup. Tests simulate a restart with it.
    #[cfg(test)]
    pub(super) fn restore_pending(&mut self) {
        self.with_host(|h| {
            h.restore_pending();
        });
    }

    /// Sends what `restore_pending` brought back to the sessions that are idle.
    pub(super) fn deliver_restored(&mut self, cx: &mut Context<Self>) {
        let coords: Vec<u64> = self.door_coord_queue_ids();
        for cid in coords {
            self.flush_coordinator(cid, cx);
        }
        let ids: Vec<u64> = self.sessions().all().filter(|s| s.has_unsent()).map(moe_proto::SessionRead::id).collect();
        for sid in ids {
            self.send_queued(sid, cx);
        }
        self.persist_pending();
    }

    /// Sends the session's oldest local message once the agent is idle (the host decides which, see `Host::next_queued`).
    pub fn send_queued(&mut self, sid: u64, cx: &mut Context<Self>) {
        let next = self.door_next_queued(sid);
        cx.spawn(async move |this, cx| {
            let Some(Edited::Next(Some(next))) = next.await else { return };
            this.update(cx, |this, cx| this.send_next(sid, next, cx)).ok();
        })
        .detach();
    }

    fn send_next(&mut self, sid: u64, next: Next, cx: &mut Context<Self>) {
        match next {
            Next::Blocks(blocks) => {
                self.send_blocks_next(sid, blocks, true, cx);
                self.persist_pending();
            }
            Next::System { text, kind } => self.sent_from_queue(sid, |this, cx| this.send_system(sid, text, &kind, cx), cx),
            Next::User { text, images, files } => self.sent_from_queue(sid, |this, cx| this.send_user_files(sid, text, images, files, cx), cx),
        }
    }

    fn sent_from_queue(&mut self, sid: u64, send: impl FnOnce(&mut Self, &mut Context<Self>), cx: &mut Context<Self>) {
        send(self, cx);
        // Cleared only now: the message is in the transcript (or back in the queue).
        self.save(sid);
        self.persist_pending();
    }

    pub(super) fn steer(&mut self, sid: u64, mid: u64, now: bool, cx: &mut Context<Self>) {
        let begin = self.door_begin_steer(sid, mid, |m| steer_blocks(&m.text, &m.images, &m.files));
        cx.spawn(async move |this, cx| {
            let Some((unarchived, Some(Edited::Steer(req)))) = begin.await else { return };
            if unarchived {
                this.update(cx, |_, cx| cx.notify()).ok();
            }
            let Some(req) = req else { return };
            let rx = req.client.steer(&req.acp, &req.blocks, mid, now);
            let generation = req.generation;
            let reply = moe_acp::flat(rx.await);
            let Ok(settle) = this.update(cx, |this, _| this.door_edit_async(sid, SessionEdit::SteerReply { generation, mid, reply })) else { return };
            let settle = settle.await;
            this.update(cx, |this, cx| {
                if matches!(settle, Some(Edited::SteerDone(SteerDone::Settled))) {
                    this.send_queued(sid, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn queue_action(&mut self, sid: u64, mid: u64, action: moe_host::queue::QueueAction, window: &mut Window, cx: &mut Context<Self>) {
        let plan = self.door_edit_async(sid, SessionEdit::PlanQueueAction { mid, action });
        cx.spawn_in(window, async move |this, cx| {
            let Some(Edited::Plan(plan)) = plan.await else { return };
            this.update_in(cx, |this, window, cx| this.queue_planned(sid, mid, action, plan, window, cx)).ok();
        })
        .detach();
    }

    /// The Host planned what the queue action means: run it (the plan is the decision, this is the window and the agent).
    fn queue_planned(&mut self, sid: u64, mid: u64, action: moe_host::queue::QueueAction, plan: QueuePlan, window: &mut Window, cx: &mut Context<Self>) {
        match plan {
            QueuePlan::Nothing => return,
            QueuePlan::ChangeSteer { client, acp, generation, now } => {
                let rx = client.change_steer(&acp, mid, now);
                cx.spawn_in(window, async move |this, cx| {
                    let r = moe_acp::flat(rx.await);
                    let Ok(done) = this.update(cx, |this, _| this.door_edit_async(sid, SessionEdit::ChangeReply { generation, mid, action, reply: r })) else { return };
                    let Some(Edited::ChangeDone(done)) = done.await else { return };
                    this.update_in(cx, |this, window, cx| {
                        match done {
                            ChangeDone::Stale => return,
                            ChangeDone::Resent => this.send_queued(sid, cx),
                            ChangeDone::Applied { restore, flush } => {
                                if let Some(message) = restore {
                                    this.restore_message(message, window, cx);
                                }
                                if flush {
                                    this.send_queued(sid, cx);
                                }
                            }
                            ChangeDone::Failed { take_back } => {
                                window.push_notification(this.i18n.t(if take_back { "queue-take-back-failed" } else { "queue-change-failed" }), cx);
                            }
                        }
                        cx.notify();
                    }).ok();
                }).detach();
            }
            QueuePlan::Steer => self.steer(sid, mid, true, cx),
            QueuePlan::CancelTurn => self.cancel_turn(sid, cx),
            QueuePlan::Flush => self.send_queued(sid, cx),
            QueuePlan::Removed(restore) => {
                if let Some(message) = restore {
                    self.restore_message(message, window, cx);
                }
            }
        }
        self.persist_pending();
        cx.notify();
    }

    fn restore_message(&mut self, message: PendingMessage, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.composer.read(cx).value().to_string();
        let text = [message.text, draft].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
        self.restore_attachments(message.images, false);
        self.files.extend(message.files);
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
fn steer_blocks(text: &str, images: &[Img], files: &[moe_core::FileRef]) -> Vec<serde_json::Value> {
    let mut blocks = Vec::new();
    let sent = crate::design_ref::prompt_text_with_designs(text, images);
    if !sent.is_empty() {
        blocks.push(json!({"type": "text", "text": sent}));
    }
    blocks.extend(images.iter().map(Img::to_block));
    blocks.extend(files.iter().map(moe_core::FileRef::block));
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
        let blocks = steer_blocks("Make this pill-shaped", &[design_img()], &[]);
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
        let blocks = steer_blocks("", &[design_img()], &[]);
        assert_eq!(blocks.len(), 2);
        let sent = blocks[0]["text"].as_str().expect("text block");
        assert!(sent.starts_with("[Design reference]\n"));
        assert!(sent.contains("document: Checkout.figcraft"));
        assert!(sent.contains("layer: Buy button (id 42)"));
        assert_eq!(blocks[1]["type"], "image");
    }

    #[test]
    fn steer_blocks_keeps_plain_messages_unchanged() {
        let blocks = steer_blocks("Hello", &[Img::new("image/png", vec![1, 2, 3])], &[]);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0], serde_json::json!({"type": "text", "text": "Hello"}));
        assert_eq!(blocks[1]["type"], "image");

        let only_img = steer_blocks("", &[Img::new("image/png", vec![1, 2, 3])], &[]);
        assert_eq!(only_img.len(), 1);
        assert_eq!(only_img[0]["type"], "image");
    }
}

#[cfg(test)]
mod pending_tests {
    use super::*;
    use moe_acp::AgentKind;
    use moe_host::host::apply_pending;
    use moe_host::pending::*;

    #[test]
    fn restore_keeps_queue_order_and_folds_the_digest_into_the_notices() {
        let mut s = moe_host::session::Session::new(7, AgentKind::Claude, std::path::PathBuf::from("/tmp"), moe_core::Level::default());
        s.key = "abc".into();
        let mut sessions = vec![s];
        let mut snap = Snapshot::default();
        let msgs = [("one", None), ("two", Some("note")), ("three", None)].map(|(t, sys)| store_message(&moe_host::session::PendingMessage::new(t.into(), vec![], sys)));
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
