use std::path::PathBuf;
use std::time::{Duration, Instant};

use futures::future::Either;
use gpui::{ClipboardEntry, ClipboardItem, Context, Window};
use moe_acp::AgentKind;
use moe_core::orchestrator::Decision;
use moe_core::{Img, Item};
use serde_json::{Value, json};

use crate::slash::MoeCmd;
use crate::session::{PendingMessage, Session};
use super::*;

/// Answers permission item `idx` when the session's mode allows it without asking:
/// bypass allows everything once, accept-edits allows file edits. Returns true if answered.
pub(super) fn auto_answer(s: &mut Session, idx: usize) -> bool {
    let mode = s.perm_mode.clone();
    let client = s.client.clone();
    let Some(Item::Permission(p)) = s.t.items.get_mut(idx) else { return false };
    // Questions are for the user, whatever the mode.
    if p.answer.is_some() || !p.questions.is_empty() {
        return false;
    }
    let edit = p.command.is_none() && (p.title.starts_with("Edit") || p.title.starts_with("Write") || p.title.starts_with("MultiEdit"));
    let allowed = mode == "bypassPermissions" || (mode == "acceptEdits" && edit);
    // "auto": Claude already decided; a prompt that still arrives is one it judged risky, so the user answers it.
    if !allowed {
        return false;
    }
    let Some(o) = p.options.iter().find(|o| o.kind == "allow_once").or_else(|| p.options.iter().find(|o| o.kind.starts_with("allow"))) else { return false };
    tracing::info!(sid = s.id, %mode, title = %p.title, "permission auto-approved by mode");
    if let Some(c) = client {
        c.respond(p.rpc_id.clone(), moe_acp::permission_selected(&o.id));
    }
    p.answer = Some(o.name.clone());
    true
}

impl Moe {
    pub fn pick_images(&mut self, cx: &mut Context<Self>) {
        let rx = moe_ui::platform::platform(cx).pick_paths(cx, moe_ui::platform::PickPaths { files: true, directories: false, multiple: true, prompt: Some(self.i18n.t("attach")) });
        cx.spawn(async move |this, cx| {
            if let Some(paths) = rx.await {
                this.update(cx, |this, cx| this.attach_paths(&paths, cx)).ok();
            }
        })
        .detach();
    }

