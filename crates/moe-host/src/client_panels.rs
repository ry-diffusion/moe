//! The commands of the side panels (card MOE-1105, stage 6 of the Rune app): terminal, tasks, changes, manager, design, plugins and the side
//! chat. The path is the one of [`client_board`](crate::client_board): `serve_hub` hands them here, what waits runs off the actor, and every
//! answer is done or a refusal with its [`Reason`]. The rules live where the current app uses them too. Who may send which command is the
//! daemon's `policy` (ADR 0064).

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use moe_core::changes::{Deny, GitStatusInfo, PrCli, commit_args, commit_gate, is_base_branch, pr_cli_for_remote, pr_page, push_args, stage_args, unstage_args};
use moe_core::resources::{BuildFolder, BuildKind, DiskUse, Entry, Owner, Proc};
use moe_proto::{BuildSize, ChangedFile, Changes, Command, DiskSizes, ErrorCode, FileDiff, LineComment, MachineUse, MessageReply, OwnerKind, OwnerUse, ProcessEnded, ProcessUse, ProjectTask, ProjectTasksReply, ProtoError, PullRequestPage, Reason, Reply, RequestId, SideChat, TaskStarted, TermOpened, TermRun, TermScreen, TermTabView, TermTabs, WorktreeInfo, WorktreeSize};

use crate::actor::HostHandle;
use crate::changes;
use crate::client_board::{closing, on, write_project_file};
use crate::client_write::{Answer, refuse};
use crate::host::Host;
use crate::hub::Hub;
use crate::orchestra::real_disk;
use crate::resources;
use crate::run_task::{self, StartError};
use crate::terminals::{self, NewTab, OpenError, TermTab};

/// The longest a `ReadTerm` waits for the screen to change.
const WAIT_MAX: Duration = Duration::from_secs(5);
/// How often a waiting `ReadTerm` looks: the current app's own pace.
const LOOK: Duration = Duration::from_millis(33);
/// A screen has at most this many rows and columns: what a big monitor shows in a small font.
const ROWS_MAX: u16 = 300;
const COLS_MAX: u16 = 600;
/// Over this many runs the colours are left out, so a screen always fits in a frame of the connection (ADR 0104).
const RUNS_MAX: usize = 8_000;

/// What one answer holds of the changes, inside a frame of the connection.
const FILES_MAX: usize = 3_000;
const DIFF_MAX: usize = 512 * 1024;
const NODES_MAX: usize = 500;
/// Of all of them together: who uses what was changed.
const USERS_MAX: usize = 3_000;
/// Of each owner; its totals count all of them.
const PROCESSES_MAX: usize = 300;

/// The commands this module answers.
pub(crate) fn is_panel_command(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::TermOpen { .. }
            | Command::TermInput { .. }
            | Command::TermResize { .. }
            | Command::TermClose { .. }
            | Command::ListTermTabs { .. }
            | Command::ReadTerm { .. }
            | Command::OpenTaskTerminal { .. }
            | Command::ListProjectTasks { .. }
            | Command::RunTask { .. }
            | Command::SetProjectTasks { .. }
            | Command::GetChanges { .. }
            | Command::GetFileDiff { .. }
            | Command::StageChanges { .. }
            | Command::CommitChanges { .. }
            | Command::PushChanges { .. }
            | Command::GetPullRequestPage { .. }
            | Command::ReviewChanges { .. }
            | Command::GetBlastRadius { .. }
            | Command::SetBlastRadius { .. }
            | Command::GetMachineUse
            | Command::MeasureDisk
            | Command::EndProcess { .. }
            | Command::RemoveWorktree { .. }
            | Command::GetDesign { .. }
            | Command::RenderDesign { .. }
            | Command::GetDesignLayers { .. }
            | Command::PickDesignLayer { .. }
            | Command::AddDesignComment { .. }
            | Command::ReplyDesignComment { .. }
            | Command::ResolveDesignComment { .. }
            | Command::PreviewDesign { .. }
            | Command::GetPluginUi { .. }
            | Command::GetPluginView { .. }
            | Command::RunPluginAction { .. }
            | Command::PressAgentBand { .. }
            | Command::GetSideChat { .. }
            | Command::SendSideChat { .. }
    )
}

