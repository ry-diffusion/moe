//! The host half of the WRITE commands of the protocol for sessions (ADR 0049, phase 1.4):
//! `NewSession`, `Send`, `Steer`, `Cancel`, `Stop`, `AnswerPermission`, `Archive`, `UploadBlob`.
//!
//! One handler for two doors. The sessions MCP (`send_message`, `start_session`, `stop_session`) and the
//! in-process client call the same functions here ([`Moe::deliver_message`], [`Moe::start_session`],
//! [`Moe::stop_session`]); what differs is only who asks. A command with a `caller` (a session) is a
//! message from that session and is gated like the MCP tool; without one it is the user's own UI.
//! The composer and the permission buttons go through [`Moe::ui_command`], which is a real
//! send, pump and reply on the shared [`crate::client::Hub`], run to completion before it returns, so what the user
//! sees does not change.

use std::path::PathBuf;

use gpui::Context;
use moe_acp::AgentKind;
use moe_core::{Img, Item};
use moe_proto::{Command, Delivery as Priority, ErrorCode, ImageRef};
use serde_json::{Value, json};

use super::mcp::{Delivery as How, delivery, may_stop};
use super::*;
use crate::client::Client;
use crate::session::PendingMessage;

type Failure = (ErrorCode, String);

/// Uploaded images the host keeps until a `Send` picks them up (a client uploads, then sends).
const STASH_MAX: usize = 32;

/// What `deliver_message` did: the kind (`sent`, `steered`, `queued`, `interrupted`, or `held` when the loop guard
/// stopped a repeat) and the sentence the MCP tool answers with.
pub(super) struct Delivered {
    pub kind: &'static str,
    pub text: String,
}

fn priority_code(p: Option<Priority>) -> &'static str {
    match p.unwrap_or_default() {
        Priority::Now => "now",
        Priority::Next => "next",
        Priority::Later => "later",
    }
}

fn bad(e: impl Into<String>) -> Failure {
    (ErrorCode::BadRequest, e.into())
}

fn missing(e: impl Into<String>) -> Failure {
    (ErrorCode::NotFound, e.into())
}

/// A refusal from a shared function, as a protocol error: the role gate is `Forbidden`, a bad argument `BadRequest`.
fn refused(e: String) -> Failure {
    let code = if e.contains("may only stop") {
        ErrorCode::Forbidden
    } else if e.starts_with("priority must be") {
        ErrorCode::BadRequest
    } else {
        ErrorCode::NotFound
    };
    (code, e)
}

impl Moe {
    /// Delivers `msg` to session `id` by its state and `priority` (`now`, `next`, `later`): a turn of its own
    /// when idle, a steer into the running turn, the queue, or an interrupt. `user` is the user's own message (as typed,
    /// with images, no loop guard); otherwise it is a note from session `from`. Shared by `send_message` and `Send`/`Steer`.
    pub(super) fn deliver_message(&mut self, from: Option<u64>, user: bool, id: u64, msg: String, images: Vec<Img>, priority: &str, cx: &mut Context<Self>) -> Result<Delivered, String> {
        if !user {
            self.auto_unarchive(id, cx);
        }
        let s = self.host.sessions.iter().find(|s| s.id == id).ok_or("no such session")?;
        // The user's composer counts a connecting agent as busy; a note from a session waits only on a running turn.
        let busy = if user { s.turn_active() } else { s.running };
        // agy speaks plain ACP: no _moe/steer, so "next" waits for the turn's end.
        let how = delivery(busy, priority, s.running && s.agent != AgentKind::Agy)?;
        let (text, system) = if user {
            (msg, None)
        } else {
            let sender = from.and_then(|f| self.host.sessions.iter().find(|s| s.id == f)).map_or_else(|| "another session".to_string(), |f| format!("session {} ({})", f.id, f.display_title()));
            if let Some(note) = self.guard_repeat(from, id, &msg, cx) {
                return Ok(Delivered { kind: "held", text: note });
            }
            (format!("[moe] Message from {sender}:\n{msg}"), Some("note"))
        };
        tracing::info!(sid = id, priority, ?how, user, "send_message");
        match how {
            How::Send if user => self.send_user(id, text, images, cx),
            How::Send => self.send_system(id, text, "note", cx),
            How::Steer => {
                let message = PendingMessage::new(text, images, system);
                let mid = message.id;
                self.session_mut(id).ok_or("no such session")?.queued.push(message);
                self.persist_pending();
                self.steer(id, mid, false, cx);
                cx.notify();
            }
            How::Queue | How::Interrupt => {
                let s = self.session_mut(id).ok_or("no such session")?;
                let message = PendingMessage::new(text, images, system);
                if how == How::Queue {
                    s.queued.push(message);
                } else {
                    // Ahead of the queue: turn_done's send_queued runs it once the cancel lands.
                    s.queued.insert(0, message);
                    if let (Some(c), Some(a)) = (&s.client, &s.acp_id) {
                        c.cancel(a);
                    }
                }
                self.persist_pending();
                cx.notify();
            }
        }
        let (kind, text) = match how {
            How::Send => ("sent", format!("sent: session {id} starts a turn with it")),
            How::Steer => ("steered", format!("steered: session {id} reads it in its current turn")),
            How::Queue => ("queued", format!("queued: session {id} reads it when its turn ends")),
            How::Interrupt => ("interrupted", format!("interrupted: session {id}'s turn was stopped; it reads this next")),
        };
        Ok(Delivered { kind, text })
    }

