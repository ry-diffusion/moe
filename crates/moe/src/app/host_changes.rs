//! The shell's side of the host's [`Change`] channel (card #354): one listener turns what the host
//! runtime reports into updates of the entity, instead of each background job calling `this.update`.

use futures::StreamExt as _;
use gpui::Context;
use moe_host::host::Change;

use super::Moe;

impl Moe {
    /// Listens to the host's changes for as long as the entity lives.
    pub(super) fn listen_to_host(&self, cx: &mut Context<Self>) {
        let subscribed = self.door_subscribe_changes();
        cx.spawn(async move |this, cx| {
            let Some(mut changes) = subscribed.await else { return };
            // What the Host reported before the subscription landed is not lost: both are drains, so one more pass of each takes it.
            if this.update(cx, |this, cx| {
                this.on_host_change(Change::Done, cx);
                this.on_host_change(Change::Hub, cx);
            })
            .is_err()
            {
                return;
            }
            while let Some(change) = changes.next().await {
                if this.update(cx, |this, cx| this.on_host_change(change, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn on_host_change(&mut self, change: Change, cx: &mut Context<Self>) {
        match change {
            Change::Sessions | Change::Pending => {}
            Change::Frame => {
                self.notify_scheduled = false;
                cx.notify();
            }
            Change::CheckTick => self.check_tick(),
            Change::Done => self.apply_done(cx),
            Change::Hub => {
                self.run_hub_commands(cx);
                // Followers poll the hub when they draw; this is what makes them draw.
                cx.notify();
            }
        }
    }

    /// Applies what the host's background work parked since the last time.
    fn apply_done(&mut self, cx: &mut Context<Self>) {
        let done = std::mem::take(&mut *self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        // The actor republished before it parked this: the snapshot the shell draws from is the last one.
        self.door_take_snapshot();
        if !done.checks.is_empty() {
            self.apply_check_results(done.checks, cx);
        }
        if let Some((rows, started)) = done.settings {
            self.door_settings_landed();
            if let Some(rows) = rows {
                moe_host::store::apply_settings(rows, started);
                // Picks or toggles changed by another process show on the next frame.
                self.board_version += 1;
                cx.notify();
            }
        }
        self.apply_minute(done.idle_compactions, done.repaint, cx);
        let expired = done.leases_expired;
        if !expired.is_empty() {
            self.leases_expired(expired, cx);
        }
        for moved in done.card_moves {
            self.after_card_moved(moved, cx);
        }
        if done.board_dirty {
            self.board_changed(cx);
        }
        for c in done.connected {
            self.apply_connected(c, cx);
        }
        for r in done.reattached {
            self.apply_reattached(r, cx);
        }
        for send in done.retry_sends {
            self.apply_retry_send(send, cx);
        }
        for (sid, reason, exhausted) in done.retry_notices {
            self.apply_retry_notice(sid, reason, exhausted, cx);
        }
        for end in done.integrated {
            self.apply_integrated(end, cx);
        }
        for effect in done.ui_effects {
            self.run_ui_effect(effect, cx);
        }
        for tick in done.plugin_ticks {
            self.apply_plugin_tick(tick, cx);
        }
        for e in done.sleep_effects {
            self.apply_sleep_effect(e, cx);
        }
        for p in done.limits_polled {
            self.apply_limits_polled(p, cx);
        }
        for l in done.loaded {
            self.apply_loaded(l.transcripts, cx);
            if let Some(probe) = l.probe.and_then(|p| p.downcast::<moe_host::lifecycle::LaunchProbe>().ok()) {
                self.finish_launch(*probe, cx);
            }
        }
    }
}
