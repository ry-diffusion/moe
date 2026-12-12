//! The host half of the WRITE commands of the protocol for sessions (ADR 0049, phase 1.4):
//! `NewSession`, `Send`, `Steer`, `Cancel`, `Stop`, `AnswerPermission`, `Archive`, `UploadBlob`.
//!
//! One handler for two doors. The sessions MCP (`send_message`, `start_session`, `stop_session`) and the
//! in-process client call the same functions here ([`Moe::deliver_planned`], [`Moe::start_session`],
//! [`Moe::stop_planned`]); what differs is only who asks. A command with a `caller` (a session) is a
//! message from that session and is gated like the MCP tool; without one it is the user's own UI.
//! The composer and the permission buttons go through [`Moe::ui_write`] and the other commands through [`Moe::ui_command`]; none of them
//! waits for the Host (card #545): the write commands are answered by a task, in the order they were issued.

use std::path::PathBuf;

use gpui::Context;
use moe_core::{Img, Item};
use moe_proto::{Answered, Archived, BlobStored, Command, Delivered as DeliveredReply, ErrorCode, ImageRef, MessageReply, ProtoError, Reply, SessionStarted};

use moe_host::mcp_rules::Delivery as How;
use moe_host::write::{Failure, bad, delivered, priority_code, refused};
use super::*;
use moe_host::session::PendingMessage;

/// What a delivery did: the kind (`sent`, `steered`, `queued`, `interrupted`, or `held` when the loop guard
/// stopped a repeat) and the sentence the MCP tool answers with.
pub(super) struct Delivered {
    pub kind: &'static str,
    pub text: String,
}

/// A session write command waiting for its turn, and where its answer goes (card #545).
pub(super) struct WriteJob {
    cmd: Command,
    caller: Option<u64>,
    reply: futures::channel::oneshot::Sender<Result<Reply, Failure>>,
}

/// The write commands in the order they were issued, and whether a task is draining them.
#[derive(Default)]
pub(super) struct WriteQueue {
    jobs: std::collections::VecDeque<WriteJob>,
    running: bool,
}