    /// Starts a session and, with a `prompt`, sends it. Returns its key. Shared by `start_session` and `NewSession`.
    pub(super) fn start_session(&mut self, from: Option<u64>, title: Option<&str>, prompt: Option<String>, agent: Option<&str>, cwd: Option<PathBuf>, cx: &mut Context<Self>) -> String {
        let parent = from.and_then(|f| self.host.sessions.iter().find(|s| s.id == f));
        let agent = agent.and_then(AgentKind::from_code).or(parent.map(|p| p.agent)).unwrap_or(self.agent);
        let cwd = cwd.filter(|p| p.is_dir()).or(parent.map(|p| p.cwd.clone())).unwrap_or_else(|| self.cwd.clone());
        let id = self.create_session(agent, cwd, from, cx);
        if let Some(s) = self.session_mut(id) {
            if let Some(t) = title {
                s.title = t.to_string();
            } else if let Some(p) = &prompt {
                s.title = p.chars().take(70).collect();
            }
        }
        if let Some(p) = prompt {
            self.send_user(id, p, vec![], cx);
        }
        self.host.sessions.iter().find(|s| s.id == id).map_or_default(|s| s.key.clone())
    }

    /// Cancels session `id`'s turn and, with `end`, archives it and returns its card to the inbox. `from` is the
    /// calling session, gated by [`may_stop`]; `None` is the user. Shared by `stop_session`, `Stop` and `Cancel`.
    pub(super) fn stop_session(&mut self, from: Option<u64>, id: u64, end: bool, reason: &str, cx: &mut Context<Self>) -> Result<String, String> {
        let s = self.host.sessions.iter().find(|s| s.id == id).ok_or("no such session")?;
        if let Some(f) = from.and_then(|f| self.host.sessions.iter().find(|s| s.id == f)) {
            let mine = s.role == "worker" && s.card_id.is_some() && self.project_of(id) == self.project_of(f.id);
            may_stop(f.id, &f.role, id, s.parent, mine)?;
        }
        let (running, card) = (s.running, s.card_id.filter(|_| s.role == "worker"));
        tracing::info!(sid = id, end, reason, from = ?from, "stop_session");
        if running {
            self.cancel_turn(id, cx);
        }
        if !end {
            return Ok(if running { format!("cancelled: session {id}'s turn stops (closed locally in 5 s if the agent doesn't answer)") } else { format!("session {id} was not running") });
        }
        if let Some(s) = self.session_mut(id) {
            s.halt_and_archive();
        }
        self.save(id);
        if let Some(c) = card.and_then(|c| crate::store::read("card", |db| db.card(c))).filter(|c| !matches!(c.lane.as_str(), "ready" | "done")) {
            crate::store::send("release", move |db| db.release(c.id));
            let _ = self.move_card(c.id, "inbox", Some(&format!("worker ended: {reason}")), cx);
        }
        cx.notify();
        Ok(format!("ended: session {id} stopped and archived{}", card.map_or(String::new(), |c| format!("; card #{c} back to the inbox"))))
    }

