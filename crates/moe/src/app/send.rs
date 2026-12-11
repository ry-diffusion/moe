use std::path::PathBuf;
use std::time::Duration;

use futures::future::Either;
use gpui::{ClipboardEntry, ClipboardItem, Context, Window};
use moe_core::{Img, Item};
use serde_json::{Value, json};

use crate::slash::MoeCmd;
use moe_host::session::PendingMessage;
use moe_host::send::{BuiltPrompt, Delivery, Hold, ModelStep, Outgoing};
use super::host_door::SendPrep;
use super::*;

impl Moe {
    pub fn pick_images(&mut self, cx: &mut Context<Self>) {
        let rx = moe_ui::platform::platform(cx).pick_paths(cx, moe_ui::platform::PickPaths { files: true, directories: true, multiple: true, prompt: Some(self.i18n.t("attach")) });
        cx.spawn(async move |this, cx| {
            if let Some(paths) = rx.await {
                this.update(cx, |this, cx| this.attach_paths(&paths, cx)).ok();
            }
        })
        .detach();
    }

    /// Images become attachments (thumbnail, sent as an image); every other file or folder becomes a
    /// chip that sends its path (card #493).
    pub fn attach_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let (images, files) = classify_paths(paths, |p| std::fs::read(p));
        self.attachments.extend(images);
        for f in files {
            if !self.files.iter().any(|x| x.path == f.path) {
                self.files.push(f);
            }
        }
        cx.notify();
    }

    /// ⌘V with files or an image on the clipboard attaches them. Returns false to let the input paste text.
    pub fn paste_image(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(item) = moe_ui::platform::platform(cx).read_clipboard(cx) else { return false };
        // Files copied in Finder come with the path as text too: the files win.
        let copied: Vec<PathBuf> = item.entries().iter().filter_map(|e| if let ClipboardEntry::ExternalPaths(p) = e { Some(p.paths().to_vec()) } else { None }).flatten().collect();
        if !copied.is_empty() {
            tracing::info!(n = copied.len(), "files pasted");
            self.attach_paths(&copied, cx);
            return true;
        }
        let mut any = false;
        for e in item.entries() {
            if let ClipboardEntry::Image(img) = e {
                let mime = img.format.mime_type();
                tracing::info!(mime, bytes = img.bytes.len(), "image pasted");
                self.attachments.push(Img::new(mime, img.bytes.clone()));
                any = true;
            }
        }
        if any {
            cx.notify();
        }
        any
    }

    pub fn copy_last(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.cur().and_then(|s| s.t.last_agent_text()) {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        }
    }

    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit_message(window, false, cx);
    }

    pub(super) fn is_busy(&self, sid: u64) -> bool {
        self.sessions().get(sid).is_some_and(moe_proto::SessionRead::turn_active)
    }

    /// Busy session: the message joins the running turn (steer, ADR 0012); agy can't steer,
    /// so it queues and goes out when the turn ends.
    pub(super) fn queue_message(&mut self, sid: u64, text: String, images: Vec<Img>, files: Vec<moe_core::FileRef>, defer: bool, cx: &mut Context<Self>) {
        let Some(key) = self.sessions().get(sid).map(|s| s.key().to_string()) else { return };
        let images = images.into_iter().map(|i| self.stash_image(i)).collect();
        // ⌘Enter defers (`later`); Enter joins the running turn (`next`).
        let priority = Some(if defer { moe_proto::Delivery::Later } else { moe_proto::Delivery::Next });
        let _ = self.ui_command(moe_proto::Command::Send { session_id: key, message: text, priority, images, files }, cx);
        self.jump_to_latest(cx);
    }

    /// Line comments from the Changes panel, as one prompt: queued/steered when the agent is busy.
    pub fn send_review(&mut self, sid: u64, text: String, cx: &mut Context<Self>) {
        if self.is_busy(sid) {
            self.queue_message(sid, text, vec![], vec![], false, cx);
        } else {
            self.send_user(sid, text, vec![], cx);
        }
    }

    pub(crate) fn submit_message(&mut self, window: &mut Window, defer: bool, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value().trim().to_string();
        if text.is_empty() && self.attachments.is_empty() && self.files.is_empty() && self.design_refs.list.is_empty() {
            return;
        }
        // Typed into a session whose transcript has not loaded: keep the text, nothing goes out yet.
        if self.current().is_some_and(|s| !s.can_send()) {
            return;
        }
        let own_cmd = crate::slash::moe_command(&text);
        if own_cmd.is_none() && self.design_refs.has_pending_no_preview() {
            self.design_refs.defer_send(window.window_handle(), self.current_id(), defer);
            cx.notify();
            return;
        }
        self.composer.update(cx, |s, cx| s.set_value("", window, cx));
        // Moe's own commands (not sent to the agent).
        match own_cmd {
            Some(MoeCmd::Clear) => {
                if let Some(id) = self.current_id() {
                    self.clear_session(id, cx);
                }
                return;
            }
            Some(MoeCmd::Remember(rule)) => {
                let dir = self.mention_dir();
                let rule = rule.as_str();
                if rule.is_empty() {
                    self.notify_simple("remember", self.i18n.t("mem-usage"), None, moe_plugins::wit_ui::Color::Amber, cx);
                } else {
                    match moe_host::memory::append_rule(&dir, rule) {
                        Ok(true) => self.notify_simple("remember", self.i18n.t("mem-saved"), Some(rule.to_string()), moe_plugins::wit_ui::Color::Green, cx),
                        Ok(false) => self.notify_simple("remember", self.i18n.t("mem-exists"), Some(rule.to_string()), moe_plugins::wit_ui::Color::Muted, cx),
                        Err(e) => self.notify_simple("remember", e.to_string(), None, moe_plugins::wit_ui::Color::Red, cx),
                    }
                }
                return;
            }
            Some(MoeCmd::Map) => {
                self.open_symbol_map(window, cx);
                return;
            }
            None => {}
        }
        // Moe's own commands above never reach the agent, even while a turn runs.
        // Busy: like Claude Desktop, the message joins the running turn (steer, ADR 0012); agy
        // can't steer, so it queues and goes out when the turn ends.
        let images = self.take_attachments();
        let files = std::mem::take(&mut self.files);
        if text.is_empty() && images.is_empty() && files.is_empty() {
            return;
        }
        if let Some(id) = self.current_id()
            && self.is_busy(id)
        {
            self.queue_message(id, text, images, files, defer, cx);
            return;
        }
        let key = if let Some(key) = self.cur().map(|s| s.key.clone()) {
            key
        } else {
            let cmd = moe_proto::Command::NewSession { title: None, prompt: None, agent: Some(self.agent.code().to_string()), cwd: self.cwd.display().to_string(), model: None, effort: None, perm_mode: None };
            let Ok(started) = self.call::<moe_proto::SessionStarted>(cmd, cx) else { return };
            started.session_id
        };
        self.jump_to_latest(cx);
        let images = images.into_iter().map(|i| self.stash_image(i)).collect();
        let _ = self.ui_command(moe_proto::Command::Send { session_id: key, message: text, priority: None, images, files }, cx);
    }

    pub(crate) fn notify_simple(&mut self, id: &str, title: String, body: Option<String>, color: moe_plugins::wit_ui::Color, cx: &mut Context<Self>) {
        self.notify(
            id,
            moe_plugins::wit_ui::Notification {
                title,
                body,
                color,
                progress: moe_plugins::wit_ui::Progress::None,
                sticky: false,
                buttons: vec![],
            },
        );
        cx.notify();
    }

    /// Generates and displays the lightweight symbol map of the active folder.
    pub fn open_symbol_map(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dir = self.mention_dir();
        let wh = window.window_handle();
        let entity = cx.entity();
        let (title, copy_lbl, insert_lbl, empty_msg) = (
            self.i18n.t("map-title"),
            self.i18n.t("set-copy-cmd"),
            self.i18n.t("map-insert"),
            self.i18n.t("map-empty"),
        );
        cx.spawn(async move |this, cx| {
            let map = cx
                .background_executor()
                .spawn(async move {
                    let files = crate::mention::list(&dir);
                    moe_core::repomap::build_map(&dir, &files, 8_000)
                })
                .await;
            if map.is_empty() {
                let _ = this.update(cx, |this, cx| {
                    this.notify_simple("map-empty", empty_msg, None, moe_plugins::wit_ui::Color::Muted, cx);
                });
                return;
            }
            let _ = wh.update(cx, |_, window, cx| {
                let inserted = format!("[Symbol Map]\n{map}");
                let e = entity.clone();
                crate::view::open_preview_dialog(
                    window,
                    cx,
                    title,
                    map,
                    "",
                    copy_lbl,
                    Some((
                        insert_lbl,
                        std::sync::Arc::new(move |window, cx| {
                            let val = inserted.clone();
                            e.update(cx, |this, cx| {
                                this.composer.update(cx, |st, cx| {
                                    let cur = st.value().to_string();
                                    let next = if cur.trim().is_empty() { val.clone() } else { format!("{cur}\n\n{val}") };
                                    crate::app::fill_composer(st, next, window, cx);
                                });
                                cx.notify();
                            });
                        }),
                    )),
                );
            });
        })
        .detach();
    }

    /// A message from the user (or another session): resets the orchestrator's round count
    /// and captures a hidden git checkpoint of the working tree in the background (ADR 0020).
    pub fn send_user(&mut self, sid: u64, text: String, images: Vec<Img>, cx: &mut Context<Self>) {
        self.send_user_inner(sid, text, images, vec![], None, cx);
    }

    /// [`Self::send_user`] with files and folders attached by path.
    pub fn send_user_files(&mut self, sid: u64, text: String, images: Vec<Img>, files: Vec<moe_core::FileRef>, cx: &mut Context<Self>) {
        self.send_user_inner(sid, text, images, files, None, cx);
    }

    fn send_user_inner(&mut self, sid: u64, text: String, images: Vec<Img>, files: Vec<moe_core::FileRef>, system: Option<&str>, cx: &mut Context<Self>) {
        let _g = crate::slow::guard("send_user");
        // The Host decides (loading: held and loading; asleep: held; otherwise unarchived and built) in one message, posted now, so two
        // sends decide in the order they were made. The UI thread does not wait: the answer comes back in the spawn (card #507).
        let prep = self.door_prepare_send(sid, text, images, files, system.map(str::to_string));
        cx.spawn(async move |this, cx| {
            let Some(prep) = prep.await else { return };
            this.update(cx, |this, cx| this.sent_prepared(sid, prep, cx)).ok();
        })
        .detach();
    }

    /// What the Host answered for a user message: it waits in the queue, or its prompt is built and goes on.
    fn sent_prepared(&mut self, sid: u64, prep: SendPrep, cx: &mut Context<Self>) {
        let built = match prep {
            // Held and saved by the Host; the load was started there.
            SendPrep::Loading => {
                cx.notify();
                return;
            }
            SendPrep::Held => {
                // Whether it was unarchived or not, the queue changed: draw it.
                cx.notify();
                return;
            }
            SendPrep::Built { unarchived, built } => {
                if unarchived {
                    cx.notify();
                }
                let Some(built) = built else { return };
                built
            }
        };
        let BuiltPrompt { mut blocks, handoff, encode, checkpoint } = built;
        if let Some((ckpt_dir, ref_name)) = checkpoint {
            cx.background_executor()
                .spawn(async move {
                    if let Err(e) = moe_host::checkpoint::capture(&ckpt_dir, &ref_name) {
                        tracing::debug!(ref_name, error = %e, "checkpoint skipped");
                    }
                })
                .detach();
        }
        let Some((images, slot)) = encode else {
            self.send_blocks_next(sid, blocks, handoff, cx);
            return;
        };
        // Base64 of big images is slow: encode off the main thread. The slot keeps the send order.
        cx.spawn(async move |this, cx| {
            let encoded = cx.background_executor().spawn(async move { images.iter().map(Img::to_block).collect::<Vec<_>>() }).await;
            blocks.extend(encoded);
            let _ = this.update(cx, |this, cx| this.slot_ready(sid, slot, blocks, handoff, cx));
        })
        .detach();
    }

    /// An image prompt finished encoding: sends it, and any later prompts that were waiting behind it.
    fn slot_ready(&mut self, sid: u64, slot: u64, blocks: Vec<Value>, first: bool, cx: &mut Context<Self>) {
        let fill = self.door_edit_async(sid, SessionEdit::FillSlot { slot, blocks, first });
        cx.spawn(async move |this, cx| {
            let Some(Edited::Slot(ready)) = fill.await else { return };
            this.update(cx, |this, cx| {
                for (blocks, first) in ready {
                    this.deliver_blocks(sid, blocks, first, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// A message Moe writes to an agent (instructions, briefs, [moe] notes): sent like a
    /// user message, shown as a compact row of kind `kind`.
    pub fn send_system(&mut self, sid: u64, text: String, kind: &str, cx: &mut Context<Self>) {
        self.send_user_inner(sid, text, vec![], vec![], Some(kind), cx);
    }

    pub(super) fn send_blocks(&mut self, sid: u64, blocks: Vec<Value>, cx: &mut Context<Self>) {
        self.send_blocks_next(sid, blocks, false, cx);
    }

    pub(super) fn send_blocks_next(&mut self, sid: u64, blocks: Vec<Value>, first: bool, cx: &mut Context<Self>) {
        let route = self.door_edit_async(sid, SessionEdit::RouteBlocks { blocks, first });
        cx.spawn(async move |this, cx| {
            let Some(Edited::Route(routed)) = route.await else { return };
            this.update(cx, |this, cx| match routed {
                Err(Hold::Loading) => {
                    this.persist_pending();
                    this.ensure_loaded(sid, cx);
                }
                Ok(Some(blocks)) => this.deliver_blocks(sid, blocks, first, cx),
                Ok(None) => {}
            })
            .ok();
        })
        .detach();
    }

    fn deliver_blocks(&mut self, sid: u64, blocks: Vec<Value>, first: bool, cx: &mut Context<Self>) {
        let begin = self.door_edit_async(sid, SessionEdit::BeginDelivery { blocks, first });
        cx.spawn(async move |this, cx| {
            let Some(Edited::Delivery(delivery)) = begin.await else { return };
            this.update(cx, |this, cx| this.deliver_begun(sid, delivery, cx)).ok();
        })
        .detach();
    }

    /// The Host took the blocks for delivery: buffer them until the agent is connected, or send them.
    fn deliver_begun(&mut self, sid: u64, delivery: Delivery, cx: &mut Context<Self>) {
        let out = match delivery {
            Delivery::Gone => return,
            Delivery::Buffered { connecting } => {
                self.persist_pending();
                if !connecting {
                    self.connect(sid, cx);
                }
                cx.notify();
                return;
            }
            Delivery::Send(out) => *out,
        };
        let Outgoing { client, acp, blocks, meta, configure_model, generation, started } = out;
        let configure_model = configure_model.map(|model| {
            let (client, acp) = (client.clone(), acp.clone());
            async move { client.set_model_config(&acp, &model).await }
        });
        let send = move || {
            tracing::info!(sid, "prompt sent");
            client.prompt(&acp, blocks, meta)
        };
        let pending = match configure_model {
            Some(configure) => Either::Left((configure, send)),
            None => Either::Right(send()),
        };
        cx.spawn(async move |this, cx| {
            let rx = match pending {
                Either::Right(rx) => rx,
                Either::Left((configure, send)) => {
                    let result = configure.await;
                    let Ok(reply) = this.update(cx, |this, _| this.door_edit_async(sid, SessionEdit::ModelConfigReply { generation, started, result })) else { return };
                    let reply = reply.await;
                    let rx = this.update(cx, |this, cx| match reply {
                        Some(Edited::Model(ModelStep::Send)) => Some(send()),
                        Some(Edited::Model(ModelStep::End(r))) => {
                            this.turn_done(sid, r, cx);
                            None
                        }
                        _ => None,
                    });
                    let Ok(Some(rx)) = rx else { return };
                    rx
                }
            };
            let r = moe_acp::flat(rx.await);
            this.update(cx, |this, cx| {
                if this.is_current_connection(sid, generation) {
                    this.turn_done(sid, r, cx);
                }
            }).ok();
        })
        .detach();
        self.worker_resumed(sid, cx);
        self.ensure_ticking(cx);
        cx.notify();
    }

    pub fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.cur() else { return };
        let id = s.id;
        let pending = s.queued.iter().rfind(|m| m.system.is_none());
        match pending {
            Some(m) if m.changing => {}
            Some(m) if !m.take_back_failed => self.queue_action(id, m.id, moe_host::queue::QueueAction::TakeBack, window, cx),
            _ if s.running => {
                let key = s.key.clone();
                let _ = self.ui_command(moe_proto::Command::Cancel { session_id: key }, cx);
            }
            _ => {}
        }
    }

    /// Cancels session `sid`'s turn (■ and `stop_session`). If the agent hasn't ended it within
    /// 5 s (dead or idle holder, a reply lost across a restart), the turn is closed locally so
    /// the session never stays "running" for good.
    pub fn cancel_turn(&mut self, sid: u64, cx: &mut Context<Self>) {
        let begin = self.door_edit_async(sid, SessionEdit::BeginCancel);
        cx.spawn(async move |this, cx| {
            let Some(Edited::Cancel(Some(started))) = begin.await else { return };
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let Ok(stuck) = this.update(cx, |this, _| this.door_edit_async(sid, SessionEdit::TurnStuck { started })) else { return };
            let stuck = stuck.await;
            this.update(cx, |this, cx| {
                if matches!(stuck, Some(Edited::Stuck(true))) {
                    tracing::warn!(sid, "agent did not end the cancelled turn; closing it locally");
                    this.turn_done(sid, Ok(json!({"stopReason": "cancelled"})), cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Host side of `AnswerPermission`: the permission buttons reach it through the client (see `write.rs`).
    pub(super) fn apply_permission_answer(&mut self, sid: u64, idx: usize, option: usize, cx: &mut Context<Self>) {
        self.edit(sid, SessionEdit::AnswerPermission { idx, option });
        cx.notify();
    }

    /// The current session's open `AskUserQuestion` item.
    pub fn pending_ask(&self) -> Option<(u64, usize)> {
        self.cur().and_then(|s| s.t.items.iter().rposition(|it| matches!(it, Item::Permission(p) if p.answer.is_none() && !p.questions.is_empty())).map(|i| (s.id, i)))
    }

    /// Changes open `AskUserQuestion` item `idx` with `f`; sends the answers when `f` says so.
    /// A page change loads that question's own "Other" text into the field.
    pub fn ask(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>, edit: AskEdit) {
        self.ask_done(sid, idx, window, cx, edit);
    }

    fn ask_done(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>, edit: AskEdit) -> moe_host::edit::AskDone {
        let Some(Edited::Ask(done)) = self.edit(sid, SessionEdit::Ask { idx, edit }) else { return moe_host::edit::AskDone::default() };
        if let Some(text) = done.other_text.clone() {
            self.ask_other.update(cx, |st, cx| st.set_value(text, window, cx));
        }
        if done.send {
            self.submit_answers(sid, idx, window, cx);
        }
        cx.notify();
        done
    }

    /// [`Self::ask`] from a button: the card keeps the keyboard afterwards.
    pub fn ask_focused(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>, edit: AskEdit) {
        self.ask(sid, idx, window, cx, edit);
        window.focus(&self.ask_focus, cx);
    }

    /// Picks option `o` of the question on screen; "Other" takes the keyboard to its field.
    pub fn pick_answer(&mut self, sid: u64, idx: usize, o: usize, window: &mut Window, cx: &mut Context<Self>) {
        let done = self.ask_done(sid, idx, window, cx, AskEdit::Pick(o));
        if done.picked_other {
            self.ask_other.update(cx, |st, cx| st.focus(window, cx));
        } else {
            window.focus(&self.ask_focus, cx);
        }
    }

    /// Sends `AskUserQuestion` item `idx`'s answers back to the agent once every question has one (through the client).
    pub fn submit_answers(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.sessions().get(sid) else { return };
        let Some(Item::Permission(p)) = s.transcript().items.get(idx) else { return };
        let Some(answers) = p.answers().filter(|_| p.answer.is_none()) else { return };
        let cmd = moe_proto::Command::AnswerPermission { session_id: s.key().to_string(), index: idx, option_id: None, answers: Some(answers.into_iter().collect()), remember: None };
        if self.ui_command(cmd, cx).is_err() {
            return;
        }
        self.ask_other.update(cx, |st, cx| st.set_value("", window, cx));
        // The card turns into a line; the keyboard goes back to the composer.
        if self.ask_focus.contains_focused(window, cx) {
            self.composer.update(cx, |st, cx| st.focus(window, cx));
        }
        cx.notify();
    }

    /// Host side of `AnswerPermission { answers }`: the form's answers go back to the agent and the card shows them.
    pub(super) fn apply_answers(&mut self, sid: u64, idx: usize, answers: &moe_proto::Answers) {
        let skipped = self.i18n.t("ask-skipped");
        self.edit(sid, SessionEdit::AnswerQuestions { idx, answers: answers.clone(), skipped_label: skipped });
    }

    /// Sends the orchestrator's pending suggestion (Lite mode, or after the round limit).
    pub fn send_suggestion(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        let Some(Edited::Prompt(Some(prompt))) = self.edit(sid, SessionEdit::TakeSuggestion { idx }) else { return };
        self.send_blocks(sid, vec![json!({"type": "text", "text": prompt})], cx);
    }
}

impl Moe {
    /// Loop guard for messages from `from` (None: Moe itself) to `to`. When it blocks the
    /// message, returns the note for the sender; the fourth identical send also reaches the user.
    pub(crate) fn guard_repeat(&mut self, from: Option<u64>, to: u64, msg: &str, cx: &mut Context<Self>) -> Option<String> {
        use moe_core::loopguard::Verdict;
        let key = from.and_then(|f| self.sessions().get(f)).map_or_else(|| "moe".to_string(), |s| s.key().to_string());
        let verdict = self.loop_guard.check(&key, to, msg);
        if verdict == Verdict::Deliver {
            return None;
        }
        let r = self.sessions().get(to);
        let (title, card) = r.map_or_else(|| (to.to_string(), None), |r| (r.display_title().to_string(), r.card_id()));
        let reply = r.and_then(|r| r.transcript().last_agent_text()).map_or_default(|t| crate::text::cut_chars(t, 300));
        tracing::warn!(from = %key, to, ?verdict, "repeated identical message not delivered");
        if verdict == Verdict::Escalate {
            let sent = crate::text::cut_chars(msg, 300);
            let text = self.i18n.ta("loop-needs-you", &[("from", key.clone().into()), ("to", title.clone().into()), ("sent", sent.into()), ("reply", reply.clone().into())]);
            self.needs_user(card.or_else(|| from.and_then(|f| self.sessions().get(f)).and_then(moe_proto::SessionRead::card_id)), text, cx);
        }
        Some(self.i18n.ta("loop-blocked", &[("to", title.into()), ("reply", reply.into())]))
    }

    /// Asks the user: moves the card to `needs_you` with `text` as the note, or raises a toast without one.
    pub(super) fn needs_user(&mut self, card: Option<i64>, text: String, cx: &mut Context<Self>) {
        if let Some(c) = card
            && self.move_card(c, "needs_you", Some(&text), cx).is_ok()
        {
            if let Some(card) = moe_host::store::read("card", |db| db.card(c)) {
                self.council_consider(&card, moe_host::orchestra::Subject::Escalation, text, cx);
            }
            return;
        }
        let title = self.i18n.t("needs-you-toast");
        self.notify_simple("needs-you", title, Some(text), moe_plugins::wit_ui::Color::Amber, cx);
    }

    /// Auto-continue stopped at its round limit: when the agent's last message waits for an
    /// answer, the parent orchestrator (or the card, or a toast) gets the question.
    pub(super) fn round_limit_question(&mut self, sid: u64, cx: &mut Context<Self>) {
        let Some(s) = self.sessions().get(sid) else { return };
        let Some(q) = s.transcript().last_agent_text().and_then(moe_core::loopguard::question) else { return };
        let (title, parent, card) = (s.display_title().to_string(), s.parent(), s.card_id());
        let q = crate::text::cut_chars(&q, 600);
        tracing::info!(sid, "round limit stopped a session with a pending question");
        let text = self.i18n.ta("limit-asks", &[("title", title.into()), ("question", q.into())]);
        match parent.filter(|p| self.sessions().get(*p).is_some()) {
            // A busy parent reads it when its turn ends (send_queued), instead of a second concurrent prompt.
            Some(p) => {
                let text = format!("[moe] {text}");
                if self.sessions().get(p).is_some_and(|s| s.turn_active() || s.queued().next().is_some()) {
                    self.edit(p, SessionEdit::Enqueue { message: PendingMessage::new(text, vec![], Some("note")), place: Place::Back });
                    self.persist_pending();
                    cx.notify();
                } else {
                    self.send_system(p, text, "note", cx);
                }
            }
            None if card.is_some() => self.needs_user(card, text, cx),
            None => {}
        }
    }
}


/// Splits dropped, picked or pasted paths: images are read as today (they go out as images); every
/// other file or folder is described with one `stat` and never read (card #493).
pub(crate) fn classify_paths(paths: &[PathBuf], mut read: impl FnMut(&std::path::Path) -> std::io::Result<Vec<u8>>) -> (Vec<Img>, Vec<moe_core::FileRef>) {
    let (mut images, mut files) = (vec![], vec![]);
    for p in paths {
        match Img::mime_for(p).filter(|_| !p.is_dir()) {
            Some(mime) => match read(p) {
                Ok(b) => images.push(Img::new(mime, b)),
                Err(e) => tracing::warn!(path = %p.display(), error = %e, "could not read image"),
            },
            None => files.push(moe_core::FileRef::describe(p)),
        }
    }
    (images, files)
}