impl Host {
    /// Answers `cmd` when its work is done, as [`Host::serve_board_command`] does.
    pub(crate) fn serve_panel_command(&mut self, hub: &Hub, cid: u64, id: RequestId, cmd: Command) {
        let ts = || u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
        let Some(me) = self.mailbox.clone() else { return hub.reply(cid, id, Err(closing()), ts()) };
        let hub = hub.clone();
        self.runtime
            .spawn(async move {
                let r = panel_command(&me, &cmd).await;
                if let Err(e) = &r {
                    tracing::info!(%id, kind = cmd.kind(), code = ?e.code, reason = ?e.reason, message = %e.message, "panel command refused");
                }
                me.post_named("panel_command", move |_| hub.reply(cid, id, r, ts()));
            })
            .detach();
    }

    /// A Host without a window closes the tabs of ended runs itself; the window knows what is on its screen and does it there.
    pub(crate) fn close_ended_tabs(&self) {
        if self.headless || self.closes_tabs {
            self.terminals.lock().close_ended(&run_task::tracked(), None);
        }
    }
}

/// One of the commands of [`is_panel_command`], for a client or for the interface in the same process.
pub async fn panel_command(h: &HostHandle, cmd: &Command) -> Answer {
    match cmd.clone() {
        Command::TermOpen { session_id, cwd, title } => {
            let Some(key) = session_id else { return Err(refuse(ErrorCode::BadRequest, Reason::SessionNotFound, "the command names no session")) };
            let (terms, sid, dir, name) = on(h, move |h| {
                let sid = h.sid(&key)?;
                Ok((h.terminals.clone(), sid, h.session(sid).map_or_default(|s| s.cwd.clone()), h.i18n.t("panel-terminal")))
            })
            .await?;
            smol::unblock(move || {
                let cwd = match cwd {
                    Some(c) => inside(&dir, Path::new(&c))?,
                    None => dir,
                };
                if !cwd.is_dir() {
                    return Err(refuse(ErrorCode::NotFound, Reason::FolderMissing, "the folder is gone"));
                }
                let title = title.filter(|t| !t.trim().is_empty()).unwrap_or(name);
                terminals::open(&terms, sid, NewTab { cwd: &cwd, title, by_agent: false, rows: 30, cols: 110 }).map(opened).map_err(not_opened)
            })
            .await
        }
        Command::OpenTaskTerminal { session_id, task } => {
            let (terms, sid, run) = on(h, move |h| {
                let sid = h.sid(&session_id)?;
                let run = h.run_of(sid, &task).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::TaskNotFound, "the session has no such task"))?;
                Ok((h.terminals.clone(), sid, run))
            })
            .await?;
            smol::unblock(move || terminals::open_run(&terms, sid, &run).map(opened).map_err(not_opened)).await
        }
        Command::TermInput { tab, data } => {
            let bytes = base64::engine::general_purpose::STANDARD.decode(&data).map_err(|_| ProtoError::new(ErrorCode::BadRequest, "data is not base64"))?;
            on(h, move |h| {
                let mut tabs = h.terminals.lock();
                let t = tabs.by_id(&tab).ok_or_else(no_tab)?;
                if t.term.exited() {
                    return Err(refuse(ErrorCode::Conflict, Reason::TabEnded, "the shell of this tab ended"));
                }
                t.type_in(&bytes);
                Ok(Reply::Ack)
            })
            .await
        }
        Command::TermResize { tab, cols, rows } => {
            if !(1..=ROWS_MAX).contains(&rows) || !(1..=COLS_MAX).contains(&cols) {
                return Err(refuse(ErrorCode::BadRequest, Reason::LimitInvalid, format!("a screen has 1 to {ROWS_MAX} rows and 1 to {COLS_MAX} columns")));
            }
            on(h, move |h| h.terminals.lock().by_id(&tab).ok_or_else(no_tab).map(|t| t.resize(rows, cols)).map(|()| Reply::Ack)).await
        }
        Command::TermClose { tab } => on(h, move |h| if h.terminals.lock().close(|_, t| t.id.to_string() == tab) == 0 { Err(no_tab()) } else { Ok(Reply::Ack) }).await,
        Command::ListTermTabs { session_id } => {
            on(h, move |h| {
                let sid = h.sid(&session_id)?;
                h.close_ended_tabs();
                Ok(TermTabs { tabs: h.terminals.lock().of.get(&sid).map_or_default(|v| v.iter().map(tab_view).collect()) }.into())
            })
            .await
        }
        Command::ReadTerm { tab, since, wait_ms } => read_term(h, tab, since, Duration::from_millis(wait_ms.unwrap_or(0).into()).min(WAIT_MAX)).await,
        Command::ListProjectTasks { project } => {
            let dir = on(h, move |h| h.listed(&project)).await?;
            Ok(smol::unblock(move || project_tasks(&dir)).await.into())
        }
        Command::RunTask { session_id, name, args, on: machine, approved } => {
            let (ask, rules) = on(h, move |h| {
                let sid = h.sid(&session_id)?;
                let s = h.session(sid).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::SessionNotFound, "no such session"))?;
                // Not the session's own mode: a bypass there is the agent's, and would let shell operators through in `args`.
                let perm_mode = if approved { run_task::APPROVED } else { "default" };
                Ok((run_task::Ask { name, args, cwd: s.cwd.clone(), session: Some(s.key.clone()), card: s.card_id, perm_mode: perm_mode.into(), on: machine }, h.perm_rules.clone()))
            })
            .await?;
            let run = smol::unblock(move || {
                run_task::watch_tasks_of(&ask.cwd);
                run_task::start(&ask, &rules)
            })
            .await
            .map_err(not_started)?;
            Ok(TaskStarted { task: run.id }.into())
        }
        Command::SetProjectTasks { project, text } => {
            let dir = on(h, move |h| h.free_checkout(&project)).await?;
            smol::unblock(move || {
                moe_core::tasks::TasksFile::parse(&text).map_err(|e| refuse(ErrorCode::BadRequest, Reason::TasksInvalid, e.to_string()))?;
                write_project_file(&dir, moe_core::tasks::TASKS_FILE, &text, "chore: change the project's tasks")
            })
            .await?;
            Ok(Reply::Ack)
        }
        Command::GetChanges { session_id } => {
            let (at, blast) = on(h, move |h| Ok((h.checkout_of(&session_id)?, h.blast_radius.load(Relaxed)))).await?;
            smol::unblock(move || {
                let top = at.top()?;
                let (files, info) = changes::read(&top);
                let truncated = files.len() > FILES_MAX;
                let row = |(path, added, removed): (String, u64, u64)| ChangedFile { added, removed, staged: info.staged.contains(&path), untracked: info.untracked.contains(&path), path };
                Ok(Changes {
                    on_base: at.on_base(&info),
                    has_upstream: info.has_upstream,
                    ahead: info.ahead,
                    behind: info.behind,
                    site: info.remote_url.as_deref().and_then(pr_cli_for_remote).map(|s| match s {
                        PrCli::GitHub => "github".into(),
                        PrCli::GitLab => "gitlab".into(),
                    }),
                    files: files.into_iter().take(FILES_MAX).map(row).collect(),
                    branch: info.branch,
                    truncated,
                    blast_radius: blast,
                }
                .into())
            })
            .await
        }
        Command::GetFileDiff { session_id, path } => {
            let at = on(h, move |h| h.checkout_of(&session_id)).await?;
            smol::unblock(move || {
                let top = at.top()?;
                let (_, info) = changed(&top, std::slice::from_ref(&path))?;
                let mut text = if info.untracked.contains(&path) { changes::new_file_diff(&top, &path) } else { changes::file_diff(&top, &path) };
                let truncated = text.len() > DIFF_MAX;
                if truncated {
                    text.truncate(text.floor_char_boundary(DIFF_MAX));
                    text.truncate(text.rfind('\n').map_or(text.len(), |i| i + 1));
                }
                Ok(FileDiff { path, text, truncated }.into())
            })
            .await
        }
        Command::StageChanges { session_id, paths, staged } => {
            let at = on(h, move |h| h.checkout_to_write(&session_id)).await?;
            smol::unblock(move || {
                let top = at.top()?;
                let args: Vec<String> = if paths.is_empty() {
                    if staged { stage_args(None) } else { unstage_args(None) }
                } else {
                    changed(&top, &paths)?;
                    if staged { stage_args(Some(&paths)) } else { unstage_args(Some(&paths)) }
                };
                changes::run_cmd(&top, "git", &args).map(|_| Reply::Ack).map_err(git_refused)
            })
            .await
        }
        Command::CommitChanges { session_id, message, confirm } => {
            let at = on(h, move |h| h.checkout_to_write(&session_id)).await?;
            smol::unblock(move || {
                let top = at.top()?;
                let (_, info) = changes::read(&top);
                let message = message.trim();
                commit_gate(!info.staged.is_empty(), message, at.on_base(&info), confirm.as_deref(), &info.branch).map_err(|d| match d {
                    Deny::NoStaged => refuse(ErrorCode::Conflict, Reason::NothingStaged, "no file is staged"),
                    Deny::NoMessage => refuse(ErrorCode::BadRequest, Reason::EmptyMessage, "the commit has no message"),
                    Deny::ConfirmBase => refuse(ErrorCode::Conflict, Reason::ConfirmBase, format!("{} is a base branch: the commit needs a yes for it", info.branch)),
                })?;
                said(changes::run_cmd(&top, "git", &commit_args(message)))
            })
            .await
        }
        Command::PushChanges { session_id } => {
            let at = on(h, move |h| h.checkout_to_write(&session_id)).await?;
            smol::unblock(move || {
                let top = at.top()?;
                let (_, info) = changes::read(&top);
                if info.branch.is_empty() {
                    return Err(no_branch());
                }
                said(changes::run_cmd(&top, "git", &push_args(&info.branch, info.has_upstream)))
            })
            .await
        }
        Command::GetPullRequestPage { session_id } => {
            let at = on(h, move |h| h.checkout_of(&session_id)).await?;
            smol::unblock(move || {
                let (_, info) = changes::read(&at.top()?);
                if info.branch.is_empty() {
                    return Err(no_branch());
                }
                let base = crate::orchestra::base_branch(&at.project).filter(|b| *b != info.branch);
                let url = info.remote_url.as_deref().and_then(|r| pr_page(r, base.as_deref(), &info.branch)).ok_or_else(|| refuse(ErrorCode::NotAvailable, Reason::SiteUnknown, "the repository is not on GitHub or GitLab"))?;
                if !info.has_upstream {
                    return Err(refuse(ErrorCode::Conflict, Reason::NotPushed, "push the branch first"));
                }
                Ok(PullRequestPage { url }.into())
            })
            .await
        }
        Command::ReviewChanges { session_id, comments } => {
            if comments.is_empty() || comments.iter().any(|c| c.comment.trim().is_empty()) {
                return Err(refuse(ErrorCode::BadRequest, Reason::EmptyMessage, "a comment is empty, or there is none"));
            }
            // `review_prompt` takes the line with its sign.
            let one = |c: LineComment| moe_core::diff::Comment { file: c.path, kind: if c.removed { moe_core::diff::Kind::Del } else { moe_core::diff::Kind::Add }, no: c.line, line: format!(" {}", c.text), body: c.comment };
            let message = moe_core::diff::review_prompt(&comments.into_iter().map(one).collect::<Vec<_>>());
            on(h, move |h| {
                h.sid(&session_id)?;
                h.headless_deliver(&Command::Send { session_id, message, priority: None, images: vec![], files: vec![], uploads: vec![] })
            })
            .await
        }
        Command::GetBlastRadius { session_id } => {
            let at = on(h, move |h| {
                let at = h.checkout_of(&session_id)?;
                if h.blast_radius.load(Relaxed) { Ok(at) } else { Err(refuse(ErrorCode::NotAvailable, Reason::BlastOff, "the blast radius is turned off in the settings")) }
            })
            .await?;
            smol::unblock(move || {
                let top = at.top()?;
                let mut report = changes::blast_radius(&at.project, &top, &changes::read(&top).0);
                // The worst come first, and the totals still count all of them.
                report.nodes.truncate(NODES_MAX);
                let mut left = USERS_MAX;
                for t in report.nodes.iter_mut().flat_map(|n| &mut n.touched) {
                    let cut = t.users.len().saturating_sub(left);
                    t.users.truncate(left);
                    (t.more, left) = (t.more + u32::try_from(cut).unwrap_or(u32::MAX), left - t.users.len());
                }
                Ok(report.into())
            })
            .await
        }
        Command::SetBlastRadius { on: want } => {
            on(h, move |h| {
                h.blast_radius.store(want, Relaxed);
                crate::settings::save_blast_radius(want);
                Ok(Reply::Ack)
            })
            .await
        }
        Command::GetMachineUse => {
            let (meter, mut names) = on(h, |h| Ok((h.meter.clone(), h.names()))).await?;
            smol::unblock(move || {
                let owners = meter.sample(names.shells()).into_iter().map(|e| names.owner(e)).collect();
                names.worktrees.retain(|(dir, _)| dir.is_dir());
                Ok(MachineUse { owners, worktrees: names.worktrees.into_iter().map(|(_, w)| w).collect() }.into())
            })
            .await
        }
        Command::MeasureDisk => {
            let (meter, names, projects) = on(h, |h| Ok((h.meter.clone(), h.names(), h.projects.clone()))).await?;
            smol::unblock(move || {
                // One at a time: the second one waits, and finds most sizes read.
                let mut cache = meter.disk.lock().unwrap_or_else(PoisonError::into_inner);
                let folders = crate::orchestra::build_folders(&projects);
                let dirs: Vec<PathBuf> = folders.iter().map(|f| f.dir.clone()).collect();
                let (uses, builds_total) = real_disk::measure(&dirs, &mut cache);
                let build = |(f, u): (BuildFolder, DiskUse)| {
                    let (kind, card) = match f.kind {
                        BuildKind::Project => ("project", None),
                        BuildKind::Integrate => ("integrate", None),
                        BuildKind::Worktree(card) => ("worktree", Some(card)),
                        BuildKind::Shared => ("shared", None),
                    };
                    BuildSize { dir: f.dir.display().to_string(), project: f.project.display().to_string(), card, kind: kind.into(), occupied: u.occupied, freed: u.freed }
                };
                let worktrees = names.worktrees.iter().filter(|(dir, _)| dir.is_dir()).map(|(dir, w)| WorktreeSize { card: w.card, bytes: resources::dir_size(dir) }).collect();
                Ok(DiskSizes { worktrees, builds: folders.into_iter().zip(uses).map(build).collect(), builds_total }.into())
            })
            .await
        }
        Command::EndProcess { pid, name } => {
            let (meter, names) = on(h, |h| Ok((h.meter.clone(), h.names()))).await?;
            smol::unblock(move || {
                // Looked for again among what is Moe's: the client's word is only which one.
                let found = meter.sample(names.shells()).into_iter().find_map(|e| e.procs.iter().position(|(_, p)| p.pid == pid).map(|i| (e, i)));
                let Some((e, i)) = found.filter(|(e, i)| e.procs[*i].1.name == name) else {
                    return Err(refuse(ErrorCode::NotFound, Reason::ProcessGone, "the process ended, or is not one of Moe's"));
                };
                if !resources::may_end(&e, i, names.stray(&e.owner)) {
                    return Err(refuse(ErrorCode::Forbidden, Reason::ProcessNotOurs, "this process ends with its session, its tab or Moe itself"));
                }
                let procs = resources::subtree(&e, i);
                tracing::info!(pid, name, owner = ?e.owner, of = procs.len(), "ending a process tree for a client");
                let ended = resources::kill_all(&mut meter.sys.lock().unwrap_or_else(PoisonError::into_inner), &procs);
                if ended == 0 { Err(refuse(ErrorCode::Conflict, Reason::ProcessGone, "nothing could be ended")) } else { Ok(ProcessEnded { ended, of: procs.len() }.into()) }
            })
            .await
        }
        Command::RemoveWorktree { card } => {
            let (dir, c) = on(h, move |h| {
                let c = h.cached_card(card).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::CardNotFound, "no such card"))?;
                let dir = h.sessions.iter().find(|s| s.card_id == Some(card) && s.worktree.is_some()).and_then(|s| s.worktree.clone()).ok_or_else(no_worktree)?;
                if c.lane != "done" {
                    return Err(refuse(ErrorCode::Conflict, Reason::CardNotDone, "the card is not done"));
                }
                Ok((dir, c))
            })
            .await?;
            smol::unblock(move || {
                if !dir.is_dir() {
                    return Err(no_worktree());
                }
                // Git refuses it too, but only after the project's archive script ran.
                if !changes::read(&dir).0.is_empty() {
                    return Err(refuse(ErrorCode::Conflict, Reason::WorktreeDirty, "the checkout has changes that are not committed"));
                }
                crate::orchestra::remove_worktree(Path::new(&c.project), &dir, &c.branch.unwrap_or_default(), card).map(|()| Reply::Ack).map_err(git_refused)
            })
            .await
        }
        Command::GetSideChat { session_id } => {
            on(h, move |h| {
                let main = h.sid(&session_id)?;
                Ok(h.side_chat(main).into())
            })
            .await
        }
        Command::SendSideChat { session_id, message } => {
            if message.trim().is_empty() {
                return Err(refuse(ErrorCode::BadRequest, Reason::EmptyMessage, "the message is empty"));
            }
            let key = session_id.clone();
            let (main, cwd) = on(h, move |h| {
                let main = h.sid(&key)?;
                Ok((main, h.session(main).map_or_default(|s| s.cwd.clone())))
            })
            .await?;
            let branch = smol::unblock(move || crate::session::git_branch(&cwd)).await;
            on(h, move |h| h.send_side_chat(main, branch, message)).await
        }
        Command::GetPluginUi { .. } | Command::GetPluginView { .. } | Command::RunPluginAction { .. } | Command::PressAgentBand { .. } => crate::client_plugins::plugin_command(h, cmd).await,
        Command::GetDesign { .. }
        | Command::RenderDesign { .. }
        | Command::GetDesignLayers { .. }
        | Command::PickDesignLayer { .. }
        | Command::AddDesignComment { .. }
        | Command::ReplyDesignComment { .. }
        | Command::ResolveDesignComment { .. }
        | Command::PreviewDesign { .. } => crate::client_design::design_command(h, cmd).await,
        other => Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not a panel command", other.kind()))),
    }
}

