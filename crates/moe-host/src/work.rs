//! The host's own background work (card #354): timers, probes and reads run on the [`Runtime`]
//! thread, park their result in [`Done`] and tell the listener through [`Change`]. The shell applies
//! the result on its side of the boundary; nothing here touches GPUI or the `Moe` entity.
//!
//! [`Runtime`]: crate::host::Runtime

use std::time::Duration;

use crate::checks;
use crate::watchers::{Snapshot, Target};
use crate::host::{Change, Host};
use crate::store::{self, LoadedTranscript};

/// A transcript read, with whatever the caller probed beside it (an opaque payload the shell downcasts).
pub struct Loaded {
    pub transcripts: Vec<LoadedTranscript>,
    pub probe: Option<Box<dyn std::any::Any + Send>>,
}

/// The outcome of a reattach the Host decided (the generation was current when it landed).
pub struct Reattached {
    pub sid: u64,
    pub generation: u64,
    /// The event stream of the attached agent; `None` when the attach failed (the session is idle, the queue flushes and reconnects).
    pub events: Option<futures::channel::mpsc::UnboundedReceiver<moe_acp::Event>>,
}

/// The outcome of a connect the Host decided: the session is open, the agent is attached.
pub struct Connected {
    pub sid: u64,
    pub generation: u64,
    /// The event stream of the agent: the shell flushes the queue and listens.
    pub events: futures::channel::mpsc::UnboundedReceiver<moe_acp::Event>,
}

/// Parked results, drained by the UI on [`Change::Done`].
#[derive(Default)]
pub struct Done {
    /// A watcher poll round ended (card #571, #562): the Host applied the results, saved the watchers and sent the notes; the window refreshes
    /// its list of watchers.
    pub checks_ran: bool,
    /// `Some(None)`: the read ran and failed; the in-flight flag must still clear.
    pub settings: Option<(Option<Vec<(String, String)>>, u64)>,
    /// What the Host did to the sleeps (card #509): the shell shows the toast, tells the orchestrator and sends what a woken session sends.
    pub sleep_effects: Vec<crate::sleep_host::SleepEffect>,
    /// Plugin ticks with something to run or draw (card #509): the shell runs the commands and repaints.
    pub plugin_ticks: Vec<crate::plugin_glue::PluginTick>,
    /// Limits polls that landed (card #509): the shell takes the idle-compaction flag and repaints.
    pub limits_polled: Vec<crate::sleep_host::LimitsPolled>,
    pub loaded: Vec<Loaded>,
    /// Something the minute pass changed that the window shows (a countdown, an archive): repaint.
    pub repaint: bool,
    /// Card moves the Host made on its own (card #510): the shell runs what follows each one.
    pub card_moves: Vec<crate::orchestra::cards::CardMoved>,
    /// The board changed under the shell (an orphaned lease released): re-read it.
    pub board_dirty: bool,
    /// Reattaches that landed (card #508): the Host already checked the generation and took the client; the shell flushes the queue
    /// and listens to the event stream.
    pub reattached: Vec<Reattached>,
    /// Connects that landed (card #514): the Host opened the session and saved it; the shell flushes the queue and listens.
    pub connected: Vec<Connected>,
    /// Integrates that ended (card #511): the Host moved the card and swept; the shell runs the ADR commits that waited.
    pub integrated: Vec<crate::orchestra::integrate::IntegrateEnd>,
    /// What the Host asks the window to show (card #511): the integrate's toast.
    pub ui_effects: Vec<crate::agent_event::UiEffect>,
}

impl Host {
    /// Takes everything parked so far.
    pub fn take_done(&self) -> Done {
        std::mem::take(&mut *self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    /// Parks a card move the Host made on its own (card #511): the shell runs what follows it when [`Change::Done`] lands.
    pub fn park_card_moved(&self, moved: crate::orchestra::cards::CardMoved) {
        self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).card_moves.push(moved);
        self.changes.notify(Change::Done);
    }

    /// Asks the window to show something (card #512): the shell runs the effect when [`Change::Done`] lands.
    pub fn park_ui_effect(&self, effect: crate::agent_event::UiEffect) {
        self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).ui_effects.push(effect);
        self.changes.notify(Change::Done);
    }

