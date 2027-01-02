//! One chat with one agent: its transcript plus the live connection state.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use moe_acp::{AgentKind, Client};
use moe_core::contract::Contract;
use moe_core::{Level, Transcript, persona};
use serde_json::Value;

/// One prompt waiting its turn to be sent (see [`Session::send_slots`]).
pub struct SendSlot {
    pub id: u64,
    pub ready: Option<(Vec<Value>, bool)>,
}

pub struct Session {
    pub id: u64,
    pub agent: AgentKind,
    pub cwd: PathBuf,
    pub title: String,
    pub t: Transcript,
    /// Where its agent is in the code. Never persisted.
    pub steps: crate::code_at::Steps,
    /// The saved transcript could not be read: `store::save` must never overwrite the real row with an empty one.
    pub transcript_unreadable: bool,
    /// The transcript is read from the database in the background after launch (card #285): until
    /// then `t` is empty and the session is neither saved nor sent to.
    pub transcript_loaded: bool,
    /// A load for this session is in flight.
    pub transcript_loading: bool,
    /// The folder's files are going back (card #1150): what is sent waits, and no agent starts to write over them.
    pub rewinding: bool,
    /// It goes, or went, to another computer, or came and waits (MOE-1610): nothing is sent to it, no agent starts, and it is not changed.
    /// From the table `moves`, never from the session's own row.
    pub moving: Option<crate::moving::Lock>,
    /// It came from another computer: how many messages of the person it had, and what its agent is told with the next one.
    pub arrived: Option<(usize, Arc<str>)>,
    /// Coordinates the live ACP connection. Never persisted.
    pub connection: AgentConnection,
    pub client: Option<Arc<Client>>,
    pub acp_id: Option<String>,
    pub connecting: bool,
    /// A reattach to a held agent is in flight (card #318): nothing may spawn a fresh holder meanwhile.
    pub reattaching: bool,
    /// Group chats (their session ids) whose "@Project" request this session, a project's orchestrator, is answering in its running turn
    /// (card #669). Not stored: it is the "is typing" line of the chat.
    pub handling_chats: Vec<u64>,
    pub running: bool,
    pub turn_started: Option<Instant>,
    /// What its agent says it is doing (the `doing` tool, MOE-1583), until its next turn starts.
    /// shortcut: not saved, so after Moe opens again a turn that went on shows its last step until the agent says it again.
    pub says: Option<moe_proto::Now>,
    /// The next prompt is waiting for the Antigravity model selection to be acknowledged.
    pub applying_model: bool,
    /// Orchestrator follow-ups sent since the user's last own message.
    pub rounds: u32,
    pub level: Level,
    /// Prompts typed before the agent finished connecting.
    pub queue: VecDeque<Vec<Value>>,
    /// Session that spawned this one through the sessions MCP.
    pub parent: Option<u64>,
    /// Git branch at creation (sidebar groups by it), and whether cwd is the repo's main checkout.
    pub branch_name: Option<String>,
    /// Models the agent offers (from session/new).
    /// Shared, as the commands of the transcript are.
    pub models: std::sync::Arc<Vec<ModelOpt>>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// The model/effort changed since the last prompt: send it with the next one.
    pub choice_dirty: bool,
    /// The Moe its agent was started by, when that was another version: what the adapter does is as it was then. Empty: not known.
    pub agent_from: Option<String>,
    pub last_activity: std::time::SystemTime,
    /// The last turn or connection failed.
    pub failed: bool,
    /// How many Views of tests its runs left since Moe opened, and how many of its Views were taken away: a new number is what lists look at.
    pub tests_kept: u32,
    /// The agent died while connecting and Moe already retried once for this prompt.
    pub connect_retried: bool,
    /// File name in the sessions folder.
    pub key: String,
    /// Hidden from the sidebar (Archive).
    pub archived: bool,
    /// Forked: the first message carries the earlier conversation.
    pub fork_context: bool,
    /// Set by a migration: the next message carries `.moe/memory.md` although the chat has history.
    pub inject_memory: bool,
    /// default, acceptEdits, plan, auto or bypassPermissions.
    pub perm_mode: String,
    /// chat, coordinator (a project's orchestrator) or worker (holds a kanban card).
    pub role: String,
    /// The kanban card a worker holds.
    pub card_id: Option<i64>,
    /// A worker's own git worktree.
    pub worktree: Option<PathBuf>,
    /// Last agent output line applied (holder journal sequence), for reattaching.
    pub last_seq: u64,
    /// Messages waiting locally or waiting for the agent to confirm it read them.
    pub queued: Vec<PendingMessage>,
    /// Prompts whose image blocks are still being encoded in the background, in send order:
    /// later prompts wait behind them so the agent sees messages in the order they were written.
    pub send_slots: std::collections::VecDeque<SendSlot>,
    pub next_slot: u64,
    pub queue_collapsed: bool,
    /// Sent ahead of the next user message, not shown in its bubble.
    pub preamble: Option<String>,
    /// Last `last_activity` timestamp for which idle compaction already ran.
    pub idle_compacted_at: Option<std::time::SystemTime>,
    /// When the last idle `/compact` for this activity failed, and how many times it has.
    pub idle_compact_failed_at: Option<std::time::SystemTime>,
    pub idle_compact_failures: u8,
    /// True while a background idle `/compact` turn is running (hides TurnEnd/user-bubble noise).
    pub idle_compacting: bool,
    /// It goes to another agent once this one wrote down what it knows (ADR 0200).
    pub leaving: Option<crate::migrate::Leaving>,
    /// The turn was cut by a plan limit (card #151): it gets "continue" when its agent wakes.
    pub sleep_cut: bool,
    /// Woken from a plan limit with something to send: a big conversation compacts before it (card MOE-1229).
    pub compact_on_wake: bool,
    /// The user (■ or `stop_session`) cancelled the running turn: its end never earns an automatic continue (card #458).
    pub user_stopped: bool,
    /// Optional agent account profile id (ADR 0018); `None` = default CLI directory.
    pub profile_id: Option<String>,
    /// What it may change, when another agent made it (MOE-1522). Read it with [`Session::held`].
    pub contract: Option<Contract>,
    /// True once renamed by the user or migrated, so engine `session_info_update` auto-titles cannot overwrite `title`.
    pub title_locked: bool,
}

