//! The board commands of stage 5 of the Rune app (card #1125): what a client could not ask the Host before.
//!
//! One path for the window's process and the daemon, as [`client_write`](crate::client_write) is for stage 2: `serve_hub` hands these to
//! [`Host::serve_board_command`], never to the shell. Each ends in the function the agents' tools and the current app end in (`apply_edit`,
//! `watcher_add_for_board`, `link_frame_to_card`, ...), so nothing here is a second rule; what is new is the answer: done, or a typed refusal
//! with a [`Reason`]. Git, the disk, the database and the design tool are read off the actor. Who may send which command is the daemon's
//! `policy` (ADR 0064).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use moe_acp::AgentKind;
use moe_core::council::Engine as Seat;
use moe_core::migrate::BatchScope;
use moe_db::{Card, CardEdit};
use moe_core::machines::ProjectLoad;
use moe_core::tasks::view::OnMachine;
use moe_proto::{AdrInfo, Adrs, BoardSettings, CardLog, CardLogEntry, CardNote, CardStart, Command, CouncilDecisionView, CouncilDecisions, DesignFrame, DesignFrames, DesignRef, Engine, Engines, ErrorCode, Lane, MachineTask, MachineWorkers, MachineWorkersList, Markdown, MigrateScope, Migrating, Moved, Next, ProjectFiles, ProjectRules, ProtoError, Reason, Reply, RequestId, SavedSteps, SavedViews, StartState, TeamPick, WatcherView, Watchers};

use crate::actor::HostHandle;
use crate::client_write::{Answer, refuse};
use crate::github_sync;
use crate::host::Host;
use crate::hub::Hub;
use crate::orchestra::bundle::{BundleEdit, apply_edit};
use crate::orchestra::cards::CardMoved;
use crate::orchestra::adr::{adr_on_base, checkout_dirty, commit_adr_retrying, list_adrs};
use crate::orchestra::autopilot::probe_for_integrate;
use crate::orchestra::council::fsd_enabled;
use crate::orchestra::machine_wip::{LOCAL, MACHINE_WIP_MAX, machine_limit, machine_of, set_every_machine_limit, set_machine_limit, workers_by_machine};
use crate::orchestra::queue::{QueueMode, keep_brief, queue_enabled, set_queue_enabled, start_brief};
use crate::orchestra::spawn::SpawnRequest;
use crate::orchestra::integrate::IntegrateRefusal;
use crate::orchestra::picks::{Role, dropped_model, engine_only, grade_behind, grade_named};
use crate::orchestra::role_pick;
use crate::orchestra::worktree::{git, parse_worktree_scripts};
use crate::orchestra::{AdrCommit, Refusal, Shown, base_branch, gate_enabled, gate_plan, project_key, project_pick, set_base_branch, set_project_pick, set_wip_limit, wip_limit};
use crate::projects::local_branches;
use crate::settings::{TEAM, check_grade, check_team_pick};
use crate::store;
use crate::watchers::{Target, Trigger};

fn no_file(no: crate::project_files::NoFile) -> ProtoError {
    use crate::project_files::NoFile;
    match no {
        NoFile::NotListed => refuse(ErrorCode::NotFound, Reason::FileNotListed, "it is not a file of this project".to_string()),
        NoFile::TooLarge => refuse(ErrorCode::BadRequest, Reason::FileTooLarge, "it is larger than 1 MB".to_string()),
        NoFile::NotText => refuse(ErrorCode::BadRequest, Reason::FileUnreadable, "it is not text".to_string()),
        NoFile::Disk(why) => refuse(ErrorCode::Internal, Reason::SystemFailed, why),
    }
}

/// The commands this module answers.
pub(crate) fn is_board_command(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::GetCardLog { .. }
            | Command::GetCardTalk { .. }
            | Command::GetCardReviews { .. }
            | Command::CommentCard { .. }
            | Command::GetCardChanges { .. }
            | Command::GetCardDiff { .. }
            | Command::GetTestLog { .. }
            | Command::RefuseCard { .. }
            | Command::RetryComment { .. }
            | Command::MarkCardMember { .. }
            | Command::EditCard { .. }
            | Command::CreateBundle { .. }
            | Command::EditBundle { .. }
            | Command::ListDesignFrames { .. }
            | Command::LinkDesign { .. }
            | Command::MarkDesignSeen { .. }
            | Command::ListWatchers { .. }
            | Command::WatchPr { .. }
            | Command::PauseWatcher { .. }
            | Command::RemoveWatcher { .. }
            | Command::GetBoardSettings { .. }
            | Command::StartCard { .. }
            | Command::QueueCard { .. }
            | Command::StopCard { .. }
            | Command::SetStartQueue { .. }
            | Command::SetWorkerLimit { .. }
            | Command::SetGlobalWorkerLimit { .. }
            | Command::SetTeamPick { .. }
            | Command::IntegrateCard { .. }
            | Command::ListCouncilDecisions { .. }
            | Command::GetProjectRules { .. }
            | Command::SetProjectRules { .. }
            | Command::ListAdrs { .. }
            | Command::GetAdr { .. }
            | Command::GetDiary { .. }
            | Command::ListProjectFiles { .. }
            | Command::GetProjectFile { .. }
            | Command::GetSourceFile { .. }
            | Command::SaveSourceFile { .. }
            | Command::FindSymbols { .. }
            | Command::GetCodeMap { .. }
            | Command::GetSymbol { .. }
            | Command::SetCodeMap { .. }
            | Command::ListWorktrees { .. }
            | Command::ListSavedViews { .. }
            | Command::GetSavedView { .. }
            | Command::RemoveSavedView { .. }
            | Command::SetBaseBranch { .. }
            | Command::MigrateSessions { .. }
            | Command::GetGithubBoard { .. }
            | Command::SetGithubBoard { .. }
            | Command::PreviewGithubBoard { .. }
            | Command::SetCardPublic { .. }
            | Command::ListMachineWorkers
            | Command::SetMachineWorkerLimit { .. }
            | Command::ListEngines
    )
}