    /// One repaint after `delay` (the 16 ms frame that coalesces streaming updates).
    pub fn frame_after(&self, delay: Duration) {
        let changes = self.changes.clone();
        self.runtime.after(delay, move || changes.notify(Change::Frame)).detach();
    }

    /// Every [`checks::INTERVAL`], for as long as the host lives, the Host probes the watches that are due itself (card #562: the daemon has
    /// no window to do it) and then says [`Change::CheckTick`], which a window uses to refresh its list of watchers.
    pub fn start_check_timer(&self) {
        let (changes, me) = (self.changes.clone(), self.mailbox.clone());
        self.runtime
            .spawn(async move {
                loop {
                    smol::Timer::after(checks::INTERVAL).await;
                    match &me {
                        Some(me) => me.post_named("check_tick", Host::check_tick),
                        None => changes.notify(Change::CheckTick),
                    }
                }
            })
            .detach();
    }

    /// The poll interval elapsed: the watches still waiting are probed on the runtime (a daemon with `daemon-done-effects` at 0 probes
    /// nothing, as before), and a window is told so it can refresh its watcher list.
    pub fn check_tick(&mut self) {
        if self.done_effects_on() {
            self.probe_checks(self.watchers_due(moe_db::now()));
        }
        self.changes.notify(Change::CheckTick);
    }

    /// Probes the watches off every other thread; the results land on the actor as one message ([`Self::checks_landed`]).
    pub fn probe_checks(&self, watches: Vec<(String, Target)>) {
        let Some(me) = self.mailbox.clone() else {
            tracing::warn!("no actor mailbox: the check results cannot land, not probed");
            return;
        };
        self.runtime
            .spawn(async move {
                let results = smol::unblock(move || watches.into_iter().map(|(id, target)| { let result = checks::probe(&target); (id, result) }).collect::<Vec<_>>()).await;
                me.post_named("checks_landed", move |h| h.checks_landed(results, moe_db::now()));
            })
            .detach();
    }

    /// The probes ended (card #562, ADR 0022): the Host applies them to the watchers, saves what changed, and sends each note to its
    /// session, on the live state in one message. The registry is saved before a note goes out and the outbox is cleared with it, so a
    /// result applied again sends nothing.
    pub fn checks_landed(&mut self, results: Vec<(String, Result<Snapshot, String>)>, now: i64) {
        match self.check_results(results, now) {
            Ok(plan) => {
                for note in plan.notes {
                    self.send_system(note.sid, note.message, "note");
                    self.save(note.sid);
                }
            }
            Err(error) => tracing::error!(%error, "could not persist check result"),
        }
        self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).checks_ran = true;
        self.changes.notify(Change::Done);
    }

    /// Reads the settings rows from the database and parks them with the generation they started at.
    pub fn load_settings_bg(&self, started: u64) {
        let done = self.done.clone();
        let changes = self.changes.clone();
        self.runtime
            .spawn(async move {
                let rows = store::load_settings().await;
                done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).settings = Some((rows, started));
                changes.notify(Change::Done);
            })
            .detach();
    }

    /// Reads the transcripts of `keys` from the database; `probe` runs beside the read, off the host thread.
    pub fn load_transcripts_bg<P: Send + 'static>(&self, what: &'static str, keys: Vec<String>, probe: Option<impl FnOnce() -> P + Send + 'static>) {
        let done = self.done.clone();
        let changes = self.changes.clone();
        self.runtime
            .spawn(async move {
                let probe = probe.map(|p| smol::unblock(p));
                let transcripts = store::read_async(what, move |db| store::load_transcripts(db, &keys)).await.unwrap_or_default();
                let probe = match probe {
                    Some(p) => Some(Box::new(p.await) as Box<dyn std::any::Any + Send>),
                    None => None,
                };
                done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).loaded.push(Loaded { transcripts, probe });
                changes.notify(Change::Done);
            })
            .detach();
    }
}