#[derive(Clone, Default)]
pub struct AgentConnection(Arc<AgentConnectionState>);

#[derive(Default)]
struct AgentConnectionState {
    generation: AtomicU64,
    holder: Mutex<()>,
}

impl AgentConnection {
    pub fn advance(&self) -> u64 {
        self.0.generation.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn generation(&self) -> u64 {
        self.0.generation.load(Ordering::Relaxed)
    }

    pub fn is_current(&self, generation: u64) -> bool {
        self.generation() == generation
    }

    /// Only background operations may take this lock. A superseded caller must
    /// leave the socket alone even if the lifecycle operation was already queued.
    pub fn with_holder<T>(&self, generation: u64, f: impl FnOnce() -> T) -> Option<T> {
        let _holder = self.0.holder.lock().unwrap();
        self.is_current(generation).then(f)
    }
}

/// Default minimum context tokens before idle compaction arms (matches Claude Code `lss = 200_000`).
pub const IDLE_COMPACT_MIN_TOKENS: u64 = 200_000;
/// Floor for `CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS` (matches Claude Code `wVn = 100_000`).
pub const IDLE_COMPACT_FLOOR_TOKENS: u64 = 100_000;
/// Fraction of the 1h prompt cache TTL at which idle compaction fires (0.9 × 60m = 54m).
pub const IDLE_COMPACT_FRACTION: f64 = 0.9;

pub use moe_proto::IdleCompactState;

pub fn idle_compact_min_tokens() -> u64 {
    std::env::var("CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(IDLE_COMPACT_MIN_TOKENS)
        .max(IDLE_COMPACT_FLOOR_TOKENS)
}

/// Mirrors Claude Code's `autoCompactEnabled` & `idleCompaction` checks (default true).
pub fn idle_compaction_enabled() -> bool {
    let env_off = |k: &str| {
        std::env::var(k).is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
    };
    if env_off("DISABLE_COMPACT") || env_off("DISABLE_AUTO_COMPACT") {
        return false;
    }
    let home = moe_db::home_dir();
    if home.as_os_str().is_empty() {
        return true;
    }
    let Ok(text) = std::fs::read_to_string(home.join(".claude/settings.json")) else {
        return true;
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else { return true };
    v["autoCompactEnabled"].as_bool() != Some(false) && v["idleCompaction"].as_bool() != Some(false)
}

#[derive(Clone)]
pub struct PendingMessage {
    pub id: u64,
    pub text: String,
    pub images: Vec<moe_core::Img>,
    pub files: Vec<moe_core::FileRef>,
    pub system: Option<String>,
    pub steering: bool,
    pub changing: bool,
    pub take_back_failed: bool,
}

impl PendingMessage {
    pub fn new(text: String, images: Vec<moe_core::Img>, system: Option<&str>) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        // Holder processes can outlive the UI and still emit receipts from an earlier launch.
        let id = moe_core::now_ms().saturating_mul(1_000) + NEXT.fetch_add(1, Ordering::Relaxed);
        Self { id, text, images, files: vec![], system: system.map(str::to_string), steering: false, changing: false, take_back_failed: false }
    }

    pub fn with_files(mut self, files: Vec<moe_core::FileRef>) -> Self {
        self.files = files;
        self
    }
}

pub use moe_proto::ModelOpt;

/// Models listed before a session exists; the real list replaces it on connect.
pub fn default_models(agent: AgentKind) -> Vec<ModelOpt> {
    let all = ["low", "medium", "high", "xhigh", "max"].map(String::from).to_vec();
    let m = |id: &str, name: &str, efforts: &[String]| ModelOpt { id: id.into(), name: name.into(), efforts: efforts.to_vec() };
    match agent {
        AgentKind::Claude => vec![m("opus", "Opus", &all), m("claude-fable-5-2", "Fable", &all), m("sonnet", "Sonnet", &all), m("haiku", "Haiku", &[])],
        AgentKind::Codex => vec![m("default", "Codex", &["low", "medium", "high", "xhigh"].map(String::from))],
        AgentKind::Agy => vec![m("default", "Gemini", &[])],
    }
}

/// True when `models` is empty or just the single `"default"` placeholder from `default_models`.
pub fn is_placeholder_models(models: &[ModelOpt]) -> bool {
    models.is_empty() || (models.len() == 1 && models[0].id == "default")
}

/// The models a session may pick: the list its own agent gave, or what is known of the engine while there is only the placeholder.
pub fn models_or(own: &[ModelOpt], of_agent: impl FnOnce() -> Vec<ModelOpt>) -> Vec<ModelOpt> {
    if is_placeholder_models(own) { of_agent() } else { own.to_vec() }
}

/// "Orchestrator's choice" for a worker's model is only valid when the worker runs the same agent as the orchestrator.
pub fn allow_orch_choice_for_worker_model(orch_agent: AgentKind, worker_agent: Option<AgentKind>) -> bool {
    worker_agent == Some(orch_agent)
}

/// Parses Codex's `~/.codex/models_cache.json` (or a `model/list` payload) into `ModelOpt`s.
pub fn parse_codex_models_cache(v: &Value) -> Vec<ModelOpt> {
    let list = v["models"].as_array().or(v["data"].as_array()).cloned().unwrap_or_default();
    list.iter()
        .filter(|m| m["hidden"] != true && m["visibility"].as_str() != Some("hide"))
        .filter_map(|m| {
            let id = m["slug"].as_str().or(m["model"].as_str()).or(m["id"].as_str())?.trim().to_string();
            if id.is_empty() {
                return None;
            }
            let name = m["display_name"].as_str().or(m["displayName"].as_str()).unwrap_or(&id).to_string();
            let efforts: Vec<String> = m["supported_reasoning_levels"]
                .as_array()
                .or(m["supportedReasoningEfforts"].as_array())
                .map_or_default(|a| {
                    a.iter()
                        .filter_map(|e| e["effort"].as_str().or(e["reasoningEffort"].as_str()).or(e.as_str()))
                        .map(str::to_string)
                        .collect()
                });
            Some(ModelOpt { id, name, efforts })
        })
        .collect()
}

/// Reads Codex's local model cache (`~/.codex/models_cache.json`), if present.
pub fn codex_cached_models() -> Vec<ModelOpt> {
    let home = moe_db::home_dir();
    if home.as_os_str().is_empty() {
        return vec![];
    }
    let Ok(bytes) = std::fs::read(home.join(".codex/models_cache.json")) else { return vec![] };
    let Ok(v) = serde_json::from_slice::<Value>(&bytes) else { return vec![] };
    parse_codex_models_cache(&v)
}

/// Parses `agy models` stdout (`<id>\t<display name>` per line).
pub fn parse_agy_models_output(stdout: &str) -> Vec<ModelOpt> {
    stdout
        .lines()
        .filter_map(|line| {
            let (id, name) = line.split_once('\t')?;
            let (id, name) = (id.trim(), name.trim());
            (!id.is_empty() && !name.is_empty()).then(|| ModelOpt { id: id.to_string(), name: name.to_string(), efforts: vec![] })
        })
        .collect()
}

/// Queries `agy models` to discover the user's available Antigravity models.
pub fn discover_agy_models() -> Vec<ModelOpt> {
    let Some(bin) = moe_acp::which("agy") else { return vec![] };
    // `agy models` can hang (no network, not logged in, a starved machine): bound it, or the startup discovery
    // (and every headless test that builds a `Moe`) waits for ever.
    let Ok(mut child) = std::process::Command::new(bin).arg("models").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn() else { return vec![] };
    let Some(stdout) = child.stdout.take() else { return vec![] };
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::Builder::new().name("moe-agy-models".into()).spawn(move || {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut { stdout }, &mut text);
        let _ = tx.send(text);
    });
    if reader.is_err() {
        let _ = child.kill();
        return vec![];
    }
    let Ok(text) = rx.recv_timeout(std::time::Duration::from_secs(15)) else {
        tracing::warn!("agy models did not answer in 15 s; killed");
        let _ = child.kill();
        let _ = child.wait();
        return vec![];
    };
    if !child.wait().is_ok_and(|s| s.success()) {
        return vec![];
    }
    parse_agy_models_output(&text)
}

/// ACP-like `models` from a session/new result.
pub fn parse_models(v: &Value) -> (Vec<ModelOpt>, Option<String>) {
    let list = v["models"]["availableModels"].as_array().cloned().unwrap_or_default();
    let models = list
        .iter()
        .map(|m| ModelOpt {
            id: m["modelId"].as_str().unwrap_or_default().to_string(),
            name: m["name"].as_str().or(m["modelId"].as_str()).unwrap_or_default().to_string(),
            efforts: m["efforts"].as_array().map_or_default(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()),
        })
        .filter(|m| !m.id.is_empty())
        .collect();
    (models, v["models"]["currentModelId"].as_str().map(str::to_string))
}

/// Current branch of a folder, if it is a git checkout.
pub fn git_branch(dir: &std::path::Path) -> Option<String> {
    // symbolic-ref also works in a repo with no commits yet (rev-parse fails there).
    let out = std::process::Command::new("git").args(["symbolic-ref", "--short", "HEAD"]).current_dir(dir).output().ok()?;
    let b = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() && !b.is_empty() {
        return Some(b);
    }
    if let Some(b) = crate::orchestra::hold::checked_out(dir) {
        return Some(b);
    }
    let out = std::process::Command::new("git").args(["rev-parse", "--short", "HEAD"]).current_dir(dir).output().ok()?;
    let b = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !b.is_empty()).then_some(b)
}

