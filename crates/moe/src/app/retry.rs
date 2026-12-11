//! The shell side of the automatic continue after a transient turn failure (card #458, #508). The decisions, the timer, the
//! reachability probe and the booking all run on the Host's actor (`moe_host::retry_host`); this file only posts the turn end and,
//! when the Host parks a continue or a notice, sends the text and shows it.

use gpui::Context;
use moe_host::retry::{TurnFailure, Transient};
use moe_host::retry_host::{self, RetrySend, now_secs};

use super::Moe;

impl Moe {
    /// A worker or orchestrator turn ended (not an idle compaction): the Host books the continue or parks the notice.
    pub(super) fn transient_turn_end(&mut self, sid: u64, failure: Option<&TurnFailure>, stopped: bool, _cx: &mut Context<Self>) {
        self.door_retry_turn_ended(sid, failure, stopped, now_secs());
    }

    /// Asks the Host to send the continues that are due (the minute tick calls it). Never waits.
    pub fn retry_tick(&mut self, _cx: &mut Context<Self>) {
        self.door_retry_tick(now_secs());
    }

    /// A continue the Host decided to send: the shell writes the text and sends it as the user.
    pub(super) fn apply_retry_send(&mut self, send: RetrySend, cx: &mut Context<Self>) {
        let text = retry_host::continue_text(&self.i18n, send.reason);
        tracing::info!(sid = send.sid, reason = send.reason.code(), "sending the automatic continue");
        self.send_user(send.sid, text, vec![], cx);
    }

    /// A transient failure with no continue: tells the project's orchestrator.
    pub(super) fn apply_retry_notice(&mut self, sid: u64, reason: Transient, exhausted: bool, cx: &mut Context<Self>) {
        let Some(s) = self.sessions().get(sid) else { return };
        let title = if s.title().is_empty() { s.key().to_string() } else { s.title().to_string() };
        let note = retry_host::notice_text(&self.i18n, &title, reason, exhausted);
        tracing::info!(sid, reason = reason.code(), exhausted, "transient turn failure; no automatic continue, telling the orchestrator");
        if let Some(project) = self.project_of(sid) {
            self.notify_coordinator(&project, note, false, cx);
        }
    }
}
