//! The group chat, and an app made from an idea (card MOE-1224, stage 7 of the Rune app).

use std::path::{Path, PathBuf};

use moe_core::Item;
use moe_core::group_chat::{FUJOSHI, FUJOSHI_NAME, Kind, Who, participant_id, project_of};
use serde::{Deserialize, Serialize};

use crate::SessionRead;

/// `GetGroup`: who is in a group chat, the person first. Who is at work there shows as typing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub members: Vec<GroupMember>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupMember {
    /// `you`, `fujoshi` or `project:<folder>`.
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub working: bool,
    /// A project's orchestrator, which answers for it; none while it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// A member of a group chat as the Host and the current app find it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub who: Who,
    pub working: bool,
    /// The session of a project's orchestrator.
    pub session: Option<u64>,
}

/// The Fujoshi's helper is at work for chat `sid`.
fn helper(s: &dyn SessionRead, sid: u64) -> bool {
    s.parent() == Some(sid) && s.working() && !s.archived() && s.role() != "chat"
}

/// `s` is a project's orchestrator in use.
fn orchestrates(s: &dyn SessionRead) -> bool {
    s.role() == "coordinator" && !s.archived()
}

/// It is handling a request of chat `sid`, not merely busy with its own work.
fn answers(s: &dyn SessionRead, sid: u64) -> bool {
    orchestrates(s) && s.handling_chats().contains(&sid)
}

/// Who is in a turn for chat `sid` right now, by name.
pub fn group_typing(sid: u64, sessions: &[&dyn SessionRead], name_of: impl Fn(&Path) -> String) -> Vec<String> {
    let helpers = sessions.iter().filter(|s| helper(**s, sid)).map(|_| FUJOSHI_NAME.to_string());
    helpers.chain(sessions.iter().filter(|s| answers(**s, sid)).map(|s| name_of(s.cwd()))).collect()
}

/// Everyone in chat `sid`: the person (`you`), the Fujoshi, each project that answered there (`items` is the conversation) and each whose
/// orchestrator is handling a request of the chat now (card #669).
pub fn group_members<'a>(sid: u64, sessions: &[&dyn SessionRead], items: impl Iterator<Item = &'a Item>, you: &str, name_of: impl Fn(&Path) -> String) -> Vec<Member> {
    let mut out = vec![
        Member { who: Who { id: "you".into(), name: you.into(), kind: Kind::You }, working: false, session: None },
        Member { who: Who { id: FUJOSHI.into(), name: FUJOSHI_NAME.into(), kind: Kind::Fujoshi }, working: sessions.iter().any(|s| helper(*s, sid)), session: None },
    ];
    let mut paths: Vec<PathBuf> = items.filter_map(|it| if let Item::BotReply { bot, .. } = it { project_of(bot) } else { None }).collect();
    paths.extend(sessions.iter().filter(|s| answers(**s, sid)).map(|s| s.cwd().to_path_buf()));
    for path in paths {
        if out.iter().any(|m| m.who.kind == Kind::Project(path.clone())) {
            continue;
        }
        let its = || sessions.iter().filter(|s| orchestrates(**s) && s.cwd() == path);
        out.push(Member { who: Who { id: participant_id(&path), name: name_of(&path), kind: Kind::Project(path.clone()) }, working: its().any(|s| answers(*s, sid)), session: its().next().map(|s| s.id()) });
    }
    out
}

/// `PlanProject`: what Moe would make of an idea, in the host's language. Nothing was written.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectPlan {
    /// `roblox`, `site`, `app` or `other`.
    pub kind: String,
    /// The folder it would make, `name` inside `parent`. `CreateProject` takes the two back.
    pub name: String,
    pub parent: String,
    pub steps: Vec<String>,
    /// The cards the board would start with.
    pub cards: Vec<PlannedCard>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedCard {
    pub title: String,
    pub spec: String,
}

/// `CreateProject`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectCreated {
    pub project: String,
    /// The titles of the cards that were opened.
    pub cards: Vec<String>,
    /// The orchestrator, which got the idea and what Moe did.
    pub session_id: String,
}

/// `GetProjectSetup`: what the person still has to do outside Moe, in order; none for most projects.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSetup {
    pub steps: Vec<ProjectStep>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectStep {
    /// `studio`, `rojo`, `plugin`, `serve` or `connect`.
    pub step: String,
    pub title: String,
    pub body: String,
    /// `done`, `todo`, or `ask`: Moe cannot see it, the person says when it is done.
    pub state: String,
    /// The page that helps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    /// The command to run in the project's folder, in a terminal the person sees (`TermOpen`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}
