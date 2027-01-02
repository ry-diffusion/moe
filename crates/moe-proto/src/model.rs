use serde::{Deserialize, Serialize};

use crate::Consequences;

/// How a message reaches a session that is running (sessions MCP `send_message.priority`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    /// Interrupt the current turn; the message runs next.
    Now,
    /// Join the current turn without stopping it.
    #[default]
    Next,
    /// Wait for the turn to end.
    Later,
}

impl Delivery {
    pub const ALL: [Delivery; 3] = [Delivery::Now, Delivery::Next, Delivery::Later];
}

/// What `AnswerPermission.remember` stores: a rule for the project, from the request's tool and argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Remember {
    /// Allow it from now on, and answer this request.
    Always,
    /// Deny it from now on, and answer this request.
    Never,
}

/// A session's state, as `list_sessions` reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Running,
    Idle,
    Connecting,
    Closed,
    /// A status from a newer daemon.
    #[serde(other)]
    Unknown,
}

impl SessionStatus {
    pub const ALL: [SessionStatus; 4] = [SessionStatus::Running, SessionStatus::Idle, SessionStatus::Connecting, SessionStatus::Closed];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanStatus {
    Pending,
    Running,
    Done,
}

/// One step of a session's plan (`session_json.plan`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanStep {
    pub content: String,
    pub status: PlanStatus,
}

impl From<&moe_core::Step> for PlanStep {
    fn from(s: &moe_core::Step) -> Self {
        let status = match s.status {
            moe_core::StepStatus::Pending => PlanStatus::Pending,
            moe_core::StepStatus::Running => PlanStatus::Running,
            moe_core::StepStatus::Done => PlanStatus::Done,
        };
        PlanStep { content: s.content.clone(), status }
    }
}

/// A session, the shape of the sessions MCP's `session_json`. `session_id` is the stable
/// key, never a per-launch numeric id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub session_id: String,
    pub title: String,
    /// `claude`, `codex`, `agy`, ...
    pub agent: String,
    pub cwd: String,
    pub status: SessionStatus,
    /// The key of the session that started this one.
    pub parent: Option<String>,
    pub plan: Vec<PlanStep>,
    pub last_message: Option<String>,
    pub turns: u32,
    pub tokens: u64,
    /// Where a list puts it (card #1101). Additive in v1: an older daemon sends none, and the text the agents' tools answer leaves it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<SessionPlace>,
}

/// Where the person stopped reading the Hub and what waits there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubMark {
    /// How many items of the Hub the person has seen: what comes at or after it is new.
    pub seen: usize,
    /// The new messages of agents and of Moe.
    pub new: usize,
    /// The messages that still wait for an answer.
    pub waits: usize,
}

/// What a list of sessions needs to know of one besides what it says of itself (card #1101).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionPlace {
    /// `chat`, `coordinator`, `worker`, `reviewer`, or one of the hidden helpers of `moe_core::is_side`.
    pub role: String,
    /// The card it works on, and that card's project: a worker's own folder is a worktree somewhere else.
    pub card: Option<i64>,
    pub project: Option<String>,
    pub archived: bool,
    /// A permission or a question of its agent waits for an answer.
    pub waiting: bool,
    /// Its folder is the one of the chats, which is no project.
    pub in_chats: bool,
    /// Set on one session only: the Hub (ADR 0198).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hub: Option<HubMark>,
    /// Unix seconds of the last thing that happened in it (card MOE-1179); `None` for one that was never used. This and what follows are
    /// additive in v1 and left out when there is nothing to say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_activity: Option<i64>,
    /// Unix seconds of when the account of its agent wakes, when the usage limit holds back work of this session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asleep_until: Option<i64>,
    /// The model it runs on; `None` for the engine's own pick.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Its agent failed to start or to go on.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub failed: bool,
    /// Why, in the words of the last error of the conversation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    /// Unix seconds of when the answer being written started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_started: Option<i64>,
    /// How many Views its agent saved in it. Another number is the sign to ask for `ListSavedViews` again.
    #[serde(default, skip_serializing_if = "none_yet")]
    pub views: u32,
    /// Where its agent is in the code, while it works (card MOE-1506).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<CodeAt>,
    /// What it says it is doing, while it works: what the last of its steps is for, in its words (card MOE-1522).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doing: Option<String>,
    /// The part of the work it is in, in its own sentence, while it works (MOE-1583). `None`: it said none, and a screen uses the running step of
    /// its plan, then `doing`, and never words of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<Now>,
    /// How strong it was asked to be, for an agent that works for another: the grade that has its engine and model behind it now (MOE-1583).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<String>,
    /// The last place in the code it wrote, and when, in Unix seconds. It stays when the turn ends (card MOE-1506).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited: Option<(CodeAt, i64)>,
    /// Its agent runs since before the Moe that is here now, and has the tools of then: the version, or nothing when that is not known.
    /// `SetSessionModel` with the `script` it has starts it again (card MOE-1536).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_from: Option<String>,
    /// What it may change and what it never does. `None`: as much as the person's own (card MOE-1522).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract: Option<moe_core::contract::Contract>,
}