/// "<1m", "18m", "11h", "3d" since `t` (avoids ticking seconds like a running timer).
pub fn ago(t: std::time::SystemTime) -> String {
    moe_core::text::elapsed(t.elapsed().map_or(0, |d| d.as_secs()))
}

impl Session {
    /// A press on the band the agent drew, sent back to its engine. False when no agent runs.
    pub fn press_agent_band(&self, plugin: &str, handle: u64) -> bool {
        let (Some(c), Some(a)) = (&self.client, &self.acp_id) else { return false };
        tracing::info!(plugin, handle, "agent band press");
        c.notify("_moe/ui_press", serde_json::json!({"sessionId": a, "plugin": plugin, "handle": handle}));
        true
    }

    pub fn new(id: u64, agent: AgentKind, cwd: PathBuf, level: Level) -> Self {
        Session {
            id,
            agent,
            cwd,
            title: String::new(),
            t: Transcript::default(),
            steps: crate::code_at::Steps::default(),
            transcript_unreadable: false,
            transcript_loaded: true,
            transcript_loading: false,
            rewinding: false,
            moving: None,
            arrived: None,
            connection: AgentConnection::default(),
            client: None,
            acp_id: None,
            connecting: false,
            reattaching: false,
            handling_chats: Vec::new(),
            running: false,
            turn_started: None,
            says: None,
            applying_model: false,
            rounds: 0,
            level,
            queue: VecDeque::new(),
            parent: None,
            branch_name: None,
            models: default_models(agent).into(),
            model: None,
            effort: None,
            choice_dirty: false,
            agent_from: None,
            last_activity: std::time::SystemTime::now(),
            failed: false,
            tests_kept: 0,
            connect_retried: false,
            key: crate::store::new_key(),
            archived: false,
            fork_context: false,
            inject_memory: false,
            perm_mode: "default".into(),
            role: "chat".into(),
            card_id: None,
            worktree: None,
            last_seq: 0,
            preamble: None,
            idle_compacted_at: None,
            idle_compact_failed_at: None,
            idle_compact_failures: 0,
            idle_compacting: false,
            leaving: None,
            sleep_cut: false,
            compact_on_wake: false,
            user_stopped: false,
            queued: vec![],
            send_slots: std::collections::VecDeque::new(),
            next_slot: 0,
            queue_collapsed: false,
            profile_id: None,
            contract: None,
            title_locked: false,
        }
    }