pub(crate) fn closing() -> ProtoError {
    ProtoError::new(ErrorCode::Internal, "the host is not answering")
}

fn no_card() -> ProtoError {
    refuse(ErrorCode::NotFound, Reason::CardNotFound, "no such card")
}

fn nothing(what: &str) -> ProtoError {
    refuse(ErrorCode::BadRequest, Reason::NothingToChange, format!("the command names no {what}"))
}

impl Host {
    /// Answers `cmd` when its work is done: the parts that wait run on the runtime, the answer comes back through the mailbox, so what the
    /// command changed is published with it.
    pub(crate) fn serve_board_command(&mut self, hub: &Hub, cid: u64, id: RequestId, cmd: Command) {
        let ts = || u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
        let Some(me) = self.mailbox.clone() else { return hub.reply(cid, id, Err(closing()), ts()) };
        let hub = hub.clone();
        self.runtime
            .spawn(async move {
                let r = board_command(&me, &cmd).await;
                if let Err(e) = &r {
                    tracing::info!(%id, kind = cmd.kind(), code = ?e.code, reason = ?e.reason, message = %e.message, "board command refused");
                }
                me.post_named("board_command", move |_| hub.reply(cid, id, r, ts()));
            })
            .detach();
    }

    pub(crate) fn card(&self, id: i64) -> Result<Card, ProtoError> {
        self.cached_card(id).ok_or_else(no_card)
    }

    /// A listed project whose checkout no integrate is using.
    pub(crate) fn free_checkout(&self, project: &str) -> Result<PathBuf, ProtoError> {
        let dir = self.listed(project)?;
        if self.integrating.is_some() {
            return Err(refuse(ErrorCode::Conflict, Reason::IntegrateBusy, "a card is being integrated in this checkout; try again when it is done"));
        }
        Ok(dir)
    }

    /// A card that changed without a move: the cache now, the clients, then the board as after any change.
    pub(crate) fn card_edited(&mut self, card: Card) {
        self.put_card_in_cache(&card);
        let view = self.card_view(&card, &Shown::Lean);
        self.park_card_moved(CardMoved { card, view });
        self.board_dirty();
        self.autopilot_soon();
    }
}

/// Runs `f` on the Host's actor.
pub(crate) async fn on<R: Send + 'static>(h: &HostHandle, f: impl FnOnce(&mut Host) -> Result<R, ProtoError> + Send + 'static) -> Result<R, ProtoError> {
    h.call_async("board_command", f).await.unwrap_or_else(|| Err(closing()))
}