/// `path` with its links followed, when it is `root` or below it.
pub(crate) fn inside(root: &Path, path: &Path) -> Result<PathBuf, ProtoError> {
    let outside = || refuse(ErrorCode::Forbidden, Reason::OutsideSession, "the path is not inside the session's folder");
    let root = root.canonicalize().map_err(|_| refuse(ErrorCode::NotFound, Reason::FolderMissing, "the session's folder is gone"))?;
    let path = root.join(path).canonicalize().map_err(|_| refuse(ErrorCode::NotFound, Reason::FolderMissing, "no such folder"))?;
    if path.starts_with(&root) { Ok(path) } else { Err(outside()) }
}

// ---- changes ----

/// A session's checkout, as its commands of git need it.
pub(crate) struct Checkout {
    cwd: PathBuf,
    /// The project whose base branch counts.
    project: PathBuf,
}

impl Checkout {
    fn top(&self) -> Result<PathBuf, ProtoError> {
        changes::top(&self.cwd).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::NotARepository, "the session's folder is not in a git repository"))
    }

    fn on_base(&self, info: &GitStatusInfo) -> bool {
        !info.branch.is_empty() && is_base_branch(&info.branch, crate::orchestra::base_branch(&self.project).as_deref())
    }
}

impl Host {
    fn checkout_of(&self, key: &str) -> Result<Checkout, ProtoError> {
        let sid = self.sid(key)?;
        let s = self.session(sid).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::SessionNotFound, "no such session"))?;
        Ok(Checkout { cwd: s.cwd.clone(), project: self.project_of(sid).unwrap_or_else(|| s.cwd.clone()) })
    }

    /// The same, for a command that writes: not while an integrate merges in the project's own checkout.
    fn checkout_to_write(&self, key: &str) -> Result<Checkout, ProtoError> {
        let own = self.session(self.sid(key)?).is_some_and(|s| s.worktree.is_some());
        if self.integrating.is_some() && !own {
            return Err(refuse(ErrorCode::Conflict, Reason::IntegrateBusy, "a card is being integrated in this checkout; try again when it is done"));
        }
        self.checkout_of(key)
    }
}