    /// A read-only copy for the shell's snapshot (card #502, ADR 0055): everything a screen reads, none of the
    /// live connection state (the generation lock, send slots). The transcript's items are shared blocks, so
    /// this copies pointers, not the conversation (ADR 0060).
    pub fn read_copy(&self) -> Session {
        Session {
            id: self.id,
            agent: self.agent,
            cwd: self.cwd.clone(),
            title: self.title.clone(),
            t: self.t.clone(),
            steps: crate::code_at::Steps::default(),
            transcript_unreadable: self.transcript_unreadable,
            transcript_loaded: self.transcript_loaded,
            transcript_loading: self.transcript_loading,
            rewinding: self.rewinding,
            moving: self.moving,
            arrived: self.arrived.clone(),
            connection: AgentConnection::default(),
            client: self.client.clone(),
            acp_id: self.acp_id.clone(),
            connecting: self.connecting,
            reattaching: self.reattaching,
            handling_chats: self.handling_chats.clone(),
            running: self.running,
            turn_started: self.turn_started,
            says: self.says.clone(),
            applying_model: self.applying_model,
            rounds: self.rounds,
            level: self.level,
            queue: self.queue.clone(),
            parent: self.parent,
            branch_name: self.branch_name.clone(),
            models: self.models.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
            choice_dirty: self.choice_dirty,
            agent_from: self.agent_from.clone(),
            last_activity: self.last_activity,
            failed: self.failed,
            tests_kept: self.tests_kept,
            connect_retried: self.connect_retried,
            key: self.key.clone(),
            archived: self.archived,
            fork_context: self.fork_context,
            inject_memory: self.inject_memory,
            perm_mode: self.perm_mode.clone(),
            role: self.role.clone(),
            card_id: self.card_id,
            worktree: self.worktree.clone(),
            last_seq: self.last_seq,
            queued: self.queued.clone(),
            send_slots: std::collections::VecDeque::new(),
            next_slot: 0,
            queue_collapsed: self.queue_collapsed,
            preamble: self.preamble.clone(),
            idle_compacted_at: self.idle_compacted_at,
            idle_compact_failed_at: self.idle_compact_failed_at,
            idle_compact_failures: self.idle_compact_failures,
            idle_compacting: self.idle_compacting,
            leaving: self.leaving.clone(),
            sleep_cut: self.sleep_cut,
            compact_on_wake: self.compact_on_wake,
            user_stopped: self.user_stopped,
            profile_id: self.profile_id.clone(),
            contract: self.contract.clone(),
            title_locked: self.title_locked,
        }
    }

    /// What it may change; `None` is as the person's own. A helper always has one: with nothing said it changes no file.
    pub fn held(&self) -> Option<Contract> {
        self.contract.clone().or_else(|| matches!(self.role.as_str(), moe_core::HELPER | moe_core::MEMBER).then(Contract::default))
    }

    /// Reserves the next place in the send order for a prompt that is still being encoded.
    pub fn reserve_slot(&mut self) -> u64 {
        self.next_slot += 1;
        self.send_slots.push_back(SendSlot { id: self.next_slot, ready: None });
        self.next_slot
    }

    /// Fills a reserved slot (None if it is gone) and returns the prompts now free to go, in order.
    pub fn fill_slot(&mut self, id: u64, blocks: Vec<Value>, first: bool) -> Vec<(Vec<Value>, bool)> {
        if let Some(slot) = self.send_slots.iter_mut().find(|x| x.id == id) {
            slot.ready = Some((blocks, first));
        }
        let mut out = vec![];
        while let Some(SendSlot { ready: Some(_), .. }) = self.send_slots.front() {
            out.extend(self.send_slots.pop_front().and_then(|x| x.ready));
        }
        out
    }

    /// The one "stop the agent and drop its client": kills the agent (through the connection's
    /// generation lock, ADR 0031/0033) and clears every flag that says it is alive or busy.
    /// Callers add their own extras after it (archived, migration resets, ...). It never touches
    /// `connection.advance()`: only a handoff retires the generation.
    pub fn halt_agent(&mut self) {
        self.agent_from = None;
        stop_agent(self);
        self.reset_agent_link();
        self.turn_started = None;
        self.leaving = None;
    }

    /// Ends a session for good: the agent halted and the session archived (MCP `stop_session`
    /// with `end`, switching an orchestrator off).
    pub fn halt_and_archive(&mut self) {
        self.halt_agent();
        self.archived = true;
    }

    /// A preemption's pause (card #737): the agent halted, the session kept (not archived), so the next message resumes it with its conversation.
    pub fn pause(&mut self) {
        self.halt_agent();
        self.archived = false;
    }

    /// The agent never ran: the engine may still change without a migration.
    pub fn unstarted(&self) -> bool {
        self.client.is_none() && self.acp_id.is_none() && !self.running && self.t.usage.turns == 0
    }

    /// Drops the agent link after a stop, rewind, migration or exit: nothing is in flight any more,
    /// including a reattach (a stuck `reattaching` would block every later connect, card #318).
    pub fn reset_agent_link(&mut self) {
        self.client = None;
        self.acp_id = None;
        self.running = false;
        self.connecting = false;
        self.reattaching = false;
    }

    /// Whether `send_queued` must hold the queue back: no transcript yet, a turn / connect / reattach in flight, or a steer pending.
    pub fn flush_blocked(&self) -> bool {
        !self.can_send() || self.turn_active() || self.queued.iter().any(|m| m.steering)
    }

    /// The context the agent carries, as last reported.
    pub(crate) fn context_tokens(&self) -> u64 {
        self.t.context.as_ref().map(|c| c.total).filter(|&t| t > 0).unwrap_or(self.t.usage.ctx_used)
    }

