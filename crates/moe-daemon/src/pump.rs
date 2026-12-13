//! What the shell does with the Host's parked work, for a Host with no shell (ADR 0062 item 6).
//!
//! The Host parks results in `Done` and says `Change::Done`. The desktop's entity applies them; the daemon's pump does, for the parts that
//! are Host calls: the launch load (transcripts, reattach of live holders, restored queues), the agent event streams, the fence of a
//! worker whose lease expired. Whatever only a window can show or run (toasts, plugin commands, ADR commits after an integrate) is
//! counted and logged at `warn`, so a daemon that skipped something says so.

use std::time::{Duration, SystemTime};

use futures::StreamExt as _;
use futures::channel::oneshot;
use moe_host::actor::HostHandle;

use crate::ask::Ask as _;
use moe_host::connect::{Applied, is_current_connection};
use moe_host::host::{Change, Host};
use moe_host::work::Done;
use moe_proto::SessionRead as _;

/// The pump's threads, stopped before the final save.
pub struct Pump {
    stop: Option<oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
    minute_stop: Option<std::sync::mpsc::Sender<()>>,
    minute: Option<std::thread::JoinHandle<()>>,
}

impl Pump {
    pub fn stop(mut self) {
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(());
        }
        if let Some(tx) = self.minute_stop.take() {
            let _ = tx.send(());
        }
        for t in [self.thread.take(), self.minute.take()].into_iter().flatten() {
            let _ = t.join();
        }
    }
}

pub fn start(h: &HostHandle, hub: moe_host::hub::Hub) -> Pump {
    let changes = h.call("subscribe", |host| host.changes.subscribe()).expect("the Host actor is running");
    let (stop, stopped) = oneshot::channel::<()>();
    let handle = h.clone();
    let thread = std::thread::Builder::new()
        .name("moe-daemon-pump".into())
        .spawn(move || {
            futures::executor::block_on(async move {
                let (mut changes, mut stopped) = (changes, stopped);
                loop {
                    match futures::future::select(changes.next(), &mut stopped).await {
                        futures::future::Either::Left((Some(Change::Done), _)) => drain(&handle, &hub),
                        futures::future::Either::Left((Some(_), _)) => {}
                        _ => break,
                    }
                }
                drain(&handle, &hub);
            });
        })
        .map_err(|e| tracing::error!(error = %e, "daemon pump did not start"))
        .ok();
    // The minute pass the desktop's `leases_tick` runs: leases, idle agents, the retry pass and Autopilot (off per project by default).
    let (minute_stop, minute_rx) = std::sync::mpsc::channel::<()>();
    let handle = h.clone();
    let minute = std::thread::Builder::new()
        .name("moe-daemon-minute".into())
        .spawn(move || {
            while minute_rx.recv_timeout(Duration::from_secs(60)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                let now = SystemTime::now();
                let secs = now.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
                handle.post_named("daemon_minute", move |host| {
                    let auto_archive = host.auto_archive;
                    let idle_on = host.idle_compaction_enabled;
                    host.minute_pass(idle_on, auto_archive, now);
                    host.retry_tick(secs);
                    host.autopilot_tick();
                });
            }
        })
        .map_err(|e| tracing::error!(error = %e, "daemon minute timer did not start"))
        .ok();
    Pump { stop: Some(stop), thread, minute_stop: Some(minute_stop), minute }
}

fn drain(h: &HostHandle, hub: &moe_host::hub::Hub) {
    let Some(done) = h.read("take_done", Host::take_done) else { return };
    apply(h, hub, done);
}

