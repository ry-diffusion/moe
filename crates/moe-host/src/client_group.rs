//! The group chat, a conversation that starts by calling someone, and an app made from an idea, for a client (card MOE-1224). The path is the
//! one of [`client_panels`](crate::client_panels); who may send which command is the daemon's `policy`: making a project is for the host's
//! own computer only (ADR 0049 section 7.12). Git and the disk run off the actor's thread.

use std::path::{Path, PathBuf};

use moe_core::group_chat::{Kind as Voice, Quote, Who, participant_id, project_of, is_message, snippet, split_quote, who_of, with_quote};
use moe_core::{Item, person};
use moe_i18n::I18n;
use moe_proto::{Command, ErrorCode, Group, GroupMember, Member, PlannedCard, ProjectCreated, ProjectPlan, ProjectSetup, ProjectStep, ProtoError, Reason, Reply, RequestId, SessionRead, group_members};

use crate::actor::HostHandle;
use crate::client_board::{closing, on};
use crate::client_write::{Answer, refuse};
use crate::host::Host;
use crate::hub::Hub;
use crate::starter::{self, CreateError, Kind, SetupAction, SetupId, SetupState};

/// The commands this module answers.
pub(crate) fn is_group_command(cmd: &Command) -> bool {
    matches!(cmd, Command::GetGroup { .. } | Command::MarkHubSeen { .. } | Command::ReplyInGroup { .. } | Command::StartChat { .. } | Command::PlanProject { .. } | Command::CreateProject { .. } | Command::GetProjectSetup { .. })
}

impl Host {
    /// Answers `cmd` when its work is done, as [`Host::serve_board_command`] does.
    pub(crate) fn serve_group_command(&mut self, hub: &Hub, cid: u64, id: RequestId, cmd: Command) {
        let ts = || u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
        let Some(me) = self.mailbox.clone() else { return hub.reply(cid, id, Err(closing()), ts()) };
        let hub = hub.clone();
        self.runtime
            .spawn(async move {
                let r = group_command(&me, &cmd).await;
                if let Err(e) = &r {
                    tracing::info!(%id, kind = cmd.kind(), code = ?e.code, reason = ?e.reason, message = %e.message, "group command refused");
                }
                me.post_named("group_command", move |_| hub.reply(cid, id, r, ts()));
            })
            .detach();
    }

    fn group(&self, key: &str) -> Result<u64, ProtoError> {
        let sid = self.sid(key)?;
        if self.session(sid).is_some_and(|s| self.is_group_chat(s)) { Ok(sid) } else { Err(refuse(ErrorCode::Conflict, Reason::NotAGroup, "it is not a group chat")) }
    }

    fn members(&self, key: &str, you: &str) -> Answer {
        let sid = self.group(key)?;
        let all: Vec<&dyn SessionRead> = self.sessions.iter().map(|s| &**s as &dyn SessionRead).collect();
        let items = self.session(sid).into_iter().flat_map(|s| s.t.items.iter());
        let mut members = group_members(sid, &all, items, you, |p| self.project_name(p));
        // Every project is in the Hub.
        if self.hub_id() == Some(sid) {
            for path in &self.projects {
                let id = participant_id(path);
                if !members.iter().any(|m| m.who.id == id) {
                    let session = self.coordinator(path);
                    members.push(Member { who: Who { id, name: self.project_name(path), kind: Voice::Project(path.clone()) }, working: false, session });
                }
            }
        }
        let session = |id: Option<u64>| id.and_then(|id| self.session(id)).map(|s| s.key.clone());
        Ok(Group { members: members.into_iter().map(|m| GroupMember { id: m.who.id, name: m.who.name, working: m.working, session_id: session(m.session) }).collect() }.into())
    }