    /// Images become attachments; other files are mentioned by path in the composer.
    pub fn attach_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        for p in paths {
            if let Some(mime) = Img::mime_for(p) { match std::fs::read(p) {
                Ok(b) => self.attachments.push(Img::new(mime, b)),
                Err(e) => tracing::warn!(path = %p.display(), error = %e, "could not read image"),
            } } else { tracing::info!(path = %p.display(), "dropped non-image file ignored") }
        }
        cx.notify();
    }

    /// ⌘V with an image on the clipboard attaches it. Returns false to let the input paste text.
    pub fn paste_image(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(item) = moe_ui::platform::platform(cx).read_clipboard(cx) else { return false };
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
        self.host.sessions.iter().find(|s| s.id == sid).is_some_and(crate::session::Session::turn_active)
    }

    /// Busy session: the message joins the running turn (steer, ADR 0012); agy can't steer,
    /// so it queues and goes out when the turn ends.
    pub(super) fn queue_message(&mut self, sid: u64, text: String, images: Vec<Img>, defer: bool, cx: &mut Context<Self>) {
        let Some(key) = self.host.sessions.iter().find(|s| s.id == sid).map(|s| s.key.clone()) else { return };
        let images = images.into_iter().map(|i| self.stash_image(i)).collect();
        // ⌘Enter defers (`later`); Enter joins the running turn (`next`).
        let priority = Some(if defer { moe_proto::Delivery::Later } else { moe_proto::Delivery::Next });
        let _ = self.ui_command(moe_proto::Command::Send { session_id: key, message: text, priority, images }, cx);
        self.jump_to_latest(cx);
    }

    /// Line comments from the Changes panel, as one prompt: queued/steered when the agent is busy.
    pub fn send_review(&mut self, sid: u64, text: String, cx: &mut Context<Self>) {
        if self.is_busy(sid) {
            self.queue_message(sid, text, vec![], false, cx);
        } else {
            self.send_user(sid, text, vec![], cx);
        }
    }

    pub(crate) fn submit_message(&mut self, window: &mut Window, defer: bool, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value().trim().to_string();
        if text.is_empty() && self.attachments.is_empty() && self.design_refs.list.is_empty() {
            return;
        }
        // Typed into a session whose transcript has not loaded: keep the text, nothing goes out yet.
        if self.host.current.and_then(|id| self.host.sessions.iter().find(|s| s.id == id)).is_some_and(|s| !s.can_send()) {
            return;
        }
        let own_cmd = crate::slash::moe_command(&text);
        if own_cmd.is_none() && self.design_refs.has_pending_no_preview() {
            self.design_refs.defer_send(window.window_handle(), self.host.current, defer);
            cx.notify();
            return;
        }
        self.composer.update(cx, |s, cx| s.set_value("", window, cx));
        // Moe's own commands (not sent to the agent).
        match own_cmd {
            Some(MoeCmd::Clear) => {
                if let Some(id) = self.host.current {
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
                    match crate::memory::append_rule(&dir, rule) {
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
        if text.is_empty() && images.is_empty() {
            return;
        }
        if let Some(id) = self.host.current
            && self.is_busy(id)
        {
            self.queue_message(id, text, images, defer, cx);
            return;
        }
        let key = if let Some(key) = self.cur().map(|s| s.key.clone()) {
            key
        } else {
            let cmd = moe_proto::Command::NewSession { title: None, prompt: None, agent: Some(self.agent.code().to_string()), cwd: self.cwd.display().to_string(), model: None, effort: None, perm_mode: None };
            let Ok(reply) = self.ui_command(cmd, cx) else { return };
            reply["session_id"].as_str().unwrap_or_default().to_string()
        };
        self.jump_to_latest(cx);
        let images = images.into_iter().map(|i| self.stash_image(i)).collect();
        let _ = self.ui_command(moe_proto::Command::Send { session_id: key, message: text, priority: None, images }, cx);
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
        self.send_user_inner(sid, text, images, None, cx);
    }

    fn send_user_inner(&mut self, sid: u64, text: String, images: Vec<Img>, system: Option<&str>, cx: &mut Context<Self>) {
        let _g = crate::slow::guard("send_user");
        let handoff = system == Some("migrate");
        // Its transcript is still loading: the message waits in the queue and goes out once it is in.
        if self.session_mut(sid).is_some_and(|s| !s.can_send()) {
            if let Some(s) = self.session_mut(sid) {
                let message = PendingMessage::new(text, images, system);
                if handoff {
                    s.queued.insert(0, message);
                } else {
                    s.queued.push(message);
                }
            }
            self.persist_pending();
            self.ensure_loaded(sid, cx);
            return;
        }
        self.auto_unarchive(sid, cx);
        // Its agent sleeps on a plan limit: the message waits in the queue until it wakes.
        if self.sleeping_until(sid).is_some() {
            if let Some(s) = self.session_mut(sid) {
                let message = PendingMessage::new(text, images, system);
                if handoff {
                    s.queued.insert(0, message);
                } else {
                    s.queued.push(message);
                }
            }
            self.persist_pending();
            cx.notify();
            return;
        }
        let Some(s) = self.session_mut(sid) else { return };
        if s.title.is_empty() {
            s.title = text.lines().next().unwrap_or_default().chars().take(70).collect();
        }
        s.rounds = 0;
        let mut blocks: Vec<Value> = vec![];
        let text_sent = crate::design_ref::prompt_text_with_designs(&text, &images);
        // A fork's first message carries the conversation it came from.
        let forked = std::mem::take(&mut s.fork_context);
        let sent = if forked { format!("{}

---
{text_sent}", fork_preamble(s)) } else { text_sent };
        // Memory goes into a chat's first message, and into the first one after a fork, rewind or migration.
        let fresh = s.t.items.is_empty() | forked | std::mem::take(&mut s.inject_memory);
        let mem = (s.role == "chat" && fresh).then(|| crate::memory::context_block(&s.cwd)).flatten();
        let sent = match (s.preamble.take(), mem) {
            (Some(pre), _) => format!("{pre}\n\n---\n\n{sent}"),
            (None, Some(m)) => format!("{m}\n\n---\n\n{sent}"),
            (None, None) => sent,
        };
        if !sent.is_empty() {
            blocks.insert(0, json!({"type": "text", "text": sent}));
        }
        s.idle_compacted_at = None;
        let msg_idx = s.t.items.len();
        let (ckpt_dir, ckpt_key) = (s.cwd.clone(), s.key.clone());
        let encode = (!images.is_empty()).then(|| (images.clone(), s.reserve_slot()));
        s.t.push_user(text, images);
        if let Some(kind) = system
            && let Some(Item::User { system, .. }) = s.t.items.last_mut()
        {
            *system = Some(kind.to_string());
        }
        if system.is_none() {
            let ref_name = crate::checkpoint::ref_name(&ckpt_key, msg_idx);
            cx.background_executor()
                .spawn(async move {
                    if let Err(e) = crate::checkpoint::capture(&ckpt_dir, &ref_name) {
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
        let Some(s) = self.session_mut(sid) else { return };
        for (blocks, first) in s.fill_slot(slot, blocks, first) {
            self.deliver_blocks(sid, blocks, first, cx);
        }
    }

    /// A message Moe writes to an agent (instructions, briefs, [moe] notes): sent like a
    /// user message, shown as a compact row of kind `kind`.
    pub fn send_system(&mut self, sid: u64, text: String, kind: &str, cx: &mut Context<Self>) {
        self.send_user_inner(sid, text, vec![], Some(kind), cx);
    }

    pub(super) fn send_blocks(&mut self, sid: u64, blocks: Vec<Value>, cx: &mut Context<Self>) {
        self.send_blocks_next(sid, blocks, false, cx);
    }

    pub(super) fn send_blocks_next(&mut self, sid: u64, blocks: Vec<Value>, first: bool, cx: &mut Context<Self>) {
        let Some(s) = self.session_mut(sid) else { return };
        if !s.can_send() {
            s.queue.push_back(blocks);
            self.persist_pending();
            self.ensure_loaded(sid, cx);
            return;
        }
        // An earlier prompt is still encoding: this one goes out right after it.
        if !s.send_slots.is_empty() {
            let slot = s.reserve_slot();
            // Never ready yet: an earlier slot is still in front of it.
            let _ = s.fill_slot(slot, blocks, first);
            return;
        }
        self.deliver_blocks(sid, blocks, first, cx);
    }

    fn deliver_blocks(&mut self, sid: u64, blocks: Vec<Value>, first: bool, cx: &mut Context<Self>) {
        let Some(s) = self.session_mut(sid) else { return };
        let (Some(client), Some(acp)) = (s.client.clone(), s.acp_id.clone()) else {
            s.buffer_prompt(blocks, first);
            let connecting = s.connecting;
            self.persist_pending();
            if !connecting {
                self.connect(sid, cx);
            }
            cx.notify();
            return;
        };
        s.running = true;
        s.failed = false;
        s.turn_started = Some(Instant::now());
        s.last_activity = std::time::SystemTime::now();
        let meta = if s.choice_dirty { json!({"model": s.model, "effort": s.effort, "permission_mode": s.perm_mode}) } else { json!({}) };
        let configure_model = s.model.clone().filter(|_| s.agent == AgentKind::Agy && s.choice_dirty).map(|model| {
            let (client, acp) = (client.clone(), acp.clone());
            async move { client.set_model_config(&acp, &model).await }
        });
        s.applying_model = configure_model.is_some();
        s.choice_dirty = false;
        let generation = s.connection.generation();
        let started = s.turn_started;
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
                    let rx = this.update(cx, |this, cx| {
                        let s = this.session_mut(sid).filter(|s| s.connection.is_current(generation) && s.running && s.turn_started == started)?;
                        if !std::mem::take(&mut s.applying_model) {
                            this.turn_done(sid, Ok(json!({"stopReason": "cancelled"})), cx);
                        } else if let Err(e) = result {
                            s.choice_dirty = true;
                            this.turn_done(sid, Err(e), cx);
                        } else {
                            return Some(send());
                        }
                        None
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
            Some(m) if !m.take_back_failed => self.queue_action(id, m.id, QueueAction::TakeBack, window, cx),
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
        let Some(s) = self.session_mut(sid) else { return };
        tracing::info!(sid, "cancel requested");
        if std::mem::take(&mut s.applying_model) {
            s.choice_dirty = true;
        } else if let (Some(c), Some(a)) = (&s.client, &s.acp_id) {
            c.cancel(a);
        }
        let started = s.turn_started;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            this.update(cx, |this, cx| {
                if this.host.sessions.iter().any(|s| s.id == sid && s.running && s.turn_started == started) {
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
        let Some(s) = self.session_mut(sid) else { return };
        let client = s.client.clone();
        if let Some(Item::Permission(p)) = s.t.items.get_mut(idx)
            && p.answer.is_none()
            && let Some(o) = p.options.get(option)
        {
            tracing::info!(sid, option = %o.kind, "permission answered");
            if let Some(c) = client {
                c.respond(p.rpc_id.clone(), moe_acp::permission_selected(&o.id));
            }
            p.answer = Some(o.name.clone());
        }
        cx.notify();
    }

    /// The current session's open `AskUserQuestion` item.
    pub fn pending_ask(&self) -> Option<(u64, usize)> {
        self.cur().and_then(|s| s.t.items.iter().rposition(|it| matches!(it, Item::Permission(p) if p.answer.is_none() && !p.questions.is_empty())).map(|i| (s.id, i)))
    }

    /// Changes open `AskUserQuestion` item `idx` with `f`; sends the answers when `f` says so.
    /// A page change loads that question's own "Other" text into the field.
    pub fn ask(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut moe_core::Permission) -> bool) {
        let Some(s) = self.session_mut(sid) else { return };
        let Some(Item::Permission(p)) = s.t.items.get_mut(idx).filter(|it| matches!(it, Item::Permission(p) if p.answer.is_none())) else { return };
        let page = p.page;
        let send = f(p);
        let other = (p.page != page).then(|| p.other_of(p.page).to_string());
        if let Some(text) = other {
            self.ask_other.update(cx, |st, cx| st.set_value(text, window, cx));
        }
        if send {
            self.submit_answers(sid, idx, window, cx);
        }
        cx.notify();
    }

    /// [`Self::ask`] from a button: the card keeps the keyboard afterwards.
    pub fn ask_focused(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut moe_core::Permission) -> bool) {
        self.ask(sid, idx, window, cx, f);
        window.focus(&self.ask_focus, cx);
    }

    /// Picks option `o` of the question on screen; "Other" takes the keyboard to its field.
    pub fn pick_answer(&mut self, sid: u64, idx: usize, o: usize, window: &mut Window, cx: &mut Context<Self>) {
        let mut other = false;
        self.ask(sid, idx, window, cx, |p| {
            other = p.questions.get(p.page).is_some_and(|x| x.options.len() == o) && !(p.questions[p.page].multi && p.is_picked(p.page, o));
            p.pick(p.page, o);
            false
        });
        if other {
            self.ask_other.update(cx, |st, cx| st.focus(window, cx));
        } else {
            window.focus(&self.ask_focus, cx);
        }
    }

    /// Sends `AskUserQuestion` item `idx`'s answers back to the agent once every question has one (through the client).
    pub fn submit_answers(&mut self, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.host.sessions.iter().find(|s| s.id == sid) else { return };
        let Some(Item::Permission(p)) = s.t.items.get(idx) else { return };
        let Some(answers) = p.answers().filter(|_| p.answer.is_none()) else { return };
        let cmd = moe_proto::Command::AnswerPermission { session_id: s.key.clone(), index: idx, option_id: None, answers: Some(answers), remember: None };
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
    pub(super) fn apply_answers(&mut self, sid: u64, idx: usize, answers: serde_json::Map<String, Value>) {
        let skipped = self.i18n.t("ask-skipped");
        let Some(s) = self.session_mut(sid) else { return };
        let client = s.client.clone();
        let Some(Item::Permission(p)) = s.t.items.get_mut(idx) else { return };
        if p.answer.is_some() {
            return;
        }
        tracing::info!(sid, questions = answers.len(), "questions answered");
        p.answer = Some(answers.values().filter_map(|v| v.as_str()).map(|a| if a == moe_core::NO_PREFERENCE { skipped.as_str() } else { a }).collect::<Vec<_>>().join(" · "));
        if let Some(c) = client {
            c.respond(p.rpc_id.clone(), moe_acp::permission_answered(&Value::Object(answers)));
        }
    }

    /// Sends the orchestrator's pending suggestion (Lite mode, or after the round limit).
    pub fn send_suggestion(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        let Some(s) = self.session_mut(sid) else { return };
        let prompt = match s.t.items.get_mut(idx) {
            Some(Item::Orchestrator { decision: Decision::Continue(next), sent }) if !*sent => {
                *sent = true;
                next.prompt()
            }
            _ => return,
        };
        s.rounds = 0;
        self.send_blocks(sid, vec![json!({"type": "text", "text": prompt})], cx);
    }
}

impl Moe {
    /// Loop guard for messages from `from` (None: Moe itself) to `to`. When it blocks the
    /// message, returns the note for the sender; the fourth identical send also reaches the user.
    pub(crate) fn guard_repeat(&mut self, from: Option<u64>, to: u64, msg: &str, cx: &mut Context<Self>) -> Option<String> {
        use moe_core::loopguard::Verdict;
        let key = from.and_then(|f| self.host.sessions.iter().find(|s| s.id == f)).map_or_else(|| "moe".to_string(), |s| s.key.clone());
        let verdict = self.loop_guard.check(&key, to, msg);
        if verdict == Verdict::Deliver {
            return None;
        }
        let r = self.host.sessions.iter().find(|s| s.id == to);
        let (title, card) = r.map_or_else(|| (to.to_string(), None), |r| (r.display_title().to_string(), r.card_id));
        let reply = r.and_then(|r| r.t.last_agent_text()).map_or_default(|t| crate::text::cut_chars(t, 300));
        tracing::warn!(from = %key, to, ?verdict, "repeated identical message not delivered");
        if verdict == Verdict::Escalate {
            let sent = crate::text::cut_chars(msg, 300);
            let text = self.i18n.ta("loop-needs-you", &[("from", key.clone().into()), ("to", title.clone().into()), ("sent", sent.into()), ("reply", reply.clone().into())]);
            self.needs_user(card.or_else(|| from.and_then(|f| self.host.sessions.iter().find(|s| s.id == f)).and_then(|s| s.card_id)), text, cx);
        }
        Some(self.i18n.ta("loop-blocked", &[("to", title.into()), ("reply", reply.into())]))
    }

    /// Asks the user: moves the card to `needs_you` with `text` as the note, or raises a toast without one.
    pub(super) fn needs_user(&mut self, card: Option<i64>, text: String, cx: &mut Context<Self>) {
        if let Some(c) = card
            && self.move_card(c, "needs_you", Some(&text), cx).is_ok()
        {
            if let Some(card) = crate::store::read("card", |db| db.card(c)) {
                self.council_consider(&card, crate::orchestra::Subject::Escalation, text, cx);
            }
            return;
        }
        let title = self.i18n.t("needs-you-toast");
        self.notify_simple("needs-you", title, Some(text), moe_plugins::wit_ui::Color::Amber, cx);
    }

    /// Auto-continue stopped at its round limit: when the agent's last message waits for an
    /// answer, the parent orchestrator (or the card, or a toast) gets the question.
    pub(super) fn round_limit_question(&mut self, sid: u64, cx: &mut Context<Self>) {
        let Some(s) = self.host.sessions.iter().find(|s| s.id == sid) else { return };
        let Some(q) = s.t.last_agent_text().and_then(moe_core::loopguard::question) else { return };
        let (title, parent, card) = (s.display_title().to_string(), s.parent, s.card_id);
        let q = crate::text::cut_chars(&q, 600);
        tracing::info!(sid, "round limit stopped a session with a pending question");
        let text = self.i18n.ta("limit-asks", &[("title", title.into()), ("question", q.into())]);
        match parent.filter(|p| self.host.sessions.iter().any(|s| s.id == *p)) {
            // A busy parent reads it when its turn ends (send_queued), instead of a second concurrent prompt.
            Some(p) => {
                let text = format!("[moe] {text}");
                if self.host.sessions.iter().any(|s| s.id == p && (s.turn_active() || !s.queued.is_empty())) {
                    if let Some(s) = self.session_mut(p) {
                        s.queued.push(PendingMessage::new(text, vec![], Some("note")));
                    }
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

