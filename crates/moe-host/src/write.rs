//! The decisions behind the WRITE commands of the protocol for sessions (ADR 0049, phase 1.4): how a message is
//! delivered, who may stop whom, what an answer to a permission means, where a new session starts and the stash of
//! uploaded images. Sync `impl Host` methods; the shell sends, spawns, saves and repaints (card #453, ADR 0053).
//! The sessions MCP and the in-process client share them, so one door cannot drift from the other (#347).

use std::path::PathBuf;

use moe_acp::AgentKind;
use moe_core::{Img, Item};
use moe_proto::{Delivery as Priority, ErrorCode, ImageRef, ProtoError, Reason};

use crate::host::Host;
use crate::mcp_rules::{Delivery, delivery, may_stop};

pub type Failure = ProtoError;

/// Uploaded images the host keeps until a `Send` picks them up (a client uploads, then sends).
const STASH_MAX: usize = moe_core::attach::MESSAGE_IMAGES_MAX;

/// The most bytes one uploaded or downloaded blob may hold (card #724). The daemon's own text frame cap (1 MiB, ADR 0064 item 6) is the tighter
/// limit over the wire today; this one holds for every transport, and with the stash's count (`STASH_MAX`) bounds what a client can park here.
pub const BLOB_MAX_BYTES: usize = moe_core::attach::FILE_MAX_BYTES;

/// How many presented-file blobs the host serves in [`FILE_BLOB_WINDOW`], across clients (card #727, ADR 0102).
pub const FILE_BLOB_MAX_PER_WINDOW: usize = 40;
pub const FILE_BLOB_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);

/// The picture types a blob may be. A blob is an image a `Send` names; anything else (an executable, a page, a script) is refused at the door.
const BLOB_MIMES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// What `UploadBlob` accepts: standard base64 of at most [`BLOB_MAX_BYTES`], with a picture mime. The size is judged on the text before
/// anything is decoded. There is no path in the command and none is ever read: the host's files are not reachable through a blob.
pub fn upload_image(mime: &str, data: &str) -> Result<Img, Failure> {
    if !BLOB_MIMES.contains(&mime) {
        return Err(bad(format!("a blob must be one of {}", BLOB_MIMES.join(", "))));
    }
    if data.len() > BLOB_MAX_BYTES / 3 * 4 + 4 {
        return Err(bad(format!("blob is larger than {BLOB_MAX_BYTES} bytes")));
    }
    let img = Img::from_b64(mime, data).ok_or_else(|| bad("data is not base64"))?;
    if img.bytes.len() > BLOB_MAX_BYTES {
        return Err(bad(format!("blob is larger than {BLOB_MAX_BYTES} bytes")));
    }
    Ok(img)
}

/// The most bytes one uploaded file may hold, and what one message may carry in all (card #728, ADR 0103). The image limit above is untouched.
pub const FILE_MAX_BYTES: usize = BLOB_MAX_BYTES;
pub use moe_core::attach::{MESSAGE_FILES_MAX, MESSAGE_FILES_MAX_BYTES};

/// A file uploaded by a device, kept in memory until a `Send` names its hash; only then is it written to the session's folder.
#[derive(Clone, Debug)]
pub struct Upload {
    pub name: String,
    pub mime: String,
    pub bytes: std::sync::Arc<[u8]>,
    pub sha256: String,
}

/// The basename of a client's file name, safe to use as a file name on the host: split on `/` and `\`, control characters and leading dots
/// removed, at most 100 bytes, `file` when nothing is left. A client never chooses a directory.
pub fn sanitize_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = base.chars().filter(|c| !c.is_control()).collect();
    let clean = clean.trim().trim_start_matches('.').trim();
    let mut end = clean.len().min(100);
    while !clean.is_char_boundary(end) {
        end -= 1;
    }
    let clean = &clean[..end];
    if clean.is_empty() { "file".into() } else { clean.into() }
}