/// What git says of the checkout, when every one of `paths` is a changed file of it: a client names no other file.
fn changed(top: &Path, paths: &[String]) -> Result<(changes::Files, GitStatusInfo), ProtoError> {
    let (files, info) = changes::read(top);
    match paths.iter().find(|p| !files.iter().any(|(f, _, _)| f == *p) && !info.staged.contains(*p)) {
        Some(p) => Err(refuse(ErrorCode::NotFound, Reason::FileUnchanged, format!("{p} has no changes in this checkout"))),
        None => Ok((files, info)),
    }
}

fn git_refused(e: String) -> ProtoError {
    refuse(ErrorCode::Conflict, Reason::GitRefused, e)
}

fn no_branch() -> ProtoError {
    refuse(ErrorCode::Conflict, Reason::NoBranch, "no branch is checked out")
}

/// The first line of what git said, as the current app shows it.
fn said(r: Result<String, String>) -> Answer {
    r.map(|out| MessageReply { message: out.lines().next().unwrap_or_default().to_string() }.into()).map_err(git_refused)
}

// ---- the side chat ----

impl Host {
    fn side_chat(&self, main: u64) -> SideChat {
        let side = self.sides.lock().unwrap_or_else(PoisonError::into_inner).get(&main).copied();
        SideChat { session_id: side.and_then(|id| self.session(id)).map(|s| s.key.clone()) }
    }