    fn reply_in_group(&mut self, key: &str, index: usize, message: &str, you: &str) -> Answer {
        let sid = self.group(key)?;
        if self.hub_answer(sid, index, message)? {
            return Ok(Reply::Ack);
        }
        let said = self.session(sid).and_then(|s| s.t.items.get(index).filter(|it| is_message(it))).cloned();
        let quote = said.as_ref().and_then(|it| Some(Quote { name: who_of(it, you)?.0.name, snippet: snippet(words(it)) }));
        let quote = quote.ok_or_else(|| refuse(ErrorCode::NotFound, Reason::MessageNotFound, "there is no message to answer there"))?;
        // A reply to what an agent told another goes to its author too.
        let also = match &said {
            Some(Item::BotReply { bot, post: Some(p), .. }) if p.to.is_some() => project_of(bot),
            _ => None,
        };
        self.group_reply(sid, &with_quote(&quote, message), also).map_err(loading)?;
        Ok(Reply::Ack)
    }

    /// `git` is the branch of `cwd`.
    fn start_chat(&mut self, cwd: PathBuf, git: Option<String>, message: &str) -> Answer {
        let id = self.create_background_session(self.new_session.agent, cwd, None, git);
        match self.to_participants(id, message) {
            Some(Ok(_)) => {}
            Some(Err(e)) => return Err(loading(e)),
            None => return Err(no_bot()),
        }
        self.save(id);
        Ok(self.started(id))
    }
}

/// What a message says, without what it quotes.
fn words(it: &Item) -> &str {
    match it {
        Item::User { text, .. } => split_quote(text).1,
        Item::BotReply { text, .. } => split_quote(text).1,
        _ => "",
    }
}

fn loading(e: String) -> ProtoError {
    ProtoError::new(ErrorCode::Busy, e)
}

fn no_bot() -> ProtoError {
    refuse(ErrorCode::BadRequest, Reason::BotNotFound, "the message calls no bot: it starts with \"@\", its name and what to do")
}

fn written(message: &str) -> Result<&str, ProtoError> {
    Some(message.trim()).filter(|m| !m.is_empty()).ok_or_else(|| refuse(ErrorCode::BadRequest, Reason::EmptyMessage, "the message is empty"))
}

/// The person's first name, as the chat shows it. Asking the system runs a program.
async fn you() -> String {
    smol::unblock(person::of_this_computer).await.unwrap_or_default()
}

