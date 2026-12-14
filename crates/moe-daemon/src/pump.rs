//! What the shell does with the Host's parked work, for a Host with no shell (ADR 0062 item 6).
//!
//! The Host parks results in `Done` and says `Change::Done`. The desktop's entity applies them; the daemon's pump does, for the parts that
//! are Host calls: the launch load (transcripts, reattach of live holders, restored queues) and the agent event streams. Since card #562
//! (ADR 0075) the lease expiry, the ADR commits, plugin sends, check results and the launch resume run on the Host itself. Whatever only a
//! window can show or run (toasts, clipboard, open, plugin views) is counted and logged at `warn`, so a daemon that skipped something says so.

use std::time::{Duration, SystemTime};

use futures::StreamExt as _;
use futures::channel::oneshot;
use moe_host::actor::HostHandle;

use crate::ask::Ask as _;
use moe_host::connect::Applied;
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
            // Only the wait for the next change is awaited: `drain` waits for the Host itself (`Ask`), which must not nest in an executor.
            let (mut changes, mut stopped) = (changes, stopped);
            loop {
                let next = futures::executor::block_on(futures::future::select(changes.next(), &mut stopped));
                match next {
                    futures::future::Either::Left((Some(Change::Done), _)) => drain(&handle, &hub),
                    futures::future::Either::Left((Some(_), _)) => {}
                    _ => break,
                }
            }
            drain(&handle, &hub);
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
    // A plugin's `send` ran on the Host (card #562); what is left is clipboard, open and plugin views: a window's.
    skip("plugin_ticks", done.plugin_ticks.iter().filter(|t| !t.commands.is_empty()).count());
    // Card #563: the sleep note, the wake sends, the compactions, the retries and the idle flag already ran on the Host. What is left of
    // these two is a toast and the window's mirror of the flag: nothing for a daemon to do, so not a warning.
    if !done.sleep_effects.is_empty() || !done.limits_polled.is_empty() {
        tracing::debug!(toasts = done.sleep_effects.len(), polls = done.limits_polled.len(), "daemon: window-only sleep and limits effects dropped");
    }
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
    if done.board_dirty {
        // The app reloads its board cache through the window; the daemon runs the same reload, so board reads after a Done effect on the Host
        // (a move, a spawn, an expired lease) never see the lanes from before it (card #602). The reload takes the actor in turns, so it
        // runs off the pump's thread.
        let (h, hub) = (h.clone(), hub.clone());
        let spawned = std::thread::Builder::new().name("moe-daemon-board".into()).spawn(move || futures::executor::block_on(moe_host::board::reload_board(&h, &hub)));
        if let Err(e) = spawned {
            tracing::error!(error = %e, "daemon board reload did not start");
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
        // The launch resume the desktop runs here too (card #562): unbriefed workers, cut integrates, validating cards, idle workers.
        host.resume_on_launch();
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
                // Awaited, not `Ask::call`: this is already inside `block_on`, and a nested one panics (card #604: every agent event of a daemon
                // session took this path, so the listener died on the first one and the session ended with "agent exited").
                let step = h.call_async("agent_event", move |host| {
                    // `take_event` also counts the event, so a turn's end waits for the chunks the reader sent before it (card #650).
                    let (effects, applied) = host.take_event(sid, generation, ev, host.i18n.lang)?;
                    if matches!(applied, Applied::Taken { retry_connect: true }) {
                        host.send_queued(sid);
                    }
                    Some(effects.len())
                })
                .await;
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

#[cfg(test)]
mod tests {
    use super::*;
    use moe_host::actor::HostActor;

    /// Card #650: the listener counts the events it folds, so a turn whose reply carries the Client's count closes as soon as the chunks
    /// are taken, not at the 2 s safety limit.
    #[test]
    fn a_daemon_turn_with_chunks_does_not_wait_for_the_safety_limit() {
        let mut host = Host::new();
        let mut s = moe_host::session::Session::new(1, moe_acp::AgentKind::Claude, std::env::temp_dir(), moe_core::Level::Off);
        s.running = true;
        s.turn_started = Some(std::time::Instant::now());
        s.t.push_user("oi".into(), vec![]);
        let generation = s.connection.generation();
        host.sessions.push(s);
        let actor = HostActor::start(host);
        let h = actor.handle();
        let (tx, rx) = futures::channel::mpsc::unbounded();
        listen(&h, 1, generation, rx);
        let chunk = |t: &str| moe_acp::Event::Update(serde_json::json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": t}}}));
        tx.unbounded_send(chunk("uma ")).unwrap();
        tx.unbounded_send(chunk("resposta")).unwrap();
        let start = std::time::Instant::now();
        h.post(move |host| host.turn_result(1, generation, 2, Ok(serde_json::json!({"stopReason": "end_turn"}))));
        while h.test_read("running", |host| host.sessions[0].running).unwrap() {
            assert!(start.elapsed() < std::time::Duration::from_millis(1500), "the turn waited for the safety limit");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let texts = h.test_read("texts", |host| host.sessions[0].t.items.iter().filter(|i| matches!(i, moe_core::Item::Agent { .. })).count()).unwrap();
        assert_eq!(texts, 1);
    }

    /// Card #602: a move applied on the Host (the database changes, `board_dirty` is parked) shows in the daemon's board cache, the lanes a
    /// `board_list` and the hub answer from, without anything else reloading it. The in-memory store; no moe.db is touched.
    #[test]
    fn a_move_on_the_host_reaches_the_daemons_board_cache_on_board_dirty() {
        let actor = HostActor::start(Host::new());
        let h = actor.handle();
        let hub = moe_host::hub::Hub::default();
        let pump = start(&h, hub);

        let project = "/tmp/p-602";
        let id = moe_host::store::with("test: add", |db| db.add_card(&moe_db::NewCard { project: project.into(), title: "t".into(), ..Default::default() })).expect("card added");
        let card = moe_host::store::with("test: card", move |db| db.card(id)).unwrap();
        h.test_call("cache", move |host| host.put_card_in_cache(&card)).unwrap();
        let lane = |h: &HostHandle| h.test_read("lane", move |host| host.cards_by_id.get(&id).map(|c| c.lane.clone())).unwrap();
        assert_eq!(lane(&h).as_deref(), Some("inbox"));

        moe_host::store::with("test: move", move |db| db.move_card(id, "building", None, Some("n"))).expect("moved");
        h.post(Host::board_dirty);

        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while lane(&h).as_deref() != Some("building") && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(lane(&h).as_deref(), Some("building"), "the cache took the lane the Host moved the card to");
        let sorted = h.test_read("sorted", move |host| host.cards_sorted.iter().find(|c| c.id == id).map(|c| c.lane.clone())).unwrap();
        assert_eq!(sorted.as_deref(), Some("building"));
        pump.stop();
    }
}