/// What `UploadFile` accepts: base64 of at most [`FILE_MAX_BYTES`] (judged on the text before decoding), not empty, with any type.
pub fn upload_file(name: &str, mime: &str, data: &str) -> Result<Upload, Failure> {
    use base64::Engine as _;
    use sha2::{Digest as _, Sha256};
    if data.len() > FILE_MAX_BYTES / 3 * 4 + 4 {
        return Err(bad(format!("file is larger than {FILE_MAX_BYTES} bytes")));
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(data.trim()).map_err(|_| bad("data is not base64"))?;
    if bytes.is_empty() {
        return Err(bad("file is empty"));
    }
    if bytes.len() > FILE_MAX_BYTES {
        return Err(bad(format!("file is larger than {FILE_MAX_BYTES} bytes")));
    }
    let plain = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b));
    let mime = match mime.split_once('/') {
        Some((t, s)) if mime.len() <= 127 && plain(t) && plain(s) => mime,
        _ => "application/octet-stream",
    };
    let sha256 = Sha256::digest(&bytes).iter().fold(String::new(), |s, b| s + &format!("{b:02x}"));
    Ok(Upload { name: sanitize_name(name), mime: mime.into(), bytes: bytes.into(), sha256 })
}

/// Writes `files` under `dir/uploads/<session key>/` as `<n>-<name>` (mode 0600, folder 0700, never over an existing file) and describes each for the agent.
pub fn save_uploads(dir: &std::path::Path, session_key: &str, files: &[Upload]) -> Result<Vec<moe_core::FileRef>, Failure> {
    use std::io::Write as _;
    let io = |e: std::io::Error| ProtoError::new(ErrorCode::Internal, format!("could not save the upload: {e}"));
    if files.is_empty() {
        return Ok(vec![]);
    }
    // The folder is named by the stable key (the numeric id changes between launches); anything not shaped like a key is refused.
    if !crate::uploads::is_key(session_key) {
        return Err(ProtoError::new(ErrorCode::Internal, "could not save the upload: the session has no usable key"));
    }
    let folder = crate::uploads::root(dir).join(session_key);
    std::fs::create_dir_all(&folder).map_err(io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).map_err(io)?;
    }
    let mut out = Vec::new();
    for f in files {
        let mut n = 1u32;
        let (path, mut file) = loop {
            let path = folder.join(format!("{n}-{}", f.name));
            let mut o = std::fs::OpenOptions::new();
            o.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                o.mode(0o600);
            }
            match o.open(&path) {
                Ok(file) => break (path, file),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
                Err(e) => return Err(io(e)),
            }
        };
        file.write_all(&f.bytes).map_err(io)?;
        out.push(moe_core::FileRef { path: path.to_string_lossy().into_owned(), name: f.name.clone(), size: f.bytes.len() as u64, kind: moe_core::FileKind::File, unreachable: false });
    }
    Ok(out)
}

/// The type of a stored blob, from its first bytes: the store keeps bytes by hash and no mime.
fn sniff(bytes: &[u8]) -> &'static str {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => "application/octet-stream",
    }
}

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
    ProtoError::because(code, board_reason(&e), e)
}