/// One of the commands of [`is_board_command`], for a client or for the interface in the same process.
pub async fn board_command(h: &HostHandle, cmd: &Command) -> Answer {
    match cmd.clone() {
        Command::GetCardLog { card } => {
            on(h, move |h| h.card(card)).await?;
            let events = store::read_async("card log", move |db| db.events(card)).await.ok_or_else(closing)?;
            Ok(CardLog { card, entries: events.into_iter().map(|e| CardLogEntry { at: e.at, kind: e.kind, text: e.text, who: e.who, name: e.name }).collect() }.into())
        }
        Command::GetCardTalk { card } => on(h, move |h| h.card_talk(card)).await.map(Into::into),
        Command::GetCardReviews { card } => crate::review::card_reviews(h, card).await.map(Into::into),
        Command::CommentCard { card, text, reply_to, file, line, quote } => {
            let place = match file {
                None => None,
                Some(file) => {
                    let of = on(h, move |h| h.card(card)).await?;
                    Some(smol::unblock(move || crate::review::read::place(&of, &file, line, quote)).await?)
                }
            };
            on(h, move |h| h.comment_card(card, &text, reply_to, place)).await
        }
        Command::GetCardChanges { card } => crate::review::read::changes(h, card).await.map(Into::into),
        Command::GetCardDiff { card, path } => crate::review::read::diff(h, card, path).await.map(Into::into),
        Command::GetTestLog { card, round, test } => crate::review::read::test_log(h, card, round, test).await.map(Into::into),
        Command::RefuseCard { card, why } => on(h, move |h| h.refuse_by_person(card, &why)).await,
        Command::RetryComment { card, comment } => on(h, move |h| h.retry_comment(card, comment)).await,
        Command::MarkCardMember { card, member, on: mark } => on(h, move |h| h.mark_card_member(card, &member, mark)).await,
        Command::EditCard { card, title, spec, urgent, depends_on, model, agent } => edit_card(h, card, CardEdit { title, spec, urgent, depends_on, model, agent }).await,
        Command::CreateBundle { project, title, spec, cards } => {
            let title = title.trim().to_string();
            if title.is_empty() {
                return Err(refuse(ErrorCode::BadRequest, Reason::EmptyName, "the title is empty"));
            }
            if cards.is_empty() {
                return Err(nothing("card"));
            }
            let key = on(h, move |h| h.listed(&project).map(|p| project_key(&p))).await?;
            change_bundle(h, key, cards.clone(), None, BundleEdit::Create { title, spec, cards }).await
        }
        Command::EditBundle { bundle, add, remove, note } => {
            if add.is_empty() && remove.is_empty() {
                return Err(nothing("card"));
            }
            let key = on(h, move |h| h.card(bundle).map(|c| c.project)).await?;
            change_bundle(h, key, [add.clone(), remove.clone()].concat(), Some(bundle), BundleEdit::Change { pack: bundle, add, remove, note }).await
        }
        Command::ListDesignFrames { project } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            let frames = smol::unblock(move || crate::design_link::open_doc_frames(&dir)).await.map_err(|e| refuse(ErrorCode::NotAvailable, Reason::DesignUnavailable, e))?;
            Ok(DesignFrames { frames: frames.into_iter().map(|f| DesignFrame { doc: f.doc, page: f.page, frame: f.frame, name: f.name }).collect() }.into())
        }
        Command::LinkDesign { card, design } => {
            if design.is_empty() || design.iter().any(|d| d.doc.trim().is_empty()) {
                return Err(nothing("frame"));
            }
            on(h, move |h| h.card(card)).await?;
            smol::unblock(move || design.iter().try_for_each(|DesignRef { doc, frame }| crate::design_link::link_frame_to_card(card, doc, *frame).map(|_| ()))).await.map_err(not_saved)?;
            h.post(Host::board_dirty);
            Ok(Reply::Ack)
        }
        Command::MarkDesignSeen { card } => {
            on(h, move |h| h.card(card)).await?;
            if smol::unblock(move || crate::design_link::mark_design_seen(card)).await.map_err(not_saved)? == 0 {
                return Err(refuse(ErrorCode::NotFound, Reason::NoDesign, "the card has no linked frames"));
            }
            h.post(Host::board_dirty);
            Ok(Reply::Ack)
        }
        Command::ListWatchers { project } => {
            on(h, move |h| {
                let key = project_key(&h.listed(&project)?);
                let row = |w: crate::check_watches::WatcherRow| WatcherView { id: w.id, target: w.target, triggers: w.triggers.into_iter().map(str::to_string).collect(), state: w.state.into(), owner: w.owner.into(), last_event: w.last_event };
                Ok(Watchers { watchers: h.watchers_view(&key).into_iter().map(row).collect() }.into())
            })
            .await
        }
        Command::WatchPr { project, url, triggers } => {
            let triggers: Vec<Trigger> = triggers.iter().map(|t| Trigger::from_code(t).ok_or_else(|| refuse(ErrorCode::BadRequest, Reason::TriggerUnknown, format!("no trigger {t:?}")))).collect::<Result<_, _>>()?;
            Target::parse(&url).map_err(|e| refuse(ErrorCode::BadRequest, Reason::PullRequestInvalid, e))?;
            // The address is good, so what is left to refuse is how many there are.
            on(h, move |h| {
                let key = project_key(&h.listed(&project)?);
                h.watcher_add_for_board(&key, &url, &triggers).map(|_| Reply::Ack).map_err(|e| refuse(ErrorCode::Conflict, Reason::TooMany, e))
            })
            .await
        }
        Command::PauseWatcher { id, paused } => on(h, move |h| h.watcher_set_paused(&id, paused).map(|()| Reply::Ack).map_err(no_watcher)).await,
        Command::RemoveWatcher { id } => on(h, move |h| h.watcher_remove(&id).map(|()| Reply::Ack).map_err(no_watcher)).await,
        Command::GetBoardSettings { project } => on(h, move |h| h.listed(&project).map(|p| h.board_settings(&p).into())).await,
        Command::StartCard { card } => start_card(h, card).await,
        Command::QueueCard { card, position } => on(h, move |h| h.queue_from_board(card, position)).await,
        Command::StopCard { card, reason } => on(h, move |h| h.stop_from_board(card, reason.as_deref().unwrap_or("stopped by the user"))).await,
        Command::SetStartQueue { project, on: want } => {
            on(h, move |h| {
                set_queue_enabled(&h.listed(&project)?, want);
                Ok(h.settings_edited())
            })
            .await
        }
        Command::SetWorkerLimit { project, limit } => {
            on(h, move |h| {
                let p = h.listed(&project)?;
                in_range(limit, 1, 10)?;
                set_wip_limit(&p, limit.into());
                Ok(h.settings_edited())
            })
            .await
        }
        Command::SetGlobalWorkerLimit { limit } => {
            in_range(limit, 0, MACHINE_WIP_MAX)?;
            let listed = listed_machines().await?;
            on(h, move |h| {
                set_every_machine_limit(listed.iter().map(String::as_str), limit.into());
                Ok(h.settings_edited())
            })
            .await
        }
        Command::SetMachineWorkerLimit { machine, limit } => {
            in_range(limit, 0, MACHINE_WIP_MAX)?;
            if machine != LOCAL && !listed_machines().await?.contains(&machine) {
                return Err(refuse(ErrorCode::NotFound, Reason::MachineNotFound, "no such machine in the list"));
            }
            on(h, move |h| {
                set_machine_limit(&machine, limit.into());
                Ok(h.settings_edited())
            })
            .await
        }
        Command::ListMachineWorkers => {
            let listed = listed_machines().await?;
            let names = listed.clone();
            let disk = crate::mcp_board::data_free(h).await;
            // The code of a card is read from the disk, and so is how busy this computer is.
            let (mut tasks, usage) = smol::unblock(move || {
                let view = crate::run_task::status::view();
                let name = |t: &OnMachine| t.card.map_or_else(|| t.label.clone(), |c| format!("{} {}", t.label, store::code_of(c)));
                let of = |host| view.on_host(host).into_iter().map(|t| (name(&t), t)).collect::<Vec<_>>();
                let mut all: HashMap<String, Vec<(String, OnMachine)>> = names.iter().map(|m| (m.clone(), of(Some(m.as_str())))).collect();
                all.insert(LOCAL.into(), of(None));
                (all, moe_core::machines::Usage { disk_free: disk, ..crate::task_queue::usage() })
            })
            .await;
            on(h, move |h| {
                let running = workers_by_machine(&h.cards_sorted);
                let mut projects = h.projects_by_machine();
                let row = |machine: String| {
                    let here = machine == LOCAL;
                    let of = tasks.remove(&machine).unwrap_or_default().into_iter();
                    MachineWorkers {
                        tasks: of.map(|(name, t)| MachineTask { name, waits: t.waits, wait: t.wait.map(Into::into), project: h.project_of_task(&t), secs: t.secs, percent: t.percent }).collect(),
                        projects: Some(projects.remove(&machine).unwrap_or_default()),
                        usage: here.then_some(usage),
                        system: here.then(|| std::env::consts::OS.into()),
                        limit: limit_shown(&machine),
                        running: running.get(&machine).map_or(0, |n| count(*n)),
                        machine,
                    }
                };
                Ok(MachineWorkersList { machines: std::iter::once(LOCAL.to_string()).chain(listed).map(row).collect() }.into())
            })
            .await
        }
        Command::ListEngines => {
            on(h, |h| {
                let engine = |a: AgentKind| Engine { agent: a.code().into(), name: a.name().into(), models: h.models_for(a), accounts: vec![] };
                Ok(Engines { engines: AgentKind::ALL.into_iter().map(engine).collect() }.into())
            })
            .await
        }
        Command::SetTeamPick { project, role, agent, model, grade } => {
            on(h, move |h| {
                let p = h.listed(&project)?;
                let key = check_team_pick(&role, agent.as_deref(), model.as_deref()).map_err(|e| said(ErrorCode::BadRequest, e))?;
                let grade = check_grade(grade.as_deref()).map_err(|e| said(ErrorCode::BadRequest, e))?;
                set_project_pick(&p, &format!("{key}_agent"), agent.as_deref());
                if key == "worker" {
                    // The executors have no grade: each issue says its effort. A saved model is read by nothing and is never taken away.
                    if model.is_some() {
                        set_project_pick(&p, "worker_model", model.as_deref());
                    }
                } else if let Some(grade) = grade {
                    set_project_pick(&p, &format!("{key}_grade"), grade);
                } else {
                    set_project_pick(&p, &format!("{key}_model"), model.as_deref());
                    set_project_pick(&p, &format!("{key}_grade"), None);
                }
                Ok(h.settings_edited())
            })
            .await
        }
        Command::IntegrateCard { card } => integrate_card(h, card).await,
        Command::ListCouncilDecisions { project } => {
            let key = on(h, move |h| h.listed(&project).map(|p| project_key(&p))).await?;
            let found = store::read_async("council decisions", move |db| db.council_decisions(&key)).await.ok_or_else(closing)?;
            let row = |d: moe_db::CouncilDecision| CouncilDecisionView { id: d.id, card: Some(d.card_id).filter(|c| *c != 0), at: d.at, question: d.question, choice: d.choice, record: d.record, overturned: d.overturned };
            Ok(CouncilDecisions { decisions: found.into_iter().map(row).collect() }.into())
        }
        Command::GetProjectRules { project } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            let read = smol::unblock(move || std::fs::read_to_string(dir.join(RULES))).await;
            match read {
                Ok(text) => Ok(ProjectRules { text }.into()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ProjectRules { text: String::new() }.into()),
                Err(e) => Err(not_saved(e.to_string())),
            }
        }
        Command::SetProjectRules { project, text } => {
            let dir = on(h, move |h| h.free_checkout(&project)).await?;
            smol::unblock(move || write_rules(&dir, &text)).await?;
            h.post(|h| {
                h.settings_edited();
            });
            Ok(Reply::Ack)
        }
        Command::ListAdrs { project } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            let adrs = smol::unblock(move || list_adrs(&dir)).await;
            Ok(Adrs { adrs: adrs.into_iter().map(|(number, title, status, _)| AdrInfo { number, title, status }).collect() }.into())
        }
        Command::GetAdr { project, number } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            let text = smol::unblock(move || list_adrs(&dir).into_iter().find(|(n, ..)| *n == number).and_then(|(_, _, _, file)| std::fs::read_to_string(file).ok())).await;
            text.map(|markdown| Markdown { markdown }.into()).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::AdrNotFound, format!("the project has no ADR {number:04}")))
        }
        Command::GetDiary { project } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            let key = project_key(&dir);
            let events = store::read_async("diary", move |db| db.diary(&key, crate::diary::EVENTS)).await.ok_or_else(closing)?;
            Ok(smol::unblock(move || crate::diary::of(&dir, &events)).await.into())
        }
        Command::ListProjectFiles { project, copy } => {
            use crate::project_files::{changed, copy_of, list};
            let dir = on(h, move |h| h.listed(&project)).await?;
            let read = move || {
                let (at, base) = copy_of(&dir, copy.as_deref())?;
                let (files, more) = list(&at);
                let changed = changed(&at, &base);
                Some(ProjectFiles { files, more, changed })
            };
            smol::unblock(read).await.map(Into::into).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::FileNotListed, "the project has no such copy".to_string()))
        }
        Command::ListWorktrees { project } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            Ok(smol::unblock(move || crate::project_files::worktrees(&dir)).await.into())
        }
        Command::ListSavedViews { project } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            let rows = crate::store::read_async("saved views", move |db| db.views_of(&project_key(&dir), crate::saved_views::MOST)).await;
            Ok(SavedViews { views: rows.unwrap_or_default().into_iter().map(crate::saved_views::listed).collect() }.into())
        }
        Command::GetSavedView { project, id } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            let row = crate::store::read_async("saved view", move |db| db.view(&project_key(&dir), id)).await.flatten();
            row.map(|v| SavedSteps { steps: crate::saved_views::steps(&v) }.into()).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::ViewNotFound, "that View is not kept any more"))
        }
        Command::RemoveSavedView { project, id } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            let of = crate::store::call("remove view", move |db| db.view_delete(&project_key(&dir), id)).await.flatten();
            let key = of.ok_or_else(|| refuse(ErrorCode::NotFound, Reason::ViewNotFound, "that View is not kept any more"))?;
            // Another number is how every list hears of it.
            on(h, move |h| {
                h.sessions.iter_mut().filter(|s| s.key == key).for_each(|s| s.tests_kept += 1);
                Ok(Reply::Ack)
            })
            .await
        }
        Command::FindSymbols { project, query } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            Ok(smol::unblock(move || crate::project_files::symbols(&dir, &query)).await.into())
        }
        Command::GetCodeMap { project, query, kind } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            let read = move || {
                crate::code_map::want(&dir);
                crate::code_map::read(&dir, &query, kind)
            };
            Ok(smol::unblock(read).await.into())
        }
        Command::GetSymbol { project, id } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            let found = smol::unblock(move || crate::code_map::symbol(&dir, &id)).await;
            found.map(Into::into).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::SymbolGone, "the map of this project has no such symbol now"))
        }
        Command::SetCodeMap { project, on: want } => {
            let (dir, projects) = on(h, move |h| Ok((h.listed(&project)?, h.projects.clone()))).await?;
            let done = smol::unblock(move || if want { crate::code_map::start(&dir) } else { crate::code_map::remove(&dir, &projects) }).await;
            done.map(|()| Reply::Ack).map_err(|e| refuse(ErrorCode::NotAvailable, Reason::SystemFailed, e.to_string()))
        }
        Command::GetProjectFile { project, path } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            let text = smol::unblock(move || crate::project_files::read(&dir, &path)).await;
            text.map(|markdown| Markdown { markdown }.into()).map_err(no_file)
        }
        Command::GetSourceFile { project, copy, path } => {
            use crate::project_files::{NoFile, copy_of, source};
            let dir = on(h, move |h| h.listed(&project)).await?;
            let read = move || {
                let (at, base) = copy_of(&dir, copy.as_deref()).ok_or(NoFile::NotListed)?;
                source(&at, &base, &path)
            };
            smol::unblock(read).await.map(Into::into).map_err(no_file)
        }
        Command::SaveSourceFile { project, copy, path, opened, text } => {
            use crate::project_files::{NoFile, copy_of, save};
            let dir = on(h, move |h| h.listed(&project)).await?;
            let file = path.clone();
            let write = move || {
                let (at, _) = copy_of(&dir, copy.as_deref()).ok_or(NoFile::NotListed)?;
                Ok(save(&at, &file, &opened, &text)?.then_some(at))
            };
            let Some(at) = smol::unblock(write).await.map_err(no_file)? else {
                return Err(refuse(ErrorCode::Conflict, Reason::FileChanged, "the file changed after it was opened"));
            };
            on(h, move |h| {
                h.person_saved(&at, &path);
                Ok(Reply::Ack)
            })
            .await
        }
        Command::SetBaseBranch { project, branch } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            let (d, b) = (dir.clone(), branch.clone());
            if !smol::unblock(move || local_branches(&d).iter().any(|(x, _)| *x == b)).await {
                return Err(refuse(ErrorCode::NotFound, Reason::BranchNotFound, format!("{branch} is not a branch of this project")));
            }
            on(h, move |h| {
                set_base_branch(&dir, &branch);
                Ok(h.settings_edited())
            })
            .await
        }
        Command::MigrateSessions { project, scope, agent, model } => {
            on(h, move |h| {
                let key = project_key(&h.listed(&project)?);
                let to = AgentKind::from_code(&agent).ok_or_else(|| refuse(ErrorCode::BadRequest, Reason::EngineUnknown, format!("{agent} is not an engine")))?;
                let batch = match scope {
                    MigrateScope::All => BatchScope::ProjectSessions { project: key },
                    MigrateScope::Workers => BatchScope::ActiveWorkers { project: key },
                    MigrateScope::Orchestrator => BatchScope::OrchestratorOnly { project: key },
                };
                let moved = h.migrate_batch(&batch, to, model.as_deref());
                if moved.is_empty() && scope == MigrateScope::Orchestrator {
                    return Err(refuse(ErrorCode::Conflict, Reason::NothingToChange, "the project has no orchestrator to move, or it is there already"));
                }
                let sessions = moved.into_iter().filter_map(|id| h.session(id).map(|s| s.key.clone())).collect();
                h.settings_edited();
                Ok(Migrating { sessions }.into())
            })
            .await
        }
        Command::GetGithubBoard { project } => {
            let key = on(h, move |h| h.listed(&project).map(|p| project_key(&p))).await?;
            Ok(github_sync::status(&key).await?.into())
        }
        Command::SetGithubBoard { project, board } => {
            let key = on(h, move |h| h.listed(&project).map(|p| project_key(&p))).await?;
            github_sync::set_board(h, &key, board).await.map(|()| Reply::Ack)
        }
        Command::PreviewGithubBoard { project } => {
            let key = on(h, move |h| h.listed(&project).map(|p| project_key(&p))).await?;
            Ok(github_sync::preview(h, &key).await?.into())
        }
        Command::SetCardPublic { card, public } => {
            on(h, move |h| h.card(card)).await?;
            let saved = store::call("card public", move |db| db.set_card_public(card, public)).await.ok_or_else(closing)?;
            h.post(move |h| h.card_edited(saved));
            Ok(Reply::Ack)
        }
        other => Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not a board command", other.kind()))),
    }
}

