//! `restart_app` in a person's app (ADR 0177): the restart an agent asks for waits for a moment that interrupts nobody, by the rule of
//! Autopilot's own. What a person has written and not sent is only in the window, and would be lost. After a while it is given up, and the
//! agent that asked is told: words are never the price of a restart.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use moe_host::actor::HostHandle;
use moe_host::orchestra::autopilot::NotYet;
use moe_host::relay::Outbound;

use crate::ask::Ask as _;
use crate::owner::App;

/// How long the answer to the agent has to leave before the restart it is about.
const BEFORE: Duration = Duration::from_millis(500);
const LOOK: Duration = Duration::from_secs(1);

/// One wait at a time, whoever asks.
static WAITS: AtomicBool = AtomicBool::new(false);

/// Answers at once: it restarts in a moment, or what it waits for.
pub(crate) fn ask(h: &HostHandle, app: &Arc<dyn App>, from: Option<u64>) -> Result<String, String> {
    let now = h.read("may_restart", |host| host.may_restart()).ok_or("moe is closing")?;
    let limit = app.restart_waits();
    let said = match now {
        Ok(()) => "Moe restarts in a moment; you keep running and it reattaches.".into(),
        Err(why) => format!("Moe restarts as soon as it interrupts nobody: now {}. It waits up to {} min and then gives up; you get a message if it does. Do not ask again meanwhile.", why.reason(), limit.as_secs().div_ceil(60)),
    };
    if WAITS.swap(true, Ordering::SeqCst) {
        return Ok(format!("A restart was already asked for. {said}"));
    }
    let (h, app) = (h.clone(), app.clone());
    let spawned = std::thread::Builder::new().name("moe-restart".into()).spawn(move || {
        let end = wait(&h, limit);
        WAITS.store(false, Ordering::SeqCst);
        match end {
            Ok(()) => app.restart(),
            Err(why) => give_up(&h, from, why),
        }
    });
    spawned.map(|_| said).map_err(|e| {
        WAITS.store(false, Ordering::SeqCst);
        e.to_string()
    })
}

/// Until the restart may go; `Err` when `limit` passed, with what was still in the way.
fn wait(h: &HostHandle, limit: Duration) -> Result<(), NotYet> {
    std::thread::sleep(BEFORE);
    let end = Instant::now() + limit;
    loop {
        match h.read("may_restart", |host| host.may_restart()) {
            Some(Err(why)) if Instant::now() >= end => return Err(why),
            Some(Err(_)) => std::thread::sleep(LOOK),
            // Without a Host, Moe is ending by itself; the restart then does nothing.
            Some(Ok(())) | None => return Ok(()),
        }
    }
}

fn give_up(h: &HostHandle, from: Option<u64>, why: NotYet) {
    tracing::info!(?why, ?from, "an agent's restart was given up");
    let Some(to) = from else { return };
    let msg = format!("Moe was not restarted: {}. The build that runs is still the old one. Ask again later, or ask the user.", why.reason());
    h.post_named("restart_given_up", move |host| {
        let sent = host.delivery_how(false, to, "next").and_then(|how| {
            let (images, files, priority, sender) = (vec![], vec![], "next".into(), "Moe".into());
            host.deliver_planned(Outbound { from: None, user: false, to, msg, images, files, priority, how, sender }, false)
        });
        if let Err(error) = sent {
            tracing::warn!(to, error, "nobody was told that the restart was given up");
        }
    });
}