    /// Whether waking from a plan limit is worth a `/compact` first: the prompt cache is cold by then, so every later call of a big
    /// conversation is cheaper after it. Without an agent session there is no history to compact.
    pub fn wake_compact_due(&self) -> bool {
        self.agent == AgentKind::Claude && self.acp_id.is_some() && self.context_tokens() >= IDLE_COMPACT_FLOOR_TOKENS
    }

    pub fn buffer_prompt(&mut self, blocks: Vec<Value>, first: bool) {
        if first {
            self.queue.push_front(blocks);
        } else {
            self.queue.push_back(blocks);
        }
    }

    pub fn idle_compact_state(&self, enabled: bool, limits: Option<&crate::limits::PlanLimits>, now: std::time::SystemTime) -> IdleCompactState {
        self.idle_compact_state_near(enabled, limits.is_some_and(crate::limits::PlanLimits::near_limit), now)
    }

    /// [`Self::idle_compact_state`] with the plan-limit check already answered (what a screen asks through `SessionRead`).
    pub fn idle_compact_state_near(&self, enabled: bool, near_limit: bool, now: std::time::SystemTime) -> IdleCompactState {
        if self.agent != AgentKind::Claude {
            return IdleCompactState::Inactive;
        }
        if self.idle_compacting {
            return IdleCompactState::Running;
        }
        if !enabled {
            return IdleCompactState::Disabled;
        }
        let used = self.context_tokens();
        if idle_compact_done(self.idle_compacted_at, self.last_activity, self.idle_compact_failed_at, self.idle_compact_failures, now) {
            return IdleCompactState::Done;
        }
        if self.client.is_none() && used == 0 {
            return IdleCompactState::Inactive;
        }
        let min_tokens = idle_compact_min_tokens();
        if used < min_tokens {
            return if used > 0 || self.t.usage.turns > 0 { IdleCompactState::BelowThreshold { min_tokens } } else { IdleCompactState::Inactive };
        }
        let has_pending_perm = self.t.items.iter().any(|it| matches!(it, moe_core::Item::Permission(p) if p.answer.is_none()));
        if self.client.is_none() || self.working() || self.t.tasks_running() || !self.queued.is_empty() || has_pending_perm {
            return IdleCompactState::Inactive;
        }
        if near_limit {
            return IdleCompactState::NearLimit;
        }
        // Only schedule when a 1h prompt cache is confirmed warm on this live process (matches Claude Code).
        match idle_compact_schedule(self.t.cache_ttl_secs, self.last_activity, now) {
            Some(at) => IdleCompactState::Scheduled(at),
            None => IdleCompactState::Inactive,
        }
    }
}

/// Wait after a failed idle `/compact` before its single retry.
pub const IDLE_COMPACT_RETRY_BACKOFF: std::time::Duration = std::time::Duration::from_mins(10);

/// Whether idle compaction already ran for this activity. A failed run is retried once, after
/// `IDLE_COMPACT_RETRY_BACKOFF`; a success, or a second failure, is final until new activity.
pub fn idle_compact_done(
    compacted_at: Option<std::time::SystemTime>,
    last_activity: std::time::SystemTime,
    failed_at: Option<std::time::SystemTime>,
    failures: u8,
    now: std::time::SystemTime,
) -> bool {
    if compacted_at != Some(last_activity) {
        return false;
    }
    match failed_at {
        Some(f) if failures == 1 => now.duration_since(f).is_ok_and(|d| d < IDLE_COMPACT_RETRY_BACKOFF),
        _ => true,
    }
}

/// Computes the idle-compaction fire time (90% of a 1h prompt cache TTL = 54 min after activity),
/// returning `None` if TTL is not 1h or the cache has already expired.
pub fn idle_compact_schedule(cache_ttl_secs: Option<u64>, last_activity: std::time::SystemTime, now: std::time::SystemTime) -> Option<std::time::SystemTime> {
    let ttl = cache_ttl_secs.filter(|&t| t >= 3600)?;
    let expires_at = last_activity + std::time::Duration::from_secs(ttl);
    if now >= expires_at {
        return None;
    }
    let fire_secs = ((ttl as f64) * IDLE_COMPACT_FRACTION).round() as u64;
    Some(last_activity + std::time::Duration::from_secs(fire_secs))
}

impl Session {

    /// True when Moe owns this session's title and engine auto-titles (`session_info_update`)
    /// must not override it (coordinators, workers, reviewers, side sessions, child tasks,
    /// user-renamed sessions, and migrated sessions).
    pub fn keeps_own_title(&self) -> bool {
        self.title_locked
            || self.role != "chat"
            || self.card_id.is_some()
            || self.parent.is_some()
            || persona::named(&self.title).is_some()
            || self.t.items.iter().any(|it| matches!(it, moe_core::Item::Migrated { .. }))
    }

    /// What a conversation with a person's name is about goes after the name: its first message, then what its engine calls it. One the
    /// user renamed stays.
    pub fn is_about(&mut self, what: &str) {
        let mine = self.role == "chat" && self.parent.is_none() && !self.title_locked && !what.is_empty();
        if let Some(name) = persona::named(&self.title).filter(|_| mine) {
            self.title = format!("{name} · {what}");
        }
    }

    pub fn display_title(&self) -> &str {
        if self.keeps_own_title() && !self.title.is_empty() {
            return &self.title;
        }
        self.t.title.as_deref().filter(|s| !s.is_empty()).unwrap_or(&self.title)
    }

    /// True once the session has real conversation/activity (not a freshly opened or cleared empty shell).
    pub fn has_activity(&self) -> bool {
        self.working()
            || self.t.items.iter().any(|it| !matches!(it, moe_core::Item::User { system: Some(_), .. }))
    }

    pub fn accept_steer(&mut self, id: u64) {
        if let Some(i) = self.queued.iter().position(|m| m.id == id && m.steering) {
            let message = self.queued.remove(i);
            self.t.items.push(moe_core::Item::User {
                text: message.text,
                images: message.images,
                files: message.files,
                at: moe_db::now() as u64,
                system: message.system,
            });
        }
    }

    /// A prompt is in flight: the turn is running or the agent is still connecting.
    pub fn turn_active(&self) -> bool {
        self.running || self.connecting || self.reattaching
    }

