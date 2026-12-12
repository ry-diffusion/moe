use futures::channel::mpsc;
use gpui::Context;
use moe_acp::Event;
use serde_json::{Value, json};

use super::*;

pub(super) use moe_host::send::AfterTurn;
pub(super) use moe_host::connect::Applied;

pub(super) async fn consume_agent_events(
    this: gpui::WeakEntity<Moe>,
    sid: u64,
    generation: u64,
    cx: &mut gpui::AsyncApp,
    mut rx: mpsc::UnboundedReceiver<Event>,
) {
    while let Some(ev) = rx.next().await {
        let current = this.update(cx, |this, cx| {
            if !this.is_current_connection(sid, generation) {
                return false;
            }
            this.on_event(sid, ev, cx);
            true
        });
        if !matches!(current, Ok(true)) {
            break;
        }
    }
}

impl Moe {
    // ---- agent side ---------------------------------------------------------

    /// Posted (card #514): the Host connects the session whole (token, what the agent is told, holder, open, the generation guard); the shell
    /// hears by `Done` when it landed.
    pub(super) fn connect(&mut self, sid: u64, cx: &mut Context<Self>) {
        self.door_connect(sid);
        cx.notify();
    }

    /// After a restart: picks up an agent still running under its holder, replaying what
    /// it said since the transcript was last saved. No new ACP session is opened.
    pub fn reattach(&mut self, sid: u64, _cx: &mut Context<Self>) {
        self.door_reattach(sid);
    }

    /// The Host decided a reattach (card #508): what was queued while the attach was in flight goes out now, once, and the shell
    /// listens to the agent's events.
    pub(super) fn apply_reattached(&mut self, done: moe_host::work::Reattached, cx: &mut Context<Self>) {
        let moe_host::work::Reattached { sid, generation, events } = done;
        self.send_queued(sid, cx);
        cx.notify();
        if let Some(rx) = events {
            cx.spawn(async move |this, cx| consume_agent_events(this, sid, generation, cx, rx).await).detach();
        }
    }

    pub(super) fn is_current_connection(&self, sid: u64, generation: u64) -> bool {
        self.door_is_current_connection(sid, generation)
    }

    /// The Host opened the session (card #514): what queued while it connected goes out now, once, and the shell listens to the agent.
    pub(super) fn apply_connected(&mut self, done: moe_host::work::Connected, cx: &mut Context<Self>) {
        let moe_host::work::Connected { sid, generation, events } = done;
        self.send_queued(sid, cx);
        cx.notify();
        cx.spawn(async move |this, cx| consume_agent_events(this, sid, generation, cx, events).await).detach();
    }

