//! The Chat | Code switcher in the title bar (cards #647 and #668), like the Claude app's.

use gpui::{Context, IntoElement, prelude::*};
use moe_core::ph;

use crate::kit::{IC_MD, SEG_ICON_W, icon, seg_item, seg_track};
use crate::shell::{ShellActions, ShellReads};
use crate::tab::MainTab;
use crate::theme::{Pal, z};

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
    // A segmented switch (card #732): a grey track and a lighter pill under the tab on screen; no accent colour.
    let mut row = seg_track("sb-tabs", p).debug_selector(|| "sb-tabs".into());
    for t in MainTab::ALL {
        let on = t == now;
        let tip = reads.i18n().t(label_key(t));
        row = row.child(
            seg_item(("sb-tab", t as usize), on, p)
                .debug_selector(move || format!("sb-tab-{}", t.encode()))
                .w(z(SEG_ICON_W))
                .tooltip(move |w, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
                .child(icon(tab_icon(t), IC_MD, if on { p.text } else { p.muted }))
                .on_click(cx.listener(move |this, _, _, cx| this.set_tab(t, cx))),
        );
    }
    row
}
