//! The conversation and composer commands of stages 3 and 4 of the Rune app (card #1150), beside `client_write` (stage 2) and in its mold:
//! one path for the window's process and the daemon, each command ending in the function the current app ends in, and every refusal with a
//! [`Reason`]. Who may send which command is the daemon's `policy` (ADR 0064).

use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

use moe_acp::AgentKind;
use moe_core::permrules::MODES;
use moe_core::tasks::view::TaskItem;
use moe_proto::{Account, Command, Composer, ContextPart, ContextUse, DirListing, Draft, Engine, ErrorCode, FoundItems, IdleCompactState, Markdown, Mentions, ModelOpt, Places, ProtoError, QueuedAction, QueuedMessage, Reason, Reply, RequestId, TaskOutput, Watch};

use crate::client_write::{Answer, refuse};
use crate::bots;
use crate::files::{self, DirRefusal};
use crate::host::Host;
use crate::hub::Hub;
use crate::participants::{self, Mentionable};
use crate::queue::{QueueAction, QueueDone};
use crate::run_task::{self, remote, status};
use crate::session::{Session, models_or};
use crate::sessions::{RetryRefusal, RewindRefusal, UserMessage, user_message};
use crate::watchers::Owner;

/// In seconds.
const DAY: i64 = 24 * 60 * 60;

/// How much of a task's log one answer carries: its end, where the result is.
const OUTPUT_MAX: u64 = 256 * 1024;

/// What a job made off the actor leaves to do on it.
type Then = Box<dyn FnOnce(&mut Host) -> Answer + Send>;
/// Files or git, off the actor's thread.
type Job = Box<dyn FnOnce() -> Then + Send>;

/// The commands this module answers.
pub(crate) fn is_talk_command(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::ListDir { .. }
            | Command::GetComposer { .. }
            | Command::FindInSession { .. }
            | Command::FindMentions { .. }
            | Command::ListTasks { .. }
            | Command::ReadTaskOutput { .. }
            | Command::ListPlaces { .. }
            | Command::SymbolMap { .. }
            | Command::ForkSessionAt { .. }
            | Command::RewindSession { .. }
            | Command::RetryMessage { .. }
            | Command::EditMessage { .. }
            | Command::OpenArtifact { .. }
            | Command::CancelTask { .. }
            | Command::CancelWatch { .. }
            | Command::ActOnQueued { .. }
            | Command::SetSessionModel { .. }
            | Command::SetPermMode { .. }
            | Command::SetContract { .. }
            | Command::ClearSession { .. }
            | Command::RememberRule { .. }
            | Command::SetTaskPlace { .. }
            | Command::RunProjectHere { .. }
            | Command::SendSuggestion { .. }
            | Command::AnswerPlan { .. }
            | Command::WakeSession { .. }
            | Command::MigrateSession { .. }
    )
}

/// Where the answer to one command goes.
struct To {
    hub: Hub,
    cid: u64,
    id: RequestId,
    kind: &'static str,
}

impl To {
    fn answer(self, r: Answer) {
        if let Err(e) = &r {
            tracing::info!(id = %self.id, kind = self.kind, code = ?e.code, reason = ?e.reason, message = %e.message, "client command refused");
        }
        self.hub.reply(self.cid, self.id, r, u64::try_from(moe_db::now()).unwrap_or(0) * 1000);
    }
}

fn not_a_message() -> ProtoError {
    refuse(ErrorCode::NotFound, Reason::MessageNotFound, "there is no message of the user there")
}

fn queued_gone() -> ProtoError {
    refuse(ErrorCode::Conflict, Reason::QueuedGone, "the message left the queue or is changing already")
}

fn no_task() -> ProtoError {
    refuse(ErrorCode::NotFound, Reason::TaskNotFound, "the session has no such task")
}

fn agent(code: &str) -> Result<AgentKind, ProtoError> {
    AgentKind::from_code(code).ok_or_else(|| refuse(ErrorCode::BadRequest, Reason::EngineUnknown, "no such agent"))
}

