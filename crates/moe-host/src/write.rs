//! The decisions behind the WRITE commands of the protocol for sessions (ADR 0049, phase 1.4): how a message is
//! delivered, who may stop whom, what an answer to a permission means, where a new session starts and the stash of
//! uploaded images. Sync `impl Host` methods; the shell sends, spawns, saves and repaints (card #453, ADR 0053).
//! The sessions MCP and the in-process client share them, so one door cannot drift from the other (#347).

use std::path::PathBuf;

use moe_acp::AgentKind;
use moe_core::{Img, Item};
use moe_proto::{Delivery as Priority, ErrorCode, ImageRef, ProtoError};

use crate::host::Host;
use crate::mcp_rules::{Delivery, delivery, may_stop};

pub type Failure = ProtoError;

/// Uploaded images the host keeps until a `Send` picks them up (a client uploads, then sends).
const STASH_MAX: usize = 32;

pub fn priority_code(p: Option<Priority>) -> &'static str {
    match p.unwrap_or_default() {
        Priority::Now => "now",
        Priority::Next => "next",
        Priority::Later => "later",
    }
}

pub fn bad(e: impl Into<String>) -> Failure {
    ProtoError::new(ErrorCode::BadRequest, e)
}

pub fn missing(e: impl Into<String>) -> Failure {
    ProtoError::new(ErrorCode::NotFound, e)
}

/// A refusal from a shared function, as a protocol error: the role gate is `Forbidden`, a bad argument `BadRequest`.
pub fn refused(e: String) -> Failure {
    let code = if e.contains("may only stop") {
        ErrorCode::Forbidden
    } else if e.starts_with("priority must be") {
        ErrorCode::BadRequest
    } else {
        ErrorCode::NotFound
    };
    ProtoError::new(code, e)
}

/// A refusal from the shared board functions, as a protocol error (the desktop's board commands and the daemon's use this one).
pub fn board_failure(e: String) -> Failure {
    let code = if e.starts_with("a ") && e.contains(" cannot call ") || e.contains("moves its card only") || e.contains("moves a card only") || e.starts_with("you work on card") || e.contains("already integrated") {
        ErrorCode::Forbidden
    } else if e == "no such card" || e.contains("has no consequences report") {
        ErrorCode::NotFound
    } else if e.contains("stale lease epoch") || e.starts_with("pass the card's lease epoch") {
        ErrorCode::Conflict
    } else {
        ErrorCode::BadRequest
    };
    ProtoError::new(code, e)
}

/// [`Host::start_target`] over the parent's agent and folder, which the shell reads from the snapshot (card #545).
pub fn start_target_of(parent: Option<(AgentKind, PathBuf)>, agent: Option<&str>, cwd: Option<PathBuf>, default_agent: AgentKind, default_cwd: &std::path::Path) -> (AgentKind, PathBuf) {
    let agent = agent.and_then(AgentKind::from_code).or(parent.as_ref().map(|p| p.0)).unwrap_or(default_agent);
    let cwd = cwd.filter(|p| p.is_dir()).or(parent.map(|p| p.1)).unwrap_or_else(|| default_cwd.to_path_buf());
    (agent, cwd)
}

/// What a stop targets: whether its turn runs and the card of a worker.
#[derive(Debug, PartialEq, Eq)]
pub struct StopTarget {
    pub running: bool,
    pub card: Option<i64>,
}

/// Where `stop_session` with `end` sends the worker's card (card #615): the inbox, or parked in `needs_you`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopLane {
    Inbox,
    NeedsYou,
}

impl StopLane {
    pub fn code(self) -> &'static str {
        match self {
            StopLane::Inbox => "inbox",
            StopLane::NeedsYou => "needs_you",
        }
    }
}

/// Why a `stop_session` lane was refused, before anything was stopped.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StopError {
    #[error("unknown lane {0:?}; the lanes are inbox, building, validating, needs_you, ready, done")]
    UnknownLane(String),
    #[error("lane {0:?} is not a place for an ended worker's card; use inbox or needs_you")]
    NotAStopLane(String),
    #[error("lane only applies with end: true")]
    LaneWithoutEnd,
}