    /// As the current app's `side_send`, which makes its session through the window.
    fn send_side_chat(&mut self, main: u64, branch: Option<String>, message: String) -> Answer {
        let key = match self.side_chat(main).session_id {
            Some(key) => key,
            None => {
                let gone = || refuse(ErrorCode::NotFound, Reason::SessionNotFound, "no such session");
                let s = self.session(main).ok_or_else(gone)?;
                let (agent, cwd, assign) = (s.agent, s.cwd.clone(), crate::sessions::side_assign(s.display_title(), &crate::sessions::transcript_context(s)));
                let id = self.create_background_session(agent, cwd, Some(main), branch);
                self.edit(id, crate::edit::SessionEdit::Assign(assign));
                self.sides.lock().unwrap_or_else(PoisonError::into_inner).insert(main, id);
                tracing::info!(main, side = id, "side chat started by a client");
                self.session(id).ok_or_else(gone)?.key.clone()
            }
        };
        if self.sessions.iter().any(|s| s.key == key && s.running) {
            return Err(refuse(ErrorCode::Conflict, Reason::SideChatBusy, "the side chat is still answering"));
        }
        self.headless_deliver(&Command::Send { session_id: key, message, priority: None, images: vec![], files: vec![], uploads: vec![] })?;
        Ok(self.side_chat(main).into())
    }
}