impl Moe {
    /// Delivery once the Host has decided how (and who it is from): the sessions MCP gets both in its prepare message, so
    /// its `send_message` never waits for the Host on the UI thread (card #537).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn deliver_planned(&mut self, from: Option<u64>, user: bool, id: u64, msg: String, images: Vec<Img>, files: Vec<moe_core::FileRef>, priority: &str, how: How, sender: String, cx: &mut Context<Self>) -> Result<Delivered, String> {
        let (text, system) = if user {
            (msg, None)
        } else {
            if let Some(note) = self.guard_repeat(from, id, &msg, cx) {
                return Ok(Delivered { kind: "held", text: note });
            }
            (format!("[moe] Message from {sender}:\n{msg}"), Some("note"))
        };
        tracing::info!(sid = id, priority, ?how, user, "send_message");
        match how {
            How::Send if user => self.send_user_files(id, text, images, files, cx),
            How::Send => self.send_system(id, text, "note", cx),
            How::Steer => {
                let message = PendingMessage::new(text, images, system).with_files(files);
                let mid = message.id;
                // The session is checked on the snapshot, the edit is posted: the shell never waits for the Host to learn it is gone.
                if self.sessions().get(id).is_none() {
                    return Err("no such session".into());
                }
                self.post_edit(id, SessionEdit::Enqueue { message, place: Place::Back });
                self.persist_pending();
                self.steer(id, mid, false, cx);
                cx.notify();
            }
            How::Queue | How::Interrupt => {
                let message = PendingMessage::new(text, images, system).with_files(files);
                let place = if how == How::Queue { Place::Back } else { Place::FrontAndCancel };
                if self.sessions().get(id).is_none() {
                    return Err("no such session".into());
                }
                self.post_edit(id, SessionEdit::Enqueue { message, place });
                self.persist_pending();
                cx.notify();
            }
        }
        let (kind, text) = delivered(how, id);
        Ok(Delivered { kind, text })
    }

    /// Starts a session and, with a `prompt`, sends it. Returns its key. Shared by `start_session` and `NewSession`.
    pub(super) fn start_session(&mut self, from: Option<u64>, title: Option<&str>, prompt: Option<String>, agent: Option<&str>, cwd: Option<PathBuf>, cx: &mut Context<Self>) -> String {
        // The parent's agent and folder come from the snapshot: no message to the Host, and none to wait for (card #545).
        let parent = from.and_then(|f| self.sessions().get(f)).and_then(|p| Some((moe_acp::AgentKind::from_code(p.agent_code())?, p.cwd().to_path_buf())));
        let (agent, cwd) = moe_host::write::start_target_of(parent, agent, cwd, self.agent, &self.cwd);
        let id = self.create_session(agent, cwd, from, cx);
        self.door_name_new_session(id, title, prompt.as_deref());
        if let Some(p) = prompt {
            self.send_user(id, p, vec![], cx);
        }
        self.session_key_of(id)
    }

    /// Stopping once the Host has checked the caller and named the target (the sessions MCP gets both in its prepare message).
    pub(super) fn stop_planned(&mut self, from: Option<u64>, id: u64, target: moe_host::write::StopTarget, end: bool, reason: &str, cx: &mut Context<Self>) -> String {
        let moe_host::write::StopTarget { running, card } = target;
        tracing::info!(sid = id, end, reason, from = ?from, "stop_session");
        if running {
            self.cancel_turn(id, cx);
        }
        if !end {
            return if running { format!("cancelled: session {id}'s turn stops (closed locally in 5 s if the agent doesn't answer)") } else { format!("session {id} was not running") };
        }
        self.post_edit(id, SessionEdit::HaltAndArchive);
        self.save(id);
        if let Some(c) = card.and_then(|c| moe_host::store::read("card", |db| db.card(c))).filter(|c| !matches!(c.lane.as_str(), "ready" | "done")) {
            moe_host::store::send("release", move |db| db.release(c.id));
            self.move_card_task(c.id, "inbox", Some(&format!("worker ended: {reason}")), cx).detach();
        }
        cx.notify();
        format!("ended: session {id} stopped and archived{}", card.map_or(String::new(), |c| format!("; card #{c} back to the inbox")))
    }

    pub(crate) fn stash_image(&mut self, img: Img) -> ImageRef {
        self.door_stash_image(img)
    }

    /// `NewSession`: starts the session at once (the optimistic insert shows it) and answers with its key.
    pub(super) fn new_session_command(&mut self, cmd: &Command, caller: Option<u64>, cx: &mut Context<Self>) -> Result<Reply, Failure> {
        let Command::NewSession { title, prompt, agent, cwd, model, effort, perm_mode } = cmd else {
            return Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not NewSession", cmd.kind())));
        };
        let key = self.start_session(caller, title.as_deref(), prompt.clone(), agent.as_deref(), Some(PathBuf::from(cwd)), cx);
        self.door_apply_new_session_choices(&key, model.clone(), effort.clone(), perm_mode.clone());
        Ok(SessionStarted { session_id: key, status: "started".into() }.into())
    }

    /// Serves one session write command as a task (card #545). `caller` is the session on whose behalf it runs (`None`: the user's own UI).
    /// The Host decides in one message (`plan_write`: the session, the stash, the delivery, the stop target) and the shell applies the plan;
    /// the UI thread never waits for the actor. The commands run one at a time in the order they were issued, so a `Send` and the `Steer`
    /// after it reach the session in that order and a `Stop` sees the turn the `Send` before it started.
    pub fn write_command(&mut self, cmd: &Command, caller: Option<u64>, cx: &mut Context<Self>) -> gpui::Task<Result<Reply, Failure>> {
        let (tx, rx) = futures::channel::oneshot::channel();
        match cmd {
            // These need no decision of the Host: the new session is inserted at once, the upload is posted in the mailbox's order.
            Command::NewSession { .. } => {
                let _ = tx.send(self.new_session_command(cmd, caller, cx));
            }
            Command::UploadBlob { mime, data } => {
                let _ = tx.send(Img::from_b64(mime, data).ok_or_else(|| bad("data is not base64")).map(|img| BlobStored { sha256: self.stash_image(img).sha256 }.into()));
            }
            _ => {
                self.write_queue.jobs.push_back(WriteJob { cmd: cmd.clone(), caller, reply: tx });
                if !std::mem::replace(&mut self.write_queue.running, true) {
                    self.drain_writes(cx);
                }
            }
        }
        cx.spawn(async move |_, _| rx.await.unwrap_or_else(|_| Err(ProtoError::new(ErrorCode::Internal, "moe is closing"))))
    }

    /// Runs the queued writes, one at a time: ask the Host for the plan, await it, apply it, answer, take the next.
    fn drain_writes(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(Some(job)) = this.update(cx, |this, _| {
                    let job = this.write_queue.jobs.pop_front();
                    if job.is_none() {
                        this.write_queue.running = false;
                    }
                    job
                }) else {
                    break;
                };
                let plan = this.update(cx, |this, _| this.door_plan_write(job.cmd.clone(), job.caller));
                let Ok(plan) = plan else { break };
                let plan = plan.await.unwrap_or_else(|| Err(ProtoError::new(ErrorCode::Internal, "moe is closing")));
                let r = this.update(cx, |this, cx| plan.and_then(|plan| this.apply_write(&job.cmd, job.caller, plan, cx)));
                let r = r.unwrap_or_else(|_| Err(ProtoError::new(ErrorCode::Internal, "moe is closing")));
                if let Err(ProtoError { code, message }) = &r {
                    tracing::warn!(?code, %message, "in-process command refused");
                }
                let _ = job.reply.send(r);
            }
        })
        .detach();
    }

    /// What the Host decided, done in the shell: the delivery, the stop or the archive, and the reply.
    fn apply_write(&mut self, cmd: &Command, caller: Option<u64>, plan: moe_host::write::WritePlan, cx: &mut Context<Self>) -> Result<Reply, Failure> {
        use moe_host::write::WritePlan;
        match (cmd, plan) {
            (Command::Send { message, priority, files, .. }, WritePlan::Deliver { id, how, sender, images }) => {
                let d = self.deliver_decided(caller, id, message.clone(), images, files.clone(), priority_code(*priority), how, sender, cx).map_err(refused)?;
                Ok(DeliveredReply { delivery: d.kind.to_string(), message: d.text }.into())
            }
            (Command::Steer { message, .. }, WritePlan::Deliver { id, how, sender, images }) => {
                let d = self.deliver_decided(caller, id, message.clone(), images, vec![], "next", how, sender, cx).map_err(refused)?;
                Ok(DeliveredReply { delivery: d.kind.to_string(), message: d.text }.into())
            }
            (Command::Cancel { .. }, WritePlan::Stop { id, target }) => Ok(MessageReply { message: self.stop_planned(caller, id, target, false, "", cx) }.into()),
            (Command::Stop { end, reason, .. }, WritePlan::Stop { id, target }) => {
                let text = self.stop_planned(caller, id, target, end.unwrap_or(false), reason.as_deref().unwrap_or("stopped by its orchestrator"), cx);
                Ok(MessageReply { message: text }.into())
            }
            (Command::Archive { .. }, WritePlan::Archive { ids }) => {
                self.archive_sessions(ids.clone(), cx);
                let archived = self.sessions().get(ids[0]).is_some_and(moe_proto::SessionRead::archived);
                Ok(Archived { archived }.into())
            }
            (other, _) => Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not a session write command", other.kind()))),
        }
    }

    /// [`Self::deliver_planned`] for a command the Host planned: a note from a session wakes an archived target first.
    #[allow(clippy::too_many_arguments)]
    fn deliver_decided(&mut self, from: Option<u64>, id: u64, msg: String, images: Vec<Img>, files: Vec<moe_core::FileRef>, priority: &str, how: How, sender: String, cx: &mut Context<Self>) -> Result<Delivered, String> {
        let user = from.is_none();
        if !user {
            self.auto_unarchive(id, cx);
        }
        self.deliver_planned(from, user, id, msg, images, files, priority, how, sender, cx)
    }

    /// `AnswerPermission` (card #537): the Host decides the plan and applies it in one message, in the order the answers were posted; the
    /// reply is a future, so the UI thread never waits for the actor. `caller` is the session answering on its own behalf (`None`: the user).
    pub fn answer_permission_command(&mut self, cmd: &Command, caller: Option<u64>, cx: &mut Context<Self>) -> gpui::Task<Result<Reply, Failure>> {
        let Command::AnswerPermission { session_id, index, option_id, answers, remember } = cmd else {
            return cx.spawn(async move |_, _| Err(ProtoError::new(ErrorCode::UnknownCommand, "not AnswerPermission")));
        };
        let done = self.door_answer_permission(session_id.clone(), caller, *index, option_id.clone(), answers.clone(), *remember, self.i18n.t("ask-skipped"), self.i18n.lang);
        cx.spawn(async move |this, cx| {
            let r = done.await.unwrap_or_else(|| Err(ProtoError::new(ErrorCode::Internal, "moe is closing")));
            let _ = this.update(cx, |this, cx| {
                this.sync_mirror();
                cx.notify();
            });
            r.map(|()| Answered { answered: true }.into())
        })
    }

    /// Runs `cmd` the way a client's command is run and returns its reply, done before this returns. The shell's own writes and
    /// settings take no round trip through the hub (a pump on the UI thread was removed with the owner swap, card #502): the
    /// command goes straight to the code that answers it. The UI uses it where it used to call `Moe` directly.
    pub(crate) fn ui_command(&mut self, cmd: Command, cx: &mut Context<Self>) -> Result<Reply, Failure> {
        let out = self.shell_command(0, moe_proto::RequestId(0), &cmd, cx).unwrap_or_else(|| Err(ProtoError::new(ErrorCode::Internal, "the command answers later")));
        if let Err(ProtoError { code, message }) = &out {
            tracing::warn!(?code, %message, "in-process command refused");
        }
        out
    }

    /// A session write command the UI issues and nobody awaits (the composer's `Send`, the stop button, `Archive`): queued in order, applied when
    /// the Host has decided; a refusal is logged by the queue.
    pub(crate) fn ui_write(&mut self, cmd: Command, cx: &mut Context<Self>) {
        self.write_command(&cmd, None, cx).detach();
    }

    /// [`Self::ui_command`] with the answer as the type the command is documented to return (`call::<Moved>(MoveCard {..})`).
    /// A reply of another kind is an `Internal` error, never a value the caller must pick apart.
    pub(crate) fn call<R: moe_proto::Response>(&mut self, cmd: Command, cx: &mut Context<Self>) -> Result<R, Failure> {
        self.ui_command(cmd, cx)?.into_response()
    }

    /// The permission buttons: answers option `option` of permission item `idx` through the client.
    pub fn answer_permission(&mut self, sid: u64, idx: usize, option: usize, cx: &mut Context<Self>) {
        let Some(s) = self.sessions().get(sid) else { return };
        if let Some(Item::Permission(p)) = s.transcript().items.get(idx)
            && let Some(o) = p.options.get(option)
        {
            let cmd = Command::AnswerPermission { session_id: s.key().to_string(), index: idx, option_id: Some(o.id.clone()), answers: None, remember: None };
            self.answer_permission_command(&cmd, None, cx).detach();
        }
        cx.notify();
    }
}