/// What an agent says it is doing: "Estou testando a tela em colunas".
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Now {
    pub said: String,
    /// Unix seconds of when it said so.
    pub since: i64,
}

/// The last place in the code of its project an agent read or wrote in this turn.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CodeAt {
    /// The copy of the project it is in, by its name in `ListWorktrees`. `None`: the project's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
    /// The file, as a path inside that copy.
    pub path: String,
    /// The lines, from 1, the last one included. Both 0 when only the file is known.
    pub from: u32,
    pub to: u32,
    /// It wrote them, and did not only read them.
    pub wrote: bool,
    /// How many times it wrote in this turn. Another number is the sign to read the file again.
    pub writes: u32,
}

/// The board's lanes (`board_move.lane`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lane {
    Inbox,
    Building,
    Validating,
    NeedsYou,
    /// Put aside by a person or the orchestrator: nothing automatic takes it out (card #1032). A client from before it cannot read it.
    Paused,
    Ready,
    Done,
}

impl Lane {
    pub const ALL: [Lane; 7] = [Lane::Inbox, Lane::Building, Lane::Validating, Lane::NeedsYou, Lane::Paused, Lane::Ready, Lane::Done];
}

/// A card as the board mirror shows it (the `board_list` card).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CardView {
    pub id: i64,
    /// How the card is written: its project's code and its number, `MOE-1099` (card #1123). Additive in v1: read it through [`CardView::code`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    pub title: String,
    pub lane: Lane,
    #[serde(default)]
    pub urgent: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub spec: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// The worker's session key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker: Option<String>,
    /// The `worker` is the orchestrator, doing the card itself (card #1032). Additive in v1.
    #[serde(default, skip_serializing_if = "is_false")]
    pub orchestrator: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub tokens: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consequences: Option<Consequences>,
    /// The person accepted them as they are now. Additive in v1.
    #[serde(default, skip_serializing_if = "is_false")]
    pub accepted: bool,
    /// Nothing of it starts before the person's yes (card MOE-1588). This and the two after it are additive in v1.
    #[serde(default, skip_serializing_if = "is_false")]
    pub draft: bool,
    /// What the person answered to it as a draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<moe_core::artifact::PlanAnswer>,
    /// The issue it is a part of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_of: Option<i64>,
    /// Its place among the parts, 1 first, once the person put them in order (card MOE-1611). Additive in v1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_pos: Option<i64>,
    /// The project the card belongs to (its path). Additive in v1: empty when unknown.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub project: String,
    /// Creation time (Unix seconds); with `urgent` it orders the board. Additive in v1: 0 when unknown.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub created_at: i64,
    /// Id in an outside tracker (`backboard:42`). Additive in v1: absent means none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_id: Option<String>,
    /// Open blockers (`card_deps` rows still open). Additive in v1: empty when none or unknown.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blockers: Vec<Blocker>,
    /// `FigCraft` frames the card implements (ADR 0028). Additive in v1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<FrameRef>,
    /// The review checked the linked design. Additive in v1.
    #[serde(default, skip_serializing_if = "is_false")]
    pub design_checked: bool,
    /// The card's latest move sent it back to building. Additive in v1.
    #[serde(default, skip_serializing_if = "is_false")]
    pub sent_back: bool,
    /// The persona working the card (ADR 0046). Additive in v1: absent means none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persona: Option<PersonaRef>,
    /// The bundle this card is a member of (ADR 0095, card #697). Additive in v1: absent means none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_id: Option<i64>,
    /// This card is a bundle: its members are the cards with `pack_id` = its id. Additive in v1.
    #[serde(default, skip_serializing_if = "is_false")]
    pub bundle: bool,
    /// The model the card asks its worker to run on (card #745). Additive in v1: absent means the project's pick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The engine code the `model` is named for. Additive in v1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// Place in the project's start queue, 1 starts first (card #737, ADR 0107). Only a ready inbox card of a project with the queue on has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_place: Option<u32>,
    /// The card's issue on GitHub (ADR 0146). Additive in v1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<i64>,
    /// The GitHub login of the person who does this card, in place of a worker. Additive in v1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<String>,
    /// The spec may be shown on GitHub. Additive in v1: absent means private.
    #[serde(default, skip_serializing_if = "is_false")]
    pub public_spec: bool,
}

