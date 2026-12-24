//! What the screens read about sessions (card #460, ADR 0055 follow-up 1).
//!
//! The views used to reach into `host.sessions` and the host's `Session`. They now read through these two traits, so
//! the thing behind them can change without touching a view: today the host's own sessions, later (card #462) the
//! `SessionMirror` fed by events. Nothing here names a host type, a gpui type or an I/O type, so it builds for wasm32.
//!
//! Reads borrow: `transcript()` hands back the transcript itself, never a copy, and the numeric id / stable key
//! mapping lives in the implementor (`get` takes the id, `by_key` the key).

use std::path::Path;
use std::time::{Instant, SystemTime};

use moe_core::{Img, Transcript};
use serde::{Deserialize, Serialize};

/// A model the agent offers, with the efforts it takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelOpt {
    pub id: String,
    pub name: String,
    pub efforts: Vec<String>,
}

/// Where a Claude session stands on compacting its context while idle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleCompactState {
    /// Armed: will run `/compact` at `SystemTime` (before the 1h prompt cache expires).
    Scheduled(SystemTime),
    /// Currently running idle compaction.
    Running,
    /// Enabled for this Claude session; will arm once context reaches `min_tokens`.
    BelowThreshold { min_tokens: u64 },
    /// Paused because Claude's 5h or 7d usage limit is >= 90%.
    NearLimit,
    /// Already compacted while idle since the last user turn.
    Done,
    /// Explicitly disabled in `~/.claude/settings.json` or env.
    Disabled,
    /// Not applicable (non-Claude, 5m cache, busy, or cache already expired).
    Inactive,
}

/// A prompt typed while the agent was busy, waiting its turn.
pub struct QueuedRead<'a> {
    pub id: u64,
    pub text: &'a str,
    pub images: &'a [Img],
    pub files: &'a [moe_core::FileRef],
    /// Set for notices Moe wrote itself; those are not shown as the user's bubble.
    pub system: Option<&'a str>,
    pub steering: bool,
    /// An edit or a send-now is already in flight for it.
    pub changing: bool,
}

/// One session as a screen sees it.
pub trait SessionRead {
    /// The per-launch numeric id the views key their state by.
    fn id(&self) -> u64;
    /// The stable key (`SessionInfo::session_id`).
    fn key(&self) -> &str;
    fn cwd(&self) -> &Path;
    /// The last folder name of `cwd`.
    fn folder(&self) -> String;
    /// `chat`, `coordinator`, `worker` or `side`.
    fn role(&self) -> &str;
    fn archived(&self) -> bool;
    fn card_id(&self) -> Option<i64>;
    /// The numeric id of the session that started this one.
    fn parent(&self) -> Option<u64>;
    fn display_title(&self) -> &str;
    /// The title as stored, before the transcript's own title is considered (`display_title` does that).
    fn title(&self) -> &str;
    fn running(&self) -> bool;
    fn connecting(&self) -> bool;
    /// A prompt is in flight: the turn is running or the agent is still connecting.
    fn turn_active(&self) -> bool;
    /// A turn in flight, or the agent woken by a background task.
    fn working(&self) -> bool;
    /// The group chats whose "@Project" request this orchestrator is answering in its running turn (card #669).
    fn handling_chats(&self) -> &[u64];
    /// Real conversation or activity, not an empty shell.
    fn has_activity(&self) -> bool;
    fn failed(&self) -> bool;
    /// The agent was put to sleep by a quota limit (the cut `sleep_cut` marks).
    fn sleep_cut(&self) -> bool;
    /// The saved transcript has been read in.
    fn transcript_loaded(&self) -> bool;
    /// The saved transcript is being read in now.
    fn transcript_loading(&self) -> bool;
    /// A message may go to the agent now (the transcript is in).
    fn can_send(&self) -> bool;
    fn transcript(&self) -> &Transcript;
    /// `claude`, `codex`, `agy`.
    fn agent_code(&self) -> &'static str;
    /// The agent's display name.
    fn agent_name(&self) -> &'static str;
    fn last_activity(&self) -> SystemTime;
    fn turn_started(&self) -> Option<Instant>;
    fn queue_collapsed(&self) -> bool;
    fn branch_name(&self) -> Option<&str>;
    /// The git worktree the session works in, when it has one.
    fn worktree(&self) -> Option<&Path>;
    /// The agent account profile (ADR 0018); `None` is the default CLI directory.
    fn profile_id(&self) -> Option<&str>;
    /// The model the session chose.
    fn model(&self) -> Option<&str>;
    /// The reasoning effort the session chose.
    fn effort(&self) -> Option<&str>;
    /// The permission mode (`default`, `acceptEdits`, ...).
    fn perm_mode(&self) -> &str;
    /// The models the agent listed for this session (a placeholder list until it connects).
    fn models(&self) -> &[ModelOpt];
    /// The engine can no longer be switched: connected, running or already took a turn.
    fn engine_locked(&self) -> bool;
    /// Idle-compaction state; `near_limit` is whether the plan limits are close to full.
    fn idle_compact_state(&self, enabled: bool, near_limit: bool, now: SystemTime) -> IdleCompactState;
    /// The messages waiting locally or for the agent to confirm them.
    fn queued(&self) -> Box<dyn Iterator<Item = QueuedRead<'_>> + '_>;
    /// Something waits to be sent: a queued message or a prompt typed before the agent connected.
    fn has_unsent(&self) -> bool;
}

/// All the sessions a screen can see.
pub trait SessionsRead {
    fn get(&self, id: u64) -> Option<&dyn SessionRead>;
    fn by_key(&self, key: &str) -> Option<&dyn SessionRead>;
    fn all(&self) -> Box<dyn Iterator<Item = &dyn SessionRead> + '_>;

    /// The sessions `id` started, side chats left out.
    fn children(&self, id: u64) -> Box<dyn Iterator<Item = &dyn SessionRead> + '_> {
        Box::new(self.all().filter(move |c| c.parent() == Some(id) && !moe_core::is_side(c.role())))
    }
}
