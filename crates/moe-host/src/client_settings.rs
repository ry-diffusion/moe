//! The settings a client reads and writes (card MOE-1224, stage 7 of the Rune app): the preferences, the accounts, the bots, the permission
//! rules and the rules files. The path is the one of [`client_panels`](crate::client_panels). A value the setting does not take is refused
//! with its [`Reason`] before anything is written. The rules live where the current app uses them too; what its window keeps in memory it
//! hears of by [`UiEffect::Preference`], or it would write its old value back. Who may send which command is the daemon's `policy`: the
//! writes are for the host's own computer only (ADR 0049 section 7.12).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;

use moe_acp::AgentKind;
use moe_core::Level;
use moe_core::grade::{GRADES, spare_of};
use moe_core::permrules::PermRule;
use moe_core::sleep::LimitMode;
use moe_i18n::Lang;
use moe_proto::{AccountEdit, AccountInfo, Accounts, BotEdit, BotView, Command, EngineAccounts, ErrorCode, PlanWindow, Preference, Preferences, ProtoError, Reason, Reply, RequestId, RuleFileInfo, RuleFileText, RuleFiles, TeamPick};
use serde_json::Value;

use crate::accounts;
use crate::actor::HostHandle;
use crate::agent_event::UiEffect;
use crate::attribution;
use crate::bots::{self, Bot, BotError, BotTools};
use crate::client_board::{closing, on};
use crate::client_write::{Answer, refuse};
use crate::host::Host;
use crate::hub::Hub;
use crate::keep_awake::KeepAwakeMode;
use crate::limits::PlanLimits;
use crate::moving;
use crate::jobserver;
use crate::orchestra::{self, gates, heavy, notices, picks};
use crate::rule_files::{self, Saved};
use crate::run_task;
use crate::script_only;
use crate::settings::{self, APPEARANCES, CHAT_STYLES, Settings, THINKING_DISPLAYS};

/// The biggest rules file a client edits: its text, twice, inside a frame of the connection (ADR 0104).
const FILE_MAX: usize = 384 * 1024;

/// The commands this module answers.
pub(crate) fn is_settings_command(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::GetPreferences
            | Command::SetPreference { .. }
            | Command::ListAccounts
            | Command::EditAccounts { .. }
            | Command::EditBots { .. }
            | Command::EditPermissions { .. }
            | Command::ListRuleFiles
            | Command::GetRuleFile { .. }
            | Command::SetRuleFile { .. }
    )
}

impl Host {
    /// Answers `cmd` when its work is done, as [`Host::serve_board_command`] does.
    pub(crate) fn serve_settings_command(&mut self, hub: &Hub, cid: u64, id: RequestId, cmd: Command) {
        let ts = || u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
        let Some(me) = self.mailbox.clone() else { return hub.reply(cid, id, Err(closing()), ts()) };
        let hub = hub.clone();
        self.runtime
            .spawn(async move {
                let r = settings_command(&me, &cmd).await;
                if let Err(e) = &r {
                    tracing::info!(%id, kind = cmd.kind(), code = ?e.code, reason = ?e.reason, message = %e.message, "settings command refused");
                }
                let moves = r.is_ok() && matches!(cmd, Command::SetPreference { preference: Preference::MoveConversations(_) });
                me.post_named("settings_command", move |_| {
                    hub.reply(cid, id, r, ts());
                    if moves {
                        hub.moves_changed(ts());
                    }
                });
            })
            .detach();
    }

    fn bot_views(&self) -> Vec<BotView> {
        let view = |b: Bot| BotView { id: b.id, name: b.name, avatar: b.avatar, agent: b.agent, account: b.profile_id, instructions: b.instructions, board: b.tools == BotTools::Board, builtin: b.builtin };
        bots::all(&self.bots).into_iter().map(view).collect()
    }

