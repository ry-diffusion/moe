use gpui::Context;
use moe_host::agent_event::UiEffect;
use moe_host::orchestra::integrate::IntegrateEnd;

use crate::app::Moe;

impl Moe {
    /// An integrate ended and the Host applied it (the moves, the sweeps, the report, the notice to the orchestrator): the shell commits the
    /// ADRs that waited for the checkout, now free again.
    pub(crate) fn apply_integrated(&mut self, end: IntegrateEnd, cx: &mut Context<Self>) {
        for (p, card, commit) in end.adr_commits {
            super::spawn_adr_commit(p, card, commit, cx);
        }
        cx.notify();
    }

    /// The toast of an integrate (a [`UiEffect`] the Host asked for).
    pub(crate) fn integrate_toast(&mut self, effect: UiEffect, cx: &mut Context<Self>) {
        let UiEffect::Integrated { card, landed, note } = effect else { return };
        let (title, body, color) = if landed {
            (self.i18n.ta("integrate-landed", &[("n", card.into())]), None, moe_plugins::wit_ui::Color::Green)
        } else {
            (self.i18n.ta("integrate-failed", &[("n", card.into())]), Some(note), moe_plugins::wit_ui::Color::Amber)
        };
        self.notify_simple("integrate-ended", title, body, color, cx);
    }
}