/// A rule's refusal, with its reason.
fn said(code: ErrorCode, r: Refusal) -> ProtoError {
    refuse(code, r.reason, r.text)
}

/// A machine's worker limit as the protocol says it: 0 is no limit.
fn limit_shown(machine: &str) -> u32 {
    machine_limit(machine).and_then(|n| u32::try_from(n).ok()).unwrap_or(0)
}

fn count(n: i64) -> u32 {
    u32::try_from(n).unwrap_or(0)
}

/// The names in the user's list of machines, read off the actor.
async fn listed_machines() -> Result<Vec<String>, ProtoError> {
    let hosts = smol::unblock(crate::run_task::remote::places).await.map_err(|e| refuse(ErrorCode::Internal, Reason::SystemFailed, e))?;
    Ok(hosts.into_keys().collect())
}

fn in_range(n: u32, min: i64, max: i64) -> Result<(), ProtoError> {
    if (min..=max).contains(&i64::from(n)) { Ok(()) } else { Err(refuse(ErrorCode::BadRequest, Reason::LimitInvalid, format!("the limit goes from {min} to {max}"))) }
}

/// `StartCard`: `spawn_worker` with its rules, asked by the user. What it answers in words comes back as a state.
async fn start_card(h: &HostHandle, id: i64) -> Answer {
    let free = crate::mcp_board::data_free(h).await;
    let reply = on(h, move |h| {
        let c = h.card(id)?;
        let project = PathBuf::from(&c.project);
        // The same check `spawn_worker` makes a line below, in the same actor message: here it still has its reason.
        let full = h.spawn_check(&project, &c, free).map_err(|e| said(ErrorCode::Conflict, e))?;
        if !full && base_branch(&project).is_none() {
            return Err(refuse(ErrorCode::Conflict, Reason::NoBaseBranch, "the project has no base branch yet: choose the branch the work starts from and merges into"));
        }
        Ok(h.spawn_worker(SpawnRequest { project, card: id, brief: start_brief(&c), agent: None, model: None, from: None, free, queue: Some(QueueMode::Now), contract: crate::contract::last_of(id) }))
    })
    .await?;
    let text = reply.await.map_err(|_| closing())?.map_err(|e| refuse(ErrorCode::Conflict, Reason::Refused, e))?;
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let session_id = v["session_id"].as_str().map(str::to_string);
    let position = v["position"].as_u64().and_then(|n| u32::try_from(n).ok());
    // A hold of the consequences gate is plain text.
    let state = if session_id.is_some() { StartState::Started } else if v["queued"] == true { StartState::Queued } else { StartState::Held };
    let message = match state {
        StartState::Started => format!("card {} has a worker", store::code_of(id)),
        StartState::Queued => v["message"].as_str().unwrap_or_default().to_string(),
        _ => text,
    };
    Ok(CardStart { card: id, state, session_id, position, message }.into())
}

