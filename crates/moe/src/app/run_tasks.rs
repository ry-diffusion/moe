//! The desktop's half of `run_task` (card #824): the composer's tasks item reads the Host's memory view, the item's cancel and
//! "open in terminal", and the Terminal tab a run becomes when its agent is no longer in a turn (stopped, interrupted, its turn
//! ended, or Moe restarted). A tab runs `moe task-attach`, which follows the log and turns Ctrl-C into a cancel; the run itself
//! is a detached process and never belongs to the tab.

use std::collections::HashSet;
use std::time::Duration;

use gpui::{AppContext as _, Context, Window};
use moe_core::tasks::record::State;
use moe_ui::tasks_chip::TasksChip;

use crate::app::Moe;
use crate::tiles::Pane;

/// How often the item redraws while something runs (the #776 grid: 8 Hz).
const TICK: Duration = Duration::from_millis(125);

impl Moe {
    /// The item for the open session: its runs, its card's gates, the queues used recently. None: a remote host (its runs are not
    /// on this machine) or nothing recent.
    pub(crate) fn tasks_chip_now(&self) -> Option<TasksChip> {
        if !moe_ui::shell::ShellReads::files_local(self) {
            return None;
        }
        let sid = self.current_id()?;
        let s = self.sessions().get(sid)?;
        let view = moe_host::run_task::status::view();
        let (mine, others) = view.for_session(Some(s.key()), s.card_id());
        let mut mine: Vec<_> = mine.into_iter().cloned().collect();
        // Live first (running, then waiting), then the ended ones, newest first.
        mine.sort_by_key(|t| (match t.state {
            State::Running => 0,
            State::Queued => 1,
            _ => 2,
        }, t.ended_ago.unwrap_or(0)));
        let chip = TasksChip { mine, queues: view.queues, others, heavy: view.heavy, remotes: view.remotes };
        (!chip.is_empty()).then_some(chip)
    }

    /// Starts the item's clock: 8 redraws a second while a task is live, and the tabs of runs whose agent stopped.
    pub(crate) fn start_tasks_tick(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut last: Option<TasksChip> = None;
            loop {
                cx.background_executor().timer(TICK).await;
                let go = this.update(cx, |this, cx| {
                    let now = this.tasks_chip_now();
                    if now != last {
                        last = now;
                        cx.notify();
                    }
                    this.open_tabs_of_stopped_runs(cx);
                });
                if go.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// The runs whose session is no longer in a turn get a Terminal tab in that session, once each (card #824: the run survives
    /// the agent and the user sees it there, live, and can stop it).
    fn open_tabs_of_stopped_runs(&mut self, cx: &mut Context<Self>) {
        if !moe_ui::shell::ShellReads::files_local(self) {
            return;
        }
        let runs = moe_host::run_task::tracked();
        if runs.iter().all(|r| r.state.ended()) {
            return;
        }
        let opened = &self.panels.task_tabs;
        let due = moe_host::run_task::tabs_to_open(&runs, |key| self.sessions().by_key(key).map(|s| s.turn_active() || s.connecting()), |id| opened.contains(id));
        for r in due {
            let Some(sid) = r.session.as_deref().and_then(|k| self.sessions().by_key(k)).map(moe_proto::SessionRead::id) else {
                // The session is gone: nobody to show it to (the composer of another session still lists it in the machine's total).
                self.panels.task_tabs.insert(r.id.clone());
                continue;
            };
            if let Err(e) = self.open_task_tab(sid, &r) {
                tracing::warn!(id = %r.id, error = %e, "run_task tab not opened");
            }
            self.panels.task_tabs.insert(r.id.clone());
            cx.notify();
        }
    }

    /// A Terminal tab in session `sid` that follows run `r` (`moe task-attach`).
    fn open_task_tab(&mut self, sid: u64, r: &moe_core::tasks::record::Record) -> Result<u32, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let cmd = moe_host::run_task::attach_command(&exe, r);
        let cwd = std::path::PathBuf::from(&r.cwd);
        let id = self.open_term_tab(sid, &cwd, Some(format!("{} · {}", r.name, r.id)), true, 30, 110).map_err(|e| e.to_string())?;
        if let Some(t) = self.panels.terms.get(&sid).and_then(|v| v.iter().find(|t| t.id == id)) {
            t.term.write(format!("{cmd}\r").as_bytes());
        }
        tracing::info!(sid, tab = id, run = %r.id, "run_task shown in a terminal tab");
        Ok(id)
    }

    /// The item's "Cancel": the runner sees the marker and stops its process group.
    pub(crate) fn task_cancel_now(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_string();
        cx.background_spawn(async move {
            if !moe_host::run_task::cancel(&id) {
                tracing::info!(id, "cancel: the run already ended");
            }
        })
        .detach();
    }

    /// The item's "Open in terminal": the run's tab in the open session (a new one unless it has one), and the Terminal pane shown.
    pub(crate) fn task_open_terminal_now(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sid) = self.current_id() else { return };
        let Some(r) = moe_host::run_task::tracked().into_iter().find(|r| r.id == id) else { return };
        let title = format!("{} · {}", r.name, r.id);
        let existing = self.panels.terms.get(&sid).and_then(|v| v.iter().find(|t| t.title == title)).map(|t| t.id);
        let tab = match existing {
            Some(t) => Some(t),
            None => self.open_task_tab(sid, &r).map_err(|e| tracing::warn!(id, error = %e, "run_task tab not opened")).ok(),
        };
        let Some(tab) = tab else { return };
        self.panels.task_tabs.insert(r.id.clone());
        if !self.layout_of(sid).is_some_and(|l| l.shows(Pane::Terminal)) {
            self.toggle_pane(Pane::Terminal, window, cx);
        }
        // Like a click on the tab: shown and given the keyboard (card #857).
        self.local_term_select(sid, tab, window, cx);
        cx.notify();
    }
}

/// The ids of runs that already have a tab (so a run gets one at most once).
pub type TaskTabs = HashSet<String>;