    fn edit_bot(&mut self, edit: BotEdit) -> Result<(), ProtoError> {
        let gone = || refuse(ErrorCode::NotFound, Reason::BotNotFound, "no such bot, or a built-in one");
        let mut list = self.bots.clone();
        let at = |list: &[Bot], id: &str| list.iter().position(|b| b.id == id).ok_or_else(gone);
        match edit {
            BotEdit::Delete { id } => {
                list.remove(at(&list, &id)?);
            }
            BotEdit::Save { bot } => {
                let agent = bot.agent.as_deref().map(engine).transpose()?;
                if let Some(id) = &bot.account
                    && !self.agent_profiles.iter().any(|p| p.id == *id && p.agent_kind() == agent)
                {
                    return Err(refuse(ErrorCode::NotFound, Reason::AccountNotFound, "the engine has no such account"));
                }
                let new = Bot { id: String::new(), name: bot.name, avatar: bot.avatar.trim().into(), agent: bot.agent, profile_id: bot.account, instructions: bot.instructions, tools: if bot.board { BotTools::Board } else { BotTools::None }, builtin: false };
                if bot.id.is_empty() {
                    list.push(new);
                } else {
                    let i = at(&list, &bot.id)?;
                    list[i] = new;
                }
            }
        }
        self.set_bots(list).map_err(|e| {
            let (code, reason) = match &e {
                BotError::NoName => (ErrorCode::BadRequest, Reason::EmptyName),
                BotError::BadName => (ErrorCode::BadRequest, Reason::NameInvalid),
                BotError::Duplicate(_) => (ErrorCode::Conflict, Reason::NameTaken),
                BotError::TooMany => (ErrorCode::Conflict, Reason::TooMany),
            };
            refuse(code, reason, e.to_string())
        })
    }

    fn edit_permissions(&mut self, remove: Option<PermRule>, add: Option<PermRule>) -> Result<(), ProtoError> {
        if remove.is_none() && add.is_none() {
            return Err(refuse(ErrorCode::BadRequest, Reason::NothingToChange, "the command names no rule"));
        }
        let add = add.map(|r| r.cleaned().ok_or_else(|| refuse(ErrorCode::BadRequest, Reason::EmptyName, "a rule needs a tool"))).transpose()?;
        // A rule of a project that left the list stays editable, so only a new scope is looked up.
        if let Some(project) = add.as_ref().and_then(|r| r.project.as_deref())
            && remove.as_ref().and_then(|r| r.project.as_deref()) != Some(project)
        {
            self.listed(project)?;
        }
        let mut rules = self.perm_rules.clone();
        let mut at = rules.len();
        if let Some(r) = remove {
            at = rules.iter().position(|x| *x == r).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::PermissionNotFound, "no such permission rule"))?;
            rules.remove(at);
        }
        if let Some(r) = add.filter(|r| !rules.contains(r)) {
            rules.insert(at, r);
        }
        self.set_perm_rules(rules);
        Ok(())
    }
}