    pub(super) fn on_event(&mut self, sid: u64, ev: Event, cx: &mut Context<Self>) {
        // The Host half first (live limits, the effects the event asks for), then the shell runs them where it always did.
        for effect in self.door_observe_agent_event(sid, &ev) {
            self.run_ui_effect(effect, cx);
        }
        let is_permission = matches!(ev, Event::Permission { .. });
        let is_current = self.current_id() == Some(sid);
        let is_stream_chunk = matches!(
            &ev,
            Event::Update(p) if matches!(p["update"]["sessionUpdate"].as_str(), Some("agent_message_chunk" | "agent_thought_chunk"))
        );
        let applied = self.door_take_agent_event(sid, ev, self.i18n.lang);
        let retry_connect = match applied {
            Applied::Gone | Applied::Quiet => return,
            Applied::OrphanTurnEnd(r) => {
                self.turn_done(sid, Ok(r), cx);
                return;
            }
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
        self.edit(sid, SessionEdit::TouchActivityIfAwake);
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
    fn run_ui_effect(&mut self, effect: moe_host::agent_event::UiEffect, cx: &mut Context<Self>) {
        use moe_host::agent_event::UiEffect;
        match effect {
            // A question card takes the keyboard when it shows (see `render`).
            UiEffect::AskAutofocus(sid) => self.ask_autofocus = Some(sid),
            UiEffect::QuotaHit { agent, profile } => self.quota_hit(agent, profile.as_deref(), cx),
            effect @ UiEffect::Integrated { .. } => self.integrate_toast(effect, cx),
        }
    }

    /// Fires a silent `/compact` while a Claude session is idle (just before the 1h prompt cache expires).
    pub fn start_idle_compaction(&mut self, sid: u64, cx: &mut Context<Self>) {
        let asleep = self.sleeping_until(sid).is_some();
        let Some(Edited::Started(true)) = self.edit(sid, SessionEdit::StartIdleCompaction { asleep }) else { return };
        self.send_blocks(sid, vec![json!({"type": "text", "text": "/compact"})], cx);
        cx.notify();
    }

    pub(super) fn turn_done(&mut self, sid: u64, r: Result<Value, moe_acp::AcpError>, cx: &mut Context<Self>) {
        // The agent's late reply to a turn cancel_turn already closed locally.
        if self.door_turn_already_closed(sid) {
            tracing::debug!(sid, "late end of a turn already closed");
            return;
        }
        // Codex puts a plan-limit error on its terminal result so holder replay handles it too.
        let quota_reported_at = r.as_ref().ok().and_then(|result| result["_meta"]["moe"]["quotaError"]["reportedAt"].as_i64()).filter(|t| *t > 0);
        let send_queued = !matches!(r, Err(moe_acp::AcpError::ModelChoice { .. }));
        let r = r.map_err(|error| error.to_string()).and_then(|result| match result["_meta"]["moe"]["quotaError"]["message"].as_str() {
            Some(error) => Err(error.to_string()),
            None => Ok(result),
        });
        let failure = match &r {
            Ok(v) => moe_host::retry::TurnFailure::from_result(v),
            Err(e) => Some(moe_host::retry::TurnFailure::text(e)),
        };
        let stopped = self.door_take_user_stopped(sid);
        let was_idle_compact = self.door_is_idle_compacting(sid);
        // Coordinator/worker bookkeeping once this turn is fully recorded.
        let me = cx.entity();
        // The user's queued message first, then coordinator notes (they wait for an idle session).
        let me2 = me.clone();
        let me3 = me.clone();
        if send_queued {
            cx.defer(move |cx| me2.update(cx, |this, cx| this.send_queued(sid, cx)));
        }
        if !was_idle_compact {
            cx.defer(move |cx| me.update(cx, |this, cx| this.orchestra_turn_end(sid, cx)));
        }
        let cancelled = r.as_ref().is_ok_and(|v| v["stopReason"] == "cancelled");
        let Some(secs) = self.door_end_turn_state(sid, cancelled, r.is_err(), was_idle_compact) else { return };
        if was_idle_compact {
            self.door_settle_idle_compaction(sid, r.as_ref().err().map(String::as_str));
            self.save(sid);
            // Notices that arrived during the compaction wait, and finished workers, are handled now.
            cx.defer(move |cx| me3.update(cx, |this, cx| this.orchestra_compaction_end(sid, cx)));
            cx.notify();
            return;
        }
        let resp = match r {
            Ok(v) => v,
            Err(msg) => {
                self.door_push_turn_error(sid, &msg);
                self.turn_failed(sid, &msg, quota_reported_at, cx);
                self.save(sid);
                self.transient_turn_end(sid, failure.as_ref(), stopped || cancelled, cx);
                cx.notify();
                return;
            }
        };
        let Some((limit_text, stop, cwd)) = self.door_record_turn_end(sid, &resp, secs) else { return };
        if let Some(text) = limit_text {
            self.turn_failed(sid, &text, None, cx);
        } else {
            self.door_save_cuts_if_asleep();
        }
        self.save(sid);
        self.transient_turn_end(sid, failure.as_ref(), stopped || cancelled, cx);
        self.refresh_git(cwd, cx);
        let asleep = self.sleeping_until(sid).is_some();
        match self.door_after_turn(sid, &stop, asleep) {
            AfterTurn::Gone => {}
            AfterTurn::Done => cx.notify(),
            AfterTurn::Round { at_limit, prompt } => {
                if at_limit {
                    self.round_limit_question(sid, cx);
                }
                if let Some(p) = prompt {
                    self.send_blocks(sid, vec![json!({"type": "text", "text": p})], cx);
                }
                cx.notify();
            }
        }
    }
}