    /// Keeps an image for the `Send` that names it by hash. In process the image keeps its design metadata.
    pub(crate) fn stash_image(&mut self, img: Img) -> ImageRef {
        let r = ImageRef { mime: img.mime.clone(), sha256: img.sha256().to_string() };
        self.blob_stash.retain(|i| i.sha256() != r.sha256);
        self.blob_stash.push(img);
        if self.blob_stash.len() > STASH_MAX {
            self.blob_stash.remove(0);
        }
        r
    }

    /// Serves one session write command. `caller` is the session on whose behalf it runs (`None`: the user's own UI).
    pub fn write_command(&mut self, cmd: &Command, caller: Option<u64>, cx: &mut Context<Self>) -> Result<Value, Failure> {
        let id_of = |m: &Self, key: &str| m.resolve_session(key, caller).map_err(missing);
        match cmd {
            Command::NewSession { title, prompt, agent, cwd, model, effort, perm_mode } => {
                let key = self.start_session(caller, title.as_deref(), prompt.clone(), agent.as_deref(), Some(PathBuf::from(cwd)), cx);
                if let Some(s) = self.host.sessions.iter_mut().find(|s| s.key == key) {
                    if model.is_some() {
                        s.model.clone_from(model);
                    }
                    if effort.is_some() {
                        s.effort.clone_from(effort);
                    }
                    if let Some(p) = perm_mode {
                        s.perm_mode.clone_from(p);
                    }
                }
                Ok(json!({"session_id": key, "status": "started"}))
            }
            Command::Send { session_id, message, priority, images } => {
                let id = id_of(self, session_id)?;
                let images = images.iter().map(|r| self.take_stashed(r)).collect::<Result<Vec<_>, _>>()?;
                let d = self.deliver_message(caller, caller.is_none(), id, message.clone(), images, priority_code(*priority), cx).map_err(refused)?;
                Ok(json!({"delivery": d.kind, "message": d.text}))
            }
            Command::Steer { session_id, message } => {
                let id = id_of(self, session_id)?;
                let d = self.deliver_message(caller, caller.is_none(), id, message.clone(), vec![], "next", cx).map_err(refused)?;
                Ok(json!({"delivery": d.kind, "message": d.text}))
            }
            Command::Cancel { session_id } => {
                let id = id_of(self, session_id)?;
                let text = self.stop_session(caller, id, false, "", cx).map_err(refused)?;
                Ok(json!({"message": text}))
            }
            Command::Stop { session_id, end, reason } => {
                let id = id_of(self, session_id)?;
                let text = self.stop_session(caller, id, end.unwrap_or(false), reason.as_deref().unwrap_or("stopped by its orchestrator"), cx).map_err(refused)?;
                Ok(json!({"message": text}))
            }
            Command::AnswerPermission { session_id, index, option_id, answers, remember } => {
                let id = id_of(self, session_id)?;
                let s = self.host.sessions.iter().find(|s| s.id == id).ok_or_else(|| missing("no such session"))?;
                let Some(Item::Permission(p)) = s.t.items.get(*index) else { return Err(missing(format!("item {index} is not a permission request"))) };
                if p.answer.is_some() {
                    return Err((ErrorCode::Conflict, "already answered".into()));
                }
                match (option_id, answers, remember) {
                    (Some(option_id), None, None) => {
                        let option = p.options.iter().position(|o| o.id == *option_id).ok_or_else(|| bad(format!("no option {option_id:?}")))?;
                        self.apply_permission_answer(id, *index, option, cx);
                    }
                    (None, Some(answers), None) => {
                        if p.questions.is_empty() {
                            return Err(bad("this request has no questions"));
                        }
                        self.apply_answers(id, *index, answers.clone());
                        cx.notify();
                    }
                    (None, None, Some(r)) => {
                        let Some(tool) = &p.tool else { return Err(bad("this request names no tool, so no rule can be made")) };
                        // An argument tool without its argument would make a rule for the whole tool.
                        if p.target.is_none() && moe_core::permrules::takes_argument(tool) {
                            return Err(bad("this request has no argument to make a rule from"));
                        }
                        let verdict = if *r == moe_proto::Remember::Always { moe_core::permrules::Verdict::Allow } else { moe_core::permrules::Verdict::Deny };
                        self.apply_rule_answer(id, *index, verdict, cx);
                    }
                    _ => return Err(bad("answer with exactly one of option_id, answers or remember")),
                }
                Ok(json!({"answered": true}))
            }
            Command::Archive { session_id, session_ids } => {
                let ids = std::iter::once(session_id).chain(session_ids).map(|k| id_of(self, k)).collect::<Result<Vec<_>, _>>()?;
                self.archive_sessions(ids.clone(), cx);
                let archived = self.host.sessions.iter().find(|s| s.id == ids[0]).is_some_and(|s| s.archived);
                Ok(json!({"archived": archived}))
            }
            Command::UploadBlob { mime, data } => {
                let img = Img::from_b64(mime, data).ok_or_else(|| bad("data is not base64"))?;
                let r = self.stash_image(img);
                Ok(json!({"sha256": r.sha256}))
            }
            other => Err((ErrorCode::UnknownCommand, format!("{} is not a session write command", other.kind()))),
        }
    }