/// The [`Reason`] of a board refusal, so a screen says it in its own words (card #1125).
fn board_reason(e: &str) -> Reason {
    if e == "no such card" {
        Reason::CardNotFound
    } else if e.contains("is a member of bundle") {
        Reason::CardInBundle
    } else if e.contains("has no consequences report") {
        Reason::ReportPending
    } else if e.starts_with("could not update depends_on") {
        Reason::DependencyInvalid
    } else {
        Reason::Refused
    }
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
    format!("ended: session {id} stopped and archived{}", target.card.map_or(String::new(), |c| format!("; card {c_code} {to}", c_code = crate::store::code_of(c))))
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
        let mut text = stop_message(id, target, end, lane);
        let key = self.session(id).map(|s| s.key.clone());
        if !end {
            return (text, None);
        }
        self.edit(id, crate::edit::SessionEdit::HaltAndArchive);
        self.save(id);
        let mut moved = None;
        let card = target.card.and_then(|c| crate::store::read("card", |db| db.card(c))).filter(|c| !matches!(c.lane.as_str(), "ready" | "done"));
        // Only the lease holder (or nobody) moves the card: ending a stale worker leaves its successor's card alone (card #853).
        let card = card.filter(|c| {
            let mine = c.session_key.is_none() || c.session_key == key;
            if !mine {
                tracing::info!(sid = id, card = c.id, holder = ?c.session_key, "ended worker does not hold the card's lease; card left alone");
                text = format!("ended: session {id} stopped and archived; card {} stays with the worker that holds its lease", c.code());
            }
            mine
        });
        if let Some(c) = card {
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
    Deliver { id: u64, how: Delivery, sender: String, images: Vec<Img>, uploaded: Vec<moe_core::FileRef> },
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
        from.and_then(|f| self.session(f)).map_or_else(
            || "another session".to_string(),
            |f| match self.name_of(f).filter(|_| f.role != "chat") {
                Some(name) => format!("@{name}"),
                None => format!("session {} ({})", f.id, f.display_title()),
            },
        )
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
            Command::Send { session_id, priority, images, uploads, .. } => {
                let id = self.resolve_session(session_id, caller).map_err(missing)?;
                let how = self.delivery_how(user, id, priority_code(*priority)).map_err(refused)?;
                self.check_uploads(uploads)?;
                let images = images.iter().map(|r| self.take_stashed(r)).collect::<Result<Vec<_>, _>>()?;
                let files = uploads.iter().filter_map(|h| self.file_stash.iter().position(|u| &u.sha256 == h).map(|at| self.file_stash.remove(at))).collect::<Vec<_>>();
                let key = self.session(id).map_or_default(|s| s.key.clone());
                let uploaded = save_uploads(&crate::settings::data_dir(), &key, &files)?;
                Ok(WritePlan::Deliver { id, how, sender: sender(self), images, uploaded })
            }
            Command::Steer { session_id, .. } => {
                let id = self.resolve_session(session_id, caller).map_err(missing)?;
                let how = self.delivery_how(user, id, "next").map_err(refused)?;
                Ok(WritePlan::Deliver { id, how, sender: sender(self), images: vec![], uploaded: vec![] })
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

    /// `GetBlob`: the bytes of the blob whose SHA-256 is `sha256`, from the upload stash, the store, or a
    /// conversation that has not been saved yet (a client asks for a live picture as soon as its item comes). Only a 64-hex hash is a name: no path
    /// is accepted, none is read and none is returned, so the reply cannot tell a client where anything lives on the host.
    pub fn get_blob(&self, sha256: &str) -> Result<moe_proto::BlobData, Failure> {
        use base64::Engine as _;
        if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) {
            return Err(bad("a blob is named by its lowercase hex SHA-256"));
        }
        let from_stash = self.blob_stash.iter().find(|i| i.sha256() == sha256).map(|i| i.bytes.to_vec());
        let bytes = from_stash.or_else(|| crate::store::read("blob", |db| db.get_blob(sha256)).flatten());
        let live = || self.sessions.iter().find_map(|s| s.t.picture(sha256)).map(|i| i.bytes.to_vec());
        // One of a message that waits is in no conversation yet.
        let waits = || self.sessions.iter().flat_map(|s| &s.queued).flat_map(|m| &m.images).find(|i| i.sha256() == sha256).map(|i| i.bytes.to_vec());
        let bytes = bytes.or_else(live).or_else(waits).or_else(|| self.logo(sha256)).or_else(|| crate::central::Whose::now()?.picture().filter(|(sha, _)| sha == sha256).map(|(_, bytes)| bytes)).ok_or_else(|| ProtoError::new(ErrorCode::NotFound, "no such blob"))?;
        if bytes.len() > BLOB_MAX_BYTES {
            return Err(bad(format!("blob is larger than {BLOB_MAX_BYTES} bytes")));
        }
        Ok(moe_proto::BlobData { mime: sniff(&bytes).into(), data: base64::engine::general_purpose::STANDARD.encode(&bytes) })
    }

    /// Keeps an uploaded file for the `Send` that names its hash.
    pub fn stash_file(&mut self, up: Upload) -> String {
        let sha = up.sha256.clone();
        self.file_stash.retain(|u| u.sha256 != sha);
        self.file_stash.push(up);
        if self.file_stash.len() > STASH_MAX {
            self.file_stash.remove(0);
        }
        sha
    }

    /// The per-message limits of ADR 0103, checked before anything is taken out of the stash: every hash was uploaded, at most
    /// [`MESSAGE_FILES_MAX`] files and [`MESSAGE_FILES_MAX_BYTES`] bytes together.
    fn check_uploads(&self, uploads: &[String]) -> Result<(), Failure> {
        if uploads.len() > MESSAGE_FILES_MAX {
            return Err(bad(format!("a message may carry at most {MESSAGE_FILES_MAX} files")));
        }
        let mut total = 0usize;
        for h in uploads {
            let u = self.file_stash.iter().find(|u| &u.sha256 == h).ok_or_else(|| bad(format!("file {h} was not uploaded")))?;
            total += u.bytes.len();
        }
        if total > MESSAGE_FILES_MAX_BYTES {
            return Err(bad(format!("a message may carry at most {MESSAGE_FILES_MAX_BYTES} bytes of files")));
        }
        Ok(())
    }

    /// `GetBlob` for a file a session presented (card #727, ADR 0102): the session's folder is the root, `moe_core::present::check` runs on every
    /// request (never cached), the size cap and the request window are judged before a byte is read, and the reply holds bytes and a type, never a path
    /// of the host. "Outside", "missing" and "not a file" read the same to the client, so a probe cannot map the disk.
    pub fn get_file_blob(&self, session_key: &str, path: &str, caller: Option<u64>) -> Result<moe_proto::BlobData, Failure> {
        use base64::Engine as _;
        use std::io::Read as _;
        let not_available = || ProtoError::new(ErrorCode::NotFound, format!("{path}: not available to open here"));
        let id = self.resolve_session(session_key, caller).map_err(|e| ProtoError::new(ErrorCode::NotFound, e))?;
        let root = self.session(id).ok_or_else(|| ProtoError::new(ErrorCode::NotFound, "no such session"))?.cwd.clone();
        {
            let mut win = self.file_blob_window.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let now = std::time::Instant::now();
            while win.front().is_some_and(|t| now.duration_since(*t) > FILE_BLOB_WINDOW) {
                win.pop_front();
            }
            if win.len() >= FILE_BLOB_MAX_PER_WINDOW {
                tracing::warn!(id, "file blob: refused, too many requests in the window");
                return Err(bad("too many files asked for, wait a moment"));
            }
            win.push_back(now);
        }
        let (real, size) = moe_core::present::check(&root, path).map_err(|e| {
            tracing::warn!(id, path, error = %e, "file blob: refused by the path rule");
            not_available()
        })?;
        // Only what the agent presented: the canonical path must be one an `Item::Files` of this session holds. A valid path in the folder that was
        // never presented reads exactly like a missing one.
        let presented = self.session(id).is_some_and(|s| s.t.items.iter().any(|i| matches!(i, moe_core::Item::Files { files, .. } if files.iter().any(|f| std::path::Path::new(&f.path) == real))));
        if !presented {
            tracing::warn!(id, path, "file blob: refused, never presented in this session");
            return Err(not_available());
        }
        if size > BLOB_MAX_BYTES as u64 {
            return Err(bad(format!("{path}: {size} bytes is larger than the {BLOB_MAX_BYTES} byte limit for opening a file here")));
        }
        let mut bytes = Vec::with_capacity(size as usize);
        std::fs::File::open(&real).and_then(|f| f.take(BLOB_MAX_BYTES as u64 + 1).read_to_end(&mut bytes)).map_err(|e| {
            tracing::warn!(id, path, error = %e, "file blob: read failed");
            not_available()
        })?;
        if bytes.len() > BLOB_MAX_BYTES {
            return Err(bad(format!("{path}: larger than the {BLOB_MAX_BYTES} byte limit for opening a file here")));
        }
        let name = real.file_name().map_or_default(|n| n.to_string_lossy().into_owned());
        let mime = moe_core::present::image_mime(&name).unwrap_or_else(|| sniff(&bytes));
        Ok(moe_proto::BlobData { mime: mime.into(), data: base64::engine::general_purpose::STANDARD.encode(&bytes) })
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
    fn an_upload_is_a_small_picture_and_never_a_path() {
        use base64::Engine as _;
        let b64 = |n: usize| base64::engine::general_purpose::STANDARD.encode(vec![7u8; n]);
        assert!(upload_image("image/png", &b64(10)).is_ok());
        assert!(upload_image("image/png", &b64(BLOB_MAX_BYTES)).is_ok(), "exactly the limit passes");
        assert_eq!(upload_image("image/png", &b64(BLOB_MAX_BYTES + 1)).unwrap_err().code, ErrorCode::BadRequest);
        assert_eq!(upload_image("image/png", &"A".repeat(BLOB_MAX_BYTES * 2)).unwrap_err().code, ErrorCode::BadRequest, "judged before decoding");
        for mime in ["text/html", "application/x-sh", "../../etc/passwd", ""] {
            assert_eq!(upload_image(mime, &b64(4)).unwrap_err().code, ErrorCode::BadRequest, "{mime}");
        }
        // A path where the bytes should be is not base64 (the `/` is, so it needs more than the alphabet to be refused).
        assert_eq!(upload_image("image/png", "/etc/passwd").unwrap_err().code, ErrorCode::BadRequest);
        assert_eq!(upload_image("image/png", "!!").unwrap_err().code, ErrorCode::BadRequest);
    }

    fn file_b64(n: usize) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(vec![7u8; n])
    }

    #[test]
    fn a_file_above_the_limit_or_empty_is_refused_and_the_image_limit_is_unchanged() {
        assert!(upload_file("a.bin", "application/zip", &file_b64(10)).is_ok(), "any type is data");
        assert!(upload_file("a.bin", "application/zip", &file_b64(FILE_MAX_BYTES)).is_ok(), "exactly the limit passes");
        assert_eq!(upload_file("a.bin", "x/y", &file_b64(FILE_MAX_BYTES + 1)).unwrap_err().code, ErrorCode::BadRequest);
        assert_eq!(upload_file("a.bin", "x/y", &"A".repeat(FILE_MAX_BYTES * 2)).unwrap_err().code, ErrorCode::BadRequest, "judged before decoding");
        assert_eq!(upload_file("a.bin", "x/y", "").unwrap_err().code, ErrorCode::BadRequest, "empty");
        assert_eq!(upload_file("a.bin", "x/y", "!!").unwrap_err().code, ErrorCode::BadRequest);
        assert_eq!(upload_file("a", "../../etc", &file_b64(1)).unwrap().mime, "application/octet-stream", "a bad mime is only a label");
        assert_eq!(BLOB_MAX_BYTES, 8 * 1024 * 1024);
    }

    #[test]
    fn a_name_with_dot_dot_or_an_absolute_path_is_cut_to_its_basename() {
        for (given, want) in [
            ("../../etc/passwd", "passwd"),
            ("/etc/shadow", "shadow"),
            ("C:\\Users\\x\\b.txt", "b.txt"),
            ("..", "file"),
            ("../", "file"),
            (".bashrc", "bashrc"),
            ("a\0b\n.txt", "ab.txt"),
            ("", "file"),
            ("ok.pdf", "ok.pdf"),
        ] {
            assert_eq!(sanitize_name(given), want, "{given:?}");
        }
        assert!(sanitize_name(&"é".repeat(300)).len() <= 100);
    }

    const KEY: &str = "17a1b2c3d4e5f607";

    #[test]
    fn the_upload_folder_is_named_by_the_stable_key_and_a_non_key_is_refused() {
        let dir = std::env::temp_dir().join(format!("moe-upl-{}-key", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let up = upload_file("a.txt", "text/plain", &file_b64(3)).unwrap();
        // Two launches give the same session different numeric ids, never a different key: the folder is the same.
        let first = save_uploads(&dir, KEY, std::slice::from_ref(&up)).unwrap();
        let second = save_uploads(&dir, KEY, std::slice::from_ref(&up)).unwrap();
        let parent = |p: &str| std::path::Path::new(p).parent().unwrap().to_path_buf();
        assert_eq!(parent(&first[0].path), parent(&second[0].path));
        assert!(parent(&first[0].path).ends_with(KEY));
        for bad in ["", "7", "../x", "17A1B2C3D4E5F607", "17a1b2c3d4e5f60"] {
            assert!(save_uploads(&dir, bad, std::slice::from_ref(&up)).is_err(), "{bad:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn uploads_are_saved_in_the_session_folder_under_unique_names_never_outside_it() {
        let dir = std::env::temp_dir().join(format!("moe-upl-{}-{}", std::process::id(), "a"));
        let _ = std::fs::remove_dir_all(&dir);
        let up = |n: &str| upload_file(n, "text/plain", &file_b64(3)).unwrap();
        let got = save_uploads(&dir, KEY, &[up("../../evil.sh"), up("/abs/evil.sh")]).unwrap();
        let folder = dir.join("uploads").join(KEY);
        assert_eq!(got.len(), 2);
        for f in &got {
            assert!(std::path::Path::new(&f.path).starts_with(&folder), "{} is inside the session folder", f.path);
            assert_eq!(f.name, "evil.sh");
        }
        assert_ne!(got[0].path, got[1].path, "the same name does not overwrite");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&got[0].path).unwrap().permissions().mode() & 0o111, 0, "no execute bit");
        }
        assert!(!dir.join("evil.sh").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_message_has_a_count_and_a_size_limit_for_its_files_checked_before_the_stash_is_touched() {
        let mut h = Host::new();
        let big = |n: usize, seed: u8| Upload { name: "f".into(), mime: "a/b".into(), bytes: vec![seed; n].into(), sha256: format!("{seed:064x}") };
        let a = h.stash_file(big(FILE_MAX_BYTES, 1));
        let b = h.stash_file(big(FILE_MAX_BYTES, 2));
        let c = h.stash_file(big(1, 3));
        assert!(h.check_uploads(&[a.clone(), b.clone()]).is_ok(), "exactly the message limit passes");
        assert_eq!(h.check_uploads(&[a.clone(), b, c]).unwrap_err().code, ErrorCode::BadRequest, "over the message limit");
        assert_eq!(h.check_uploads(&["9".repeat(64)]).unwrap_err().code, ErrorCode::BadRequest, "never uploaded");
        assert_eq!(h.check_uploads(&vec![a; MESSAGE_FILES_MAX + 1]).unwrap_err().code, ErrorCode::BadRequest, "too many");
        assert_eq!(h.file_stash.len(), 3);
    }

    #[test]
    fn get_blob_answers_by_hash_only_and_returns_the_bytes_and_a_type_never_a_path() {
        let mut h = Host::new();
        let r = h.stash_image(Img::new("image/png", [&[0x89, b'P', b'N', b'G'][..], b"rest"].concat()));
        let got = h.get_blob(&r.sha256).unwrap();
        assert_eq!(got.mime, "image/png");
        assert!(!got.data.contains('/') || got.data.len() > 4, "the reply is the bytes");
        for name in ["/etc/passwd", "../x", "", "ABCDEF", &"g".repeat(64), &"A".repeat(64), &format!("{}/", &r.sha256[..63])] {
            assert_eq!(h.get_blob(name).unwrap_err().code, ErrorCode::BadRequest, "{name:?} is not a blob name");
        }
        assert_eq!(h.get_blob(&"0".repeat(64)).unwrap_err().code, ErrorCode::NotFound);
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
        let send = |key: &str, images| moe_proto::Command::Send { session_id: key.into(), message: "x".into(), priority: None, images, files: vec![], uploads: vec![] };
        let r = h.stash_image(Img::new("image/png", b"hi".to_vec()));
        // The session is resolved first: the image stays in the stash when the send names nobody.
        assert_eq!(h.plan_write(&send("nobody", vec![r.clone()]), None).err().unwrap().code, ErrorCode::NotFound);
        assert_eq!(h.blob_stash.len(), 1);
        assert_eq!(h.plan_write(&moe_proto::Command::Cancel { session_id: "nobody".into() }, None).err().unwrap().code, ErrorCode::NotFound);
        assert_eq!(h.plan_write(&moe_proto::Command::Ping, None).err().unwrap().code, ErrorCode::UnknownCommand);
    }
}