fn offered<'a>(models: &'a [ModelOpt], id: &str) -> Result<&'a ModelOpt, ProtoError> {
    models.iter().find(|m| m.id == id).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::ModelNotFound, "the agent does not offer this model"))
}

impl Host {
    /// Answers `cmd` through the mailbox, so the sessions are republished and the followers told after it. Files and git run off this thread.
    pub(crate) fn serve_talk_command(&mut self, hub: &Hub, cid: u64, id: RequestId, cmd: Command) {
        let to = To { hub: hub.clone(), cid, id, kind: cmd.kind() };
        let Some(me) = self.mailbox.clone() else {
            return to.answer(Err(ProtoError::new(ErrorCode::Internal, "moe is closing")));
        };
        match self.talk_job(&cmd) {
            Err(e) => to.answer(Err(e)),
            Ok(Some(job)) => self
                .runtime
                .spawn(async move {
                    let then = smol::unblock(job).await;
                    me.post_named("talk_command", move |h| {
                        let r = then(h);
                        to.answer(r);
                    });
                })
                .detach(),
            Ok(None) => me.post_named("talk_command", move |h| h.talk(to, cmd)),
        }
    }

    /// The part of the command that reads files or asks git, when it has one.
    fn talk_job(&self, cmd: &Command) -> Result<Option<Job>, ProtoError> {
        Ok(Some(match cmd {
            Command::ListDir { path } => {
                let (path, roots) = (PathBuf::from(path), self.sessions.iter().map(|s| s.cwd.clone()).collect::<Vec<_>>());
                Box::new(move || {
                    let r = files::list_dir(&path, &roots).map(|entries| DirListing { entries }.into()).map_err(|e| match e {
                        DirRefusal::Outside => refuse(ErrorCode::Forbidden, Reason::OutsideSession, "only folders inside a session's folder are listed"),
                        DirRefusal::Missing => refuse(ErrorCode::NotFound, Reason::FolderMissing, "no such folder"),
                    });
                    Box::new(move |_| r)
                })
            }
            Command::FindMentions { session_id, query } => {
                let (sid, dir, query) = (self.sid(session_id)?, self.cwd_of(session_id)?, query.clone());
                if self.session(sid).is_some_and(|s| self.is_group_chat(s)) {
                    let items = participants::matching(&self.mentionable(), &query, &self.i18n.t("group-badge-project"), &self.i18n.t("group-badge-fujoshi"));
                    return Ok(Some(Box::new(move || Box::new(move |_| Ok(Mentions { items }.into())))));
                }
                let bots: Vec<String> = bots::matching(&bots::all(&self.bots), &query).into_iter().map(|b| b.name.clone()).collect();
                let badge = self.i18n.t("bot-badge");
                // Who has a name here, by any word of it.
                let words = query.to_lowercase();
                let fits = |name: &str| name.to_lowercase().split(' ').any(|w| w.starts_with(&words));
                let named = self.project_of(sid).map_or_default(|p| self.named_agents(&p));
                let agent = self.i18n.t("agent-badge");
                let agents: Vec<moe_core::Cmd> = named.into_iter().filter(|(n, id)| *id != sid && fits(n)).map(|(name, _)| moe_core::Cmd { name, description: agent.clone(), hint: String::new() }).collect();
                Box::new(move || {
                    let bots: Vec<&str> = bots.iter().map(String::as_str).collect();
                    let files = files::mentions(&dir, &bots, &query, &badge);
                    let items = agents.into_iter().chain(files).collect();
                    Box::new(move |_| Ok(Mentions { items }.into()))
                })
            }
            Command::SymbolMap { session_id } => {
                let dir = self.cwd_of(session_id)?;
                Box::new(move || {
                    let markdown = files::symbol_map(&dir);
                    Box::new(move |_| Ok(Markdown { markdown }.into()))
                })
            }
            Command::ReadTaskOutput { session_id, task } => {
                let log = self.task_log(session_id, task)?;
                Box::new(move || {
                    let r = tail(&log).map(Reply::from).map_err(|e| refuse(ErrorCode::Internal, Reason::SystemFailed, e.to_string()));
                    Box::new(move |_| r)
                })
            }
            Command::ForkSessionAt { session_id, index } => {
                let (sid, dir, index) = (self.sid(session_id)?, self.cwd_of(session_id)?, *index);
                Box::new(move || {
                    let branch = crate::session::git_branch(&dir);
                    Box::new(move |h| {
                        // `fork_seed` clamps the index; a client that names no item is told so.
                        h.session(sid).filter(|s| index < s.t.items.len()).ok_or_else(not_a_message)?;
                        let new = h.fork_session(sid, Some(index), branch).ok_or_else(not_a_message)?;
                        Ok(h.started(new))
                    })
                })
            }
            _ => return Ok(None),
        }))
    }