/// Checks the lane `stop_session` was given: none (the card goes to the inbox), or `inbox` / `needs_you` together with `end`.
pub fn stop_lane(lane: Option<&str>, end: bool) -> Result<Option<StopLane>, StopError> {
    let Some(l) = lane else { return Ok(None) };
    if !moe_db::LANES.contains(&l) {
        return Err(StopError::UnknownLane(l.to_string()));
    }
    let picked = match l {
        "inbox" => StopLane::Inbox,
        "needs_you" => StopLane::NeedsYou,
        other => return Err(StopError::NotAStopLane(other.to_string())),
    };
    if end { Ok(Some(picked)) } else { Err(StopError::LaneWithoutEnd) }
}

/// What `stop_session` answers: a cancel says what happens to the turn, an end says the session is stopped and archived and where its card went.
pub fn stop_message(id: u64, target: &StopTarget, end: bool, lane: Option<StopLane>) -> String {
    if !end {
        return if target.running { format!("cancelled: session {id}'s turn stops (closed locally in 5 s if the agent doesn't answer)") } else { format!("session {id} was not running") };
    }
    let to = match lane.unwrap_or(StopLane::Inbox) {
        StopLane::Inbox => "back to the inbox".to_string(),
        StopLane::NeedsYou => "in needs_you with no worker (Autopilot leaves it there)".to_string(),
    };
    format!("ended: session {id} stopped and archived{}", target.card.map_or(String::new(), |c| format!("; card #{c} {to}")))
}

impl Host {
    /// Stops session `id` once its target is known (card #559: the desktop and the daemon run this one): a running turn is cancelled; with
    /// `end` the session halts and archives and its worker's card, if it is not ready or done, loses the lease and goes to `lane`
    /// (default the inbox) in the same database step, and Autopilot is told not to restart it (card #615).
    pub fn stop_planned(&mut self, id: u64, target: &StopTarget, end: bool, reason: &str, lane: Option<StopLane>) -> (String, Option<crate::orchestra::cards::CardMoved>) {
        tracing::info!(sid = id, end, reason, "stop_session");
        if target.running {
            self.cancel_turn(id);
        }
        let text = stop_message(id, target, end, lane);
        if !end {
            return (text, None);
        }
        self.edit(id, crate::edit::SessionEdit::HaltAndArchive);
        self.save(id);
        let mut moved = None;
        if let Some(c) = target.card.and_then(|c| crate::store::read("card", |db| db.card(c))).filter(|c| !matches!(c.lane.as_str(), "ready" | "done")) {
            match self.stop_card_planned(c.id, lane.unwrap_or(StopLane::Inbox).code(), &format!("worker ended: {reason}"), reason) {
                Ok(m) => moved = Some(m),
                Err(e) => tracing::warn!(card = c.id, error = %e, "the ended worker's card was not moved"),
            }
        }
        (text, moved)
    }
}

/// What the Host decided for a session write command (card #545): the session resolved, the stash picked up, how a message is delivered,
/// who it is from, and the target of a stop. The shell applies it, in the order the commands were issued.
pub enum WritePlan {
    /// `Send` or `Steer`: the message goes to `id` by `how`, with the images taken out of the stash.
    Deliver { id: u64, how: Delivery, sender: String, images: Vec<Img> },
    /// `Cancel` or `Stop`: the session and what it holds.
    Stop { id: u64, target: StopTarget, lane: Option<StopLane> },
    /// `Archive`: the sessions, all resolved.
    Archive { ids: Vec<u64> },
}

/// What an answer to a permission request asks for, after the request was checked.
#[derive(Debug, PartialEq)]
pub enum AnswerPlan {
    /// Answer with option `n` of the request.
    Option(usize),
    /// Answer the request's questions.
    Questions,
    /// Answer and remember a rule with this verdict.
    Rule(moe_core::permrules::Verdict),
}