impl moe_core::bundle::Packed for CardView {
    fn id(&self) -> i64 {
        self.id
    }
    fn project(&self) -> &str {
        &self.project
    }
    fn lane(&self) -> &str {
        self.lane.code()
    }
    fn held(&self) -> bool {
        self.worker.is_some()
    }
    fn is_bundle(&self) -> bool {
        self.bundle
    }
    fn pack_id(&self) -> Option<i64> {
        self.pack_id
    }
}

/// A card this one waits for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocker {
    pub id: i64,
    pub title: String,
}

/// A `FigCraft` frame linked to a card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameRef {
    pub doc: String,
    pub frame: i64,
    pub name: String,
    pub page: String,
    /// Document revision seen when linked.
    pub revision: u64,
}

/// What the board shows of a worker's persona: its name and the tooltip facts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonaRef {
    pub name: String,
    pub character: String,
    pub lessons: u32,
}

/// An image attached to a message: bytes travel once through `upload_blob`/`get_blob`, items
/// refer to them by hash (the shape `moe_core::Img` is stored in).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageRef {
    pub mime: String,
    pub sha256: String,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde's skip_serializing_if hands a reference
fn is_false(b: &bool) -> bool {
    !*b
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde's skip_serializing_if hands a reference
fn is_zero(n: &i64) -> bool {
    *n == 0
}

impl CardView {
    /// `MOE-1099`, or `#1099` from a Host older than the codes.
    pub fn code(&self) -> String {
        if self.code.is_empty() { moe_core::code::write(None, self.id) } else { self.code.clone() }
    }

    /// Held by a worker in `building` or `needs_you`: the cards the WIP limit counts (`moe_db::Card::in_wip`).
    pub fn in_wip(&self) -> bool {
        self.worker.is_some() && !self.orchestrator && matches!(self.lane, Lane::Building | Lane::NeedsYou)
    }
}

impl Lane {
    /// The lane's wire name (`board_move.lane`).
    pub fn code(self) -> &'static str {
        match self {
            Lane::Inbox => "inbox",
            Lane::Building => "building",
            Lane::Validating => "validating",
            Lane::NeedsYou => "needs_you",
            Lane::Paused => "paused",
            Lane::Ready => "ready",
            Lane::Done => "done",
        }
    }

    pub fn from_code(s: &str) -> Option<Lane> {
        Lane::ALL.into_iter().find(|l| l.code() == s)
    }
}

/// What one `AskUserQuestion` question was answered with: the chosen label, or the labels of a multi-select question.
/// The host's own form joins a multi-select with ", " into one label; a client may send the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Choice {
    One(String),
    Many(Vec<String>),
}

impl Choice {
    /// The answer as the one string the agent receives (a multi-select joined by ", ", as the CLI does).
    pub fn joined(&self) -> String {
        match self {
            Choice::One(s) => s.clone(),
            Choice::Many(v) => v.join(", "),
        }
    }
}

/// `AnswerPermission.answers`: question text to its choice(s).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Answers(pub std::collections::BTreeMap<String, Choice>);

impl Answers {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Choice)> {
        self.0.iter()
    }
}

impl FromIterator<(String, String)> for Answers {
    /// Single labels, one per question (what the host's form produces).
    fn from_iter<I: IntoIterator<Item = (String, String)>>(it: I) -> Self {
        Answers(it.into_iter().map(|(q, a)| (q, Choice::One(a))).collect())
    }
}

fn none_yet(n: &u32) -> bool {
    *n == 0
}
