//! The shell's side of the host's [`Change`] channel (card #354): one listener turns what the host
//! runtime reports into updates of the entity, instead of each background job calling `this.update`.

use futures::StreamExt as _;
use gpui::Context;
use moe_host::host::Change;

use super::Moe;

impl Moe {
    /// Listens to the host's changes for as long as the entity lives.
    pub(super) fn listen_to_host(&self, cx: &mut Context<Self>) {
        let mut changes = self.host.changes.subscribe();
        cx.spawn(async move |this, cx| {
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
        }
    }

    /// Applies what the host's background work parked since the last time.
    fn apply_done(&mut self, cx: &mut Context<Self>) {
        let done = self.host.take_done();
        if !done.checks.is_empty() {
            self.apply_check_results(done.checks, cx);
        }
        if let Some((rows, started)) = done.settings {
            self.host.settings_inflight = false;
            if let Some(rows) = rows {
                moe_host::store::apply_settings(rows, started);
                // Picks or toggles changed by another process show on the next frame.
                self.board_version += 1;
                cx.notify();
            }
        }
        for p in done.sleeps {
            self.apply_sleep_probe(p, cx);
        }
        for l in done.loaded {
            self.apply_loaded(l.transcripts, cx);
            if let Some(probe) = l.probe.and_then(|p| p.downcast::<super::load::LaunchProbe>().ok()) {
                self.finish_launch(*probe, cx);
            }
        }
    }
}