    /// The commands whose answer comes after the agent or git had its say; the others are answered at once.
    fn talk(&mut self, to: To, cmd: Command) {
        match cmd {
            Command::RewindSession { session_id, index, files } => match self.sid(&session_id) {
                Err(e) => to.answer(Err(e)),
                Ok(sid) => self.rewind(sid, index, files, move |h, r| {
                    to.answer(match r {
                        Ok(message) => Ok(h.draft(message)),
                        Err(RewindRefusal::NotAMessage) => Err(not_a_message()),
                        Err(RewindRefusal::NoCheckpoint) => Err(refuse(ErrorCode::NotFound, Reason::CheckpointMissing, "this message has no saved copy of the files")),
                        Err(RewindRefusal::Files(e)) => Err(refuse(ErrorCode::Conflict, Reason::FilesNotRestored, e)),
                    });
                }),
            },
            Command::ActOnQueued { session_id, message, action } => match self.sid(&session_id) {
                Err(e) => to.answer(Err(e)),
                Ok(sid) => {
                    let action = match action {
                        QueuedAction::SendNow => QueueAction::SendNow,
                        QueuedAction::Edit => QueueAction::Edit,
                        QueuedAction::Remove => QueueAction::Remove,
                    };
                    self.queue_action(sid, message, action, move |h, done| {
                        to.answer(match done {
                            QueueDone::Done(None) => Ok(Reply::Ack),
                            QueueDone::Done(Some(m)) => Ok(h.draft((m.text, m.images, m.files))),
                            QueueDone::Gone => Err(queued_gone()),
                            QueueDone::Refused { .. } => Err(refuse(ErrorCode::Conflict, Reason::AgentRefused, "the agent kept the message")),
                        });
                    });
                }
            },
            cmd @ Command::RunProjectHere { .. } => {
                let (r, hub) = (self.talk_now(&cmd), to.hub.clone());
                let chosen = r.is_ok();
                to.answer(r);
                // The other windows, and a phone, start the next conversation where this one says.
                if chosen {
                    hub.account_changed(u64::try_from(moe_db::now()).unwrap_or(0) * 1000);
                }
            }
            cmd => to.answer(self.talk_now(&cmd)),
        }
    }

