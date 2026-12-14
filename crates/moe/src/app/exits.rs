//! Exits (card #633): what is leaving the screen, and the one timer that lets it go.
//!
//! The wait is a deadline from `moe_ui::exit` (the motion module's exit duration), armed as one timer on the executor: nothing
//! renders while it waits, and with nothing leaving there is no timer at all.

use std::time::Instant;

use std::sync::Arc;

use gpui::Context;
use moe_core::Cmd;
use moe_ui::exit::Lingering;

use super::Moe;
use crate::view::composer::QueueSnap;

/// The `/` and `@` list as it was drawn: kept while the list leaves.
pub struct SlashSnap {
    pub cmds: Vec<Cmd>,
    pub sel: usize,
    pub mark: char,
}

/// The popovers whose close is animated: the library's popover is told to stay open while it leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pop {
    /// The context ring of the composer.
    Ctx,
    /// The progress list in the title bar.
    Progress,
    /// The "Slow I/O" list in the title bar.
    SlowIo,
}

impl Pop {
    const ALL: [Pop; 3] = [Pop::Ctx, Pop::Progress, Pop::SlowIo];

    fn at(self) -> usize {
        self as usize
    }
}

/// A tab of the main area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tab {
    Chat,
    /// The Board of this project.
    Board(std::path::PathBuf),
}

impl Tab {
    pub fn is_board(&self) -> bool {
        matches!(self, Tab::Board(_))
    }
}

/// An outgoing tab: drawn fading out under the incoming one until its exit is over (`board` = it was the Board).
#[derive(Default)]
pub struct TabExit {
    /// The tab on screen at the last frame: The Board or the Orchestrator.
    pub seen: Option<Tab>,
    /// The tab that left (the Board keeps its project, to draw it again), until its exit is over.
    pub leaving: Lingering<Tab>,
}

/// Everything in the view that leaves with an exit (card #633), next to the models that own the rest (`toasts`).
#[derive(Default)]
pub struct ViewExits {
    pub slash: Lingering<SlashSnap>,
    pub sleep: Lingering<(u64, String)>,
    pub queue: Lingering<QueueSnap>,
    pub agent: Lingering<(u64, Arc<serde_json::Value>)>,
    pub tab: TabExit,
    /// Whether each popover is asked open (what the user did), apart from whether it is still drawn (it leaves first).
    pub pop_want: [bool; 3],
    pub pop: [Lingering<()>; 3],
}

/// The timer that wakes the shell at the earliest exit deadline.
#[derive(Default)]
pub struct ExitWake {
    at: Option<Instant>,
    _task: Option<gpui::Task<()>>,
}

impl Moe {
    /// The earliest moment something that is leaving should be let go.
    fn next_exit_deadline(&self) -> Option<Instant> {
        let e = &self.exits;
        let mut all = vec![self.toasts.next_exit(), e.slash.deadline(), e.sleep.deadline(), e.queue.deadline(), e.agent.deadline(), e.tab.leaving.deadline()];
        all.extend(e.pop.iter().map(Lingering::deadline));
        all.into_iter().flatten().min()
    }

    #[cfg(test)]
    pub(crate) fn exit_wake_idle(&self) -> bool {
        self.exit_wake.at.is_none()
    }

    /// Lets go of everything whose exit is over; true when anything went.
    pub(crate) fn sweep_exits(&mut self, now: Instant) -> bool {
        let e = &mut self.exits;
        let mut any = self.toasts.sweep(now);
        any |= e.slash.sweep(now) | e.sleep.sweep(now) | e.queue.sweep(now) | e.agent.sweep(now) | e.tab.leaving.sweep(now);
        for l in &mut e.pop {
            any |= l.sweep(now);
        }
        any
    }

    /// Feeds each surface what it shows now, before the frame draws: what vanished starts leaving, what came back stops. Arms
    /// the wake for the earliest deadline. Called at the top of `render`; it only reads the model and the clock.
    pub(crate) fn sync_exits(&mut self, cx: &mut Context<Self>) {
        let (now, reduce) = (cx.background_executor().now(), moe_ui::motion::Motion::reduce(cx));
        let items = self.slash_items(cx);
        let slash = (!items.is_empty()).then(|| {
            let mark = crate::slash::popup(self.composer.read(cx).value().as_ref()).map_or('/', |(m, _)| m);
            SlashSnap { sel: self.slash_sel.min(items.len() - 1), cmds: items, mark }
        });
        let (sleep, queue) = (self.sleep_snap(), self.queue_snap());
        let sid = self.current_id();
        let agent = sid.zip(self.current().and_then(|s| s.transcript().above_prompt.clone()));
        // Another session's band is not drawn leaving in this one: switching sessions drops them at once.
        if self.exits.sleep.shown().is_some_and(|(s, _)| Some(s.0) != sid) {
            self.exits.sleep = Lingering::default();
        }
        if self.exits.queue.shown().is_some_and(|(s, _)| Some(s.sid) != sid) {
            self.exits.queue = Lingering::default();
        }
        if self.exits.agent.shown().is_some_and(|(s, _)| Some(s.0) != sid) {
            self.exits.agent = Lingering::default();
        }
        let e = &mut self.exits;
        e.slash.observe(slash, now, reduce);
        e.sleep.observe(sleep, now, reduce);
        e.queue.observe(queue, now, reduce);
        e.agent.observe(agent, now, reduce);
        for p in Pop::ALL {
            let want = e.pop_want[p.at()];
            e.pop[p.at()].observe(want.then_some(()), now, reduce);
        }
        let on_board = self.board.is_some();
        if let Some(was) = e.tab.seen.take_if(|was| was.is_board() != on_board) {
            // The tab that was on screen leaves; the one that is back (if it was leaving) stops leaving, same spring.
            e.tab.leaving.observe(Some(was), now, reduce);
            e.tab.leaving.observe(None, now, reduce);
        } else if e.tab.leaving.shown().is_some_and(|(l, _)| l.is_board() == on_board) {
            e.tab.leaving = Lingering::default();
        }
        e.tab.seen = Some(self.board.clone().map_or(Tab::Chat, Tab::Board));
        self.arm_exit_wake(cx);
    }

    /// Whether the popover is asked open, and whether it is drawn leaving. `open` is what the library's popover is told.
    pub(crate) fn pop_state(&self, p: Pop) -> (bool, bool) {
        match self.exits.pop[p.at()].shown() {
            Some(((), leaving)) => (true, leaving),
            None => (self.exits.pop_want[p.at()], false),
        }
    }

    /// The library's popover asks to open or close: a close starts the exit instead of removing the content.
    pub(crate) fn pop_set(&mut self, p: Pop, open: bool, cx: &mut Context<Self>) {
        self.exits.pop_want[p.at()] = open;
        cx.notify();
    }

    /// Arms (or re-arms) the one timer for the earliest deadline; cancels it when nothing leaves.
    pub(crate) fn arm_exit_wake(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.next_exit_deadline() else {
            self.exit_wake = ExitWake::default();
            return;
        };
        if self.exit_wake.at == Some(at) {
            return;
        }
        let wait = at.saturating_duration_since(cx.background_executor().now());
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| {
                this.exit_wake = ExitWake::default();
                let now = cx.background_executor().now();
                this.sweep_exits(now);
                this.arm_exit_wake(cx);
                cx.notify();
            })
            .ok();
        });
        self.exit_wake = ExitWake { at: Some(at), _task: Some(task) };
    }
}
