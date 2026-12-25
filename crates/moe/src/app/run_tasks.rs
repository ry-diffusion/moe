//! The desktop's half of `run_task` (card #824): the composer's tasks item reads the Host's memory view, the item's cancel and
//! "open in terminal", and the Terminal tab a run becomes when its agent is no longer in a turn (stopped, interrupted, its turn
//! ended, or Moe restarted). A tab runs `moe task-attach`, which follows the log and turns Ctrl-C into a cancel; the run itself
//! is a detached process and never belongs to the tab.

use std::collections::HashSet;
use std::time::Duration;

use gpui::{AppContext as _, Context, Window};
use moe_core::tasks::record::Record;
use moe_core::tasks::view::SessionTasks;
use moe_ui::tasks_chip::TasksChip;

use crate::app::Moe;
use crate::panels::TermTab;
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
        let SessionTasks { mine, others, queues, heavy, remotes } = moe_host::run_task::status::view().of_session(s.key(), s.card_id());
        let chip = TasksChip { mine, queues, others, heavy, remotes };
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
        self.close_tabs_of_ended_runs(&runs, cx);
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

    /// Closes the tabs whose run ended (card #1198): each held a login shell, up to 10,000 lines of scrollback (~26 MB) and a 2 MB parse
    /// buffer until Moe quit. The log stays on disk and "Open in terminal" shows it again. The tab the user is looking at waits until it
    /// leaves the screen, and one somebody typed in is a shell like any other.
    fn close_tabs_of_ended_runs(&mut self, runs: &[Record], cx: &mut Context<Self>) {
        let live = |id: &String| runs.iter().any(|r| r.id == *id && !r.state.ended());
        let ended = |t: &TermTab| t.run.as_ref().is_some_and(|id| !live(id));
        if !self.panels.terms.values().flatten().any(ended) {
            return;
        }
        let on_screen = self.current_id().filter(|s| self.board.is_none() && self.layout_of(*s).is_some_and(|l| l.shows(Pane::Terminal)));
        let mut closed = 0;
        let active = &mut self.panels.term_tab;
        self.panels.terms.retain(|sid, tabs| {
            let shown = active.get(sid).copied();
            let before = tabs.len();
            tabs.retain(|t| !ended(t) || (on_screen == Some(*sid) && shown == Some(t.id)));
            closed += before - tabs.len();
            if !tabs.iter().any(|t| Some(t.id) == shown) {
                match tabs.first() {
                    Some(t) => active.insert(*sid, t.id),
                    None => active.remove(sid),
                };
            }
            !tabs.is_empty()
        });
        if closed > 0 {
            tracing::info!(closed, "terminal tabs of ended runs closed");
            cx.notify();
        }
    }

    /// A Terminal tab in session `sid` that follows run `r` (`moe task-attach`).
    fn open_task_tab(&mut self, sid: u64, r: &Record) -> Result<u32, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let cmd = moe_host::run_task::attach_command(&exe, r);
        let cwd = std::path::PathBuf::from(&r.cwd);
        let id = self.open_term_tab(sid, &cwd, Some(format!("{} · {}", r.name, r.id)), true, 30, 110).map_err(|e| e.to_string())?;
        if let Some(t) = self.panels.terms.get_mut(&sid).and_then(|v| v.iter_mut().find(|t| t.id == id)) {
            t.run = Some(r.id.clone());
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

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use moe_core::tasks::record::{Record, State};
    use moe_ui::tiles::Pane;

    use crate::app::Moe;
    use crate::app::characterization::{add_session, moe};

    fn run(id: &str, state: State) -> Record {
        let mut r: Record = serde_json::from_value(serde_json::json!({
            "id": id, "name": "test", "kind": "test", "queue": "test", "cmd": "true", "cwd": "/tmp", "project": "/tmp",
            "log": "/nonexistent/1198.txt", "summary": "/nonexistent/1198.summary.txt", "state": "running", "created": 1,
        }))
        .expect("a record");
        r.state = state;
        r
    }

    fn open(m: &Entity<Moe>, vcx: &mut VisualTestContext, sid: u64, id: &str) -> u32 {
        m.update(vcx, |m, _| m.open_task_tab(sid, &run(id, State::Running)).expect("a tab"))
    }

    fn sweep(m: &Entity<Moe>, vcx: &mut VisualTestContext, runs: &[Record]) {
        m.update(vcx, |m, cx| m.close_tabs_of_ended_runs(runs, cx));
    }

    fn tabs(m: &Entity<Moe>, vcx: &mut VisualTestContext) -> usize {
        m.update(vcx, |m, _| m.panels.terms.values().map(Vec::len).sum())
    }

    /// Card #1198: every run whose agent had stopped left a login shell and its scrollback behind until Moe quit.
    #[gpui::test]
    fn the_tabs_of_ended_runs_do_not_pile_up(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let sid = add_session(&m, vcx, "c1198-pile", "worker", "/tmp");
        for i in 0..6 {
            let id = format!("c1198-{i}");
            open(&m, vcx, sid, &id);
            sweep(&m, vcx, &[run(&id, State::Running)]);
            assert_eq!(tabs(&m, vcx), 1, "run {i} is live: its tab stays, and only its tab");
            sweep(&m, vcx, &[run(&id, State::Done)]);
            assert_eq!(tabs(&m, vcx), 0, "run {i} ended: nothing of it stays");
        }
        assert!(m.update(vcx, |m, _| m.panels.term_tab.is_empty()), "no tab is on show");
    }

    #[gpui::test]
    fn a_tab_on_screen_or_used_by_hand_outlives_its_run(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let sid = add_session(&m, vcx, "c1198-keep", "worker", "/tmp");
        m.update_in(vcx, |m, window, cx| {
            m.with_host(move |h| {
                h.current = Some(sid);
                for s in &mut h.sessions {
                    s.transcript_loaded = true;
                }
            });
            m.sync_mirror();
            if !m.layout_mut(sid).has(Pane::Terminal) {
                m.toggle_pane(Pane::Terminal, window, cx);
            }
        });
        vcx.run_until_parked();
        // The pane drew, and drawing opens the user's own shell.
        let shell = m.update(vcx, |m, _| m.panels.terms[&sid][0].id);
        let read = open(&m, vcx, sid, "c1198-read");
        let other = open(&m, vcx, sid, "c1198-other");
        let ids = |m: &Moe| m.panels.terms.get(&sid).map(|v| v.iter().map(|t| t.id).collect::<Vec<_>>()).unwrap_or_default();
        m.update(vcx, |m, _| m.panels.term_tab.insert(sid, read));
        sweep(&m, vcx, &[]);
        assert_eq!(m.update(vcx, |m, _| ids(m)), [shell, read], "the one being read stays, {other} goes");
        // The user moves to a tab of their own: the ended one goes and theirs stays on show.
        let own = m.update(vcx, |m, _| m.open_term_tab(sid, std::path::Path::new("/tmp"), None, false, 30, 110).expect("a tab"));
        sweep(&m, vcx, &[]);
        assert_eq!(m.update(vcx, |m, _| (ids(m), m.panels.term_tab[&sid])), (vec![shell, own], own));
        // Typed into while the run was live: a shell like any other.
        let used = open(&m, vcx, sid, "c1198-used");
        m.update(vcx, |m, cx| {
            m.panels.term_tab.insert(sid, used);
            let ev = gpui::KeyDownEvent { keystroke: gpui::Keystroke::parse("a").expect("a key"), is_held: false, prefer_character_input: false };
            m.local_term_key(sid, &ev, cx);
            m.panels.term_tab.insert(sid, own);
        });
        sweep(&m, vcx, &[]);
        assert_eq!(m.update(vcx, |m, _| ids(m)), [shell, own, used]);
    }
}