impl Host {
    /// A setting of the board changed: the board is drawn again and Autopilot looks at it, as after a choice in the window.
    fn settings_edited(&mut self) -> Reply {
        self.board_dirty();
        self.autopilot_soon();
        Reply::Ack
    }

    /// The projects of the list on the machine each one runs on, with the numbers `spawn_refusal` compares (card MOE-1233).
    pub fn projects_by_machine(&self) -> HashMap<String, Vec<ProjectLoad>> {
        let mut out: HashMap<String, Vec<ProjectLoad>> = HashMap::new();
        for p in &self.projects {
            let key = project_key(p);
            let mine = || self.cards_sorted.iter().filter(|c| c.project == key);
            let n = |of: &dyn Fn(&Card) -> bool| count(mine().filter(|c| of(c)).count() as i64);
            let load = ProjectLoad {
                project: p.display().to_string(),
                running: n(&|c| c.lane == "building" && c.in_wip()),
                taken: n(&|c| c.in_wip()),
                limit: count(wip_limit(p)),
                waiting: n(&|c| c.lane == "inbox" && c.session_key.is_none() && self.autopilot.startable.contains(&c.id)),
            };
            out.entry(machine_of(p)).or_default().push(load);
        }
        out
    }

    /// The project of the list a task is of: its card's, or its session's.
    fn project_of_task(&self, t: &OnMachine) -> Option<String> {
        let of_card = || Some(PathBuf::from(self.cached_card(t.card?)?.project));
        let of_session = || self.sessions.iter().find(|s| Some(&s.key) == t.session.as_ref()).map(|s| s.cwd.clone());
        let at = of_card().or_else(of_session)?;
        self.projects.iter().find(|p| at.starts_with(p)).map(|p| p.display().to_string())
    }