/// One of the commands of [`is_settings_command`], for a client or for the interface in the same process.
pub async fn settings_command(h: &HostHandle, cmd: &Command) -> Answer {
    match cmd.clone() {
        Command::GetPreferences => preferences(h).await.map(Into::into),
        Command::SetPreference { preference } => set_preference(h, preference).await.map(|()| Reply::Ack),
        Command::ListAccounts => {
            let (profiles, limits) = on(h, |h| Ok((h.agent_profiles.clone(), h.profile_limits.clone()))).await?;
            let engines = smol::unblock(move || {
                let left = |agent, id: Option<&str>| windows(crate::board::pick_limits(&limits, agent, id));
                let view = |mut e: accounts::EngineLook| {
                    let account = |p: &accounts::AgentProfile| {
                        let signed_in = e.profiles.iter_mut().find(|(id, _)| *id == p.id).and_then(|(_, who)| who.take());
                        AccountInfo { id: p.id.clone(), label: p.label.clone(), signed_in, limits: left(e.agent, Some(&p.id)) }
                    };
                    let accounts = profiles.iter().filter(|p| p.agent_kind() == Some(e.agent)).map(account).collect();
                    EngineAccounts {
                        agent: e.agent.code().into(),
                        name: e.agent.name().into(),
                        install: e.path.is_none().then(|| accounts::install_command(e.agent).into()),
                        sign_in: (e.path.is_some() && e.signed_in.is_none()).then(|| accounts::sign_in_command(e.agent).into()),
                        path: e.path,
                        signed_in: e.signed_in,
                        limits: left(e.agent, None),
                        many: accounts::AgentProfile::env_var(e.agent).is_some(),
                        signs: attribution::engine_honours(e.agent),
                        accounts,
                    }
                };
                accounts::look(&profiles).into_iter().map(view).collect()
            })
            .await;
            Ok(Accounts { engines }.into())
        }
        Command::EditAccounts { edit } => {
            let gone = || refuse(ErrorCode::NotFound, Reason::AccountNotFound, "no such account");
            let sign_in = match edit {
                AccountEdit::Add { agent, label } => {
                    let agent = engine(&agent)?;
                    on(h, move |h| h.add_agent_profile(agent, label.map(|l| l.trim().to_string())).ok_or_else(|| refuse(ErrorCode::BadRequest, Reason::OneAccountOnly, "this engine has one account only"))).await?
                }
                AccountEdit::SignIn { id } => on(h, move |h| h.agent_profiles.iter().find(|p| p.id == id).cloned().ok_or_else(gone)).await?,
                AccountEdit::Remove { id } => return on(h, move |h| if h.remove_agent_profile(&id) { Ok(Reply::Ack) } else { Err(gone()) }).await,
            };
            smol::unblock(move || accounts::launch_profile_login(&sign_in)).await.map_err(|e| failed(&e))?;
            Ok(Reply::Ack)
        }
        Command::EditBots { edit } => on(h, move |h| h.edit_bot(edit).map(|()| Reply::Ack)).await,
        Command::EditPermissions { remove, add } => on(h, move |h| h.edit_permissions(remove, add).map(|()| Reply::Ack)).await,
        Command::ListRuleFiles => {
            let projects = on(h, |h| Ok(h.projects.clone())).await?;
            let info = |f: rule_files::RuleFile| RuleFileInfo { exists: f.path.is_file(), path: f.path.display().to_string(), project: f.project.map(|p| p.display().to_string()) };
            Ok(smol::unblock(move || RuleFiles { files: rule_files::rule_files(&settings::home_dir(), &projects).into_iter().map(info).collect() }).await.into())
        }
        Command::GetRuleFile { path } => {
            let file = rule_file(h, &path).await?;
            let text = smol::unblock(move || rule_files::read(&file)).await.map_err(|e| failed(&e))?;
            small(text.as_deref())?;
            Ok(RuleFileText { path, text }.into())
        }
        Command::SetRuleFile { path, text, opened, force } => {
            let file = rule_file(h, &path).await?;
            small(Some(&text))?;
            match smol::unblock(move || rule_files::save(&file, &text, opened.as_deref(), force)).await.map_err(|e| failed(&e))? {
                Saved::Done => Ok(Reply::Ack),
                Saved::Conflict => Err(refuse(ErrorCode::Conflict, Reason::FileChanged, "the file changed after it was opened")),
            }
        }
        other => Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not a settings command", other.kind()))),
    }
}

fn failed(e: &std::io::Error) -> ProtoError {
    refuse(ErrorCode::Internal, Reason::SystemFailed, e.to_string())
}

fn invalid(what: &str) -> ProtoError {
    refuse(ErrorCode::BadRequest, Reason::ValueInvalid, format!("{what} does not take this value"))
}

fn engine(code: &str) -> Result<AgentKind, ProtoError> {
    AgentKind::from_code(code).ok_or_else(|| refuse(ErrorCode::BadRequest, Reason::EngineUnknown, format!("no engine {code:?} (claude, codex or agy)")))
}

fn windows(limits: Option<&PlanLimits>) -> Vec<PlanWindow> {
    limits.into_iter().flat_map(PlanLimits::windows).collect()
}

/// A file of the list and no other: a client's text is never a path of its own.
async fn rule_file(h: &HostHandle, path: &str) -> Result<PathBuf, ProtoError> {
    let projects = on(h, |h| Ok(h.projects.clone())).await?;
    rule_files::rule_files(&settings::home_dir(), &projects).into_iter().map(|f| f.path).find(|p| p.as_os_str() == path).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::FileNotListed, "not one of the rules files"))
}

fn small(text: Option<&str>) -> Result<(), ProtoError> {
    if text.is_some_and(|t| t.len() > FILE_MAX) { Err(refuse(ErrorCode::BadRequest, Reason::FileTooLarge, "the file is too big to edit here")) } else { Ok(()) }
}

const WELCOMED: &str = "welcomed";