    fn take_stashed(&mut self, r: &ImageRef) -> Result<Img, Failure> {
        let at = self.blob_stash.iter().position(|i| i.sha256() == r.sha256).ok_or_else(|| bad(format!("image {} was not uploaded", r.sha256)))?;
        Ok(self.blob_stash.remove(at))
    }

    /// Runs `cmd` through the in-process client and returns its reply: a send, a pump and a poll on the shared hub,
    /// done before this returns. The UI uses it where it used to call `Moe` directly.
    pub(crate) fn ui_command(&mut self, cmd: Command, cx: &mut Context<Self>) -> Result<Value, Failure> {
        let mut client = self.ui_client.take().unwrap_or_else(|| self.hub.connect());
        let id = client.send(cmd);
        self.pump_in_process(cx);
        let mut out = Err((ErrorCode::Internal, "the host did not answer".to_string()));
        for env in client.poll() {
            match env.event {
                moe_proto::Event::Reply { id: rid, data } if rid == id => out = Ok(data),
                moe_proto::Event::Error { id: Some(rid), code, message } if rid == id => out = Err((code, message)),
                _ => {}
            }
        }
        self.ui_client = Some(client);
        if let Err((code, message)) = &out {
            tracing::warn!(?code, %message, "in-process command refused");
        }
        out
    }

    /// The permission buttons: answers option `option` of permission item `idx` through the client.
    pub fn answer_permission(&mut self, sid: u64, idx: usize, option: usize, cx: &mut Context<Self>) {
        let Some(s) = self.host.sessions.iter().find(|s| s.id == sid) else { return };
        if let Some(Item::Permission(p)) = s.t.items.get(idx)
            && let Some(o) = p.options.get(option)
        {
            let cmd = Command::AnswerPermission { session_id: s.key.clone(), index: idx, option_id: Some(o.id.clone()), answers: None, remember: None };
            let _ = self.ui_command(cmd, cx);
        }
        cx.notify();
    }
}

impl Moe {
    /// "Always in this project" / "Never" on a permission: through the client.
    pub fn answer_with_rule(&mut self, sid: u64, idx: usize, verdict: moe_core::permrules::Verdict, cx: &mut Context<Self>) {
        let Some(s) = self.host.sessions.iter().find(|s| s.id == sid) else { return };
        let remember = Some(if verdict == moe_core::permrules::Verdict::Allow { moe_proto::Remember::Always } else { moe_proto::Remember::Never });
        let cmd = Command::AnswerPermission { session_id: s.key.clone(), index: idx, option_id: None, answers: None, remember };
        let _ = self.ui_command(cmd, cx);
        cx.notify();
    }