    fn talk_now(&mut self, cmd: &Command) -> Answer {
        match cmd {
            Command::GetComposer { session_id } => self.composer(session_id),
            Command::FindInSession { session_id, query } => {
                let (sid, q) = (self.sid(session_id)?, query.trim().to_lowercase());
                let items = self.session(sid).map(|s| &s.t.items).filter(|_| !q.is_empty());
                let indexes = items.map_or_default(|items| items.iter().enumerate().filter(|(_, it)| moe_core::search::item_matches(it, &q)).map(|(i, _)| i).collect());
                Ok(FoundItems { indexes }.into())
            }
            Command::ListTasks { session_id } => {
                let sid = self.sid(session_id)?;
                let (key, card) = self.session(sid).map_or_default(|s| (s.key.clone(), s.card_id));
                let mut tasks = status::view().of_session(&key, card);
                // Where the log lives is the Host's business: `ReadTaskOutput` reads it.
                tasks.mine.iter_mut().for_each(|t| t.log = None);
                Ok(tasks.into())
            }
            Command::ListPlaces { project } => {
                let p = self.listed(project)?;
                Ok(Places { system: std::env::consts::OS.into(), machines: remote::known(), task_machine: crate::orchestra::environment(&p) }.into())
            }
            Command::RetryMessage { session_id, index } => {
                let sid = self.sid(session_id)?;
                self.retry_message(sid, *index).map_err(|e| match e {
                    RetryRefusal::NotAMessage => not_a_message(),
                    RetryRefusal::Running => refuse(ErrorCode::Conflict, Reason::TurnRunning, "the agent is working; wait for it to finish"),
                })?;
                Ok(Reply::Ack)
            }
            Command::EditMessage { session_id, index } => {
                let sid = self.sid(session_id)?;
                let message = self.session(sid).and_then(|s| user_message(&s.t, *index)).ok_or_else(not_a_message)?;
                Ok(self.draft(message))
            }
            Command::OpenArtifact { session_id, artifact, version } => self.open_artifact(session_id, artifact, *version),
            Command::CancelTask { session_id, task } => self.cancel_task(session_id, task),
            Command::CancelWatch { session_id, watch } => {
                let sid = self.sid(session_id)?;
                let key = self.session(sid).map_or_default(|s| s.key.clone());
                self.watcher_remove_of(&Owner::Session { key }, watch).map_err(|e| refuse(ErrorCode::NotFound, Reason::WatcherNotFound, e))?;
                Ok(Reply::Ack)
            }
            Command::SetSessionModel { session_id, agent, model, effort, script, stop } => self.set_session_model(session_id, agent.as_deref(), model.as_ref(), effort.as_ref(), *script, *stop),
            Command::SetPermMode { session_id, mode } => {
                let sid = self.sid(session_id)?;
                if !MODES.contains(&mode.as_str()) {
                    return Err(refuse(ErrorCode::BadRequest, Reason::ModeNotFound, "no such permission mode"));
                }
                self.set_session_mode(sid, mode);
                self.save(sid);
                Ok(Reply::Ack)
            }
            Command::SetContract { session_id, files } => self.client_contract(session_id, files),
            Command::ClearSession { session_id } => {
                let sid = self.sid(session_id)?;
                self.clear_session(sid);
                Ok(Reply::Ack)
            }
            Command::RememberRule { session_id, rule } => {
                let dir = self.cwd_of(session_id)?;
                if rule.trim().is_empty() {
                    return Err(refuse(ErrorCode::BadRequest, Reason::EmptyRule, "the rule is empty"));
                }
                match crate::memory::append_rule(&dir, rule) {
                    Ok(true) => Ok(Reply::Ack),
                    Ok(false) => Err(refuse(ErrorCode::Conflict, Reason::RuleExists, "the memory has this rule already")),
                    Err(e) => Err(refuse(ErrorCode::Internal, Reason::SystemFailed, e.to_string())),
                }
            }
            Command::SetTaskPlace { project, machine } => {
                let p = self.listed(project)?;
                if machine.as_ref().is_some_and(|m| !remote::known().contains(m)) {
                    return Err(refuse(ErrorCode::NotFound, Reason::MachineNotFound, "no such machine in the user's list"));
                }
                crate::orchestra::set_environment(&p, machine.as_deref());
                Ok(Reply::Ack)
            }
            Command::RunProjectHere { project, at } => {
                let p = self.listed(project)?;
                // The newest holds, so one from far ahead would hold for good. The clocks of two computers are not a day apart.
                if *at > moe_db::now().saturating_add(DAY) {
                    return Err(ProtoError::new(ErrorCode::BadRequest, "the time of the choice is not here yet"));
                }
                crate::repository::choose(&p, *at);
                Ok(Reply::Ack)
            }
            Command::SendSuggestion { session_id, index } => {
                let sid = self.sid(session_id)?;
                if !self.send_suggestion(sid, *index) {
                    return Err(refuse(ErrorCode::NotFound, Reason::SuggestionGone, "there is no suggestion to send there"));
                }
                Ok(Reply::Ack)
            }
            Command::AnswerPlan { session_id, index, go, message, picks } => {
                let sid = self.sid(session_id)?;
                self.answer_shown_plan(sid, (session_id, *index), *go, message, picks.clone()).map(|()| Reply::Ack)
            }
            Command::WakeSession { session_id } => {
                let sid = self.sid(session_id)?;
                if self.session(sid).and_then(|s| self.sleep_until_of(s)).is_none() {
                    return Err(refuse(ErrorCode::Conflict, Reason::NotAsleep, "the agent is not asleep"));
                }
                self.wake_now(sid);
                Ok(Reply::Ack)
            }
            Command::MigrateSession { session_id, agent, account, model } => self.client_migrate(session_id, agent, account.as_ref(), model.as_ref()),
            other => Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not a conversation command", other.kind()))),
        }
    }

