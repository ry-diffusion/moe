use futures::channel::mpsc;
use gpui::Context;
use moe_acp::Event;

use super::*;

pub(super) use moe_host::connect::Applied;

/// The most events handed to the Host in one message.
const BATCH: usize = 256;

/// The events already waiting in `rx`, after `first`, in order (card #650). A batch ends after a permission request (the council reads the
/// transcript's last item right after it) and after the agent's exit.
fn drain_batch(first: Event, rx: &mut mpsc::UnboundedReceiver<Event>) -> Vec<Event> {
    let ends = |ev: &Event| matches!(ev, Event::Permission { .. } | Event::Exited(_));
    let mut batch = vec![first];
    while batch.len() < BATCH && !ends(&batch[batch.len() - 1]) {
        match rx.try_recv() {
            Ok(ev) => batch.push(ev),
            Err(_) => break,
        }
    }
    batch
}

pub(super) async fn consume_agent_events(
    this: gpui::WeakEntity<Moe>,
    sid: u64,
    generation: u64,
    cx: &mut gpui::AsyncApp,
    mut rx: mpsc::UnboundedReceiver<Event>,
) {
    while let Some(first) = rx.next().await {
        // Everything already waiting goes to the Host as one message, each batch awaited: the Host folds the events in the order they
        // arrived and the UI thread never waits for it.
        let batch = drain_batch(first, &mut rx);
        let Ok(task) = this.update(cx, |this, cx| this.agent_events(sid, generation, batch, cx)) else { break };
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

    /// The events of the agent on connection `generation` (cards #537, #650): the Host takes them whole as one message (a stale generation
    /// is refused there) and the shell does its half of each, in order, when the answer lands. False when the connection is no longer the
    /// current one.
    pub(super) fn agent_events(&mut self, sid: u64, generation: u64, events: Vec<Event>, cx: &mut Context<Self>) -> gpui::Task<bool> {
        let flags: Vec<(bool, bool)> = events
            .iter()
            .map(|ev| {
                let is_permission = matches!(ev, Event::Permission { .. });
                let is_stream_chunk = matches!(
                    ev,
                    Event::Update(p) if matches!(p["update"]["sessionUpdate"].as_str(), Some("agent_message_chunk" | "agent_thought_chunk"))
                );
                (is_permission, is_stream_chunk)
            })
            .collect();
        let taken = self.door_take_events(sid, generation, events, self.i18n.lang);
        cx.spawn(async move |this, cx| {
            let Some(Some(results)) = taken.await else { return false };
            this.update(cx, |this, cx| {
                for ((is_permission, is_stream_chunk), (effects, applied)) in flags.into_iter().zip(results) {
                    this.event_taken(sid, is_permission, is_stream_chunk, effects, applied, cx);
                }
            })
            .is_ok()
        })
    }

    /// The test door of [`Self::agent_events`]: the event of the session's current connection; the task ends when the Host answered.
    #[cfg(test)]
    pub(super) fn on_event(&mut self, sid: u64, ev: Event, cx: &mut Context<Self>) -> gpui::Task<bool> {
        let generation = self.with_host(move |h| h.session(sid).map_or(0, |s| s.connection.generation()));
        self.agent_events(sid, generation, vec![ev], cx)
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
        if self.follow_sessions {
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
    pub(in crate::app) fn run_ui_effect(&mut self, effect: moe_host::agent_event::UiEffect, cx: &mut Context<Self>) {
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
                self.notify_simple("needs-you", title, Some(text), moe_core::notice::Color::Amber, cx);
            }
            UiEffect::DismissNotice { owner, id } => self.dismiss_toast(&owner, &id, cx),
            UiEffect::ActNotice { id, action } => self.app_toast_action(&id, &action, cx),
            UiEffect::QuotaHit { agent, profile } => self.quota_hit(agent, profile.as_deref(), cx),
            UiEffect::Preference(p) => self.take_preference(p, cx),
            UiEffect::PluginsChanged => {
                self.sync_plugin_mirror_later(cx);
                self.toasts.retain_app();
            }
            effect @ UiEffect::Integrated { .. } => self.integrate_toast(effect, cx),
            effect => self.autopilot_effect(effect, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(i: usize) -> Event {
        Event::Update(serde_json::json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": i.to_string()}}}))
    }

    /// Card #650: 500 chunks already queued reach the Host in a few messages, in order, and a permission request ends its batch.
    #[test]
    fn queued_chunks_are_drained_in_few_ordered_batches() {
        let (tx, mut rx) = mpsc::unbounded();
        for i in 0..500 {
            tx.unbounded_send(chunk(i)).unwrap();
        }
        tx.unbounded_send(Event::Permission { id: serde_json::json!(1), params: serde_json::json!({}) }).unwrap();
        tx.unbounded_send(chunk(501)).unwrap();
        let (mut batches, mut seen) = (0, Vec::new());
        while let Ok(first) = rx.try_recv() {
            let batch = drain_batch(first, &mut rx);
            assert!(batch.len() <= BATCH);
            batches += 1;
            seen.extend(batch);
        }
        assert!(batches <= 4, "{batches} messages");
        assert_eq!(seen.len(), 502);
        assert!(matches!(seen[500], Event::Permission { .. }));
        assert!(matches!(&seen[501], Event::Update(p) if p["update"]["content"]["text"] == "501"));
    }
}
