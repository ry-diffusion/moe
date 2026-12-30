//! What the conversation and the composer of a client read and write (card #1150): the shapes of the commands that stages 3 and 4 of the
//! Rune app needed. Additive in v1.

use moe_core::tasks::view::SessionTasks;
use moe_core::{Cmd, FileRef};
use serde::{Deserialize, Serialize};

use crate::{IdleCompactState, ImageRef, ModelOpt};

/// What `ActOnQueued` does to a message that waits in the queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueuedAction {
    /// Now: into the running turn when the agent takes it, else first in line.
    SendNow,
    /// Out of the queue and back to the composer: the answer is a [`Draft`].
    Edit,
    Remove,
}

/// `EditMessage`, `RewindSession` and `ActOnQueued` with `edit`: what goes back in the composer. The images are kept by the Host, so a
/// `Send` can name them as they are here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ImageRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FileRef>,
}

/// `FindInSession`: the indexes of the items that match, oldest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundItems {
    pub indexes: Vec<usize>,
}

/// `FindMentions`: each with the name that goes after the "@"; a folder ends in "/".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mentions {
    pub items: Vec<Cmd>,
}

/// `ReadTaskOutput`: the end of the task's log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskOutput {
    pub text: String,
    /// The log is longer: this is only its end.
    pub truncated: bool,
}

/// `ListPlaces`: where a session of this Host runs, and where its project's tasks may.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Places {
    /// The system of the Host's own computer (`macos`, `linux`, `windows`): its sessions always run there.
    pub system: String,
    /// The user's other machines, by the names the user gave them: a project's tasks may run on one.
    pub machines: Vec<String>,
    /// The machine this project's tasks run on; `None`: the Host's own computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_machine: Option<String>,
}

/// An account of an engine, besides its default one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub label: String,
}

/// An engine a session may run on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Engine {
    pub agent: String,
    pub name: String,
    pub models: Vec<ModelOpt>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accounts: Vec<Account>,
}

/// `ListEngines`: what a session of this Host may run on, without the accounts (they need control).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Engines {
    pub engines: Vec<Engine>,
}

/// A message that waits for its turn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QueuedMessage {
    pub id: u64,
    pub text: String,
    pub images: usize,
    /// The same pictures by their names, for `GetBlob`. Additive in v1 (card MOE-1287).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<moe_core::Img>,
    pub files: usize,
    /// The kind of a message Moe itself wrote; `None` for the user's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    /// The agent has it already and reads it inside this turn.
    pub steering: bool,
    /// An action on it waits for the agent.
    pub changing: bool,
}

/// Something the session waits for outside (a pull request).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watch {
    pub id: String,
    pub target: String,
    pub state: String,
}

/// `GetComposer`: everything the composer of one session shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Composer {
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// `None`: the engine's own default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    pub perm_mode: String,
    pub perm_modes: Vec<String>,
    /// The agent never ran: `SetSessionModel` may still change the engine. Later that is `MigrateSession`.
    pub unstarted: bool,
    pub engines: Vec<Engine>,
    /// The "/" commands: Moe's own first, then the agent's.
    pub commands: Vec<Cmd>,
    /// The agent's guess at the next message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    /// Unix seconds of when the agent's account wakes, while it sleeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asleep_until: Option<i64>,
    pub queued: Vec<QueuedMessage>,
    pub watches: Vec<Watch>,
    /// The git branch of the session's folder. Additive in v1 (card MOE-1103), as `context`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// How much of the model's window the conversation takes; `None` until the agent says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<ContextUse>,
    /// Whether `script` is its only tool; `None` for an engine that has none. Additive in v1 (MOE-1472).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<bool>,
}

/// Tokens in the context window, of the ones that fit (`size` is 0 until the agent says it), and what else the panel of the ring shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContextUse {
    pub used: u64,
    pub size: u64,
    /// What takes the room, once the agent told it.
    pub parts: Vec<ContextPart>,
    /// Where the compaction of an idle session stands; `None` where there is none.
    pub idle: Option<IdleCompactState>,
    /// The limits of the account's plan.
    pub limits: Vec<PlanWindow>,
    /// The session so far: its cost and the currency, its tokens, its turns and how long the agent worked.
    pub cost: Option<(f64, String)>,
    pub tokens: u64,
    pub turns: u32,
    pub secs: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextPart {
    /// The agent's own name for it ("MCP tools").
    pub name: String,
    pub tokens: u64,
    /// "used", "free" or "deferred".
    pub kind: String,
}

/// One limit of the plan: `window` is "5h", "7d", "7d-opus" or "7d-sonnet".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanWindow {
    pub window: String,
    /// From 0 to 1.
    pub share: f32,
    /// Unix seconds.
    pub resets_at: Option<i64>,
}

/// `ListTasks`, on the wire as `moe-core` builds it for the current app too.
pub type TasksReply = SessionTasks;

impl ContextUse {
    /// From 0 to 1.
    pub fn share(&self) -> f32 {
        self.share_of(self.used).min(1.)
    }

    /// These tokens, of the ones that fit.
    pub fn share_of(&self, tokens: u64) -> f32 {
        if self.size == 0 { 0. } else { tokens as f32 / self.size as f32 }
    }

    pub fn percent(&self) -> u64 {
        (self.share() * 100.).round() as u64
    }
}