    fn board_settings(&self, p: &Path) -> BoardSettings {
        let pick = |key: &str| TeamPick { agent: project_pick(p, &format!("{key}_agent")), model: project_pick(p, &format!("{key}_model")) };
        let orch = self.coordinator(p).and_then(|c| self.session(c)).map_or(self.new_session.agent, |s| s.agent);
        let roles = [("orchestrator", Role::Orchestrator, self.new_session.agent), ("reviewer", Role::Reviewer, orch)];
        let team = roles.map(|(name, role, asks)| (name.to_string(), Host::next_of(self.role_runs(Some(p), role, asks))));
        // The executors have no next one to name: only the engine picked for them, which may not be installed.
        let worker = role_pick(p, "worker").0.map(|a| ("worker".to_string(), engine_only(a)));
        let council = self.council_roster(p).into_iter().map(|m| {
            let agent = match m.engine {
                Seat::Claude => AgentKind::Claude,
                Seat::Codex => AgentKind::Codex,
            };
            let model = Some(m.model).filter(|m| !m.is_empty());
            let grade = project_pick(p, &format!("council_{}_grade", m.role)).as_deref().and_then(grade_named).or_else(|| grade_behind(agent, model.as_deref()));
            (m.role.to_string(), Next { agent: agent.code().into(), model, grade: grade.map(str::to_string), missing: moe_acp::which(agent.code()).is_none(), ..Next::default() })
        });
        BoardSettings {
            next: team.into_iter().chain(worker).chain(council).collect(),
            dropped_model: dropped_model(Some(p)),
            base: base_branch(p),
            queue: queue_enabled(p),
            worker_limit: u32::try_from(wip_limit(p)).unwrap_or(0),
            global_worker_limit: limit_shown(&machine_of(p)),
            autopilot: self.autopilot_on(p),
            gate: gate_enabled(),
            fsd: fsd_enabled(p, !self.headless && self.coordinator(p).is_some()),
            team: TEAM.iter().map(|(role, key)| ((*role).to_string(), pick(key))).collect(),
            council: moe_core::member::MEMBERS.iter().map(|(role, _)| ((*role).to_string(), pick(&format!("council_{role}")))).collect(),
            member_skills: moe_core::member::MEMBERS.iter().filter_map(|(m, _)| Some(((*m).to_string(), project_pick(p, &format!("council_{m}_skill"))?))).collect(),
            member_ask_off: crate::comment::ask_off(p),
        }
    }