impl Moe {
    /// "Always in this project" / "Never" on a permission: through the client.
    pub fn answer_with_rule(&mut self, sid: u64, idx: usize, verdict: moe_core::permrules::Verdict, cx: &mut Context<Self>) {
        let Some(key) = self.sessions().get(sid).map(|s| s.key().to_string()) else { return };
        let remember = Some(if verdict == moe_core::permrules::Verdict::Allow { moe_proto::Remember::Always } else { moe_proto::Remember::Never });
        let cmd = Command::AnswerPermission { session_id: key, index: idx, option_id: None, answers: None, remember };
        self.answer_permission_command(&cmd, None, cx).detach();
        cx.notify();
    }

    /// Archive (or unarchive) sessions from the UI, as one set: `Archive` through the client. The target is
    /// [`archive_target`](super::sessions::archive_target)'s, applied by the host to the whole set.
    pub fn archive_via_client(&mut self, ids: Vec<u64>, cx: &mut Context<Self>) {
        let mut keys = ids.iter().filter_map(|id| self.sessions().get(*id)).map(|s| s.key().to_string());
        let Some(first) = keys.next() else { return };
        self.ui_write(Command::Archive { session_id: first, session_ids: keys.collect() }, cx);
    }
}

/// The in-process Command and the sessions MCP tool are one handler; these tests hold them to the same answer and the
/// same effect (card #347), and run the permission round trip through events.
#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use moe_core::Permission;
    use crate::client::Client;
    use moe_proto::{Command, Delivery as Priority, ErrorCode, Event};
    use serde_json::{Value, json};

    use super::*;
    use crate::app::characterization::{add_session, mcp_call, moe};

    fn set(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, id: u64, f: impl FnOnce(&mut moe_host::session::Session)) {
        m.update(vcx, |m, _| f(&mut m.session_mut(id).expect("session")));
    }

    fn queued(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, id: u64) -> Vec<(String, Option<String>)> {
        m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).map_or_default(|s| s.queued.iter().map(|q| (q.text.clone(), q.system.clone())).collect())))
    }

    fn run(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, cmd: Command, caller: Option<u64>) -> Result<Value, ProtoError> {
        if matches!(cmd, Command::AnswerPermission { .. }) {
            let task = m.update(vcx, |m, cx| m.answer_permission_command(&cmd, caller, cx));
            return crate::app::characterization::finish(m, vcx, task).map(|r| crate::client::payload_json(&r));
        }
        let task = m.update(vcx, |m, cx| m.write_command(&cmd, caller, cx));
        crate::app::characterization::finish(m, vcx, task).map(|r| crate::client::payload_json(&r))
    }

    /// Two running workers of one coordinator: one is driven through the MCP tool, the other through the command.
    fn pair(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, tag: &str) -> (u64, [(u64, String); 2]) {
        let boss = add_session(m, vcx, &format!("{tag}-boss"), "coordinator", "/tmp/w347");
        let kids = [0, 1].map(|n| {
            let key = format!("{tag}-kid{n}");
            let id = add_session(m, vcx, &key, "worker", "/tmp/w347");
            set(m, vcx, id, |s| {
                s.running = true;
                s.parent = Some(boss);
            });
            (id, key)
        });
        (boss, kids)
    }

    /// The numeric id differs between the two targets; nothing else may.
    fn norm(s: &str, id: u64) -> String {
        s.replace(&id.to_string(), "<id>")
    }

    #[gpui::test]
    fn send_and_steer_give_the_same_answer_and_effect_through_both_doors(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let (boss, [(a, ka), (b, kb)]) = pair(&m, vcx, "wp");
        for (prio, priority, steer) in [(None, None, true), (Some("later"), Some(Priority::Later), false), (Some("now"), Some(Priority::Now), false)] {
            let mut args = json!({"session_id": ka, "message": "hello"});
            if let Some(p) = prio {
                args["priority"] = p.into();
            }
            let mcp = mcp_call(&m, vcx, "send_message", args, "wp-boss").unwrap();
            let cmd = if steer { Command::Steer { session_id: kb.clone(), message: "hello".into() } } else { Command::Send { session_id: kb.clone(), message: "hello".into(), priority, images: vec![], files: vec![] } };
            let ours = run(&m, vcx, cmd, Some(boss)).unwrap();
            assert_eq!(norm(&mcp, a), norm(ours["message"].as_str().unwrap(), b), "{prio:?}");
            assert_eq!(queued(&m, vcx, a), queued(&m, vcx, b), "the same queue, {prio:?}");
        }
        // The same refusals, with the codes a remote client gets.
        let e = mcp_call(&m, vcx, "send_message", json!({"session_id": ka, "message": "x", "priority": "soon"}), "wp-boss").unwrap_err();
        assert!(e.starts_with("priority must be"), "{e}");
        let cmd = |k: &str| Command::Send { session_id: k.into(), message: "x".into(), priority: None, images: vec![], files: vec![] };
        assert_eq!(run(&m, vcx, cmd("nobody"), Some(boss)).unwrap_err().code, ErrorCode::NotFound);
        // What was queued is saved in pending_queues (ADR 0038) by key, for both.
        let snap = crate::app::characterization::pending_on_disk(&m, vcx);
        assert_eq!(snap.queued[&ka].len(), snap.queued[&kb].len());
    }

    #[gpui::test]
    fn stop_gives_the_same_answer_and_effect_through_both_doors(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let (boss, [(a, ka), (b, kb)]) = pair(&m, vcx, "wq");
        let stranger = add_session(&m, vcx, "wq-worker", "worker", "/tmp/w347");
        // The role gate: a worker may only stop itself.
        let e = mcp_call(&m, vcx, "stop_session", json!({"session_id": ka}), "wq-worker").unwrap_err();
        let moe_proto::ProtoError { code, message: msg } = run(&m, vcx, Command::Stop { session_id: kb.clone(), end: None, reason: None }, Some(stranger)).unwrap_err();
        assert_eq!((code, norm(&msg, b)), (ErrorCode::Forbidden, norm(&e, a)));
        // Cancel, then end.
        let mcp = mcp_call(&m, vcx, "stop_session", json!({"session_id": ka}), "wq-boss").unwrap();
        let ours = run(&m, vcx, Command::Stop { session_id: kb.clone(), end: None, reason: None }, Some(boss)).unwrap();
        assert_eq!(norm(&mcp, a), norm(ours["message"].as_str().unwrap(), b));
        let mcp = mcp_call(&m, vcx, "stop_session", json!({"session_id": ka, "end": true}), "wq-boss").unwrap();
        let ours = run(&m, vcx, Command::Stop { session_id: kb.clone(), end: Some(true), reason: None }, Some(boss)).unwrap();
        assert_eq!(norm(&mcp, a), norm(ours["message"].as_str().unwrap(), b));
        let state = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, id| m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).map(|s| (s.archived, s.running)).unwrap()));
        assert_eq!((state(&m, vcx, a), state(&m, vcx, b)), ((true, false), (true, false)));
        // `Cancel` is `Stop` without `end`.
        set(&m, vcx, stranger, |s| s.running = true);
        let r = run(&m, vcx, Command::Cancel { session_id: "wq-worker".into() }, None).unwrap();
        assert!(r["message"].as_str().unwrap().starts_with("cancelled: "), "{r}");
    }

    #[gpui::test]
    fn new_session_matches_start_session(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let boss = add_session(&m, vcx, "wn-boss", "coordinator", "/tmp/w347");
        crate::app::mcp::characterization::put_claude_to_sleep(&m, vcx);
        let mcp: Value = serde_json::from_str(&mcp_call(&m, vcx, "start_session", json!({"prompt": "do it", "title": "T"}), "wn-boss").unwrap()).unwrap();
        let ours = run(&m, vcx, Command::NewSession { title: Some("T".into()), prompt: Some("do it".into()), agent: None, cwd: "/tmp".into(), model: None, effort: None, perm_mode: None }, Some(boss)).unwrap();
        assert_eq!(mcp["status"], ours["status"]);
        let find = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, k: &str| { let k = k.to_string(); m.update(vcx, move |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.key == k).map(|s| (s.title.clone(), s.parent, s.queued.len())))) };
        let (x, y) = (find(&m, vcx, mcp["session_id"].as_str().unwrap()), find(&m, vcx, ours["session_id"].as_str().unwrap()));
        assert_eq!(x, y);
        assert_eq!(x.unwrap().1, Some(boss));
    }

    /// The composer's path: the user's own message through the client. Idle sessions wait if asleep; a running one
    /// steers (`next`) or queues (`later`) it as the user's message (not a note), with its images, saved in `pending_queues`.
    #[gpui::test]
    fn the_users_send_keeps_text_images_and_queue_order(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let id = add_session(&m, vcx, "wu-k", "chat", "/tmp/w347");
        set(&m, vcx, id, |s| s.running = true);
        let img = moe_core::Img::new("image/png", vec![1, 2, 3]);
        let sha = img.sha256().to_string();
        let r = m.update(vcx, |m, _| m.stash_image(img));
        let sent = crate::app::characterization::ui_writes(&m, vcx, vec![
            Command::Send { session_id: "wu-k".into(), message: "one".into(), priority: None, images: vec![r], files: vec![] },
            Command::Send { session_id: "wu-k".into(), message: "two".into(), priority: Some(Priority::Later), images: vec![], files: vec![] },
        ]);
        let mut sent = sent.into_iter();
        let sent = (sent.next().unwrap(), sent.next().unwrap());
        assert_eq!(crate::client::payload_json(&sent.0.unwrap())["delivery"], "steered");
        assert_eq!(crate::client::payload_json(&sent.1.unwrap())["delivery"], "queued");
        assert_eq!(queued(&m, vcx, id), [("one".to_string(), None), ("two".to_string(), None)]);
        let n_images = m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().queued[0].images.iter().map(|i| i.sha256().to_string()).collect::<Vec<_>>()));
        assert_eq!(n_images, [sha]);
        // A crash after the queue was saved and before delivery: the restart gives it back in order.
        m.update(vcx, |m, _| {
            m.session_mut(id).unwrap().queued.clear();
            m.restore_pending();
        });
        assert_eq!(queued(&m, vcx, id), [("one".to_string(), None), ("two".to_string(), None)]);
        // An image that was never uploaded is refused, nothing is queued.
        let e = crate::app::characterization::ui_writes(&m, vcx, vec![Command::Send { session_id: "wu-k".into(), message: "x".into(), priority: None, images: vec![ImageRef { mime: "image/png".into(), sha256: "0".repeat(64) }], files: vec![] }]).remove(0).unwrap_err();
        assert_eq!(e.code, ErrorCode::BadRequest);
        assert_eq!(queued(&m, vcx, id).len(), 2);
        m.update(vcx, |m, _| {
            m.session_mut(id).unwrap().queued.clear();
            m.persist_pending();
        });
    }

    #[gpui::test]
    fn upload_blob_then_send_carries_the_image(cx: &mut TestAppContext) {
        use base64::Engine as _;
        let (m, vcx) = moe(cx);
        let id = add_session(&m, vcx, "wb-k", "chat", "/tmp/w347");
        set(&m, vcx, id, |s| s.running = true);
        let data = base64::engine::general_purpose::STANDARD.encode([9u8, 8, 7]);
        let up = run(&m, vcx, Command::UploadBlob { mime: "image/png".into(), data }, None).unwrap();
        let sha = up["sha256"].as_str().unwrap().to_string();
        run(&m, vcx, Command::Send { session_id: "wb-k".into(), message: "see".into(), priority: Some(Priority::Later), images: vec![ImageRef { mime: "image/png".into(), sha256: sha.clone() }], files: vec![] }, None).unwrap();
        let got = m.update(vcx, |m, _| m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().queued[0].images.iter().map(|i| i.bytes.to_vec()).collect::<Vec<_>>()));
        assert_eq!(got, [vec![9u8, 8, 7]]);
        let e = run(&m, vcx, Command::UploadBlob { mime: "image/png".into(), data: "!!".into() }, None).unwrap_err();
        assert_eq!(e.code, ErrorCode::BadRequest);
        m.update(vcx, |m, _| {
            m.session_mut(id).unwrap().queued.clear();
            m.persist_pending();
        });
    }

    fn perm_item(title: &str) -> Item {
        let p: Permission = serde_json::from_value(json!({
            "rpc_id": 7, "title": title, "command": "ls", "answer": null,
            "options": [{"id": "yes", "name": "Allow", "kind": "allow_once"}, {"id": "no", "name": "Reject", "kind": "reject_once"}]
        }))
        .unwrap();
        Item::Permission(p)
    }

    /// A request becomes `PermissionRequested` (after its `ItemAppended`); the answer, sent as a command, is applied
    /// and the answered item comes back as `ItemUpdated`, even when newer items were appended after it.
    #[gpui::test]
    fn a_permission_request_and_its_answer_round_trip_through_events(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let id = add_session(&m, vcx, "wr-k", "chat", "/tmp/w347");
        let mut client = m.update(vcx, |m, _| {
            let mut t = m.hub.connect();
            let crate::client::Transport::InProcess(ip) = &mut t;
            ip.follow_sessions();
            t
        });
        let pull = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, client: &mut crate::client::Transport| {
            crate::app::characterization::settle(m, vcx);
            client.poll()
        };
        pull(&m, vcx, &mut client);
        set(&m, vcx, id, |s| s.t.items.push(perm_item("Run ls")));
        let got: Vec<Event> = pull(&m, vcx, &mut client).into_iter().map(|e| e.event).collect();
        let kinds: Vec<_> = got.iter().map(Event::kind).collect();
        assert_eq!(kinds, ["item_appended", "permission_requested"]);
        let Event::PermissionRequested { session_id, index, permission } = &got[1] else { panic!("{got:?}") };
        assert_eq!((session_id.as_str(), *index, permission.options[0].id.as_str()), ("wr-k", 0, "yes"));

        // The answer is a command through the same client; newer items land in the same pull.
        let cid = client.send(Command::AnswerPermission { session_id: "wr-k".into(), index: 0, option_id: Some("yes".into()), answers: None, remember: None });
        set(&m, vcx, id, |s| s.t.items.push(moe_core::Item::Chapter { title: "later".into() }));
        let got = pull(&m, vcx, &mut client);
        let kinds: Vec<_> = got.iter().map(|e| e.event.kind()).collect();
        assert_eq!(kinds, ["item_appended", "item_updated", "result"], "{kinds:?}");
        assert!(matches!(&got[2].event, Event::Reply { id, reply: moe_proto::Reply::Answered(moe_proto::Answered { answered: true }) } if *id == cid));
        let Event::ItemUpdated { index: 0, item: Item::Permission(p), .. } = &got[1].event else { panic!("{:?}", got[1].event) };
        assert_eq!(p.answer.as_deref(), Some("Allow"));
        // Answered once: a second answer, an unknown option and a non-permission item are refused.
        for (index, option, code) in [(0, "yes", ErrorCode::Conflict), (1, "yes", ErrorCode::NotFound)] {
            let e = run(&m, vcx, Command::AnswerPermission { session_id: "wr-k".into(), index, option_id: Some(option.into()), answers: None, remember: None }, None).unwrap_err();
            assert_eq!(e.code, code);
        }
        set(&m, vcx, id, |s| s.t.items.push(perm_item("Run rm")));
        let e = run(&m, vcx, Command::AnswerPermission { session_id: "wr-k".into(), index: 2, option_id: Some("maybe".into()), answers: None, remember: None }, None).unwrap_err();
        assert_eq!(e.code, ErrorCode::BadRequest);
        // The permission button path (the UI) answers by option position through the client.
        m.update(vcx, |m, cx| m.answer_permission(id, 2, 1, cx));
        let answer = m.update(vcx, |m, _| match &m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().t.items[2].clone()) {
            Item::Permission(p) => p.answer.clone(),
            _ => None,
        });
        assert_eq!(answer.as_deref(), Some("Reject"));
    }

    fn ask_item() -> Item {
        let p: Permission = serde_json::from_value(json!({
            "rpc_id": 8, "title": "Questions", "command": null, "answer": null, "options": [],
            "questions": [{"header": "db", "question": "Which database?", "multi": false, "options": [["Postgres", ""], ["SQLite", ""]]}],
            "picked": [[0]]
        }))
        .unwrap();
        Item::Permission(p)
    }

    fn bash_item() -> Item {
        let Item::Permission(mut p) = perm_item("Run ls") else { unreachable!() };
        p.tool = Some("Bash".into());
        p.target = Some("ls".into());
        Item::Permission(p)
    }

    fn answer_of(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, id: u64, idx: usize) -> Option<String> {
        m.update(vcx, |m, _| match &m.with_host(move |h| h.sessions.iter().find(|s| s.id == id).unwrap().t.items[idx].clone()) {
            Item::Permission(p) => p.answer.clone(),
            _ => None,
        })
    }

    /// The `AskUserQuestion` form and the "Always"/"Never" buttons are commands too: one of `option_id`, `answers`, `remember`.
    #[gpui::test]
    fn answers_and_remember_are_answered_through_the_client(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let id = add_session(&m, vcx, "wa-k", "chat", "/tmp/w347");
        set(&m, vcx, id, |s| {
            s.t.items.push(ask_item());
            s.t.items.push(bash_item());
            s.t.items.push(bash_item());
        });
        let ans = |index, option_id: Option<&str>, answers: Option<moe_proto::Answers>, remember| Command::AnswerPermission { session_id: "wa-k".into(), index, option_id: option_id.map(Into::into), answers, remember };
        let form: moe_proto::Answers = [("Which database?".to_string(), "Postgres".to_string())].into_iter().collect();
        // Exactly one way to answer; a form needs questions.
        assert_eq!(run(&m, vcx, ans(0, Some("yes"), Some(form.clone()), None), None).unwrap_err().code, ErrorCode::BadRequest);
        assert_eq!(run(&m, vcx, ans(0, None, None, None), None).unwrap_err().code, ErrorCode::BadRequest);
        assert_eq!(run(&m, vcx, ans(1, None, Some(form.clone()), None), None).unwrap_err().code, ErrorCode::BadRequest);
        run(&m, vcx, ans(0, None, Some(form), None), None).unwrap();
        assert_eq!(answer_of(&m, vcx, id, 0).as_deref(), Some("Postgres"));
        // "Never" stores a deny rule for this project and rejects the request.
        run(&m, vcx, ans(1, None, None, Some(moe_proto::Remember::Never)), None).unwrap();
        assert_eq!(answer_of(&m, vcx, id, 1).as_deref().map(str::is_empty), Some(false));
        let rules = m.update(vcx, |m, _| m.with_host(move |h| h.perm_rules.len()));
        assert_eq!(rules, 1);
        // The button path (answer_with_rule) is the same command.
        m.update(vcx, |m, cx| m.answer_with_rule(id, 2, moe_core::permrules::Verdict::Allow, cx));
        assert!(answer_of(&m, vcx, id, 2).is_some());
        m.update(vcx, |m, _| {
            m.with_host(move |h| h.perm_rules.clear());
            moe_host::perm::save_rules(&m.with_host(move |h| h.perm_rules.clone()));
        });
    }

    /// `Archive` through the client is the UI's archive, single and bulk: a mixed set archives all (#294), a set
    /// that is all archived unarchives; the MCP-side `stop_session end` is a different thing and untouched.
    #[gpui::test]
    fn archive_through_the_client_keeps_the_bulk_semantics(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let ids: Vec<u64> = ["wz-a", "wz-b", "wz-c"].map(|k| add_session(&m, vcx, k, "chat", "/tmp/w347")).to_vec();
        let archived = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext| m.update(vcx, |m, _| ids.iter().copied().map(|i| m.with_host(move |h| h.sessions.iter().find(|s| s.id == i).unwrap().archived)).collect::<Vec<_>>());
        // Single: archive, then unarchive.
        let r = run(&m, vcx, Command::Archive { session_id: "wz-a".into(), session_ids: vec![] }, None).unwrap();
        assert_eq!((r["archived"].clone(), archived(&m, vcx)), (json!(true), vec![true, false, false]));
        // Mixed set: all archived, the one that already was stays archived.
        m.update(vcx, |m, cx| m.archive_via_client(ids.clone(), cx));
        crate::app::characterization::settle(&m, vcx);
        assert_eq!(archived(&m, vcx), [true, true, true]);
        // Every one archived: the set unarchives.
        m.update(vcx, |m, cx| m.archive_via_client(ids.clone(), cx));
        crate::app::characterization::settle(&m, vcx);
        assert_eq!(archived(&m, vcx), [false, false, false]);
        assert_eq!(run(&m, vcx, Command::Archive { session_id: "nobody".into(), session_ids: vec![] }, None).unwrap_err().code, ErrorCode::NotFound);
    }
}
