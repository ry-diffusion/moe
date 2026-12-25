//! The commands of the side panels (card MOE-1105, stage 6 of the Rune app): terminal, tasks, changes, manager, design, plugins and the side
//! chat. The path is the one of [`client_board`](crate::client_board): `serve_hub` hands them here, what waits runs off the actor, and every
//! answer is done or a refusal with its [`Reason`]. The rules live where the current app uses them too. Who may send which command is the
//! daemon's `policy` (ADR 0064).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use base64::Engine as _;
use moe_proto::{Command, ErrorCode, ProjectTask, ProjectTasksReply, ProtoError, Reason, Reply, RequestId, TaskStarted, TermOpened, TermRun, TermScreen, TermTabView, TermTabs};

use crate::actor::HostHandle;
use crate::client_board::{closing, on, write_project_file};
use crate::client_write::{Answer, refuse};
use crate::host::Host;
use crate::hub::Hub;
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
        if self.headless {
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
