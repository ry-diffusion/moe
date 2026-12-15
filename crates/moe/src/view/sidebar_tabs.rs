//! The Chat | Code switcher in the title bar (cards #647 and #668): drawn by `moe_ui::sidebar_tabs`.

use gpui::{Context, IntoElement};

use crate::app::Moe;
use crate::theme::Pal;

/// The switcher exists unless `MOE_CHAT_TAB=0` rolled the window back to the single screen.
pub(super) fn shown() -> bool {
    crate::app::tabs_enabled()
}

impl Moe {
    pub(super) fn tab_switch(&self, p: Pal, cx: &mut Context<Self>) -> impl IntoElement {
        moe_ui::sidebar_tabs::tab_switch(self, p, cx)
    }
}