    /// Archive (or unarchive) sessions from the UI, as one set: `Archive` through the client. The target is
    /// [`archive_target`](super::sessions::archive_target)'s, applied by the host to the whole set.
    pub fn archive_via_client(&mut self, ids: Vec<u64>, cx: &mut Context<Self>) {
        let mut keys = ids.iter().filter_map(|id| self.host.sessions.iter().find(|s| s.id == *id)).map(|s| s.key.clone());
        let Some(first) = keys.next() else { return };
        let _ = self.ui_command(Command::Archive { session_id: first, session_ids: keys.collect() }, cx);
    }
}

/// The in-process Command and the sessions MCP tool are one handler; these tests hold them to the same answer and the
/// same effect (card #347), and run the permission round trip through events.
#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use moe_core::Permission;
    use moe_proto::{Command, Delivery as Priority, ErrorCode, Event};
    use serde_json::{Value, json};

    use super::*;
    use crate::app::characterization::{add_session, mcp_call, moe};

    fn set(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, id: u64, f: impl FnOnce(&mut crate::session::Session)) {
        m.update(vcx, |m, _| f(m.session_mut(id).expect("session")));
    }

    fn queued(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, id: u64) -> Vec<(String, Option<String>)> {
        m.update(vcx, |m, _| m.host.sessions.iter().find(|s| s.id == id).map_or_default(|s| s.queued.iter().map(|q| (q.text.clone(), q.system.clone())).collect()))
    }

    fn run(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, cmd: Command, caller: Option<u64>) -> Result<Value, (ErrorCode, String)> {
        m.update(vcx, |m, cx| m.write_command(&cmd, caller, cx))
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
            let cmd = if steer { Command::Steer { session_id: kb.clone(), message: "hello".into() } } else { Command::Send { session_id: kb.clone(), message: "hello".into(), priority, images: vec![] } };
            let ours = run(&m, vcx, cmd, Some(boss)).unwrap();
            assert_eq!(norm(&mcp, a), norm(ours["message"].as_str().unwrap(), b), "{prio:?}");
            assert_eq!(queued(&m, vcx, a), queued(&m, vcx, b), "the same queue, {prio:?}");
        }
        // The same refusals, with the codes a remote client gets.
        let e = mcp_call(&m, vcx, "send_message", json!({"session_id": ka, "message": "x", "priority": "soon"}), "wp-boss").unwrap_err();
        assert!(e.starts_with("priority must be"), "{e}");
        let cmd = |k: &str| Command::Send { session_id: k.into(), message: "x".into(), priority: None, images: vec![] };
        assert_eq!(run(&m, vcx, cmd("nobody"), Some(boss)).unwrap_err().0, ErrorCode::NotFound);
        // What was queued is saved in pending_queues (ADR 0038) by key, for both.
        let snap = crate::store::load_pending();
        assert_eq!(snap.queued[&ka].len(), snap.queued[&kb].len());
    }

    #[gpui::test]
    fn stop_gives_the_same_answer_and_effect_through_both_doors(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let (boss, [(a, ka), (b, kb)]) = pair(&m, vcx, "wq");
        let stranger = add_session(&m, vcx, "wq-worker", "worker", "/tmp/w347");
        // The role gate: a worker may only stop itself.
        let e = mcp_call(&m, vcx, "stop_session", json!({"session_id": ka}), "wq-worker").unwrap_err();
        let (code, msg) = run(&m, vcx, Command::Stop { session_id: kb.clone(), end: None, reason: None }, Some(stranger)).unwrap_err();
        assert_eq!((code, norm(&msg, b)), (ErrorCode::Forbidden, norm(&e, a)));
        // Cancel, then end.
        let mcp = mcp_call(&m, vcx, "stop_session", json!({"session_id": ka}), "wq-boss").unwrap();
        let ours = run(&m, vcx, Command::Stop { session_id: kb.clone(), end: None, reason: None }, Some(boss)).unwrap();
        assert_eq!(norm(&mcp, a), norm(ours["message"].as_str().unwrap(), b));
        let mcp = mcp_call(&m, vcx, "stop_session", json!({"session_id": ka, "end": true}), "wq-boss").unwrap();
        let ours = run(&m, vcx, Command::Stop { session_id: kb.clone(), end: Some(true), reason: None }, Some(boss)).unwrap();
        assert_eq!(norm(&mcp, a), norm(ours["message"].as_str().unwrap(), b));
        let state = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, id| m.update(vcx, |m, _| m.host.sessions.iter().find(|s| s.id == id).map(|s| (s.archived, s.running)).unwrap());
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
        let find = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, k: &str| m.update(vcx, |m, _| m.host.sessions.iter().find(|s| s.key == k).map(|s| (s.title.clone(), s.parent, s.queued.len())));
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
        let sent = m.update(vcx, |m, cx| {
            let r = m.stash_image(img);
            let a = m.ui_command(Command::Send { session_id: "wu-k".into(), message: "one".into(), priority: None, images: vec![r] }, cx);
            let b = m.ui_command(Command::Send { session_id: "wu-k".into(), message: "two".into(), priority: Some(Priority::Later), images: vec![] }, cx);
            (a, b)
        });
        assert_eq!(sent.0.unwrap()["delivery"], "steered");
        assert_eq!(sent.1.unwrap()["delivery"], "queued");
        assert_eq!(queued(&m, vcx, id), [("one".to_string(), None), ("two".to_string(), None)]);
        let n_images = m.update(vcx, |m, _| m.host.sessions.iter().find(|s| s.id == id).unwrap().queued[0].images.iter().map(|i| i.sha256().to_string()).collect::<Vec<_>>());
        assert_eq!(n_images, [sha]);
        // A crash after the queue was saved and before delivery: the restart gives it back in order.
        m.update(vcx, |m, _| {
            m.session_mut(id).unwrap().queued.clear();
            m.restore_pending();
        });
        assert_eq!(queued(&m, vcx, id), [("one".to_string(), None), ("two".to_string(), None)]);
        // An image that was never uploaded is refused, nothing is queued.
        let e = m.update(vcx, |m, cx| m.ui_command(Command::Send { session_id: "wu-k".into(), message: "x".into(), priority: None, images: vec![ImageRef { mime: "image/png".into(), sha256: "0".repeat(64) }] }, cx)).unwrap_err();
        assert_eq!(e.0, ErrorCode::BadRequest);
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
        run(&m, vcx, Command::Send { session_id: "wb-k".into(), message: "see".into(), priority: Some(Priority::Later), images: vec![ImageRef { mime: "image/png".into(), sha256: sha.clone() }] }, None).unwrap();
        let got = m.update(vcx, |m, _| m.host.sessions.iter().find(|s| s.id == id).unwrap().queued[0].images.iter().map(|i| i.bytes.to_vec()).collect::<Vec<_>>());
        assert_eq!(got, [vec![9u8, 8, 7]]);
        let e = run(&m, vcx, Command::UploadBlob { mime: "image/png".into(), data: "!!".into() }, None).unwrap_err();
        assert_eq!(e.0, ErrorCode::BadRequest);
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
            m.update(vcx, Moe::pump_in_process);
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
        assert_eq!(kinds, ["result", "item_appended", "item_updated"], "{kinds:?}");
        assert!(matches!(&got[0].event, Event::Reply { id, data } if *id == cid && data["answered"] == true));
        let Event::ItemUpdated { index: 0, item: Item::Permission(p), .. } = &got[2].event else { panic!("{:?}", got[2].event) };
        assert_eq!(p.answer.as_deref(), Some("Allow"));
        // Answered once: a second answer, an unknown option and a non-permission item are refused.
        for (index, option, code) in [(0, "yes", ErrorCode::Conflict), (1, "yes", ErrorCode::NotFound)] {
            let e = run(&m, vcx, Command::AnswerPermission { session_id: "wr-k".into(), index, option_id: Some(option.into()), answers: None, remember: None }, None).unwrap_err();
            assert_eq!(e.0, code);
        }
        set(&m, vcx, id, |s| s.t.items.push(perm_item("Run rm")));
        let e = run(&m, vcx, Command::AnswerPermission { session_id: "wr-k".into(), index: 2, option_id: Some("maybe".into()), answers: None, remember: None }, None).unwrap_err();
        assert_eq!(e.0, ErrorCode::BadRequest);
        // The permission button path (the UI) answers by option position through the client.
        m.update(vcx, |m, cx| m.answer_permission(id, 2, 1, cx));
        let answer = m.update(vcx, |m, _| match &m.host.sessions.iter().find(|s| s.id == id).unwrap().t.items[2] {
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
        m.update(vcx, |m, _| match &m.host.sessions.iter().find(|s| s.id == id).unwrap().t.items[idx] {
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
        let ans = |index, option_id: Option<&str>, answers: Option<serde_json::Map<String, Value>>, remember| Command::AnswerPermission { session_id: "wa-k".into(), index, option_id: option_id.map(Into::into), answers, remember };
        let mut form = serde_json::Map::new();
        form.insert("Which database?".into(), json!("Postgres"));
        // Exactly one way to answer; a form needs questions.
        assert_eq!(run(&m, vcx, ans(0, Some("yes"), Some(form.clone()), None), None).unwrap_err().0, ErrorCode::BadRequest);
        assert_eq!(run(&m, vcx, ans(0, None, None, None), None).unwrap_err().0, ErrorCode::BadRequest);
        assert_eq!(run(&m, vcx, ans(1, None, Some(form.clone()), None), None).unwrap_err().0, ErrorCode::BadRequest);
        run(&m, vcx, ans(0, None, Some(form), None), None).unwrap();
        assert_eq!(answer_of(&m, vcx, id, 0).as_deref(), Some("Postgres"));
        // "Never" stores a deny rule for this project and rejects the request.
        run(&m, vcx, ans(1, None, None, Some(moe_proto::Remember::Never)), None).unwrap();
        assert_eq!(answer_of(&m, vcx, id, 1).as_deref().map(str::is_empty), Some(false));
        let rules = m.update(vcx, |m, _| m.host.perm_rules.len());
        assert_eq!(rules, 1);
        // The button path (answer_with_rule) is the same command.
        m.update(vcx, |m, cx| m.answer_with_rule(id, 2, moe_core::permrules::Verdict::Allow, cx));
        assert!(answer_of(&m, vcx, id, 2).is_some());
        m.update(vcx, |m, _| {
            m.host.perm_rules.clear();
            super::super::perm::save_rules(&m.host.perm_rules);
        });
    }

    /// `Archive` through the client is the UI's archive, single and bulk: a mixed set archives all (#294), a set
    /// that is all archived unarchives; the MCP-side `stop_session end` is a different thing and untouched.
    #[gpui::test]
    fn archive_through_the_client_keeps_the_bulk_semantics(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let ids: Vec<u64> = ["wz-a", "wz-b", "wz-c"].map(|k| add_session(&m, vcx, k, "chat", "/tmp/w347")).to_vec();
        let archived = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext| m.update(vcx, |m, _| ids.iter().map(|i| m.host.sessions.iter().find(|s| s.id == *i).unwrap().archived).collect::<Vec<_>>());
        // Single: archive, then unarchive.
        let r = run(&m, vcx, Command::Archive { session_id: "wz-a".into(), session_ids: vec![] }, None).unwrap();
        assert_eq!((r["archived"].clone(), archived(&m, vcx)), (json!(true), vec![true, false, false]));
        // Mixed set: all archived, the one that already was stays archived.
        m.update(vcx, |m, cx| m.archive_via_client(ids.clone(), cx));
        assert_eq!(archived(&m, vcx), [true, true, true]);
        // Every one archived: the set unarchives.
        m.update(vcx, |m, cx| m.archive_via_client(ids.clone(), cx));
        assert_eq!(archived(&m, vcx), [false, false, false]);
        assert_eq!(run(&m, vcx, Command::Archive { session_id: "nobody".into(), session_ids: vec![] }, None).unwrap_err().0, ErrorCode::NotFound);
    }

    /// The pump costs a check when nothing is queued and nobody follows: the composer's client adds no per-frame work.
    #[gpui::test]
    fn an_idle_pump_is_free(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        m.update(vcx, |m, cx| {
            assert!(m.hub.idle());
            m.pump_in_process(cx);
            assert!(m.hub.idle());
        });
    }
}