// ---- the task manager ----

/// What the task manager's commands keep between two of them.
#[derive(Default)]
pub struct Meter {
    sys: Mutex<sysinfo::System>,
    disk: Mutex<real_disk::Cache>,
}

impl Meter {
    fn sample(&self, shells: Vec<(Owner, u32)>) -> Vec<Entry> {
        resources::sample(&mut self.sys.lock().unwrap_or_else(PoisonError::into_inner), &resources::Targets::with_shells(shells))
    }
}

/// Who is who, taken from the Host in one go.
struct Names {
    /// Id, key, title and project of the sessions that are not archived.
    sessions: Vec<(u64, String, String, String)>,
    shells: Vec<(Owner, u32, String)>,
    worktrees: Vec<(PathBuf, WorktreeInfo)>,
}

impl Host {
    fn names(&self) -> Names {
        let mut worktrees: Vec<(PathBuf, WorktreeInfo)> = vec![];
        for s in &self.sessions {
            if let (Some(dir), Some(card)) = (&s.worktree, s.card_id)
                && !worktrees.iter().any(|(d, _)| d == dir)
                && let Some(c) = self.cached_card(card)
            {
                worktrees.push((dir.clone(), WorktreeInfo { card, code: crate::store::code_of(card), project: c.project, branch: c.branch.unwrap_or_default(), done: c.lane == "done" }));
            }
        }
        let session = |s: &crate::session::Session| (s.id, s.key.clone(), s.title.clone(), self.project_of(s.id).unwrap_or_else(|| s.cwd.clone()).display().to_string());
        Names { sessions: self.sessions.iter().filter(|s| !s.archived).map(|s| session(s)).collect(), shells: self.terminals.lock().shells(), worktrees }
    }
}