/// Whether a window begins by how to begin: nobody chose an engine or added a project here yet, or somebody asked to see it again.
fn welcome(chose: bool, projects: &[PathBuf]) -> bool {
    crate::store::setting(WELCOMED).map_or(!chose && projects.is_empty(), |said| said == "off")
}

/// Every value in force. A setting nobody chose is what the app starts with.
async fn preferences(h: &HostHandle) -> Result<Preferences, ProtoError> {
    // In order after every save queued before this.
    let stored = crate::store::call("read the settings", |db| db.setting("app")).await.ok_or_else(closing)?;
    let saved = smol::unblock(move || stored.map_or_else(Settings::load, |t| Settings::from_json(&t))).await;
    let chose = saved.agent.is_some();
    let (live, projects) = on(h, move |h| {
        let agent = saved.agent.as_deref().and_then(AgentKind::from_code).unwrap_or(AgentKind::Claude);
        let known = |v: Option<String>, all: &[&str]| v.filter(|v| all.contains(&v.as_str())).unwrap_or_else(|| all[0].into());
        let live = Preferences {
            language: h.i18n.lang.code().into(),
            appearance: known(saved.appearance, &APPEARANCES),
            chat_style: known(saved.chat_style, &CHAT_STYLES),
            group_column: saved.group_column.unwrap_or(false),
            keep_awake: h.keep_awake_mode.code().into(),
            thinking: saved.thinking.unwrap_or(false),
            thinking_display: known(Some(h.thinking_display.clone()), &THINKING_DISPLAYS),
            tasks_full: saved.tasks_full.unwrap_or(false),
            progress_in_header: saved.progress_in_header.unwrap_or(true),
            orchestrator_level: saved.level.as_deref().and_then(level).unwrap_or_default().code().into(),
            auto_archive: saved.auto_archive.unwrap_or(true),
            notifications: saved.notifications.unwrap_or(true),
            default_agent: agent.code().into(),
            limit_mode: h.limit_mode.code().into(),
            auto_continue: h.auto_continue,
            io_warning: saved.io_warning.unwrap_or(false),
            push: saved.push_url.is_some_and(|u| crate::push_url::valid_url(&u).is_ok()),
            start_design_tool: false,
            blast_radius: h.blast_radius.load(Relaxed),
            permissions: h.perm_rules.clone(),
            bots: h.bot_views(),
            ..Preferences::default()
        };
        // MOE-1587: what the screens say runs comes from what starts it.
        let next = Host::next_of(h.role_runs(None, picks::Role::Orchestrator, agent));
        let worker = orchestra::global_pick("worker_agent").as_deref().and_then(AgentKind::from_code);
        let model_on = |grade: &str| AgentKind::ALL.into_iter().map(|a| (a.code().to_string(), picks::profile_model(grade, a).unwrap_or_default())).collect();
        let live = Preferences {
            next: std::iter::once(("orchestrator".to_string(), next)).chain(worker.map(|a| ("worker".to_string(), picks::engine_only(a)))).collect(),
            profiles: GRADES.into_iter().map(|(g, _)| (g.to_string(), model_on(g))).collect(),
            dropped_model: picks::dropped_model(None),
            ..live
        };
        Ok((live, h.projects.clone()))
    })
    .await?;
    let (signature_commit, signature_pr) = attribution::global_texts();
    let of = |p: &PathBuf| p.display().to_string();
    Ok(Preferences {
        roles: roles(),
        signature: attribution::mode_of(None).into(),
        signature_commit,
        signature_pr,
        project_signatures: projects.iter().filter_map(|p| Some((of(p), attribution::project_override(p)?.code().to_string()))).collect(),
        run_task: run_task::enabled(),
        script_only: script_only::enabled(),
        unbatched_projects: projects.iter().filter(|p| !notices::batching_enabled(p)).map(of).collect(),
        notice_minutes: u32::try_from(notices::batch_minutes()).unwrap_or(u32::MAX),
        welcome: welcome(chose, &projects),
        ..live
    })
}

