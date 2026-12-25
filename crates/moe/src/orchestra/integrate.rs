use gpui::Context;
use moe_host::orchestra::integrate::IntegrateEnd;

use crate::app::Moe;

impl Moe {
    /// An integrate ended and the Host applied it (the moves, the sweeps, the report, the notice to the orchestrator): the shell commits the
    /// ADRs that waited for the checkout, now free again.
    pub(crate) fn apply_integrated(&mut self, _end: IntegrateEnd, cx: &mut Context<Self>) {
        // The ADR commits ran on the Host (card #562): the end is only a repaint.
        cx.notify();
    }
}