    /// The UI's "is this session working?": a turn in flight, or the agent woken by a background task.
    pub fn working(&self) -> bool {
        self.turn_active() || self.t.awake.is_some()
    }

    pub fn status(&self) -> &'static str {
        if self.connecting {
            "connecting"
        } else if self.running {
            "running"
        } else if self.client.is_some() {
            "idle"
        } else {
            "closed"
        }
    }

    pub fn folder(&self) -> String {
        self.cwd.file_name().map_or_else(|| self.cwd.display().to_string(), |n| n.to_string_lossy().into_owned())
    }

    /// `repo:branch` for plugins like Backboard, when the folder is a git checkout.
    pub fn branch(&self) -> Option<String> {
        self.branch_name.as_ref().map(|b| format!("{}:{b}", self.folder()))
    }
}

impl moe_proto::SessionRead for Session {
    fn id(&self) -> u64 {
        self.id
    }
    fn key(&self) -> &str {
        &self.key
    }
    fn cwd(&self) -> &std::path::Path {
        &self.cwd
    }
    fn folder(&self) -> String {
        Session::folder(self)
    }
    fn role(&self) -> &str {
        &self.role
    }
    fn archived(&self) -> bool {
        self.archived
    }
    fn card_id(&self) -> Option<i64> {
        self.card_id
    }
    fn parent(&self) -> Option<u64> {
        self.parent
    }
    fn display_title(&self) -> &str {
        Session::display_title(self)
    }
    fn title(&self) -> &str {
        &self.title
    }
    fn running(&self) -> bool {
        self.running
    }
    fn connecting(&self) -> bool {
        self.connecting
    }
    fn turn_active(&self) -> bool {
        Session::turn_active(self)
    }
    fn working(&self) -> bool {
        Session::working(self)
    }
    fn handling_chats(&self) -> &[u64] {
        &self.handling_chats
    }
    fn has_activity(&self) -> bool {
        Session::has_activity(self)
    }
    fn failed(&self) -> bool {
        self.failed
    }
    fn transcript_loaded(&self) -> bool {
        self.transcript_loaded
    }
    fn sleep_cut(&self) -> bool {
        self.sleep_cut
    }
    fn can_send(&self) -> bool {
        Session::can_send(self)
    }
    fn transcript_loading(&self) -> bool {
        self.transcript_loading
    }
    fn transcript(&self) -> &Transcript {
        &self.t
    }
    fn agent_code(&self) -> &'static str {
        self.agent.code()
    }
    fn agent_name(&self) -> &'static str {
        self.agent.name()
    }
    fn last_activity(&self) -> std::time::SystemTime {
        self.last_activity
    }
    fn turn_started(&self) -> Option<Instant> {
        self.turn_started
    }
    fn queue_collapsed(&self) -> bool {
        self.queue_collapsed
    }
    fn branch_name(&self) -> Option<&str> {
        self.branch_name.as_deref()
    }
    fn worktree(&self) -> Option<&std::path::Path> {
        self.worktree.as_deref()
    }
    fn profile_id(&self) -> Option<&str> {
        self.profile_id.as_deref()
    }
    fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }
    fn effort(&self) -> Option<&str> {
        self.effort.as_deref()
    }
    fn perm_mode(&self) -> &str {
        &self.perm_mode
    }
    fn models(&self) -> &[moe_proto::ModelOpt] {
        &self.models
    }
    fn engine_locked(&self) -> bool {
        self.client.is_some() || self.acp_id.is_some() || self.running || self.t.usage.turns > 0
    }
    fn idle_compact_state(&self, enabled: bool, near_limit: bool, now: std::time::SystemTime) -> moe_proto::IdleCompactState {
        self.idle_compact_state_near(enabled, near_limit, now)
    }
    fn has_unsent(&self) -> bool {
        !self.queued.is_empty() || !self.queue.is_empty()
    }

    fn queued(&self) -> Box<dyn Iterator<Item = moe_proto::QueuedRead<'_>> + '_> {
        Box::new(self.queued.iter().map(|m| moe_proto::QueuedRead { id: m.id, text: &m.text, images: &m.images, files: &m.files, system: m.system.as_deref(), steering: m.steering, changing: m.changing }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Card #294: every old stop copy cleared a subset of these; `halt_agent` clears all of them
    /// and leaves what callers add themselves (archived, the transcript, the queue) alone.
    #[test]
    fn halt_agent_clears_every_alive_and_busy_flag_and_nothing_else() {
        let mut s = Session::new(1, AgentKind::Claude, ".".into(), Level::Off);
        s.acp_id = Some("acp".into());
        s.running = true;
        s.connecting = true;
        s.reattaching = true;
        s.turn_started = Some(std::time::Instant::now());
        s.queued.push(PendingMessage::new("keep me".into(), vec![], None));
        let generation = s.connection.generation();
        s.halt_agent();
        assert!(s.client.is_none() && s.acp_id.is_none());
        assert!(!s.running && !s.connecting && !s.reattaching);
        assert!(s.turn_started.is_none());
        assert!(!s.archived, "archiving is the caller's extra");
        assert_eq!(s.queued.len(), 1, "queued messages survive a stop");
        assert_eq!(s.connection.generation(), generation, "only a handoff advances the generation (ADR 0031)");
    }

    /// A session in the state each old stop copy met: alive, mid-turn, connecting.
    fn busy() -> Session {
        let mut s = Session::new(1, AgentKind::Claude, ".".into(), Level::Off);
        s.acp_id = Some("acp".into());
        s.running = true;
        s.connecting = true;
        s.turn_started = Some(std::time::Instant::now());
        s
    }

    fn assert_halted(s: &Session) {
        assert!(s.client.is_none() && s.acp_id.is_none() && !s.running && !s.connecting && !s.reattaching && s.turn_started.is_none());
    }

    /// Rewind and /clear keep their own extras after the halt: the transcript edit and queue reset.
    #[test]
    fn rewind_and_clear_keep_their_extras_after_halt_agent() {
        let mut s = busy();
        s.t.resume = Some("r".into());
        s.halt_agent();
        s.t.resume = None; // perform_rewind
        s.t.items.clear();
        assert_halted(&s);
        assert!(s.t.resume.is_none() && !s.archived);
        let mut c = busy();
        c.queued.push(PendingMessage::new("x".into(), vec![], None));
        c.halt_agent();
        c.queue.clear(); // clear_session
        c.queued.clear();
        assert_halted(&c);
        assert!(c.queued.is_empty());
    }

    /// Task Manager stop, idle-TTL stop, finished-agent stop and `stop_fenced_worker` are the bare halt:
    /// not archived, the conversation and queued messages kept (the next message resumes it).
    #[test]
    fn plain_stops_keep_the_session_unarchived_with_its_queue() {
        let mut s = busy();
        s.queued.push(PendingMessage::new("later".into(), vec![], None));
        s.t.push_user("hello".into(), vec![]);
        s.halt_agent();
        assert_halted(&s);
        assert!(!s.archived);
        assert_eq!((s.queued.len(), s.t.items.len()), (1, 1));
    }

    /// MCP `stop_session` (end) and `stop_orchestrator` add `archived = true` and nothing else.
    #[test]
    fn ending_a_session_halts_and_archives_it() {
        let mut s = busy();
        s.queued.push(PendingMessage::new("later".into(), vec![], None));
        s.halt_and_archive();
        assert_halted(&s);
        assert!(s.archived);
        assert_eq!(s.queued.len(), 1);
    }

    #[test]
    fn steer_receipts_match_by_id_and_preserve_attachments() {
        let mut s = Session::new(1, AgentKind::Claude, ".".into(), Level::Off);
        let a = PendingMessage::new("same text".into(), vec![], None);
        let mut b = PendingMessage::new("same text".into(), vec![moe_core::Img::new("image/png", vec![1, 2, 3])], None);
        b.steering = true;
        let id = b.id;
        s.queued.extend([a, b]);

        s.accept_steer(id);
        s.accept_steer(id);
        assert_eq!(s.queued.len(), 1);
        assert!(matches!(&s.t.items.to_vec()[..], [moe_core::Item::User { images, .. }] if images.len() == 1));
    }

    #[test]
    fn idle_compact_retry_after_failure_is_single_and_backed_off() {
        let t0 = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000);
        let m = |n: u64| std::time::Duration::from_secs(60 * n);
        // Never ran for this activity.
        assert!(!idle_compact_done(None, t0, None, 0, t0));
        // Success: not retried.
        assert!(idle_compact_done(Some(t0), t0, None, 0, t0 + m(500)));
        // One failure: waits out the backoff, then retries.
        let f = t0 + m(60);
        assert!(idle_compact_done(Some(t0), t0, Some(f), 1, f + m(1)), "no tight loop");
        assert!(idle_compact_done(Some(t0), t0, Some(f), 1, f + m(9)));
        assert!(!idle_compact_done(Some(t0), t0, Some(f), 1, f + m(10)));
        // The retry failed too: final until new activity.
        assert!(idle_compact_done(Some(t0), t0, Some(f + m(10)), 2, f + m(500)));
        // New activity: runs again.
        assert!(!idle_compact_done(Some(t0), t0 + m(1), Some(f), 1, f));
    }

    #[test]
    fn idle_compact_schedule_fires_at_90_pct_of_1h_cache() {
        let t0 = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        // 5m cache never schedules idle compaction.
        assert_eq!(idle_compact_schedule(Some(300), t0, t0 + std::time::Duration::from_secs(60)), None);
        assert_eq!(idle_compact_schedule(None, t0, t0 + std::time::Duration::from_secs(60)), None);
        // 1h cache schedules at 54m (3240s) while still warm.
        let at = idle_compact_schedule(Some(3600), t0, t0 + std::time::Duration::from_secs(600)).unwrap();
        assert_eq!(at, t0 + std::time::Duration::from_mins(54));
        // Past cache expiry (60m), returns None (cache lapsed).
        assert_eq!(idle_compact_schedule(Some(3600), t0, t0 + std::time::Duration::from_secs(3600)), None);
    }

    #[test]
    fn working_and_turn_active_truth_table() {
        let mut s = Session::new(1, AgentKind::Claude, ".".into(), Level::Off);
        let check = |s: &Session, turn: bool, working: bool| assert_eq!((s.turn_active(), s.working()), (turn, working));
        check(&s, false, false);
        s.running = true;
        check(&s, true, true);
        s.running = false;
        s.connecting = true;
        check(&s, true, true);
        s.connecting = false;
        s.t.awake = Some(1);
        check(&s, false, true); // woken by a background task: working, but no prompt in flight
        // The side panel's "thinking" indicator reads turn_active through the trait: it must not show for a background wake.
        assert!(!moe_proto::SessionRead::turn_active(&s) && moe_proto::SessionRead::working(&s));
        s.running = true;
        check(&s, true, true);
    }

    #[test]
    fn idle_compact_state_tracks_threshold_and_disabled() {
        let mut s = Session::new(1, AgentKind::Claude, ".".into(), Level::Off);
        let now = std::time::SystemTime::now();
        s.t.usage.ctx_used = 18_500;
        assert_eq!(s.idle_compact_state(false, None, now), IdleCompactState::Disabled);
        assert_eq!(
            s.idle_compact_state(true, None, now),
            IdleCompactState::BelowThreshold { min_tokens: idle_compact_min_tokens() }
        );
        s.idle_compacting = true;
        assert_eq!(s.idle_compact_state(true, None, now), IdleCompactState::Running);
    }

    #[test]
    fn parses_codex_cache_and_agy_models_and_guards_orch_choice() {
        let codex = serde_json::json!({
            "models": [
                {"slug": "gpt-6.2-sol", "display_name": "GPT-6.2-Sol", "visibility": "list", "supported_reasoning_levels": [{"effort": "low"}, {"effort": "high"}]},
                {"slug": "gpt-hidden", "display_name": "Hidden", "visibility": "hide"},
                {"id": "gpt-legacy", "displayName": "Legacy", "hidden": true}
            ]
        });
        let cm = parse_codex_models_cache(&codex);
        assert_eq!(cm.len(), 1);
        assert_eq!(cm[0].id, "gpt-6.2-sol");
        assert_eq!(cm[0].name, "GPT-6.2-Sol");
        assert_eq!(cm[0].efforts, vec!["low", "high"]);

        let agy = parse_agy_models_output("Fetching available models...\ngemini-4-neon-high\tGemini 4 Neon (High)\ngemini-4-carbon-medium\tGemini 4 Carbon (Medium)\n");
        assert_eq!(agy.len(), 2);
        assert_eq!(agy[0].id, "gemini-4-neon-high");
        assert_eq!(agy[0].name, "Gemini 4 Neon (High)");

        assert!(is_placeholder_models(&default_models(AgentKind::Codex)));
        assert!(is_placeholder_models(&default_models(AgentKind::Agy)));
        assert!(!is_placeholder_models(&default_models(AgentKind::Claude)));
        assert!(!is_placeholder_models(&cm));

        assert!(allow_orch_choice_for_worker_model(AgentKind::Claude, Some(AgentKind::Claude)));
        assert!(!allow_orch_choice_for_worker_model(AgentKind::Claude, Some(AgentKind::Codex)));
        assert!(!allow_orch_choice_for_worker_model(AgentKind::Claude, Some(AgentKind::Agy)));
        assert!(!allow_orch_choice_for_worker_model(AgentKind::Claude, None));
    }

    #[test]
    fn engine_auto_title_does_not_overwrite_protected_sessions() {
        let mut coord = Session::new(1, AgentKind::Agy, PathBuf::from("/p"), Level::Off);
        coord.role = "coordinator".into();
        coord.title = "Orquestrador".into();
        coord.t.title = Some("Ready. Acknowledging migration to Antigravity...".into());
        assert_eq!(coord.display_title(), "Orquestrador");

        let mut worker = Session::new(2, AgentKind::Agy, PathBuf::from("/p"), Level::Off);
        worker.role = "worker".into();
        worker.card_id = Some(162);
        worker.title = "#162 Spike: FigCraft".into();
        worker.t.title = Some("FigCraft Native Rendering Spike".into());
        assert_eq!(worker.display_title(), "#162 Spike: FigCraft");

        let mut child = Session::new(3, AgentKind::Agy, PathBuf::from("/p"), Level::Off);
        child.parent = Some(1);
        child.title = "Knot embed".into();
        child.t.title = Some("Session Migration And Context Absorption".into());
        assert_eq!(child.display_title(), "Knot embed");

        let mut migrated = Session::new(4, AgentKind::Agy, PathBuf::from("/p"), Level::Off);
        migrated.title = "Debug login".into();
        migrated.t.items.push(moe_core::Item::Migrated { from: "Codex".into(), to: "Antigravity".into(), left: None });
        migrated.t.title = Some("Ready. Acknowledging migration".into());
        assert_eq!(migrated.display_title(), "Debug login");

        let mut renamed = Session::new(5, AgentKind::Agy, PathBuf::from("/p"), Level::Off);
        renamed.title = "Custom name".into();
        renamed.title_locked = true;
        renamed.t.title = Some("Agent generated title".into());
        assert_eq!(renamed.display_title(), "Custom name");

        // Fresh normal chat session still accepts engine-generated summary titles.
        let mut chat = Session::new(6, AgentKind::Agy, PathBuf::from("/p"), Level::Off);
        chat.title = "oi, investiga esse bug aqui pra mim".into();
        chat.t.title = Some("Investigate Login Bug".into());
        assert_eq!(chat.display_title(), "Investigate Login Bug");
    }
}

#[cfg(test)]
mod send_slot_tests {
    use super::*;

    fn b(n: u64) -> Vec<Value> {
        vec![serde_json::json!(n)]
    }

    #[test]
    fn prompts_leave_in_reserved_order_even_when_filled_late() {
        let mut s = Session::new(1, AgentKind::Claude, ".".into(), Level::Off);
        let (a, c) = (s.reserve_slot(), s.reserve_slot());
        assert!(s.fill_slot(c, b(2), false).is_empty(), "the later one waits for the earlier");
        let out = s.fill_slot(a, b(1), false);
        assert_eq!(out.iter().map(|(v, _)| v[0].as_u64().unwrap()).collect::<Vec<_>>(), [1, 2]);
        assert!(s.send_slots.is_empty());
    }
}

impl Session {
    /// Whether a message may go to the agent now.
    pub fn can_send(&self) -> bool {
        self.transcript_loaded && !self.rewinding && self.moving.is_none()
    }

    /// Puts a loaded transcript in. A transcript that could not be parsed is backed up, and the
    /// session carries on empty (never saved over the row if even the backup failed). True when a
    /// parsed transcript was put in.
    pub fn apply_transcript(&mut self, loaded: Result<moe_core::Transcript, (String, String)>) -> bool {
        self.transcript_loading = false;
        if self.transcript_loaded {
            return false;
        }
        let ok = loaded.is_ok();
        match loaded {
            Ok(t) => self.t = t,
            Err((error, raw)) => {
                if !crate::store::back_up_unreadable(&self.key, &error, &raw) {
                    self.transcript_unreadable = true;
                }
            }
        }
        self.transcript_loaded = true;
        ok
    }
}

/// Stops the session's agent: the live client, or the holder when the agent runs detached.
pub fn stop_agent(s: &Session) {
    match &s.client {
        Some(c) => c.terminate(),
        None if s.connecting || s.acp_id.is_some() || moe_acp::hold::alive(&s.key) => {
            let key = s.key.clone();
            let connection = s.connection.clone();
            let generation = connection.generation();
            std::thread::Builder::new().name("moe-holder-kill".into()).spawn(move || {
                connection.with_holder(generation, || moe_acp::hold::kill(&key));
            }).expect("thread spawn");
        }
        None => {}
    }
    tracing::info!(key = %s.key, "agent stopped");
}