fn roles() -> BTreeMap<String, TeamPick> {
    let saved = |key: &str| TeamPick { agent: orchestra::global_pick(&format!("{key}_agent")), model: orchestra::global_pick(&format!("{key}_model")) };
    let chose = |g: &str, key: String| {
        let agent = orchestra::global_pick(&format!("{key}_agent"));
        let model = agent.as_deref().and_then(AgentKind::from_code).and_then(|a| picks::profile_model(g, a));
        (key, TeamPick { agent, model })
    };
    let grades = GRADES.into_iter().flat_map(|(g, _)| [chose(g, g.to_string()), chose(g, spare_of(g))]);
    grades.chain([("orchestrator".to_string(), saved("orch")), ("worker".to_string(), saved("worker"))]).collect()
}

fn level(code: &str) -> Option<Level> {
    Level::ALL.into_iter().find(|l| l.code() == code)
}

/// The prefix of a role's settings. The reviewer has none that is global.
fn known_grade(grade: &str) -> Result<&'static str, ProtoError> {
    picks::grade_named(grade).filter(|g| *g == grade).ok_or_else(|| refuse(ErrorCode::BadRequest, Reason::RoleUnknown, format!("no grade {grade:?}")))
}

fn role_key(role: &str) -> Result<&'static str, ProtoError> {
    settings::TEAM.iter().filter(|(_, k)| *k != "reviewer").find(|(r, _)| *r == role).map(|(_, k)| *k).ok_or_else(|| refuse(ErrorCode::BadRequest, Reason::RoleUnknown, format!("no role {role:?} (orchestrator or worker)")))
}

fn one_of(v: String, all: &[&str], what: &str) -> Result<Value, ProtoError> {
    if all.contains(&v.as_str()) { Ok(v.into()) } else { Err(invalid(what)) }
}

type Apply = Box<dyn FnOnce(&mut Host) + Send>;

/// The key of a setting the settings file holds, its value, and what changes in the running Host. `None`: it is stored elsewhere.
fn in_the_file(p: &Preference) -> Result<Option<(&'static str, Value, Apply)>, ProtoError> {
    let nothing = || -> Apply { Box::new(|_| {}) };
    Ok(Some(match p.clone() {
        Preference::Language(v) => {
            let lang = Lang::from_code(&v).filter(|l| l.code() == v).ok_or_else(|| invalid("the language"))?;
            ("lang", v.into(), Box::new(move |h| {
                h.plugins.set_lang(lang.code());
                h.set_lang(lang);
            }))
        }
        Preference::Appearance(v) => ("appearance", one_of(v, &APPEARANCES, "the appearance")?, nothing()),
        Preference::ChatStyle(v) => ("chat_style", one_of(v, &CHAT_STYLES, "the chat style")?, nothing()),
        Preference::GroupColumn(on) => ("group_column", on.into(), Box::new(move |h| {
            h.set_group_column(on);
            h.save_projects();
        })),
        Preference::KeepAwake(v) => {
            let mode = KeepAwakeMode::from_code(&v).ok_or_else(|| invalid("keeping the computer awake"))?;
            ("keep_awake", mode.code().into(), Box::new(move |h| {
                h.keep_awake_mode = mode;
                h.keep_awake_tick();
            }))
        }
        Preference::Thinking(on) => ("thinking", on.into(), nothing()),
        Preference::ThinkingDisplay(v) => ("thinking_display", one_of(v.clone(), &THINKING_DISPLAYS, "the reasoning")?, Box::new(move |h| h.thinking_display = v)),
        Preference::TasksFull(on) => ("tasks_full", on.into(), nothing()),
        Preference::ProgressInHeader(on) => ("progress_in_header", on.into(), nothing()),
        Preference::OrchestratorLevel(v) => {
            let level = level(&v).ok_or_else(|| invalid("the orchestrator"))?;
            ("level", v.into(), Box::new(move |h| h.new_session.level = level))
        }
        Preference::AutoArchive(on) => ("auto_archive", on.into(), Box::new(move |h| h.auto_archive = on)),
        Preference::Notifications(on) => ("notifications", on.into(), nothing()),
        Preference::DefaultAgent(v) => {
            let agent = engine(&v)?;
            ("agent", v.into(), Box::new(move |h| h.new_session.agent = agent))
        }
        Preference::LimitMode(v) => {
            let mode = LimitMode::from_code(Some(&v));
            if mode.code() != v {
                return Err(invalid("the plan limit"));
            }
            ("limit_mode", v.into(), Box::new(move |h| h.limit_mode = mode))
        }
        Preference::AutoContinue(on) => ("auto_continue", on.into(), Box::new(move |h| h.auto_continue = on)),
        Preference::IoWarning(on) => ("io_warning", on.into(), nothing()),
        // A window from before MOE-1364 still has it.
        Preference::StartDesignTool(_) => return Err(invalid("opening the design tool")),
        Preference::PushAddress(v) => {
            let url = v.map(|v| v.0.trim().to_string()).filter(|u| !u.is_empty());
            if let Some(u) = &url {
                crate::push_url::valid_url(u).map_err(|e| refuse(ErrorCode::BadRequest, Reason::AddressInvalid, e.to_string()))?;
            }
            ("push_url", url.into(), nothing())
        }
        Preference::RoleAgent { .. }
        | Preference::RoleModel { .. }
        | Preference::RoleGrade { .. }
        | Preference::ProfileEngine { .. }
        | Preference::ProfileModel { .. }
        | Preference::ExecutorModelSeen { .. }
        | Preference::Grade { .. }
        | Preference::Signature { .. }
        | Preference::SignatureCommit(_)
        | Preference::SignaturePr(_)
        | Preference::RunTask(_)
        | Preference::ScriptOnly(_)
        | Preference::BatchNotices { .. }
        | Preference::NoticeMinutes(_)
        | Preference::HeavySlots(_)
        | Preference::GateSlots(_)
        | Preference::BuildCores(_)
        | Preference::Welcomed(_)
        | Preference::MoveConversations(_) => return Ok(None),
    }))
}

