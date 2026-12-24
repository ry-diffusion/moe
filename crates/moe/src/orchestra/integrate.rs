use gpui::Context;
use moe_host::agent_event::UiEffect;
use moe_host::orchestra::integrate::IntegrateEnd;

use crate::app::Moe;

impl Moe {
    /// An integrate ended and the Host applied it (the moves, the sweeps, the report, the notice to the orchestrator): the shell commits the
    /// ADRs that waited for the checkout, now free again.
    pub(crate) fn apply_integrated(&mut self, _end: IntegrateEnd, cx: &mut Context<Self>) {
        // The ADR commits ran on the Host (card #562): the end is only a repaint.
        cx.notify();
    }

    /// The toast of an integrate (a [`UiEffect`] the Host asked for).
    pub(crate) fn integrate_toast(&mut self, effect: UiEffect, cx: &mut Context<Self>) {
        let UiEffect::Integrated { card, landed, note } = effect else { return };
        let code = self.door_card_code(card);
        let (title, body, color) = if landed {
            (self.i18n.ta("integrate-landed", &[("n", code.into())]), None, moe_core::notice::Color::Green)
        } else {
            (self.i18n.ta("integrate-failed", &[("n", code.into())]), Some(note), moe_core::notice::Color::Amber)
        };
        self.notify_simple("integrate-ended", title, body, color, cx);
    }
}
