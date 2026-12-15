//! The Chat | Code switcher in the title bar (cards #647 and #668), like the Claude app's.

use gpui::component::h_flex;
use gpui::{Context, IntoElement, prelude::*};
use moe_core::ph;

use crate::kit::{IC_MD, icon};
use crate::shell::{ShellActions, ShellReads};
use crate::tab::MainTab;
use crate::theme::{GLYPH_LG, Pal, RAD_SM, z};

fn label_key(t: MainTab) -> &'static str {
    match t {
        MainTab::Chat => "tab-chat",
        MainTab::Code => "tab-code",
    }
}

fn tab_icon(t: MainTab) -> &'static str {
    match t {
        MainTab::Chat => ph!("chat-circle"),
        MainTab::Code => ph!("code"),
    }
}

/// The Chat | Code switcher of the title bar, icons only like the Claude app's: a speech bubble and `</>`. The segment
/// on screen is filled; the tooltip names each one. Clicking the other one switches tab.
pub fn tab_switch<S: ShellActions + ShellReads>(reads: &S, p: Pal, cx: &mut Context<S>) -> impl IntoElement + use<S> {
    let now = reads.tab();
    let mut row = h_flex().id("sb-tabs").debug_selector(|| "sb-tabs".into()).flex_none().h(z(GLYPH_LG)).rounded(z(RAD_SM)).bg(p.fill);
    for t in MainTab::ALL {
        let on = t == now;
        let tip = reads.i18n().t(label_key(t));
        row = row.child(
            h_flex()
                .id(("sb-tab", t as usize))
                .debug_selector(move || format!("sb-tab-{}", t.encode()))
                .size(z(GLYPH_LG))
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(z(RAD_SM))
                .cursor_pointer()
                .when(on, |d| d.bg(p.sel))
                .when(!on, |d| d.hover(move |st| st.bg(p.hover)))
                .tooltip(move |w, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
                .child(icon(tab_icon(t), IC_MD, if on { p.acc } else { p.muted }))
                .on_click(cx.listener(move |this, _, _, cx| this.set_tab(t, cx))),
        );
    }
    row
}