fn in_range(n: u32, min: usize, max: usize) -> Result<usize, ProtoError> {
    usize::try_from(n).ok().filter(|n| (min..=max).contains(n)).ok_or_else(|| refuse(ErrorCode::BadRequest, Reason::LimitInvalid, format!("from {min} to {max}")))
}

async fn set_preference(h: &HostHandle, p: Preference) -> Result<(), ProtoError> {
    if let Some((key, value, apply)) = in_the_file(&p)? {
        if !settings::save_key(key, value).await {
            return Err(refuse(ErrorCode::Internal, Reason::SystemFailed, "the setting could not be saved"));
        }
        tracing::info!(key, "a client changed a setting");
        return on(h, move |h| {
            apply(h);
            h.park_ui_effect(UiEffect::Preference(p));
            Ok(())
        })
        .await;
    }
    match p {
        Preference::RoleAgent { ref role, ref agent } => {
            let (key, agent) = (role_key(role)?, agent.as_deref().map(engine).transpose()?);
            orchestra::set_global_pick(&format!("{key}_agent"), agent.map(AgentKind::code));
            // A new engine takes the orchestrator's model back: it was of the other one. The executors' is read by nothing and stays.
            if key != "worker" {
                // The grade that model was is kept: it is what the screen had on.
                picks::keep_grade(key);
                orchestra::set_global_pick(&format!("{key}_model"), None);
            }
            tell(h, p).await
        }
        Preference::RoleModel { ref role, ref model } => {
            let key = role_key(role)?;
            // The model of a worker with no engine of its own would be of an engine nobody named.
            if model.is_some() && key == "worker" && orchestra::global_pick("worker_agent").is_none() {
                return Err(refuse(ErrorCode::BadRequest, Reason::ModelNeedsEngine, "a model needs an engine"));
            }
            orchestra::set_global_pick(&format!("{key}_model"), model.as_deref().map(str::trim).filter(|m| !m.is_empty()));
            // A model by its name, from an older screen, says more than the grade.
            if key != "worker" {
                orchestra::set_global_pick(&format!("{key}_grade"), None);
            }
            tell(h, p).await
        }
        Preference::RoleGrade { ref role, ref grade } => {
            let key = role_key(role)?;
            if key == "worker" {
                return Err(refuse(ErrorCode::BadRequest, Reason::RoleUnknown, "the executors have no grade: each issue says its effort"));
            }
            let grade = grade.as_deref().filter(|g| !g.is_empty()).map(known_grade).transpose()?;
            orchestra::set_global_pick(&format!("{key}_grade"), grade);
            tell(h, p).await
        }
        Preference::Grade { ref grade, spare, ref agent, ref model } => {
            let grade = known_grade(grade)?;
            let agent = agent.as_deref().map(engine).transpose()?;
            let model = model.as_deref().map(str::trim).filter(|m| !m.is_empty());
            if model.is_some() && agent.is_none() {
                return Err(refuse(ErrorCode::BadRequest, Reason::ModelNeedsEngine, "a model needs an engine"));
            }
            picks::set_grade(grade, spare, agent, model);
            tell(h, p).await
        }
        Preference::ProfileEngine { ref grade, spare, engine: ref of } => {
            let grade = known_grade(grade)?;
            let of = of.as_deref().map(engine).transpose()?;
            picks::set_grade_engine(grade, spare, of);
            tell(h, p).await
        }
        Preference::ProfileModel { ref grade, engine: ref of, ref model } => {
            let (grade, of) = (known_grade(grade)?, engine(of)?);
            picks::set_profile_model(grade, of, model.as_deref().map(str::trim).filter(|m| !m.is_empty()));
            tell(h, p).await
        }
        Preference::ExecutorModelSeen { ref project } => {
            let project = match project.clone() {
                Some(p) => Some(on(h, move |h| h.listed(&p)).await?),
                None => None,
            };
            picks::dropped_model_seen(project.as_deref());
            tell(h, p).await
        }
        Preference::Signature { project, mode } => {
            let project = match project {
                Some(p) => Some(on(h, move |h| h.listed(&p)).await?),
                None => None,
            };
            let mode = match mode {
                Some(m) if ["none", "agent", "custom"].contains(&m.as_str()) => m,
                None if project.is_some() => attribution::FOLLOW.into(),
                _ => return Err(invalid("the signature")),
            };
            attribution::pick_mode(project.as_deref(), &mode);
            Ok(())
        }
        Preference::SignatureCommit(text) => {
            attribution::set_global_texts(&text, &attribution::global_texts().1);
            Ok(())
        }
        Preference::SignaturePr(text) => {
            attribution::set_global_texts(&attribution::global_texts().0, &text);
            Ok(())
        }
        Preference::RunTask(on) => {
            run_task::set_enabled(on);
            if !on {
                smol::unblock(run_task::disable_cleanup).await;
            }
            Ok(())
        }
        Preference::ScriptOnly(on) => {
            script_only::set_enabled(on);
            Ok(())
        }
        Preference::BatchNotices { project, on: join } => {
            let project = on(h, move |h| h.listed(&project)).await?;
            notices::set_batching(&project, join);
            Ok(())
        }
        Preference::NoticeMinutes(n) => {
            let n = u64::from(n);
            if !(1..=notices::MAX_BATCH_MINUTES).contains(&n) {
                return Err(refuse(ErrorCode::BadRequest, Reason::LimitInvalid, format!("from 1 to {} minutes", notices::MAX_BATCH_MINUTES)));
            }
            notices::set_batch_minutes(n);
            Ok(())
        }
        Preference::HeavySlots(n) => {
            let n = in_range(n, 1, heavy::MAX_HEAVY_SLOTS)?;
            smol::unblock(move || heavy::set_heavy_slots(n)).await;
            Ok(())
        }
        Preference::GateSlots(n) => {
            let n = in_range(n, 1, gates::MAX_GATE_SLOTS)?;
            crate::store::set_setting("gate slots", "gate_slots", &n.to_string());
            smol::unblock(move || gates::set_gate_slots(n)).await;
            Ok(())
        }
        Preference::BuildCores(n) => {
            let n = in_range(n, 0, jobserver::MAX_TOKENS)?;
            crate::store::set_setting("build cores", jobserver::TOKENS_KEY, &n.to_string());
            Ok(())
        }
        Preference::Welcomed(on) => {
            crate::store::set_setting("welcomed", WELCOMED, if on { "on" } else { "off" });
            Ok(())
        }
        Preference::MoveConversations(on) => {
            moving::set_on(on);
            Ok(())
        }
        // Answered above: they are in the settings file.
        _ => Err(ProtoError::new(ErrorCode::Internal, "this setting is stored nowhere")),
    }
}

/// The window keeps this one in memory.
async fn tell(h: &HostHandle, p: Preference) -> Result<(), ProtoError> {
    on(h, move |h| {
        h.park_ui_effect(UiEffect::Preference(p));
        Ok(())
    })
    .await
}