    /// `QueueCard`: a place in the start queue, for a card that could start from it.
    fn queue_from_board(&mut self, id: i64, position: Option<u32>) -> Answer {
        let c = self.card(id)?;
        let project = PathBuf::from(&c.project);
        let conflict = |reason, text: String| refuse(ErrorCode::Conflict, reason, text);
        if !queue_enabled(&project) {
            return Err(conflict(Reason::QueueOff, "the project does not use the start queue".into()));
        }
        if c.lane != "inbox" {
            return Err(conflict(Reason::CardWrongLane, format!("card {} is in {}: only inbox cards have a place in line", c.code(), c.lane)));
        }
        if let Some(pack) = c.pack_id.filter(|p| self.cached_card(*p).is_some_and(|k| k.lane != "done")) {
            return Err(conflict(Reason::CardInBundle, format!("card {} is a member of bundle {}: queue the bundle", c.code(), store::code_of(pack))));
        }
        keep_brief(&c);
        match position {
            Some(n) => self.queue_move_to(id, n.into()).map(|_| ()),
            None => self.queue_card(&project, id, moe_db::QueuePlace::End).map(|_| ()),
        }
        .map_err(|e| conflict(Reason::Refused, e))?;
        self.autopilot_soon();
        let position = self.queue_place_of(&project, id).and_then(|n| u32::try_from(n).ok());
        let message = position.map_or_else(|| format!("card {} waits for another card before it takes its place in line", c.code()), |n| format!("card {} is number {n} in line", c.code()));
        Ok(CardStart { card: id, state: StartState::Queued, session_id: None, position, message }.into())
    }

    /// `StopCard`: what `stop_session` with `end` does to the card's worker.
    fn stop_from_board(&mut self, id: i64, reason: &str) -> Answer {
        let c = self.card(id)?;
        if matches!(c.lane.as_str(), "ready" | "done") {
            return Err(refuse(ErrorCode::Conflict, Reason::CardWrongLane, format!("card {} is in {}: its work is done", c.code(), c.lane)));
        }
        let worker = c.session_key.as_ref().and_then(|k| self.sessions.iter().find(|s| s.key == *k && s.role == "worker")).map(|s| s.id);
        let sid = worker.ok_or_else(|| refuse(ErrorCode::Conflict, Reason::CardNoWorker, format!("card {} has no worker", c.code())))?;
        let target = self.stop_target(None, sid).map_err(|e| refuse(ErrorCode::Conflict, Reason::CardNoWorker, e))?;
        let (message, moved) = self.stop_planned(sid, &target, true, reason, None);
        let moved = moved.ok_or_else(|| refuse(ErrorCode::Conflict, Reason::Refused, message.clone()))?;
        self.park_card_moved(moved);
        Ok(Moved { card: id, lane: Lane::Inbox, message }.into())
    }
}

/// `IntegrateCard`: what holds the card, then what holds any integrate of its project (both as Autopilot asks them), then the same start.
async fn integrate_card(h: &HostHandle, id: i64) -> Answer {
    let project = on(h, move |h| {
        // A missing report is asked for by the start below, which says so.
        if let Err(IntegrateRefusal::Said(r)) = h.integrate_check(id) {
            return Err(said(if r.reason == Reason::CardNotFound { ErrorCode::NotFound } else { ErrorCode::Conflict }, r));
        }
        h.card(id).map(|c| PathBuf::from(c.project))
    })
    .await?;
    if base_branch(&project).is_none() {
        return Err(refuse(ErrorCode::Conflict, Reason::NoBaseBranch, "the project has no base branch yet: choose the branch the work merges into"));
    }
    let p = project.clone();
    let probe = smol::unblock(move || probe_for_integrate(&p)).await;
    on(h, move |h| {
        if let Some(r) = h.integrate_hold(&probe) {
            return Err(said(ErrorCode::Conflict, r));
        }
        h.integrate_start(id, &project).map(|message| CardNote { card: id, message }.into()).map_err(|r| said(ErrorCode::Conflict, r))
    })
    .await
}

