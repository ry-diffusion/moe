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

/// A prompt typed while the agent was busy, waiting its turn.
pub struct QueuedRead<'a> {
    pub id: u64,
    pub text: &'a str,
    pub images: &'a [Img],
    /// Set for notices Moe wrote itself; those are not shown as the user's bubble.
    pub system: Option<&'a str>,
    pub steering: bool,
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
    fn running(&self) -> bool;
    fn connecting(&self) -> bool;
    /// A turn in flight, or the agent woken by a background task.
    fn working(&self) -> bool;
    /// Real conversation or activity, not an empty shell.
    fn has_activity(&self) -> bool;
    fn failed(&self) -> bool;
    /// The saved transcript has been read in.
    fn transcript_loaded(&self) -> bool;
    fn transcript(&self) -> &Transcript;
    /// `claude`, `codex`, `agy`.
    fn agent_code(&self) -> &'static str;
    /// The agent's display name.
    fn agent_name(&self) -> &'static str;
    fn last_activity(&self) -> SystemTime;
    fn turn_started(&self) -> Option<Instant>;
    fn queue_collapsed(&self) -> bool;
    fn branch_name(&self) -> Option<&str>;
    /// The agent account profile (ADR 0018); `None` is the default CLI directory.
    fn profile_id(&self) -> Option<&str>;
    /// The model the session chose.
    fn model(&self) -> Option<&str>;
    /// The messages waiting locally or for the agent to confirm them.
    fn queued(&self) -> Box<dyn Iterator<Item = QueuedRead<'_>> + '_>;
}

/// All the sessions a screen can see.
pub trait SessionsRead {
    fn get(&self, id: u64) -> Option<&dyn SessionRead>;
    fn by_key(&self, key: &str) -> Option<&dyn SessionRead>;
    fn all(&self) -> Box<dyn Iterator<Item = &dyn SessionRead> + '_>;

    /// The sessions `id` started, side chats left out.
    fn children(&self, id: u64) -> Box<dyn Iterator<Item = &dyn SessionRead> + '_> {
        Box::new(self.all().filter(move |c| c.parent() == Some(id) && c.role() != "side"))
    }
}
