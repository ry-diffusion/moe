//! The settings of the user as a client reads and writes them (card MOE-1224, stage 7 of the Rune app): one read with every value, one write
//! with one typed value, and the lists beside them (accounts, bots, permission rules, rules files). Additive in v1.
//!
//! A secret is never in a reply: the read says only whether it is set.

use std::collections::BTreeMap;

use moe_core::permrules::PermRule;
use serde::{Deserialize, Serialize};

use crate::{Next, PlanWindow, SecretText, TeamPick};

/// One setting and its new value: what `SetPreference` writes. A choice is the code [`Preferences`] reads back; the Host refuses one it does
/// not know and writes nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "key", content = "value", rename_all = "snake_case")]
pub enum Preference {
    /// `en` or `pt-BR`.
    Language(String),
    /// `system`, `light` or `dark`.
    Appearance(String),
    /// `claude`, `antigravity` or `moe`.
    ChatStyle(String),
    GroupColumn(bool),
    /// `off`, `while_agents_run` or `always`.
    KeepAwake(String),
    /// The reasoning starts open.
    Thinking(bool),
    /// `summarized`, `highlights` or `omitted`.
    ThinkingDisplay(String),
    TasksFull(bool),
    ProgressInHeader(bool),
    /// `off`, `lite`, `full` or `ultra`.
    OrchestratorLevel(String),
    AutoArchive(bool),
    Notifications(bool),
    /// The engine of a new conversation.
    DefaultAgent(String),
    /// `role` is `orchestrator` or `worker`, for every project without a pick of its own. A new engine takes its model back to the default.
    RoleAgent {
        role: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
    },
    RoleModel {
        role: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    /// What an agent asked for by `grade` (`lite`, `normal`, `hard` or `extreme`) runs on (MOE-1553), or with `spare` what it runs on when that
    /// plan is nearly spent. No `agent`: Moe chooses. It is read in `roles`, as `normal` and `normal-spare`.
    Grade {
        grade: String,
        #[serde(default)]
        spare: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    /// The grade of a role, `orchestrator`, for every project without a pick of its own (MOE-1587).
    RoleGrade {
        role: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grade: Option<String>,
    },
    /// Who comes first for a grade, or with `spare` who takes over near the end of that plan. No `engine`: Moe chooses.
    ProfileEngine {
        grade: String,
        #[serde(default)]
        spare: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        engine: Option<String>,
    },
    /// The model a grade is on an engine. No `model`: the usual one.
    ProfileModel {
        grade: String,
        engine: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    /// The person read that the model saved for the executors is not used any more, of one project or of every project.
    ExecutorModelSeen {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
    },
    /// `sleep` or `migrate`.
    LimitMode(String),
    /// `none`, `agent` or `custom`; `None` on a project: it follows the global one.
    Signature {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
    },
    SignatureCommit(String),
    SignaturePr(String),
    /// Off also cancels the runs under way and removes their logs.
    RunTask(bool),
    /// `script` is the only tool of a new conversation of Claude (MOE-1466).
    ScriptOnly(bool),
    AutoContinue(bool),
    IoWarning(bool),
    /// Refused: Moe opens no design tool (card MOE-1364). It is here because nothing leaves a version of the protocol.
    StartDesignTool(bool),
    /// Joins the routine notices of a project's orchestrator.
    BatchNotices { project: String, on: bool },
    /// How long they may wait, from 1 to 1440.
    NoticeMinutes(u32),
    /// Where the notices for the phone go: the address of a topic (ntfy), or none to turn them off. Whoever has it reads them, so it is
    /// never read back.
    PushAddress(Option<SecretText>),
    /// How many heavy tasks this computer runs at once. This one and the two below are read in `ListMachines`.
    HeavySlots(u32),
    /// How many cards it checks at once.
    GateSlots(u32),
    /// The cores the builds share, from the next start of Moe; 0 lets each build take what it wants.
    BuildCores(u32),
    /// The person saw how to begin. `false` shows it again.
    Welcomed(bool),
    /// Conversations may leave this computer for another and come to it (MOE-1610). It is read in `ListMoves`.
    MoveConversations(bool),
}

/// `GetPreferences`: every setting as it is in force. The choices are the codes of [`Preference`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub language: String,
    pub appearance: String,
    pub chat_style: String,
    pub group_column: bool,
    pub keep_awake: String,
    pub thinking: bool,
    pub thinking_display: String,
    pub tasks_full: bool,
    pub progress_in_header: bool,
    pub orchestrator_level: String,
    pub auto_archive: bool,
    pub notifications: bool,
    pub default_agent: String,
    /// `orchestrator` and `worker`.
    pub roles: BTreeMap<String, TeamPick>,
    /// What the next orchestrator of a project with no pick of its own runs on, by role.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub next: BTreeMap<String, Next>,
    /// By grade, then by engine, the model it is; empty is the engine's own.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub profiles: BTreeMap<String, BTreeMap<String, String>>,
    /// As [`crate::BoardSettings::dropped_model`], of every project.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dropped_model: Option<String>,
    pub limit_mode: String,
    pub signature: String,
    pub signature_commit: String,
    pub signature_pr: String,
    /// Only the projects with a mode of their own.
    pub project_signatures: BTreeMap<String, String>,
    pub run_task: bool,
    pub script_only: bool,
    pub auto_continue: bool,
    pub io_warning: bool,
    /// Always false, as [`Preference::StartDesignTool`] is refused.
    pub start_design_tool: bool,
    /// Written by `SetBlastRadius`.
    pub blast_radius: bool,
    /// The projects whose notices go one by one.
    pub unbatched_projects: Vec<String>,
    pub notice_minutes: u32,
    /// Whether the phone gets notices.
    pub push: bool,
    pub permissions: Vec<PermRule>,
    /// The two built-in ones first.
    pub bots: Vec<BotView>,
    /// Nobody used this Moe yet: a window begins by how to.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub welcome: bool,
}

/// A bot that can be called with "@".
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotView {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub avatar: String,
    /// The engine its answers spend; none is the conversation's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// None is the engine's default account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instructions: String,
    /// It may pass a request to the project's orchestrator.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub board: bool,
    /// It cannot be edited or deleted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub builtin: bool,
}

/// What `EditBots` does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BotEdit {
    /// The bot whole: `bot.id` names the one it replaces, and is empty for a new one. The Host gives the id, from the name.
    Save { bot: BotView },
    Delete { id: String },
}

/// What `EditAccounts` does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum AccountEdit {
    /// One more account of an engine; the engine's own sign-in opens on the host's screen.
    Add {
        agent: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    /// Opens the sign-in again.
    SignIn { id: String },
    /// Takes it off the list. Its folder stays on disk.
    Remove { id: String },
}

/// An account of an engine besides its default one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountInfo {
    pub id: String,
    pub label: String,
    /// Who is signed in; none: nobody.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub limits: Vec<PlanWindow>,
}

/// An engine on the host's computer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EngineAccounts {
    pub agent: String,
    pub name: String,
    /// Its program; none: not installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Who is signed in on the default account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub limits: Vec<PlanWindow>,
    /// The command that installs it on that computer, while it is not there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install: Option<String>,
    /// The command that signs in, while nobody is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<String>,
    /// It can have more than one account.
    pub many: bool,
    /// It signs commits as the setting says.
    pub signs: bool,
    pub accounts: Vec<AccountInfo>,
}

/// `ListAccounts`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Accounts {
    pub engines: Vec<EngineAccounts>,
}

/// A file of rules or memory the agents read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleFileInfo {
    pub path: String,
    /// None: the global ones, of every project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    pub exists: bool,
}

/// `ListRuleFiles`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleFiles {
    pub files: Vec<RuleFileInfo>,
}

/// `GetRuleFile`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleFileText {
    pub path: String,
    /// None: there is no such file yet.
    pub text: Option<String>,
}
