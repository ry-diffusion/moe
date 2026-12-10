//! The shell side of the automatic continue after a transient turn failure (card #458). The decisions are
//! `moe_host::retry_host`; this file only starts the timer and the reachability probe, sends the text and shows the notice.

use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use gpui::Context;
use moe_host::retry::TurnFailure;
use moe_host::retry_host::{self, RetryOutcome, now_secs};

use super::Moe;

/// The API hosts of the two engines: reaching either one is enough to try again.
const PROBE_HOSTS: [&str; 2] = ["api.anthropic.com:443", "chatgpt.com:443"];

/// True when one of the engines' API hosts accepts a connection (blocking, up to 3 s each).
fn reachable() -> bool {
    PROBE_HOSTS.iter().any(|h| h.to_socket_addrs().is_ok_and(|mut a| a.any(|addr| TcpStream::connect_timeout(&addr, Duration::from_secs(3)).is_ok())))
}

impl Moe {
    /// A worker or orchestrator turn ended (not an idle compaction): books the continue, or posts the notice.
    pub(super) fn transient_turn_end(&mut self, sid: u64, failure: Option<&TurnFailure>, stopped: bool, cx: &mut Context<Self>) {
        match self.host.retry_turn_end(sid, failure, stopped, now_secs()) {
            RetryOutcome::Ignore => {}
            RetryOutcome::Scheduled { after, reason } => {
                tracing::info!(sid, after, reason = reason.code(), "turn cut off by a transient error; one automatic continue is booked");
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(after.max(0) as u64)).await;
                    this.update(cx, super::Moe::retry_tick).ok();
                })
                .detach();
            }
            RetryOutcome::Notice { reason, exhausted } => {
                let Some(s) = self.host.session(sid) else { return };
                let title = if s.title.is_empty() { s.key.clone() } else { s.title.clone() };
                let note = retry_host::notice_text(&self.i18n, &title, reason, exhausted);
                tracing::info!(sid, reason = reason.code(), exhausted, "transient turn failure; no automatic continue, telling the orchestrator");
                if let Some(project) = self.project_of(sid) {
                    self.notify_coordinator(&project, note, false, cx);
                }
            }
        }
    }

    /// Sends the continues that are due: the minute tick and the booking timers call it. The probe runs off the UI
    /// thread; the decision and the send happen back on it, so a session that moved on meanwhile is not touched.
    pub fn retry_tick(&mut self, cx: &mut Context<Self>) {
        let now = now_secs();
        self.host.retry_tick_seen(now);
        if self.host.retry_next_due(now) != Some(0) || std::mem::replace(&mut self.host.retry_probing, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let online = cx.background_executor().spawn(async { reachable() }).await;
            this.update(cx, |this, cx| {
                this.host.retry_probing = false;
                for send in this.host.retry_pass(now_secs(), online) {
                    let text = retry_host::continue_text(&this.i18n, send.reason);
                    tracing::info!(sid = send.sid, reason = send.reason.code(), "sending the automatic continue");
                    this.send_user(send.sid, text, vec![], cx);
                }
                // A booking that had to wait (offline, just woke) is looked at again in a minute by the lease tick.
            })
            .ok();
        })
        .detach();
    }
}