/// Where a project keeps its gates and the rules of its integrations.
const RULES: &str = ".moe/worktree.toml";

/// Checks and writes the rules. Blocking (git).
fn write_rules(dir: &Path, text: &str) -> Result<(), ProtoError> {
    let invalid = |e: String| refuse(ErrorCode::BadRequest, Reason::RulesInvalid, e);
    let rules = parse_worktree_scripts(text).map_err(|e| invalid(e.to_string()))?;
    for steps in [&rules.gate_steps, &rules.integrate_gate_steps].into_iter().flatten() {
        gate_plan::parse(steps).map_err(invalid)?;
    }
    write_project_file(dir, RULES, text, "chore: change the project's integration rules")
}

/// Writes a file of the project's `.moe` and commits it: a change left in the checkout would hold every integrate. Blocking (git).
// shortcut: an integrate that starts between the check and the commit finds a dirty checkout and says so, as with an ADR; a lock on the checkout if it ever happens.
pub(crate) fn write_project_file(dir: &Path, name: &str, text: &str, msg: &str) -> Result<(), ProtoError> {
    let file = dir.join(name);
    let old = std::fs::read(&file).ok();
    if old.as_deref() == Some(text.as_bytes()) {
        return Ok(());
    }
    let save = || {
        std::fs::create_dir_all(dir.join(".moe"))?;
        std::fs::write(&file, text)
    };
    // A file git ignores never dirties the checkout, so there is nothing to commit.
    if git(dir, &["check-ignore", "-q", name]).is_ok() {
        return save().map_err(|e| not_saved(e.to_string()));
    }
    if !adr_on_base(dir, base_branch(dir).as_deref()) || checkout_dirty(dir) {
        return Err(refuse(ErrorCode::Conflict, Reason::CheckoutNotReady, "the checkout is not on the base branch, or has changes that are not committed"));
    }
    save().map_err(|e| not_saved(e.to_string()))?;
    let commit = AdrCommit { touched: vec![file.clone()], msg: msg.into() };
    commit_adr_retrying(dir, &commit).map_err(|e| {
        // As it was: no half change stays behind.
        let _ = git(dir, &["reset", "-q", "--", name]);
        let _ = match old {
            Some(bytes) => std::fs::write(&file, bytes),
            None => std::fs::remove_file(&file),
        };
        refuse(ErrorCode::Conflict, Reason::GitRefused, e)
    })
}

fn no_watcher(e: String) -> ProtoError {
    refuse(ErrorCode::NotFound, Reason::WatcherNotFound, e)
}

fn not_saved(e: String) -> ProtoError {
    refuse(ErrorCode::Internal, Reason::SystemFailed, e)
}

/// `EditCard`. The request a worker reads does not change under it: the title and the spec wait until no one has the card.
async fn edit_card(h: &HostHandle, id: i64, mut edit: CardEdit) -> Answer {
    if edit == CardEdit::default() {
        return Err(nothing("field"));
    }
    for text in [&mut edit.title, &mut edit.model, &mut edit.agent].into_iter().flatten() {
        *text = text.trim().to_string();
    }
    if edit.title.as_ref().is_some_and(String::is_empty) {
        return Err(refuse(ErrorCode::BadRequest, Reason::EmptyName, "the title is empty"));
    }
    if let Some(bad) = edit.agent.as_deref().filter(|a| !a.is_empty() && AgentKind::from_code(a).is_none()) {
        return Err(refuse(ErrorCode::BadRequest, Reason::EngineUnknown, format!("agent {bad:?} is not an engine: claude, codex or agy")));
    }
    let text = edit.title.is_some() || edit.spec.is_some();
    on(h, move |h| {
        let c = h.card(id)?;
        let waits = c.session_key.is_none() && matches!(c.lane.as_str(), "inbox" | "needs_you" | "paused");
        if c.lane == "done" || (text && !waits) {
            return Err(refuse(ErrorCode::Conflict, Reason::CardWrongLane, format!("card {} is in {}: its title and spec change only while it waits with no worker, and nothing changes in done", c.code(), c.lane)));
        }
        Ok(())
    })
    .await?;
    let saved = store::call("edit card", move |db| {
        Ok(db.edit_card(id, &edit).map_err(|e| {
            let deps = matches!(e, moe_db::DbError::BadDep { .. } | moe_db::DbError::NoCard(_) | moe_db::DbError::Bundle(_));
            if deps { refuse(ErrorCode::BadRequest, Reason::DependencyInvalid, e.to_string()) } else { not_saved(e.to_string()) }
        }))
    });
    let card = saved.await.ok_or_else(closing)??;
    let code = card.code();
    h.post(move |h| h.card_edited(card));
    Ok(CardNote { card: id, message: format!("card {code} changed") }.into())
}

/// One edit of the bundles, by the function the agents' tool and the current board call. `named` are the cards it names; answers with the bundle.
async fn change_bundle(h: &HostHandle, project: String, named: Vec<i64>, bundle: Option<i64>, edit: BundleEdit) -> Answer {
    let first = named[0];
    on(h, move |h| named.iter().try_for_each(|id| h.card(*id).map(|_| ()))).await?;
    let done = store::call("change bundles", move |db| {
        Ok(match apply_edit(db, &project, &edit) {
            Err(e) => Err(refuse(ErrorCode::Conflict, Reason::BundleRefused, e)),
            // A new bundle is the one its first member is in now.
            Ok(message) => Ok(CardNote { card: bundle.or(db.card(first)?.pack_id).unwrap_or_default(), message }),
        })
    });
    let note = done.await.ok_or_else(closing)??;
    h.post(Host::board_dirty);
    Ok(note.into())
}