/// The sentence and the kind `send_message` answers with.
pub fn delivered(how: Delivery, id: u64) -> (&'static str, String) {
    match how {
        Delivery::Send => ("sent", format!("sent: session {id} starts a turn with it")),
        Delivery::Steer => ("steered", format!("steered: session {id} reads it in its current turn")),
        Delivery::Queue => ("queued", format!("queued: session {id} reads it when its turn ends")),
        Delivery::Interrupt => ("interrupted", format!("interrupted: session {id}'s turn was stopped; it reads this next")),
    }
}

impl Host {
    /// How a message reaches session `id`: a turn of its own when idle, a steer, the queue, or an interrupt.
    /// The user's composer counts a connecting agent as busy; a note from a session waits only on a running turn.
    pub fn delivery_how(&self, user: bool, id: u64, priority: &str) -> Result<Delivery, String> {
        let s = self.session(id).ok_or("no such session")?;
        let busy = if user { s.turn_active() } else { s.running };
        // agy speaks plain ACP: no _moe/steer, so "next" waits for the turn's end.
        delivery(busy, priority, s.running && s.agent != AgentKind::Agy)
    }

    /// Who a note comes from, as the receiving agent reads it.
    pub fn sender_label(&self, from: Option<u64>) -> String {
        from.and_then(|f| self.session(f)).map_or_else(|| "another session".to_string(), |f| format!("session {} ({})", f.id, f.display_title()))
    }

    /// `stop_session`'s guard and target: a caller may stop itself, a session it started, or (a coordinator) the
    /// workers of its project. `None` is the user.
    pub fn stop_target(&self, from: Option<u64>, id: u64) -> Result<StopTarget, String> {
        let s = self.session(id).ok_or("no such session")?;
        if let Some(f) = from.and_then(|f| self.session(f)) {
            let mine = s.role == "worker" && s.card_id.is_some() && self.project_of(id) == self.project_of(f.id);
            may_stop(f.id, &f.role, id, s.parent, mine)?;
        }
        Ok(StopTarget { running: s.running, card: s.card_id.filter(|_| s.role == "worker") })
    }

    /// Where a new session starts: the agent asked for, else its parent's, else the default; the folder asked for
    /// when it exists, else its parent's, else the default.
    pub fn start_target(&self, from: Option<u64>, agent: Option<&str>, cwd: Option<PathBuf>, default_agent: AgentKind, default_cwd: &std::path::Path) -> (AgentKind, PathBuf) {
        let parent = from.and_then(|f| self.session(f)).map(|p| (p.agent, p.cwd.clone()));
        start_target_of(parent, agent, cwd, default_agent, default_cwd)
    }

    /// A new session's title: the one given, else the first 70 characters of its prompt.
    pub fn name_new_session(&mut self, id: u64, title: Option<&str>, prompt: Option<&str>) {
        if let Some(s) = self.session_mut(id) {
            if let Some(t) = title {
                s.title = t.to_string();
            } else if let Some(p) = prompt {
                s.title = p.chars().take(70).collect();
            }
        }
    }