/// One of the commands of [`is_group_command`], for a client or for the interface in the same process.
pub async fn group_command(h: &HostHandle, cmd: &Command) -> Answer {
    match cmd.clone() {
        Command::GetGroup { session_id } => {
            let you = you().await;
            on(h, move |h| h.members(&session_id, &you)).await
        }
        Command::MarkHubSeen { session_id, upto } => on(h, move |h| {
            let sid = h.sid(&session_id)?;
            h.hub_saw(sid, upto)
        })
        .await,
        Command::ReplyInGroup { session_id, index, message } => {
            let (you, message) = (you().await, written(&message)?.to_string());
            on(h, move |h| h.reply_in_group(&session_id, index, &message, &you)).await
        }
        Command::StartChat { project, message } => {
            let message = written(&message)?.to_string();
            let cwd = match project {
                Some(p) => {
                    let said = message.clone();
                    on(h, move |h| {
                        let p = h.listed(&p)?;
                        crate::bots::parse_mention(&said, &h.all_bots()).ok_or_else(no_bot)?;
                        Ok(p)
                    })
                    .await?
                }
                None => crate::settings::data_dir().join("chats"),
            };
            let (cwd, branch) = smol::unblock(move || {
                std::fs::create_dir_all(&cwd)?;
                let branch = crate::session::git_branch(&cwd);
                Ok::<_, std::io::Error>((cwd, branch))
            })
            .await
            .map_err(failed)?;
            on(h, move |h| h.start_chat(cwd, branch, &message)).await
        }
        Command::PlanProject { idea, parent } => {
            if idea.trim().is_empty() {
                return Err(create_error(&CreateError::Empty));
            }
            let parent = parent.as_deref().map(folder).transpose()?;
            let i = on(h, |h| Ok(I18n::new(h.i18n.lang))).await?;
            let plan = smol::unblock(move || starter::plan(&idea, &parent.unwrap_or_else(starter::default_parent))).await;
            Ok(ProjectPlan {
                kind: plan.kind.code().into(),
                steps: plan.steps.iter().map(|k| plan.text(&i, k)).collect(),
                cards: plan.cards.iter().map(|c| PlannedCard { title: plan.text(&i, c.title), spec: plan.text(&i, c.spec) }).collect(),
                parent: plan.parent.display().to_string(),
                name: plan.name,
            }
            .into())
        }
        Command::CreateProject { idea, parent, name } => {
            let parent = folder(&parent)?;
            // The name goes into the project's files too: only what a plan gives.
            if name.is_empty() || name.len() > 40 || name.starts_with('-') || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
                return Err(refuse(ErrorCode::BadRequest, Reason::NameInvalid, "lowercase letters, digits and dashes"));
            }
            let lang = on(h, |h| Ok(h.i18n.lang)).await?;
            let made = smol::unblock(move || starter::create_project(&starter::Plan { name, ..starter::plan(&idea, &parent) }, lang)).await.map_err(|e| create_error(&e))?;
            on(h, move |h| {
                h.client_add_project(made.folder.clone());
                let id = h.start_coordinator(&made.folder, Some("main".into()))?;
                let brief = starter::brief(&made.plan, &h.i18n, &made.cards);
                h.send_prompt(id, brief, vec![], vec![], None);
                let session_id = h.session(id).map_or_default(|s| s.key.clone());
                Ok(ProjectCreated { project: made.folder.display().to_string(), cards: made.cards, session_id }.into())
            })
            .await
        }
        Command::GetProjectSetup { project } => {
            let (dir, i) = on(h, move |h| Ok((h.listed(&project)?, I18n::new(h.i18n.lang)))).await?;
            let steps = smol::unblock(move || {
                let kind = if dir.join("default.project.json").is_file() { Kind::Roblox } else { Kind::Other };
                SetupId::for_kind(kind).iter().map(|id| step(*id, &i)).collect()
            })
            .await;
            Ok(ProjectSetup { steps }.into())
        }
        other => Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not about a group or a new app", other.kind()))),
    }
}

fn step(id: SetupId, i: &I18n) -> ProjectStep {
    let (page, command) = match id.action() {
        Some(SetupAction::Open(url)) => (Some(url.into()), None),
        Some(SetupAction::Run(cmd)) => (None, Some(cmd.into())),
        None => (None, None),
    };
    let state = match starter::check(id) {
        SetupState::Done => "done",
        SetupState::Todo => "todo",
        SetupState::AskUser => "ask",
    };
    let key = id.key();
    ProjectStep { step: key.trim_start_matches("setup-").into(), title: i.t(&format!("{key}-title")), body: i.t(&format!("{key}-body")), state: state.into(), page, command }
}

fn folder(path: &str) -> Result<PathBuf, ProtoError> {
    let p = Path::new(path);
    let whole = p.is_absolute() && !p.components().any(|c| matches!(c, std::path::Component::ParentDir));
    if whole { Ok(p.to_path_buf()) } else { Err(refuse(ErrorCode::BadRequest, Reason::FolderMissing, "the folder is given whole")) }
}

fn failed(e: impl std::fmt::Display) -> ProtoError {
    refuse(ErrorCode::Internal, Reason::SystemFailed, e.to_string())
}

fn create_error(e: &CreateError) -> ProtoError {
    let (code, reason) = match e {
        CreateError::Empty => (ErrorCode::BadRequest, Reason::EmptyIdea),
        CreateError::Exists(_) => (ErrorCode::Conflict, Reason::FolderExists),
        CreateError::Io(_) => (ErrorCode::Internal, Reason::SystemFailed),
        CreateError::Git(_) => (ErrorCode::Internal, Reason::GitRefused),
    };
    refuse(code, reason, e.to_string())
}