    /// A chat of the Chat tab, where the user, the Fujoshi and the projects talk (card #647).
    pub(crate) fn is_group_chat(&self, s: &Session) -> bool {
        s.parent.is_none() && s.role == "chat" && s.cwd == crate::settings::data_dir().join("chats")
    }

    /// The projects a message in a group chat may call, by the name the sidebar shows.
    pub fn mentionable(&self) -> Vec<Mentionable> {
        self.projects.iter().map(|p| Mentionable { path: p.clone(), name: self.project_name(p) }).collect()
    }

    fn cwd_of(&self, key: &str) -> Result<PathBuf, ProtoError> {
        let sid = self.sid(key)?;
        Ok(self.session(sid).map_or_default(|s| s.cwd.clone()))
    }

    /// The message for a composer; its images wait here for the `Send` that names them.
    fn draft(&mut self, (text, images, files): UserMessage) -> Reply {
        Draft { text, images: images.into_iter().map(|i| self.stash_image(i)).collect(), files }.into()
    }

    fn context_of(&self, s: &crate::session::Session) -> ContextUse {
        let (used, size) = s.t.context_use();
        let limits = self.limits_for(s.agent, s.profile_id.as_deref());
        let idle = s.idle_compact_state(self.idle_compaction_enabled, limits, std::time::SystemTime::now());
        let u = &s.t.usage;
        ContextUse {
            used,
            size,
            parts: s.t.context.iter().flat_map(|c| &c.categories).map(|(name, tokens, kind)| ContextPart { name: name.clone(), tokens: *tokens, kind: kind.clone() }).collect(),
            idle: Some(idle).filter(|i| *i != IdleCompactState::Inactive),
            limits: limits.into_iter().flat_map(crate::limits::PlanLimits::windows).collect(),
            cost: u.cost.clone(),
            tokens: u.tokens,
            turns: u.turns,
            secs: u.agent_secs + s.turn_started.map_or(0, |t| t.elapsed().as_secs()),
        }
    }