impl Names {
    fn shells(&self) -> Vec<(Owner, u32)> {
        self.shells.iter().map(|(o, pid, _)| (o.clone(), *pid)).collect()
    }

    fn stray(&self, o: &Owner) -> bool {
        matches!(o, Owner::Session(k) if !self.sessions.iter().any(|(_, key, _, _)| key == k))
    }

    fn owner(&self, e: Entry) -> OwnerUse {
        let stray = self.stray(&e.owner);
        let session = self.sessions.iter().find(|(id, key, _, _)| match &e.owner {
            Owner::Session(k) => key == k,
            Owner::Term(sid, _) => id == sid,
            _ => false,
        });
        let (kind, tab) = match &e.owner {
            Owner::Moe => (OwnerKind::Moe, None),
            Owner::Jobs => (OwnerKind::Jobs, None),
            Owner::Session(_) if stray => (OwnerKind::Stray, None),
            Owner::Session(_) => (OwnerKind::Session, None),
            Owner::Term(_, tab) => (OwnerKind::Terminal, Some(tab.to_string())),
            Owner::Figcraft => (OwnerKind::Figcraft, None),
        };
        let title = self.shells.iter().find(|(o, _, _)| *o == e.owner).map(|(_, _, t)| t.clone());
        let process = |(i, (depth, p)): (usize, &(usize, Proc))| ProcessUse { pid: p.pid, depth: u32::try_from(*depth).unwrap_or(u32::MAX), name: p.name.clone(), label: p.label.clone(), cpu: p.cpu, mem: p.mem, can_end: resources::may_end(&e, i, stray) };
        OwnerUse {
            kind,
            name: title.or_else(|| session.map(|s| s.2.clone())).unwrap_or_default(),
            session_id: session.map(|s| s.1.clone()),
            tab,
            project: session.map(|s| s.3.clone()),
            cpu: e.cpu,
            mem: e.mem,
            processes: e.procs.iter().enumerate().take(PROCESSES_MAX).map(process).collect(),
        }
    }
}

fn no_worktree() -> ProtoError {
    refuse(ErrorCode::NotFound, Reason::WorktreeMissing, "the card has no checkout on this computer")
}

// ---- terminal ----