    /// `NewSession`'s model, effort and permission mode, when given.
    pub fn apply_new_session_choices(&mut self, key: &str, model: &Option<String>, effort: &Option<String>, perm_mode: &Option<String>) {
        if let Some(s) = self.sessions.iter_mut().find(|s| s.key == key) {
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
    }

    /// Checks `AnswerPermission` against the request at `index` and says what to do: exactly one of `option_id`,
    /// `answers` or `remember`, a request that exists, is not answered yet and fits the kind of answer.
    pub fn answer_plan(&self, sid: u64, index: usize, option_id: Option<&str>, answers: bool, remember: Option<moe_proto::Remember>) -> Result<AnswerPlan, Failure> {
        let s = self.session(sid).ok_or_else(|| missing("no such session"))?;
        let Some(Item::Permission(p)) = s.t.items.get(index) else { return Err(missing(format!("item {index} is not a permission request"))) };
        if p.answer.is_some() {
            return Err(ProtoError::new(ErrorCode::Conflict, "already answered"));
        }
        match (option_id, answers, remember) {
            (Some(option_id), false, None) => p.options.iter().position(|o| o.id == option_id).map(AnswerPlan::Option).ok_or_else(|| bad(format!("no option {option_id:?}"))),
            (None, true, None) => if p.questions.is_empty() { Err(bad("this request has no questions")) } else { Ok(AnswerPlan::Questions) },
            (None, false, Some(r)) => {
                match self.rule_check(sid, index) {
                    Err(crate::perm::RuleRefusal::NoTool) => return Err(bad("this request names no tool, so no rule can be made")),
                    Err(crate::perm::RuleRefusal::NoArgument) => return Err(bad("this request has no argument to make a rule from")),
                    Ok(()) => {}
                }
                Ok(AnswerPlan::Rule(if r == moe_proto::Remember::Always { moe_core::permrules::Verdict::Allow } else { moe_core::permrules::Verdict::Deny }))
            }
            _ => Err(bad("answer with exactly one of option_id, answers or remember")),
        }
    }

    /// `AnswerPermission` as one actor message (card #537): the plan is decided and applied where the sessions live, in the order the answers
    /// were posted. An option answers the agent, a form answers its questions, a remembered answer stores the rule (saved) and answers.
    /// The session is named by key or alias and resolved here, for `caller` (`None`: the user); `skipped` is the label of an unanswered
    /// question, the shell's.
    #[allow(clippy::too_many_arguments)]
    pub fn answer_permission(&mut self, session: &str, caller: Option<u64>, index: usize, option_id: Option<String>, answers: Option<moe_proto::Answers>, remember: Option<moe_proto::Remember>, skipped: String, i: &moe_i18n::I18n) -> Result<(), Failure> {
        use crate::edit::SessionEdit;
        let sid = self.resolve_session(session, caller).map_err(missing)?;
        let project = self.project_of(sid).map_or_default(|p| p.display().to_string());
        let project = project.as_str();
        match self.answer_plan(sid, index, option_id.as_deref(), answers.is_some(), remember)? {
            AnswerPlan::Option(option) => {
                self.edit(sid, SessionEdit::AnswerPermission { idx: index, option });
            }
            AnswerPlan::Questions => {
                if let Some(answers) = answers {
                    self.edit(sid, SessionEdit::AnswerQuestions { idx: index, answers, skipped_label: skipped });
                }
            }
            AnswerPlan::Rule(verdict) => {
                self.apply_rule_answer(sid, index, verdict, project, i);
            }
        }
        Ok(())
    }

    /// The Host's half of `Send`, `Steer`, `Cancel`, `Stop` and `Archive`, as one actor message (card #545): the session is named by key or alias
    /// and resolved for `caller` (`None`: the user), the images a `Send` names are taken out of the stash, and the delivery and the sender
    /// or the stop target are decided where the sessions live. Any other command is not a session write.
    pub fn plan_write(&mut self, cmd: &moe_proto::Command, caller: Option<u64>) -> Result<WritePlan, Failure> {
        use moe_proto::Command;
        let user = caller.is_none();
        let sender = |h: &Self| if user { String::new() } else { h.sender_label(caller) };
        match cmd {
            Command::Send { session_id, priority, images, .. } => {
                let id = self.resolve_session(session_id, caller).map_err(missing)?;
                let images = images.iter().map(|r| self.take_stashed(r)).collect::<Result<Vec<_>, _>>()?;
                let how = self.delivery_how(user, id, priority_code(*priority)).map_err(refused)?;
                Ok(WritePlan::Deliver { id, how, sender: sender(self), images })
            }
            Command::Steer { session_id, .. } => {
                let id = self.resolve_session(session_id, caller).map_err(missing)?;
                let how = self.delivery_how(user, id, "next").map_err(refused)?;
                Ok(WritePlan::Deliver { id, how, sender: sender(self), images: vec![] })
            }
            Command::Cancel { session_id } | Command::Stop { session_id, .. } => {
                let lane = match cmd {
                    Command::Stop { end, lane, .. } => stop_lane(lane.map(moe_proto::Lane::code), end.unwrap_or(false)).map_err(|e| ProtoError::new(ErrorCode::BadRequest, e.to_string()))?,
                    _ => None,
                };
                let id = self.resolve_session(session_id, caller).map_err(missing)?;
                let target = self.stop_target(caller, id).map_err(refused)?;
                Ok(WritePlan::Stop { id, target, lane })
            }
            Command::Archive { session_id, session_ids } => {
                let ids = std::iter::once(session_id).chain(session_ids).map(|k| self.resolve_session(k, caller).map_err(missing)).collect::<Result<Vec<_>, _>>()?;
                Ok(WritePlan::Archive { ids })
            }
            other => Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not a session write command", other.kind()))),
        }
    }

    /// Keeps an image for the `Send` that names it by hash. In process the image keeps its design metadata.
    pub fn stash_image(&mut self, img: Img) -> ImageRef {
        let r = ImageRef { mime: img.mime.clone(), sha256: img.sha256().to_string() };
        self.blob_stash.retain(|i| i.sha256() != r.sha256);
        self.blob_stash.push(img);
        if self.blob_stash.len() > STASH_MAX {
            self.blob_stash.remove(0);
        }
        r
    }

    /// Takes the image a `Send` names by hash out of the stash.
    pub fn take_stashed(&mut self, r: &ImageRef) -> Result<Img, Failure> {
        let at = self.blob_stash.iter().position(|i| i.sha256() == r.sha256).ok_or_else(|| bad(format!("image {} was not uploaded", r.sha256)))?;
        Ok(self.blob_stash.remove(at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_map_to_protocol_codes() {
        assert_eq!(refused("session 1 may only stop itself".into()).code, ErrorCode::Forbidden);
        assert_eq!(refused("priority must be now, next or later, not \"x\"".into()).code, ErrorCode::BadRequest);
        assert_eq!(refused("no such session".into()).code, ErrorCode::NotFound);
        assert_eq!(priority_code(None), "next");
    }

    #[test]
    fn the_stash_keeps_the_last_images_and_hands_each_out_once() {
        let mut h = Host::new();
        let img = Img::new("image/png", b"hi".to_vec());
        let r = h.stash_image(img);
        assert!(h.take_stashed(&r).is_ok());
        assert_eq!(h.take_stashed(&r).unwrap_err().code, ErrorCode::BadRequest, "an image is picked up once");
        for n in 0..=STASH_MAX {
            h.stash_image(Img::new("image/png", n.to_le_bytes().to_vec()));
        }
        assert_eq!(h.blob_stash.len(), STASH_MAX);
    }

    #[test]
    fn an_unknown_session_has_no_delivery_stop_or_answer() {
        let h = Host::new();
        assert_eq!(h.delivery_how(true, 1, "next").unwrap_err(), "no such session");
        assert_eq!(h.stop_target(None, 1).unwrap_err(), "no such session");
        assert_eq!(h.answer_plan(1, 0, None, false, None).unwrap_err().code, ErrorCode::NotFound);
        assert_eq!(h.sender_label(None), "another session");
    }

    #[test]
    fn a_write_plan_refuses_an_unknown_session_and_keeps_the_stash_for_a_send_that_names_one() {
        let mut h = Host::new();
        let send = |key: &str, images| moe_proto::Command::Send { session_id: key.into(), message: "x".into(), priority: None, images, files: vec![] };
        let r = h.stash_image(Img::new("image/png", b"hi".to_vec()));
        // The session is resolved first: the image stays in the stash when the send names nobody.
        assert_eq!(h.plan_write(&send("nobody", vec![r.clone()]), None).err().unwrap().code, ErrorCode::NotFound);
        assert_eq!(h.blob_stash.len(), 1);
        assert_eq!(h.plan_write(&moe_proto::Command::Cancel { session_id: "nobody".into() }, None).err().unwrap().code, ErrorCode::NotFound);
        assert_eq!(h.plan_write(&moe_proto::Command::Ping, None).err().unwrap().code, ErrorCode::UnknownCommand);
    }
}