    fn composer(&self, key: &str) -> Answer {
        let sid = self.sid(key)?;
        let s = self.session(sid).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::SessionNotFound, "no such session"))?;
        let engine = |a: AgentKind| Engine {
            agent: a.code().into(),
            name: a.name().into(),
            models: if a == s.agent { models_or(&s.models, || self.models_for(a)) } else { self.models_for(a) },
            accounts: self.agent_profiles.iter().filter(|p| p.agent_kind() == Some(a)).map(|p| Account { id: p.id.clone(), label: p.label.clone() }).collect(),
        };
        let queued = |m: &crate::session::PendingMessage| QueuedMessage { id: m.id, text: m.text.clone(), images: m.images.len(), pictures: m.images.clone(), files: m.files.len(), system: m.system.clone(), steering: m.steering, changing: m.changing };
        Ok(Composer {
            agent: s.agent.code().into(),
            account: s.profile_id.clone(),
            model: s.model.clone(),
            effort: s.effort.clone(),
            perm_mode: s.perm_mode.clone(),
            perm_modes: MODES.map(String::from).to_vec(),
            unstarted: s.unstarted(),
            engines: AgentKind::ALL.into_iter().map(engine).collect(),
            commands: moe_core::slash::with_builtin(moe_core::slash::own(|k| self.i18n.t(k)), &s.t.commands),
            suggestion: s.t.suggestion.clone(),
            asleep_until: self.sleep_until_of(s),
            queued: s.queued.iter().map(queued).collect(),
            watches: self.watchers_of_session(&s.key).into_iter().map(|w| Watch { id: w.id, target: w.target, state: w.state.into() }).collect(),
            branch: s.branch_name.clone(),
            context: Some(self.context_of(s)),
            // One that began keeps what it has where the engine cannot change it: without the script there is nothing to choose.
            script: Some(crate::script_only::of(&s.key, s.t.resume.is_none())).filter(|on| *on || s.unstarted() || crate::script_only::changes(s.agent)),
        }
        .into())
    }

    fn open_artifact(&self, key: &str, artifact: &str, version: Option<u32>) -> Answer {
        let sid = self.sid(key)?;
        let a = self.session(sid).and_then(|s| s.t.artifact(artifact, version)).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::ArtifactNotFound, "no such artifact in this session"))?;
        if !a.opens_in_browser() {
            return Err(refuse(ErrorCode::BadRequest, Reason::ArtifactNotOpenable, "only an HTML or SVG artifact opens in the browser"));
        }
        // Tests never open a window on the machine that runs them.
        moe_core::artifact::browser_file(&a.content, &a.kind)
            .and_then(|file| if cfg!(any(test, feature = "test-support")) { Ok(()) } else { crate::platform::open_path(file.as_os_str()) })
            .map_err(|e| refuse(ErrorCode::Internal, Reason::SystemFailed, e.to_string()))?;
        Ok(Reply::Ack)
    }

    /// A check of Moe's own for the session's card, or a run as the item shows it.
    fn shown_task(&self, sid: u64, task: &str) -> Option<TaskItem> {
        let s = self.session(sid)?;
        status::view().of_session(&s.key, s.card_id).mine.into_iter().find(|t| t.id == task)
    }

    /// A run of this very session (never another one's: a client names the session it sees).
    pub(crate) fn run_of(&self, sid: u64, task: &str) -> Option<moe_core::tasks::record::Record> {
        let key = &self.session(sid)?.key;
        run_task::tracked().into_iter().find(|r| r.id == task && r.session.as_ref() == Some(key))
    }

    fn task_log(&self, key: &str, task: &str) -> Result<PathBuf, ProtoError> {
        let sid = self.sid(key)?;
        let log = self.run_of(sid, task).map(|r| r.log).or_else(|| self.shown_task(sid, task)?.log);
        log.map(PathBuf::from).ok_or_else(no_task)
    }

    fn cancel_task(&self, key: &str, task: &str) -> Answer {
        let sid = self.sid(key)?;
        let Some(run) = self.run_of(sid, task) else {
            return Err(if self.shown_task(sid, task).is_some() { refuse(ErrorCode::Conflict, Reason::TaskNotCancellable, "Moe's own checks are not cancelled here") } else { no_task() });
        };
        if run.state.ended() {
            return Err(refuse(ErrorCode::Conflict, Reason::TaskNotCancellable, "the task ended already"));
        }
        if !run_task::cancel(task) {
            return Err(refuse(ErrorCode::Internal, Reason::SystemFailed, "the task could not be told to stop"));
        }
        Ok(Reply::Ack)
    }

    /// All of it is checked before anything changes.
    fn set_session_model(&mut self, key: &str, to: Option<&str>, model: Option<&String>, effort: Option<&String>, script: Option<bool>, stop: bool) -> Answer {
        let sid = self.sid(key)?;
        let Some(s) = self.session(sid) else { return Err(refuse(ErrorCode::NotFound, Reason::SessionNotFound, "no such session")) };
        let to = to.map(agent).transpose()?.filter(|a| *a != s.agent);
        if to.is_some() && !s.unstarted() {
            return Err(refuse(ErrorCode::Conflict, Reason::AlreadyStarted, "the agent ran already; migrate the session to change it"));
        }
        let models = to.map_or_else(|| models_or(&s.models, || self.models_for(s.agent)), |a| self.models_for(a));
        // What is not given stays, but an engine's model says nothing to another one.
        let (old_model, old_effort) = if to.is_some() { (None, None) } else { (s.model.clone(), s.effort.clone()) };
        let model = match model {
            Some(m) => Some(offered(&models, m)?.id.clone()),
            None => old_model,
        };
        if let Some(e) = effort {
            let takes = |m: &ModelOpt| m.efforts.contains(e);
            let ok = model.as_ref().map_or_else(|| models.iter().any(takes), |id| models.iter().find(|m| m.id == *id).is_none_or(takes));
            if !ok {
                return Err(refuse(ErrorCode::BadRequest, Reason::EffortNotFound, "the model does not take this effort"));
            }
        }
        if let Some(on) = script {
            let now = crate::script_only::of(&s.key, s.t.resume.is_none());
            if now != on && !s.unstarted() && !crate::script_only::changes(s.agent) {
                return Err(refuse(ErrorCode::Conflict, Reason::AlreadyStarted, "a conversation of Antigravity keeps the tools it began with"));
            }
            // The agent stops to change its tools.
            if s.working() || s.idle_compacting {
                return Err(refuse(ErrorCode::Conflict, Reason::TurnRunning, "the agent is working; wait for it to finish"));
            }
            let left = s.t.running_titles();
            let changes = now != on || self.agent_is_old(sid);
            if !stop && !left.is_empty() && changes {
                return Err(refuse(ErrorCode::Conflict, Reason::WorkInBackground, left.join("\n")));
            }
        }
        if let Some(a) = to {
            self.set_session_agent(sid, a, models);
        }
        self.set_session_choice(sid, &model, &effort.cloned().or(old_effort));
        if let Some(on) = script {
            // The same tools again, for an agent of an older Moe: the ones it has now.
            let same = self.session(sid).is_some_and(|s| crate::script_only::of(&s.key, s.t.resume.is_none()) == on);
            if !same || !self.renew_agent(sid) {
                self.set_session_script(sid, on);
            }
        }
        self.save(sid);
        Ok(Reply::Ack)
    }

    fn client_migrate(&mut self, key: &str, to: &str, account: Option<&String>, model: Option<&String>) -> Answer {
        let sid = self.sid(key)?;
        let to = agent(to)?;
        if account.is_some_and(|id| !self.agent_profiles.iter().any(|p| p.id == *id && p.agent_kind() == Some(to))) {
            return Err(refuse(ErrorCode::NotFound, Reason::AccountNotFound, "the agent has no such account"));
        }
        let Some(s) = self.session(sid) else { return Err(refuse(ErrorCode::NotFound, Reason::SessionNotFound, "no such session")) };
        if let Some(m) = model {
            let own = if s.agent == to { offered(&s.models, m).ok() } else { None };
            if own.is_none() {
                offered(&self.models_for(to), m)?;
            }
        }
        if s.agent == to && s.profile_id.as_ref() == account && model.is_none_or(|m| s.model.as_ref() == Some(m)) {
            return Err(refuse(ErrorCode::Conflict, Reason::NothingToChange, "the session is there already"));
        }
        self.migrate_session(sid, to, account.cloned(), model.cloned());
        Ok(Reply::Ack)
    }
}

/// The end of a log. One that was not written yet is empty.
fn tail(log: &Path) -> std::io::Result<TaskOutput> {
    let mut f = match std::fs::File::open(log) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(TaskOutput { text: String::new(), truncated: false }),
        Err(e) => return Err(e),
    };
    let len = f.metadata()?.len();
    let truncated = len > OUTPUT_MAX;
    f.seek(SeekFrom::Start(len.saturating_sub(OUTPUT_MAX)))?;
    let mut bytes = Vec::new();
    f.take(OUTPUT_MAX).read_to_end(&mut bytes)?;
    // The first line of a cut log is half a line.
    let from = if truncated { bytes.iter().position(|b| *b == b'\n').map_or(0, |i| i + 1) } else { 0 };
    Ok(TaskOutput { text: String::from_utf8_lossy(&bytes[from..]).into_owned(), truncated })
}
