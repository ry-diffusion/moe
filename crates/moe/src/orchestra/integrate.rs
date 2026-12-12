use std::path::Path;

use gpui::Context;
use moe_host::agent_event::UiEffect;
use moe_host::orchestra::integrate::IntegrateEnd;

use crate::app::Moe;

impl Moe {
    /// Asks the Host to integrate card `id` (card #511, ADR 0051): the Host decides, starts the merge and the gates on its runtime and answers
    /// with the refusal or "integrating ...". Nothing here waits; the end comes back through `Done` ([`Self::apply_integrated`]).
    pub(crate) fn integrate_async(&self, id: i64, project: &Path) -> impl std::future::Future<Output = Result<String, String>> + Send + 'static + use<> {
        let project = project.to_path_buf();
        let reply = self.hcall_async("integrate", move |host| host.integrate_start(id, &project));
        async move { reply.await.unwrap_or_else(|| Err("moe is closing".into())) }
    }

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
