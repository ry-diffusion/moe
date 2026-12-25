//! The desktop's half of `run_task` (card #824): the composer's tasks item reads the Host's memory view, the item's cancel and
//! "open in terminal", and the Terminal tab a run becomes when its agent is no longer in a turn (stopped, interrupted, its turn
//! ended, or Moe restarted). A tab runs `moe task-attach`, which follows the log and turns Ctrl-C into a cancel; the run itself
//! is a detached process and never belongs to the tab.

use std::time::Duration;

use gpui::{AppContext as _, Context, Window};
use moe_core::tasks::record::Record;
use moe_core::tasks::view::SessionTasks;
use moe_host::terminals;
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
        let followed = self.panels.terms.lock().followed.clone();
        let due = moe_host::run_task::tabs_to_open(&runs, |key| self.sessions().by_key(key).map(|s| s.turn_active() || s.connecting()), |id| followed.contains(id));
        for r in due {
            // Once, opened or not. A session that is gone has nobody to show it to (the composer of another one still lists it in the total).
            self.panels.terms.lock().followed.insert(r.id.clone());
            let Some(sid) = r.session.as_deref().and_then(|k| self.sessions().by_key(k)).map(moe_proto::SessionRead::id) else { continue };
            if let Err(e) = terminals::open_run(&self.panels.terms, sid, &r) {
                tracing::warn!(id = %r.id, error = %e, "run_task tab not opened");
            }
            cx.notify();
        }
    }

    /// [`terminals::Tabs::close_ended`] with what this window shows.
    fn close_tabs_of_ended_runs(&mut self, runs: &[Record], cx: &mut Context<Self>) {
        let on_screen = self.current_id().filter(|s| self.board.is_none() && self.layout_of(*s).is_some_and(|l| l.shows(Pane::Terminal)));
        if self.panels.terms.lock().close_ended(runs, on_screen) > 0 {
            cx.notify();
        }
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
        let tab = match terminals::open_run(&self.panels.terms, sid, &r) {
            Ok(tab) => tab,
            Err(e) => return tracing::warn!(id, error = %e, "run_task tab not opened"),
        };
        if !self.layout_of(sid).is_some_and(|l| l.shows(Pane::Terminal)) {
            self.toggle_pane(Pane::Terminal, window, cx);
        }
        // Like a click on the tab: shown and given the keyboard (card #857).
        self.local_term_select(sid, tab, window, cx);
        cx.notify();
    }
}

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
        m.update(vcx, |m, _| moe_host::terminals::open_run(&m.panels.terms, sid, &run(id, State::Running)).expect("a tab"))
    }

    fn sweep(m: &Entity<Moe>, vcx: &mut VisualTestContext, runs: &[Record]) {
        m.update(vcx, |m, cx| m.close_tabs_of_ended_runs(runs, cx));
    }

    fn tabs(m: &Entity<Moe>, vcx: &mut VisualTestContext) -> usize {
        m.update(vcx, |m, _| m.panels.terms.lock().of.values().map(Vec::len).sum())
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
        assert!(m.update(vcx, |m, _| m.panels.terms.lock().shown.is_empty()), "no tab is on show");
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
        let shell = m.update(vcx, |m, _| m.panels.terms.lock().of[&sid][0].id);
        let read = open(&m, vcx, sid, "c1198-read");
        let other = open(&m, vcx, sid, "c1198-other");
        let ids = |m: &Moe| m.panels.terms.lock().of.get(&sid).map(|v| v.iter().map(|t| t.id).collect::<Vec<_>>()).unwrap_or_default();
        m.update(vcx, |m, _| m.panels.terms.lock().shown.insert(sid, read));
        sweep(&m, vcx, &[]);
        assert_eq!(m.update(vcx, |m, _| ids(m)), [shell, read], "the one being read stays, {other} goes");
        // The user moves to a tab of their own: the ended one goes and theirs stays on show.
        let own = m.update(vcx, |m, _| m.open_term_tab(sid, std::path::Path::new("/tmp"), None, false, 30, 110).expect("a tab"));
        sweep(&m, vcx, &[]);
        assert_eq!(m.update(vcx, |m, _| (ids(m), m.panels.terms.lock().shown[&sid])), (vec![shell, own], own));
        // Typed into while the run was live: a shell like any other.
        let used = open(&m, vcx, sid, "c1198-used");
        m.update(vcx, |m, cx| {
            m.panels.terms.lock().shown.insert(sid, used);
            let ev = gpui::KeyDownEvent { keystroke: gpui::Keystroke::parse("a").expect("a key"), is_held: false, prefer_character_input: false };
            m.local_term_key(sid, &ev, cx);
            m.panels.terms.lock().shown.insert(sid, own);
        });
        sweep(&m, vcx, &[]);
        assert_eq!(m.update(vcx, |m, _| ids(m)), [shell, own, used]);
    }
}