fn apply(h: &HostHandle, hub: &moe_host::hub::Hub, done: Done) {
    let mut skipped: Vec<(&'static str, usize)> = Vec::new();
    let mut skip = |what: &'static str, n: usize| {
        if n > 0 {
            skipped.push((what, n));
        }
    };
    skip("checks", done.checks.len());
    skip("plugin_ticks", done.plugin_ticks.len());
    // Card #563: the sleep note, the wake sends, the compactions, the retries and the idle flag already ran on the Host. What is left of
    // these two is a toast and the window's mirror of the flag: nothing for a daemon to do, so not a warning.
    if !done.sleep_effects.is_empty() || !done.limits_polled.is_empty() {
        tracing::debug!(toasts = done.sleep_effects.len(), polls = done.limits_polled.len(), "daemon: window-only sleep and limits effects dropped");
    }
    skip("integrated", done.integrated.len());
    skip("ui_effects", done.ui_effects.len());
    // The Host already ran every move (gates, notices, stops); the hub's clients see the card.
    for moved in done.card_moves {
        hub.card_changed(moved.view);
    }
    if let Some((rows, started)) = done.settings {
        // The settings refresh landed: the cache takes it, as the shell does.
        if let Some(rows) = rows {
            moe_host::store::apply_settings(rows, started);
        }
        h.post(|host| host.settings_inflight = false);
    }
    for expired in done.leases_expired {
        for wid in expired.workers {
            h.post_named("fence_worker", move |host| {
                if host.session(wid).is_some_and(|s| s.running) {
                    host.cancel_turn(wid);
                }
                host.halt_fenced_worker(wid);
            });
        }
        if let Some(dir) = expired.free_target {
            let _ = std::thread::Builder::new().name("moe-daemon-clean".into()).spawn(move || {
                let _ = moe_host::orchestra::clean_target(&dir);
            });
        }
        if let Some((project, text, _)) = expired.notice {
            tracing::warn!(project = %project.display(), "lease expired (the coordinator is not told by the daemon yet): {text}");
        }
    }
    for l in done.loaded {
        let ids = h.call("apply_loaded", move |host| host.apply_loaded(l.transcripts)).unwrap_or_default();
        match l.probe.and_then(|p| p.downcast::<moe_host::lifecycle::LaunchProbe>().ok()) {
            Some(probe) => finish_launch(h, *probe),
            // A transcript opened mid-run: attach if its agent lives on, and send what waited for it.
            None => {
                for id in ids {
                    h.post(move |host| {
                        host.reattach(id);
                        host.send_queued(id);
                    });
                }
            }
        }
    }
    for c in done.connected {
        listen(h, c.sid, c.generation, c.events);
    }
    for r in done.reattached {
        if let Some(events) = r.events {
            listen(h, r.sid, r.generation, events);
        }
    }
    if !skipped.is_empty() {
        tracing::warn!(?skipped, "daemon: parked effects that only a window runs were not applied (ADR 0062 item 6)");
    }
}

/// After the launch load, what the desktop's `finish_launch` does that is a Host call: the branches the probe found, the agents that kept
/// running under their holders, and the queues restored from the last run.
fn finish_launch(h: &HostHandle, probe: moe_host::lifecycle::LaunchProbe) {
    h.post_named("finish_launch", move |host| {
        for s in &mut host.sessions {
            if s.branch_name.is_none() {
                s.branch_name = probe.branches.get(&s.key).cloned();
            }
        }
        let alive: Vec<u64> = host.sessions.iter().filter(|s| probe.alive.contains(&s.key)).map(|s| s.id).collect();
        tracing::info!(holders = alive.len(), "launch: reattaching to agents that kept running");
        for id in alive {
            host.reattach(id);
        }
        host.flush_restored_coordinators();
        let unsent: Vec<u64> = host.sessions.iter().filter(|s| s.has_unsent()).map(|s| s.id).collect();
        for id in unsent {
            host.send_queued(id);
        }
        host.persist_pending();
    });
}

/// Folds an agent's events into its session until the connection is replaced (the desktop's `consume_agent_events`).
fn listen(h: &HostHandle, sid: u64, generation: u64, mut events: futures::channel::mpsc::UnboundedReceiver<moe_acp::Event>) {
    let h = h.clone();
    let spawned = std::thread::Builder::new().name(format!("moe-daemon-events-{sid}")).spawn(move || {
        futures::executor::block_on(async move {
            while let Some(ev) = events.next().await {
                let step = h.call("agent_event", move |host| {
                    if !is_current_connection(&host.sessions, sid, generation) {
                        return None;
                    }
                    let effects = host.observe_agent_event(sid, &ev);
                    let applied = host.take_agent_event_ending_turns(sid, ev, host.i18n.lang);
                    if matches!(applied, Applied::Taken { retry_connect: true }) {
                        host.send_queued(sid);
                    }
                    Some(effects.len())
                });
                match step {
                    Some(Some(0)) => {}
                    Some(Some(n)) => tracing::debug!(sid, effects = n, "agent event effects only a window shows were not applied"),
                    _ => break,
                }
            }
        });
    });
    if let Err(e) = spawned {
        tracing::error!(sid, error = %e, "agent event listener did not start");
    }
}