fn no_tab() -> ProtoError {
    refuse(ErrorCode::NotFound, Reason::TabNotFound, "no such terminal tab")
}

fn opened(id: u32) -> Reply {
    TermOpened { tab: id.to_string() }.into()
}

fn not_opened(e: OpenError) -> ProtoError {
    match e {
        OpenError::TooMany => refuse(ErrorCode::Conflict, Reason::TooMany, e.to_string()),
        OpenError::Term(_) | OpenError::Exe(_) => refuse(ErrorCode::Internal, Reason::SystemFailed, e.to_string()),
    }
}

fn tab_view(t: &TermTab) -> TermTabView {
    TermTabView { tab: t.id.to_string(), title: t.name(), cwd: t.cwd.display().to_string(), running: !t.term.exited(), by_agent: t.by_agent, task: t.run.clone() }
}

async fn read_term(h: &HostHandle, tab: String, since: Option<u64>, wait: Duration) -> Answer {
    let terms = on(h, |h| {
        h.close_ended_tabs();
        Ok(h.terminals.clone())
    })
    .await?;
    let end = Instant::now() + wait;
    loop {
        // Locked again at every look: a tab closed meanwhile ends the wait.
        let term = terms.lock().read(&tab).map(|t| (t.term.clone(), t.name())).ok_or_else(no_tab)?;
        // Read before the screen: what is written in between shows again next time, and is never missed.
        let revision = term.0.revision();
        if since != Some(revision) || Instant::now() >= end {
            return Ok(smol::unblock(move || screen(tab, &term.0, term.1, revision, since == Some(revision))).await.into());
        }
        smol::Timer::after(LOOK).await;
    }
}

fn screen(tab: String, term: &moe_term::Term, title: String, revision: u64, same: bool) -> TermScreen {
    let grid = term.snapshot();
    let rows = (!same).then(|| {
        let rows: Vec<Vec<TermRun>> = grid.rows.iter().map(|r| runs(r)).collect();
        if rows.iter().map(Vec::len).sum::<usize>() <= RUNS_MAX { rows } else { grid.text().lines().map(|l| vec![TermRun { text: l.into(), ..TermRun::default() }]).collect() }
    });
    TermScreen { tab, title, running: !term.exited(), revision, rows, cursor: grid.cursor, cursor_visible: grid.cursor_visible, app_cursor: term.app_cursor() }
}

/// A row as runs of cells that look the same, without the blank end of the line.
fn runs(row: &[moe_term::Cell]) -> Vec<TermRun> {
    let hex = |c: moe_term::Rgb| u32::from_be_bytes([0, c.r, c.g, c.b]);
    let mut out: Vec<TermRun> = vec![];
    for c in row {
        let look = TermRun { text: String::new(), fg: (c.fg != moe_term::DEFAULT_FG).then(|| hex(c.fg)), bg: c.bg.map(hex), bold: c.bold, italic: c.italic, underline: c.underline, inverse: c.inverse };
        match out.last_mut() {
            Some(last) if TermRun { text: String::new(), ..last.clone() } == look => last.text.push(c.ch),
            _ => out.push(TermRun { text: c.ch.into(), ..look }),
        }
    }
    if let Some(last) = out.last_mut()
        && last.bg.is_none()
        && !last.inverse
        && !last.underline
    {
        last.text.truncate(last.text.trim_end_matches(' ').len());
        if last.text.is_empty() {
            out.pop();
        }
    }
    out
}

// ---- tasks ----

fn project_tasks(dir: &Path) -> ProjectTasksReply {
    let p = run_task::project_tasks(dir);
    let row = |t: moe_core::tasks::TaskDef| ProjectTask { kind: t.kind(), confirm: t.needs_confirm(), name: t.name, cmd: t.cmd, on: t.on };
    ProjectTasksReply { tasks: p.tasks.into_iter().map(row).collect(), text: std::fs::read_to_string(p.root.join(moe_core::tasks::TASKS_FILE)).unwrap_or_default(), error: p.error }
}

fn not_started(e: StartError) -> ProtoError {
    let (code, reason) = match &e {
        StartError::Off => (ErrorCode::NotAvailable, Reason::TasksOff),
        StartError::Unknown { .. } => (ErrorCode::NotFound, Reason::TaskUnknown),
        StartError::NeedsApproval(_) => (ErrorCode::Conflict, Reason::TaskNeedsApproval),
        StartError::Multiline | StartError::Refused(_) => (ErrorCode::BadRequest, Reason::Refused),
        StartError::Io(_) => (ErrorCode::Internal, Reason::SystemFailed),
    };
    refuse(code, reason, e.to_string())
}
