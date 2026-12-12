use futures::channel::mpsc;
use gpui::Context;
use moe_acp::Event;
use serde_json::json;

use super::*;

pub(super) use moe_host::connect::Applied;

pub(super) async fn consume_agent_events(
    this: gpui::WeakEntity<Moe>,
    sid: u64,
    generation: u64,
    cx: &mut gpui::AsyncApp,
    mut rx: mpsc::UnboundedReceiver<Event>,
) {
    while let Some(ev) = rx.next().await {
        // One event at a time, each awaited: the Host folds them in the order they arrived and the UI thread never waits for it.
        let Ok(task) = this.update(cx, |this, cx| this.agent_event(sid, generation, ev, cx)) else { break };
        if !task.await {
            break;
        }
    }
}

impl Moe {
    // ---- agent side ---------------------------------------------------------

    /// After a restart: picks up an agent still running under its holder, replaying what
    /// it said since the transcript was last saved. No new ACP session is opened.
    pub fn reattach(&mut self, sid: u64, _cx: &mut Context<Self>) {
        self.door_reattach(sid);
    }

    /// The Host decided a reattach (card #508): what was queued while the attach was in flight goes out now, once, and the shell
    /// listens to the agent's events.
    pub(super) fn apply_reattached(&mut self, done: moe_host::work::Reattached, cx: &mut Context<Self>) {
        let moe_host::work::Reattached { sid, generation, events } = done;
        cx.notify();
        if let Some(rx) = events {
            cx.spawn(async move |this, cx| consume_agent_events(this, sid, generation, cx, rx).await).detach();
        }
    }

    /// The Host opened the session (card #514) and sent what queued while it connected (card #534): the shell listens to the agent.
    pub(super) fn apply_connected(&mut self, done: moe_host::work::Connected, cx: &mut Context<Self>) {
        let moe_host::work::Connected { sid, generation, events } = done;
        cx.notify();
        cx.spawn(async move |this, cx| consume_agent_events(this, sid, generation, cx, events).await).detach();
    }

    /// An event of the agent on connection `generation` (card #537): the Host takes it whole as one message (a stale generation is refused
    /// there) and the shell does its half when the answer lands. False when the connection is no longer the current one.
    pub(super) fn agent_event(&mut self, sid: u64, generation: u64, ev: Event, cx: &mut Context<Self>) -> gpui::Task<bool> {
        let is_permission = matches!(ev, Event::Permission { .. });
        let is_stream_chunk = matches!(
            &ev,
            Event::Update(p) if matches!(p["update"]["sessionUpdate"].as_str(), Some("agent_message_chunk" | "agent_thought_chunk"))
        );
        let taken = self.door_take_event(sid, generation, ev, self.i18n.lang);
        cx.spawn(async move |this, cx| {
            let Some(Some((effects, applied))) = taken.await else { return false };
            this.update(cx, |this, cx| this.event_taken(sid, is_permission, is_stream_chunk, effects, applied, cx)).is_ok()
        })
    }

    /// The test door of [`Self::agent_event`]: the event of the session's current connection; the task ends when the Host answered.
    #[cfg(test)]
    pub(super) fn on_event(&mut self, sid: u64, ev: Event, cx: &mut Context<Self>) -> gpui::Task<bool> {
        let generation = self.with_host(move |h| h.session(sid).map_or(0, |s| s.connection.generation()));
        self.agent_event(sid, generation, ev, cx)
    }

    /// The shell's half of an agent event, once the Host has folded it.
    fn event_taken(&mut self, sid: u64, is_permission: bool, is_stream_chunk: bool, effects: Vec<moe_host::agent_event::UiEffect>, applied: Applied, cx: &mut Context<Self>) {
        // The Host half first (live limits, the effects the event asks for), then the shell runs them where it always did.
        let is_current = self.current_id() == Some(sid);
        for effect in effects {
            self.run_ui_effect(effect, cx);
        }
        let retry_connect = match applied {
            Applied::Gone | Applied::Quiet => return,
            // The Host ends such a turn itself (`take_agent_event_ending_turns`).
            Applied::OrphanTurnEnd(_) => return,
            Applied::Taken { retry_connect } => retry_connect,
        };
        if retry_connect {
            tracing::info!(sid, "agent died while connecting with a message waiting; connecting once more");
            // send_queued reconnects through the normal path (sleep and steer guards included) and keeps the order.
            self.send_queued(sid, cx);
        }
        // FSD: a prompt still open after the rules and the mode went to the council (#152).
        if is_permission
            && let Some(idx) = self.sessions().get(sid).and_then(|s| s.transcript().items.len().checked_sub(1))
        {
            self.council_permission(sid, idx);
        }
        // Work the agent does on its own (a background task woke it) counts as activity.
        self.post_edit(sid, SessionEdit::TouchActivityIfAwake);
        // The host path (ADR 0049, 1.6): what the fold just changed reaches the client mirror as events.
        if moe_host::read::host_sessions_enabled() {
            self.sync_session_mirror(cx);
        }
        if is_stream_chunk {
            if is_current {
                self.schedule_notify();
            }
        } else {
            cx.notify();
        }
    }

    /// The shell's half of an agent event (card #501): what the Host asked to be shown.
    pub(super) fn run_ui_effect(&mut self, effect: moe_host::agent_event::UiEffect, cx: &mut Context<Self>) {
        use moe_host::agent_event::UiEffect;
        match effect {
            // A question card takes the keyboard when it shows (see `render`).
            UiEffect::AskAutofocus(sid) => self.ask_autofocus = Some(sid),
            UiEffect::ClearAskAutofocus(sid) => {
                if self.ask_autofocus == Some(sid) {
                    self.ask_autofocus = None;
                }
            }
            UiEffect::RefreshGit(dir) => self.refresh_git(dir, cx),
            UiEffect::ProjectAdded(project) => {
                self.sync_mirror_later(cx);
                self.save_settings();
                self.discover_worktrees(project, cx);
            }
            UiEffect::NeedsYou { text } => {
                let title = self.i18n.t("needs-you-toast");
                self.notify_simple("needs-you", title, Some(text), moe_plugins::wit_ui::Color::Amber, cx);
            }
            UiEffect::QuotaHit { agent, profile } => self.quota_hit(agent, profile.as_deref(), cx),
            effect @ UiEffect::Integrated { .. } => self.integrate_toast(effect, cx),
            effect => self.autopilot_effect(effect, cx),
        }
    }

    /// Fires a silent `/compact` while a Claude session is idle (just before the 1h prompt cache expires).
    pub fn start_idle_compaction(&mut self, sid: u64, cx: &mut Context<Self>) {
        let asleep = self.sleeping_until(sid).is_some();
        let started = self.door_edit_async(sid, SessionEdit::StartIdleCompaction { asleep });
        cx.spawn(async move |this, cx| {
            let Some(Edited::Started(true)) = started.await else { return };
            this.update(cx, |this, cx| {
                this.send_blocks(sid, vec![json!({"type": "text", "text": "/compact"})], cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
